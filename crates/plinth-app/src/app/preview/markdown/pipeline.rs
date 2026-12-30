//! Markdown 预览后台解析、格式转换、增量重解析与图片加载调度管线。

use super::*;
use crate::app::BackgroundJob;
use plinth_editor::markdown_budget;

/// docx、EPUB 包中的图片：Markdown 中引用的地址和图片文件的内容。
type Media = Vec<(String, Arc<[u8]>)>;

/// 转换 docx、EPUB 的结果：解析好的 Markdown、包中的图片和书的目录（docx 没有目录）。
type Converted = (Markdown, Media, Option<Arc<[TocEntry]>>);

/// 后台任务的结果。
pub(super) enum Done {
    /// 文档、所依据的文档版本、解析选项、解析结果（超出预算时为空）、解析所用的时间。
    Parsed(
        DocumentId,
        u64,
        markdown::ParseOptions,
        Option<Markdown>,
        Option<markdown_budget::Budget>,
        std::time::Duration,
    ),
    /// docx、EPUB 文档、所依据的文档版本、转换并解析的结果或失败的原因。
    Converted(DocumentId, u64, Result<Converted, String>),
    /// 图片（解析后的本地路径）、探测或读取结果。
    Loaded(
        PathBuf,
        std::sync::Weak<()>,
        Result<images::LoadedImage, String>,
    ),
    /// 图片、按显示大小（物理像素）绘制的像素。
    Drawn(PathBuf, Arc<ImageTarget>, Option<(Arc<Picture>, Pixels)>),
    /// 全屏查看器读取原图完成。
    ViewerLoaded(PathBuf, Result<Arc<Picture>, String>),
    /// 全屏查看器生成缩略图完成。
    ViewerThumbLoaded(PathBuf, u32, Result<Arc<Pixels>, String>),
}

/// 可编辑的预览在界面线程上解析的时间预算：60 Hz 下一帧（约 16.7 ms）的四分之一。
///
/// 上一次解析不超过该预算时，输入后在绘制之前直接解析，同一帧即按最新的结构排版；超过时
/// 在后台解析，解析完成之前按上一版的结构显示。
const INLINE_PARSE: std::time::Duration = std::time::Duration::from_millis(4);
// 常见列表的局部重解析在此体积内通常低于时间预算。
const INLINE_PARSE_BYTES: usize = 128 * 1024;
// 超大文档仍先在界面线程尝试小窗口局部重解析，避免单字输入退回 source_delta 旧树平移。
const LARGE_DOC_LOCAL_REPARSE_WINDOW_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParseDemand {
    Preview,
    Command,
}

/// HTML is laid out as a read-only document using the existing Markdown blocks.
/// Only relative image files contained in the document's directory are loaded.
fn parse_html_preview(text: &str, path: Option<&Path>) -> Markdown {
    use std::path::Component;

    // Web 宿主仅提供虚拟文件系统，没有桌面端的远程路径。
    #[cfg(not(target_arch = "wasm32"))]
    let path = path.filter(|path| !plinth_backend::is_remote(path));
    let directory = path
        .and_then(Path::parent)
        .and_then(|dir| plinth_config::files::canonicalize(dir).ok());
    let converted = markdown::from_html::from_html_with_images(text, |url| {
        let Some(directory) = &directory else {
            return false;
        };
        let decoded = super::links::percent_decode(url.split(['?', '#']).next().unwrap_or(""));
        if decoded.contains([':', '\\'])
            || !Path::new(&decoded)
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return false;
        }
        super::links::local_target(path, url)
            .and_then(|target| plinth_config::files::canonicalize(target).ok())
            .is_some_and(|target| {
                target.starts_with(directory)
                    && plinth_backend::fs::metadata(&target).is_ok_and(|meta| meta.is_file())
            })
    });
    let plain_html = markdown::ParseOptions {
        strict_mode: true,
        math_enabled: false,
        autolink: false,
        footnotes: false,
        ..Default::default()
    };
    markdown::parse_with_options(&converted.text, plain_html)
}

/// 首次切换到 Markdown 文档时，在界面线程上直接同步解析的体积上限（字节）。
///
/// 64 KB 以内的常见笔记通常在 1 ms 内解析完成（远低于 [`INLINE_PARSE`] 预算），
/// 直接同步解析即可在当帧一次性绘制新文档，避免切页时先闪出一帧空白；更大的文档仍在后台解析，
/// 并由 [`App::holding_frame`] 在首次解析完成前保留上一帧。
pub(crate) const INLINE_FIRST_PARSE_BYTES: usize = 64 * 1024;

impl MarkdownPreview {
    // 输入、浮层和后台调度都可能先发现选项发生变更。令牌和旧树必须一起失效。
    pub(super) fn set_parse_options(&mut self, opts: markdown::ParseOptions) {
        if self.session.set_parse_options(opts) {
            // 同一修订按新选项解析，旧块下标也可能指向另一张表。
            self.table_drag = None;
            self.table_drag_fx.clear();
            self.table_col_resize = None;
            self.cancel_parse();
            self.building = None;
            self.cost = None;
            self.preprobed_key = None;
            self.base_embeds_cache = None;
            self.find_doc = None;
            self.motion = None;
            self.diag_deco_key = None;
        }
    }

    // 待解析的改动可以合并，正在输入的标记只能属于最后一次替换。
    // 纯导航不会改变这个位置。初次打开和多处同时替换沿用普通文档语义。
    fn editing_end(&self, doc: &plinth_editor::Document) -> Option<usize> {
        let previous = doc.revision.checked_sub(1)?;
        if self.session.checked_revision? > previous {
            return None;
        }
        doc.byte_edit_since(previous).map(|(_, new)| new.end)
    }

    /// 大段替换不能映射到旧树，否则预检结束前就可能把整段粘贴内容当成单个块排版。
    pub(super) fn allows_local_edit(
        &self,
        doc: &plinth_editor::Document,
        rope: &ropey::Rope,
    ) -> bool {
        markdown_budget::disk_bytes(rope.len_bytes(), doc.encoding) as u64
            <= plinth_editor::LARGE_FILE
            || self.is_checked(doc)
            || self.local_budget(doc, rope).is_some()
    }

    fn local_budget(
        &self,
        doc: &plinth_editor::Document,
        rope: &ropey::Rope,
    ) -> Option<markdown_budget::Edit> {
        let rev = self.checked_revision_for(doc.id)?;
        let (old, new) = doc.byte_edit_since(rev)?;
        let parsed = self.session.parsed.as_ref()?;
        // 窗口重解析最多生成 16 KiB 的块，但单项更新可以扩大它所在的整个列表。
        let growth = new.len().saturating_sub(old.len());
        if growth > 0 {
            let main = &parsed.ranges[..parsed.blank_rows.before_len()];
            let index = main.partition_point(|r| r.end <= old.start);
            if main.get(index).is_some_and(|r| {
                r.contains(&old.start) && r.len() + growth > markdown_budget::MAX_RUN_BYTES
            }) {
                return None;
            }
        }
        self.large_budget
            .as_ref()?
            .check_edit(rope, doc.encoding, old, new)
    }
}

impl App {
    /// 当前标签已读好且需要显示 Markdown 预览、但还没有第一份解析结果时，立即同步解析（常规文档）
    /// 或启动后台解析并记录起始时刻（供 [`App::holding_frame`] 在首次解析完成前保留上一帧）。
    pub(in crate::app) fn prepare_markdown_after_switch(
        &mut self,
        hold_since: Option<web_time::Instant>,
    ) {
        if self.settings.standalone || self.settings.open {
            return;
        }
        if self.new_tab_shown() {
            self.preview.markdown.auto_focus_seen = None;
            return;
        }
        if self.editor.active().is_none_or(|d| d.is_pending()) {
            return;
        }
        self.poll_markdown();
        let Some(id) = self.editor.active().map(|d| d.id) else {
            return;
        };
        if self.markdown_shown_area().is_none() {
            if self.preview.markdown.large_parse.is_some() {
                self.preview.markdown.cancel_parse();
            }
            self.preview.markdown.building = None;
            self.preview.markdown.auto_focus_seen = None;
            return;
        }
        let md = &self.preview.markdown;
        let needs_first =
            md.session.doc_id != Some(id) || (md.session.parsed.is_none() && md.failed.is_none());
        if needs_first {
            self.advance_markdown_with_since(hold_since);
        }
        self.auto_focus_empty_markdown();
    }

    /// 当前文档正在等待首次 Markdown 解析完成时，返回开始等待的时刻（供 [`App::holding_frame`] 使用）。
    pub(in crate::app) fn markdown_holding_first_parse(
        &self,
        id: DocumentId,
    ) -> Option<web_time::Instant> {
        if self.settings.standalone || self.settings.open {
            return None;
        }
        self.markdown_shown_area()?;
        let md = &self.preview.markdown;
        let (doc, since) = md.first_parse_since?;
        (doc == id
            && md.session.doc_id == Some(id)
            && md.session.parsed.is_none()
            && md.failed.is_none()
            && md.pending.is_some())
        .then_some(since)
    }

    /// Whether single newlines render as visible breaks in Markdown views and exports.
    pub(in crate::app) fn markdown_preserve_line_breaks(&self) -> bool {
        self.config.markdown_preserve_line_breaks != Some(false)
    }

    pub(crate) fn markdown_strict_mode_on(&self) -> bool {
        self.config.markdown_strict_mode == Some(true)
    }

    pub(crate) fn markdown_front_matter_view(&self) -> plinth_config::FrontMatterView {
        self.config.markdown_front_matter_view.unwrap_or_default()
    }

    pub(crate) fn markdown_hide_empty_front_matter_on(&self) -> bool {
        self.config.markdown_hide_empty_front_matter == Some(true)
    }

    pub(crate) fn markdown_bullet_marker(&self) -> plinth_config::BulletMarker {
        self.config.markdown_bullet_marker.unwrap_or_default()
    }

    pub(crate) fn markdown_ext_highlight_on(&self) -> bool {
        self.config.markdown_ext_highlight != Some(false)
    }

    pub(crate) fn markdown_ext_super_sub_on(&self) -> bool {
        self.config.markdown_ext_super_sub != Some(false)
    }

    pub(crate) fn markdown_ext_wiki_links_on(&self) -> bool {
        self.config.markdown_ext_wiki_links != Some(false)
    }

    pub(crate) fn markdown_ext_footnotes_on(&self) -> bool {
        self.config.markdown_ext_footnotes != Some(false)
    }

    pub(crate) fn markdown_ext_callouts_on(&self) -> bool {
        self.config.markdown_ext_callouts != Some(false)
    }

    pub(crate) fn markdown_ext_comments_on(&self) -> bool {
        self.config.markdown_ext_comments != Some(false)
    }

    pub(crate) fn markdown_code_word_wrap_on(&self) -> bool {
        self.config.markdown_code_word_wrap != Some(false)
    }

    pub(crate) fn markdown_math_enabled_on(&self) -> bool {
        self.config.markdown_math_enabled != Some(false)
    }

    pub(crate) fn markdown_math_single_dollar_on(&self) -> bool {
        self.config.markdown_math_single_dollar != Some(false)
    }

    pub(crate) fn markdown_math_latex_delimiters_on(&self) -> bool {
        self.config.markdown_math_latex_delimiters != Some(false)
    }

    pub(crate) fn markdown_task_strikethrough_on(&self) -> bool {
        self.config.markdown_task_strikethrough != Some(false)
    }

    pub(crate) fn markdown_ext_emoji_on(&self) -> bool {
        self.config.markdown_ext_emoji != Some(false)
    }

    pub(crate) fn markdown_ext_autolink_on(&self) -> bool {
        self.config.markdown_ext_autolink != Some(false)
    }

    pub(crate) fn markdown_ext_toc_on(&self) -> bool {
        self.config.markdown_ext_toc != Some(false)
    }

    pub(crate) fn markdown_table_horizontal_scroll_on(&self) -> bool {
        self.config.markdown_table_horizontal_scroll != Some(false)
    }

    pub(crate) fn markdown_math_align(&self) -> plinth_config::MathAlign {
        self.config.markdown_math_align.unwrap_or_else(|| {
            match self.theme_variant().style.math.align {
                Some(plinth_theme::MathAlign::Left) => plinth_config::MathAlign::Left,
                _ => plinth_config::MathAlign::Center,
            }
        })
    }

    pub(crate) fn markdown_mermaid_enabled_on(&self) -> bool {
        self.config.markdown_mermaid_enabled != Some(false)
    }

    pub(crate) fn markdown_diagram_collapse_tall_on(&self) -> bool {
        self.config.markdown_diagram_collapse_tall != Some(false) || self.collapse_tall_blocks_on()
    }

    pub(crate) fn collapse_tall_blocks_on(&self) -> bool {
        self.config.markdown_collapse_tall_blocks == Some(true)
    }

    pub(crate) fn markdown_parse_options(&self) -> markdown::ParseOptions {
        markdown::ParseOptions {
            show_marker_spaces: !self.markdown_strict_mode_on(),
            ..self.markdown_export_options()
        }
    }

    pub(crate) fn markdown_export_options(&self) -> markdown::ParseOptions {
        markdown::ParseOptions {
            preserve_line_breaks: self.markdown_preserve_line_breaks(),
            strict_mode: self.markdown_strict_mode_on(),
            show_marker_spaces: false,
            highlight: self.markdown_ext_highlight_on(),
            super_sub: self.markdown_ext_super_sub_on(),
            wiki_links: self.markdown_ext_wiki_links_on(),
            footnotes: self.markdown_ext_footnotes_on(),
            callouts: self.markdown_ext_callouts_on(),
            comments: self.markdown_ext_comments_on(),
            math_enabled: self.markdown_math_enabled_on(),
            math_single_dollar: self.markdown_math_single_dollar_on(),
            math_latex_delimiters: self.markdown_math_latex_delimiters_on(),
            emoji: self.markdown_ext_emoji_on(),
            autolink: self.markdown_ext_autolink_on(),
            toc: self.markdown_ext_toc_on(),
        }
    }

    /// 实时 Markdown 编辑时是否自动配对行内成对定界符（`markdown.autoPair`，默认开启）。
    pub(in crate::app) fn markdown_auto_pair(&self) -> bool {
        self.config.markdown_auto_pair != Some(false)
    }

    /// 是否将英文直引号自动转为弯引号（`markdown.smartQuotes`，默认关闭）。
    pub(in crate::app) fn smart_quotes(&self) -> bool {
        self.config.markdown_smart_quotes == Some(true)
    }

    /// 是否将 `--` / `---` 自动转为破折号（`markdown.smartDashes`，默认关闭）。
    pub(in crate::app) fn smart_dashes(&self) -> bool {
        self.config.markdown_smart_dashes == Some(true)
    }

    /// 是否将 `(c)`、`->` 等短序列自动替换为对应排版符号（`markdown.textReplacements`，默认关闭）。
    pub(in crate::app) fn text_replacements(&self) -> bool {
        self.config.markdown_text_replacements == Some(true)
    }

    /// 输入英文时是否自动更正常见拼写错误（`markdown.spellAutoCorrect`，默认关闭）。
    pub(in crate::app) fn spell_auto_correct(&self) -> bool {
        self.config.markdown_spell_auto_correct == Some(true)
    }

    /// 当前标签显示 Markdown 预览且解析结果落后于文字时，在后台解析最新的文字。
    ///
    /// 不再显示预览时释放预览占用的内存，见 [`MarkdownPreview::reset`]。
    ///
    /// 编辑器核心 · 解析调度：每次绘制前检查版本。后台解析读取原文快照，不写回文档；
    /// 输入赶在结果之前时，光标所在块仍可参考当前原文即时排版。
    pub(crate) fn advance_markdown(&mut self) {
        self.advance_markdown_with_since(None);
    }

    fn advance_markdown_with_since(&mut self, hold_since: Option<web_time::Instant>) {
        let shown = self.markdown_shown_area().is_some();
        let Some(doc) = self.editor.active().filter(|_| shown) else {
            if self.preview.markdown.session.doc_id.is_some() {
                self.preview.markdown.reset(None, None);
                self.hits.suggest.clear();
                self.hits.suggest_token = None;
            }
            return;
        };
        let (id, revision, path) = (doc.id, doc.revision, doc.path.clone());
        let live = self.markdown_live();
        let html = doc.preview_kind() == Some(PreviewKind::Html);
        let opts = self.markdown_parse_options();
        let mut restore_folds_for = None;
        let mut persist_folds_for = None;
        let md = &mut self.preview.markdown;
        if md.session.doc_id != Some(id) {
            md.reset(Some(id), path.clone());
            md.set_parse_options(opts);
            self.hits.suggest.clear();
            self.hits.suggest_token = None;
            restore_folds_for = path;
        } else {
            if md.doc_path != path {
                if let Some(new_path) = path.as_ref()
                    && md.property_expanded.contains(&id)
                {
                    md.path_property_expanded.insert(new_path.clone());
                }
                md.doc_path = path.clone();
                if path.is_some() && md.session.folds.contains_doc(id) {
                    persist_folds_for = Some(id);
                }
            }
            md.set_parse_options(opts);
        }
        if let Some(p) = restore_folds_for.as_deref() {
            self.restore_doc_heading_folds(id, p);
        }
        if let Some(fold_id) = persist_folds_for {
            self.persist_doc_heading_folds(fold_id);
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        let md = &mut self.preview.markdown;
        if md.is_checked(doc) {
            return;
        }
        if self.parse_markdown_inline() || self.preview.markdown.pending.is_some() {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        let md = &mut self.preview.markdown;
        if let Some(kind) = doc.unsupported.clone().filter(|u| u.reads_as_markdown()) {
            let Some(path) = doc.path.clone() else {
                return;
            };
            md.pending = Some(revision);
            if md.session.parsed.is_none() && md.first_parse_since.is_none_or(|(s, _)| s != id) {
                md.first_parse_since =
                    Some((id, hold_since.unwrap_or_else(web_time::Instant::now)));
            }
            let (sender, proxy) = (md.sender.clone(), self.link.proxy.clone());
            plinth_editor::background::spawn(move || {
                let result = match kind {
                    plinth_editor::Unsupported::Epub => {
                        plinth_preview::epub::load(&path).map(|b| {
                            let contents = Some(Arc::from(b.contents));
                            (
                                markdown::parse_with_options(&b.markdown, opts),
                                b.media,
                                contents,
                            )
                        })
                    }
                    plinth_editor::Unsupported::DocxXml => {
                        plinth_preview::docxml::load(&path).map(|c| {
                            (
                                markdown::parse_with_options(&c.markdown, opts),
                                c.media,
                                None,
                            )
                        })
                    }
                    _ => plinth_preview::docx::load(&path).map(|c| {
                        (
                            markdown::parse_with_options(&c.markdown, opts),
                            c.media,
                            None,
                        )
                    }),
                };
                if sender.send(Done::Converted(id, revision, result)).is_ok()
                    && let Some(proxy) = proxy
                {
                    let _ = proxy.send_event(BackgroundJob::ImageReady.into());
                }
            });
            return;
        }
        // 克隆 rope 只增加一个引用；拼接整段文字（16 MB 的文件需要数毫秒）在后台进行。
        let Some(rope) = doc.text().rope().cloned() else {
            return;
        };
        let edit = if live { md.editing_end(doc) } else { None };
        // 阅读标签的原文不在文档的文本中。
        let reading = match &doc.reading {
            Some(plinth_editor::Reading::Ready(text)) => Some(Arc::clone(text)),
            _ => None,
        };
        // 非可编辑预览（只读、分栏、阅读标签）在首次切换且体积较小时同样同步解析，
        // 保证当帧即可直接绘制完整内容，不闪出空白帧。
        let bytes = reading
            .as_ref()
            .map_or_else(|| rope.len_bytes(), |text| text.len());
        if !html
            && md.session.parsed.is_none()
            && md.cost.is_none()
            && bytes <= INLINE_FIRST_PARSE_BYTES
        {
            let started = web_time::Instant::now();
            let text = reading.map_or_else(|| rope.to_string(), |text| text.to_string());
            let parsed = crate::frame_log::time_parse(|| markdown::parse_with_options(&text, opts));
            md.commit_parsed(revision, Some(parsed), Some(started.elapsed()));
            return;
        }
        md.pending = Some(revision);
        if md.session.parsed.is_none() && md.first_parse_since.is_none_or(|(s, _)| s != id) {
            md.first_parse_since = Some((id, hold_since.unwrap_or_else(web_time::Instant::now)));
        }
        let (sender, proxy) = (md.sender.clone(), self.link.proxy.clone());
        let html_path = md.doc_path.as_ref().filter(|_| html).cloned();
        let encoding = doc.encoding;
        let disk_bytes = markdown_budget::disk_bytes(bytes, encoding);
        let bounded = !html && reading.is_none() && disk_bytes as u64 > plinth_editor::LARGE_FILE;
        let scope = bounded.then(|| Arc::downgrade(md.large_parse.insert(Arc::new(()))));
        plinth_editor::background::spawn(move || {
            let cancelled = || scope.as_ref().is_some_and(|s| s.strong_count() == 0);
            let started = web_time::Instant::now();
            let publish = |parsed, budget| {
                if !cancelled()
                    && sender
                        .send(Done::Parsed(
                            id,
                            revision,
                            opts,
                            parsed,
                            budget,
                            started.elapsed(),
                        ))
                        .is_ok()
                    && let Some(proxy) = proxy
                {
                    let _ = proxy.send_event(BackgroundJob::ImageReady.into());
                }
            };
            // 超大粘贴和撤销也可能越过大小上限，先检查再拼接全文。
            if cancelled() || (bounded && disk_bytes > markdown_budget::MAX_BYTES) {
                publish(None, None);
                return;
            }
            let text = reading.map_or_else(|| rope.to_string(), |text| text.to_string());
            let budget = if bounded {
                let Some(budget) = markdown_budget::Budget::scan(&text, encoding, cancelled) else {
                    publish(None, None);
                    return;
                };
                Some(budget)
            } else {
                None
            };
            let parsed = if html {
                parse_html_preview(&text, html_path.as_deref())
            } else if let Some(at) = edit {
                markdown::parse_for_editing(&text, opts, at)
            } else {
                markdown::parse_with_options(&text, opts)
            };
            // 列表和引用可以跨空行，原文预检不能确定最终的单块大小。
            let fits = !bounded
                || (parsed.blocks.len() <= markdown_budget::MAX_BLOCKS
                    && parsed
                        .ranges
                        .iter()
                        .all(|r| r.len() <= markdown_budget::MAX_RUN_BYTES));
            publish(fits.then_some(parsed), budget);
        });
    }

    /// 可编辑的预览中解析结果落后于文字时，在界面线程上解析最新的文字，返回是否已解析。
    ///
    /// 优先同步重解析受影响的小窗口。全文解析也受体积限制，超限交给 `advance_markdown` 调度。
    /// 同步提交新结构时，正在后台解析的旧版本作废。
    pub(crate) fn parse_markdown_inline(&mut self) -> bool {
        self.parse_markdown_now(ParseDemand::Preview)
    }

    /// 命令需要当前结构才能决定光标落点或写入内容。已有后台任务时只借用一个
    /// 小窗口，不等线程、不复制共享树；无法证明时保留原有的原文映射路径。
    pub(in crate::app) fn prepare_markdown_command(&mut self) {
        self.parse_markdown_now(ParseDemand::Command);
    }

    fn parse_markdown_now(&mut self, demand: ParseDemand) -> bool {
        if !self.markdown_live() {
            return false;
        }
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let (id, revision) = (doc.id, doc.revision);
        let opts = self.markdown_parse_options();
        let md = &mut self.preview.markdown;
        if md.session.doc_id != Some(id) {
            return false;
        }
        md.set_parse_options(opts);
        if md.is_checked(doc) {
            return true;
        }
        let delayed = md.pending.is_some() || md.cost.is_some_and(|cost| cost > INLINE_PARSE);
        // 时序回放延迟的是预览队列。命令仍按实际慢解析时的窗口限制执行，
        // 即使在本次编辑与下一次调度之间（如刚撤销）也不可读取旧几何。
        #[cfg(test)]
        let delayed = if md.background_only {
            if demand == ParseDemand::Preview {
                return false;
            }
            true
        } else {
            delayed
        };
        let pending_command = demand == ParseDemand::Command && delayed;
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let bytes = rope.len_bytes();
        if pending_command
            && (rope.len_lines() > markdown_budget::MAX_LINES
                || md.session.parsed.as_ref().is_none_or(|tree| {
                    Arc::strong_count(tree) != 1
                        || tree.blocks.len() > markdown_budget::MAX_BLOCKS
                        || tree.leaves.len() > markdown_budget::MAX_LINES
                }))
        {
            return false;
        }
        let budget_edit = if markdown_budget::disk_bytes(bytes, doc.encoding) as u64
            > plinth_editor::LARGE_FILE
        {
            let Some(edit) = md.local_budget(doc, rope) else {
                return false;
            };
            Some(edit)
        } else {
            None
        };
        let local_window_bytes = if pending_command || bytes > INLINE_PARSE_BYTES {
            LARGE_DOC_LOCAL_REPARSE_WINDOW_BYTES
        } else {
            INLINE_PARSE_BYTES
        };
        let active = md.editing_end(doc);
        let edit = md
            .session
            .checked_revision
            .and_then(|previous| doc.byte_edit_since(previous));
        let incremental_ok = crate::frame_log::time_parse(|| {
            // 局部解析在改动右端识别临时语法。先写末尾再改前段时，
            // 这个边界不再代表最后一次输入，改走同一预算内的整篇解析。
            if let Some((old_edit, new_edit)) = edit
                && active == Some(new_edit.end)
            {
                let allow_clone = !pending_command
                    && md
                        .session
                        .parsed
                        .as_ref()
                        .is_some_and(|parsed| parsed.len <= INLINE_PARSE_BYTES);
                md.session.reparse(
                    rope,
                    plinth_richtext::ByteOffset::range(old_edit),
                    plinth_richtext::ByteOffset::range(new_edit),
                    local_window_bytes,
                    allow_clone,
                )
            } else {
                false
            }
        });
        if incremental_ok {
            if budget_edit.is_some()
                && md
                    .session
                    .parsed
                    .as_ref()
                    .is_some_and(|p| p.blocks.len() > markdown_budget::MAX_BLOCKS)
            {
                // reparse 原位更新了树，不能再用旧修订号解释其中的范围。
                md.session.parsed = None;
                md.session.invalidate_parsed();
                return false;
            }
            if let (Some(budget), Some(edit)) = (&mut md.large_budget, budget_edit) {
                budget.commit(edit);
            } else {
                md.large_budget = None;
            }
            md.commit_reparse(revision);
            return true;
        }
        // 空笔记没有可供增量替换的正文块。首个短输入沿用首屏同步解析，
        // 避免空文档的一次慢解析让首帧仍显示空白。大段粘贴仍走原预算。
        let first_small = match md.session.parsed.as_deref() {
            None => md.cost.is_none() && bytes <= INLINE_FIRST_PARSE_BYTES,
            Some(previous) => {
                previous.blocks.is_empty()
                    && previous.len <= LARGE_DOC_LOCAL_REPARSE_WINDOW_BYTES
                    && bytes <= LARGE_DOC_LOCAL_REPARSE_WINDOW_BYTES
            }
        };
        // 跨块语法、多处改动都可能无法作单段增量替换。若整篇仍在命令的
        // 小窗口内，用当前原文重建，避免下一次导航沿用旧行高或旧块归属。
        let in_budget = if pending_command {
            bytes <= local_window_bytes
        } else {
            bytes <= INLINE_PARSE_BYTES
                && (first_small || md.cost.is_some_and(|c| c <= INLINE_PARSE))
        };
        if !in_budget {
            return false;
        }
        let started = web_time::Instant::now();
        let parsed = crate::frame_log::time_parse(|| {
            let text = rope.to_string();
            match active {
                Some(at) => markdown::parse_for_editing(&text, opts, at),
                None => markdown::parse_with_options(&text, opts),
            }
        });
        md.commit_parsed(revision, Some(parsed), Some(started.elapsed()));
        true
    }

    /// 接收后台完成的解析结果和图片。
    pub(crate) fn poll_markdown(&mut self) {
        let mut changed = false;
        let mut converted = false;
        let mut book = None;
        let now = web_time::Instant::now();
        while let Ok(done) = self.preview.markdown.receiver.try_recv() {
            let md = &mut self.preview.markdown;
            match done {
                Done::Parsed(id, revision, opts, parsed, budget, cost)
                    if opts == md.session.parse_options() =>
                {
                    if md.session.doc_id != Some(id) || md.pending != Some(revision) {
                        continue;
                    }
                    if md.large_parse.is_some()
                        && !self.editor.active().is_some_and(|doc| {
                            doc.id == id
                                && doc.revision == revision
                                && doc.preview_kind() == Some(PreviewKind::Markdown)
                                && doc.preview_mode() != PreviewMode::Source
                        })
                    {
                        md.cancel_parse();
                        changed = true;
                        continue;
                    }
                    if let Some(parsed) = parsed {
                        md.commit_parsed(revision, Some(parsed), Some(cost));
                        md.large_budget = budget;
                    } else {
                        // 只切当前标签，保留原 Rope、撤销栈和用户的默认视图。
                        md.cancel_parse();
                        md.building = None;
                        self.set_preview_mode(PreviewMode::Source);
                        self.flash(t!("preview-markdown-large-source"));
                    }
                }
                Done::Parsed(..) => {}
                Done::Converted(id, revision, result) => {
                    if md.session.doc_id != Some(id) || md.pending != Some(revision) {
                        continue;
                    }
                    converted = true;
                    md.forget_images();
                    md.images.clear_embedded();
                    match result {
                        Ok((parsed, media, contents)) => {
                            // 本次打开后尚未滚动过的书，排版后回到记下的阅读位置。
                            let path = self.editor.active().and_then(|d| d.path.clone());
                            if contents.is_some() {
                                book = path.map(|p| (p, !md.scrolls.contains_key(&id)));
                            }
                            md.contents = contents;
                            let doc = self.editor.active().and_then(|d| d.path.as_deref());
                            let embedded = media
                                .into_iter()
                                .filter_map(|(url, bytes)| {
                                    Some((image_path(doc, &url, false)?, bytes))
                                })
                                .collect();
                            md.images.replace_embedded(embedded);
                            md.failed = None;
                            md.commit_parsed(revision, Some(parsed), None);
                        }
                        Err(reason) => {
                            md.failed = Some(reason);
                            md.commit_parsed(revision, None, None);
                        }
                    }
                }
                Done::Loaded(path, scope, result) => {
                    // 读取期间图片已作废（切换了文档或联网设置变化），丢弃结果。
                    if scope.strong_count() == 0 || !md.images.finish_load(path, result, now) {
                        continue;
                    }
                    if !md.images.ready_to_relayout(now) {
                        continue;
                    }
                }
                Done::Drawn(path, target, result) => {
                    if !md.images.finish_request(&path, &target, result) {
                        continue;
                    }
                }
                Done::ViewerLoaded(path, result) => self.finish_viewer_image_load(&path, result),
                Done::ViewerThumbLoaded(path, edge, result) => {
                    self.finish_viewer_thumb_load(&path, edge, result)
                }
            }
            changed = true;
        }
        // EPUB 的目录随转换结果送到，大纲重新列出。
        if converted {
            self.outline_source_changed();
        }
        if let Some((path, fresh)) = book {
            self.begin_book(path, fresh);
        }
        if changed {
            self.request_redraw();
        }
    }

    /// 检查被合批或打字延后的图片加载队列是否到达触发重排的时刻。
    pub(in crate::app) fn markdown_image_tick(
        &mut self,
        now: web_time::Instant,
    ) -> Option<web_time::Instant> {
        let due = self.preview.markdown.images.relayout_due()?;
        if now >= due {
            self.request_redraw();
            None
        } else {
            Some(due)
        }
    }
}

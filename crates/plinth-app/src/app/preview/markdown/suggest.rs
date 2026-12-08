//! Markdown 中补全链接和图片的地址：在 `](` 之后输入时，在光标下方列出打开的目录里的文件，
//! 按已输入的文字筛选（打分与快速打开相同），图片只列出图片，选中后写入相对文档的路径；地址
//! 以 `#` 开头时列出本文的标题，写入锚点。
//!
//! 在行首或空白之后输入 `/` 时列出写作命令（见 `slash`）。
//!
//! 输入的文字仍写入文档，列表只处理 ↑↓、回车、Tab 和 Esc。文件来自快速打开的文件表，不另外
//! 遍历磁盘。

use plinth_preview::markdown::Alert;
use plinth_preview::markdown::paragraph::{Target, WikiTarget};
use winit::keyboard::Key;

use super::*;

/// 列出的文件最多几个。
pub(crate) const SUGGEST_ROWS: usize = 8;
/// 列表最多显示的行数；项数更多时可以滚动。
pub(crate) const SUGGEST_VISIBLE: usize = 10;
/// 往光标前看多少个字找 `](`：地址写在一行里，很长的一行不必整行读出。
const LOOK_BACK: usize = 512;

/// 列出的一项。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Hit {
    /// 文件：在文件表中的路径（相对打开的目录，见 `IndexedFile`）和绝对路径。
    File(String, PathBuf),
    /// 相对路径中下一级目录及尚未完成的地址。
    Directory { name: String, insert: String },
    /// 本文的标题：级别、文字和锚点。
    Heading(u8, String, String),
    /// 写作命令。
    Command(super::slash::Slash),
    /// 扩展提供的 `/` 片段。
    Snippet {
        title: String,
        body: String,
        inline: bool,
        extension: String,
    },
    /// 代码块语言：信息字符串中写入的标识、显示名称、用于图标的示例文件名。
    Language {
        id: String,
        name: String,
        icon_ext: String,
    },
    /// 双链笔记：显示标题、写入 `[[…]]` 的最短目标与所在相对目录。
    WikiNote {
        title: String,
        insert: String,
        dir: String,
    },
    /// Callout 提示块类型或转为普通引用（`None`）。
    Callout(Option<Alert>),
}

/// 补全的对象：链接地址、双链、Callout 类型、代码块语言或 `/` 之后的命令名。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Link(Target),
    WikiLink(WikiTarget),
    Callout,
    Command,
    CodeLanguage,
}

use plinth_richtext::{
    CharOffset, LiveKey,
    overlay::{
        ActiveOverlay, ControlOverlay, ControlSession, OverlayEpoch, OverlayKeyMask, TriggerId,
        route_overlay_key,
    },
};

/// 补全地址的状态。
#[derive(Default)]
pub(crate) struct Suggest {
    /// 正在补全的内容：文档、开头的位置（字符偏移）和补全的对象。
    pub(crate) at: Option<(DocumentId, usize, Kind)>,
    pub(crate) token: Option<(OverlayEpoch, TriggerId)>,
    /// 由点击代码块语言徽标打开时固定的锚点矩形（窗口坐标）。
    pub(crate) anchor: Option<plinth_render::Rect>,
    /// 列出的各项，最多 [`SUGGEST_ROWS`] 个。
    pub(crate) hits: Vec<Hit>,
    /// 选中的一项。
    pub(crate) selected: usize,
    /// 算出 `hits` 时的依据：已输入的地址和文件表的文件数；变了才重新筛选。
    basis: Option<(String, usize)>,
    /// 按 Esc 关掉的地址：光标离开这个地址之前不再列出。
    dismissed: Option<(DocumentId, usize)>,
    /// 上一次看到的文档版本：版本变了（在输入）才打开列表，只移动光标不打开。
    seen: Option<(DocumentId, u64)>,
    /// 最近选过的代码块语言 id，最近的在前。
    pub(crate) recent_languages: Vec<String>,
    /// 列表显示的第一项：项数多于可见行数时可以滚动，用键盘换选中项时随之滚动。
    pub(crate) first: usize,
    /// 滚轮累计的、不足一行的位移（逻辑像素）。
    wheel: f32,
}

impl App {
    pub(in crate::app) fn clear_markdown_trigger(&mut self) {
        let md = &mut self.preview.markdown;
        let suggest = &mut md.suggest;
        if let Some((doc, start, _)) = suggest.at.take() {
            suggest.dismissed = Some((doc, start));
        }
        suggest.seen = self.editor.active().map(|doc| (doc.id, doc.revision));
        suggest.anchor = None;
        suggest.token = None;
        self.hits.suggest_card = None;
        self.hits.suggest_token = None;
        if matches!(md.session.overlays.active, ActiveOverlay::Trigger(_)) {
            md.session
                .dispatch(plinth_richtext::SessionInput::DismissOverlay);
        }
    }

    pub(in crate::app) fn activate_markdown_control(
        &mut self,
        kind: ControlOverlay,
        keep_block_selection: bool,
    ) {
        self.clear_markdown_trigger();
        let Some(doc) = self.editor.active().map(|doc| doc.id) else {
            return;
        };
        let md = &mut self.preview.markdown;
        md.table_selection = None;
        if !keep_block_selection {
            md.blocks.clear_selection();
        }
        md.session
            .overlays
            .activate(ActiveOverlay::Control(ControlSession { doc, kind }));
    }

    fn clear_inactive_markdown_control(&mut self) {
        let state = &mut self.preview.markdown.session.overlays;
        let ActiveOverlay::Control(control) = &state.active else {
            return;
        };
        let open = match control.kind {
            ControlOverlay::Menu => self.overlays.context_menu.is_some(),
            ControlOverlay::Picker => self.overlays.picker.open,
        };
        if !open {
            state.activate(ActiveOverlay::None);
        }
    }

    /// 每帧绘制之前调用：光标在链接地址里输入时列出文件，离开地址时收起。
    pub(in crate::app) fn track_suggest(&mut self) {
        self.clear_inactive_markdown_control();
        if matches!(
            self.preview.markdown.session.overlays.active,
            ActiveOverlay::Control(_)
        ) {
            return;
        }
        let selection_overlay = if let Some(selection) = self.active_table_selection() {
            Some(ActiveOverlay::TableSelection(selection.doc))
        } else {
            self.active_block_selection()
                .map(|selection| ActiveOverlay::BlockSelection(selection.doc))
        };
        if let Some(overlay) = selection_overlay {
            self.clear_markdown_trigger();
            self.preview.markdown.session.overlays.activate(overlay);
            return;
        }
        if matches!(
            self.preview.markdown.session.overlays.active,
            ActiveOverlay::TableSelection(_) | ActiveOverlay::BlockSelection(_)
        ) {
            self.preview
                .markdown
                .session
                .overlays
                .activate(ActiveOverlay::None);
        }
        let now = self
            .editor
            .active()
            .filter(|doc| doc.readonly_reason().is_none())
            .map(|d| (d.id, d.revision));
        if now.is_none()
            || self
                .preview
                .markdown
                .suggest
                .at
                .is_some_and(|(id, _, _)| now.is_none_or(|(current, _)| current != id))
        {
            self.clear_markdown_trigger();
        }
        if self.focus != Focus::Editor {
            return;
        }
        let suggest = &mut self.preview.markdown.suggest;
        // 列表关着、文档也没改：不必读光标前的文字。
        if suggest.at.is_none() && suggest.dismissed.is_none() && suggest.seen == now {
            return;
        }
        if self
            .editor
            .active()
            .is_some_and(|doc| doc.readonly_reason().is_some())
        {
            return;
        }
        let Some((id, revision, start, kind, query)) = self.suggest_context() else {
            self.clear_markdown_trigger();
            let suggest = &mut self.preview.markdown.suggest;
            (suggest.dismissed, suggest.seen) = (None, now);
            return;
        };
        let suggest = &mut self.preview.markdown.suggest;
        // 同一个文档的版本变了才算在输入；换到另一个文档不算。
        let typed = suggest
            .seen
            .is_some_and(|(seen, old)| seen == id && old != revision);
        suggest.seen = Some((id, revision));
        if suggest.dismissed == Some((id, start)) {
            return;
        }
        let same = suggest.at == Some((id, start, kind));
        if !same && !typed {
            self.clear_markdown_trigger();
            return;
        }
        if !same {
            (suggest.at, suggest.anchor, suggest.selected, suggest.basis) =
                (Some((id, start, kind)), None, 0, None);
            if matches!(kind, Kind::Link(Target::File | Target::Image)) {
                self.prepare_index();
            } else if matches!(kind, Kind::WikiLink(WikiTarget::Note)) {
                self.prepare_index();
                self.ensure_note_links();
            }
        }
        let md = &mut self.preview.markdown;
        md.suggest.token = Some(md.session.overlays.trigger(id, revision, CharOffset(start)));
        let basis = (query, self.overlays.picker.index.len());
        let old = self.preview.markdown.suggest.basis.as_ref();
        if old == Some(&basis) {
            return;
        }
        // 输入变了时回到第一项：重新排过的列表里原来那一行是另一个文件。
        let refiltered = old.is_some_and(|(query, _)| *query != basis.0);
        let hits = match kind {
            Kind::Command => {
                let mut hits: Vec<Hit> = super::slash::command_hits(&basis.0)
                    .into_iter()
                    .map(Hit::Command)
                    .collect();
                if self.extensions_enabled() && !self.extensions.snippets.is_empty() {
                    let q = basis.0.to_lowercase();
                    for snip in &self.extensions.snippets {
                        let matched = q.is_empty()
                            || snip.title.to_lowercase().contains(&q)
                            || snip.id.to_lowercase().contains(&q)
                            || snip
                                .keywords
                                .iter()
                                .any(|kw| kw.to_lowercase().contains(&q));
                        if matched {
                            hits.push(Hit::Snippet {
                                title: snip.title.clone(),
                                body: snip.body.clone(),
                                inline: snip.inline,
                                extension: snip.extension_id.clone(),
                            });
                        }
                    }
                }
                hits
            }
            Kind::CodeLanguage => self.language_hits(&basis.0),
            Kind::Callout => self.callout_hits(&basis.0, false),
            Kind::WikiLink(WikiTarget::Note) => self.wiki_note_hits(&basis.0),
            Kind::Link(Target::Anchor) | Kind::WikiLink(WikiTarget::Heading) => {
                self.heading_hits(&basis.0)
            }
            Kind::Link(link) => self.file_hits(&basis.0, link == Target::Image),
        };
        let suggest = &mut self.preview.markdown.suggest;
        let selected = if refiltered { 0 } else { suggest.selected };
        suggest.selected = selected.min(hits.len().saturating_sub(1));
        if refiltered {
            suggest.first = 0;
        }
        (suggest.hits, suggest.basis) = (hits, Some(basis));
    }

    /// 返回匹配 `query` 的代码块语言（含 Mermaid 与纯文本）；`query` 为空时把纯文本放首位
    /// （保证敲 ```` ``` ```` 后直接回车仍建立普通代码块），随后列出最近使用与其余语言。
    fn language_hits(&self, query: &str) -> Vec<Hit> {
        let plain_label = t!("preview-markdown-code-plain").to_owned();
        let recent = &self.preview.markdown.suggest.recent_languages;
        let mut entries: Vec<(&str, &str, String, &[&str])> = plinth_syntax::languages()
            .iter()
            .map(|l| {
                let icon_ext = l
                    .extensions
                    .first()
                    .map(|e| format!("a.{e}"))
                    .or_else(|| l.file_names.first().map(|f| (*f).to_owned()))
                    .unwrap_or_else(|| "a.txt".to_owned());
                (l.id, l.name, icon_ext, l.extensions)
            })
            .collect();
        entries.push(("mermaid", "Mermaid", "a.md".to_owned(), &["mmd", "mermaid"]));

        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            let mut hits = Vec::with_capacity(entries.len() + 1);
            hits.push(Hit::Language {
                id: String::new(),
                name: plain_label,
                icon_ext: "a.txt".to_owned(),
            });
            for used in recent {
                if let Some((id, name, icon_ext, _)) = entries.iter().find(|e| e.0 == used.as_str())
                {
                    hits.push(Hit::Language {
                        id: (*id).to_owned(),
                        name: (*name).to_owned(),
                        icon_ext: icon_ext.clone(),
                    });
                }
            }
            for (id, name, icon_ext, _) in entries {
                if !recent.iter().any(|u| u == id) {
                    hits.push(Hit::Language {
                        id: id.to_owned(),
                        name: name.to_owned(),
                        icon_ext,
                    });
                }
            }
            return hits;
        }

        let resolved = plinth_syntax::resolve_fence(&q).map(|l| l.id);
        let mut scored: Vec<(u8, usize, String, Hit)> = Vec::new();
        for (id, name, icon_ext, exts) in entries {
            let name_lower = name.to_ascii_lowercase();
            let rank = if id == q || resolved == Some(id) {
                0
            } else if id.starts_with(&q) || name_lower.starts_with(&q) {
                1
            } else if exts.iter().any(|e| e.starts_with(&q)) {
                2
            } else if id.contains(&q)
                || name_lower.contains(&q)
                || exts.iter().any(|e| e.contains(&q))
            {
                3
            } else {
                continue;
            };
            let recency = recent.iter().position(|u| u == id).unwrap_or(usize::MAX);
            scored.push((
                rank,
                recency,
                name_lower,
                Hit::Language {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    icon_ext,
                },
            ));
        }

        let plain_lower = plain_label.to_lowercase();
        let plain_rank = if q == "text" || q == "plain" {
            Some(0)
        } else if "plain text".starts_with(&q) || plain_lower.starts_with(&q) {
            Some(1)
        } else if "plain text".contains(&q) || plain_lower.contains(&q) {
            Some(3)
        } else {
            None
        };
        if let Some(rank) = plain_rank {
            scored.push((
                rank,
                usize::MAX,
                plain_lower,
                Hit::Language {
                    id: String::new(),
                    name: plain_label,
                    icon_ext: "a.txt".to_owned(),
                },
            ));
        }

        scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        scored.into_iter().map(|(_, _, _, hit)| hit).collect()
    }

    /// 返回匹配 `query` 的工作区 Markdown 笔记，用于 `[[WikiLink]]` 自动补全。
    fn wiki_note_hits(&mut self, query: &str) -> Vec<Hit> {
        let own = self.editor.active().and_then(|d| d.path.clone());
        let note_links = self.note_links.index.clone();
        let index = &mut self.overlays.picker.index;
        let matches: Vec<(String, PathBuf)> = (index.search(query).into_iter())
            .filter_map(|i| Some((index.file(i)?.path.to_owned(), index.absolute(i)?)))
            .filter(|(_, abs)| {
                Some(abs) != own.as_ref() && plinth_preview::markdown::is_markdown(abs)
            })
            .take(SUGGEST_ROWS)
            .collect();
        let stems: Vec<String> = matches
            .iter()
            .filter_map(|(_, abs)| abs.file_stem().and_then(|s| s.to_str()).map(str::to_owned))
            .collect();
        matches
            .into_iter()
            .filter_map(|(path, abs)| {
                let stem = abs.file_stem()?.to_str()?.to_owned();
                let dir = path
                    .rsplit_once('/')
                    .map_or_else(String::new, |(d, _)| d.to_owned());
                let unique = note_links.as_ref().map_or_else(
                    || stems.iter().filter(|s| s.as_str() == stem).count() <= 1,
                    |idx| idx.is_unique_wiki_stem(&stem),
                );
                let without_ext = path.rfind('.').map_or(path.as_str(), |dot| &path[..dot]);
                let insert = if unique {
                    stem.clone()
                } else {
                    without_ext.to_owned()
                };
                Some(Hit::WikiNote {
                    title: stem,
                    insert,
                    dir,
                })
            })
            .collect()
    }

    /// 返回匹配 `query` 的 Callout 提示块选项；`include_plain` 为真时附带「转为普通引用」。
    fn callout_hits(&self, query: &str, include_plain: bool) -> Vec<Hit> {
        let q = query.trim().to_ascii_lowercase();
        let mut hits: Vec<Hit> = Alert::ALL
            .into_iter()
            .filter(|alert| {
                q.is_empty()
                    || alert.tag().to_ascii_lowercase().starts_with(&q)
                    || alert.title().to_ascii_lowercase().contains(&q)
            })
            .map(|alert| Hit::Callout(Some(alert)))
            .collect();
        if include_plain && (q.is_empty() || "quote".contains(&q) || "plain".contains(&q)) {
            hits.push(Hit::Callout(None));
        }
        hits
    }

    /// 点击 Callout 提示块标题（图标 + 标题）时弹出类型切换菜单（再次点击则收起）。
    pub(crate) fn open_callout_picker(
        &mut self,
        hint_byte: usize,
        button_rect: plinth_render::Rect,
    ) {
        let Some((doc_id, revision, current_alert, start_char, end_char)) =
            self.editor.active().and_then(|doc| {
                if doc.readonly_reason().is_some() {
                    return None;
                }
                let rope = doc.text().rope()?;
                let hint_line = rope.byte_to_line(hint_byte.min(rope.len_bytes()));
                let mut header = None;
                for l in (hint_line.saturating_sub(64)..=hint_line).rev() {
                    let text = super::writing::line_text(rope, l);
                    if let Some(parsed) = plinth_preview::markdown::paragraph::callout_header(&text)
                    {
                        header = Some((l, text, parsed));
                        break;
                    }
                    if plinth_preview::markdown::paragraph::quote_parts(&text).is_none() {
                        break;
                    }
                }
                let (line, line_str, header) = header?;
                let line_start = rope.line_to_char(line);
                let start_char = line_start + line_str[..header.marker.start + 2].chars().count();
                let end_char = line_start + line_str[..header.marker.end].chars().count();
                Some((doc.id, doc.revision, header.alert, start_char, end_char))
            })
        else {
            return;
        };
        if self.preview.markdown.suggest.at == Some((doc_id, start_char, Kind::Callout)) {
            self.clear_markdown_trigger();
            self.request_redraw();
            return;
        }
        self.focus = Focus::Editor;
        if let Some(doc) = self.editor.active_mut() {
            doc.collapse_selections();
            doc.selection = plinth_core::Selection::point(end_char);
        }
        if self.markdown_live() {
            self.start_live_editing();
        }
        let hits = self.callout_hits("", true);
        let selected = hits
            .iter()
            .position(|h| matches!(h, Hit::Callout(Some(alert)) if *alert == current_alert))
            .unwrap_or(0);
        let picker_len = self.overlays.picker.index.len();
        let suggest = &mut self.preview.markdown.suggest;
        suggest.at = Some((doc_id, start_char, Kind::Callout));
        suggest.token = Some(self.preview.markdown.session.overlays.trigger(
            doc_id,
            revision,
            CharOffset(start_char),
        ));
        suggest.anchor = Some(button_rect);
        suggest.dismissed = None;
        suggest.seen = Some((doc_id, revision));
        suggest.basis = Some((current_alert.tag().to_owned(), picker_len));
        suggest.hits = hits;
        suggest.selected = selected;
        suggest.first = 0;
        self.request_redraw();
    }

    /// 点击代码块右上角语言徽标时，在按钮下方弹出语言选择列表（再点一次则收起）。
    pub(crate) fn open_code_language_picker(
        &mut self,
        fence_byte: usize,
        button_rect: plinth_render::Rect,
    ) {
        let Some((doc_id, revision, current_query, start_char, end_char)) =
            self.editor.active().and_then(|doc| {
                if doc.readonly_reason().is_some() {
                    return None;
                }
                let rope = doc.text().rope()?;
                let line = rope.byte_to_line(fence_byte.min(rope.len_bytes()));
                let line_str = super::writing::line_text(rope, line);
                let span = plinth_preview::markdown::paragraph::fence_language_span(&line_str)?;
                let line_start = rope.line_to_char(line);
                let start_char = line_start + line_str[..span.start].chars().count();
                let end_char = line_start + line_str[..span.end].chars().count();
                let query = line_str[span].to_owned();
                Some((doc.id, doc.revision, query, start_char, end_char))
            })
        else {
            return;
        };
        if self.preview.markdown.suggest.at == Some((doc_id, start_char, Kind::CodeLanguage)) {
            self.clear_markdown_trigger();
            self.request_redraw();
            return;
        }
        self.focus = Focus::Editor;
        if let Some(doc) = self.editor.active_mut() {
            doc.collapse_selections();
            doc.selection = plinth_core::Selection::point(end_char);
        }
        if self.markdown_live() {
            self.start_live_editing();
        }
        let hits = self.language_hits("");
        let target_id = if current_query.is_empty() {
            ""
        } else if current_query.eq_ignore_ascii_case("mermaid") {
            "mermaid"
        } else {
            plinth_syntax::resolve_fence(&current_query)
                .map(|l| l.id)
                .unwrap_or(current_query.as_str())
        };
        let selected = hits
            .iter()
            .position(
                |h| matches!(h, Hit::Language { id, .. } if id.eq_ignore_ascii_case(target_id)),
            )
            .unwrap_or(0);
        let first = selected.saturating_sub(SUGGEST_VISIBLE / 2);
        let picker_len = self.overlays.picker.index.len();
        let suggest = &mut self.preview.markdown.suggest;
        suggest.at = Some((doc_id, start_char, Kind::CodeLanguage));
        suggest.token = Some(self.preview.markdown.session.overlays.trigger(
            doc_id,
            revision,
            CharOffset(start_char),
        ));
        suggest.anchor = Some(button_rect);
        suggest.dismissed = None;
        suggest.seen = Some((doc_id, revision));
        suggest.basis = Some((current_query, picker_len));
        suggest.hits = hits;
        suggest.selected = selected;
        suggest.first = first;
        self.request_redraw();
    }

    /// 返回打开的目录中匹配 `query` 的文件，不含当前文档；`image` 为真时只返回图片。
    fn file_hits(&mut self, query: &str, image: bool) -> Vec<Hit> {
        let own = self.editor.active().and_then(|d| d.path.clone());
        if query.starts_with("./") || query.starts_with("../") {
            let Some(base) = own
                .as_deref()
                .and_then(Path::parent)
                .or_else(|| self.editor.root())
            else {
                return Vec::new();
            };
            return relative_hits(base, own.as_deref(), query, image);
        }
        let index = &mut self.overlays.picker.index;
        (index.search(query).into_iter())
            .filter_map(|i| Some((index.file(i)?.path.to_owned(), index.absolute(i)?)))
            .filter(|(_, path)| {
                Some(path) != own.as_ref() && (!image || plinth_preview::image::is_image(path))
            })
            .take(SUGGEST_ROWS)
            .map(|(path, abs)| Hit::File(path, abs))
            .collect()
    }

    /// 返回本文中文字或锚点含有 `query`（不区分大小写）的标题。
    ///
    /// 预览已解析本文时取解析结果中的标题，否则只解析各行中的 ATX 标题。
    fn heading_hits(&self, query: &str) -> Vec<Hit> {
        let Some(doc) = self.editor.active() else {
            return Vec::new();
        };
        let md = &self.preview.markdown;
        let headings = match md
            .session
            .parsed
            .as_ref()
            .filter(|_| md.doc == Some(doc.id))
        {
            Some(parsed) => parsed.headings(),
            None => {
                let Some(rope) = doc.text().rope() else {
                    return Vec::new();
                };
                // 只复制以 `#`、反引号、`~` 开头的行：结果只取决于标题和围栏行。
                let lines: Vec<String> = (rope.lines())
                    .filter(|l| matches!(l.chars().find(|&c| c != ' '), Some('#' | '`' | '~')))
                    .map(|l| l.to_string())
                    .collect();
                plinth_preview::markdown::paragraph::headings(lines.iter().map(String::as_str))
            }
        };
        let query = query.trim_start_matches('#').to_lowercase();
        (headings.into_iter())
            .filter(|(_, text, slug)| {
                text.to_lowercase().contains(&query) || slug.to_lowercase().contains(&query)
            })
            .take(SUGGEST_ROWS)
            .map(|(level, text, slug)| Hit::Heading(level, text, slug))
            .collect()
    }

    /// 返回光标所在链接地址的上下文：文档、版本号、地址开头（字符偏移）、补全对象和已输入的地址。
    fn suggest_context(&self) -> Option<(DocumentId, u64, usize, Kind, String)> {
        if self.focus != Focus::Editor || !self.markdown_writing() {
            return None;
        }
        let doc = self.editor.active()?;
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return None;
        }
        let rope = doc.text().rope()?;
        let caret = doc.selection.head.min(rope.len_chars());
        let line = rope.char_to_line(caret);
        let from = rope.line_to_char(line).max(caret.saturating_sub(LOOK_BACK));
        let before = rope.slice(from..caret).to_string();
        let link = plinth_preview::markdown::paragraph::link_target(&before);
        let (start, kind) = match link {
            Some((start, target)) => (start, Kind::Link(target)),
            None => match plinth_preview::markdown::paragraph::wiki_link_target(&before) {
                Some((start, target)) => (start, Kind::WikiLink(target)),
                None => match plinth_preview::markdown::paragraph::code_fence_lang(&before) {
                    Some(start)
                        if {
                            let above: Vec<String> = (0..line)
                                .map(|l| super::writing::line_text(rope, l))
                                .collect();
                            plinth_preview::markdown::paragraph::is_opening_fence_line(
                                above.iter().map(String::as_str),
                            )
                        } =>
                    {
                        (start, Kind::CodeLanguage)
                    }
                    _ => match plinth_preview::markdown::paragraph::callout_kind_target(&before) {
                        Some(start) => (start, Kind::Callout),
                        None => {
                            let at = plinth_preview::markdown::paragraph::slash(&before)?;
                            self.prose_spot()?;
                            let len = before[at..].chars().next()?.len_utf8();
                            (at + len, Kind::Command)
                        }
                    },
                },
            },
        };
        // 补全文件需要打开的目录；没有时只补全本文的标题。
        let files = matches!(
            kind,
            Kind::Link(Target::File | Target::Image) | Kind::WikiLink(WikiTarget::Note)
        );
        if files && self.editor.root().is_none() {
            return None;
        }
        let query = before[start..].to_owned();
        let start = from + before[..start].chars().count();
        Some((doc.id, doc.revision, start, kind, query))
    }

    /// 列表画出来了时处理不带修饰键的 ↑↓（换选中的一项）、回车和 Tab（写入）、Esc（关掉），
    /// 返回是否处理了这个键。
    ///
    /// 输入法正在组字时不接管：按键交给输入法。
    pub(in crate::app) fn suggest_key(&mut self, key: &Key) -> bool {
        let m = self.pointer.modifiers;
        let modified = m.shift_key() || m.control_key() || m.alt_key() || m.super_key();
        let shown = self.hits.suggest_card.is_some();
        let composing = !self.preedit_at(Focus::Editor).is_empty();
        let Some(key) = super::live::to_live_key(key) else {
            return false;
        };
        if self.focus != Focus::Editor
            || !shown
            || !route_overlay_key(OverlayKeyMask::SUGGESTIONS, key, modified, composing)
        {
            return false;
        }
        let suggest = &mut self.preview.markdown.suggest;
        if suggest.at.is_none() {
            return false;
        }
        let n = suggest.hits.len();
        if n == 0 {
            return false;
        }
        match key {
            LiveKey::ArrowDown | LiveKey::ArrowUp | LiveKey::PageDown | LiveKey::PageUp => {
                suggest.selected = match key {
                    LiveKey::ArrowDown => (suggest.selected + 1) % n,
                    LiveKey::ArrowUp => (suggest.selected + n - 1) % n,
                    LiveKey::PageDown => (suggest.selected + SUGGEST_VISIBLE).min(n - 1),
                    _ => suggest.selected.saturating_sub(SUGGEST_VISIBLE),
                };
                // 选中项移出可见范围时滚动列表。
                let (selected, shown) = (suggest.selected, SUGGEST_VISIBLE.min(n));
                suggest.first = suggest
                    .first
                    .min(selected)
                    .max((selected + 1).saturating_sub(shown));
            }
            LiveKey::Enter | LiveKey::Tab => {
                let selected = suggest.selected;
                self.accept_suggest(selected);
            }
            LiveKey::Escape => self.clear_markdown_trigger(),
            _ => return false,
        }
        // 关掉以后到下一次绘制之前，画过的列表不再接管按键。
        if self.preview.markdown.suggest.at.is_none() {
            self.hits.suggest_card = None;
        }
        self.request_redraw();
        true
    }

    /// 鼠标 `(x, y)` 在列表上、项数多于可见行数时按滚轮位移 `dy` 滚动列表，返回是否已处理。
    pub(in crate::app) fn scroll_suggest(&mut self, (x, y): (f32, f32), dy: f32) -> bool {
        let over = self
            .hits
            .suggest_card
            .is_some_and(|card| card.contains(x, y));
        let suggest = &mut self.preview.markdown.suggest;
        let n = suggest.hits.len();
        if !over {
            return false;
        }
        if n <= SUGGEST_VISIBLE {
            return true;
        }
        let Some(row) = self
            .hits
            .suggest
            .first()
            .map(|(r, _)| r.h)
            .filter(|h| *h > 0.0)
        else {
            return true;
        };
        suggest.wheel -= dy;
        let steps = (suggest.wheel / row).trunc();
        suggest.wheel -= steps * row;
        let first = suggest.first as isize + steps as isize;
        suggest.first = first.clamp(0, (n - SUGGEST_VISIBLE) as isize) as usize;
        self.request_redraw();
        true
    }

    /// 用第 `i` 项替换已输入的地址（文件写相对路径，标题写 `#锚点`），补上缺少的 `)`，
    /// 并把光标移到 `)` 之后。
    pub(in crate::app) fn accept_suggest(&mut self, i: usize) {
        let suggest = &mut self.preview.markdown.suggest;
        let (Some((id, start, kind)), Some(hit)) = (suggest.at, suggest.hits.get(i)) else {
            return;
        };
        let Some(token) = suggest.token else {
            return;
        };
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        if !self
            .preview
            .markdown
            .session
            .overlays
            .matches_trigger(token, doc.id, doc.revision)
            || self.hits.suggest_token.is_some_and(|drawn| drawn != token)
            || doc.readonly_reason().is_some()
        {
            return;
        }
        doc.history.seal();
        let hit = hit.clone();
        let from_badge = suggest.anchor.is_some();
        if let Hit::Directory { insert, .. } = hit {
            doc.selection = plinth_core::Selection::new(start, doc.selection.head);
            self.run_source_edit(plinth_editor::Command::Paste(insert));
            if self.markdown_live() {
                self.finish_live_edit();
            }
            self.track_suggest();
            self.request_redraw();
            return;
        }
        self.clear_markdown_trigger();
        // 命令从 `/` 起替换。
        if let Hit::Command(command) = hit {
            self.run_slash(command, start.saturating_sub(1));
            if self.markdown_live() {
                self.finish_live_edit();
            }
            self.request_redraw();
            return;
        }
        if let Hit::Snippet { body, inline, .. } = hit {
            self.apply_snippet(&body, inline, start.saturating_sub(1));
            if self.markdown_live() {
                self.finish_live_edit();
            }
            self.request_redraw();
            return;
        }
        if let Hit::Language { id: lang_id, .. } = hit {
            self.accept_code_language(id, start, lang_id, from_badge);
            return;
        }
        if let Hit::Callout(alert) = hit {
            self.accept_callout(id, start, alert, from_badge);
            return;
        }
        let root = self.editor.root().map(Path::to_path_buf);
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        if matches!(kind, Kind::WikiLink(_)) {
            let target = match &hit {
                Hit::WikiNote { insert, .. } => insert.clone(),
                Hit::Heading(_, text, _) => text.clone(),
                _ => return,
            };
            let caret = doc.selection.head.min(rope.len_chars());
            let close_two = caret + 1 < rope.len_chars()
                && rope.char(caret) == ']'
                && rope.char(caret + 1) == ']';
            let close_one = !close_two && caret < rope.len_chars() && rope.char(caret) == ']';
            let (text, advance_after) = if close_two {
                (target, 2)
            } else if close_one {
                (format!("{target}]"), 1)
            } else {
                (format!("{target}]]"), 0)
            };
            let end = start + text.chars().count() + advance_after;
            if let Some(doc) = self.editor.active_mut() {
                doc.selection = plinth_core::Selection::new(start, caret);
            }
            self.run_source_edit(plinth_editor::Command::Paste(text));
            if let Some(doc) = self.editor.active_mut() {
                doc.selection = plinth_core::Selection::point(end);
            }
            let suggest = &mut self.preview.markdown.suggest;
            suggest.dismissed = Some((id, start));
            if self.markdown_live() {
                self.finish_live_edit();
            }
            self.request_redraw();
            return;
        }
        let dir = doc.path.as_deref().and_then(Path::parent);
        let target = match &hit {
            Hit::File(_, file) => plinth_editor::paste::link_target(dir, root.as_deref(), file),
            Hit::Heading(_, _, slug) => format!("#{slug}"),
            Hit::Command(_)
            | Hit::Directory { .. }
            | Hit::Snippet { .. }
            | Hit::Language { .. }
            | Hit::WikiNote { .. }
            | Hit::Callout(_) => {
                return;
            }
        };
        let caret = doc.selection.head.min(rope.len_chars());
        let closed = caret < rope.len_chars() && rope.char(caret) == ')';
        let text = if closed { target } else { format!("{target})") };
        let end = start + text.chars().count() + usize::from(closed);
        if let Some(doc) = self.editor.active_mut() {
            doc.selection = plinth_core::Selection::new(start, caret);
        }
        self.run_source_edit(plinth_editor::Command::Paste(text));
        if let Some(doc) = self.editor.active_mut() {
            doc.selection = plinth_core::Selection::point(end);
        }
        let suggest = &mut self.preview.markdown.suggest;
        suggest.dismissed = Some((id, start));
        if self.markdown_live() {
            self.finish_live_edit();
        }
        self.request_redraw();
    }

    fn accept_code_language(
        &mut self,
        doc_id: DocumentId,
        start: usize,
        lang_id: String,
        from_badge: bool,
    ) {
        use plinth_preview::markdown::paragraph::{fence_language_accept, fence_language_span};

        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let line = rope.char_to_line(start.min(rope.len_chars()));
        let line_str = super::writing::line_text(rope, line);
        let Some(span) = fence_language_span(&line_str) else {
            return;
        };
        let line_start = rope.line_to_char(line);
        if start != line_start + line_str[..span.start].chars().count() {
            return;
        }
        let next_line = line + 1;
        let next_str =
            (next_line < rope.len_lines()).then(|| super::writing::line_text(rope, next_line));
        let (body_prefix, next_prefix_chars) =
            fence_language_accept(&line_str, next_str.as_deref());
        let token_end = line_start + line_str[..span.end].chars().count();
        let (end, insert, caret_col) = match body_prefix {
            Some(prefix) if !from_badge => {
                // 补全进入正文时，把开围栏剩余的信息保留在换行之前。
                let suffix = &line_str[span.end..];
                (
                    line_start + line_str.chars().count(),
                    format!("{lang_id}{suffix}\n{prefix}"),
                    Some(prefix.chars().count()),
                )
            }
            Some(_) => (token_end, lang_id.clone(), None),
            None => (
                token_end,
                lang_id.clone(),
                next_str.map(|_| next_prefix_chars),
            ),
        };
        let end_of_language = start + lang_id.chars().count();
        doc.selection = plinth_core::Selection::new(start, end);
        self.run_source_edit(plinth_editor::Command::Paste(insert));
        if let Some(doc) = self.editor.active_mut()
            && let Some(rope) = doc.text().rope()
        {
            let pos = if let Some(col) = caret_col
                && next_line < rope.len_lines()
            {
                let line_len = super::writing::line_text(rope, next_line).chars().count();
                rope.line_to_char(next_line) + col.min(line_len)
            } else {
                end_of_language.min(rope.len_chars())
            };
            doc.selection = plinth_core::Selection::point(pos);
        }
        if !lang_id.is_empty() {
            let recent = &mut self.preview.markdown.suggest.recent_languages;
            recent.retain(|lang| lang != &lang_id);
            recent.insert(0, lang_id);
            recent.truncate(8);
        }
        let suggest = &mut self.preview.markdown.suggest;
        suggest.dismissed = Some((doc_id, start));
        if self.markdown_live() {
            self.finish_live_edit();
        }
        self.request_redraw();
    }

    fn accept_callout(
        &mut self,
        doc_id: DocumentId,
        start: usize,
        alert: Option<Alert>,
        from_badge: bool,
    ) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let line = rope.char_to_line(start.min(rope.len_chars()));
        let line_str = super::writing::line_text(rope, line);
        let line_start = rope.line_to_char(line);
        if from_badge {
            let Some(header) = plinth_preview::markdown::paragraph::callout_header(&line_str)
            else {
                return;
            };
            match alert {
                Some(new_alert) => {
                    let from = line_start + line_str[..header.marker.start].chars().count();
                    let to = line_start + line_str[..header.marker.end].chars().count();
                    let replacement = format!("[!{}]", new_alert.tag());
                    let caret = from + replacement.chars().count();
                    doc.selection = plinth_core::Selection::new(from, to);
                    self.run_source_edit(plinth_editor::Command::Paste(replacement));
                    if let Some(doc) = self.editor.active_mut() {
                        doc.selection = plinth_core::Selection::point(caret);
                    }
                }
                None => {
                    let trailing = &line_str[header.trailing.clone()];
                    let next_line_quote = (line + 1 < rope.len_lines())
                        .then(|| {
                            let next_str = super::writing::line_text(rope, line + 1);
                            plinth_preview::markdown::paragraph::quote_parts(&next_str)
                                .map(|(q, _, _)| q.chars().count())
                        })
                        .flatten();
                    if trailing.trim().is_empty()
                        && let Some(quote_chars) = next_line_quote
                    {
                        let next_start = rope.line_to_char(line + 1);
                        doc.selection = plinth_core::Selection::new(line_start, next_start);
                        self.run_source_edit(plinth_editor::Command::Paste(String::new()));
                        if let Some(doc) = self.editor.active_mut() {
                            doc.selection = plinth_core::Selection::point(line_start + quote_chars);
                        }
                    } else if trailing.trim().is_empty() {
                        let from = line_start + line_str[..header.marker.start].chars().count();
                        let to = line_start + line_str[..header.marker.end].chars().count();
                        doc.selection = plinth_core::Selection::new(from, to);
                        self.run_source_edit(plinth_editor::Command::Paste(String::new()));
                        if let Some(doc) = self.editor.active_mut() {
                            doc.selection = plinth_core::Selection::point(from);
                        }
                    } else {
                        let skip_space = usize::from(trailing.starts_with(' '));
                        let from = line_start + line_str[..header.marker.start].chars().count();
                        let to =
                            line_start + line_str[..header.marker.end + skip_space].chars().count();
                        doc.selection = plinth_core::Selection::new(from, to);
                        self.run_source_edit(plinth_editor::Command::Paste(String::new()));
                        if let Some(doc) = self.editor.active_mut() {
                            doc.selection = plinth_core::Selection::point(from);
                        }
                    }
                }
            }
        } else {
            let Some(new_alert) = alert else {
                return;
            };
            let caret = doc.selection.head.min(rope.len_chars());
            let has_close = caret < rope.len_chars() && rope.char(caret) == ']';
            let quote = plinth_preview::markdown::paragraph::quote_parts(&line_str)
                .map_or("", |(q, _, _)| q);
            let after_caret_empty = caret >= line_start + line_str.chars().count()
                || (has_close && caret + 1 >= line_start + line_str.chars().count());
            let next_quoted = line + 1 < rope.len_lines()
                && plinth_preview::markdown::paragraph::quote_parts(&super::writing::line_text(
                    rope,
                    line + 1,
                ))
                .is_some();
            let tag = new_alert.tag();
            let (insert, end_caret) = if after_caret_empty && !next_quoted {
                let text = format!("{tag}]\n{quote}");
                let c = start + text.chars().count();
                (text, c)
            } else {
                let text = format!("{tag}]");
                let c = start + text.chars().count();
                (text, c)
            };
            let replace_to = caret + usize::from(has_close);
            doc.selection = plinth_core::Selection::new(start, replace_to);
            self.run_source_edit(plinth_editor::Command::Paste(insert));
            if let Some(doc) = self.editor.active_mut() {
                doc.selection = plinth_core::Selection::point(end_caret);
            }
        }
        let suggest = &mut self.preview.markdown.suggest;
        suggest.dismissed = Some((doc_id, start));
        if self.markdown_live() {
            self.finish_live_edit();
        }
        self.request_redraw();
    }
}

/// List one level of an explicitly relative link path.
fn relative_hits(base: &Path, own: Option<&Path>, query: &str, image: bool) -> Vec<Hit> {
    let Some((prefix, name)) = query.rsplit_once('/') else {
        return Vec::new();
    };
    let needle = super::percent_decode(name).to_lowercase();
    let dir = base.join(super::percent_decode(prefix));
    let Ok(entries) = plinth_backend::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut hits = Vec::new();
    for entry in entries.flatten() {
        let Some(name) = entry.name.to_str() else {
            continue;
        };
        if !name.to_lowercase().starts_with(&needle)
            || (name.starts_with('.') && !needle.starts_with('.'))
        {
            continue;
        }
        let abs = entry.path();
        let directory =
            entry.kind.is_dir() || entry.kind.is_symlink() && plinth_backend::fs::is_dir(&abs);
        if directory {
            use std::fmt::Write as _;
            let mut insert = format!("{prefix}/");
            for c in name.chars() {
                if c.is_whitespace() || matches!(c, '%' | '#' | '?' | '(' | ')' | '<' | '>' | '\\')
                {
                    let mut buf = [0; 4];
                    for b in c.encode_utf8(&mut buf).bytes() {
                        let _ = write!(insert, "%{b:02X}");
                    }
                } else {
                    insert.push(c);
                }
            }
            insert.push('/');
            hits.push((
                true,
                name.to_owned(),
                Hit::Directory {
                    name: name.to_owned(),
                    insert,
                },
            ));
        } else if Some(abs.as_path()) != own && (!image || plinth_preview::image::is_image(&abs)) {
            hits.push((false, name.to_owned(), Hit::File(name.to_owned(), abs)));
        }
    }
    hits.sort_unstable_by(|(a, name_a, _), (b, name_b, _)| {
        b.cmp(a).then_with(|| name_a.cmp(name_b))
    });
    hits.into_iter()
        .take(SUGGEST_ROWS)
        .map(|(_, _, hit)| hit)
        .collect()
}

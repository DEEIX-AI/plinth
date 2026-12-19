//! 预览中的链接：查找鼠标下的链接，点击时打开网址、跳到标题、打开本地文件，或者执行预览自己
//! 的控件（复制代码、开合折叠块、收起标题、勾选任务）。

use super::*;
use crate::app::Hover;
use crate::app::animation::LinkTooltip;
use crate::app::workspace::note_links::{Wiki, WikiResult, wiki_target};
use plinth_preview::note_links::WIKI_TARGET;

/// 正文链接无法打开的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Broken {
    /// 指向的本地文件不存在。
    File,
    /// 文中没有 `#锚点` 对应的标题。
    Heading,
    /// 多篇笔记同名，需要带目录的链接。
    Ambiguous,
}

impl Broken {
    /// 返回悬停提示中显示的原因。
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Broken::File => t!("preview-markdown-link-file-not-found"),
            Broken::Heading => t!("preview-markdown-heading-not-found"),
            Broken::Ambiguous => t!("preview-markdown-link-ambiguous"),
        }
    }
}

/// 已检查的链接：所属文档、版本号、解析的版本号和各地址的结果。
#[derive(Debug, Default)]
pub(crate) struct LinkChecks {
    of: Option<(DocumentId, u64, Option<u64>)>,
    results: HashMap<String, Option<Broken>>,
    /// 每次主动清空缓存时递增，用于通知装饰层刷新断链诊断。
    pub(crate) generation: u64,
}

impl LinkChecks {
    /// 返回已检查的地址 `url` 的结果。
    pub(crate) fn get(&self, url: &str) -> Option<Broken> {
        self.results.get(url).copied().flatten()
    }

    /// 清空结果，磁盘上的文件变化后调用。
    pub(crate) fn clear(&mut self) {
        self.results.clear();
        self.generation = self.generation.wrapping_add(1);
    }
}

impl App {
    /// 返回正文链接 `url` 无法打开的原因，结果按文档版本号缓存；网址、脚注和远端文件不检查。
    pub(crate) fn check_markdown_link(&mut self, url: &str) -> Option<Broken> {
        if url.starts_with('\u{1}') {
            return None;
        }
        let doc = self.editor.active()?;
        let of = Some((doc.id, doc.revision, self.preview.markdown.checked));
        if self.preview.markdown.links.of != of {
            let generation = self.preview.markdown.links.generation;
            self.preview.markdown.links = LinkChecks {
                of,
                results: HashMap::new(),
                generation,
            };
        }
        if let Some(&known) = self.preview.markdown.links.results.get(url) {
            return known;
        }
        let wiki = url.strip_prefix(WIKI_TARGET).map(wiki_target);
        let heading = match wiki {
            Some(Wiki::Heading(heading)) => Some(plinth_preview::markdown::slug(heading)),
            _ => None,
        };
        let broken = match heading.as_deref().or_else(|| url.strip_prefix('#')) {
            Some(anchor) if anchor.starts_with("fn-") || anchor.starts_with("fnref-") => None,
            // 收起的一节中的块没有排版，同时按解析结果中的标题查找。
            Some(anchor) => {
                let key = percent_decode(anchor).to_lowercase();
                let parsed = self.preview.markdown.session.parsed.as_ref();
                let titled = parsed.is_some_and(|p| p.heading_keys().contains(&Some(key)));
                (self.preview.markdown.anchor_box(anchor).is_none() && !titled)
                    .then_some(Broken::Heading)
            }
            None => match wiki {
                Some(Wiki::Note(name, _)) => match self.wiki_note(name) {
                    Some(WikiResult::Missing) => Some(Broken::File),
                    Some(WikiResult::Ambiguous(_)) => Some(Broken::Ambiguous),
                    _ => None,
                },
                Some(_) => Some(Broken::File),
                None => local_target(doc.path.as_deref(), url)
                    .filter(|target| {
                        let exists = |target: &Path| {
                            self.indexed_note_exists(target)
                                .unwrap_or_else(|| self.may_exist(target))
                        };
                        !exists(target)
                            && !target
                                .to_str()
                                .and_then(crate::cli::position)
                                .is_some_and(|(path, _, _)| exists(Path::new(path)))
                    })
                    .map(|_| Broken::File),
            },
        };
        (self.preview.markdown.links.results).insert(url.to_owned(), broken);
        broken
    }

    /// 返回预览上 `(x, y)` 处的链接序号（`hits.markdown_links` 中的下标）。
    pub(crate) fn markdown_link_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.preview.markdown.area.contains(x, y) {
            return None;
        }
        self.hits
            .markdown_links
            .iter()
            .position(|(rect, _)| rect.contains(x, y))
    }

    /// 第 `index` 个链接是否为预览自身的控件（代码块的复制按钮、图的全屏按钮、折叠块的标题、
    /// 勾选框），而非正文中的链接。
    pub(crate) fn markdown_link_is_control(&self, index: usize) -> bool {
        use crate::app::preview::markdown::laid::{COPY, DETAILS, EXPAND, TABLE, TASK};
        use plinth_typeset::{BASE_EMBED_CHECK, BASE_EMBED_NOTE, BASE_EMBED_OPEN, BASE_EMBED_VIEW};
        self.hits.markdown_controls.contains_key(&index)
            || self.hits.markdown_links.get(index).is_some_and(|(_, url)| {
                [
                    COPY,
                    DETAILS,
                    EXPAND,
                    TABLE,
                    TASK,
                    plinth_typeset::NOTE_EMBED_OPEN,
                    BASE_EMBED_VIEW,
                    BASE_EMBED_CHECK,
                    BASE_EMBED_OPEN,
                    BASE_EMBED_NOTE,
                ]
                .iter()
                .any(|prefix| url.starts_with(prefix))
            })
    }

    /// 第 `index` 个链接是否为 `[TOC]` 目录项锚点：在实时预览中可直接单击跳转；正文中的
    /// `#锚点` 与 `[[#标题]]` 统一为普通单击进入编辑、按住 `⌘`/`Ctrl` 单击跳转。
    pub(crate) fn markdown_link_is_anchor(&self, index: usize) -> bool {
        self.hits.markdown_direct_links.contains(&index)
    }

    /// 处理预览中链接的点击：网址交给浏览器，`#标题` 滚动到该标题，本地文件在编辑器中打开。
    pub(crate) fn open_markdown_link(&mut self, index: usize) {
        if !self.markdown_hits_current() {
            self.request_redraw();
            return;
        }
        let Some((rect, url)) = self.hits.markdown_links.get(index).cloned() else {
            return;
        };
        if let Some(handle) = self.hits.markdown_controls.get(&index).cloned() {
            use plinth_richtext::{SessionEffect, SessionInput, overlay::ControlHandle};
            if let Some(SessionEffect::DispatchControl(control)) = self
                .preview
                .markdown
                .session
                .dispatch(SessionInput::Control(handle))
            {
                match control {
                    ControlHandle::Property(control) => self.press_property_control(control, rect),
                    ControlHandle::CodeLanguageBadge(fence) => {
                        self.open_code_language_picker(fence.start.0, rect)
                    }
                    ControlHandle::CalloutKindBadge(block) => {
                        self.open_callout_picker(block.start.0, rect)
                    }
                    ControlHandle::Table { block, action } => {
                        self.press_table_control(block, action, rect)
                    }
                    ControlHandle::BlockGutter(_) => {}
                }
            }
            return;
        }
        if url == crate::app::preview::markdown::laid::EXPAND {
            self.open_diagram_view();
            return;
        }
        if url == crate::app::preview::markdown::laid::COPY {
            let Some(&(source, ref code)) = self.hits.markdown_copy.get(&index) else {
                return;
            };
            self.preview.markdown.copied_code = None;
            if self.set_clipboard(code.to_string(), false) {
                let until = web_time::Instant::now() + std::time::Duration::from_millis(1600);
                self.preview.markdown.copied_code = Some((source, until));
            } else {
                self.flash(t!("editor-paste-clipboard-unavailable"));
            }
            self.request_redraw();
            return;
        }
        if let Some(op) = url.strip_prefix(crate::app::preview::markdown::laid::TABLE) {
            self.live_table_tool(op);
            return;
        }
        if let Some(at) = url.strip_prefix(crate::app::preview::markdown::laid::TASK) {
            if let Ok(at) = at.parse() {
                self.toggle_markdown_task(at);
            }
            return;
        }
        if let Some(id) = url.strip_prefix(crate::app::preview::markdown::laid::DETAILS) {
            if let Ok(id) = u64::from_str_radix(id, 16)
                && !self.preview.markdown.toggled.remove(&id)
            {
                self.preview.markdown.toggled.insert(id);
            }
            self.preview.markdown.toggled_now = Some(url);
            return;
        }
        if let Some(rest) = url.strip_prefix(plinth_typeset::BASE_EMBED_VIEW) {
            if let Some((embed_key, idx_str)) = rest.split_once('\0')
                && let Ok(view_idx) = idx_str.parse::<usize>()
            {
                self.preview
                    .base
                    .embed_views
                    .insert(embed_key.to_owned(), view_idx);
                self.preview.base.embed_rev = self.preview.base.embed_rev.wrapping_add(1);
                self.request_redraw();
            }
            return;
        }
        if let Some(rest) = url.strip_prefix(plinth_typeset::BASE_EMBED_CHECK) {
            let mut parts = rest.splitn(3, '\0');
            if let (Some(rel_path), Some(prop_name), Some(next_val)) =
                (parts.next(), parts.next(), parts.next())
            {
                let active_path = self.editor.active().and_then(|d| d.path.as_deref());
                if let Some(root) = self.base_query_root(active_path) {
                    let target = root.join(rel_path);
                    let kind = self
                        .preview
                        .base
                        .field_kinds
                        .get(prop_name)
                        .copied()
                        .unwrap_or(plinth_preview::markdown::properties::Kind::Checkbox);
                    self.write_note_property(&target, prop_name, kind, next_val);
                }
            }
            return;
        }
        if let Some(target) = url.strip_prefix(plinth_typeset::BASE_EMBED_OPEN) {
            let active_path = self.editor.active().and_then(|d| d.path.as_deref());
            if let Some(path) = self.resolve_base_file_path(active_path, target) {
                self.open_path(&path);
            } else {
                self.flash(t!("preview-markdown-link-file-not-found"));
            }
            return;
        }
        if let Some(rel_path) = url.strip_prefix(plinth_typeset::BASE_EMBED_NOTE) {
            let active_path = self.editor.active().and_then(|d| d.path.as_deref());
            if let Some(root) = self.base_query_root(active_path) {
                let target = root.join(rel_path);
                self.open_markdown_file(&target, "");
            }
            return;
        }
        self.open_markdown_link_target(&url);
    }

    /// Follow the tooltip's original link even when the card extends into another pane.
    pub(in crate::app) fn open_link_tooltip(&mut self, tip: LinkTooltip) {
        self.set_hover(Hover::None);
        self.focus_pane(tip.pane);
        if self.editor.panes.focused == tip.pane
            && self
                .editor
                .active()
                .is_some_and(|doc| (doc.id, doc.revision) == tip.source)
        {
            self.open_markdown_link_target(&tip.target);
        }
    }

    pub(in crate::app) fn open_markdown_link_target(&mut self, url: &str) {
        if let Some(target) = url.strip_prefix(plinth_typeset::NOTE_EMBED_OPEN) {
            self.open_wiki(target, true);
            return;
        }
        if let Some(target) = url.strip_prefix(WIKI_TARGET) {
            self.open_wiki(target, false);
            return;
        }
        if let Some(anchor) = url.strip_prefix('#') {
            self.jump_to_anchor(anchor);
            return;
        }
        let local = local_target(self.editor.active().and_then(|d| d.path.as_deref()), url);
        match local {
            Some(path) if self.may_be_file(&path) => self.open_markdown_file(&path, url),
            Some(path) => {
                let target = path.to_str().and_then(crate::cli::position);
                if let Some((path, Some(line), col)) = target
                    && self.may_be_file(Path::new(path))
                {
                    self.open_markdown_file_at(
                        Path::new(path),
                        url,
                        Some((line, col.unwrap_or(0))),
                    );
                } else {
                    self.flash(t!("preview-markdown-link-file-not-found"));
                }
            }
            None => {
                if let Err(e) = system::open_url(url) {
                    self.flash(t!(
                        "preview-markdown-link-open-failed",
                        error = e.to_string()
                    ));
                }
            }
        }
    }

    fn embed_target(&self, name: &str) -> Option<WikiResult<'_>> {
        let path = self.editor.active()?.path.as_deref()?;
        Some(
            self.note_links
                .index
                .as_ref()?
                .resolve_embed(self.editor.root()?, path, name),
        )
    }

    pub(super) fn note_embed(&self, name: &str) -> plinth_typeset::NoteEmbed {
        use plinth_typeset::NoteEmbed;
        match self.embed_target(name) {
            Some(WikiResult::Found(path)) => NoteEmbed::Found(
                path.strip_prefix(self.editor.root().unwrap_or(Path::new("")))
                    .unwrap_or(path)
                    .to_path_buf(),
            ),
            Some(WikiResult::Missing) => NoteEmbed::Missing,
            Some(WikiResult::Ambiguous(_)) => NoteEmbed::Ambiguous,
            None if self.editor.root().is_some() => NoteEmbed::Pending,
            None => NoteEmbed::Missing,
        }
    }

    fn wiki_note(&self, name: &str) -> Option<WikiResult<'_>> {
        let path = self.editor.active()?.path.as_deref()?;
        let root = self.editor.root()?;
        let index = self.note_links.index.as_ref()?;
        Some(index.resolve_wiki(root, path, name))
    }

    fn open_wiki(&mut self, target: &str, embed: bool) {
        match wiki_target(target) {
            Wiki::Heading(heading) => self.jump_to_anchor(&plinth_preview::markdown::slug(heading)),
            Wiki::Note(name, heading) => {
                let anchor =
                    heading.map(|heading| format!("#{}", plinth_preview::markdown::slug(heading)));
                let destination = if embed {
                    self.embed_target(name)
                } else {
                    self.wiki_note(name)
                };
                match destination {
                    Some(WikiResult::Found(path)) => {
                        let path = path.to_path_buf();
                        self.open_markdown_file(&path, anchor.as_deref().unwrap_or_default());
                    }
                    Some(WikiResult::Ambiguous(paths)) => {
                        let paths = paths.to_vec();
                        self.choose_wiki_note(&paths, anchor);
                    }
                    _ if embed => self.flash(t!("preview-markdown-link-file-not-found")),
                    None if self.editor.root().is_some() && self.note_links.index.is_none() => {
                        let active_path = self.editor.active().and_then(|d| d.path.as_deref());
                        if let Some(root) = self.base_query_root(active_path) {
                            let direct = root.join(name);
                            if plinth_backend::fs::is_file(&direct) {
                                self.open_markdown_file(
                                    &direct,
                                    anchor.as_deref().unwrap_or_default(),
                                );
                                return;
                            }
                            let with_md = root.join(format!("{name}.md"));
                            if plinth_backend::fs::is_file(&with_md) {
                                self.open_markdown_file(
                                    &with_md,
                                    anchor.as_deref().unwrap_or_default(),
                                );
                                return;
                            }
                        }
                        self.ensure_note_links();
                        self.flash(t!("workspace-note-links-loading"));
                    }
                    Some(WikiResult::Missing) | None => {
                        let active_path = self.editor.active().and_then(|d| d.path.as_deref());
                        if plinth_preview::base::is_base(Path::new(name))
                            && let Some(path) = self.resolve_base_file_path(active_path, name)
                        {
                            self.open_path(&path);
                            return;
                        }
                        self.flash(Broken::File.reason());
                    }
                }
            }
            Wiki::Missing => self.flash(Broken::File.reason()),
        }
    }

    /// 编辑器核心 · 最小改写示例：点击勾选框只替换原文 `[ ]` / `[x]` 中间的一个字符，
    /// 不重新生成列表或文档。`at` 是解析时记下的原文字节偏移。
    ///
    /// 修改可以撤销；光标和选区不变，可编辑的预览也不因此进入编辑状态。
    /// 该处不是勾选框（解析结果落后于文字）时不修改。
    fn toggle_markdown_task(&mut self, at: usize) {
        let Some(doc) = self
            .editor
            .active()
            .filter(|doc| doc.preview_kind() != Some(PreviewKind::Html))
        else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let mark = rope
            .get_byte_slice(at..at.saturating_add(3).min(rope.len_bytes()))
            .map(|s| s.to_string());
        let Some(mark) = mark else {
            return;
        };
        let next = match mark.as_str() {
            "[ ]" => "x",
            "[x]" | "[X]" => " ",
            _ => return,
        };
        let pos = rope.byte_to_char(at) + 1;
        let (selections, primary) = doc.selections();
        let editing = self.live_caret_shown();
        if let Some(doc) = self.editor.active_mut() {
            doc.collapse_selections();
            doc.selection = plinth_core::Selection::new(pos, pos + 1);
        }
        self.run_source_edit(plinth_editor::Command::Insert(next.to_owned()));
        if let Some(doc) = self.editor.active_mut() {
            // 替换的只有一个字符，其前后的位置均不变。
            doc.set_selections(selections, primary);
        }
        let current = self
            .live_caret_source()
            .zip(self.editor.active())
            .map(|(source, d)| (d.id, source, d.revision));
        self.preview
            .markdown
            .session
            .live
            .sync_after_programmatic_edit(editing, true, current);
        self.request_redraw();
    }
}

/// 返回文档 `doc` 中地址 `url` 指向的本地文件；网址、`mailto:` 等返回 `None`。
///
/// 去掉 `#…`、`?…`，相对路径按文档所在目录解析，并还原 `%20` 等转义。`file://主机/路径`
/// 取其中的路径：本地文件都在编辑区中打开，不交给系统，因为系统打开 `.app`、`.command`
/// 时会运行这些文件。
pub(crate) fn local_target(doc: Option<&Path>, url: &str) -> Option<PathBuf> {
    let (is_file_url, url) = match url
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("file://"))
        .map(|_| &url[7..])
    {
        Some(rest) => (true, &rest[rest.find('/')?..]),
        None if url.is_empty()
            || url.contains("://")
            || plinth_preview::note_links::is_web(url)
            || url.starts_with("mailto:")
            || url.starts_with("data:") =>
        {
            return None;
        }
        None => (false, url),
    };
    let path = url.split(['#', '?']).next().unwrap_or_default();
    if path.is_empty() {
        return None;
    }
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut path = percent_decode(path);
    #[cfg(windows)]
    if is_file_url
        && matches!(
            path.as_bytes(),
            [b'/', drive, b':', b'/' | b'\\', ..] | [b'/', drive, b':'] if drive.is_ascii_alphabetic()
        )
    {
        path.remove(0);
    }
    #[cfg(not(windows))]
    let _ = is_file_url;
    let path = Path::new(&path);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        doc?.parent()?.join(path)
    })
}

/// 还原网址里 `%xx` 形式的转义；不是合法 UTF-8 时原样返回。
pub(crate) fn percent_decode(text: &str) -> String {
    plinth_core::percent::decode(text).into_owned()
}

impl App {
    pub(in crate::app) fn toggle_selected_markdown_tasks(&mut self) {
        use plinth_core::edit::{Change, EditKind, Transaction};
        let editing = self.live_caret_shown();
        let Some(doc) = self
            .editor
            .active_mut()
            .filter(|doc| doc.readonly_reason().is_none())
        else {
            return;
        };
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let (selections, primary) = doc.selections();
        let lines: Vec<_> = selections
            .iter()
            .map(|selection| {
                let from = rope.char_to_line(selection.from());
                let end = selection
                    .to()
                    .saturating_sub(usize::from(!selection.is_empty()));
                from..=rope.char_to_line(end)
            })
            .collect();
        let text = rope.to_string();
        let changes: Vec<_> = plinth_preview::markdown::task_markers(&text)
            .filter_map(|(byte, checked)| {
                let line = rope.byte_to_line(byte);
                if !lines.iter().any(|range| range.contains(&line)) {
                    return None;
                }
                let mark = text.get(byte + 1..byte + 2)?;
                matches!(mark, " " | "x" | "X").then(|| Change {
                    start: rope.byte_to_char(byte) + 1,
                    removed: mark.to_owned(),
                    inserted: if checked { " " } else { "x" }.to_owned(),
                })
            })
            .collect();
        if changes.is_empty() {
            return;
        }
        let selection = selections[primary];
        let mut edit = Transaction::new(changes, selection, selection, EditKind::Other);
        edit.extra_before = selections
            .into_iter()
            .enumerate()
            .filter_map(|(index, selection)| (index != primary).then_some(selection))
            .collect();
        edit.extra_after.clone_from(&edit.extra_before);
        doc.apply(edit);
        let current = self
            .live_caret_source()
            .zip(self.editor.active())
            .map(|(source, doc)| (doc.id, source, doc.revision));
        self.preview
            .markdown
            .session
            .live
            .sync_after_programmatic_edit(editing, true, current);
        self.request_redraw();
    }

    /// Returns the link destination under the caret in the active Markdown document, if any.
    pub(in crate::app) fn markdown_link_at_caret(&self) -> Option<String> {
        let doc = self.editor.active()?;
        let caret = self.live_caret_source()?;
        if self.preview.markdown.doc == Some(doc.id)
            && self.preview.markdown.checked == Some(doc.revision)
            && let Some(parsed) = self.preview.markdown.session.parsed.as_ref()
        {
            return parsed
                .links_with_ranges()
                .into_iter()
                .find(|(range, url)| {
                    !url.starts_with('\u{1}') && range.start <= caret && caret <= range.end
                })
                .map(|(_, url)| url.to_owned());
        }
        let rope = doc.text().rope()?;
        let line_idx = rope.byte_to_line(caret.min(rope.len_bytes()));
        let line_start = rope.line_to_byte(line_idx);
        let line = rope.line(line_idx).to_string();
        let local_caret = caret.saturating_sub(line_start);
        plinth_preview::markdown::parse(&line)
            .links_with_ranges()
            .into_iter()
            .find(|(range, url)| {
                !url.starts_with('\u{1}') && range.start <= local_caret && local_caret <= range.end
            })
            .map(|(_, url)| url.to_owned())
    }

    /// Opens the Markdown link or wiki link at the caret.
    pub(in crate::app) fn open_link_at_caret(&mut self) {
        let Some(url) = self.markdown_link_at_caret() else {
            return;
        };
        self.open_markdown_link_target(&url);
    }

    /// Copies the Markdown link destination at the caret to the clipboard.
    pub(in crate::app) fn copy_link_address_at_caret(&mut self) {
        let Some(url) = self.markdown_link_at_caret() else {
            return;
        };
        let address = url
            .strip_prefix(plinth_preview::note_links::WIKI_TARGET)
            .unwrap_or(&url)
            .to_owned();
        self.set_clipboard(address, false);
        self.flash(t!("settings-copied"));
    }
}

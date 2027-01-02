//! 预览中的链接：查找鼠标下的链接，点击时打开网址、跳到标题、打开本地文件，或者执行预览自己
//! 的控件（复制代码、开合折叠块、收起标题、勾选任务）。

use super::*;
use crate::app::Hover;
use crate::app::animation::LinkTooltip;
use crate::app::hits::MarkdownHit;
use plinth_core::edit::{Change, EditKind, Transaction};
use plinth_preview::links::WikiResult;
pub(super) use plinth_preview::links::local_target;
use plinth_preview::note_links::{LinkTarget, Wiki, wiki_target};
use plinth_typeset::PreviewAction;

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
    results: HashMap<LinkTarget, Option<Broken>>,
    /// 每次主动清空缓存时递增，用于通知装饰层刷新断链诊断。
    pub(crate) generation: u64,
}

impl LinkChecks {
    /// 返回已检查的目标 `target` 的结果。
    pub(crate) fn get(&self, target: &LinkTarget) -> Option<Broken> {
        self.results.get(target).copied().flatten()
    }

    /// 清空结果，磁盘上的文件变化后调用。
    pub(crate) fn clear(&mut self) {
        self.results.clear();
        self.generation = self.generation.wrapping_add(1);
    }
}

impl App {
    /// 返回正文链接 `target` 无法打开的原因，结果按文档版本号缓存；网址、脚注和远端文件不检查。
    pub(crate) fn check_markdown_link(&mut self, target: &LinkTarget) -> Option<Broken> {
        let doc = self.editor.active()?;
        let of = Some((
            doc.id,
            doc.revision,
            self.preview.markdown.checked_revision_for(doc.id),
        ));
        if self.preview.markdown.links.of != of {
            let generation = self.preview.markdown.links.generation;
            self.preview.markdown.links = LinkChecks {
                of,
                results: HashMap::new(),
                generation,
            };
        }
        if let Some(&known) = self.preview.markdown.links.results.get(target) {
            return known;
        }
        let broken = match target {
            LinkTarget::External(_) | LinkTarget::Footnote { .. } => None,
            LinkTarget::Anchor(anchor) => {
                if self.preview.markdown.session.doc_id != Some(doc.id) {
                    return None;
                }
                self.check_anchor_broken(anchor)
            }
            LinkTarget::Wiki(raw) => match wiki_target(raw) {
                Wiki::Heading(heading) => {
                    if self.preview.markdown.session.doc_id != Some(doc.id) {
                        return None;
                    }
                    self.check_anchor_broken(&plinth_preview::markdown::slug(heading))
                }
                Wiki::Note(name, _) => match self.wiki_note(name, false) {
                    Some(WikiResult::Missing) => Some(Broken::File),
                    Some(WikiResult::Ambiguous(_)) => Some(Broken::Ambiguous),
                    _ => None,
                },
                Wiki::Missing => Some(Broken::File),
            },
            LinkTarget::LocalPath(url) => local_target(doc.path.as_deref(), url)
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
        };
        self.preview
            .markdown
            .links
            .results
            .insert(target.clone(), broken);
        broken
    }

    fn check_anchor_broken(&self, anchor: &str) -> Option<Broken> {
        // 收起的一节或 `<details>` 中的块没有排版，同时按解析结果查找。
        let key = percent_decode(anchor).to_lowercase();
        let parsed = self.preview.markdown.session.parsed.as_ref();
        let resolved =
            parsed.is_some_and(|p| plinth_richtext::resolve_markdown_anchor(p, &key).is_some());
        let titled = parsed.is_some_and(|p| p.heading_keys().contains(&Some(key)));
        (self.preview.markdown.anchor_box(anchor).is_none() && !titled && !resolved)
            .then_some(Broken::Heading)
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

    /// 第 `index` 个命中项是否为预览自身的控件，而非正文中的文档链接。
    pub(crate) fn markdown_link_is_control(&self, index: usize) -> bool {
        !matches!(
            self.hits.markdown_links.get(index),
            Some((_, MarkdownHit::Link(_)))
        )
    }

    /// 第 `index` 个链接是否为 `[TOC]` 目录项锚点：在实时预览中可直接单击跳转；正文中的
    /// `#锚点` 与 `[[#标题]]` 统一为普通单击进入编辑、按住 `⌘`/`Ctrl` 单击跳转。
    pub(crate) fn markdown_link_is_anchor(&self, index: usize) -> bool {
        self.hits.markdown_direct_links.contains(&index)
    }

    /// 处理预览中链接或内置控件的点击。
    pub(crate) fn open_markdown_link(&mut self, index: usize) {
        if !self.markdown_hits_current() {
            self.request_redraw();
            return;
        }
        let Some((rect, hit)) = self.hits.markdown_links.get(index).cloned() else {
            return;
        };
        match hit {
            MarkdownHit::Control(handle) => {
                use plinth_richtext::{SessionEffect, SessionInput, overlay::ControlHandle};
                if let Some(SessionEffect::DispatchControl(control)) = self
                    .preview
                    .markdown
                    .session
                    .dispatch(SessionInput::Control(handle))
                {
                    match control {
                        ControlHandle::Property(control) => {
                            self.press_property_control(control, rect)
                        }
                        ControlHandle::CodeLanguageBadge(fence) => {
                            self.open_code_language_picker(fence.start.0, rect)
                        }
                        ControlHandle::CalloutKindBadge(block) => {
                            self.open_callout_picker(block.start.0, rect)
                        }
                        ControlHandle::Table { start, action } => {
                            self.press_table_control(start, action, rect)
                        }
                        ControlHandle::BlockGutter(_) => {}
                    }
                }
            }
            MarkdownHit::CopyCode { source, code } => {
                self.preview.markdown.copied_code = None;
                if self.set_clipboard(code.to_string(), false) {
                    let until = web_time::Instant::now() + std::time::Duration::from_millis(1600);
                    self.preview.markdown.copied_code = Some((source, until));
                } else {
                    self.flash(t!("editor-paste-clipboard-unavailable"));
                }
                self.request_redraw();
            }
            MarkdownHit::Task(at) => self.toggle_markdown_task(at),
            MarkdownHit::Action(action) => self.run_preview_action(action),
            MarkdownHit::Link(target) => self.open_markdown_link_target(&target),
        }
    }

    pub(in crate::app) fn run_preview_action(&mut self, action: PreviewAction) {
        match action {
            PreviewAction::CalloutKind(_) => {}
            PreviewAction::ToggleDetails(id) => {
                if !self.preview.markdown.toggled.remove(&id) {
                    self.preview.markdown.toggled.insert(id);
                }
                self.preview.markdown.toggled_now = Some(id);
            }
            PreviewAction::OpenNoteEmbed(target) => {
                self.open_wiki(&target, true);
            }
            PreviewAction::BaseSwitchView {
                embed_key,
                view_idx,
            } => {
                self.preview
                    .base
                    .embed_views
                    .insert(embed_key.to_string(), view_idx);
                self.preview.base.embed_rev = self.preview.base.embed_rev.wrapping_add(1);
                self.request_redraw();
            }
            PreviewAction::BaseToggleCheck {
                rel_path,
                property,
                next_value,
            } => {
                let active_path = self.editor.active().and_then(|d| d.path.as_deref());
                if let Some(root) = self.base_query_root(active_path) {
                    let target = root.join(rel_path.as_ref());
                    let kind = self
                        .preview
                        .base
                        .field_kinds
                        .get(property.as_ref())
                        .copied()
                        .unwrap_or(plinth_preview::markdown::properties::Kind::Checkbox);
                    self.write_note_property(&target, &property, kind, &next_value);
                }
            }
            PreviewAction::BaseOpenWorkspace => {
                self.run_action(crate::keymap::Action::OpenFolder);
            }
            PreviewAction::BaseOpen(target) => {
                let active_path = self.editor.active().and_then(|d| d.path.as_deref());
                if let Some(path) = self.resolve_base_file_path(active_path, &target) {
                    self.open_path(&path);
                } else {
                    self.flash(t!("preview-markdown-link-file-not-found"));
                }
            }
            PreviewAction::BaseOpenNote(rel_path) => {
                let active_path = self.editor.active().and_then(|d| d.path.as_deref());
                if let Some(root) = self.base_query_root(active_path) {
                    let target = root.join(rel_path.as_ref());
                    self.open_markdown_file(&target, "");
                }
            }
        }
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

    pub(in crate::app) fn open_markdown_link_target(&mut self, target: &LinkTarget) {
        match target {
            LinkTarget::Wiki(raw) => self.open_wiki(raw, false),
            LinkTarget::Anchor(anchor) => self.jump_to_anchor(anchor),
            LinkTarget::Footnote { id, is_ref } => {
                let anchor = if *is_ref {
                    format!("fnref-{id}")
                } else {
                    format!("fn-{id}")
                };
                self.jump_to_anchor(&anchor);
            }
            LinkTarget::LocalPath(url) => {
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
                    None => self.flash(t!("preview-markdown-link-file-not-found")),
                }
            }
            LinkTarget::External(url) => {
                if let Err(e) = system::open_url(url) {
                    self.flash(t!(
                        "preview-markdown-link-open-failed",
                        error = e.to_string()
                    ));
                }
            }
        }
    }

    pub(super) fn note_embed(&self, name: &str) -> plinth_typeset::NoteEmbed {
        use plinth_typeset::NoteEmbed;
        let Some(root) = self.active_folder() else {
            return NoteEmbed::Missing;
        };
        match self.wiki_note(name, true) {
            Some(WikiResult::Found(path)) => {
                NoteEmbed::Found(path.strip_prefix(root).unwrap_or(path).to_path_buf())
            }
            Some(WikiResult::Missing) => NoteEmbed::Missing,
            Some(WikiResult::Ambiguous(_)) => NoteEmbed::Ambiguous,
            None => NoteEmbed::Pending,
        }
    }

    fn wiki_note(&self, name: &str, embed: bool) -> Option<WikiResult<'_>> {
        let path = self.editor.active()?.path.as_deref()?;
        let root = self.active_folder()?;
        if self.note_links.root.as_deref() != Some(root) {
            return None;
        }
        let index = self.note_links.index.as_ref()?;
        Some(if embed {
            index.resolve_embed(root, path, name)
        } else {
            index.resolve_wiki(root, path, name)
        })
    }

    fn open_wiki(&mut self, target: &str, embed: bool) {
        match wiki_target(target) {
            Wiki::Heading(heading) => self.jump_to_anchor(&plinth_preview::markdown::slug(heading)),
            Wiki::Note(name, heading) => {
                let anchor =
                    heading.map(|heading| format!("#{}", plinth_preview::markdown::slug(heading)));
                match self.wiki_note(name, embed) {
                    Some(WikiResult::Found(path)) => {
                        let path = path.to_path_buf();
                        self.open_markdown_file(&path, anchor.as_deref().unwrap_or_default());
                    }
                    Some(WikiResult::Ambiguous(paths)) => {
                        let paths = paths.to_vec();
                        self.choose_wiki_note(&paths, anchor);
                    }
                    _ if embed => self.flash(t!("preview-markdown-link-file-not-found")),
                    None if self.editor.root().is_some() => {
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
        self.apply_task_changes(vec![Change {
            start: rope.byte_to_char(at) + 1,
            removed: mark[1..2].to_owned(),
            inserted: next.to_owned(),
        }]);
    }
}

/// 还原网址里 `%xx` 形式的转义；不是合法 UTF-8 时原样返回。
pub(crate) fn percent_decode(text: &str) -> String {
    plinth_core::percent::decode(text).into_owned()
}

impl App {
    pub(in crate::app) fn toggle_selected_markdown_tasks(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        if let Some(reason) = doc.readonly_reason() {
            self.flash(reason);
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let block_sel = if self.markdown_live() {
            self.active_block_selection()
        } else {
            None
        };
        let mut selected_lines = std::collections::BTreeSet::new();
        let last_line = rope.len_lines().saturating_sub(1);
        if let Some(sel) = &block_sel {
            for r in &sel.ranges {
                let from = rope
                    .byte_to_line(r.start.0.min(rope.len_bytes()))
                    .min(last_line);
                let to = rope
                    .byte_to_line(
                        r.end
                            .0
                            .saturating_sub(1)
                            .max(r.start.0)
                            .min(rope.len_bytes()),
                    )
                    .min(last_line);
                for line in from..=to {
                    selected_lines.insert(line);
                }
            }
        } else {
            for selection in std::iter::once(&doc.selection).chain(doc.extra_selections()) {
                let from = rope.char_to_line(selection.from()).min(last_line);
                let end = selection
                    .to()
                    .saturating_sub(usize::from(!selection.is_empty()));
                let to = rope.char_to_line(end).min(last_line);
                for line in from..=to {
                    selected_lines.insert(line);
                }
            }
        }
        let mut candidates = Vec::new();
        let mut candidate_lines = Vec::new();
        for line in selected_lines {
            let line_str = plinth_richtext::line_text(rope, line);
            let Some(parsed) = plinth_preview::markdown::list_syntax::parse_list_line(&line_str)
            else {
                continue;
            };
            let Some(task) = parsed.task else {
                continue;
            };
            candidates.push((line, parsed.marker_end(), task.checked));
            candidate_lines.push(line);
        }
        if candidates.is_empty() {
            return;
        }
        let allowed = plinth_richtext::context::prose_task_lines(rope, &candidate_lines);
        let changes: Vec<_> = candidates
            .into_iter()
            .zip(allowed)
            .filter_map(|((line, box_rel, checked), is_prose)| {
                if !is_prose {
                    return None;
                }
                let byte = rope.line_to_byte(line) + box_rel;
                if byte + 1 >= rope.len_bytes() {
                    return None;
                }
                let b = rope.byte(byte + 1);
                matches!(b, b' ' | b'x' | b'X').then(|| Change {
                    start: rope.byte_to_char(byte) + 1,
                    removed: (b as char).to_string(),
                    inserted: if checked { " " } else { "x" }.to_owned(),
                })
            })
            .collect();
        self.apply_task_changes(changes);
        if let Some(mut sel) = block_sel
            && let Some(doc) = self.editor.active()
            && doc.id == sel.doc
        {
            sel.revision = doc.revision;
            self.preview.markdown.blocks.selection = Some(sel);
            self.preview.markdown.session.overlays.activate(
                plinth_richtext::overlay::ActiveOverlay::BlockSelection(doc.id),
            );
        }
    }

    /// 勾选只替换标记中的一个字符。事务的前后选区都属于用户，不能让撤销选中标记。
    fn apply_task_changes(&mut self, changes: Vec<Change>) {
        let before = self.before_markdown_in_place(None);
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        if changes.is_empty() || !doc.edits_text() {
            return;
        }
        if let Some(reason) = doc.readonly_reason() {
            self.flash(reason);
            return;
        }
        let selection = doc.selection;
        let mut edit = Transaction::new(changes, selection, selection, EditKind::InPlace);
        edit.extra_before = doc.extra_selections().to_vec();
        edit.extra_after.clone_from(&edit.extra_before);
        doc.apply(edit);
        self.after_markdown_commit(before);
        self.request_redraw();
    }

    /// Returns the link destination under the caret in the active Markdown document, if any.
    pub(in crate::app) fn markdown_link_at_caret(&self) -> Option<LinkTarget> {
        let doc = self.editor.active()?;
        let caret = self.live_caret_source()?;
        if self.preview.markdown.is_checked(doc)
            && let Some(parsed) = self.preview.markdown.session.parsed.as_ref()
        {
            return parsed
                .links_with_ranges()
                .into_iter()
                .find(|(range, _)| range.start <= caret && caret <= range.end)
                .map(|(_, target)| target);
        }
        let rope = doc.text().rope()?;
        let line_idx = rope.byte_to_line(caret.min(rope.len_bytes()));
        let line_start = rope.line_to_byte(line_idx);
        let line = rope.line(line_idx).to_string();
        let local_caret = caret.saturating_sub(line_start);
        plinth_preview::markdown::parse(&line)
            .links_with_ranges()
            .into_iter()
            .find(|(range, _)| range.start <= local_caret && local_caret <= range.end)
            .map(|(_, target)| target)
    }

    /// Opens the Markdown link or wiki link at the caret.
    pub(in crate::app) fn open_link_at_caret(&mut self) {
        let Some(target) = self.markdown_link_at_caret() else {
            return;
        };
        self.open_markdown_link_target(&target);
    }

    /// Copies the Markdown link destination at the caret to the clipboard.
    pub(in crate::app) fn copy_link_address_at_caret(&mut self) {
        let Some(target) = self.markdown_link_at_caret() else {
            return;
        };
        let address = target.display_label().into_owned();
        self.set_clipboard(address, false);
        self.flash(t!("settings-copied"));
    }
}

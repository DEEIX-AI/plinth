//! 当前笔记的标题索引、阅读位置与右栏跳转。
use super::*;
use plinth_editor::DocumentId;
use plinth_editor::symbols::{self, Symbol, SymbolKind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use web_time::Instant;

#[derive(Default)]
pub struct OutlineState {
    /// 当前 Markdown 文档提取出的标题列表。
    pub items: Vec<Symbol>,
    /// 标题或折叠状态变化时重建，绘制和滚动都只查可见行。
    pub(crate) left_visible: Vec<usize>,
    /// 最近一次开始提取的文档及版本号。
    source: Option<(DocumentId, u64)>,
    pub(super) generation: u64,
    /// 当前列表所属文档。
    pub(super) shown: Option<DocumentId>,
    /// 后台提取通道（大文件时使用）。
    pending: Option<Receiver<(DocumentId, u64, Vec<Symbol>)>>,
    /// 最近一次观测到的文档及版本号（用于防抖）。
    seen: Option<(DocumentId, u64)>,
    /// 防抖到期时间。
    due: Option<Instant>,
    pub min_heading: u8,
    /// 按标题层级栈压缩后的缩进深度（跳过 `# -> ###` 时仍按 `0 -> 1` 递增）。
    pub(crate) depths: Vec<u8>,
    /// 是否存在包含子标题的父节点（决定是否预留折叠箭头列）。
    pub(crate) has_parents: bool,
}

fn compute_heading_depths(items: &[Symbol]) -> (Vec<u8>, bool) {
    let mut stack: Vec<u8> = Vec::with_capacity(6);
    let mut depths = Vec::with_capacity(items.len());
    for item in items {
        let h = item.heading.max(1);
        while stack.last().is_some_and(|&top| top >= h) {
            stack.pop();
        }
        let depth = stack.len().min(5) as u8;
        stack.push(h);
        depths.push(depth);
    }
    let has_parents = depths.windows(2).any(|pair| pair[1] > pair[0]);
    (depths, has_parents)
}

/// 下级行在下一个同级或上级标题出现时恢复可见。
pub(super) fn collect_visible_rows(
    visible: &mut Vec<usize>,
    depths: impl Iterator<Item = u8>,
    folded: &std::collections::BTreeSet<usize>,
) {
    visible.clear();
    let mut hidden = None;
    for (i, depth) in depths.enumerate() {
        if hidden.is_some_and(|level| depth > level) {
            continue;
        }
        visible.push(i);
        hidden = folded.contains(&i).then_some(depth);
    }
}

impl App {
    pub(in crate::app) fn set_left_heading_folded(&mut self, index: usize, folded: bool) {
        let depths = &self.panels.outline.depths;
        if !depths
            .get(index + 1)
            .is_some_and(|&next| next > depths[index])
        {
            return;
        }
        let set = &mut self.panels.sidebar.left_outline_folded;
        let changed = if folded {
            set.insert(index)
        } else {
            set.remove(&index)
        };
        if changed {
            self.rebuild_left_outline();
            self.request_redraw();
        }
    }

    fn rebuild_left_outline(&mut self) {
        let o = &mut self.panels.outline;
        collect_visible_rows(
            &mut o.left_visible,
            o.depths.iter().copied(),
            &self.panels.sidebar.left_outline_folded,
        );
        self.panels.sidebar.left_outline_scroll = self.left_outline_viewport().metrics().offset;
    }

    /// 即使左右侧栏都没显示大纲，状态栏也可能需要当前位置的章节名。
    fn needs_status_headings(&self) -> bool {
        self.writing_workspace()
            && self.status_bar_shown()
            && self.status_bar_show_position()
            && !self.settings.standalone
            && self.editor.active().is_some_and(|doc| {
                doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                    && doc.holds_file_text()
                    && !doc.is_large()
            })
    }

    /// 允许状态栏在连续输入期间沿用同一文档的章节名，仅供显示。
    pub(in crate::app) fn displayed_headings(&self) -> Option<&[Symbol]> {
        let outline = &self.panels.outline;
        (outline.shown == Some(self.editor.active()?.id)).then_some(&outline.items)
    }

    /// source 在派发时即更新。在途任务结束前不能把旧列表当成新版本的标题。
    pub(in crate::app) fn current_headings(&self) -> Option<&[Symbol]> {
        let doc = self.editor.active()?;
        let outline = &self.panels.outline;
        if outline.source != Some((doc.id, doc.revision)) || outline.pending.is_some() {
            return None;
        }
        self.displayed_headings()
    }

    /// 当前文档是否需要提取标题，与上一次提取到的标题数量无关。
    pub(crate) fn markdown_outline_eligible(&self) -> bool {
        !self.settings.standalone
            && self.active_is_markdown()
            && self.editor.active().is_some_and(|d| {
                d.reading.is_none() && d.diff.is_none() && !d.is_large() && d.edits_text()
            })
    }

    pub(in crate::app) fn outline_view_available(&self) -> bool {
        self.markdown_outline_eligible() && self.preview.markdown.diagram.is_none()
    }

    pub(in crate::app) fn show_outline(&mut self) {
        if self.outline_view_available() {
            self.open_right_panel(super::right_sidebar::RightPanel::Outline);
        }
    }

    /// 文档或排版源发生变化后，标记下一帧重新同步大纲。
    pub(in crate::app) fn outline_source_changed(&mut self) {
        self.panels.outline.source = None;
        self.request_redraw();
    }

    /// 两侧大纲与状态栏共用标题索引。没有使用方时保留折叠状态，暂停提取。
    pub(crate) fn sync_outline(&mut self, now: Instant) -> Option<Instant> {
        let right_outline = self.right_sidebar_present()
            && self.sidebar_tool() == super::right_sidebar::tools::Tool::Outline;
        let status = self.needs_status_headings();
        if !right_outline && !self.sidebar_left_outline() && !status {
            return None;
        }
        if !status && !self.markdown_outline_eligible() {
            if !self.panels.outline.items.is_empty() || self.panels.outline.source.is_some() {
                self.clear_outline_state();
            }
            return None;
        }
        if self.editor.active().is_some_and(|doc| doc.is_pending()) {
            return None;
        }
        let current = self.editor.active().map(|doc| (doc.id, doc.revision));
        let o = &mut self.panels.outline;
        if current == o.source {
            o.due = None;
            return None;
        }
        let switched = current.map(|c| c.0) != o.source.map(|s| s.0);
        if !switched {
            if current != o.seen {
                o.seen = current;
                o.due = Some(now + super::global::SEARCH_DELAY);
            }
            if let Some(due) = o.due.filter(|&due| now < due) {
                return Some(due);
            }
        }
        self.refresh_outline(false);
        None
    }

    fn clear_outline_state(&mut self) {
        let o = &mut self.panels.outline;
        o.generation = o.generation.wrapping_add(1);
        o.items.clear();
        o.left_visible.clear();
        o.source = None;
        o.shown = None;
        o.pending = None;
        o.seen = None;
        o.due = None;
        o.min_heading = 1;
        o.depths.clear();
        o.has_parents = false;
        self.panels.sidebar.left_outline_folded.clear();
        self.panels.sidebar.left_outline_scroll = 0.0;
    }

    /// 原生菜单一旦打开就不能再更换跳转目标。只有在用户主动点开且大纲落后时才立即补齐。
    pub(in crate::app) fn prepare_heading_menu(&mut self) {
        if self.needs_status_headings() && self.current_headings().is_none() {
            self.refresh_outline(true);
        }
    }

    fn refresh_outline(&mut self, immediate: bool) {
        let Some(doc) = self.editor.active() else {
            self.clear_outline_state();
            return;
        };
        let (id, revision) = (doc.id, doc.revision);
        let Some(rope) = doc.text().rope().cloned() else {
            self.clear_outline_state();
            return;
        };
        let language = if doc.highlighter.language().id == "markdown" {
            doc.highlighter.language()
        } else {
            plinth_syntax::find("markdown").unwrap_or(doc.highlighter.language())
        };
        let o = &mut self.panels.outline;
        o.source = Some((id, revision));
        o.seen = o.source;
        o.due = None;
        o.pending = None;

        const INLINE_OUTLINE_BYTES: usize = 64 * 1024;
        if immediate || self.link.proxy.is_none() || rope.len_bytes() <= INLINE_OUTLINE_BYTES {
            let mut items = symbols::symbols(&rope, language);
            items.retain(|s| s.kind == SymbolKind::Heading);
            self.apply_outline(Some(id), items);
            return;
        }
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let (sender, receiver) = mpsc::channel();
        plinth_editor::background::spawn(move || {
            let mut items = symbols::symbols(&rope, language);
            items.retain(|s| s.kind == SymbolKind::Heading);
            let _ = sender.send((id, revision, items));
            let _ = proxy.send_event(BackgroundJob::Outline.into());
        });
        self.panels.outline.pending = Some(receiver);
    }

    /// 接收后台提取的 Markdown 标题结果。
    pub(in crate::app) fn poll_outline(&mut self) {
        let Some(receiver) = self.panels.outline.pending.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok((id, revision, items)) if self.panels.outline.source == Some((id, revision)) => {
                self.apply_outline(Some(id), items);
            }
            Ok(_) | Err(TryRecvError::Disconnected) => self.panels.outline.source = None,
            Err(TryRecvError::Empty) => self.panels.outline.pending = Some(receiver),
        }
    }

    fn apply_outline(&mut self, id: Option<DocumentId>, items: Vec<Symbol>) {
        let min_heading = items.iter().map(|s| s.heading.max(1)).min().unwrap_or(1);
        let (depths, has_parents) = compute_heading_depths(&items);
        let doc_changed = self.panels.outline.shown != id;
        let o = &mut self.panels.outline;
        o.generation = o.generation.wrapping_add(1);
        o.items = items;
        o.min_heading = min_heading;
        o.depths = depths;
        o.has_parents = has_parents;
        o.shown = id;
        if doc_changed {
            self.panels.sidebar.left_outline_folded.clear();
            self.panels.sidebar.left_outline_scroll = 0.0;
        }
        self.rebuild_left_outline();
        self.request_redraw();
    }

    /// 保留原有会话保存接口；旧符号折叠树已移除，此处返回工作区原有记录以保持文件格式兼容。
    pub(in crate::app) fn outline_session(&self, root: &Path) -> Vec<(PathBuf, Vec<String>)> {
        self.state
            .session_for(root)
            .map(|s| s.outline.clone())
            .unwrap_or_default()
    }

    /// 返回当前阅读位置或光标所在标题的下标。
    pub(crate) fn outline_current(&self) -> Option<usize> {
        let doc = self.editor.active()?;
        let items = &self.panels.outline.items;
        if items.is_empty() {
            return None;
        }
        if doc.preview_mode() != plinth_editor::PreviewMode::Source
            && let Some(laid) = self.preview.markdown.session.layout.as_ref()
            && let Some(rope) = doc.text().rope()
        {
            let md = &self.preview.markdown;
            let (scroll, max, area_h) = (md.scroll(), md.max_scroll(), md.area.h);
            let probe = if max > 0.0 && scroll >= max - 1.0 {
                scroll + area_h * 0.5
            } else {
                scroll + 24.0
            };
            let line_count = doc.text().line_count();
            return Some(heading_at_probe(items, |item| {
                let line = item.line.min(line_count.saturating_sub(1));
                let byte = rope.line_to_byte(line);
                let raw = laid
                    .source_top(byte)
                    .unwrap_or_else(|| laid.y_of_line(line as f32, line_count));
                laid.content_y(raw).max(0.0) <= probe
            }));
        }

        let line = doc.text().pos_to_line_col(doc.selection.head).0;
        Some(heading_at_probe(items, |item| item.line <= line))
    }

    pub(in crate::app) fn jump_to_outline(&mut self, i: usize) {
        let Some(symbol) = self.panels.outline.items.get(i) else {
            return;
        };
        let (line, col, len) = (symbol.line, symbol.col, symbol.name.chars().count());
        if self.markdown_shown_area().is_some()
            && self
                .editor
                .active()
                .is_some_and(|d| d.preview_mode() != plinth_editor::PreviewMode::Source)
        {
            self.focus = Focus::Editor;
            self.when_loaded(move |app| app.jump_to_markdown_heading(line, col, len));
        } else {
            self.jump_to(line, col, len);
        }
    }
}

// 标题按原文行号排列。首个标题之前仍高亮第一项，相同位置取最后一项。
fn heading_at_probe<T>(items: &[T], reached: impl FnMut(&T) -> bool) -> usize {
    items.partition_point(reached).saturating_sub(1)
}

#[test]
fn scroll_pacing_outline_work_is_bounded_even_at_document_end() {
    let count: usize = 100_000;
    let items: Vec<_> = (0..count).collect();
    for reached in [0, 1, 2, 50_000, count - 1, count] {
        let mut probes = 0;
        let current = heading_at_probe(&items, |&idx| {
            probes += 1;
            idx < reached
        });
        assert_eq!(current, reached.saturating_sub(1));
        assert!(probes <= 18, "visited {probes} of {count} headings");
    }
}

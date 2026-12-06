//! 可编辑 Markdown 的鼠标选区。原文命中使用字节偏移，文档选区使用字符偏移。

use plinth_core::{Lines, Selection, movement};
use plinth_editor::DocumentId;

use crate::app::{App, Drag};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SelectionUnit {
    Character,
    Word,
    Paragraph,
    /// 段落边界尚未就绪时，本次手势按原文行扩选。
    Line,
}

struct SelectionTarget {
    position: usize,
    selection: Selection,
}

#[derive(Clone)]
pub(super) struct LiveDrag {
    origin: Selection,
    unit: SelectionUnit,
    document: DocumentId,
    revision: u64,
    tail_click: Option<(f32, f32)>,
    table_anchor: Option<(usize, std::ops::Range<usize>, usize, usize)>,
}

impl LiveDrag {
    fn matches_doc(&self, document: DocumentId, revision: u64) -> bool {
        self.document == document && self.revision == revision
    }

    fn extend_to(&self, target: SelectionTarget) -> Selection {
        if self.unit != SelectionUnit::Character && target.position < self.origin.anchor {
            Selection::new(self.origin.head, target.selection.anchor)
        } else {
            Selection::new(self.origin.anchor, target.selection.head)
        }
    }
}

impl App {
    /// 选择期间沿用起选时的语法显示位置。输入法组字仍跟随实际光标。
    pub(crate) fn live_layout_leaf(&mut self) -> Option<super::LiveLeaf> {
        if !self.live_editing() {
            self.preview.markdown.session.live.clear_layout_caret();
            return None;
        }
        let doc = self.editor.active()?;
        let caret = self.live_caret_source()?;
        let composing = !self.preedit_at(crate::app::Focus::Editor).is_empty();
        let preview = &self.preview.markdown;
        let selecting = !doc.selection.is_empty()
            || (self.pointer.drag == Drag::MarkdownText
                && preview
                    .live_drag
                    .as_ref()
                    .is_some_and(|drag| drag.matches_doc(doc.id, doc.revision)));
        if selecting && !composing {
            let at = preview
                .session
                .live
                .layout_caret_for(doc.id, doc.revision)?;
            return self.live_leaf_at(at);
        }
        let leaf = self.live_leaf_at(caret);
        if !selecting {
            if leaf.is_some() {
                self.preview
                    .markdown
                    .session
                    .live
                    .set_layout_caret(doc.id, doc.revision, caret);
            } else {
                self.preview.markdown.session.live.clear_layout_caret();
            }
        }
        leaf
    }

    /// 单击定位、双击选词、三击选段。按住 ⇧ 单击时扩展已有选区。
    pub(super) fn click_live(&mut self, x: f32, y: f32, native_click_count: Option<u8>) {
        self.click_live_inner(x, y, native_click_count, true);
    }

    pub(super) fn click_live_inner(
        &mut self,
        x: f32,
        y: f32,
        native_click_count: Option<u8>,
        allow_margin: bool,
    ) {
        self.ime.preedit.clear();
        self.preview.markdown.selection = None;
        self.preview.markdown.blocks.clear_selection();
        self.preview.markdown.session.live.clear_navigation();
        self.request_redraw();

        let count = if let Some(count) = native_click_count {
            self.pointer.last_click = None;
            count
        } else {
            self.click_count(x, y)
        };
        let clicked_cell = self.table_cell_at(x, y);
        let shift = self.pointer.modifiers.shift_key();
        if allow_margin
            && count == 1
            && !shift
            && clicked_cell.is_none()
            && self.try_start_margin_marquee(x, y)
        {
            return;
        }
        if count == 1
            && shift
            && let Some((hit, r1, c1)) = &clicked_cell
        {
            if let Some(mut sel) = self
                .active_table_selection()
                .filter(|s| s.block == hit.block)
            {
                sel.focus = (*r1, *c1);
                self.preview.markdown.table_selection = Some(sel);
                return;
            }
            if let Some(doc) = self.editor.active()
                && let Some(rope) = doc.text().rope()
                && let Some(caret) = self.live_caret_source()
                && hit.range.contains(&caret)
                && let end = hit.range.end.min(rope.len_bytes())
                && let text = rope.byte_slice(hit.range.start..end).to_string()
                && let Some((r0, c0)) =
                    plinth_preview::markdown::cells::cell_at(&text, caret - hit.range.start)
                && (r0, c0) != (*r1, *c1)
            {
                self.preview.markdown.table_selection = Some(super::TableSelection {
                    doc: doc.id,
                    revision: doc.revision,
                    block: hit.block,
                    range: hit.range.clone(),
                    anchor: (r0, c0),
                    focus: (*r1, *c1),
                });
                if let Some(doc) = self.editor.active_mut() {
                    let p = doc.selection.anchor;
                    doc.selection = Selection::point(p);
                }
                return;
            }
        }
        self.preview.markdown.table_selection = None;
        self.preview.markdown.session.live.clear_virtual_tail();
        let tail = count == 1
            && self.pointer.modifiers.is_empty()
            && self
                .preview
                .markdown
                .session
                .layout
                .as_ref()
                .is_some_and(|layout| {
                    let preview = &self.preview.markdown;
                    y >= preview.area.y + layout.body_bottom() - preview.scroll()
                });
        let mut source = if tail {
            self.editor
                .active()
                .and_then(|doc| doc.text().rope())
                .map(|rope| rope.len_bytes())
        } else {
            self.live_click_source(x, y)
        };
        if let Some((hit, r, c)) = &clicked_cell
            && let Some(doc) = self.editor.active()
            && let Some(rope) = doc.text().rope()
            && let end = hit.range.end.min(rope.len_bytes())
            && hit.range.start < end
        {
            let text = rope.byte_slice(hit.range.start..end).to_string();
            if let Some(bounds) = plinth_preview::markdown::cells::cell_bounds(&text, *r, *c) {
                let abs = (hit.range.start + bounds.start)..=(hit.range.start + bounds.end);
                if source.is_none_or(|s| !abs.contains(&s))
                    && let Some(cell_caret) =
                        plinth_preview::markdown::cells::cell_caret(&text, *r, *c)
                {
                    source = Some(hit.range.start + cell_caret);
                }
            }
        }
        let Some(source) = source else {
            self.start_live_editing();
            return;
        };
        let slop = self.repeat_slop();
        let max_bytes = self
            .editor
            .active()
            .and_then(|doc| doc.text().rope())
            .map_or(0, ropey::Rope::len_bytes);
        let source = if count == 1 {
            self.preview.markdown.last_live_click = Some((web_time::Instant::now(), x, y, source));
            source
        } else if count == 2
            && let Some((at, px, py, prev)) = self.preview.markdown.last_live_click
            && at.elapsed() <= std::time::Duration::from_millis(500)
            && (x - px).hypot(y - py) <= slop
            && prev <= max_bytes
        {
            prev
        } else {
            self.preview.markdown.last_live_click = None;
            source
        };
        let Some((unit, mut target)) = self.selection_from_click(source, count) else {
            return;
        };
        if let Some((hit, r, c)) = &clicked_cell
            && let Some(doc) = self.editor.active()
            && let Some(rope) = doc.text().rope()
            && let end = hit.range.end.min(rope.len_bytes())
            && hit.range.start < end
        {
            let text = rope.byte_slice(hit.range.start..end).to_string();
            if let Some(content) =
                plinth_preview::markdown::cells::cell_content_bounds(&text, *r, *c)
            {
                let lo = rope.byte_to_char((hit.range.start + content.start).min(end));
                let hi = rope.byte_to_char((hit.range.start + content.end).min(end));
                let a = target.selection.anchor.clamp(lo, hi);
                let h = target.selection.head.clamp(lo, hi);
                target.selection = Selection::new(a, h);
                target.position = target.position.clamp(lo, hi);
            }
        }
        let upstream = count == 1 && self.live_row_affinity(source, y);

        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        doc.goal_cell = None;
        doc.record_cursors();
        doc.collapse_selections();
        let origin = if unit == SelectionUnit::Character && shift {
            let anchor = doc.selection.anchor;
            doc.selection = Selection::new(anchor, target.position);
            Selection::point(anchor)
        } else {
            doc.selection = target.selection;
            target.selection
        };

        self.preview
            .markdown
            .session
            .live
            .begin_reveal_gesture(doc.id, doc.revision);
        self.preview.markdown.session.live.record_click(
            doc.id,
            source,
            upstream,
            target.position,
            doc.revision,
        );
        self.preview.markdown.live_drag = Some(LiveDrag {
            origin,
            unit,
            document: doc.id,
            revision: doc.revision,
            tail_click: tail.then_some((x, y)),
            table_anchor: clicked_cell.map(|(hit, r, c)| (hit.block, hit.range, r, c)),
        });
        self.pointer.drag = Drag::MarkdownText;
        self.reset_blink();
    }

    /// 按发起拖动时的单位扩展选区。
    pub(super) fn drag_live(&mut self, x: f32, y: f32) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let (doc_id, doc_rev) = (doc.id, doc.revision);
        let Some(drag) = self
            .preview
            .markdown
            .live_drag
            .as_mut()
            .filter(|drag| drag.matches_doc(doc_id, doc_rev))
        else {
            return;
        };
        if let Some((a, b)) = drag.tail_click {
            if (x - a).abs().max((y - b).abs()) <= 2.0 {
                return;
            }
            drag.tail_click = None;
        }
        let drag = drag.clone();
        if drag.unit == SelectionUnit::Character
            && let Some((block, ref range, r0, c0)) = drag.table_anchor
            && let Some((hit, r1, c1)) = self.table_cell_in(block, x, y)
        {
            if (r1, c1) != (r0, c0) {
                self.preview.markdown.table_selection = Some(super::TableSelection {
                    doc: doc_id,
                    revision: doc_rev,
                    block,
                    range: range.clone(),
                    anchor: (r0, c0),
                    focus: (r1, c1),
                });
                if let Some(doc) = self.editor.active_mut() {
                    let p = doc.selection.anchor;
                    doc.selection = Selection::point(p);
                }
                self.request_redraw();
                return;
            }
            self.preview.markdown.table_selection = None;
            self.preview.markdown.session.live.clear_virtual_tail();
            let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
                return;
            };
            let end = hit.range.end.min(rope.len_bytes());
            let text = rope.byte_slice(hit.range.start..end).to_string();
            let Some(bounds) = plinth_preview::markdown::cells::cell_bounds(&text, r0, c0) else {
                return;
            };
            let min_byte = hit.range.start + bounds.start;
            let max_byte = hit.range.start + bounds.end;
            let fallback = hit.range.start
                + plinth_preview::markdown::cells::cell_caret(&text, r0, c0)
                    .unwrap_or(bounds.start);
            let source = self
                .preview
                .markdown
                .source_at(x, y)
                .map_or(fallback, |s| s.clamp(min_byte, max_byte));
            let Some(target) = self.selection_target(source, drag.unit) else {
                return;
            };
            let Some(doc) = self.editor.active_mut() else {
                return;
            };
            doc.selection = drag.extend_to(target);
            self.reset_blink();
            return;
        }
        let Some(source) = self.preview.markdown.source_at(x, y) else {
            return;
        };
        let Some(target) = self.selection_target(source, drag.unit) else {
            return;
        };
        let upstream = drag.unit == SelectionUnit::Character && self.live_row_affinity(source, y);

        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        self.preview
            .markdown
            .session
            .live
            .set_line_end(upstream, target.position, doc.revision);
        doc.selection = drag.extend_to(target);
        self.reset_blink();
    }

    pub(in crate::app) fn finish_markdown_drag(&mut self) {
        let drag = self.preview.markdown.live_drag.take();
        if let Some(drag) = drag
            && let Some(doc) = self
                .editor
                .active()
                .filter(|doc| doc.id == drag.document && doc.revision == drag.revision)
        {
            let old = doc.selection;
            let (id, revision) = (doc.id, doc.revision);
            if drag.tail_click.is_some() && old.is_empty() {
                self.open_paragraph_below_body();
            } else if drag.table_anchor.is_none()
                && let Some(range) = self.markdown_operation_range()
            {
                self.preview
                    .markdown
                    .session
                    .live
                    .remember_gesture_selection(id, revision, old, range);
            }
        }
        self.preview.markdown.session.live.end_reveal_gesture();
        self.request_redraw();
    }

    /// 编辑和复制时补齐隐藏的语法。已展开的标记可以按实际选区单独编辑。
    pub(in crate::app) fn markdown_operation_range(&self) -> Option<std::ops::Range<usize>> {
        let doc = self.editor.active()?;
        let selection = doc.selection;
        if !self.markdown_live() || selection.is_empty() || doc.has_cursors() {
            return None;
        }
        let rope = doc.text().rope()?;
        let preview = &self.preview.markdown;
        if let Some(range) =
            preview
                .session
                .live
                .gesture_selection_for(doc.id, doc.revision, selection)
        {
            return Some(range);
        }
        let fresh = preview.doc == Some(doc.id) && preview.checked == Some(doc.revision);
        let revealed_at = preview.session.live.layout_caret_for(doc.id, doc.revision);
        Some(plinth_richtext::clipboard::operation_range(
            rope,
            selection,
            preview.session.parsed.as_deref(),
            fresh,
            revealed_at,
        ))
    }

    /// 点击正文时，选区从属性面板下方的原文开始。
    fn live_click_source(&self, x: f32, y: f32) -> Option<usize> {
        let body_start = self.property_body_start().and_then(|at| {
            let rope = self.editor.active()?.text().rope()?;
            Some(rope.char_to_byte(at))
        });
        self.preview
            .markdown
            .source_at(x, y)
            .map(|source| source.max(body_start.unwrap_or(0)))
            .or(body_start)
    }

    /// 在按下时决定整次手势使用的单位。
    fn selection_from_click(
        &self,
        source: usize,
        count: u8,
    ) -> Option<(SelectionUnit, SelectionTarget)> {
        let unit = match count {
            2 => SelectionUnit::Word,
            3 => SelectionUnit::Paragraph,
            _ => SelectionUnit::Character,
        };
        match self.selection_target(source, unit) {
            Some(target) => Some((unit, target)),
            None if unit == SelectionUnit::Paragraph => {
                let target = self.selection_target(source, SelectionUnit::Line)?;
                Some((SelectionUnit::Line, target))
            }
            None => None,
        }
    }

    /// 计算按下及拖动位置的选区。段落结构暂不可用时返回 `None`。
    fn selection_target(&self, source: usize, unit: SelectionUnit) -> Option<SelectionTarget> {
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        let source = source.min(rope.len_bytes());
        let position = movement::snap_to_grapheme(doc.text(), rope.byte_to_char(source));
        let selection = match unit {
            SelectionUnit::Character => Selection::point(position),
            SelectionUnit::Word => {
                let (start, end) = movement::word_at(doc.text(), position);
                Selection::new(start, end)
            }
            SelectionUnit::Paragraph => self.paragraph_selection(doc, rope, source)?,
            SelectionUnit::Line => {
                let span = doc.text().line_span(rope.char_to_line(position));
                Selection::new(span.start, span.end)
            }
        };
        Some(SelectionTarget {
            position,
            selection,
        })
    }
}

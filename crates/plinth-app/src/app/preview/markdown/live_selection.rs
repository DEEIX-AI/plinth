//! 可编辑 Markdown 的鼠标选区。原文命中使用字节偏移，文档选区使用字符偏移。

use plinth_core::Selection;
use plinth_editor::DocumentId;
use plinth_richtext::clipboard::SelectionContext;
use plinth_richtext::selection::{SelectionTarget, SelectionUnit};

use crate::app::MarkdownDrag;
use crate::app::{App, Drag};

pub(super) type LiveDrag = plinth_richtext::LiveDrag<DocumentId>;

impl App {
    /// 选择期间沿用起选时的语法显示位置。输入法组字仍跟随实际光标。
    pub(crate) fn live_layout_leaf(&self) -> Option<super::LiveLeaf> {
        if !self.live_editing() || self.virtual_tail_active() {
            return None;
        }
        let doc = self.editor.active()?;
        let caret = self.live_caret_source()?;
        let composing = !self.preedit_at(crate::app::Focus::Editor).is_empty();
        let preview = &self.preview.markdown;
        let selecting = !doc.selection.is_empty()
            || (self.pointer.drag == Drag::Markdown(MarkdownDrag::Text)
                && preview
                    .live_drag
                    .as_ref()
                    .is_some_and(|drag| drag.matches_doc(doc.id, doc.revision)));
        // A divider has no text caret in the painted frame. When navigation
        // measures its source, use the rule itself, not the last text anchor.
        let selecting = selecting && self.selected_rule().is_none();
        if selecting && !composing {
            let at = preview
                .session
                .live
                .layout_caret_for(doc.id, doc.revision)?;
            return self.live_leaf_at(at);
        }
        let mut leaf = self.live_leaf_at(caret);
        if !selecting
            && preview.editing.typed_rule == Some((doc.id, doc.revision, doc.selection.head))
            && let Some(l) = &mut leaf
        {
            l.typing_rule = true;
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
        let before = self.markdown_point();
        self.resolve_live_click(x, y, native_click_count, allow_margin);
        self.finish_document_navigation(before);
    }

    fn resolve_live_click(
        &mut self,
        x: f32,
        y: f32,
        native_click_count: Option<u8>,
        allow_margin: bool,
    ) {
        let Some(hit) = self.frame_hit(x, y) else {
            self.request_redraw();
            return;
        };
        let shift = self.pointer.modifiers.shift_key();
        if shift
            && let Some(doc) = self.editor.active()
            && let Some(text) = doc.text().rope()
            && let Some(byte) = hit.source
            && !hit.accepts(
                self,
                Selection::new(
                    doc.selection.anchor,
                    text.byte_to_char(byte.min(text.len_bytes())),
                ),
            )
        {
            self.request_redraw();
            return;
        }
        self.clear_rule_target();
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
        // 图片两侧和源码框首尾共享原文位置。点回正文时先收起源码，按原有画面命中。
        if !shift
            && self.hits.markdown_source_targets.iter().any(|t| {
                t.drawer_open
                    && t.kind == plinth_typeset::SourceBlockKind::Image
                    && !t.rect.contains(x, y)
                    && !t.preview_rect.is_some_and(|r| r.contains(x, y))
                    && self.markdown_version_matches(t.version)
            })
        {
            self.close_source_drawer();
        }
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
            && let Some(doc) = self.editor.active()
            && let Some(rope) = doc.text().rope()
            && let active = self.active_table_selection()
            && let Some(next) = plinth_richtext::table::shift_click_table_selection(
                self.markdown_parse_options(),
                (doc.id, doc.revision),
                rope,
                hit,
                (*r1, *c1),
                active.as_ref(),
                self.live_caret_source(),
            )
        {
            let had_active = active.as_ref().is_some_and(|s| s.range == hit.range);
            self.set_table_selection_overlay(next);
            if !had_active && let Some(doc) = self.editor.active_mut() {
                let p = doc.selection.anchor;
                doc.selection = Selection::point(p);
            }
            return;
        }
        self.clear_table_selection_overlay();
        self.preview.markdown.session.live.clear_virtual_tail();
        // 与源码按钮共用单张图的精确范围，不能用上一版本的命中区选择新内容。
        let image = self.hits.markdown_source_targets.iter().rev().find(|t| {
            !t.drawer_open && t.image.is_some_and(|i| i.editable) && t.rect.contains(x, y)
        });
        if image.is_some_and(|hit| !self.markdown_version_matches(hit.version)) {
            return;
        }
        let image = image.map(|hit| hit.range.clone());
        let tail = count == 1
            && image.is_none()
            && clicked_cell.is_none()
            && self.pointer.modifiers.is_empty()
            && hit.below_body;
        let (open_mermaid, open_mermaid_rects) = self.open_mermaid_drawer_state();
        if count == 1
            && !shift
            && self.handle_live_source_block_click(
                (x, y),
                &LiveBlockClickContext {
                    tail,
                    has_image: image.is_some(),
                    has_cell: clicked_cell.is_some(),
                    open_mermaid,
                    open_mermaid_rects,
                },
            )
        {
            return;
        }
        let mut source = if let Some(range) = &image {
            Some(range.start)
        } else if tail {
            self.editor
                .active()
                .and_then(|doc| doc.text().rope())
                .map(|rope| rope.len_bytes())
        } else {
            self.live_click_source(hit.source)
        };
        let mut missing = None;
        if let Some((hit, r, c)) = &clicked_cell
            && let Some(doc) = self.editor.active()
            && let Some(rope) = doc.text().rope()
        {
            if let Some(cell) = plinth_richtext::commands::missing_table_cell(
                self.markdown_parse_options(),
                rope,
                &hit.range,
                (*r, *c),
            ) {
                source = Some(cell.anchor);
                missing = Some(super::TableSelection {
                    doc: doc.id,
                    revision: doc.revision,
                    block: hit.block,
                    range: hit.range.clone(),
                    anchor: (*r, *c),
                    focus: (*r, *c),
                });
            } else {
                source = plinth_richtext::table::snap_click_byte_to_cell(
                    self.markdown_parse_options(),
                    rope,
                    &hit.range,
                    *r,
                    *c,
                    source,
                );
            }
        }
        let Some(source) = source else {
            self.start_live_editing();
            return;
        };
        let source = if count == 1 && !tail && clicked_cell.is_none() && !hit.shifted() {
            self.snap_trailing_inline_click(source)
        } else {
            source
        };
        let slop = self.repeat_slop();
        let source = if let Some(doc) = self.editor.active() {
            let max_bytes = doc.text().rope().map_or(0, ropey::Rope::len_bytes);
            self.preview.markdown.session.live.resolve_click_source(
                doc.id,
                doc.revision,
                count,
                x,
                y,
                source,
                slop,
                max_bytes,
            )
        } else {
            source
        };
        let Some((mut unit, mut target)) = self.selection_from_click(
            source,
            if missing.is_some() { 1 } else { count },
            image.as_ref(),
        ) else {
            return;
        };
        if let Some((hit, r, c)) = &clicked_cell
            && let Some(doc) = self.editor.active()
            && let Some(rope) = doc.text().rope()
            && let Some((clamped, pos)) = plinth_richtext::table::clamp_selection_to_cell(
                self.markdown_parse_options(),
                rope,
                &hit.range,
                *r,
                *c,
                target.selection,
                target.position,
            )
        {
            target.selection = clamped;
            target.position = pos;
        }
        if !hit.accepts(self, target.selection) {
            return;
        }
        if self.pointer.modifiers.is_empty()
            && !tail
            && clicked_cell.is_none()
            && image.is_none()
            && let Some(selection) = self.rule_click(source, count, &hit)
        {
            unit = SelectionUnit::Character;
            target.selection = selection;
            target.position = selection.head;
        }
        let upstream =
            !hit.shifted() && image.is_none() && count == 1 && self.live_row_affinity(source, y);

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
        self.pointer.drag = Drag::Markdown(MarkdownDrag::Text);
        if let Some(sel) = missing {
            self.set_table_selection_overlay(sel);
        }
        if tail {
            self.open_paragraph_below_body();
        }
        if self.markdown_hide_syntax() {
            if let Some(head) = self.editor.active().map(|d| d.selection.head) {
                self.seamless_settle_caret(head);
            }
            if count == 1 && !shift && !tail && image.is_none() {
                self.open_seamless_popover_after_click();
            } else {
                self.close_seamless_popovers();
            }
        }
        if open_mermaid
            && !open_mermaid_rects.is_some_and(|(drawer_rect, _)| drawer_rect.contains(x, y))
            && !self.caret_in_source_drawer()
        {
            self.close_source_drawer();
        }
        self.reset_blink();
    }

    fn open_mermaid_drawer_state(
        &self,
    ) -> (
        bool,
        Option<(plinth_render::Rect, Option<plinth_render::Rect>)>,
    ) {
        let open_mermaid = self
            .preview
            .markdown
            .session
            .drawer
            .as_ref()
            .is_some_and(|d| {
                d.kind == plinth_typeset::SourceBlockKind::Mermaid
                    && self.editor.active().is_some_and(|doc| doc.id == d.doc)
            });
        let open_mermaid_rects = open_mermaid
            .then(|| {
                self.hits
                    .markdown_source_targets
                    .iter()
                    .find(|t| t.drawer_open && t.kind == plinth_typeset::SourceBlockKind::Mermaid)
                    .map(|t| (t.rect, t.preview_rect))
            })
            .flatten();
        (open_mermaid, open_mermaid_rects)
    }

    fn handle_live_source_block_click(
        &mut self,
        (x, y): (f32, f32),
        ctx: &LiveBlockClickContext,
    ) -> bool {
        if ctx
            .open_mermaid_rects
            .is_some_and(|(drawer_rect, preview_rect)| {
                preview_rect.is_some_and(|pr| pr.contains(x, y)) && !drawer_rect.contains(x, y)
            })
        {
            self.pointer.last_click = None;
            self.close_source_drawer();
            return true;
        }
        if !ctx.tail
            && !ctx.has_cell
            && !self.markdown_hide_syntax()
            && self
                .editor
                .active()
                .is_some_and(|doc| doc.edits_text() && doc.readonly_reason().is_none())
            && let Some(mermaid_target) = self
                .hits
                .markdown_source_targets
                .iter()
                .find(|t| {
                    !t.drawer_open
                        && t.kind == plinth_typeset::SourceBlockKind::Mermaid
                        && t.rect.contains(x, y)
                })
                .cloned()
        {
            self.pointer.last_click = None;
            self.toggle_source_drawer_for_target(&mermaid_target);
            return true;
        }
        if !ctx.tail
            && !ctx.has_image
            && !ctx.has_cell
            && self.hits.markdown_source_targets.iter().any(|t| {
                !t.drawer_open
                    && matches!(
                        t.kind,
                        plinth_typeset::SourceBlockKind::Math
                            | plinth_typeset::SourceBlockKind::Mermaid
                            | plinth_typeset::SourceBlockKind::Image
                            | plinth_typeset::SourceBlockKind::Base
                            | plinth_typeset::SourceBlockKind::Html
                    )
                    && t.rect.contains(x, y)
            })
        {
            if ctx.open_mermaid {
                self.close_source_drawer();
            }
            if let Some(doc) = self.editor.active_mut()
                && !doc.selection.is_empty()
            {
                doc.selection = Selection::point(doc.selection.head);
            }
            self.focus = crate::app::Focus::Editor;
            return true;
        }
        false
    }

    /// 按发起拖动时的单位扩展选区。
    pub(super) fn drag_live(&mut self, x: f32, y: f32) {
        let before = self.markdown_point();
        self.extend_live_selection(x, y);
        self.finish_document_navigation(before);
    }

    fn extend_live_selection(&mut self, x: f32, y: f32) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let (doc_id, doc_rev) = (doc.id, doc.revision);
        let Some(hit) = self.frame_hit(x, y) else {
            return;
        };
        let below_body = hit.below_body;
        if self
            .preview
            .markdown
            .live_drag
            .as_ref()
            .is_some_and(|drag| drag.matches_doc(doc_id, doc_rev))
            && self.virtual_tail_active()
            && below_body
        {
            return;
        }
        let Some(drag) = self
            .preview
            .markdown
            .live_drag
            .as_mut()
            .filter(|drag| drag.matches_doc(doc_id, doc_rev))
        else {
            return;
        };
        if drag.consume_tail_deadzone(x, y) {
            return;
        }
        let drag = drag.clone();
        if drag.unit == SelectionUnit::Character
            && let Some((block, ref range, r0, c0)) = drag.table_anchor
            && let Some((r1, c1)) = self.table_cell_in(range.start, x, y)
        {
            if (r1, c1) != (r0, c0) {
                self.set_table_selection_overlay(super::TableSelection {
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
            if self.selected_missing_cell().is_some() {
                return;
            }
            self.clear_table_selection_overlay();
            self.preview.markdown.session.live.clear_virtual_tail();
            let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
                return;
            };
            let hit_byte = hit.source;
            let Some(source) = plinth_richtext::table::clamp_drag_byte_to_cell(
                self.markdown_parse_options(),
                rope,
                range,
                r0,
                c0,
                hit_byte,
            ) else {
                return;
            };
            let Some(target) = self.selection_target(source, drag.unit) else {
                return;
            };
            let upstream =
                drag.unit == SelectionUnit::Character && self.live_row_affinity(source, y);
            let next = drag.extend_to(target);
            let Some(doc) = self.editor.active_mut() else {
                return;
            };
            self.preview.markdown.session.live.set_line_end(
                upstream,
                target.position,
                doc.revision,
            );
            doc.selection = next;
            self.reset_blink();
            return;
        }
        let Some(source) = hit.source else {
            return;
        };
        let source = if !hit.shifted() && drag.unit == SelectionUnit::Character {
            self.snap_trailing_inline_click(source)
        } else {
            source
        };
        let Some(target) = self.selection_target(source, drag.unit) else {
            return;
        };
        let upstream = !hit.shifted()
            && drag.unit == SelectionUnit::Character
            && self.live_row_affinity(source, y);

        let next = drag.extend_to(target);
        if !hit.accepts(self, next) {
            return;
        }
        let next = if !hit.shifted() && drag.unit == SelectionUnit::Character && !next.is_empty() {
            self.collapse_hidden_trailing_syntax_drag(drag.origin, next)
        } else {
            next
        };
        if !next.is_empty() {
            self.preview.markdown.session.live.clear_virtual_tail();
        }
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        self.preview
            .markdown
            .session
            .live
            .set_line_end(upstream, target.position, doc.revision);
        doc.selection = next;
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
                if !self.virtual_tail_active() {
                    self.open_paragraph_below_body();
                }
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

    /// 按当前文档核对图片边界，排版尚未追上键入时也不依赖上一帧的命中区。
    pub(in crate::app) fn live_image_starting_at(
        &self,
        at: usize,
    ) -> Option<std::ops::Range<usize>> {
        let source = self.live_source()?;
        source
            .image_range_at(&source.leaf_at(at)?, at)
            .filter(|image| image.start == at)
    }

    /// 鼠标或键盘恰好选中一张图时，操作的对象是图本身，保留外围的列表和引用标记。
    pub(super) fn single_image_selected(&self) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let selection = doc.selection;
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if selection.is_empty() || !matches!(rope.get_char(selection.from()), Some('!' | '<')) {
            return false;
        }
        let start = rope.char_to_byte(selection.from());
        let end = rope.char_to_byte(selection.to().min(rope.len_chars()));
        self.live_image_starting_at(start)
            .is_some_and(|range| range.end == end)
    }

    /// 编辑和复制时补齐隐藏的语法。已展开的标记可以按实际选区单独编辑。
    pub(in crate::app) fn markdown_operation_range(&self) -> Option<std::ops::Range<usize>> {
        self.markdown_operation().map(|(_, range)| range)
    }

    pub(super) fn markdown_selection_context(&self) -> Option<SelectionContext<'_>> {
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        Some(match self.live_source() {
            Some(source) => SelectionContext::from_source(&source, doc.selection),
            None => SelectionContext::unparsed(rope, doc.selection),
        })
    }

    /// 固定操作前的语法证据，供选区扩展和随后执行的替换或复制共用。
    pub(super) fn markdown_operation(
        &self,
    ) -> Option<(SelectionContext<'_>, std::ops::Range<usize>)> {
        if self.caret_in_source_drawer() {
            return None;
        }
        let doc = self.editor.active()?;
        let selection = doc.selection;
        if !self.markdown_live() || selection.is_empty() || doc.has_cursors() {
            return None;
        }
        let rope = doc.text().rope()?;
        let preview = &self.preview.markdown;
        let context = self.markdown_selection_context()?;
        if self.single_image_selected() {
            return Some((context, selection.range()));
        }
        if let Some(range) =
            preview
                .session
                .live
                .gesture_selection_for(doc.id, doc.revision, selection)
        {
            return Some((context, range));
        }
        let fresh = preview.is_checked(doc);
        // 新加的强调标记仍包着格内选区。单行回退若把竖线当成普通
        // 段落的一部分，下一次写入就会连同两端标记一起替换。
        if !fresh
            && rope.len_bytes() > plinth_richtext::mapping::COMMAND_PARSE_BYTES
            && let Some(leaf) = self.editable_table_leaf()
            && plinth_richtext::commands::selection_in_table_cell(rope, &leaf, selection)
        {
            return Some((context, selection.range()));
        }
        let revealed_at = preview.session.live.layout_caret_for(doc.id, doc.revision);
        let range = context.operation_range(revealed_at);
        Some((context, range))
    }

    /// 单击或拖选落在折叠行尾闭合语法（如 `` `status: Todo` `` 的右反引号）末字右半侧或右侧空白时，
    /// 将落点修正到闭合符号之外；若闭合符号已展开可见（占正向宽度），保持原落点不动。
    fn snap_trailing_inline_click(&self, source: usize) -> usize {
        let Some(laid) = self.preview.markdown.session.layout.as_ref() else {
            return source;
        };
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return source;
        };
        plinth_richtext::snap_folded_trailing_syntax(
            rope,
            laid,
            source,
            self.markdown_parse_options(),
        )
    }

    /// 拖选范围若恰好只覆盖了折叠不可见（零宽）的行尾闭合语法定界符（如右反引号），
    /// 收敛回 `origin`，避免产生「光标消失且无高亮」的不可见选区并在回车时误删定界符。
    fn collapse_hidden_trailing_syntax_drag(
        &self,
        origin: Selection,
        next: Selection,
    ) -> Selection {
        let Some(laid) = self.preview.markdown.session.layout.as_ref() else {
            return next;
        };
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return next;
        };
        let chars = rope.len_chars();
        let from_byte = rope.char_to_byte(next.from().min(chars));
        let to_byte = rope.char_to_byte(next.to().min(chars));
        if plinth_richtext::is_folded_trailing_syntax_range(
            rope,
            laid,
            from_byte,
            to_byte,
            self.markdown_parse_options(),
        ) {
            return origin;
        }
        next
    }

    /// 点击正文时，选区从属性面板下方的原文开始。
    pub(super) fn live_click_source(&self, source: Option<usize>) -> Option<usize> {
        let body_start = self.property_body_start().and_then(|at| {
            let rope = self.editor.active()?.text().rope()?;
            Some(rope.char_to_byte(at))
        });
        source
            .map(|source| source.max(body_start.unwrap_or(0)))
            .or(body_start)
    }

    /// 在按下时决定整次手势使用的单位。
    fn selection_from_click(
        &self,
        source: usize,
        count: u8,
        image: Option<&std::ops::Range<usize>>,
    ) -> Option<(SelectionUnit, SelectionTarget)> {
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        if let Some(range) = image {
            let start = rope.try_byte_to_char(range.start).ok()?;
            let end = rope.try_byte_to_char(range.end).ok()?;
            // Shift 单击取远离固定端的一侧，确保整张图都在选区中。
            let position = if doc.selection.anchor >= end {
                start
            } else {
                end
            };
            return Some((
                SelectionUnit::Character,
                SelectionTarget {
                    position,
                    selection: Selection::new(start, end),
                },
            ));
        }
        plinth_richtext::selection::selection_from_click(doc.text(), rope, source, count, |byte| {
            self.paragraph_selection(doc, rope, byte)
        })
    }

    /// 计算按下及拖动位置的选区。段落结构暂不可用时返回 `None`。
    fn selection_target(&self, source: usize, unit: SelectionUnit) -> Option<SelectionTarget> {
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        plinth_richtext::selection::selection_target(doc.text(), rope, source, unit, |byte| {
            self.paragraph_selection(doc, rope, byte)
        })
    }
}

struct LiveBlockClickContext {
    tail: bool,
    has_image: bool,
    has_cell: bool,
    open_mermaid: bool,
    open_mermaid_rects: Option<(plinth_render::Rect, Option<plinth_render::Rect>)>,
}

//! 实时 Markdown 左侧块级手柄、块级选区、原子拖拽重排与边缘框选交互。

use std::ops::Range;

use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_editor::DocumentId;
use plinth_preview::markdown::blocks::{self, BlockUnit, BlockUnitKind, DropTarget, ListMarker};
use plinth_render::Rect;
use plinth_richtext::{
    EditPlan,
    commands::{BlockConversion, plan_block_convert},
};

use crate::app::{App, Drag, Focus};

const DRAG_THRESHOLD: f32 = 4.0;

/// 当前帧排版出来的单个可操作块或列表项命中框与手柄位置。
#[derive(Clone, Debug)]
pub(crate) struct BlockHit {
    pub(crate) unit: BlockUnit,
    pub(crate) rect: Rect,
    pub(crate) handle: Rect,
}

/// 临时块级选区（点击/Shift-点击手柄或边缘框选产生；输入或点正文即消散）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BlockSelection {
    pub(crate) doc: DocumentId,
    pub(crate) revision: u64,
    pub(crate) anchor: Range<usize>,
    pub(crate) ranges: Vec<Range<usize>>,
}

impl BlockSelection {
    pub(crate) fn matches(&self, doc: DocumentId, revision: u64) -> bool {
        self.doc == doc && self.revision == revision && !self.ranges.is_empty()
    }

    pub(crate) fn contains(&self, range: &Range<usize>) -> bool {
        self.ranges.iter().any(|r| r == range)
    }
}

/// 块拖拽期间计算出的实时插入线位置与结构上下文。
#[derive(Clone, Debug)]
pub(crate) struct DropSlot {
    pub(crate) target: DropTarget,
    pub(crate) line_y: f32,
    pub(crate) indent_depth: usize,
}

/// 正在拖动左侧块级手柄的状态。
#[derive(Clone, Debug)]
pub(crate) struct BlockDrag {
    pub(crate) doc: DocumentId,
    pub(crate) revision: u64,
    pub(crate) ranges: Vec<Range<usize>>,
    pub(crate) start: (f32, f32),
    pub(crate) current: (f32, f32),
    pub(crate) dragging: bool,
    pub(crate) drop: Option<DropSlot>,
    pub(crate) clicked_unit: BlockUnit,
}

/// 在正文左右空白边缘拖拽框选多块时的状态。
#[derive(Clone, Debug)]
pub(crate) struct MarginMarquee {
    pub(crate) doc: DocumentId,
    pub(crate) revision: u64,
    pub(crate) start: (f32, f32),
    pub(crate) current: (f32, f32),
    pub(crate) active: bool,
}

impl MarginMarquee {
    pub(crate) fn rect(&self) -> Rect {
        let x0 = self.start.0.min(self.current.0);
        let y0 = self.start.1.min(self.current.1);
        let x1 = self.start.0.max(self.current.0);
        let y1 = self.start.1.max(self.current.1);
        Rect::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
    }
}

/// 挂载在 [`super::MarkdownPreview`] 上的块交互状态。
#[derive(Default)]
pub(crate) struct BlockUiState {
    pub(crate) hits: Vec<BlockHit>,
    pub(crate) body_x: Option<(f32, f32)>,
    pub(crate) hover_unit: Option<Range<usize>>,
    pub(crate) hover_on_handle: bool,
    pub(crate) selection: Option<BlockSelection>,
    pub(crate) drag: Option<BlockDrag>,
    pub(crate) marquee: Option<MarginMarquee>,
}

impl BlockUiState {
    pub(crate) fn clear(&mut self) {
        self.hits.clear();
        self.body_x = None;
        self.hover_unit = None;
        self.hover_on_handle = false;
        self.selection = None;
        self.drag = None;
        self.marquee = None;
    }

    pub(crate) fn clear_selection(&mut self) {
        self.selection = None;
    }
}

impl App {
    /// 当前与活动文档及版本号匹配的临时块选区。
    pub(crate) fn active_block_selection(&self) -> Option<BlockSelection> {
        let doc = self.editor.active()?;
        let sel = self.preview.markdown.blocks.selection.as_ref()?;
        sel.matches(doc.id, doc.revision).then(|| sel.clone())
    }

    /// 命中当前可见块手柄时返回 `blocks.hits` 下标。
    pub(crate) fn block_handle_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.markdown_live() || !self.preview.markdown.area.contains(x, y) {
            return None;
        }
        let state = &self.preview.markdown.blocks;
        let sel = self.active_block_selection();
        let hovered = state.hover_unit.as_ref();
        // 选择垂直中心最接近鼠标的可见手柄，避免纵向滑动时粘滞到上一项的扩展热区。
        state
            .hits
            .iter()
            .enumerate()
            .filter(|(_, hit)| {
                let visible = hovered == Some(&hit.unit.range)
                    || sel.as_ref().is_some_and(|s| s.contains(&hit.unit.range));
                visible && hit.handle.inset(-2.0, -2.0).contains(x, y)
            })
            .min_by(|(_, a), (_, b)| {
                let da = (a.handle.y + a.handle.h * 0.5 - y).abs();
                let db = (b.handle.y + b.handle.h * 0.5 - y).abs();
                da.total_cmp(&db)
                    .then_with(|| b.unit.list_depth.cmp(&a.unit.list_depth))
                    .then_with(|| a.rect.h.total_cmp(&b.rect.h))
            })
            .map(|(i, _)| i)
    }

    /// 鼠标在实时预览内移动时更新左侧块手柄悬停状态。
    pub(crate) fn update_block_hover(&mut self, x: f32, y: f32) {
        if !self.markdown_live()
            || !self.preview.markdown.area.contains(x, y)
            || self
                .overlays
                .context_menu
                .as_ref()
                .is_some_and(|menu| !matches!(menu.target, MenuTarget::BlockHandle { .. }))
            || self.overlays.picker.open
            || self.hits.suggest_card.is_some_and(|c| c.contains(x, y))
        {
            let changed = self.preview.markdown.blocks.hover_unit.take().is_some()
                || self.preview.markdown.blocks.hover_on_handle;
            self.preview.markdown.blocks.hover_on_handle = false;
            if changed {
                self.request_redraw();
            }
            return;
        }
        // 在手柄列上下滑动时，直接按最近手柄中心切换，避免被前一块的 handle 热区卡住。
        let direct_handle = self
            .preview
            .markdown
            .blocks
            .hits
            .iter()
            .filter(|h| h.handle.inset(-2.0, -2.0).contains(x, y))
            .min_by(|a, b| {
                let da = (a.handle.y + a.handle.h * 0.5 - y).abs();
                let db = (b.handle.y + b.handle.h * 0.5 - y).abs();
                da.total_cmp(&db)
                    .then_with(|| b.unit.list_depth.cmp(&a.unit.list_depth))
                    .then_with(|| a.rect.h.total_cmp(&b.rect.h))
            });
        let (next_unit, on_handle) = if let Some(hit) = direct_handle {
            (Some(hit.unit.range.clone()), true)
        } else {
            let body_unit = self
                .preview
                .markdown
                .blocks
                .hits
                .iter()
                .filter(|h| y >= h.rect.y - 2.0 && y <= h.rect.bottom() + 2.0)
                .min_by(|a, b| a.rect.h.total_cmp(&b.rect.h))
                .map(|h| h.unit.range.clone());
            (body_unit, false)
        };
        let state = &mut self.preview.markdown.blocks;
        if state.hover_unit != next_unit || state.hover_on_handle != on_handle {
            state.hover_unit = next_unit;
            state.hover_on_handle = on_handle;
            self.request_redraw();
        }
    }

    /// 左键按下块手柄：进入 `Drag::BlockHandle` 准备状态（短按选中，拖过 4px 重排）。
    pub(in crate::app) fn start_block_handle_press(
        &mut self,
        hit_idx: usize,
        start: (f32, f32),
    ) -> bool {
        if !self.markdown_live() {
            return false;
        }
        let Some(hit) = self.preview.markdown.blocks.hits.get(hit_idx).cloned() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let (doc_id, rev) = (doc.id, doc.revision);
        let ranges = if let Some(sel) = self.active_block_selection()
            && sel.contains(&hit.unit.range)
        {
            sel.ranges
        } else {
            vec![hit.unit.range.clone()]
        };
        self.clear_markdown_trigger();
        self.preview.markdown.session.overlays.activate(
            plinth_richtext::overlay::ActiveOverlay::BlockSelection(doc_id),
        );
        self.focus = Focus::Editor;
        self.preview.markdown.table_selection = None;
        self.preview.markdown.selection = None;
        self.preview.markdown.blocks.drag = Some(BlockDrag {
            doc: doc_id,
            revision: rev,
            ranges,
            start,
            current: start,
            dragging: false,
            drop: None,
            clicked_unit: hit.unit,
        });
        self.pointer.drag = Drag::BlockHandle;
        self.request_redraw();
        true
    }

    /// 拖动块手柄过程：超过 `4px` 后追踪最近的插入线槽位。
    pub(in crate::app) fn drag_block_handle(&mut self, x: f32, y: f32) {
        let Some(mut drag) = self.preview.markdown.blocks.drag.take() else {
            return;
        };
        drag.current = (x, y);
        if !drag.dragging && (x - drag.start.0).hypot(y - drag.start.1) > DRAG_THRESHOLD {
            drag.dragging = true;
        }
        if drag.dragging {
            drag.drop = self.compute_drop_slot(&drag, x, y);
        }
        self.preview.markdown.blocks.drag = Some(drag);
        self.request_redraw();
    }

    /// 取消进行中的块手柄拖拽或空白边距框选（不修改文档内容）。
    pub(in crate::app) fn cancel_block_drag(&mut self) -> bool {
        let active = matches!(self.pointer.drag, Drag::BlockHandle | Drag::MarginMarquee)
            || self.preview.markdown.blocks.drag.is_some()
            || self.preview.markdown.blocks.marquee.is_some();
        if !active {
            return false;
        }
        self.preview.markdown.blocks.drag = None;
        self.preview.markdown.blocks.marquee = None;
        self.pointer.drag = Drag::None;
        if self.active_block_selection().is_none()
            && matches!(
                self.preview.markdown.session.overlays.active,
                plinth_richtext::overlay::ActiveOverlay::BlockSelection(_)
            )
        {
            self.preview
                .markdown
                .session
                .dispatch(plinth_richtext::SessionInput::DismissOverlay);
        }
        self.refresh_pointer_hover();
        self.update_cursor_icon();
        self.request_redraw();
        true
    }

    fn compute_drop_slot(&self, drag: &BlockDrag, x: f32, y: f32) -> Option<DropSlot> {
        if !self
            .preview
            .markdown
            .area
            .inset(-24.0, -24.0)
            .contains(x, y)
        {
            return None;
        }
        let doc = self.editor.active()?;
        if doc.id != drag.doc || doc.revision != drag.revision {
            return None;
        }
        let rope = doc.text().rope()?;
        let source = rope.to_string();
        let hits = &self.preview.markdown.blocks.hits;
        if hits.is_empty() {
            return None;
        }

        let norm = blocks::normalize_ranges(&drag.ranges);
        if norm.is_empty() {
            return None;
        }

        let mut all_list_items = true;
        let mut common_list: Option<(usize, ListMarker)> = None;
        let mut mixed_list = false;
        for r in &norm {
            match hits
                .iter()
                .find(|h| h.unit.range == *r)
                .map(|h| h.unit.kind)
            {
                Some(BlockUnitKind::ListItem { indent, marker }) => {
                    if let Some((ci, cm)) = common_list {
                        if ci != indent || !same_marker_group(cm, marker) {
                            mixed_list = true;
                        }
                    } else {
                        common_list = Some((indent, marker));
                    }
                }
                _ => {
                    all_list_items = false;
                    break;
                }
            }
        }
        if norm.len() == 1
            && let BlockUnitKind::ListItem { indent, marker } = drag.clicked_unit.kind
        {
            all_list_items = true;
            common_list = Some((indent, marker));
            mixed_list = false;
        }
        let src_list_info = if all_list_items && !mixed_list {
            common_list
        } else {
            None
        };

        let contiguous = norm.windows(2).all(|w| {
            source
                .get(w[0].end..w[1].start)
                .is_some_and(|s| s.trim().is_empty())
        });

        // 光标直接悬停在正在拖拽的连续原块区域内部时，直接视作“放回原位”（不显示落点线）。
        if contiguous {
            let mut src_top = f32::INFINITY;
            let mut src_bottom = f32::NEG_INFINITY;
            for hit in hits {
                if norm
                    .iter()
                    .any(|r| hit.unit.range.start >= r.start && hit.unit.range.end <= r.end)
                {
                    src_top = src_top.min(hit.rect.y);
                    src_bottom = src_bottom.max(hit.rect.bottom());
                }
            }
            if src_top <= src_bottom && y >= src_top && y <= src_bottom {
                return None;
            }
        }

        // 所有候选边界（含原位/自身内部 no-op）统一参与最近距离竞争，选中 no-op 则取消落点线。
        let mut best: Option<(f32, bool, DropSlot)> = None;
        let mut consider = |dist: f32, target: DropTarget, line_y: f32, indent_depth: usize| {
            let noop = is_noop_target(
                &source,
                &norm,
                contiguous,
                all_list_items,
                src_list_info,
                &target,
            );
            let better = match &best {
                None => true,
                Some((best_dist, best_noop, _)) => {
                    if (dist - *best_dist).abs() <= 1.0 {
                        noop && !*best_noop
                    } else {
                        dist < *best_dist
                    }
                }
            };
            if better {
                best = Some((
                    dist,
                    noop,
                    DropSlot {
                        target,
                        line_y,
                        indent_depth,
                    },
                ));
            }
        };

        for hit in hits {
            // 拖拽顶层块（或混合多块）时，绝不落入列表上下文或嵌套子列表，以免标题等变成 `- ## 标题`。
            if !all_list_items && hit.unit.list_depth > 0 {
                continue;
            }
            let (list_ctx, depth) = if all_list_items {
                match hit.unit.kind {
                    BlockUnitKind::ListItem { indent, marker } => {
                        (Some((indent, marker)), hit.unit.list_depth)
                    }
                    BlockUnitKind::TopBlock => (None, 0),
                }
            } else {
                (None, 0)
            };
            consider(
                (y - hit.rect.y).abs(),
                DropTarget {
                    insert_at: hit.unit.range.start,
                    list_context: list_ctx,
                },
                hit.rect.y - 1.5,
                depth,
            );
            consider(
                (y - hit.rect.bottom()).abs(),
                DropTarget {
                    insert_at: hit.unit.range.end,
                    list_context: list_ctx,
                },
                hit.rect.bottom() + 1.5,
                depth,
            );
        }
        best.and_then(|(_, noop, slot)| (!noop).then_some(slot))
    }

    /// 松开鼠标完成块手柄操作：短按选中（含 Shift 范围扩展），拖动则提交原子重排。
    pub(in crate::app) fn finish_block_handle_drag(&mut self) {
        let Some(drag) = self.preview.markdown.blocks.drag.take() else {
            return;
        };
        if drag.dragging {
            if let Some(slot) = drag.drop {
                let _ = self.apply_block_move(&drag.ranges, &slot.target);
            }
            self.request_redraw();
            return;
        }

        // 短按（未超出拖拽阈值）：切换或 Shift 扩展临时块选区。
        let shift = self.pointer.modifiers.shift_key();
        let clicked = drag.clicked_unit.range.clone();
        let next = if shift
            && let Some(prev) = self.active_block_selection()
            && prev.doc == drag.doc
            && prev.revision == drag.revision
        {
            let lo = prev.anchor.start.min(clicked.start);
            let hi = prev.anchor.end.max(clicked.end);
            let ranges = self
                .preview
                .markdown
                .blocks
                .hits
                .iter()
                .filter(|h| h.unit.range.start >= lo && h.unit.range.end <= hi)
                .map(|h| h.unit.range.clone())
                .collect::<Vec<_>>();
            let ranges = blocks::normalize_ranges(&ranges);
            BlockSelection {
                doc: drag.doc,
                revision: drag.revision,
                anchor: prev.anchor,
                ranges: if ranges.is_empty() {
                    vec![clicked]
                } else {
                    ranges
                },
            }
        } else {
            BlockSelection {
                doc: drag.doc,
                revision: drag.revision,
                anchor: clicked.clone(),
                ranges: vec![clicked],
            }
        };
        if let Some(caret) = next.ranges.first().map(|r| r.start)
            && let Some(doc) = self.editor.active_mut()
            && let Some(rope) = doc.text().rope()
        {
            let pos = rope.byte_to_char(caret.min(rope.len_bytes()));
            doc.collapse_selections();
            doc.selection = Selection::point(pos);
        }
        self.preview.markdown.blocks.selection = Some(next);
        if !shift {
            self.open_context_menu(
                MenuTarget::BlockHandle {
                    doc: drag.doc,
                    revision: drag.revision,
                    unit: drag.clicked_unit,
                },
                (drag.start.0 + 14.0, drag.start.1),
            );
        }
        self.request_redraw();
    }

    pub(in crate::app) fn block_conversion_menu(&self, unit: &BlockUnit) -> Vec<MenuEntry> {
        let Some(doc) = self.editor.active() else {
            return Vec::new();
        };
        let Some(rope) = doc.text().rope() else {
            return Vec::new();
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let Some(block) = self
            .preview
            .markdown
            .session
            .parsed
            .as_ref()
            .and_then(|parsed| parsed.blocks.get(unit.block_index))
        else {
            return Vec::new();
        };
        BlockConversion::ALL
            .into_iter()
            .filter(|&target| plan_block_convert(rope, unit, block, target, crlf).is_some())
            .map(|target| MenuEntry::Item(MenuCommand::BlockConvert(target), true))
            .collect()
    }

    pub(in crate::app) fn convert_live_block(
        &mut self,
        id: DocumentId,
        revision: u64,
        unit: &BlockUnit,
        target: BlockConversion,
    ) {
        if !self.markdown_live() {
            return;
        }
        let Some(doc) = self
            .editor
            .active()
            .filter(|doc| doc.id == id && doc.revision == revision)
        else {
            return;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let Some(block) = self
            .preview
            .markdown
            .session
            .parsed
            .as_ref()
            .and_then(|parsed| parsed.blocks.get(unit.block_index))
        else {
            return;
        };
        if let Some(plan) = plan_block_convert(rope, unit, block, target, crlf) {
            self.apply_native_block_plan(plan);
        }
    }

    fn apply_native_block_plan(&mut self, plan: EditPlan) -> bool {
        let Some(doc) = self.editor.active_mut().filter(|doc| {
            doc.readonly_reason().is_none() && doc.fits_edit(plan.replace.start, plan.replace.end)
        }) else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let change = Change {
            start: plan.replace.start,
            removed: rope.slice(plan.replace).to_string(),
            inserted: plan.insert,
        };
        if change.removed == change.inserted {
            return false;
        }
        doc.collapse_selections();
        doc.goal_cell = None;
        doc.apply(Transaction::new(
            vec![change],
            doc.selection,
            plan.selection,
            EditKind::Other,
        ));
        self.preview.markdown.blocks.clear();
        self.preview.markdown.slide |= plan.slide;
        self.focus = Focus::Editor;
        self.relayout();
        self.finish_live_edit();
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 在内容区外侧空白边距单击或按下时清理旧选区，并尝试启动多块框选。
    pub(in crate::app) fn click_live_margin(&mut self, x: f32, y: f32) {
        let had_table = self.preview.markdown.table_selection.is_some();
        let had_block = self.preview.markdown.blocks.selection.is_some();
        if had_table {
            self.clear_table_selection_overlay();
        }
        if had_block {
            self.clear_block_selection_overlay();
        }
        if !self.try_start_margin_marquee(x, y) && (had_table || had_block) {
            self.request_redraw();
        }
    }

    /// 在左右空白边距按下时尝试开启多块框选（真正拖动 >4px 才激活框选，短按回退为正文落光标）。
    pub(in crate::app) fn try_start_margin_marquee(&mut self, x: f32, y: f32) -> bool {
        if !self.markdown_live() || !self.pointer.modifiers.is_empty() {
            return false;
        }
        let Some((body_left, body_right)) = self.preview.markdown.blocks.body_x else {
            return false;
        };
        let area = self.preview.markdown.area;
        if !area.contains(x, y) || (x >= body_left - 2.0 && x <= body_right + 2.0) {
            return false;
        }
        if let Some(first) = self.preview.markdown.blocks.hits.first()
            && y < first.rect.y - 4.0
        {
            return false;
        }
        let Some((doc_id, doc_rev)) = self.editor.active().map(|d| (d.id, d.revision)) else {
            return false;
        };
        self.focus = Focus::Editor;
        self.clear_table_selection_overlay();
        self.clear_block_selection_overlay();
        self.preview.markdown.selection = None;
        self.preview.markdown.blocks.marquee = Some(MarginMarquee {
            doc: doc_id,
            revision: doc_rev,
            start: (x, y),
            current: (x, y),
            active: false,
        });
        self.pointer.drag = Drag::MarginMarquee;
        self.request_redraw();
        true
    }

    /// 更新边缘框选矩形，并实时选中相交的所有顶层块单元。
    pub(in crate::app) fn drag_margin_marquee(&mut self, x: f32, y: f32) {
        let Some(mut marquee) = self.preview.markdown.blocks.marquee.take() else {
            return;
        };
        marquee.current = (x, y);
        if !marquee.active && (x - marquee.start.0).hypot(y - marquee.start.1) > DRAG_THRESHOLD {
            marquee.active = true;
        }
        if marquee.active {
            let rect = marquee.rect();
            let selected: Vec<Range<usize>> = self
                .preview
                .markdown
                .blocks
                .hits
                .iter()
                .filter(|h| {
                    h.unit.list_depth == 0 && h.rect.bottom() >= rect.y && h.rect.y <= rect.bottom()
                })
                .map(|h| h.unit.range.clone())
                .collect();
            let norm = blocks::normalize_ranges(&selected);
            if norm.is_empty() {
                self.preview.markdown.blocks.selection = None;
            } else if let Some(anchor) = norm.first().cloned() {
                self.preview.markdown.blocks.selection = Some(BlockSelection {
                    doc: marquee.doc,
                    revision: marquee.revision,
                    anchor,
                    ranges: norm,
                });
            }
        }
        self.preview.markdown.blocks.marquee = Some(marquee);
        self.request_redraw();
    }

    /// 结束边缘框选：未产生拖动则视为普通单击，转交实时正文点击定位光标。
    pub(in crate::app) fn finish_margin_marquee(&mut self) {
        let Some(marquee) = self.preview.markdown.blocks.marquee.take() else {
            return;
        };
        if !marquee.active {
            if self
                .preview
                .markdown
                .in_content_at(marquee.start.0, marquee.start.1)
            {
                self.click_live_inner(marquee.start.0, marquee.start.1, Some(1), false);
                self.finish_markdown_drag();
                self.pointer.drag = Drag::None;
            }
        } else if let Some(caret) = self
            .active_block_selection()
            .and_then(|s| s.ranges.first().map(|r| r.start))
            && let Some(doc) = self.editor.active_mut()
            && let Some(rope) = doc.text().rope()
        {
            let pos = rope.byte_to_char(caret.min(rope.len_bytes()));
            doc.collapse_selections();
            doc.selection = Selection::point(pos);
        }
        self.request_redraw();
    }

    /// 以单步原子事务将选定块移动到目标槽位 `target`。
    pub(crate) fn apply_block_move(
        &mut self,
        ranges: &[Range<usize>],
        target: &DropTarget,
    ) -> bool {
        self.parse_markdown_inline();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(parsed) = self
            .preview
            .markdown
            .session
            .parsed
            .as_ref()
            .filter(|_| self.preview.markdown.doc == Some(doc.id))
            .cloned()
        else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let source = rope.to_string();
        let Some((diff_bytes, replacement, caret_abs)) =
            blocks::plan_move_units(&source, &parsed, ranges, target, crlf)
        else {
            return false;
        };
        let plan = build_byte_diff_plan(rope, &diff_bytes, &replacement, caret_abs, true);
        self.apply_native_block_plan(plan)
    }

    /// 原子删除当前临时块选区中的所有块。
    pub(crate) fn delete_block_selection(&mut self) -> bool {
        let Some(sel) = self.active_block_selection() else {
            return false;
        };
        self.parse_markdown_inline();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(parsed) = self
            .preview
            .markdown
            .session
            .parsed
            .as_ref()
            .filter(|_| self.preview.markdown.doc == Some(doc.id))
            .cloned()
        else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let source = rope.to_string();
        let Some((diff_bytes, replacement, caret_abs)) =
            blocks::plan_delete_units(&source, &parsed, &sel.ranges, crlf)
        else {
            return false;
        };
        let plan = build_byte_diff_plan(rope, &diff_bytes, &replacement, caret_abs, false);
        self.apply_native_block_plan(plan)
    }

    /// 复制或剪切当前块级选区的原始 Markdown。
    pub(in crate::app) fn copy_block_selection(&mut self, cut: bool) -> bool {
        let Some(sel) = self.active_block_selection() else {
            return false;
        };
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return false;
        };
        let source = rope.to_string();
        let md = blocks::extract_units_markdown(&source, &sel.ranges);
        if md.is_empty() {
            return false;
        }
        self.set_clipboard(md, false);
        self.flash(plinth_i18n::t!("editor-selection-copied"));
        if cut {
            return self.delete_block_selection();
        }
        true
    }
}

fn build_byte_diff_plan(
    rope: &ropey::Rope,
    diff_bytes: &Range<usize>,
    replacement_native: &str,
    caret_abs_in_rebuilt: usize,
    slide: bool,
) -> EditPlan {
    let char_start = rope.byte_to_char(diff_bytes.start.min(rope.len_bytes()));
    let char_end = rope.byte_to_char(diff_bytes.end.min(rope.len_bytes()));
    let mid_end = diff_bytes.start + replacement_native.len();
    let caret_char = if caret_abs_in_rebuilt <= diff_bytes.start {
        rope.byte_to_char(caret_abs_in_rebuilt.min(rope.len_bytes()))
    } else if caret_abs_in_rebuilt <= mid_end {
        let mut d = caret_abs_in_rebuilt - diff_bytes.start;
        while d > 0 && !replacement_native.is_char_boundary(d) {
            d -= 1;
        }
        char_start + replacement_native[..d].chars().count()
    } else {
        let tail_delta = caret_abs_in_rebuilt - mid_end;
        let orig_tail = (diff_bytes.end + tail_delta).min(rope.len_bytes());
        char_start
            + replacement_native.chars().count()
            + rope.byte_to_char(orig_tail).saturating_sub(char_end)
    };
    EditPlan {
        replace: char_start..char_end,
        insert: replacement_native.to_owned(),
        selection: Selection::point(caret_char),
        paste: true,
        slide,
    }
}

fn same_marker_group(a: ListMarker, b: ListMarker) -> bool {
    match (a, b) {
        (
            ListMarker::Bullet(ca) | ListMarker::Task { bullet: ca, .. },
            ListMarker::Bullet(cb) | ListMarker::Task { bullet: cb, .. },
        ) => ca == cb,
        (ListMarker::Ordered(da), ListMarker::Ordered(db)) => da == db,
        _ => false,
    }
}

fn is_noop_target(
    source: &str,
    norm: &[Range<usize>],
    contiguous: bool,
    all_list_items: bool,
    src_list_info: Option<(usize, ListMarker)>,
    target: &DropTarget,
) -> bool {
    let ins = target.insert_at;
    if norm.iter().any(|r| ins > r.start && ins < r.end) {
        return true;
    }
    if !contiguous {
        return false;
    }
    let Some(first) = norm.first() else {
        return false;
    };
    let Some(last) = norm.last() else {
        return false;
    };

    let same_list = || -> bool {
        match (src_list_info, target.list_context) {
            (Some((si, sm)), Some((di, dm))) => si == di && same_marker_group(sm, dm),
            _ => false,
        }
    };

    if ins >= first.start && ins <= last.end {
        if all_list_items {
            return same_list();
        }
        return target.list_context.is_none();
    }

    let between = if ins < first.start {
        source.get(ins..first.start)
    } else {
        source.get(last.end..ins)
    };
    let Some(gap) = between else {
        return false;
    };
    if !gap.trim().is_empty() {
        return false;
    }
    if all_list_items {
        !gap.contains("\n\n") && !gap.contains("\r\n\r\n") && same_list()
    } else {
        target.list_context.is_none()
    }
}

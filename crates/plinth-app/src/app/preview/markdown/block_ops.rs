//! 实时 Markdown 左侧块级手柄、块级选区、原子拖拽重排与边缘框选交互。

use std::ops::Range;

use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_editor::DocumentId;
use plinth_preview::markdown::blocks::{
    self, BlockUnit, BlockUnitKind, DropTarget, HeadingSection, ListMarker,
};
use plinth_render::Rect;
use plinth_richtext::EditPlan;
use web_time::{Duration, Instant};

use crate::app::MarkdownDrag;
use crate::app::{App, Drag, Focus};

const DRAG_THRESHOLD: f32 = 4.0;
/// 鼠标进入左侧拖拽区后立即显示句柄并切换抓取光标。
pub(crate) const HANDLE_HOVER_DELAY: Duration = Duration::ZERO;

/// 当前帧排版出来的单个可操作块或列表项命中框与手柄位置。
#[derive(Clone, Debug)]
pub(crate) struct BlockHit {
    pub(crate) unit: BlockUnit,
    pub(crate) rect: Rect,
    pub(crate) handle: Rect,
    pub(crate) bar_x: f32,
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
    pub(crate) heading_section: Option<HeadingSection>,
    pub(crate) section_mode: bool,
    pub(crate) locked_section_mode: bool,
}

/// 在正文左右空白边缘拖拽框选多块时的状态。
#[derive(Clone, Debug)]
pub(crate) struct MarginMarquee {
    pub(crate) doc: DocumentId,
    pub(crate) revision: u64,
    pub(crate) start: (f32, f32),
    pub(crate) current: (f32, f32),
    pub(crate) start_doc_y: f32,
    pub(crate) current_doc_y: f32,
    pub(crate) active: bool,
}

impl MarginMarquee {
    pub(crate) fn rect(&self, origin_y: f32) -> Rect {
        let x0 = self.start.0.min(self.current.0);
        let x1 = self.start.0.max(self.current.0);
        let sy = origin_y + self.start_doc_y;
        let cy = origin_y + self.current_doc_y;
        let y0 = sy.min(cy);
        let y1 = sy.max(cy);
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
    pub(crate) hover_since: Option<Instant>,
    pub(crate) hover_shown: bool,
    pub(crate) selection: Option<BlockSelection>,
    pub(crate) drag: Option<BlockDrag>,
    pub(crate) marquee: Option<MarginMarquee>,
    pub(crate) fx: super::block_drag_fx::BlockDragFx,
}

impl BlockUiState {
    pub(crate) fn clear(&mut self) {
        self.hits.clear();
        self.body_x = None;
        self.hover_unit = None;
        self.hover_on_handle = false;
        self.hover_since = None;
        self.hover_shown = false;
        self.selection = None;
        self.drag = None;
        self.marquee = None;
        self.fx.clear();
    }

    pub(crate) fn clear_selection(&mut self) {
        self.selection = None;
    }

    pub(crate) fn handle_hover_ready(&self) -> bool {
        self.hover_on_handle
            && (self.hover_shown
                || self
                    .hover_since
                    .is_some_and(|since| since.elapsed() >= HANDLE_HOVER_DELAY))
    }

    pub(crate) fn handle_hover_due(&self, now: Instant) -> Option<Instant> {
        if !self.hover_on_handle || self.hover_shown {
            return None;
        }
        let due = self.hover_since? + HANDLE_HOVER_DELAY;
        (due > now).then_some(due)
    }

    pub(crate) fn promote_handle_hover(&mut self, now: Instant) -> bool {
        if !self.hover_on_handle || self.hover_shown {
            return false;
        }
        if self
            .hover_since
            .is_some_and(|since| now >= since + HANDLE_HOVER_DELAY)
        {
            self.hover_shown = true;
            true
        } else {
            false
        }
    }
}

impl App {
    /// 当前与活动文档及版本号匹配的临时块选区。
    pub(crate) fn active_block_selection(&self) -> Option<BlockSelection> {
        let doc = self.editor.active()?;
        let sel = self.preview.markdown.blocks.selection.as_ref()?;
        sel.matches(doc.id, doc.revision).then(|| sel.clone())
    }

    /// 命中左侧块拖拽条热区时返回 `blocks.hits` 下标。
    pub(crate) fn block_handle_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.markdown_live()
            || !self.preview.markdown.area.contains(x, y)
            || !self.preview.markdown.blocks.handle_hover_ready()
            || self.layout.outline.contains(x, y)
            || self.layout.outline_rail.contains(x, y)
        {
            return None;
        }
        self.preview
            .markdown
            .blocks
            .hits
            .iter()
            .enumerate()
            .filter(|(_, hit)| hit.handle.contains(x, y))
            .min_by(|(_, a), (_, b)| {
                let da = (a.handle.y + a.handle.h * 0.5 - y).abs();
                let db = (b.handle.y + b.handle.h * 0.5 - y).abs();
                b.unit
                    .list_depth
                    .cmp(&a.unit.list_depth)
                    .then_with(|| a.rect.h.total_cmp(&b.rect.h))
                    .then_with(|| da.total_cmp(&db))
            })
            .map(|(i, _)| i)
    }

    /// 鼠标在实时预览内移动时更新左侧块手柄悬停状态（仅悬停到左侧拖拽条区域时激活）。
    pub(crate) fn update_block_hover(&mut self, x: f32, y: f32) {
        if !self.markdown_live()
            || !self.preview.markdown.area.contains(x, y)
            || self.layout.outline.contains(x, y)
            || self.layout.outline_rail.contains(x, y)
            || self.overlays.context_menu.is_some()
            || self.overlays.picker.open
            || self.hits.suggest_card().is_some_and(|c| c.contains(x, y))
        {
            let changed = self.preview.markdown.blocks.hover_unit.take().is_some()
                || self.preview.markdown.blocks.hover_on_handle;
            self.preview.markdown.blocks.hover_on_handle = false;
            self.preview.markdown.blocks.hover_since = None;
            self.preview.markdown.blocks.hover_shown = false;
            if changed {
                self.request_redraw();
            }
            return;
        }
        let direct_handle = self
            .preview
            .markdown
            .blocks
            .hits
            .iter()
            .filter(|h| h.handle.contains(x, y))
            .min_by(|a, b| {
                let da = (a.handle.y + a.handle.h * 0.5 - y).abs();
                let db = (b.handle.y + b.handle.h * 0.5 - y).abs();
                b.unit
                    .list_depth
                    .cmp(&a.unit.list_depth)
                    .then_with(|| a.rect.h.total_cmp(&b.rect.h))
                    .then_with(|| da.total_cmp(&db))
            });
        let (next_unit, on_handle) = if let Some(hit) = direct_handle {
            (Some(hit.unit.range.clone()), true)
        } else {
            (None, false)
        };
        let state = &mut self.preview.markdown.blocks;
        let unit_changed = state.hover_unit != next_unit || state.hover_on_handle != on_handle;
        state.hover_unit = next_unit;
        state.hover_on_handle = on_handle;
        if on_handle {
            state.hover_shown = true;
            state.hover_since = Some(Instant::now());
        } else {
            state.hover_since = None;
            state.hover_shown = false;
        }
        if unit_changed && (state.hover_shown || state.fx.animating()) {
            self.request_redraw();
        }
    }

    /// 左侧块手柄悬停延迟计时：未到期时返回下次唤醒时间，到期时激活句柄并刷新光标与重绘。
    pub(in crate::app) fn block_handle_hover_tick(&mut self, now: Instant) -> Option<Instant> {
        if let Some(due) = self.preview.markdown.blocks.handle_hover_due(now) {
            return Some(due);
        }
        if self.preview.markdown.blocks.promote_handle_hover(now) {
            self.refresh_pointer_hover();
            self.update_cursor_icon();
            self.request_redraw();
        }
        None
    }

    /// Whether whole-section heading dragging is currently active (`config ^ Alt/Option`).
    pub(crate) fn drag_heading_section_active(&self) -> bool {
        (self.config.markdown_drag_heading_section != Some(false))
            ^ self.pointer.modifiers.alt_key()
    }

    /// Re-evaluate heading section drag mode and hover section guide when `Alt`/`Option` changes.
    pub(in crate::app) fn sync_block_drag_modifiers(&mut self) {
        if let Some(mut drag) = self.preview.markdown.blocks.drag.take() {
            if let Some(sec) = drag.heading_section.clone()
                && !drag.locked_section_mode
            {
                let next_mode = self.drag_heading_section_active();
                if next_mode != drag.section_mode {
                    drag.section_mode = next_mode;
                    drag.ranges = if next_mode {
                        vec![sec.range]
                    } else {
                        vec![drag.clicked_unit.range.clone()]
                    };
                    self.preview.markdown.blocks.fx.reset_for_mode_switch();
                    if drag.dragging {
                        let (x, y) = drag.current;
                        drag.drop = self.compute_drop_slot(&drag, x, y);
                    }
                    self.preview.markdown.blocks.drag = Some(drag);
                    self.request_redraw();
                    return;
                }
            }
            self.preview.markdown.blocks.drag = Some(drag);
            return;
        }
        if self.preview.markdown.blocks.hover_on_handle {
            self.request_redraw();
        }
    }

    /// 左键按下块手柄：进入 `Drag::Markdown(MarkdownDrag::BlockHandle)` 准备状态（短按选中，拖过 4px 重排）。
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
        let sec = matches!(hit.unit.kind, BlockUnitKind::TopBlock)
            .then(|| {
                let parsed = self.preview.markdown.parsed_for(doc_id)?;
                let rope = doc.text().rope()?;
                let source = rope.to_string();
                blocks::heading_section(&source, parsed, hit.unit.block_index)
                    .filter(|s| s.block_count > 1)
            })
            .flatten();
        let existing_multi = self
            .active_block_selection()
            .filter(|sel| sel.ranges.len() > 1 && sel.contains(&hit.unit.range));
        let multi_is_this_section =
            existing_multi
                .as_ref()
                .zip(sec.as_ref())
                .is_some_and(|(sel, s)| {
                    sel.ranges.first().map(|r| r.start) == Some(s.range.start)
                        && sel.ranges.last().map(|r| r.end) == Some(s.range.end)
                });
        let (heading_section, section_mode, locked_section_mode, ranges) = if let Some(sel) =
            existing_multi
            && !multi_is_this_section
        {
            (None, false, false, sel.ranges)
        } else if let Some(ref s) = sec {
            let collapsed = self
                .preview
                .markdown
                .parsed_for(doc_id)
                .is_some_and(|p| self.is_heading_folded(doc_id, p, s.heading_block));
            let mode = collapsed || self.drag_heading_section_active();
            let ranges = if mode {
                vec![s.range.clone()]
            } else {
                vec![hit.unit.range.clone()]
            };
            (sec, mode, collapsed, ranges)
        } else {
            (None, false, false, vec![hit.unit.range.clone()])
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
            heading_section,
            section_mode,
            locked_section_mode,
        });
        self.pointer.drag = Drag::Markdown(MarkdownDrag::BlockHandle);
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
            self.scroll_markdown_while_dragging(y);
            let area = self.preview.markdown.area;
            let clamped_y = y.clamp(area.y, area.bottom());
            drag.current = (x, clamped_y);
            drag.drop = self.compute_drop_slot(&drag, x, clamped_y);
        }
        self.preview.markdown.blocks.drag = Some(drag);
        self.request_redraw();
    }

    /// 取消进行中的块手柄拖拽或空白边距框选（不修改文档内容）。
    pub(in crate::app) fn cancel_block_drag(&mut self) -> bool {
        let active = matches!(
            self.pointer.drag,
            Drag::Markdown(MarkdownDrag::BlockHandle) | Drag::Markdown(MarkdownDrag::MarginMarquee)
        ) || self.preview.markdown.blocks.drag.is_some()
            || self.preview.markdown.blocks.marquee.is_some();
        if !active {
            return false;
        }
        self.preview.markdown.blocks.drag = None;
        self.preview.markdown.blocks.marquee = None;
        self.preview.markdown.blocks.fx.cancel_drag();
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
                SourceSelectionShape {
                    contiguous,
                    all_list_items,
                    list_info: src_list_info,
                },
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

        let parsed_opt = self.preview.markdown.parsed_for(doc.id);
        let top_hits: Vec<(f32, f32)> = hits
            .iter()
            .filter(|h| h.unit.list_depth == 0)
            .map(|h| (h.rect.y, h.rect.bottom()))
            .collect();
        for hit in hits {
            if parsed_opt.is_some_and(|p| {
                matches!(
                    p.blocks.get(hit.unit.block_index),
                    Some(plinth_preview::markdown::Block::Footnote(..))
                )
            }) {
                continue;
            }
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
            let (top_line_y, bottom_line_y) = if hit.unit.list_depth == 0 {
                let prev_bottom = top_hits
                    .iter()
                    .filter(|&&(_, b)| b <= hit.rect.y + 2.0)
                    .map(|&(_, b)| b)
                    .max_by(|a, b| a.total_cmp(b));
                let next_top = top_hits
                    .iter()
                    .filter(|&&(t, _)| t >= hit.rect.bottom() - 2.0)
                    .map(|&(t, _)| t)
                    .min_by(|a, b| a.total_cmp(b));
                let top_y = prev_bottom.map_or(hit.rect.y - 3.0, |pb| (pb + hit.rect.y) * 0.5);
                let bot_y =
                    next_top.map_or(hit.rect.bottom() + 3.0, |nt| (hit.rect.bottom() + nt) * 0.5);
                (top_y, bot_y)
            } else {
                (hit.rect.y - 1.5, hit.rect.bottom() + 1.5)
            };
            // Dropping below a collapsed heading must land after its hidden section body.
            let bottom_insert_at = if matches!(hit.unit.kind, BlockUnitKind::TopBlock)
                && let Some(parsed) = parsed_opt
                && self.is_heading_folded(doc.id, parsed, hit.unit.block_index)
                && let Some(sec) = blocks::heading_section(&source, parsed, hit.unit.block_index)
            {
                sec.range.end
            } else {
                hit.unit.range.end
            };
            consider(
                (y - hit.rect.y).abs(),
                DropTarget {
                    insert_at: hit.unit.range.start,
                    list_context: list_ctx,
                },
                top_line_y,
                depth,
            );
            consider(
                (y - hit.rect.bottom()).abs(),
                DropTarget {
                    insert_at: bottom_insert_at,
                    list_context: list_ctx,
                },
                bottom_line_y,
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
            let card_content_origin = self
                .preview
                .markdown
                .blocks
                .fx
                .card_rect
                .map(|r| (r.x + 8.0, r.y + 6.0));
            if let Some(slot) = drag.drop {
                let fold_snapshot = self
                    .preview
                    .markdown
                    .parsed_for(drag.doc)
                    .map(|p| self.capture_heading_fold_order(drag.doc, p))
                    .unwrap_or_default();
                let before_len = self
                    .editor
                    .active()
                    .and_then(|d| d.text().rope())
                    .map_or(0, |r| r.len_bytes());
                let moved_src = drag.ranges.first().cloned();
                let moved_bytes =
                    (drag.section_mode && drag.ranges.len() == 1).then(|| drag.ranges[0].len());
                if let Some(moved_byte) = self.apply_block_move(&drag.ranges, &slot.target, false) {
                    if !fold_snapshot.is_empty()
                        && let Some(src) = moved_src
                        && drag.ranges.len() == 1
                    {
                        self.restore_heading_fold_order_after_move(
                            drag.doc,
                            &fold_snapshot,
                            src,
                            moved_byte,
                            before_len,
                        );
                    }
                    if let Some(origin) = card_content_origin
                        && self.motion_on(plinth_config::Motion::Reorder)
                        && let Some((doc_id, rev)) =
                            self.editor.active().map(|d| (d.id, d.revision))
                    {
                        self.preview.markdown.blocks.fx.start_drop_glide(
                            doc_id,
                            rev,
                            moved_byte,
                            drag.ranges.len(),
                            moved_bytes,
                            origin,
                        );
                    } else {
                        self.preview.markdown.blocks.fx.cancel_drag();
                    }
                } else {
                    self.preview.markdown.blocks.fx.cancel_drag();
                }
            } else {
                self.preview.markdown.blocks.fx.cancel_drag();
            }
            self.request_redraw();
            return;
        }

        // 短按（未超出拖拽阈值）：遵循当前 section_mode（默认按章节，Option/Alt 临时切换）；
        // 二次点击已选中的相同块/章节时取消选中。
        let shift = self.pointer.modifiers.shift_key();
        let clicked = drag.clicked_unit.range.clone();
        if !shift
            && drag.section_mode
            && let Some(sec) = &drag.heading_section
            && let Some(doc) = self.editor.active()
            && doc.id == drag.doc
            && let Some(rope) = doc.text().rope()
            && let Some(parsed) = self.preview.markdown.parsed_for(drag.doc)
        {
            let mut ranges = Vec::new();
            for b in sec.heading_block..sec.end_block {
                if let (Some(block), Some(block_range)) =
                    (parsed.blocks.get(b), parsed.ranges.get(b))
                    && !block_range.is_empty()
                    && block_range.end <= rope.len_bytes()
                {
                    ranges.extend(block_unit_ranges_for(rope, b, block, block_range));
                }
            }
            let ranges = blocks::normalize_ranges(&ranges);
            if !ranges.is_empty() {
                if self.active_block_selection().is_some_and(|prev| {
                    prev.doc == drag.doc && prev.revision == drag.revision && prev.ranges == ranges
                }) {
                    self.preview.markdown.blocks.selection = None;
                    if matches!(
                        self.preview.markdown.session.overlays.active,
                        plinth_richtext::overlay::ActiveOverlay::BlockSelection(_)
                    ) {
                        self.preview
                            .markdown
                            .session
                            .dispatch(plinth_richtext::SessionInput::DismissOverlay);
                    }
                } else if let Some(anchor) = ranges.first().cloned() {
                    if let Some(doc) = self.editor.active_mut()
                        && let Some(rope) = doc.text().rope()
                    {
                        let pos = rope.byte_to_char(anchor.start.min(rope.len_bytes()));
                        doc.collapse_selections();
                        doc.selection = Selection::point(pos);
                    }
                    self.preview.markdown.blocks.selection = Some(BlockSelection {
                        doc: drag.doc,
                        revision: drag.revision,
                        anchor,
                        ranges,
                    });
                }
                self.request_redraw();
                return;
            }
        }
        if !shift
            && self.active_block_selection().is_some_and(|prev| {
                prev.doc == drag.doc
                    && prev.revision == drag.revision
                    && prev.ranges.len() == 1
                    && prev.ranges[0] == clicked
            })
        {
            self.preview.markdown.blocks.selection = None;
            if matches!(
                self.preview.markdown.session.overlays.active,
                plinth_richtext::overlay::ActiveOverlay::BlockSelection(_)
            ) {
                self.preview
                    .markdown
                    .session
                    .dispatch(plinth_richtext::SessionInput::DismissOverlay);
            }
            self.request_redraw();
            return;
        }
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
        self.request_redraw();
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
        let tx = Transaction::new(vec![change], doc.selection, plan.selection, EditKind::Other);
        if !self.commit_live_transaction(tx, false) {
            return false;
        }
        self.preview.markdown.blocks.clear();
        self.preview.markdown.slide |= plan.slide;
        self.focus = Focus::Editor;
        self.finish_live_edit();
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
        let closed_mermaid = self
            .preview
            .markdown
            .source_drawer
            .as_ref()
            .is_some_and(|d| {
                d.kind == plinth_typeset::SourceBlockKind::Mermaid
                    && self.editor.active().is_some_and(|doc| doc.id == d.doc)
            });
        if closed_mermaid {
            self.close_source_drawer();
        }
        if !self.try_start_margin_marquee(x, y) && (had_table || had_block || closed_mermaid) {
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
        if !area.contains(x, y)
            || (x >= body_left - 6.0 && x <= body_right + 2.0)
            || self.layout.outline.contains(x, y)
            || self.layout.outline_rail.contains(x, y)
        {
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
        let scroll = self.preview.markdown.drawn.visual_offset();
        let origin_y = self
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .map_or(area.y - scroll, |l| l.origin_y(area.y, scroll));
        let start_doc_y = y - origin_y;
        self.preview.markdown.blocks.marquee = Some(MarginMarquee {
            doc: doc_id,
            revision: doc_rev,
            start: (x, y),
            current: (x, y),
            start_doc_y,
            current_doc_y: start_doc_y,
            active: false,
        });
        self.pointer.drag = Drag::Markdown(MarkdownDrag::MarginMarquee);
        self.request_redraw();
        true
    }

    /// 更新边缘框选矩形，并在超出上下视口边缘时滚动并按文档坐标匹配所有相交顶层块。
    pub(in crate::app) fn drag_margin_marquee(&mut self, x: f32, y: f32) {
        let Some(mut marquee) = self.preview.markdown.blocks.marquee.take() else {
            return;
        };
        if !marquee.active && (x - marquee.start.0).hypot(y - marquee.start.1) > DRAG_THRESHOLD {
            marquee.active = true;
        }
        if marquee.active {
            self.scroll_markdown_while_dragging(y);
            let area = self.preview.markdown.area;
            let scroll = self.preview.markdown.scroll();
            let clamped_y = y.clamp(area.y, area.bottom());
            let origin_y = self
                .preview
                .markdown
                .session
                .layout
                .as_ref()
                .map_or(area.y - scroll, |l| l.origin_y(area.y, scroll));
            marquee.current = (x, clamped_y);
            marquee.current_doc_y = clamped_y - origin_y;

            let doc_y0 = marquee.start_doc_y.min(marquee.current_doc_y);
            let doc_y1 = marquee.start_doc_y.max(marquee.current_doc_y);
            let screen_rect = marquee.rect(origin_y);
            let mut selected: Vec<Range<usize>> = Vec::new();
            if let (Some(rope), Some(laid), Some(parsed)) = (
                self.editor.active().and_then(|d| d.text().rope()),
                self.preview.markdown.session.layout.as_ref(),
                self.preview.markdown.session.parsed.as_deref(),
            ) {
                let skip_first = parsed.properties.is_some();
                for (b, block_top, laid_block) in laid.iter_blocks() {
                    if skip_first && b == 0 {
                        continue;
                    }
                    let Some(block_range) = parsed.ranges.get(b) else {
                        continue;
                    };
                    if block_range.is_empty() || block_range.end > rope.len_bytes() {
                        continue;
                    }
                    let block_bottom = block_top + laid_block.height;
                    if block_bottom < doc_y0 || block_top > doc_y1 {
                        continue;
                    }
                    let Some(block) = parsed.blocks.get(b) else {
                        continue;
                    };
                    if matches!(block, plinth_preview::markdown::Block::List(..))
                        && !(doc_y0 <= block_top && block_bottom <= doc_y1)
                    {
                        let list_items: Vec<Range<usize>> = self
                            .preview
                            .markdown
                            .blocks
                            .hits
                            .iter()
                            .filter(|h| {
                                h.unit.block_index == b
                                    && h.unit.list_depth == 0
                                    && h.rect.bottom() >= screen_rect.y
                                    && h.rect.y <= screen_rect.bottom()
                            })
                            .map(|h| h.unit.range.clone())
                            .collect();
                        if !list_items.is_empty() {
                            selected.extend(list_items);
                            continue;
                        }
                    }
                    selected.extend(block_unit_ranges_for(rope, b, block, block_range));
                }
            }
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
        } else {
            marquee.current = (x, y);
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

    /// 以单步原子事务将选定块移动到目标槽位 `target`，成功时返回新文档中已移动内容起点的字节偏移。
    fn apply_block_move(
        &mut self,
        ranges: &[Range<usize>],
        target: &DropTarget,
        slide: bool,
    ) -> Option<usize> {
        self.parse_markdown_inline();
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        let parsed = self.preview.markdown.parsed_for(doc.id)?;
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let source = rope.to_string();
        let (diff_bytes, replacement, caret_abs) =
            blocks::plan_move_units(&source, parsed, ranges, target, crlf)?;
        let plan = build_byte_diff_plan(rope, &diff_bytes, &replacement, caret_abs, slide);
        self.apply_native_block_plan(plan).then_some(caret_abs)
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
        let Some(parsed) = self.preview.markdown.parsed_for(doc.id) else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let source = rope.to_string();
        let Some((diff_bytes, replacement, caret_abs)) =
            blocks::plan_delete_units(&source, parsed, &sel.ranges, crlf)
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

fn block_unit_ranges_for(
    rope: &ropey::Rope,
    block_index: usize,
    block: &plinth_preview::markdown::Block,
    block_range: &Range<usize>,
) -> Vec<Range<usize>> {
    let line_idx = rope.byte_to_line(block_range.start);
    let slice_base = rope.line_to_byte(line_idx);
    let slice_end = rope.byte_to_char(block_range.end.min(rope.len_bytes()));
    let slice_end_byte = rope.char_to_byte(slice_end);
    let slice = rope.byte_slice(slice_base..slice_end_byte).to_string();
    blocks::scan_block_units(&slice, slice_base, block_index, block, block_range)
        .into_iter()
        .filter(|u| u.list_depth == 0)
        .map(|u| u.range)
        .collect()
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
        (
            ListMarker::Ordered(da) | ListMarker::OrderedTask { delimiter: da, .. },
            ListMarker::Ordered(db) | ListMarker::OrderedTask { delimiter: db, .. },
        ) => da == db,
        _ => false,
    }
}

#[derive(Clone, Copy)]
struct SourceSelectionShape {
    contiguous: bool,
    all_list_items: bool,
    list_info: Option<(usize, ListMarker)>,
}

fn is_noop_target(
    source: &str,
    norm: &[Range<usize>],
    shape: SourceSelectionShape,
    target: &DropTarget,
) -> bool {
    let SourceSelectionShape {
        contiguous,
        all_list_items,
        list_info: src_list_info,
    } = shape;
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

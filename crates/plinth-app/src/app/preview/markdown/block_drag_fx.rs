//! 块手柄拖拽期间的弹簧让位、等高占位槽、悬浮卡片坐标与松手归位滑行状态。

use std::collections::HashMap;
use std::ops::Range;

use plinth_editor::DocumentId;
use plinth_render::Rect;
use web_time::Instant;

use super::block_ops::{BlockDrag, BlockHit};

/// 临界阻尼弹簧角频率（rad/s）：约 180–210 ms 内平滑收敛且无过冲。
const SPRING_OMEGA: f32 = 24.0;
const POS_EPS: f32 = 0.25;
const VEL_EPS: f32 = 1.0;
const MAX_DT: f32 = 0.05;
const REVEAL_OPEN_OMEGA: f32 = 22.0;
const REVEAL_CLOSE_OMEGA: f32 = 28.0;
const REVEAL_POS_EPS: f32 = 0.002;
const REVEAL_VEL_EPS: f32 = 0.01;
/// 悬浮卡片最大逻辑高度（超出部分在卡片内裁剪，占位槽保持原始高度）。
pub(crate) const CARD_MAX_HEIGHT: f32 = 360.0;

/// 1D 临界阻尼弹簧，用于位置和矩形尺寸的平滑过渡。
#[derive(Clone, Copy, Debug)]
pub(crate) struct DragSpring {
    pub(crate) pos: f32,
    pub(crate) vel: f32,
    pub(crate) target: f32,
}

impl DragSpring {
    pub(crate) fn new(pos: f32) -> Self {
        Self {
            pos,
            vel: 0.0,
            target: pos,
        }
    }

    pub(crate) fn with_target(pos: f32, target: f32) -> Self {
        Self {
            pos,
            vel: 0.0,
            target,
        }
    }

    pub(crate) fn moving(self) -> bool {
        (self.pos - self.target).abs() > POS_EPS || self.vel.abs() > VEL_EPS
    }

    pub(crate) fn step(&mut self, dt: f32, animate: bool) {
        if !animate {
            self.pos = self.target;
            self.vel = 0.0;
            return;
        }
        if !self.moving() {
            self.pos = self.target;
            self.vel = 0.0;
            return;
        }
        let dt = dt.clamp(0.0, MAX_DT);
        let x0 = self.pos - self.target;
        let v0 = self.vel;
        let e = (-SPRING_OMEGA * dt).exp();
        let c2 = v0 + SPRING_OMEGA * x0;
        self.pos = self.target + (x0 + c2 * dt) * e;
        self.vel = (c2 - SPRING_OMEGA * (x0 + c2 * dt)) * e;
        if !self.moving() {
            self.pos = self.target;
            self.vel = 0.0;
        }
    }
}

/// 1D 临界阻尼弹簧，用于左侧悬停手柄从零伸展与收回的归一化进度（0.0..=1.0）。
#[derive(Clone, Copy, Debug)]
pub(crate) struct HandleRevealSpring {
    pub(crate) pos: f32,
    pub(crate) vel: f32,
    pub(crate) target: f32,
}

impl HandleRevealSpring {
    pub(crate) fn with_target(pos: f32, target: f32) -> Self {
        Self {
            pos,
            vel: 0.0,
            target,
        }
    }

    pub(crate) fn moving(self) -> bool {
        (self.pos - self.target).abs() > REVEAL_POS_EPS || self.vel.abs() > REVEAL_VEL_EPS
    }

    pub(crate) fn step(&mut self, dt: f32, animate: bool) {
        if !animate {
            self.pos = self.target;
            self.vel = 0.0;
            return;
        }
        if !self.moving() {
            self.pos = self.target;
            self.vel = 0.0;
            return;
        }
        let dt = dt.clamp(0.0, MAX_DT);
        let omega = if self.target > 0.5 {
            REVEAL_OPEN_OMEGA
        } else {
            REVEAL_CLOSE_OMEGA
        };
        let x0 = self.pos - self.target;
        let v0 = self.vel;
        let e = (-omega * dt).exp();
        let c2 = v0 + omega * x0;
        self.pos = (self.target + (x0 + c2 * dt) * e).clamp(0.0, 1.0);
        self.vel = (c2 - omega * (x0 + c2 * dt)) * e;
        if !self.moving() {
            self.pos = self.target;
            self.vel = 0.0;
        }
    }
}

/// 松手后被拖块从悬浮卡片位置滑入新排版槽位的接力动画。
#[derive(Clone, Debug)]
pub(crate) struct DropGlide {
    pub(crate) doc: DocumentId,
    pub(crate) revision: u64,
    pub(crate) moved_byte: usize,
    pub(crate) moved_count: usize,
    pub(crate) from_origin: Option<(f32, f32)>,
    pub(crate) matched_ranges: Vec<Range<usize>>,
    pub(crate) dx: DragSpring,
    pub(crate) dy: DragSpring,
}

impl DropGlide {
    pub(crate) fn animating(&self) -> bool {
        self.from_origin.is_some() || self.dx.moving() || self.dy.moving()
    }
}

/// 挂载在 [`super::block_ops::BlockUiState`] 上的块拖拽动画状态。
#[derive(Default)]
pub(crate) struct BlockDragFx {
    pub(crate) shifts: HashMap<Range<usize>, DragSpring>,
    pub(crate) slot_x: Option<DragSpring>,
    pub(crate) slot_y: Option<DragSpring>,
    pub(crate) slot_w: Option<DragSpring>,
    pub(crate) slot_h: f32,
    pub(crate) grab_offset: Option<(f32, f32)>,
    pub(crate) src_rect: Option<Rect>,
    pub(crate) card_rect: Option<Rect>,
    pub(crate) drop_glide: Option<DropGlide>,
    pub(crate) handle_reveals: HashMap<Range<usize>, HandleRevealSpring>,
    last_tick: Option<Instant>,
    handle_last_tick: Option<Instant>,
}

impl BlockDragFx {
    pub(crate) fn clear(&mut self) {
        self.shifts.clear();
        self.slot_x = None;
        self.slot_y = None;
        self.slot_w = None;
        self.slot_h = 0.0;
        self.grab_offset = None;
        self.src_rect = None;
        self.card_rect = None;
        self.drop_glide = None;
        self.handle_reveals.clear();
        self.last_tick = None;
        self.handle_last_tick = None;
    }

    pub(crate) fn cancel_drag(&mut self) {
        self.shifts.clear();
        self.slot_x = None;
        self.slot_y = None;
        self.slot_w = None;
        self.slot_h = 0.0;
        self.grab_offset = None;
        self.src_rect = None;
        self.card_rect = None;
        self.last_tick = None;
    }

    fn drag_animating(&self) -> bool {
        self.shifts.values().any(|s| s.moving())
            || self.slot_x.is_some_and(DragSpring::moving)
            || self.slot_y.is_some_and(DragSpring::moving)
            || self.slot_w.is_some_and(DragSpring::moving)
            || self.drop_glide.as_ref().is_some_and(DropGlide::animating)
    }

    pub(crate) fn animating(&self) -> bool {
        self.drag_animating() || self.handle_reveals.values().any(|s| s.moving())
    }

    pub(crate) fn settle(&mut self) {
        if self.drop_glide.as_ref().is_some_and(|g| !g.animating()) {
            self.drop_glide = None;
        }
        if !self.drag_animating() && self.slot_y.is_none() {
            self.last_tick = None;
        }
        self.handle_reveals
            .retain(|_, s| s.target > 0.5 || s.moving() || s.pos > REVEAL_POS_EPS);
        if !self.handle_reveals.values().any(|s| s.moving()) {
            self.handle_last_tick = None;
        }
    }

    pub(crate) fn handle_reveal(&self, range: &Range<usize>) -> f32 {
        self.handle_reveals.get(range).map_or(0.0, |s| s.pos)
    }

    pub(crate) fn any_handle_visible(&self) -> bool {
        self.handle_reveals.values().any(|s| s.pos > 0.1)
    }

    pub(crate) fn step_handle_reveals(
        &mut self,
        active: Option<&Range<usize>>,
        dragging: bool,
        animate: bool,
    ) {
        if dragging {
            self.handle_reveals.clear();
            self.handle_last_tick = None;
            return;
        }
        for spring in self.handle_reveals.values_mut() {
            spring.target = 0.0;
        }
        if let Some(range) = active {
            self.handle_reveals
                .entry(range.clone())
                .or_insert_with(|| HandleRevealSpring::with_target(0.0, 1.0))
                .target = 1.0;
        }
        if self.handle_reveals.is_empty() {
            self.handle_last_tick = None;
            return;
        }
        let now = Instant::now();
        let dt = self
            .handle_last_tick
            .map_or(1.0 / 60.0, |prev| now.duration_since(prev).as_secs_f32())
            .min(MAX_DT);
        for spring in self.handle_reveals.values_mut() {
            spring.step(dt, animate);
        }
        self.handle_reveals
            .retain(|_, s| s.target > 0.5 || s.moving() || s.pos > REVEAL_POS_EPS);
        self.handle_last_tick = self
            .handle_reveals
            .values()
            .any(|s| s.moving())
            .then_some(now);
    }

    /// 拖拽松手落盘后启动从卡片位置到新布局位置的接力滑行。
    pub(crate) fn start_drop_glide(
        &mut self,
        doc: DocumentId,
        revision: u64,
        moved_byte: usize,
        moved_count: usize,
        card_origin: (f32, f32),
    ) {
        self.cancel_drag();
        self.drop_glide = Some(DropGlide {
            doc,
            revision,
            moved_byte,
            moved_count: moved_count.max(1),
            from_origin: Some(card_origin),
            matched_ranges: Vec::new(),
            dx: DragSpring::new(0.0),
            dy: DragSpring::new(0.0),
        });
        self.last_tick = Some(Instant::now());
    }

    /// 每帧在排版完成后推进进行中的拖拽弹簧（或松手归位弹簧）。
    pub(crate) fn step(
        &mut self,
        drag: Option<&BlockDrag>,
        hits: &[BlockHit],
        (doc_id, revision, body_left, body_w, animate): (DocumentId, u64, f32, f32, bool),
    ) {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map_or(1.0 / 60.0, |prev| now.duration_since(prev).as_secs_f32())
            .min(MAX_DT);

        if let Some(drag) = drag
            && drag.dragging
            && drag.doc == doc_id
            && drag.revision == revision
        {
            self.drop_glide = None;
            self.step_active_drag(drag, hits, body_left, body_w, dt, animate);
            self.last_tick = Some(now);
            return;
        }

        if let Some(glide) = &mut self.drop_glide {
            if glide.doc != doc_id {
                self.drop_glide = None;
                self.last_tick = None;
                return;
            }
            if glide.revision != revision && glide.from_origin.is_some() {
                // 等待最新 revision 的排版命中框到达后再计算起点差值。
                return;
            }
            if let Some((from_x, from_y)) = glide.from_origin.take() {
                let matched = match_moved_units(hits, glide.moved_byte, glide.moved_count);
                if let Some(rect) = bounding_rect(&matched) {
                    glide.matched_ranges = matched.iter().map(|h| h.unit.range.clone()).collect();
                    glide.dx = DragSpring::with_target(from_x - rect.x, 0.0);
                    glide.dy = DragSpring::with_target(from_y - rect.y, 0.0);
                } else {
                    self.drop_glide = None;
                    self.last_tick = None;
                    return;
                }
            }
            glide.dx.step(dt, animate);
            glide.dy.step(dt, animate);
            if !glide.animating() {
                self.drop_glide = None;
                self.last_tick = None;
            } else {
                self.last_tick = Some(now);
            }
        } else if !self.shifts.is_empty() || self.slot_y.is_some() {
            self.cancel_drag();
        }
    }

    fn step_active_drag(
        &mut self,
        drag: &BlockDrag,
        hits: &[BlockHit],
        body_left: f32,
        body_w: f32,
        dt: f32,
        animate: bool,
    ) {
        let is_dragged = |r: &Range<usize>| {
            drag.ranges
                .iter()
                .any(|dr| dr.start <= r.start && r.end <= dr.end)
        };
        let dragged_hits: Vec<&BlockHit> =
            hits.iter().filter(|h| is_dragged(&h.unit.range)).collect();
        if let Some(rect) = bounding_rect(&dragged_hits) {
            self.src_rect = Some(rect);
            if self.grab_offset.is_none() {
                self.grab_offset = Some((drag.start.0 - rect.x, drag.start.1 - rect.y));
            }
        }
        let Some(src_rect) = self.src_rect else {
            return;
        };

        let src_start = drag.ranges.iter().map(|r| r.start).min().unwrap_or(0);
        let src_end = drag.ranges.iter().map(|r| r.end).max().unwrap_or(0);

        let drag_h = src_rect.h.max(16.0);
        let step_h = compute_step_height(hits, &dragged_hits, src_rect, src_start, src_end, drag_h);
        self.slot_h = drag_h;

        let mut target_slot_y = src_rect.y;
        let mut target_slot_x = src_rect.x;
        let mut target_slot_w = src_rect.w;

        if let Some(slot) = &drag.drop {
            let insert_at = slot.target.insert_at;
            let indent_x = (slot.indent_depth as f32 * 16.0).min(body_w * 0.35);
            target_slot_x = body_left + indent_x;
            target_slot_w = (body_w - indent_x).max(20.0);

            if insert_at > src_end {
                let mut last_shifted: Option<&BlockHit> = None;
                for hit in hits {
                    if is_dragged(&hit.unit.range) {
                        continue;
                    }
                    let target_dy = if hit.unit.range.start >= src_end
                        && hit.unit.range.end <= insert_at
                    {
                        if last_shifted.is_none_or(|prev| hit.rect.bottom() > prev.rect.bottom()) {
                            last_shifted = Some(hit);
                        }
                        -step_h
                    } else {
                        0.0
                    };
                    let spring = self
                        .shifts
                        .entry(hit.unit.range.clone())
                        .or_insert_with(|| DragSpring::new(0.0));
                    spring.target = target_dy;
                }
                let gap = (step_h - drag_h).max(0.0);
                target_slot_y = if let Some(last) = last_shifted {
                    last.rect.bottom() - step_h + gap
                } else {
                    slot.line_y - step_h + gap * 0.5
                };
            } else {
                let mut first_shifted: Option<&BlockHit> = None;
                for hit in hits {
                    if is_dragged(&hit.unit.range) {
                        continue;
                    }
                    let target_dy =
                        if hit.unit.range.start >= insert_at && hit.unit.range.end <= src_start {
                            if first_shifted.is_none_or(|prev| hit.rect.y < prev.rect.y) {
                                first_shifted = Some(hit);
                            }
                            step_h
                        } else {
                            0.0
                        };
                    let spring = self
                        .shifts
                        .entry(hit.unit.range.clone())
                        .or_insert_with(|| DragSpring::new(0.0));
                    spring.target = target_dy;
                }
                target_slot_y = if let Some(first) = first_shifted {
                    first.rect.y
                } else {
                    slot.line_y + 1.5
                };
            }
        } else {
            for hit in hits {
                if !is_dragged(&hit.unit.range) {
                    let spring = self
                        .shifts
                        .entry(hit.unit.range.clone())
                        .or_insert_with(|| DragSpring::new(0.0));
                    spring.target = 0.0;
                }
            }
        }

        // 只保留当前可见命中列表中非拖拽单元的弹簧。
        self.shifts
            .retain(|range, _| !is_dragged(range) && hits.iter().any(|h| &h.unit.range == range));
        for spring in self.shifts.values_mut() {
            spring.step(dt, animate);
        }

        step_slot_axis(&mut self.slot_x, src_rect.x, target_slot_x, dt, animate);
        step_slot_axis(&mut self.slot_y, src_rect.y, target_slot_y, dt, animate);
        step_slot_axis(&mut self.slot_w, src_rect.w, target_slot_w, dt, animate);
    }

    /// 返回拖拽或归位阶段需要画出的占位灰槽（如果存在）。
    pub(crate) fn slot_rect(&self) -> Option<Rect> {
        let (x, y, w) = (self.slot_x?, self.slot_y?, self.slot_w?);
        (self.slot_h > 0.0).then_some(Rect::new(x.pos, y.pos, w.pos, self.slot_h))
    }

    /// 返回当前帧某个 `unit_range` 是否应隐藏原位绘制、以及需要叠加的 `(dx, dy)` 偏移。
    pub(crate) fn unit_paint_state(
        &self,
        drag: Option<&BlockDrag>,
        unit_range: &Range<usize>,
    ) -> (bool, (f32, f32)) {
        if let Some(drag) = drag
            && drag.dragging
        {
            let hidden = drag
                .ranges
                .iter()
                .any(|dr| dr.start <= unit_range.start && unit_range.end <= dr.end);
            if hidden {
                return (true, (0.0, 0.0));
            }
            let dy = self.shifts.get(unit_range).map_or(0.0, |s| s.pos);
            return (false, (0.0, dy));
        }
        if let Some(glide) = &self.drop_glide
            && glide.matched_ranges.iter().any(|mr| mr == unit_range)
        {
            return (false, (glide.dx.pos, glide.dy.pos));
        }
        (false, (0.0, 0.0))
    }
}

fn step_slot_axis(
    slot: &mut Option<DragSpring>,
    initial: f32,
    target: f32,
    dt: f32,
    animate: bool,
) {
    let s = slot.get_or_insert_with(|| DragSpring::new(initial));
    s.target = target;
    s.step(dt, animate);
}

fn compute_step_height(
    hits: &[BlockHit],
    dragged_hits: &[&BlockHit],
    src_rect: Rect,
    src_start: usize,
    src_end: usize,
    drag_h: f32,
) -> f32 {
    if dragged_hits.is_empty() {
        return drag_h + 6.0;
    }
    let next_gap = hits
        .iter()
        .filter(|h| h.unit.range.start >= src_end && h.rect.y >= src_rect.bottom() - 2.0)
        .map(|h| h.rect.y - src_rect.bottom())
        .min_by(|a, b| a.total_cmp(b));
    let prev_gap = hits
        .iter()
        .filter(|h| h.unit.range.end <= src_start && h.rect.bottom() <= src_rect.y + 2.0)
        .map(|h| src_rect.y - h.rect.bottom())
        .min_by(|a, b| a.total_cmp(b));
    let gap = next_gap.or(prev_gap).unwrap_or(6.0).clamp(0.0, 48.0);
    drag_h + gap
}

fn bounding_rect(hits: &[&BlockHit]) -> Option<Rect> {
    let mut x0 = f32::INFINITY;
    let mut y0 = f32::INFINITY;
    let mut x1 = f32::NEG_INFINITY;
    let mut y1 = f32::NEG_INFINITY;
    for hit in hits {
        x0 = x0.min(hit.rect.x);
        y0 = y0.min(hit.rect.y);
        x1 = x1.max(hit.rect.right());
        y1 = y1.max(hit.rect.bottom());
    }
    (x0.is_finite() && y0.is_finite() && x1 > x0 && y1 > y0)
        .then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

fn match_moved_units(hits: &[BlockHit], moved_byte: usize, moved_count: usize) -> Vec<&BlockHit> {
    let Some(first_idx) = hits
        .iter()
        .position(|h| h.unit.range.start <= moved_byte && moved_byte < h.unit.range.end)
        .or_else(|| hits.iter().position(|h| h.unit.range.start >= moved_byte))
    else {
        return Vec::new();
    };
    let depth = hits[first_idx].unit.list_depth;
    hits[first_idx..]
        .iter()
        .filter(|h| h.unit.list_depth == depth)
        .take(moved_count)
        .collect()
}

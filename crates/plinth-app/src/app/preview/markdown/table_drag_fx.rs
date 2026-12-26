//! Markdown 表格行、列拖拽期间的弹簧让位、占位灰槽、浮卡坐标与松手归位状态。

use plinth_editor::DocumentId;
use plinth_render::Rect;
use web_time::Instant;

use super::table::TableHandleDrag;
use crate::app::animation::DragSpring;
use crate::app::animation::drag_spring::{DRAG_MAX_DT, step_slot_axis};

/// 行浮卡围绕行矩形的外边距（逻辑像素）。
pub(crate) const ROW_CARD_PAD: (f32, f32) = (4.0, 2.0);
/// 列浮卡围绕列矩形的外边距（逻辑像素）。
pub(crate) const COL_CARD_PAD: (f32, f32) = (2.0, 4.0);

/// 当前帧已排版表格的屏幕几何信息。
#[derive(Clone, Copy)]
pub(crate) struct TableLayoutGeometry<'a> {
    pub(crate) doc: DocumentId,
    pub(crate) revision: u64,
    pub(crate) block: usize,
    pub(crate) rect: Rect,
    pub(crate) cols: &'a [f32],
    pub(crate) rows: &'a [f32],
}

/// 松手后被拖表格行/列从浮卡位置滑入新槽位的接力动画。
#[derive(Clone, Debug)]
pub(crate) struct TableDropGlide {
    pub(crate) doc: DocumentId,
    pub(crate) revision: u64,
    pub(crate) block: usize,
    pub(crate) table_start: usize,
    pub(crate) is_row: bool,
    pub(crate) dest_index: usize,
    pub(crate) from_origin: Option<(f32, f32)>,
    pub(crate) dx: DragSpring,
    pub(crate) dy: DragSpring,
}

impl TableDropGlide {
    pub(crate) fn animating(&self) -> bool {
        self.from_origin.is_some() || self.dx.moving() || self.dy.moving()
    }
}

/// 挂载在 [`super::MarkdownPreview`] 上的表格行列拖拽动画状态。
#[derive(Default)]
pub(crate) struct TableDragFx {
    pub(crate) pointer: (f32, f32),
    pub(crate) grab_offset: Option<(f32, f32)>,
    pub(crate) shifts: Vec<DragSpring>,
    pub(crate) slot_x: Option<DragSpring>,
    pub(crate) slot_y: Option<DragSpring>,
    pub(crate) slot_w: Option<DragSpring>,
    pub(crate) slot_h: Option<DragSpring>,
    pub(crate) card_rect: Option<Rect>,
    pub(crate) drop_glide: Option<TableDropGlide>,
    last_tick: Option<Instant>,
}

/// Target slot for [`TableDragFx::start_drop_glide`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct TableDropTarget {
    pub doc: DocumentId,
    pub revision: u64,
    pub block: usize,
    pub table_start: usize,
    pub is_row: bool,
    pub dest_index: usize,
}

impl TableDragFx {
    fn drag_animating(&self) -> bool {
        self.shifts.iter().any(|s| s.moving())
            || self.slot_x.is_some_and(DragSpring::moving)
            || self.slot_y.is_some_and(DragSpring::moving)
            || self.slot_w.is_some_and(DragSpring::moving)
            || self.slot_h.is_some_and(DragSpring::moving)
            || self
                .drop_glide
                .as_ref()
                .is_some_and(TableDropGlide::animating)
    }

    pub(crate) fn animating(&self) -> bool {
        self.drag_animating()
    }

    pub(crate) fn clear(&mut self) {
        self.pointer = (0.0, 0.0);
        self.cancel_drag();
        self.drop_glide = None;
    }

    pub(crate) fn cancel_drag(&mut self) {
        self.grab_offset = None;
        self.shifts.clear();
        self.slot_x = None;
        self.slot_y = None;
        self.slot_w = None;
        self.slot_h = None;
        self.card_rect = None;
        self.last_tick = None;
    }

    pub(crate) fn settle(&mut self) {
        if self.drop_glide.as_ref().is_some_and(|g| !g.animating()) {
            self.drop_glide = None;
        }
        if !self.drag_animating() && self.slot_y.is_none() {
            self.last_tick = None;
        }
    }

    /// 返回松手前浮卡内行/列内容区的左上角坐标，用于衔接归位滑行。
    pub(crate) fn card_origin(&self, is_row: bool) -> Option<(f32, f32)> {
        let card = self.card_rect?;
        let (px, py) = if is_row { ROW_CARD_PAD } else { COL_CARD_PAD };
        Some((card.x + px, card.y + py))
    }

    /// 返回当前帧占位灰槽（窗口坐标）。
    pub(crate) fn slot_rect(&self) -> Option<Rect> {
        let (x, y, w, h) = (self.slot_x?, self.slot_y?, self.slot_w?, self.slot_h?);
        (w.pos > 0.0 && h.pos > 0.0).then_some(Rect::new(x.pos, y.pos, w.pos, h.pos))
    }

    /// 启动松手后的归位弹簧。
    pub(crate) fn start_drop_glide(
        &mut self,
        target: TableDropTarget,
        from_origin: Option<(f32, f32)>,
        animate: bool,
    ) {
        let TableDropTarget {
            doc,
            revision,
            block,
            table_start,
            is_row,
            dest_index,
        } = target;
        self.cancel_drag();
        if !animate {
            self.drop_glide = None;
            return;
        }
        let Some(from_origin) = from_origin else {
            self.drop_glide = None;
            return;
        };
        self.drop_glide = Some(TableDropGlide {
            doc,
            revision,
            block,
            table_start,
            is_row,
            dest_index,
            from_origin: Some(from_origin),
            dx: DragSpring::new(0.0),
            dy: DragSpring::new(0.0),
        });
        self.last_tick = Some(Instant::now());
    }

    /// 每帧在获取表格排版矩形后推进弹簧（拖拽中或松手归位）。
    pub(crate) fn step(
        &mut self,
        drag: Option<&TableHandleDrag>,
        geometry: Option<TableLayoutGeometry<'_>>,
        animate: bool,
    ) {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map_or(1.0 / 60.0, |prev| now.duration_since(prev).as_secs_f32())
            .min(DRAG_MAX_DT);

        let keep_tick = self.step_dt(drag, geometry, dt, animate);
        self.last_tick = keep_tick.then_some(now);
    }

    fn step_dt(
        &mut self,
        drag: Option<&TableHandleDrag>,
        geometry: Option<TableLayoutGeometry<'_>>,
        dt: f32,
        animate: bool,
    ) -> bool {
        let Some(TableLayoutGeometry {
            doc: doc_id,
            revision,
            block,
            rect: table_rect,
            cols,
            rows,
        }) = geometry
        else {
            if self.drop_glide.is_none() && (!self.shifts.is_empty() || self.slot_y.is_some()) {
                self.cancel_drag();
            }
            return self.drop_glide.is_some();
        };

        if let Some(drag) = drag
            && drag.dragging
            && drag.matches(doc_id, revision)
            && drag.block == block
        {
            self.drop_glide = None;
            self.step_active_drag(drag, table_rect, cols, rows, dt, animate);
            return true;
        }

        if let Some(glide) = &mut self.drop_glide {
            if glide.doc != doc_id {
                self.drop_glide = None;
                return false;
            }
            if (glide.revision != revision || glide.block != block) && glide.from_origin.is_some() {
                // 等待最新 revision 排版完成再计算归位偏移。
                return true;
            }
            if let Some((from_x, from_y)) = glide.from_origin.take() {
                let target = if glide.is_row {
                    (glide.dest_index < rows.len()).then(|| {
                        let y: f32 = rows[..glide.dest_index].iter().sum();
                        (table_rect.x, table_rect.y + y)
                    })
                } else {
                    (glide.dest_index < cols.len()).then(|| {
                        let x: f32 = cols[..glide.dest_index].iter().sum();
                        (table_rect.x + x, table_rect.y)
                    })
                };
                if let Some((tx, ty)) = target {
                    glide.dx = DragSpring::with_target(from_x - tx, 0.0);
                    glide.dy = DragSpring::with_target(from_y - ty, 0.0);
                } else {
                    self.drop_glide = None;
                    return false;
                }
            }
            glide.dx.step(dt, animate);
            glide.dy.step(dt, animate);
            if !glide.animating() {
                self.drop_glide = None;
                return false;
            }
            return true;
        }

        if !self.shifts.is_empty() || self.slot_y.is_some() {
            self.cancel_drag();
        }
        false
    }

    fn step_active_drag(
        &mut self,
        drag: &TableHandleDrag,
        table_rect: Rect,
        cols: &[f32],
        rows: &[f32],
        dt: f32,
        animate: bool,
    ) {
        if drag.is_row {
            let count = rows.len();
            if drag.from == 0 || drag.from >= count {
                return;
            }
            let ys = boundaries(table_rect.y, rows);
            let from_y0 = ys[drag.from];
            let h_from = rows[drag.from];
            if self.grab_offset.is_none() {
                let px = if self.pointer.0 > 0.0 {
                    self.pointer.0
                } else {
                    drag.start.0
                };
                let py = if self.pointer.1 > 0.0 {
                    self.pointer.1
                } else {
                    drag.start.1
                };
                self.grab_offset = Some((px - table_rect.x, py - from_y0));
            }

            let dest = drag.dest.clamp(1, count - 1);
            if self.shifts.len() != count {
                self.shifts.resize(count, DragSpring::new(0.0));
            }
            for (r, spring) in self.shifts.iter_mut().enumerate() {
                if r == 0 || r == drag.from {
                    spring.target = 0.0;
                    continue;
                }
                spring.target = if drag.from < dest && r > drag.from && r <= dest {
                    -h_from
                } else if dest < drag.from && r >= dest && r < drag.from {
                    h_from
                } else {
                    0.0
                };
            }
            for spring in &mut self.shifts {
                spring.step(dt, animate);
            }

            let target_slot_y = if dest == drag.from {
                from_y0
            } else if dest > drag.from {
                ys[dest + 1] - h_from
            } else {
                ys[dest]
            };
            step_slot_axis(&mut self.slot_x, table_rect.x, table_rect.x, dt, animate);
            step_slot_axis(&mut self.slot_y, from_y0, target_slot_y, dt, animate);
            step_slot_axis(&mut self.slot_w, table_rect.w, table_rect.w, dt, animate);
            step_slot_axis(&mut self.slot_h, h_from, h_from, dt, animate);
        } else {
            let count = cols.len();
            if drag.from >= count {
                return;
            }
            let xs = boundaries(table_rect.x, cols);
            let from_x0 = xs[drag.from];
            let w_from = cols[drag.from];
            if self.grab_offset.is_none() {
                let px = if self.pointer.0 > 0.0 {
                    self.pointer.0
                } else {
                    drag.start.0
                };
                let py = if self.pointer.1 > 0.0 {
                    self.pointer.1
                } else {
                    drag.start.1
                };
                self.grab_offset = Some((px - from_x0, py - table_rect.y));
            }

            let dest = drag.dest.clamp(0, count - 1);
            if self.shifts.len() != count {
                self.shifts.resize(count, DragSpring::new(0.0));
            }
            for (c, spring) in self.shifts.iter_mut().enumerate() {
                if c == drag.from {
                    spring.target = 0.0;
                    continue;
                }
                spring.target = if drag.from < dest && c > drag.from && c <= dest {
                    -w_from
                } else if dest < drag.from && c >= dest && c < drag.from {
                    w_from
                } else {
                    0.0
                };
            }
            for spring in &mut self.shifts {
                spring.step(dt, animate);
            }

            let target_slot_x = if dest == drag.from {
                from_x0
            } else if dest > drag.from {
                xs[dest + 1] - w_from
            } else {
                xs[dest]
            };
            step_slot_axis(&mut self.slot_x, from_x0, target_slot_x, dt, animate);
            step_slot_axis(&mut self.slot_y, table_rect.y, table_rect.y, dt, animate);
            step_slot_axis(&mut self.slot_w, w_from, w_from, dt, animate);
            step_slot_axis(&mut self.slot_h, table_rect.h, table_rect.h, dt, animate);
        }
    }
}

fn boundaries(start: f32, sizes: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(sizes.len() + 1);
    let mut cur = start;
    out.push(cur);
    for &s in sizes {
        cur += s;
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_richtext::overlay::TableControl;

    fn sample_hit() -> plinth_richtext::TableHit {
        plinth_richtext::TableHit {
            block: 2,
            range: 0..40,
            rect: Rect::new(100.0, 200.0, 300.0, 120.0),
            visible: Rect::new(100.0, 200.0, 300.0, 120.0),
            cols: vec![80.0, 120.0, 100.0].into(),
            rows: vec![30.0, 30.0, 30.0, 30.0].into(),
            aligns: Vec::new().into(),
        }
    }

    #[test]
    fn row_drag_keeps_header_pinned_and_parts_data_rows() {
        let doc = DocumentId(1);
        let hit = sample_hit();
        let mut drag = TableHandleDrag::start_for_control(
            doc,
            5,
            &hit,
            TableControl::Row(1),
            (95.0, 245.0),
            0,
        )
        .unwrap();
        drag.dragging = true;
        drag.dest = 3;

        let mut fx = TableDragFx::default();
        for _ in 0..35 {
            fx.step_dt(
                Some(&drag),
                Some(TableLayoutGeometry {
                    doc,
                    revision: 5,
                    block: 2,
                    rect: hit.rect,
                    cols: &hit.cols,
                    rows: &hit.rows,
                }),
                1.0 / 60.0,
                true,
            );
        }

        assert_eq!(fx.shifts[0].pos, 0.0);
        assert_eq!(fx.shifts[1].pos, 0.0);
        assert!((fx.shifts[2].pos + 30.0).abs() < 0.5);
        assert!((fx.shifts[3].pos + 30.0).abs() < 0.5);
        let slot = fx.slot_rect().unwrap();
        assert!((slot.y - 290.0).abs() < 0.5);
        assert!((slot.h - 30.0).abs() < 0.5);
    }

    #[test]
    fn col_drag_parts_columns_horizontally_and_moves_slot() {
        let doc = DocumentId(1);
        let hit = sample_hit();
        let mut drag = TableHandleDrag::start_for_control(
            doc,
            5,
            &hit,
            TableControl::Column(2),
            (350.0, 195.0),
            0,
        )
        .unwrap();
        drag.dragging = true;
        drag.dest = 0;

        let mut fx = TableDragFx::default();
        for _ in 0..35 {
            fx.step_dt(
                Some(&drag),
                Some(TableLayoutGeometry {
                    doc,
                    revision: 5,
                    block: 2,
                    rect: hit.rect,
                    cols: &hit.cols,
                    rows: &hit.rows,
                }),
                1.0 / 60.0,
                true,
            );
        }

        assert!((fx.shifts[0].pos - 100.0).abs() < 0.5);
        assert!((fx.shifts[1].pos - 100.0).abs() < 0.5);
        assert_eq!(fx.shifts[2].pos, 0.0);
        let slot = fx.slot_rect().unwrap();
        assert!((slot.x - 100.0).abs() < 0.5);
        assert!((slot.w - 100.0).abs() < 0.5);
    }

    #[test]
    fn drop_glide_converges_after_revision_updates() {
        let doc = DocumentId(1);
        let hit = sample_hit();
        let mut fx = TableDragFx::default();
        fx.start_drop_glide(
            TableDropTarget {
                doc,
                revision: 6,
                block: 2,
                table_start: hit.range.start,
                is_row: true,
                dest_index: 3,
            },
            Some((100.0, 210.0)),
            true,
        );

        // Old revision waits cleanly without discarding glide.
        assert!(fx.step_dt(
            None,
            Some(TableLayoutGeometry {
                doc,
                revision: 5,
                block: 2,
                rect: hit.rect,
                cols: &hit.cols,
                rows: &hit.rows,
            }),
            1.0 / 60.0,
            true
        ));
        assert!(fx.drop_glide.as_ref().unwrap().from_origin.is_some());

        // New revision computes delta and converges to zero.
        for _ in 0..40 {
            fx.step_dt(
                None,
                Some(TableLayoutGeometry {
                    doc,
                    revision: 6,
                    block: 2,
                    rect: hit.rect,
                    cols: &hit.cols,
                    rows: &hit.rows,
                }),
                1.0 / 60.0,
                true,
            );
        }
        assert!(fx.drop_glide.is_none());
    }
}

//! 侧栏文件树拖拽期间的弹簧让位、等高占位灰槽、浮卡坐标平滑与松手归位滑行状态。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use plinth_editor::Workspace;
use plinth_render::Rect;
use web_time::Instant;

use super::tree_drag::{TreeDrag, TreeReorder};
use crate::app::animation::DragSpring;
use crate::app::animation::drag_spring::{DRAG_MAX_DT, step_slot_axis};

/// 按 `TreeReorder` 计算当前文件树中对应的插入行索引。
pub(crate) fn reorder_insert_row_index(ws: &Workspace, reorder: &TreeReorder) -> usize {
    let rows = ws.rows();
    if let Some(idx) = reorder.before.as_ref().and_then(|b| ws.row_of(b)) {
        idx
    } else if reorder.parent_dir == ws.root {
        rows.len()
    } else if let Some(dir_idx) = ws.row_of(&reorder.parent_dir) {
        rows[dir_idx].end
    } else {
        rows.len()
    }
}

/// 松手或取消后被拖条目从浮卡位置滑回目标行槽位的接力动画。
#[derive(Clone, Debug)]
pub(crate) struct TreeDropGlide {
    pub(crate) path: PathBuf,
    pub(crate) fallback_dir: Option<PathBuf>,
    pub(crate) from_card: Rect,
    pub(crate) dx: DragSpring,
    pub(crate) dy: DragSpring,
    pub(crate) initialized: bool,
    pub(crate) into_folder: bool,
}

impl TreeDropGlide {
    pub(crate) fn animating(&self) -> bool {
        !self.initialized || self.dx.moving() || self.dy.moving()
    }
}

/// 挂载在 [`super::tree::TreeState`] 上的目录树拖拽动画状态。
#[derive(Default)]
pub(crate) struct TreeDragFx {
    pub(crate) shifts: HashMap<PathBuf, DragSpring>,
    pub(crate) slot_x: Option<DragSpring>,
    pub(crate) slot_y: Option<DragSpring>,
    pub(crate) slot_w: Option<DragSpring>,
    pub(crate) slot_h: f32,
    pub(crate) card_x: Option<DragSpring>,
    pub(crate) card_y: Option<DragSpring>,
    pub(crate) card_w: Option<DragSpring>,
    prev_in_sidebar: Option<bool>,
    pub(crate) hidden_paths: HashSet<PathBuf>,
    pub(crate) last_card_rect: Option<Rect>,
    pub(crate) drop_glide: Option<TreeDropGlide>,
    last_tick: Option<Instant>,
    card_tick: Option<Instant>,
}

impl TreeDragFx {
    fn drag_animating(&self) -> bool {
        self.shifts.values().any(|s| s.moving())
            || self.slot_x.is_some_and(DragSpring::moving)
            || self.slot_y.is_some_and(DragSpring::moving)
            || self.slot_w.is_some_and(DragSpring::moving)
            || self.card_x.is_some_and(DragSpring::moving)
            || self.card_y.is_some_and(DragSpring::moving)
            || self.card_w.is_some_and(DragSpring::moving)
            || self
                .drop_glide
                .as_ref()
                .is_some_and(TreeDropGlide::animating)
    }

    pub(crate) fn animating(&self) -> bool {
        self.drag_animating()
    }

    pub(crate) fn clear_active(&mut self) {
        self.shifts.clear();
        self.slot_x = None;
        self.slot_y = None;
        self.slot_w = None;
        self.slot_h = 0.0;
        self.card_x = None;
        self.card_y = None;
        self.card_w = None;
        self.prev_in_sidebar = None;
        self.hidden_paths.clear();
        self.last_card_rect = None;
        self.last_tick = None;
        self.card_tick = None;
    }

    pub(crate) fn settle(&mut self) {
        if self.drop_glide.as_ref().is_some_and(|g| !g.animating()) {
            self.drop_glide = None;
        }
        if !self.drag_animating() && self.slot_y.is_none() {
            self.last_tick = None;
            self.card_tick = None;
        }
    }

    pub(crate) fn row_shift(&self, path: &Path) -> f32 {
        self.shifts.get(path).map_or(0.0, |s| s.pos)
    }

    pub(crate) fn row_hidden(&self, path: &Path) -> bool {
        self.hidden_paths.contains(path)
    }

    pub(crate) fn slot_rect(&self) -> Option<Rect> {
        let (x, y, w) = (self.slot_x?, self.slot_y?, self.slot_w?);
        (self.slot_h > 0.0).then_some(Rect::new(x.pos, y.pos, w.pos, self.slot_h))
    }

    /// 推进浮卡矩形：纵轴始终 1:1 零延迟锁死到指针抓握点（快速折返不滞后），
    /// 同区域内横轴也直接跟手；仅在侧栏行卡与侧栏外药丸之间切换时平滑过渡宽度与横坐标。
    pub(crate) fn step_card_rect(&mut self, target: Rect, in_sidebar: bool, animate: bool) -> Rect {
        let now = Instant::now();
        let dt = self
            .card_tick
            .map_or(1.0 / 60.0, |prev| now.duration_since(prev).as_secs_f32())
            .min(DRAG_MAX_DT);
        let zone_changed = self.prev_in_sidebar.is_some_and(|prev| prev != in_sidebar);
        self.prev_in_sidebar = Some(in_sidebar);
        let animate_x = animate && (zone_changed || self.card_w.is_some_and(DragSpring::moving));
        if animate_x {
            step_slot_axis(&mut self.card_x, target.x, target.x, dt, true);
            step_slot_axis(&mut self.card_w, target.w, target.w, dt, true);
        } else {
            self.card_x = Some(DragSpring::new(target.x));
            self.card_w = Some(DragSpring::new(target.w));
        }
        // 纵轴永远不走滞后弹簧，确保指针始终对准按下时抓住的位置。
        self.card_y = Some(DragSpring::new(target.y));
        self.card_tick = Some(now);
        let rect = Rect::new(
            self.card_x.map_or(target.x, |s| s.pos),
            target.y,
            self.card_w.map_or(target.w, |s| s.pos),
            target.h,
        );
        self.last_card_rect = Some(rect);
        rect
    }

    /// 拖拽松手或取消时启动从浮卡位置滑入目标行槽位的归位动画。
    pub(crate) fn start_drop_glide(
        &mut self,
        path: PathBuf,
        fallback_dir: Option<PathBuf>,
        from_card: Option<Rect>,
        animate: bool,
    ) {
        self.clear_active();
        if !animate {
            self.drop_glide = None;
            return;
        }
        let Some(from_card) = from_card else {
            self.drop_glide = None;
            return;
        };
        self.drop_glide = Some(TreeDropGlide {
            path,
            fallback_dir,
            from_card,
            dx: DragSpring::new(0.0),
            dy: DragSpring::new(0.0),
            initialized: false,
            into_folder: false,
        });
        self.last_tick = Some(Instant::now());
    }

    /// 每帧绘制文件树前推进拖拽让位与归位弹簧。
    pub(crate) fn step(
        &mut self,
        drag: Option<&TreeDrag>,
        ws: Option<&Workspace>,
        tree: Rect,
        scroll: f32,
        row_height: f32,
        animate: bool,
    ) {
        let Some(ws) = ws else {
            self.clear_active();
            self.drop_glide = None;
            return;
        };
        let now = Instant::now();
        let dt = self
            .last_tick
            .map_or(1.0 / 60.0, |prev| now.duration_since(prev).as_secs_f32())
            .min(DRAG_MAX_DT);

        let running = self.step_dt(drag, ws, tree, scroll, row_height, dt, animate);
        self.last_tick = running.then_some(now);
    }

    #[allow(clippy::too_many_arguments)]
    fn step_dt(
        &mut self,
        drag: Option<&TreeDrag>,
        ws: &Workspace,
        tree: Rect,
        scroll: f32,
        row_height: f32,
        dt: f32,
        animate: bool,
    ) -> bool {
        if let Some(drag) = drag.filter(|d| d.active) {
            self.drop_glide = None;
            self.step_active_drag(drag, ws, tree, scroll, row_height, dt, animate);
            return true;
        }

        self.hidden_paths.clear();
        self.slot_x = None;
        self.slot_y = None;
        self.slot_w = None;
        self.slot_h = 0.0;
        self.card_x = None;
        self.card_y = None;
        self.card_w = None;
        self.prev_in_sidebar = None;
        self.card_tick = None;
        self.last_card_rect = None;

        // 其余未归位行偏移同步收敛回 0。
        let rows = ws.rows();
        for spring in self.shifts.values_mut() {
            spring.target = 0.0;
            spring.step(dt, animate);
        }
        self.shifts
            .retain(|path, spring| spring.moving() && ws.row_of(path).is_some());

        if let Some(glide) = &mut self.drop_glide {
            if !glide.initialized {
                let target_idx = ws
                    .row_of(&glide.path)
                    .inspect(|_| glide.into_folder = false)
                    .or_else(|| {
                        glide
                            .fallback_dir
                            .as_deref()
                            .and_then(|dir| ws.row_of(dir))
                            .inspect(|_| glide.into_folder = true)
                    });
                let Some(idx) = target_idx.filter(|&i| i < rows.len()) else {
                    self.drop_glide = None;
                    return !self.shifts.is_empty();
                };
                let target_x = tree.x + 8.0;
                let target_y = tree.y + idx as f32 * row_height - scroll + 1.0;
                glide.dx = DragSpring::with_target(glide.from_card.x - target_x, 0.0);
                glide.dy = DragSpring::with_target(glide.from_card.y - target_y, 0.0);
                glide.initialized = true;
            }
            glide.dx.step(dt, animate);
            glide.dy.step(dt, animate);
            if !glide.animating() {
                self.drop_glide = None;
            }
        }

        self.drop_glide.is_some() || !self.shifts.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    fn step_active_drag(
        &mut self,
        _drag: &TreeDrag,
        ws: &Workspace,
        _tree: Rect,
        _scroll: f32,
        _row_height: f32,
        dt: f32,
        animate: bool,
    ) {
        // 拖起后原位置保留等高、同缩进、弱化显示的占位行，不隐藏原行也不推动邻行让位，
        // 避免拖回原位或快速反向时行序跳动；同目录排序由清晰的插入线标示落点。
        self.hidden_paths.clear();
        self.slot_x = None;
        self.slot_y = None;
        self.slot_w = None;
        self.slot_h = 0.0;

        for spring in self.shifts.values_mut() {
            spring.target = 0.0;
            spring.step(dt, animate);
        }
        self.shifts
            .retain(|path, spring| spring.moving() && ws.row_of(path).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEMP_SEQ: AtomicUsize = AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "plinth_tree_drag_fx_test_{}_{}",
                std::process::id(),
                id
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp_workspace(files: &[&str]) -> (TempDir, Workspace) {
        let dir = TempDir::new();
        for f in files {
            let p = dir.0.join(f);
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(p, "# note").unwrap();
        }
        let ws = Workspace::open(&dir.0).unwrap();
        (dir, ws)
    }

    #[test]
    fn active_drag_keeps_origin_placeholder_visible_without_shifting_neighbors() {
        let (_dir, ws) = temp_workspace(&["a.md", "b.md", "c.md", "d.md"]);
        let rows = ws.rows();
        let mut drag = TreeDrag::new(&ws, 0, (20.0, 20.0));
        drag.active = true;
        drag.reorder = Some(TreeReorder {
            parent_dir: ws.root.clone(),
            before: Some(rows[3].path.clone()),
            row_index: 2,
        });

        let mut fx = TreeDragFx::default();
        let tree = Rect::new(0.0, 40.0, 220.0, 400.0);
        for _ in 0..10 {
            fx.step_dt(Some(&drag), &ws, tree, 0.0, 28.0, 1.0 / 60.0, true);
        }

        assert!(!fx.row_hidden(&rows[0].path));
        assert_eq!(fx.row_shift(&rows[1].path), 0.0);
        assert_eq!(fx.row_shift(&rows[2].path), 0.0);
        assert_eq!(fx.slot_rect(), None);
    }

    #[test]
    fn card_y_stays_locked_to_pointer_on_fast_reverse_and_zone_switch() {
        let mut fx = TreeDragFx::default();
        let r1 = fx.step_card_rect(Rect::new(8.0, 100.0, 204.0, 26.0), true, true);
        assert_eq!(r1.y, 100.0);
        // Simulate dragging down fast, crossing out of sidebar zone, then reversing rapidly upward.
        let r2 = fx.step_card_rect(Rect::new(140.0, 220.0, 110.0, 28.0), false, true);
        assert_eq!(r2.y, 220.0);
        let r3 = fx.step_card_rect(Rect::new(8.0, 190.0, 204.0, 26.0), true, true);
        assert_eq!(r3.y, 190.0);
        let r4 = fx.step_card_rect(Rect::new(8.0, 104.0, 204.0, 26.0), true, true);
        assert_eq!(r4.y, 104.0);
    }

    #[test]
    fn drop_glide_converges_to_target_row() {
        let (_dir, ws) = temp_workspace(&["a.md", "b.md"]);
        let rows = ws.rows();
        let mut fx = TreeDragFx::default();
        let tree = Rect::new(0.0, 40.0, 220.0, 400.0);
        fx.start_drop_glide(
            rows[1].path.clone(),
            None,
            Some(Rect::new(8.0, 120.0, 204.0, 28.0)),
            true,
        );
        fx.step(None, Some(&ws), tree, 0.0, 28.0, true);
        let g = fx.drop_glide.as_ref().unwrap();
        assert!(g.initialized);
        // target_y for row 1 = 40 + 28 + 1 = 69 -> initial dy ~= 120 - 69 = 51
        assert!((g.dy.pos - 51.0).abs() < 15.0);
    }
}

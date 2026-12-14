//! 侧栏文件树拖拽期间的弹簧让位、等高占位灰槽、浮卡坐标平滑与松手归位滑行状态。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use plinth_editor::Workspace;
use plinth_render::Rect;
use web_time::Instant;

use super::tree_drag::{TreeDrag, TreeReorder};
use crate::app::animation::DragSpring;
use crate::app::animation::drag_spring::{DRAG_MAX_DT, step_slot_axis};
use crate::theme::TREE_INDENT;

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

    /// 推进浮卡矩形（切换区域时三轴弹簧平滑过渡；同区域跟手时 `y` 零延迟贴合指针）。
    pub(crate) fn step_card_rect(&mut self, target: Rect, in_sidebar: bool, animate: bool) -> Rect {
        let now = Instant::now();
        let dt = self
            .card_tick
            .map_or(1.0 / 60.0, |prev| now.duration_since(prev).as_secs_f32())
            .min(DRAG_MAX_DT);
        let zone_changed = self.prev_in_sidebar.is_some_and(|prev| prev != in_sidebar);
        self.prev_in_sidebar = Some(in_sidebar);
        step_slot_axis(&mut self.card_x, target.x, target.x, dt, animate);
        step_slot_axis(&mut self.card_w, target.w, target.w, dt, animate);
        if zone_changed || self.card_y.is_some_and(DragSpring::moving) {
            step_slot_axis(&mut self.card_y, target.y, target.y, dt, animate);
        } else {
            self.card_y = Some(DragSpring::new(target.y));
        }
        self.card_tick = Some(now);
        let rect = Rect::new(
            self.card_x.map_or(target.x, |s| s.pos),
            self.card_y.map_or(target.y, |s| s.pos),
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
        drag: &TreeDrag,
        ws: &Workspace,
        tree: Rect,
        scroll: f32,
        row_height: f32,
        dt: f32,
        animate: bool,
    ) {
        let rows = ws.rows();
        self.hidden_paths.clear();

        if let Some(reorder) = &drag.reorder {
            let drag_start = ws.row_of(&drag.from);
            let drag_end = drag_start.map(|s| rows[s].end);
            let single_row_drag = drag.paths.len() == 1
                && drag_start
                    .zip(drag_end)
                    .is_some_and(|(s, e)| e == s.saturating_add(1));
            let insert_row_idx = reorder_insert_row_index(ws, reorder).min(rows.len());

            let slot_idx = if single_row_drag {
                let ds = drag_start.expect("single_row_drag implies drag_start");
                self.hidden_paths.insert(rows[ds].path.clone());
                for (i, entry) in rows.iter().enumerate() {
                    if i == ds {
                        continue;
                    }
                    let target_dy = if insert_row_idx > ds + 1 && i > ds && i < insert_row_idx {
                        -row_height
                    } else if insert_row_idx < ds && i >= insert_row_idx && i < ds {
                        row_height
                    } else {
                        0.0
                    };
                    let spring = self
                        .shifts
                        .entry(entry.path.clone())
                        .or_insert_with(|| DragSpring::new(0.0));
                    spring.target = target_dy;
                }
                if insert_row_idx > ds + 1 {
                    insert_row_idx - 1
                } else {
                    insert_row_idx
                }
            } else {
                for (i, entry) in rows.iter().enumerate() {
                    let target_dy = if i >= insert_row_idx { row_height } else { 0.0 };
                    let spring = self
                        .shifts
                        .entry(entry.path.clone())
                        .or_insert_with(|| DragSpring::new(0.0));
                    spring.target = target_dy;
                }
                insert_row_idx
            };

            let depth = if reorder.parent_dir == ws.root {
                0
            } else {
                ws.row_of(&reorder.parent_dir)
                    .map_or(0, |d| rows[d].depth + 1)
            };
            let indent_hint = (depth as f32 * TREE_INDENT).min(tree.w * 0.35);
            let target_slot_x = tree.x + 8.0 + indent_hint;
            let target_slot_w = (tree.right() - 8.0 - target_slot_x).max(24.0);
            let target_slot_y = tree.y + slot_idx as f32 * row_height - scroll + 1.0;
            let initial_x = drag
                .start_row
                .map_or(target_slot_x, |r| r.x + 8.0 + indent_hint);
            let initial_y = drag_start.map_or(target_slot_y, |ds| {
                tree.y + ds as f32 * row_height - scroll + 1.0
            });
            let initial_w = (tree.right() - 8.0 - initial_x).max(24.0);

            self.slot_h = (row_height - 2.0).max(16.0);
            step_slot_axis(&mut self.slot_x, initial_x, target_slot_x, dt, animate);
            step_slot_axis(&mut self.slot_y, initial_y, target_slot_y, dt, animate);
            step_slot_axis(&mut self.slot_w, initial_w, target_slot_w, dt, animate);
        } else {
            // 移入文件夹、拖往编辑区或终端：邻居全部收回原位；单行拖动时原行仍保持「被拿起」，
            // 在原位留下灰槽，避免原行在悬停目标切换时忽隐忽现。
            for entry in rows {
                if let Some(spring) = self.shifts.get_mut(&entry.path) {
                    spring.target = 0.0;
                }
            }
            let drag_start = ws.row_of(&drag.from);
            let single_row_drag = drag.paths.len() == 1
                && drag_start.is_some_and(|s| rows[s].end == s.saturating_add(1));
            if let Some(ds) = drag_start.filter(|_| single_row_drag) {
                self.hidden_paths.insert(rows[ds].path.clone());
                let x = tree.x + 8.0;
                let y = tree.y + ds as f32 * row_height - scroll + 1.0;
                let w = (tree.w - 16.0).max(24.0);
                self.slot_h = (row_height - 2.0).max(16.0);
                step_slot_axis(&mut self.slot_x, x, x, dt, animate);
                step_slot_axis(&mut self.slot_y, y, y, dt, animate);
                step_slot_axis(&mut self.slot_w, w, w, dt, animate);
            } else {
                self.slot_x = None;
                self.slot_y = None;
                self.slot_w = None;
                self.slot_h = 0.0;
            }
        }

        self.shifts.retain(|path, spring| {
            !self.hidden_paths.contains(path)
                && (spring.target.abs() > 0.1 || spring.moving())
                && ws.row_of(path).is_some()
        });
        for spring in self.shifts.values_mut() {
            spring.step(dt, animate);
        }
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
    fn single_row_reorder_parts_neighbors_and_opens_slot() {
        let (_dir, ws) = temp_workspace(&["a.md", "b.md", "c.md", "d.md"]);
        let rows = ws.rows();
        let mut drag = TreeDrag::new(&ws, 0, (20.0, 20.0));
        drag.active = true;
        // Move a.md (row 0) down before d.md (row 3) -> settles at slot index 2.
        drag.reorder = Some(TreeReorder {
            parent_dir: ws.root.clone(),
            before: Some(rows[3].path.clone()),
            row_index: 2,
        });

        let mut fx = TreeDragFx::default();
        let tree = Rect::new(0.0, 40.0, 220.0, 400.0);
        for _ in 0..35 {
            fx.step_dt(Some(&drag), &ws, tree, 0.0, 28.0, 1.0 / 60.0, true);
        }

        assert!(fx.row_hidden(&rows[0].path));
        assert!((fx.row_shift(&rows[1].path) + 28.0).abs() < 0.5);
        assert!((fx.row_shift(&rows[2].path) + 28.0).abs() < 0.5);
        assert!((fx.row_shift(&rows[3].path) - 0.0).abs() < 0.5);
        let slot = fx.slot_rect().unwrap();
        assert!((slot.y - (40.0 + 2.0 * 28.0 + 1.0)).abs() < 0.5);
    }

    #[test]
    fn expanded_folder_drag_opens_single_slot_without_collapsing_children() {
        let (_dir, mut ws) = temp_workspace(&["folder/a.md", "folder/b.md", "tail.md"]);
        ws.expand_all();
        let rows = ws.rows();
        let mut drag = TreeDrag::new(&ws, 0, (20.0, 45.0));
        drag.active = true;
        // Move expanded `folder` after `tail.md`.
        drag.reorder = Some(TreeReorder {
            parent_dir: ws.root.clone(),
            before: None,
            row_index: rows.len() - 1,
        });
        let mut fx = TreeDragFx::default();
        let tree = Rect::new(0.0, 40.0, 220.0, 400.0);
        fx.step_dt(Some(&drag), &ws, tree, 0.0, 28.0, 1.0 / 60.0, false);
        assert!(!fx.row_hidden(&rows[0].path));
        assert!(fx.slot_rect().is_some());
    }

    #[test]
    fn hover_folder_middle_returns_slot_to_origin_and_resets_shifts() {
        let (_dir, ws) = temp_workspace(&["folder/sub.md", "a.md", "b.md"]);
        let rows = ws.rows();
        let mut drag = TreeDrag::new(&ws, 1, (20.0, 50.0));
        drag.active = true;
        drag.reorder = Some(TreeReorder {
            parent_dir: ws.root.clone(),
            before: None,
            row_index: 2,
        });
        let mut fx = TreeDragFx::default();
        let tree = Rect::new(0.0, 40.0, 220.0, 400.0);
        fx.step(Some(&drag), Some(&ws), tree, 0.0, 28.0, false);
        assert!(fx.slot_rect().is_some());

        // Drop-into-folder (`reorder = None`): neighbors settle back, origin stays lifted with its slot.
        drag.reorder = None;
        drag.target = Some(rows[0].path.clone());
        fx.step(Some(&drag), Some(&ws), tree, 0.0, 28.0, false);
        let slot = fx.slot_rect().unwrap();
        assert!((slot.y - (40.0 + 28.0 + 1.0)).abs() < 0.5);
        assert!(fx.row_hidden(&rows[1].path));
        assert_eq!(fx.row_shift(&rows[2].path), 0.0);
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

//! 在文件树中拖动文件或目录，移入其他目录（按着 `⌥` 松开时复制）；拖出窗口时交给系统的拖放，
//! 放进其他程序时复制。
//!
//! 从系统文件管理器等来源拖入窗口的文件和目录见 `file_drop.rs`。

use std::path::PathBuf;
use web_time::{Duration, Instant};

use plinth_editor::{EntryKind, Workspace};
use plinth_i18n::t;

use super::file_drop::{DropForbidden, protected_dir_name};
use super::*;

/// 判定为拖动的鼠标移动距离（逻辑像素，经验值）：按下后移动不足此距离时，松开按单击处理。
const DRAG_THRESHOLD: f32 = 4.0;

/// 拖动时停在收起的目录上多久之后自动展开该目录（对齐 Quiet MD `DWELL = 0.45s`）。
const EXPAND_DELAY: Duration = Duration::from_millis(450);

/// 触发自动滚动的区域高度（逻辑像素）：鼠标距文件树上下边缘不足此距离时开始滚动。
///
/// 鼠标贴着文件树上下边缘时每帧的滚动量（逻辑像素，经验值）。
///
/// 滚动量随鼠标向 边缘区域内侧移动而线性减小，到区域内侧边界时为 0。
const EDGE_SPEED: f32 = 12.0;

/// 文件树同目录排序或跨目录插缝的目标描述。
#[derive(Debug, Clone, PartialEq)]
pub struct TreeReorder {
    /// 目标同级所在的父目录。
    pub parent_dir: PathBuf,
    /// 插入到该同级路径之前；为 `None` 时放在该目录末尾。
    pub before: Option<PathBuf>,
    /// 当前指针命中的树行索引。
    pub row_index: usize,
}

#[derive(Default)]
struct TreeDragAim {
    target: Option<PathBuf>,
    reorder: Option<TreeReorder>,
    on_origin: bool,
    forbidden: Option<DropForbidden>,
}

/// 移动确认框被用户取消时需要还原的侧栏状态（临时展开的目录、原选中项与滚动位置）。
#[derive(Debug, Clone, Default)]
pub(crate) struct MoveCancelRestore {
    pub(in crate::app) temp_expanded: Vec<PathBuf>,
    pub(in crate::app) saved_selection: Vec<PathBuf>,
    pub(in crate::app) saved_scroll: Option<f32>,
}

/// 文件树中被按住的项。
pub struct TreeDrag {
    /// 被按住的项的路径。
    pub from: PathBuf,
    /// 被按住的项是文件还是目录。
    pub kind: EntryKind,
    /// 被按住的项的显示名。
    pub name: String,
    /// 拖动时一起移动的各项：按在多选的一行上时是选中的各项（去掉上级目录也选中了的），
    /// 否则只有 `from`。
    pub paths: Vec<PathBuf>,
    /// 按下点的窗口坐标（逻辑像素）。
    pub origin: (f32, f32),
    /// 按下时所在树行初始矩形。
    pub start_row: Option<Rect>,
    pub grab_y: f32,
    /// 是否已形成拖动：鼠标移动超过 `DRAG_THRESHOLD` 之后才是拖动，之前松开按单击处理。
    pub active: bool,
    /// 按在固定于顶部的目录上时，该目录的层级（从 0 起）。
    pub(in crate::app) sticky: Option<usize>,
    /// 按下的是双击：松开时在普通标签中打开文件。
    pub(in crate::app) keep: bool,
    /// 此刻松开会放入的目录。
    ///
    /// 放置没有效果时为 `None`：目标在某个被拖项自身或其子目录内、被拖项都已在目标目录中，
    /// 或鼠标在文件树之外。
    pub target: Option<PathBuf>,
    /// 同目录排序或跨目录插缝目标。
    pub reorder: Option<TreeReorder>,
    /// 拖到编辑区上时的落点（替换当前笔记或按四条边拆分窗格）。
    pub editor_drop: Option<(crate::app::workspace::file_drop::PaneDrop, Rect)>,
    /// 指针正悬停在被拖项自身的原位占位行上：此时松手一律取消，不触发排序、移动或复制。
    pub on_origin: bool,
    /// 当前目标无效时的禁放原因（例如自身子目录或 `.plinth`/`.git` 受保护目录）。
    pub forbidden: Option<DropForbidden>,
    /// 按下时保存的原选中路径，取消拖动时恢复。
    pub(in crate::app) saved_selection: Vec<PathBuf>,
    /// 按下时保存的树滚动位置，取消拖动时恢复。
    pub(in crate::app) saved_scroll: f32,
    /// 拖动停留 450ms 期间临时展开的目录，取消拖动时按逆序收起。
    pub(in crate::app) temp_expanded: Vec<PathBuf>,
    /// 鼠标停留的收起目录，以及开始停留的时刻。
    resting: Option<(PathBuf, Instant)>,
}

impl TreeDrag {
    /// 创建对 `ws` 第 `index` 行的按住状态，`origin` 为按下点的窗口坐标（逻辑像素）。
    pub(in crate::app) fn new(ws: &Workspace, index: usize, origin: (f32, f32)) -> Self {
        let entry = &ws.rows()[index];
        let from = entry.path.clone();
        // 拖动合并显示的一行时，移动的是选中的那一级目录。
        let segment = ws.segment().filter(|_| ws.selected == Some(index));
        let dragged = segment.unwrap_or(&from);
        let name = plinth_editor::segment_name(dragged).into_owned();
        let paths = if ws.multi_selected() && ws.is_selected(index) {
            ws.selection_roots()
        } else {
            vec![dragged.to_path_buf()]
        };
        TreeDrag {
            from,
            kind: entry.kind,
            name,
            paths,
            origin,
            start_row: None,
            grab_y: 16.0,
            active: false,
            sticky: None,
            keep: false,
            target: None,
            reorder: None,
            editor_drop: None,
            on_origin: false,
            forbidden: None,
            saved_selection: Vec::new(),
            saved_scroll: 0.0,
            temp_expanded: Vec::new(),
            resting: None,
        }
    }

    pub(in crate::app) fn arm_row(&mut self, row: Rect, y: f32) {
        self.start_row = Some(row);
        self.grab_y = (y - row.y).clamp(0.0, row.h.max(1.0));
    }
}

impl App {
    /// 返回正在拖动的文件树项；没有按住，或尚未形成拖动时返回 `None`。
    pub(crate) fn tree_dragging(&self) -> Option<&TreeDrag> {
        self.panels.tree.drag.as_ref().filter(|d| d.active)
    }

    /// 是否按住了文件树中的一个文件、尚未形成拖动：此时松开就会打开该文件。
    pub(crate) fn tree_open_pending(&self) -> bool {
        self.panels
            .tree
            .drag
            .as_ref()
            .is_some_and(|d| !d.active && d.kind == EntryKind::File)
    }

    /// 处理按住文件树项时的鼠标移动，(`x`, `y`) 为鼠标的窗口坐标（逻辑像素）。
    ///
    /// 移动距离超过 [`DRAG_THRESHOLD`] 后形成拖动，之后随鼠标位置重新计算放置目标或同目录排序槽位；
    /// 拖出窗口时交给系统的拖放（见 [`Self::drag_out`]）。
    pub(in crate::app) fn drag_tree_item(&mut self, x: f32, y: f32) {
        let Some(drag) = &mut self.panels.tree.drag else {
            return;
        };
        if !drag.active {
            let (ox, oy) = drag.origin;
            if (x - ox).hypot(y - oy) < DRAG_THRESHOLD {
                return;
            }
            drag.active = true;
        }

        let paths = drag.paths.clone();
        if !self.layout.window.contains(x, y) && self.drag_out(&paths) {
            return;
        }

        if !self.layout.tree.contains(x, y)
            && !self.in_tree_overflow(x, y)
            && !self.layout.terminal.contains(x, y)
            && !self.window.standalone_doc
            && !paths.is_empty()
            && paths.iter().all(|p| !self.is_folder(p))
            && let Some((pane, raw_edge)) = self.pane_drop_at((x, y))
        {
            let edge = if self.editor.tabs().is_empty() && !self.editor.panes.is_split() {
                None
            } else {
                raw_edge
            };
            if let Some(area) = self.drop_area(pane.id, edge)
                && let Some(drag) = &mut self.panels.tree.drag
            {
                drag.target = None;
                drag.reorder = None;
                drag.on_origin = false;
                drag.forbidden = None;
                drag.resting = None;
                drag.editor_drop = Some((
                    crate::app::workspace::file_drop::PaneDrop {
                        pane: pane.id,
                        edge,
                    },
                    area,
                ));
                self.request_redraw();
                return;
            }
        }

        let aim = self.tree_drag_aim(&paths, x, y, self.pointer.modifiers.alt_key());
        // 只有鼠标所在行是收起的目录、且该目录正是当前放置目标时才计时；停留的目录改变时重新计时。
        let collapsed = self
            .tree_row_at(y)
            .and_then(|i| self.editor.workspace.as_ref()?.rows().get(i))
            .filter(|e| e.kind == EntryKind::Dir && !e.expanded)
            .map(|e| e.path.clone())
            .filter(|path| aim.target.as_ref() == Some(path));

        let Some(drag) = &mut self.panels.tree.drag else {
            return;
        };
        drag.editor_drop = None;
        drag.target = aim.target;
        drag.reorder = aim.reorder;
        drag.on_origin = aim.on_origin;
        drag.forbidden = aim.forbidden;
        if collapsed.as_ref() != drag.resting.as_ref().map(|(path, _)| path) {
            drag.resting = collapsed.map(|path| (path, Instant::now()));
        }
        self.request_redraw();
    }

    fn tree_drag_aim(&self, paths: &[PathBuf], x: f32, y: f32, copy: bool) -> TreeDragAim {
        let ws = match self.editor.workspace.as_ref() {
            Some(ws) => ws,
            None => return TreeDragAim::default(),
        };
        if !self.layout.tree.contains(x, y) && !self.in_tree_overflow(x, y) {
            return TreeDragAim::default();
        }

        let rows = ws.rows();
        if let Some(index) = self.tree_row_at(y) {
            let entry = &rows[index];
            // 拖回自身原位占位行：一律视为取消，即使按住复制修饰键也不触发复制或排序。
            if paths.iter().any(|p| entry.path == *p) {
                return TreeDragAim {
                    on_origin: true,
                    ..Default::default()
                };
            }
            // 拖入自身子目录：明确标记禁放。
            if paths
                .iter()
                .any(|p| entry.path.starts_with(p) && entry.path != *p)
            {
                return TreeDragAim {
                    forbidden: Some(DropForbidden::IntoSelfOrDescendant),
                    ..Default::default()
                };
            }
        }

        let can_reorder = self.notebook_sidebar()
            && paths.len() == 1
            && !copy
            && ws.extra_folders().is_empty()
            && self.tree_sticky_at(y).is_none();

        if !can_reorder {
            return self.drop_target_aim(paths, x, y, copy);
        }

        let Some(index) = self.tree_row_at(y) else {
            // 文件树下方空白处：跨目录时移到根目录，已在根目录时排到末尾（若已在末尾则无操作）。
            let dragged = &paths[0];
            let in_root = dragged.parent() == Some(ws.root.as_path());
            if !in_root {
                return TreeDragAim {
                    target: Some(ws.root.clone()),
                    ..Default::default()
                };
            }
            let last_root = rows
                .iter()
                .rev()
                .find(|e| e.path.parent() == Some(ws.root.as_path()))
                .map(|e| &e.path);
            if last_root == Some(dragged) {
                return TreeDragAim::default();
            }
            return TreeDragAim {
                reorder: Some(TreeReorder {
                    parent_dir: ws.root.clone(),
                    before: None,
                    row_index: rows.len(),
                }),
                ..Default::default()
            };
        };

        let entry = &rows[index];
        let dragged = &paths[0];
        if !entry.chain().is_empty() {
            return self.drop_target_aim(paths, x, y, copy);
        }

        let row_rect = self.tree_row_geometry(index).0;
        let frac = ((y - row_rect.y) / row_rect.h.max(1.0)).clamp(0.0, 1.0);

        // 目录行中部 50%：直接放入该目录。
        if entry.kind == EntryKind::Dir && (0.25..=0.75).contains(&frac) {
            if let Some(name) = protected_dir_name(&entry.path, &ws.root) {
                return TreeDragAim {
                    forbidden: Some(DropForbidden::ProtectedDir(name.to_owned())),
                    ..Default::default()
                };
            }
            let target = if dragged.parent() == Some(entry.path.as_path()) {
                None
            } else {
                Some(entry.path.clone())
            };
            return TreeDragAim {
                target,
                ..Default::default()
            };
        }

        // 计算插缝对应的父目录与同级位置。
        let (parent_dir, before) = if entry.kind == EntryKind::Dir && entry.expanded && frac > 0.75
        {
            let first_child = rows.get(index + 1).and_then(|next| {
                (next.path.parent() == Some(entry.path.as_path())).then(|| next.path.clone())
            });
            (entry.path.clone(), first_child)
        } else {
            let Some(parent_dir) = entry.path.parent().map(Path::to_path_buf) else {
                return TreeDragAim::default();
            };
            let siblings: Vec<&PathBuf> = rows
                .iter()
                .filter(|e| e.path.parent() == Some(parent_dir.as_path()))
                .map(|e| &e.path)
                .collect();
            let pos = siblings.iter().position(|p| **p == entry.path);
            let before = match pos {
                Some(p) => {
                    let threshold = if entry.kind == EntryKind::Dir {
                        0.25
                    } else {
                        0.5
                    };
                    if frac < threshold {
                        Some(siblings[p].clone())
                    } else {
                        siblings.get(p + 1).map(|p| (*p).clone())
                    }
                }
                None => None,
            };
            (parent_dir, before)
        };

        if let Some(name) = protected_dir_name(&parent_dir, &ws.root) {
            return TreeDragAim {
                forbidden: Some(DropForbidden::ProtectedDir(name.to_owned())),
                ..Default::default()
            };
        }
        if parent_dir.starts_with(dragged) {
            return TreeDragAim {
                forbidden: Some(DropForbidden::IntoSelfOrDescendant),
                ..Default::default()
            };
        }

        if dragged.parent() != Some(parent_dir.as_path()) {
            // 跨目录落点：直接标为移入目标父目录，高亮与松手行为一致。
            return TreeDragAim {
                target: Some(parent_dir),
                ..Default::default()
            };
        }

        let siblings: Vec<&PathBuf> = rows
            .iter()
            .filter(|e| e.path.parent() == Some(parent_dir.as_path()))
            .map(|e| &e.path)
            .collect();
        let drag_pos = siblings.iter().position(|p| **p == *dragged);
        let next_after = drag_pos.and_then(|i| siblings.get(i + 1).copied());
        let no_op = before.as_ref() == Some(dragged)
            || (drag_pos.is_some() && before.as_ref() == next_after);
        if no_op {
            return TreeDragAim::default();
        }
        TreeDragAim {
            reorder: Some(TreeReorder {
                parent_dir,
                before,
                row_index: index,
            }),
            ..Default::default()
        }
    }

    /// 处理鼠标松开。
    ///
    /// 未形成拖动时按单击处理：只选中这一行，文件打开，目录展开或收起。
    /// 已形成拖动时优先处理同目录手动排序，或跨目录移入目标目录。
    pub(in crate::app) fn release_tree_item(&mut self) {
        let Some(drag) = self.panels.tree.drag.take() else {
            return;
        };

        if !drag.active {
            self.panels.tree.drag_fx.clear_active();
            if let Some(ws) = &mut self.editor.workspace
                && ws.multi_selected()
            {
                let index = ws.rows().iter().position(|e| e.path == drag.from);
                ws.select(index);
            }
            if let Some(level) = drag.sticky
                && let Some(ws) = &self.editor.workspace
                && let Some(index) = ws.rows().iter().position(|e| e.path == drag.from)
            {
                self.settle_sticky(index, level);
            }
            self.open_tree_entry(&drag.from, drag.keep);
            return;
        }

        let from_card = self.panels.tree.drag_fx.last_card_rect;
        let animate = self.motion_on(plinth_config::Motion::Reorder);
        let in_sidebar = self
            .layout
            .sidebar
            .contains(self.pointer.mouse.0, self.pointer.mouse.1)
            || drag.reorder.is_some()
            || drag.target.is_some();

        if drag.on_origin {
            self.restore_cancelled_drag(drag, from_card, animate && in_sidebar);
            return;
        }
        if let Some(reason) = drag.forbidden.clone() {
            self.flash(reason.message());
            self.restore_cancelled_drag(drag, from_card, animate && in_sidebar);
            return;
        }

        if self
            .layout
            .terminal
            .contains(self.pointer.mouse.0, self.pointer.mouse.1)
        {
            self.restore_temp_expanded(&drag.temp_expanded);
            self.panels.tree.drag_fx.clear_active();
            // 拖进终端：插入路径，不移动文件。
            if self.terminal_takes_drop(self.pointer.mouse.0, self.pointer.mouse.1) {
                for path in &drag.paths {
                    self.drop_path_on_terminal(path);
                }
            }
        } else if let Some((drop, _)) = drag.editor_drop {
            self.restore_temp_expanded(&drag.temp_expanded);
            self.panels.tree.drag_fx.clear_active();
            let files: Vec<PathBuf> = drag
                .paths
                .into_iter()
                .filter(|p| !self.is_folder(p))
                .collect();
            if let Some(edge) = drop.edge {
                self.panes.dropped_into = None;
                for path in &files {
                    self.open_dropped_in_split(path, drop.pane, edge);
                }
                self.panes.dropped_into = None;
            } else {
                self.focus_pane(drop.pane);
                for (i, path) in files.iter().enumerate() {
                    self.open_file_with(path, false, i > 0);
                }
            }
        } else if self.pointer.modifiers.alt_key() {
            // 按着 `⌥` 松开：复制。松开前才按下 `⌥` 时放置目标没有按复制计算过，这里重新计算。
            let (x, y) = self.pointer.mouse;
            let aim = self.tree_drag_aim(&drag.paths, x, y, true);
            if aim.on_origin {
                self.restore_cancelled_drag(drag, from_card, animate && in_sidebar);
                return;
            }
            if let Some(reason) = aim.forbidden {
                self.flash(reason.message());
                self.restore_cancelled_drag(drag, from_card, animate && in_sidebar);
                return;
            }
            if let Some(dir) = aim.target {
                let copy_path = drag.from.file_name().map(|n| dir.join(n));
                self.copy_entries_into(drag.paths, dir.clone());
                self.panels.tree.drag_fx.start_drop_glide(
                    copy_path.unwrap_or_else(|| drag.from.clone()),
                    Some(dir),
                    from_card,
                    animate && in_sidebar,
                );
            } else {
                self.restore_cancelled_drag(drag, from_card, animate && in_sidebar);
                return;
            }
        } else if let Some(reorder) = drag.reorder.as_ref().filter(|_| drag.target.is_none()) {
            // Same-directory manual reorder.
            self.commit_tree_manual_reorder(&drag, reorder);
            self.panels.tree.drag_fx.start_drop_glide(
                drag.from,
                None,
                from_card,
                animate && in_sidebar,
            );
            self.refresh_pointer_hover();
            self.request_redraw();
            return;
        } else if let Some(dir) = drag.target {
            let immediate_move =
                self.config.confirm_drag_and_drop == Some(false) || self.window.handle.is_none();
            let dest_path = drag.from.file_name().map(|n| dir.join(n));
            let restore = MoveCancelRestore {
                temp_expanded: drag.temp_expanded,
                saved_selection: drag.saved_selection,
                saved_scroll: Some(drag.saved_scroll),
            };
            self.ask_move_with_restore(drag.paths, dir.clone(), restore);
            let (glide_path, fallback) = if immediate_move {
                (dest_path.unwrap_or_else(|| drag.from.clone()), Some(dir))
            } else {
                (drag.from, Some(dir))
            };
            self.panels.tree.drag_fx.start_drop_glide(
                glide_path,
                fallback,
                from_card,
                animate && in_sidebar,
            );
        } else {
            self.restore_cancelled_drag(drag, from_card, animate && in_sidebar);
            return;
        }
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    fn commit_tree_manual_reorder(&mut self, drag: &TreeDrag, reorder: &TreeReorder) -> bool {
        let Some(ws) = &self.editor.workspace else {
            return false;
        };
        let drag_name = drag
            .from
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_owned);
        let Some(drag_name) = drag_name else {
            return false;
        };
        let rows = ws.rows();
        let siblings: Vec<PathBuf> = rows
            .iter()
            .filter(|e| e.path.parent() == Some(reorder.parent_dir.as_path()))
            .map(|e| e.path.clone())
            .collect();
        let current_names: Vec<String> = siblings
            .iter()
            .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_owned))
            .collect();
        if !current_names.contains(&drag_name) {
            return false;
        }
        let mut next_names: Vec<String> = current_names
            .iter()
            .filter(|n| **n != drag_name)
            .cloned()
            .collect();
        let insert_idx = reorder
            .before
            .as_ref()
            .and_then(|b| b.file_name().and_then(|n| n.to_str()))
            .and_then(|name| next_names.iter().position(|n| n == name))
            .unwrap_or(next_names.len());
        next_names.insert(insert_idx, drag_name);
        if next_names == current_names {
            return false;
        }

        self.apply_manual_reorder(&reorder.parent_dir, next_names);
        true
    }

    /// 把拖出窗口的 `paths` 交给系统的拖放，交出后结束窗口内的拖动；返回是否已交出。
    ///
    /// 系统只提供复制，拖回 Plinth 的窗口时不放下。Linux 上不交出。
    fn drag_out(&mut self, paths: &[PathBuf]) -> bool {
        if !self.start_drag_out(paths) {
            return false;
        }
        self.cancel_tree_drag();
        true
    }

    /// 测试中代替系统的拖放，记录拖出的各项。
    #[cfg(test)]
    fn start_drag_out(&mut self, paths: &[PathBuf]) -> bool {
        self.panels.tree.dragged_out = paths.to_vec();
        true
    }

    /// 把 `paths` 交给系统的拖放，返回系统是否开始拖放。
    #[cfg(not(test))]
    fn start_drag_out(&mut self, paths: &[PathBuf]) -> bool {
        #[cfg(target_os = "macos")]
        let start = crate::macos::drag_files;
        #[cfg(windows)]
        let start = crate::windows::drag_files;
        #[cfg(not(any(target_os = "macos", windows)))]
        let start = |_: &winit::window::Window, _: &[PathBuf]| false;
        self.window.handle.as_ref().is_some_and(|w| start(w, paths))
    }

    /// 按逆序收起拖动悬停期间临时展开的目录，返回是否实际收起了至少一个目录。
    pub(in crate::app) fn restore_temp_expanded(&mut self, dirs: &[PathBuf]) -> bool {
        if dirs.is_empty() {
            return false;
        }
        let Some(ws) = self.editor.workspace.as_mut() else {
            return false;
        };
        let mut collapsed = false;
        for dir in dirs.iter().rev() {
            if let Some(index) = ws.row_of(dir)
                && ws.rows()[index].kind == EntryKind::Dir
                && ws.rows()[index].expanded
            {
                ws.toggle(index);
                collapsed = true;
            }
        }
        if collapsed {
            self.panels.tree.motion = None;
        }
        collapsed
    }

    fn restore_cancelled_drag(&mut self, drag: TreeDrag, from_card: Option<Rect>, animate: bool) {
        let collapsed = self.restore_temp_expanded(&drag.temp_expanded);
        if !drag.saved_selection.is_empty()
            && let Some(ws) = self.editor.workspace.as_mut()
        {
            ws.select_paths(&drag.saved_selection);
        }
        let scroll_changed = (self.panels.tree.scroll - drag.saved_scroll).abs() > 0.5;
        self.panels.tree.scroll = drag.saved_scroll;
        if collapsed || scroll_changed {
            self.relayout();
        }
        self.panels
            .tree
            .drag_fx
            .start_drop_glide(drag.from, None, from_card, animate);
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    /// 取消拖动（按下 Esc、拖回原位或窗口失去焦点），不移动任何文件，并恢复原选中、滚动与临时展开的目录。
    pub(in crate::app) fn cancel_tree_drag(&mut self) {
        let from_card = self.panels.tree.drag_fx.last_card_rect;
        let animate = self.motion_on(plinth_config::Motion::Reorder);
        if let Some(drag) = self.panels.tree.drag.take() {
            if drag.active {
                self.restore_cancelled_drag(drag, from_card, animate);
            } else {
                self.panels.tree.drag_fx.clear_active();
            }
        }
    }

    /// 处理对 `path` 的单击：文件在编辑区打开，焦点保留在文件树，便于用方向键继续浏览；
    /// 目录展开或收起。
    ///
    /// 启用预览标签时文件在预览标签中打开（见 [`App::preview_path`]），`keep`（双击）时在普通
    /// 标签中打开。
    fn open_tree_entry(&mut self, path: &Path, keep: bool) {
        let Some(ws) = &self.editor.workspace else {
            return;
        };
        let Some(index) = ws.rows().iter().position(|e| e.path == path) else {
            return;
        };

        if ws.rows()[index].kind == EntryKind::Dir {
            // 按着 `⌥` 单击：递归展开或收起。
            if self.pointer.modifiers.alt_key() {
                self.toggle_dir_recursively(index);
            } else {
                self.set_dir_expanded(index, None);
            }
        } else {
            let already_active = self.notebook_sidebar()
                && self.editor.active().and_then(|d| d.path.as_deref()) == Some(path);
            if keep || !self.preview_on_click() {
                if keep && self.writing_workspace() {
                    self.link
                        .shared
                        .request(crate::plinth::Request::OpenStandaloneFile(
                            path.to_path_buf(),
                        ));
                } else {
                    self.open_path(path);
                }
            } else {
                self.preview_path(path);
            }
            // 鼠标直接点选文件时让高亮落在目标行，避免扫过中间的文件。
            if self.notebook_sidebar() && !already_active {
                self.motion.sidebar_pill.get_mut().reset();
            }
            self.focus = if self.notebook_sidebar() && (!already_active || keep) {
                Focus::Editor
            } else {
                Focus::Tree
            };
        }
    }

    /// 处理拖动中与时间相关的操作，返回下一次需要唤醒的时刻。
    ///
    /// - 鼠标在收起的目录上停留满 [`EXPAND_DELAY`] 后，展开该目录。
    /// - 鼠标靠近文件树上下边缘时，自动滚动文件树。
    ///
    /// 没有形成拖动，或无需再次唤醒时返回 `None`。
    pub(in crate::app) fn tree_drag_tick(&mut self, now: Instant) -> Option<Instant> {
        let resting = self.tree_dragging()?.resting.clone();
        let mut wake = None;

        if let Some((dir, since)) = resting {
            let due = since + EXPAND_DELAY;
            if now < due {
                wake = Some(due);
            } else {
                let index = self
                    .editor
                    .workspace
                    .as_ref()
                    .and_then(|ws| ws.rows().iter().position(|e| e.path == dir));
                let mut expanded_now = false;
                if let Some(index) = index {
                    let was_collapsed = self
                        .editor
                        .workspace
                        .as_ref()
                        .and_then(|ws| ws.rows().get(index))
                        .is_some_and(|e| e.kind == EntryKind::Dir && !e.expanded);
                    if was_collapsed {
                        self.set_dir_expanded(index, Some(true));
                        expanded_now = true;
                    }
                }
                if let Some(drag) = &mut self.panels.tree.drag {
                    drag.resting = None;
                    if expanded_now && !drag.temp_expanded.contains(&dir) {
                        drag.temp_expanded.push(dir);
                    }
                }
                if expanded_now {
                    let (x, y) = self.pointer.mouse;
                    self.drag_tree_item(x, y);
                }
            }
        }

        let (x, y) = self.pointer.mouse;
        let tree = self.layout.tree;
        let row_height = self.tree_row_height();
        let push = if !tree.contains(x, y) {
            0.0
        } else if y < tree.y + row_height {
            y - (tree.y + row_height)
        } else if y > tree.bottom() - row_height {
            y - (tree.bottom() - row_height)
        } else {
            0.0
        };
        let scroll = self
            .tree_rows()
            .view
            .metrics()
            .scroll_by(push / row_height * EDGE_SPEED);
        if scroll != self.panels.tree.scroll {
            self.panels.tree.scroll = scroll;
            // 文件树滚动后，鼠标下方的行改变，需要重新计算放置目标。
            self.drag_tree_item(x, y);
            let next = now + self.frame.frame_interval;
            wake = Some(wake.map_or(next, |w: Instant| w.min(next)));
        }

        wake
    }

    /// 返回在 (`x`, `y`) 处放下时的目标目录；鼠标在文件树之外时返回 `None`。
    ///
    /// - 鼠标在目录行上：该目录。
    /// - 鼠标在文件行上：该文件所在的目录。
    /// - 鼠标在文件树的空白处：根目录。
    pub(super) fn tree_dir_at(&self, x: f32, y: f32) -> Option<PathBuf> {
        let ws = self.editor.workspace.as_ref()?;
        if !self.layout.tree.contains(x, y) && !self.in_tree_overflow(x, y) {
            return None;
        }

        let Some(index) = self.tree_row_at(y) else {
            return Some(ws.root.clone());
        };
        let entry = &ws.rows()[index];
        Some(match entry.kind {
            // 合并显示的一行放进鼠标所在的那一级目录，其余位置放进这一行本身。
            EntryKind::Dir => self
                .tree_segment_at(index, x)
                .unwrap_or_else(|| entry.path.clone()),
            EntryKind::File => entry.path.parent()?.to_path_buf(),
        })
    }

    /// 计算非排序模式（复制、多选、合并路径、非笔记侧栏）下的目标目录与禁放状态。
    fn drop_target_aim(&self, paths: &[PathBuf], x: f32, y: f32, copy: bool) -> TreeDragAim {
        let Some(ws) = self.editor.workspace.as_ref() else {
            return TreeDragAim::default();
        };
        let Some(dir) = self.tree_dir_at(x, y) else {
            return TreeDragAim::default();
        };
        if let Some(name) = protected_dir_name(&dir, &ws.root) {
            return TreeDragAim {
                forbidden: Some(DropForbidden::ProtectedDir(name.to_owned())),
                ..Default::default()
            };
        }
        if paths.iter().any(|from| dir.starts_with(from)) {
            return TreeDragAim {
                forbidden: Some(DropForbidden::IntoSelfOrDescendant),
                ..Default::default()
            };
        }
        let stays = paths
            .iter()
            .all(|from| from.parent() == Some(dir.as_path()));
        if !copy && stays {
            return TreeDragAim::default();
        }
        TreeDragAim {
            target: Some(dir),
            ..Default::default()
        }
    }

    /// 在后台把 `paths` 中的各项复制进目录 `dir`，完成后选中各个副本（[`App::copied_into_tree`]）。
    ///
    /// 同名时副本改名（见 [`plinth_editor::copy_entry`]）。目录可能很大，复制时间与内容大小成正比，
    /// 因此不在界面线程上执行（[`App::spawn_copy`]）。某一项复制失败时提示原因，其余各项仍然复制。
    pub(in crate::app) fn copy_entries_into(&mut self, paths: Vec<PathBuf>, dir: PathBuf) {
        let Some(root) = self.folder_root(&dir) else {
            return;
        };
        let copy = move |copying: &plinth_editor::Copying| {
            let (mut copies, mut failures) = (Vec::new(), Vec::new());
            for from in &paths {
                match plinth_editor::copy_entry(&root, from, &dir, copying) {
                    Ok(copy) => copies.push(copy),
                    // 取消之后其余各项不再复制，也不算失败。
                    Err(_) if copying.is_cancelled() => break,
                    Err(e) => failures.push(t!(
                        "workspace-tree-copy-failed",
                        name = plinth_editor::display_name(from),
                        error = e.to_string()
                    )),
                }
            }
            (copies, failures)
        };
        let done = |(copies, failures), copying| UserEvent::Copied(copies, failures, copying);
        if let Some((copies, failures)) = self.spawn_copy(copy, done) {
            self.copied_into_tree(copies, failures);
        }
    }

    /// 拖进文件树的各项复制完成：刷新文件树并选中各个副本 `copies`，提示复制失败的各项。
    pub(in crate::app) fn copied_into_tree(&mut self, copies: Vec<PathBuf>, failures: Vec<String>) {
        for failure in failures {
            self.notify(NoticeKind::Error, failure);
        }
        if !copies.is_empty()
            && let Some(ws) = &mut self.editor.workspace
        {
            ws.refresh();
            // 展开到各个副本所在的位置，再一起选中（只能选中显示出来的行）。
            for copy in &copies {
                ws.reveal(copy);
            }
            ws.select_paths(&copies);
            self.panels.tree.motion = None;
            self.focus = Focus::Tree;
            if let Some(index) = ws.selected {
                self.scroll_tree_to(index, false);
            }
        }
        self.picker_touched(copies);
        self.relayout();
        self.request_redraw();
    }

    /// 确认后把 `paths` 里的各项移入 `dir`（同时支持工作区内部移动与外部拖入移动）。
    ///
    /// 先弹出提示框，用户确认后才移动；若用户点取消，则按 `restore` 收起临时展开的目录并恢复
    /// 原选中与滚动位置。配置项 `tree.confirmDragAndDrop` 为 `false` 时不询问直接移动。
    pub(in crate::app) fn ask_move_with_restore(
        &mut self,
        paths: Vec<PathBuf>,
        dir: PathBuf,
        restore: MoveCancelRestore,
    ) {
        if self.config.confirm_drag_and_drop != Some(false) && self.window.handle.is_some() {
            use crate::app::AlertButton;

            let to = plinth_editor::display_name(&dir);
            let message = match paths.as_slice() {
                [from] => t!(
                    "workspace-tree-move-confirm-one",
                    name = plinth_editor::display_name(from),
                    folder = to
                ),
                many => t!(
                    "workspace-tree-move-confirm-many",
                    count = many.len(),
                    folder = to
                ),
            };
            let buttons = vec![
                AlertButton::new(t!("workspace-tree-move")),
                AlertButton::cancel(t!("common-cancel")),
            ];
            let asked = Some((t!("workspace-tree-dont-ask"), false));
            self.show_alert(&message, "", buttons, asked, move |index, never| {
                if index == 0 {
                    Some(UserEvent::Move(paths.clone(), dir.clone(), never))
                } else {
                    Some(UserEvent::MoveCanceled(restore.clone()))
                }
            });
            return;
        }

        // 不需要询问、没有窗口（测试中）时直接移动。
        #[cfg(not(target_arch = "wasm32"))]
        self.move_paths_to_dir(paths, dir);
        #[cfg(target_arch = "wasm32")]
        self.move_entries(&paths, &dir);
    }

    /// 处理移动确认弹窗中的「取消」：收起拖拽期间临时展开的目录，恢复原选中与滚动位置。
    pub(in crate::app) fn cancel_move_restore(&mut self, restore: MoveCancelRestore) {
        let collapsed = self.restore_temp_expanded(&restore.temp_expanded);
        if !restore.saved_selection.is_empty()
            && let Some(ws) = self.editor.workspace.as_mut()
        {
            ws.select_paths(&restore.saved_selection);
        }
        let mut scroll_changed = false;
        if let Some(scroll) = restore.saved_scroll {
            scroll_changed = (self.panels.tree.scroll - scroll).abs() > 0.5;
            self.panels.tree.scroll = scroll;
        }
        if collapsed || scroll_changed {
            self.relayout();
        }
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    /// 处理提示框上的「移动」按钮。
    ///
    /// `never_ask` 为 `true`（勾选了「不再询问」）时写入配置，之后拖动不再询问。
    pub(in crate::app) fn confirm_move(&mut self, paths: &[PathBuf], dir: &Path, never_ask: bool) {
        if never_ask {
            self.config.confirm_drag_and_drop = Some(false);
            self.save_config();
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.move_paths_to_dir(paths.to_vec(), dir.to_path_buf());
        #[cfg(target_arch = "wasm32")]
        self.move_entries(paths, dir);
    }

    /// 把 `paths` 里的各项移入目录 `dir`，并同步更新文件树和已打开文档的路径；移动后选中移过去
    /// 的各项。
    ///
    /// 文档的内容和修改状态不变。某一项移动失败时提示原因，其余各项仍然移动。
    pub(in crate::app) fn move_entries(&mut self, paths: &[PathBuf], dir: &Path) {
        // 先等待后台保存完成，否则保存会在原位置重新写出文件。
        self.wait_for_saves();
        let Some(root) = self.folder_root(dir) else {
            return;
        };
        // 打开的目录和附加的目录本身不移动。
        let folders: Vec<PathBuf> = (self.editor.workspace.iter())
            .flat_map(|ws| ws.folders().map(Path::to_path_buf))
            .collect();
        let paths: Vec<PathBuf> = (paths.iter().filter(|p| !folders.contains(p)))
            .cloned()
            .collect();
        let into = dir.to_path_buf();
        let results: Vec<std::io::Result<PathBuf>> = (paths.iter())
            .map(|from| plinth_editor::move_at(&root, from, &into))
            .collect();
        self.entries_moved(&paths, results);
    }

    /// 移动完成：更新文件树和已打开文档的路径，选中移过去的各项；`results` 是 `paths` 中各项
    /// 的结果。
    fn entries_moved(&mut self, paths: &[PathBuf], results: Vec<std::io::Result<PathBuf>>) {
        let mut moved = Vec::new();
        for (from, result) in paths.iter().zip(results) {
            match result {
                Ok(target) => {
                    if target != *from
                        && let Some(ws) = &mut self.editor.workspace
                    {
                        ws.relocated(from, &target);
                    }
                    self.paths_moved(from, &target);
                    // 从别的窗口剪切来的：原窗口打开的文件、文件树也要跟着改。
                    let elsewhere = self
                        .editor
                        .workspace
                        .as_ref()
                        .is_some_and(|ws| ws.folder_of(from).is_none());
                    if elsewhere {
                        let request = crate::plinth::Request::Moved(from.clone(), target.clone());
                        self.link.shared.request(request);
                    }
                    moved.push(target);
                }
                Err(e) => {
                    let name = plinth_editor::display_name(from);
                    self.notify(
                        NoticeKind::Error,
                        t!(
                            "workspace-tree-move-failed",
                            name = name,
                            error = e.to_string()
                        ),
                    );
                }
            }
        }

        if !moved.is_empty()
            && let Some(ws) = &mut self.editor.workspace
        {
            ws.select_paths(&moved);
            self.panels.tree.motion = None;
            self.focus = Focus::Tree;
            if let Some(index) = ws.selected {
                self.scroll_tree_to(index, false);
            }
        }

        self.relayout();
        self.request_redraw();
    }

    /// Creates sibling copies of `paths` with incremented names, opening the new file if one was duplicated.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn duplicate_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let mut created = Vec::new();
        for from in paths {
            let Some(parent) = from.parent().map(Path::to_path_buf) else {
                continue;
            };
            if plinth_backend::fs::is_dir(&from) && self.folder_root(&parent).is_some() {
                self.copy_entries_into(vec![from], parent);
                continue;
            }
            // 先编码再独占创建，避免先复制磁盘旧稿、写入失败后却把旧稿当作成功的副本。
            let draft = self
                .editor
                .documents
                .iter()
                .find(|d| d.path.as_deref() == Some(from.as_path()) && d.is_dirty())
                .and_then(|d| Some((from.file_name()?, d.text().rope()?, d.encoding)));
            let result = if let Some((name, rope, encoding)) = draft {
                plinth_editor::paste::duplicate_text(&parent, name, &rope.to_string(), encoding)
                    .map(Some)
            } else {
                plinth_editor::paste::copy_into(
                    std::slice::from_ref(&from),
                    &parent,
                    &Default::default(),
                )
                .map(|paths| paths.into_iter().next())
                .map_err(|err| err.error)
            };
            match result {
                Ok(Some(dest)) => created.push(dest),
                Ok(None) => {}
                Err(error) => {
                    self.notify(
                        NoticeKind::Error,
                        t!(
                            "editor-paste-failed",
                            name = plinth_editor::display_name(&from),
                            error = error.to_string()
                        ),
                    );
                }
            }
        }
        if created.is_empty() {
            return;
        }
        let in_ws = created
            .iter()
            .any(|p| self.folder_root(p.parent().unwrap_or(p)).is_some());
        if in_ws && let Some(ws) = &mut self.editor.workspace {
            ws.refresh();
            ws.select_paths(&created);
        }
        if created.len() == 1 && !plinth_backend::fs::is_dir(&created[0]) {
            self.open_path(&created[0]);
        } else {
            self.relayout();
            self.request_redraw();
        }
    }

    /// Duplicates the focused tree selection or the active document.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn duplicate_active_or_selected(&mut self) {
        if self.focus == Focus::Tree
            && let Some(ws) = &self.editor.workspace
        {
            let paths = if ws.multi_selected() {
                ws.selection_roots()
            } else {
                ws.current_path()
                    .map(|p| vec![p.to_path_buf()])
                    .unwrap_or_default()
            };
            if !paths.is_empty() {
                self.duplicate_paths(paths);
                return;
            }
        }
        if let Some(target) = self.shortcut_target() {
            self.duplicate_paths(vec![target]);
            return;
        }
        if let Some(text) = self
            .editor
            .active()
            .and_then(|d| d.text().rope().map(|r| r.to_string()))
        {
            self.new_file_with_text(&text);
        }
    }

    /// Prompts for a destination folder and moves the focused tree selection or active file there.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn move_active_or_selected(&mut self) {
        let paths = if self.focus == Focus::Tree
            && let Some(ws) = &self.editor.workspace
        {
            if ws.multi_selected() {
                ws.selection_roots()
            } else {
                ws.current_path()
                    .map(|p| vec![p.to_path_buf()])
                    .unwrap_or_default()
            }
        } else {
            self.shortcut_target().into_iter().collect()
        };
        if paths.is_empty() {
            return;
        }
        self.pick(Pick::MoveTo(paths));
    }

    /// Moves `paths` into `dest`, delegating workspace-internal moves to `move_entries`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn move_paths_to_dir(&mut self, paths: Vec<PathBuf>, dest: PathBuf) {
        if paths.is_empty() || !plinth_backend::fs::is_dir(&dest) {
            return;
        }
        if self.folder_root(&dest).is_some() && paths.iter().all(|p| self.folder_root(p).is_some())
        {
            self.move_entries(&paths, &dest);
            return;
        }
        let mut moved = Vec::new();
        for from in paths {
            if from == dest || dest.starts_with(&from) {
                self.flash(t!("workspace-tree-move-into-itself"));
                continue;
            }
            let Some(name) = from.file_name() else {
                continue;
            };
            if from.parent() == Some(dest.as_path()) {
                continue;
            }
            let to = dest.join(name);
            if plinth_backend::fs::exists(&to) {
                let err = std::io::Error::from(std::io::ErrorKind::AlreadyExists);
                self.notify(
                    NoticeKind::Error,
                    t!(
                        "workspace-tree-move-failed",
                        name = plinth_editor::display_name(&from),
                        error = err.to_string()
                    ),
                );
                continue;
            }
            let res = plinth_backend::fs::rename(&from, &to).or_else(|err| {
                if err.kind() == std::io::ErrorKind::CrossesDevices {
                    let copying = plinth_editor::Copying::default();
                    let copied = plinth_editor::paste::copy_into(
                        std::slice::from_ref(&from),
                        &dest,
                        &copying,
                    )
                    .map_err(|copy_err| copy_err.error)?;
                    let Some(actual) = copied.into_iter().next() else {
                        return Err(std::io::Error::other("copy produced no destination"));
                    };
                    if !plinth_backend::fs::exists(&actual) {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::NotFound,
                            "copied destination missing before source removal",
                        ));
                    }
                    if actual != to {
                        plinth_backend::fs::rename(&actual, &to)?;
                    }
                    if plinth_backend::fs::is_dir(&from) {
                        plinth_backend::fs::remove_all(&from)?;
                    } else {
                        plinth_backend::fs::remove_file(&from)?;
                    }
                    Ok(())
                } else {
                    Err(err)
                }
            });
            match res {
                Ok(()) => {
                    self.paths_moved(&from, &to);
                    moved.push(to);
                }
                Err(err) => {
                    self.notify(
                        NoticeKind::Error,
                        t!(
                            "workspace-tree-move-failed",
                            name = plinth_editor::display_name(&from),
                            error = err.to_string()
                        ),
                    );
                }
            }
        }
        if !moved.is_empty()
            && let Some(ws) = &mut self.editor.workspace
        {
            ws.refresh();
            for path in &moved {
                ws.reveal(path);
            }
            ws.select_paths(&moved);
            self.panels.tree.motion = None;
            self.focus = Focus::Tree;
            if let Some(index) = ws.selected {
                self.scroll_tree_to(index, false);
            }
        }
        self.relayout();
        self.request_redraw();
    }
}

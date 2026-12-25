//! 在文件树中拖动文件或目录，移入其他目录（按着 `⌥` 松开时复制）；拖到编辑区上时可打开、
//! 插入标签栏或按四条边拆分窗格；拖出窗口时交给系统的拖放，放进其他程序时复制。
//!
//! 从系统文件管理器等来源拖入窗口的文件和目录见 `file_drop.rs`。

use std::path::{Path, PathBuf};
use web_time::{Duration, Instant};

use plinth_editor::panes::{Axis, PaneId};
use plinth_editor::{EntryKind, Workspace};
use plinth_i18n::t;

use super::*;

/// 判定为拖动的鼠标移动距离（逻辑像素）：按下后移动不足此距离时，松开按单击处理。
const DRAG_THRESHOLD: f32 = 4.0;

/// 拖动时停在收起的目录上多久之后自动展开该目录。
///
/// 取 600 ms：足以与路过区分，又不会让用户等待；展开后可以继续把项目放入其中的子目录。
const EXPAND_DELAY: Duration = Duration::from_millis(600);

/// 鼠标贴着文件树上下边缘时每帧的滚动量（逻辑像素）。
///
/// 滚动量随鼠标向边缘区域内侧移动而线性减小，到区域内侧边界时为 0。
const EDGE_SPEED: f32 = 12.0;

/// 拖着文件树条目（或置顶/平铺列表中的笔记）经过编辑区时的落点。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TreeEditorDrop {
    /// 放进目标窗格；`at` 为插入标签栏的位置（`line == true` 时 `area` 为插入竖线）。
    Into {
        pane: PaneId,
        at: Option<usize>,
        area: Rect,
        line: bool,
    },
    /// 按 `axis` 拆分目标窗格，`before` 为真时新窗格在前（左边或上边）。
    Split {
        pane: PaneId,
        axis: Axis,
        before: bool,
        area: Rect,
    },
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
    origin: (f32, f32),
    /// 是否已形成拖动：鼠标移动超过 `DRAG_THRESHOLD` 之后才是拖动，之前松开按单击处理。
    pub active: bool,
    /// 按在固定于顶部的目录上时，该目录的层级（从 0 起）。
    pub(in crate::app) sticky: Option<usize>,
    /// 按下的是双击：松开时在普通标签或独立窗口中打开文件。
    pub(in crate::app) keep: bool,
    /// 来自置顶分组或平铺笔记列表：未形成拖动松开时走 `open_sidebar_note`。
    pub(in crate::app) sidebar_note: bool,
    /// 此刻松开会放入的目录。
    ///
    /// 放置没有效果时为 `None`：目标在某个被拖项自身或其子目录内、被拖项都已在目标目录中，
    /// 或鼠标在文件树之外。
    pub target: Option<PathBuf>,
    /// 拖到编辑区上的落点（打开、插入标签栏或按四条边拆分窗格）。
    pub editor_drop: Option<TreeEditorDrop>,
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
            active: false,
            sticky: None,
            keep: false,
            sidebar_note: false,
            target: None,
            editor_drop: None,
            resting: None,
        }
    }

    /// 创建对置顶分组或平铺笔记列表条目的按住状态，支持直接拖进编辑区分栏或标签栏。
    pub(in crate::app) fn from_note(path: PathBuf, origin: (f32, f32), keep: bool) -> Self {
        let name = plinth_editor::display_name(&path).into_owned();
        TreeDrag {
            paths: vec![path.clone()],
            from: path,
            kind: EntryKind::File,
            name,
            origin,
            active: false,
            sticky: None,
            keep,
            sidebar_note: true,
            target: None,
            editor_drop: None,
            resting: None,
        }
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
    /// 移动距离超过 [`DRAG_THRESHOLD`] 后形成拖动，之后随鼠标位置重新计算放置目标或编辑区落点；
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

        let on_tree = !self.sidebar_flat_list()
            && self.panels.sidebar.view == SidebarView::Files
            && (self.layout.tree.contains(x, y) || self.in_tree_overflow(x, y));

        let editor_files: Vec<PathBuf> = paths
            .iter()
            .filter(|p| !self.is_folder(p))
            .cloned()
            .collect();
        if !on_tree
            && !self.terminal_takes_drop(x, y)
            && !editor_files.is_empty()
            && let Some((pane, raw_edge)) = self.pane_drop_at((x, y))
        {
            let plan = self.resolve_drop_plan_at(
                super::drop_plan::DropOrigin::InternalTree,
                &editor_files,
                x,
                y,
            );
            let editor_drop = if y < pane.editor.y && self.tab_strip_shown() {
                let (at, marker) = self.tab_slot_at(pane, x);
                Some(TreeEditorDrop::Into {
                    pane: pane.id,
                    at: Some(at),
                    area: marker,
                    line: true,
                })
            } else if let Some((axis, before)) = raw_edge
                && self.has_splittable_tab()
            {
                self.drop_area(pane.id, Some((axis, before)))
                    .map(|area| TreeEditorDrop::Split {
                        pane: pane.id,
                        axis,
                        before,
                        area,
                    })
            } else if editor_files.len() == 1 && self.pane_shows_path(pane.id, &editor_files[0]) {
                None
            } else {
                Some(TreeEditorDrop::Into {
                    pane: pane.id,
                    at: None,
                    area: pane.whole,
                    line: false,
                })
            };
            self.panels.drop_plan = Some(plan);
            self.sync_drop_dock_timer();
            self.panels.file_hover_pos = Some((x, y));
            if let Some(drag) = &mut self.panels.tree.drag {
                drag.target = None;
                drag.resting = None;
                drag.editor_drop = editor_drop;
            }
            self.request_redraw();
            return;
        }
        self.panels.drop_plan = None;
        self.sync_drop_dock_timer();

        let target = if on_tree {
            self.drop_target(&paths, x, y, self.pointer.modifiers.alt_key())
        } else {
            None
        };
        // 只有鼠标所在行是收起的目录、且该目录正是当前放置目标时才计时；停留的目录改变时重新计时。
        let collapsed = if on_tree {
            self.tree_row_at(y)
                .and_then(|i| self.editor.workspace.as_ref()?.rows().get(i))
                .filter(|e| e.kind == EntryKind::Dir && !e.expanded)
                .map(|e| e.path.clone())
                .filter(|path| target.as_ref() == Some(path))
        } else {
            None
        };

        let Some(drag) = &mut self.panels.tree.drag else {
            return;
        };
        drag.editor_drop = None;
        drag.target = target;
        if collapsed.as_ref() != drag.resting.as_ref().map(|(path, _)| path) {
            drag.resting = collapsed.map(|path| (path, Instant::now()));
        }
        self.request_redraw();
    }

    pub(in crate::app) fn pane_shows_path(&self, pane: PaneId, path: &Path) -> bool {
        let canonical = plinth_editor::canonical_path(path);
        let active = if pane == self.editor.panes.focused {
            self.editor.active()
        } else {
            self.editor
                .panes
                .others
                .iter()
                .find(|p| p.id == pane)
                .and_then(|p| p.active)
                .and_then(|id| self.editor.document(id))
        };
        active.is_some_and(|doc| doc.path.as_deref() == Some(canonical.as_path()))
    }

    /// 处理鼠标松开。
    ///
    /// 未形成拖动时按单击处理：只选中这一行，文件打开，目录展开或收起。已形成拖动时把被拖的
    /// 各项放入目标目录或编辑区分栏。
    pub(in crate::app) fn release_tree_item(&mut self) {
        let Some(drag) = self.panels.tree.drag.take() else {
            return;
        };

        if !drag.active {
            if drag.sidebar_note {
                self.open_sidebar_note(drag.from, drag.keep);
                return;
            }
            if let Some(ws) = self.sidebar_tree_mut()
                && ws.multi_selected()
            {
                let index = ws.rows().iter().position(|e| e.path == drag.from);
                ws.select(index);
            }
            if let Some(level) = drag.sticky
                && let Some(ws) = self.sidebar_tree()
                && let Some(index) = ws.rows().iter().position(|e| e.path == drag.from)
            {
                self.settle_sticky(index, level);
            }
            self.open_tree_entry(&drag.from, drag.keep);
            return;
        }

        let plan = self.panels.drop_plan.take();
        self.panels.drop_dock_since = None;
        self.panels.drop_dock_settled = false;
        self.panels.file_hover_pos = None;
        if self.terminal_takes_drop(self.pointer.mouse.0, self.pointer.mouse.1) {
            // 拖进终端：插入路径，不移动文件。
            for path in &drag.paths {
                self.drop_path_on_terminal(path);
            }
        } else if let Some(plan) = plan {
            let files: Vec<PathBuf> = drag
                .paths
                .into_iter()
                .filter(|p| !self.is_folder(p))
                .collect();
            self.execute_drop_plan(super::drop_plan::DropOrigin::InternalTree, &files, plan);
        } else if let Some(drop) = drag.editor_drop {
            let files: Vec<PathBuf> = drag
                .paths
                .into_iter()
                .filter(|p| !self.is_folder(p))
                .collect();
            self.drop_files_on_editor(&files, drop);
        } else if self.pointer.modifiers.alt_key() {
            // 按着 `⌥` 松开：复制。松开前才按下 `⌥` 时放置目标没有按复制计算过，这里重新计算。
            let (x, y) = self.pointer.mouse;
            if let Some(dir) = self.drop_target(&drag.paths, x, y, true) {
                self.copy_entries_into(drag.paths, dir);
            }
        } else if let Some(dir) = drag.target {
            self.ask_move(drag.paths, dir);
        }
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    fn drop_files_on_editor(&mut self, files: &[PathBuf], drop: TreeEditorDrop) {
        if files.is_empty() {
            return;
        }
        match drop {
            TreeEditorDrop::Split {
                pane, axis, before, ..
            } => {
                self.panes.dropped_into = None;
                for path in files {
                    self.open_dropped_in_split(path, pane, (axis, before));
                }
                self.panes.dropped_into = None;
            }
            TreeEditorDrop::Into { pane, at, .. } => {
                self.focus_pane(pane);
                for (k, path) in files.iter().enumerate() {
                    let force_new = at.is_some() || k > 0;
                    self.open_external_file(path, force_new);
                    if let Some(slot) = at
                        && let Some(index) = self.editor.active
                    {
                        let before = slot + k;
                        let to = if index < before { before - 1 } else { before };
                        self.editor
                            .move_document(index, to.min(self.editor.tab_count() - 1));
                    }
                }
            }
        }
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

    /// 窗口失去焦点时调用：正拖着文件树里的项切到其他程序（`Alt+Tab`、`⌘Tab`）时交给系统的
    /// 拖放（见 [`Self::drag_out`]），在那个程序里仍能放下。交不出时留给 `App::drop_drags` 取消。
    pub(in crate::app) fn hand_tree_drag_out(&mut self) {
        let Some(drag) = self.panels.tree.drag.as_ref().filter(|drag| drag.active) else {
            return;
        };
        let paths = drag.paths.clone();
        self.drag_out(&paths);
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

    /// 取消拖动（按下 Esc，或窗口失去焦点而没能交给系统的拖放），不移动任何文件。
    pub(in crate::app) fn cancel_tree_drag(&mut self) {
        self.panels.drop_plan = None;
        self.panels.drop_dock_since = None;
        self.panels.drop_dock_settled = false;
        self.panels.file_hover_pos = None;
        let Some(drag) = self.panels.tree.drag.take() else {
            return;
        };
        if drag.active {
            self.refresh_pointer_hover();
            self.request_redraw();
        }
    }

    /// 处理对 `path` 的单击：文件在编辑区打开，焦点保留在文件树，便于用方向键继续浏览；
    /// 目录展开或收起。
    ///
    /// 启用预览标签时文件在预览标签中打开（见 [`App::preview_path`]），`keep`（双击）时在普通
    /// 标签中打开。
    fn open_tree_entry(&mut self, path: &Path, keep: bool) {
        let Some(ws) = self.sidebar_tree() else {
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
            // 临时目录没有监听。过期的文件行即使变成了目录，也不能据此切换工作区。
            if self.window.standalone_doc && !self.may_be_file(path) {
                self.refresh_parent_tree();
                return;
            }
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
            if self.window.standalone_doc && !keep {
                self.close_sidebar_sheet();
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
                if let Some(index) = index {
                    self.set_dir_expanded(index, Some(true));
                }
                if let Some(drag) = &mut self.panels.tree.drag {
                    drag.resting = None;
                }
                let (x, y) = self.pointer.mouse;
                self.drag_tree_item(x, y);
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
    /// - 鼠标在文件树的空白处：只有一个根目录时为根目录，有附加目录时为 `None`。
    pub(super) fn tree_dir_at(&self, x: f32, y: f32) -> Option<PathBuf> {
        let ws = self.editor.workspace.as_ref()?;
        if !self.layout.tree.contains(x, y) && !self.in_tree_overflow(x, y) {
            return None;
        }

        let Some(index) = self.tree_row_at(y) else {
            return ws.extra_folders().is_empty().then(|| ws.root.clone());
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

    /// 返回在 (`x`, `y`) 处松开时 `paths` 的目标目录（见 [`Self::tree_dir_at`]）；鼠标在文件树
    /// 之外、放置没有效果（见 [`drop_dir`]）或试图移动顶层工作区目录时返回 `None`。
    pub(in crate::app) fn drop_target(
        &self,
        paths: &[PathBuf],
        x: f32,
        y: f32,
        copy: bool,
    ) -> Option<PathBuf> {
        let ws = self.editor.workspace.as_ref()?;
        if !copy && paths.iter().any(|p| ws.folders().any(|f| f == p)) {
            return None;
        }
        drop_dir(paths, self.tree_dir_at(x, y)?, copy)
    }

    /// 在后台把 `paths` 中的各项复制进目录 `dir`，完成后选中各个副本（[`App::copied_into_tree`]）。
    ///
    /// 同名时副本改名（见 [`plinth_editor::copy_entry`]）。目录可能很大，复制时间与内容大小成正比，
    /// 因此不在界面线程上执行（[`App::spawn_copy_for`]）。某一项复制失败时提示原因，其余各项仍然复制。
    pub(in crate::app) fn copy_entries_into(&mut self, paths: Vec<PathBuf>, dir: PathBuf) {
        let Some(root) = self.workspace_folder_of(&dir) else {
            return;
        };
        let queue_root = root.clone();
        let copy = move |copying: &plinth_editor::Copying| {
            let _lock =
                match super::note_io::acquire_workspace_write_lock_wait(Some(&root), copying) {
                    Ok(lock) => lock,
                    Err(_) if copying.is_cancelled() => return (Vec::new(), Vec::new()),
                    Err(error) => return (Vec::new(), vec![error]),
                };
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
        let done = |(copies, failures), copying| {
            UserEvent::WorkspaceTransfer(crate::app::WorkspaceTransferEvent::Copied(
                copies, failures, copying,
            ))
        };
        if let Some((copies, failures)) = self.spawn_copy_for(queue_root, copy, done) {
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

    /// 确认后把 `paths` 里的各项移入 `dir`。
    ///
    /// 先弹出提示框，用户确认后才移动。移动没有撤销，确认可以避免误拖。
    /// 配置项 `tree.confirmDragAndDrop` 为 `false`（提示框上勾选过「不再询问」）时不询问，
    /// 直接移动。
    pub(in crate::app) fn ask_move(&mut self, paths: Vec<PathBuf>, dir: PathBuf) {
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
                (index == 0).then(|| {
                    UserEvent::WorkspaceTransfer(crate::app::WorkspaceTransferEvent::Move {
                        paths: paths.clone(),
                        dir: dir.clone(),
                        ask: AskAgain::from_dont_ask(never),
                    })
                })
            });
            return;
        }

        // 不需要询问、没有窗口（测试中）时直接移动。
        self.move_paths_to_dir(paths, dir);
    }

    /// 处理提示框上的「移动」按钮。
    ///
    /// `never_ask` 为 `true`（勾选了「不再询问」）时写入配置，之后拖动不再询问。
    pub(in crate::app) fn confirm_move(&mut self, paths: &[PathBuf], dir: &Path, never_ask: bool) {
        if never_ask {
            self.config.confirm_drag_and_drop = Some(false);
            self.save_config();
        }
        self.move_paths_to_dir(paths.to_vec(), dir.to_path_buf());
    }

    /// 把 `paths` 里的各项移入目录 `dir`，并同步更新文件树和已打开文档的路径；移动后选中移过去
    /// 的各项。
    ///
    /// 文档的内容和修改状态不变。某一项移动失败时提示原因，其余各项仍然移动。
    pub(in crate::app) fn move_entries(&mut self, paths: &[PathBuf], dir: &Path) {
        self.move_entries_from(paths, dir, &Default::default());
    }

    pub(in crate::app) fn move_entries_from(
        &mut self,
        paths: &[PathBuf],
        dir: &Path,
        owners: &std::collections::BTreeMap<PathBuf, PathBuf>,
    ) {
        // 先等待后台保存完成，否则保存会在原位置重新写出文件。
        self.wait_for_saves();
        let Some(root) = self.workspace_folder_of(dir) else {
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
            .map(|from| {
                let source = owners
                    .get(from)
                    .cloned()
                    .or_else(|| self.workspace_folder_of(from))
                    .filter(|owner| owner != from)
                    .ok_or(std::io::ErrorKind::PermissionDenied)?;
                super::note_io::with_write_locks([source.as_path(), root.as_path()], || {
                    plinth_editor::move_at(&root, from, &into)
                })
            })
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
}

#[cfg(not(target_arch = "wasm32"))]
impl App {
    /// Creates sibling copies of `paths` with incremented names, opening the new file if one was duplicated.
    pub(in crate::app) fn duplicate_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let mut created = Vec::new();
        for from in paths {
            let Some(parent) = from.parent().map(Path::to_path_buf) else {
                continue;
            };
            if plinth_backend::fs::is_dir(&from) && self.workspace_folder_of(&parent).is_some() {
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
            let owner = self.workspace_folder_of(&parent);
            let result = super::note_io::with_write_locks(owner.as_deref(), || {
                if let Some((name, rope, encoding)) = draft {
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
                }
            });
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
            .any(|p| self.workspace_folder_of(p.parent().unwrap_or(p)).is_some());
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
        self.pick(Pick::Desktop(crate::app::DesktopPick::MoveTo(paths)));
    }

    /// Moves `paths` into `dest`, delegating workspace-internal moves to `move_entries`.
    pub(in crate::app) fn move_paths_to_dir(&mut self, paths: Vec<PathBuf>, dest: PathBuf) {
        if paths.is_empty() || !plinth_backend::fs::is_dir(&dest) {
            return;
        }
        if self.workspace_folder_of(&dest).is_some()
            && paths.iter().all(|p| self.workspace_folder_of(p).is_some())
        {
            self.move_entries(&paths, &dest);
            return;
        }
        self.wait_for_saves();
        let folders: Vec<PathBuf> = (self.editor.workspace.iter())
            .flat_map(|ws| ws.folders().map(Path::to_path_buf))
            .collect();
        let mut moved = Vec::new();
        for from in paths {
            if folders.contains(&from) {
                continue;
            }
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
            let owners = [
                self.workspace_folder_of(&from),
                self.workspace_folder_of(&dest),
            ];
            let res = super::note_io::with_write_locks(
                owners.iter().filter_map(Option::as_deref),
                || {
                    plinth_backend::fs::rename_no_replace(&from, &to).or_else(|err| {
                        if err.kind() != std::io::ErrorKind::CrossesDevices {
                            return Err(err);
                        }
                        plinth_editor::Copying::default()
                            .move_across_volumes(&from, &to, self.trash)
                    })
                },
            );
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
        if !moved.is_empty() {
            let any_in_ws = moved.iter().any(|p| self.workspace_folder_of(p).is_some());
            if let Some(ws) = &mut self.editor.workspace {
                ws.refresh();
                if any_in_ws {
                    for path in &moved {
                        ws.reveal(path);
                    }
                    ws.select_paths(&moved);
                    self.panels.tree.motion = None;
                    self.focus = Focus::Tree;
                    if let Some(index) = ws.selected {
                        self.scroll_tree_to(index, false);
                    }
                } else {
                    self.panels.tree.motion = None;
                }
            }
            self.invalidate_flat_notes();
            self.picker_invalidate();
            self.notebook_search_changed(true, &[]);
        }
        self.relayout();
        self.request_redraw();
    }
}

#[cfg(target_arch = "wasm32")]
impl App {
    pub(in crate::app) fn move_paths_to_dir(&mut self, paths: Vec<PathBuf>, dest: PathBuf) {
        self.move_entries(&paths, &dest);
    }
}

/// 返回把 `paths` 放进目录 `dir` 时的目标目录，即 `dir`；放置没有效果时返回 `None`：`dir` 是
/// 某一项自身或其子目录，以及移动（`copy` 为 `false`）时各项都已在 `dir` 中（放下后位置不变；
/// 复制时在原处复制出副本）。
pub(super) fn drop_dir(paths: &[PathBuf], dir: PathBuf, copy: bool) -> Option<PathBuf> {
    let inside = paths.iter().any(|from| dir.starts_with(from));
    let stays = paths
        .iter()
        .all(|from| from.parent() == Some(dir.as_path()));
    (!inside && !(!copy && stays)).then_some(dir)
}

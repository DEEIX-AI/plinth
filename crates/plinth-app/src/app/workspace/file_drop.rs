//! 处理从系统文件管理器等来源拖入窗口的文件和目录。
//!
//! 拖动经过窗口时按落点区分动作：
//! - 侧栏文件树：外部拖入默认复制到目标目录（按 `⌘` / `Shift` 切换为移动），不切换工作区；
//!   当前工作区根目录或原父目录/空白处内的同工作区项仅定位；自身子目录与 `.plinth`/`.git` 禁放。
//! - 终端：输入转义后的路径。
//! - 主区（首页 / 标签栏 / 编辑区）：外部目录打开工作区（同工作区子目录仅定位）；文件打开或嵌入。
//!
//! 系统只在拖入窗口、拖出窗口和松手时各通知一次（`HoveredFile`、`HoveredFileCancelled`、
//! `DroppedFile`），拖动移动过程中既没有通知也没有鼠标移动事件。经过窗口期间按 [`POLL`] 的间隔
//! 查询鼠标位置与修饰键，驱动落点更新、450ms 目录悬停展开与边缘自动滚动。

use std::path::{Component, Path, PathBuf};
use web_time::{Duration, Instant};

use plinth_editor::EntryKind;
use plinth_i18n::t;

use super::*;

/// 拖动文件经过窗口时查询鼠标位置的间隔。
///
/// 取 16 667 µs，即 60 Hz 的一帧；系统在拖动期间不发送鼠标移动事件，落点更新频率不能低于帧率。
const POLL: Duration = Duration::from_micros(16_667);

/// 外部拖入时停在收起目录上多久后自动展开（与内部拖拽保持一致）。
const HOVER_EXPAND_DELAY: Duration = Duration::from_millis(450);

/// 外部拖入时靠近文件树上下边缘每帧最大滚动量（逻辑像素）。
const HOVER_EDGE_SPEED: f32 = 12.0;

/// 外部拖入文件树时的操作语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeDropOp {
    /// 默认动作：复制进目标目录。
    Copy,
    /// 按住显式移动修饰键（macOS `⌘`，Windows/Linux `Shift`）：移入目标目录。
    Move,
}

/// 文件树禁放原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropForbidden {
    /// 试图将目录拖入其自身子目录。
    IntoSelfOrDescendant,
    /// 试图将文件或目录放入 `.plinth`、`.git` 等受保护目录。
    ProtectedDir(String),
}

impl DropForbidden {
    /// 返回面向用户的简短禁放原因文案。
    pub(crate) fn message(&self) -> String {
        match self {
            Self::IntoSelfOrDescendant => t!("workspace-tree-drag-forbidden-self").to_owned(),
            Self::ProtectedDir(name) => {
                t!(
                    "workspace-tree-drag-forbidden-protected",
                    name = name.as_str()
                )
            }
        }
    }
}

/// 检查目标目录是否位于 `.plinth` 或 `.git` 等受保护目录内。
pub(crate) fn protected_dir_name(dir: &Path, ws_root: &Path) -> Option<&'static str> {
    let check_components = |path: &Path| -> Option<&'static str> {
        for comp in path.components() {
            if let Component::Normal(name) = comp {
                if name == ".plinth" {
                    return Some(".plinth");
                }
                if name == ".git" {
                    return Some(".git");
                }
            }
        }
        None
    };
    if let Ok(rel) = dir.strip_prefix(ws_root) {
        return check_components(rel);
    }
    let canon_dir = plinth_config::files::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let canon_root =
        plinth_config::files::canonicalize(ws_root).unwrap_or_else(|_| ws_root.to_path_buf());
    if let Ok(rel) = canon_dir.strip_prefix(&canon_root) {
        return check_components(rel);
    }
    match dir.file_name().and_then(|n| n.to_str()) {
        Some(".plinth") => Some(".plinth"),
        Some(".git") => Some(".git"),
        _ => None,
    }
}

/// 外部拖入窗口期间跟踪的路径、悬停展开计时与临时展开回滚状态。
#[derive(Default)]
pub(in crate::app) struct FileHoverState {
    pub(in crate::app) paths: Vec<PathBuf>,
    pub(in crate::app) resting: Option<(PathBuf, Instant)>,
    pub(in crate::app) temp_expanded: Vec<PathBuf>,
    pub(in crate::app) saved_scroll: Option<f32>,
    pub(in crate::app) last_point: Option<(f32, f32)>,
}

/// 外部按住移动修饰键向文件树松手时暂存的批次：等本轮 `DroppedFile` 事件派发完毕后
/// 在主循环事件中合并弹出一次确认框，避免在 macOS `performDragOperation:` 回调内同步模态。
pub(in crate::app) struct PendingExternalMove {
    pub(in crate::app) paths: Vec<PathBuf>,
    pub(in crate::app) dir: PathBuf,
    pub(in crate::app) restore: super::tree_drag::MoveCancelRestore,
}

/// 拖入窗口的文件或目录此刻松手时的落点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropZone {
    /// 文件树中的目录：外部拖入默认复制，按住移动修饰键时移动。
    Tree(PathBuf, TreeDropOp),
    /// 在侧栏定位已有条目（当前工作区根目录或已在原目录/工作区内的条目），不复制也不切换工作区。
    Locate(PathBuf),
    /// 禁止放置（自身子目录或 `.plinth` / `.git` 受保护目录），不回退为切换工作区。
    Forbidden(DropForbidden),
    /// 主区拖入外部目录：打开这个目录并切换工作区，不复制。
    NotebookSwitch,
    /// 将图片嵌入当前正在编辑的 Markdown 笔记中。
    EmbedImage,
    /// 将非图片文件作为相对路径 Markdown 链接插入当前编辑中的笔记。
    InsertLink,
    /// 终端：输入转义过的路径。
    Terminal,
    /// 其他位置：文件在编辑区打开，目录切换为工作区。落在编辑区里时记着落点所在的窗格，
    /// 以及贴近的那条边（文件在那一侧拆出的新窗格里打开）。
    Open(Option<PaneDrop>),
}

/// 拖进来的文件落在编辑区的哪个窗格、贴近它的哪条边（拆分的方向，新窗格是否在前）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneDrop {
    /// 落点所在的窗格。
    pub pane: plinth_editor::panes::PaneId,
    /// 贴近的边；在窗格中部或标签栏那一行时为 `None`。
    pub edge: Option<(plinth_editor::panes::Axis, bool)>,
}

impl App {
    /// 读取此刻的修饰键状态：在 macOS 真机窗口上直接查询系统全局修饰键，确保外部拖入窗口
    /// 尚未聚焦时也能实时响应 `⌘` / `⌥` / `Shift`。
    pub(crate) fn live_modifiers(&self) -> winit::keyboard::ModifiersState {
        #[cfg(target_os = "macos")]
        if self.window.handle.is_some() {
            return crate::macos::modifier_flags();
        }
        self.pointer.modifiers
    }

    /// 外部拖入侧栏文件树时，当前是否按住了显式移动修饰键（macOS `⌘`，Windows/Linux `Shift`）。
    pub(crate) fn external_move_modifier(&self) -> bool {
        let mods = self.live_modifiers();
        if cfg!(target_os = "macos") {
            mods.super_key()
        } else {
            mods.shift_key()
        }
    }

    /// 当前是否可以将拖入的图片直接嵌入正在编辑的 Markdown 笔记。
    fn can_embed_dropped_image(&self) -> bool {
        self.editor.active().is_some_and(|doc| {
            doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                && doc.diff.is_none()
                && doc.edits_text()
        })
    }

    /// 返回在 (`x`, `y`) 处松手时拖入的文件或目录的落点。
    ///
    /// 文件树显示搜索面板或侧栏收起时，落在侧栏位置上也算打开。
    pub(in crate::app) fn drop_zone(&self, x: f32, y: f32) -> DropZone {
        if self.terminal_takes_drop(x, y) {
            return DropZone::Terminal;
        }
        let on_tree =
            self.panels.sidebar.view == SidebarView::Files && self.layout.sidebar.right() > 0.0;
        match on_tree.then(|| self.tree_dir_at(x, y)).flatten() {
            Some(dir) => {
                let op = if self.external_move_modifier() {
                    TreeDropOp::Move
                } else {
                    TreeDropOp::Copy
                };
                DropZone::Tree(dir, op)
            }
            None => DropZone::Open((self.pane_drop_at((x, y))).map(|(pane, edge)| PaneDrop {
                pane: pane.id,
                edge,
            })),
        }
    }

    fn should_insert_dropped_file_link(&self) -> bool {
        let mods = self.live_modifiers();
        mods.alt_key()
            || mods.shift_key()
            || self.effective_drop_file_action() == plinth_config::DropFileAction::InsertLink
    }

    /// 根据待拖入的路径集合与窗口坐标 (`x`, `y`) 判定精确落点与动作语义。
    pub(in crate::app) fn path_drop_zone_for_paths(
        &self,
        paths: &[PathBuf],
        x: f32,
        y: f32,
    ) -> DropZone {
        if self.terminal_takes_drop(x, y) {
            return DropZone::Terminal;
        }

        let directory = paths.iter().any(plinth_backend::fs::is_dir);
        let image = !directory
            && !paths.is_empty()
            && paths.iter().all(|p| {
                plinth_backend::fs::is_file(p) && plinth_editor::paste::is_markdown_image(p)
            });

        let on_tree = self.panels.sidebar.view == SidebarView::Files
            && self.layout.sidebar.right() > 0.0
            && (self.layout.tree.contains(x, y) || self.in_tree_overflow(x, y));

        if on_tree
            && let Some(ws) = self.editor.workspace.as_ref()
            && let Some(dir) = self.tree_dir_at(x, y)
        {
            let ws_root =
                plinth_config::files::canonicalize(&ws.root).unwrap_or_else(|_| ws.root.clone());
            let canon_dir =
                plinth_config::files::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
            if let Some(name) = protected_dir_name(&canon_dir, &ws_root) {
                return DropZone::Forbidden(DropForbidden::ProtectedDir(name.to_owned()));
            }

            let canon_paths: Vec<PathBuf> = paths
                .iter()
                .map(|p| plinth_config::files::canonicalize(p).unwrap_or_else(|_| p.clone()))
                .collect();

            if !canon_paths.is_empty() {
                if canon_paths.contains(&ws_root) {
                    return DropZone::Locate(ws.root.clone());
                }
                let on_blank = self.tree_row_at(y).is_none();
                let all_in_ws = canon_paths.iter().all(|p| p.starts_with(&ws_root));
                let all_already_in_dir = all_in_ws
                    && canon_paths
                        .iter()
                        .all(|p| *p == canon_dir || p.parent() == Some(canon_dir.as_path()));
                for (raw, canon) in paths.iter().zip(&canon_paths) {
                    if plinth_backend::fs::is_dir(raw)
                        && canon_dir.starts_with(canon)
                        && (canon_dir != *canon || !all_already_in_dir)
                    {
                        return DropZone::Forbidden(DropForbidden::IntoSelfOrDescendant);
                    }
                }
                if all_in_ws && (on_blank || all_already_in_dir) {
                    return DropZone::Locate(canon_paths[0].clone());
                }
            }

            let op = if self.external_move_modifier() {
                TreeDropOp::Move
            } else {
                TreeDropOp::Copy
            };
            return DropZone::Tree(dir, op);
        }

        if self.writing_workspace() {
            if directory {
                if let Some(ws) = self.editor.workspace.as_ref() {
                    let ws_root = plinth_config::files::canonicalize(&ws.root)
                        .unwrap_or_else(|_| ws.root.clone());
                    for p in paths {
                        let canon =
                            plinth_config::files::canonicalize(p).unwrap_or_else(|_| p.clone());
                        if canon == ws_root || canon.starts_with(&ws_root) {
                            return DropZone::Locate(canon);
                        }
                    }
                }
                return DropZone::NotebookSwitch;
            }
            if self.can_embed_dropped_image() {
                if image {
                    return DropZone::EmbedImage;
                }
                if self.should_insert_dropped_file_link() {
                    return DropZone::InsertLink;
                }
            }
            return DropZone::Open(None);
        }

        let zone = self.drop_zone(x, y);
        if !directory
            && self.can_embed_dropped_image()
            && matches!(
                zone,
                DropZone::Open(Some(PaneDrop { edge: None, .. })) | DropZone::Open(None)
            )
        {
            if image {
                return DropZone::EmbedImage;
            }
            if self.should_insert_dropped_file_link() {
                return DropZone::InsertLink;
            }
        }
        zone
    }

    /// 拖动中的落点（见 [`DropZone`]），绘制时据此铺底色与提示标签；没有拖动时为 `None`。
    pub(crate) fn file_hover(&self) -> Option<&DropZone> {
        self.panels.file_hover.as_ref()
    }

    /// 外部拖入窗口期间当前跟踪的条目数量。
    pub(crate) fn file_hover_count(&self) -> usize {
        self.panels.file_hover_state.paths.len().max(1)
    }

    /// 外部拖入窗口期间最近一次查询到的指针位置（逻辑像素）。
    pub(crate) fn file_hover_point(&self) -> (f32, f32) {
        self.panels
            .file_hover_state
            .last_point
            .unwrap_or(self.pointer.mouse)
    }

    /// 文件或目录拖入了窗口（`HoveredFile`；同时拖动多项时每项触发一次）：开始跟踪落点。
    pub(in crate::app) fn hover_file(&mut self, path: &Path) {
        if self.panels.file_hover_state.saved_scroll.is_none() {
            self.panels.file_hover_state.saved_scroll = Some(self.panels.tree.scroll);
        }
        let owned = path.to_path_buf();
        if !self.panels.file_hover_state.paths.contains(&owned) {
            self.panels.file_hover_state.paths.push(owned);
        }
        self.panes.dropped_into = None;
        // 从 Plinth 拖出的文件不放回 Plinth 的窗口，不标出落点。
        #[cfg(target_os = "macos")]
        if crate::macos::dragging_out() {
            return;
        }
        self.update_file_hover();
    }

    /// 拖放完成：清除落点标记，保留悬停展开的目录便于查看落点。
    pub(in crate::app) fn end_file_hover(&mut self) {
        self.panels.file_hover_state = FileHoverState::default();
        if self.panels.file_hover.take().is_some() {
            self.request_redraw();
        }
    }

    /// 拖出窗口或取消（`HoveredFileCancelled`）：收起悬停期间临时展开的目录并恢复滚动位置。
    pub(in crate::app) fn cancel_file_hover(&mut self) {
        let temp_expanded = std::mem::take(&mut self.panels.file_hover_state.temp_expanded);
        let saved_scroll = self.panels.file_hover_state.saved_scroll.take();
        self.panels.file_hover_state = FileHoverState::default();
        let had_hover = self.panels.file_hover.take().is_some();
        let collapsed = self.restore_temp_expanded(&temp_expanded);
        if let Some(scroll) = saved_scroll
            && (collapsed || (self.panels.tree.scroll - scroll).abs() > 0.5)
        {
            self.panels.tree.scroll = scroll;
            self.relayout();
        }
        if had_hover || collapsed {
            self.request_redraw();
        }
    }

    /// 拖动文件经过窗口时，按 [`POLL`] 的间隔查询鼠标位置、修饰键、450ms 悬停展开与边缘自动滚动；
    /// 没有拖动时返回 `None`。
    pub(in crate::app) fn file_hover_tick(&mut self, now: Instant) -> Option<Instant> {
        self.panels.file_hover.as_ref()?;
        self.update_file_hover();

        let (x, y) = self.file_hover_point();
        let resting = self.panels.file_hover_state.resting.clone();
        if let Some((dir, since)) = resting
            && now >= since + HOVER_EXPAND_DELAY
        {
            let index = self
                .editor
                .workspace
                .as_ref()
                .and_then(|ws| ws.rows().iter().position(|e| e.path == dir));
            if let Some(index) = index {
                let was_collapsed = self
                    .editor
                    .workspace
                    .as_ref()
                    .and_then(|ws| ws.rows().get(index))
                    .is_some_and(|e| e.kind == EntryKind::Dir && !e.expanded);
                if was_collapsed {
                    self.set_dir_expanded(index, Some(true));
                    if !self.panels.file_hover_state.temp_expanded.contains(&dir) {
                        self.panels.file_hover_state.temp_expanded.push(dir);
                    }
                }
            }
            self.panels.file_hover_state.resting = None;
            self.update_file_hover();
        }

        // 靠近文件树上下边缘时自动滚动并重新计算落点。
        if self.panels.sidebar.view == SidebarView::Files && self.layout.sidebar.right() > 0.0 {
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
            if push != 0.0 {
                let scroll = self
                    .tree_rows()
                    .view
                    .metrics()
                    .scroll_by(push / row_height * HOVER_EDGE_SPEED);
                if scroll != self.panels.tree.scroll {
                    self.panels.tree.scroll = scroll;
                    self.update_file_hover();
                }
            }
        }

        Some(now + POLL)
    }

    /// 按鼠标当前位置与修饰键重新计算落点，落点或指针位置变化时请求重绘。
    pub(in crate::app) fn update_file_hover(&mut self) {
        let (x, y) = self.drop_point();
        let prev_point = self.panels.file_hover_state.last_point;
        self.panels.file_hover_state.last_point = Some((x, y));

        let paths = self.panels.file_hover_state.paths.clone();
        let zone = Some(self.path_drop_zone_for_paths(&paths, x, y));

        // 仅当指针停在收起的目录行上且该目录正是当前 Tree 目标时，才启动 450ms 展开计时。
        let target_dir = match &zone {
            Some(DropZone::Tree(dir, _)) => Some(dir),
            _ => None,
        };
        let collapsed = self
            .tree_row_at(y)
            .and_then(|i| self.editor.workspace.as_ref()?.rows().get(i))
            .filter(|e| e.kind == EntryKind::Dir && !e.expanded)
            .map(|e| e.path.clone())
            .filter(|path| target_dir == Some(path));
        if collapsed.as_ref()
            != self
                .panels
                .file_hover_state
                .resting
                .as_ref()
                .map(|(p, _)| p)
        {
            self.panels.file_hover_state.resting = collapsed.map(|p| (p, Instant::now()));
        }

        let moved = prev_point.is_none_or(|(px, py)| (px - x).abs() > 0.5 || (py - y).abs() > 0.5);
        if zone != self.panels.file_hover || moved {
            self.panels.file_hover = zone;
            self.request_redraw();
        }
    }

    /// 返回拖入中的文件此刻的位置（逻辑像素）。
    ///
    /// 系统在拖动期间不发送鼠标移动事件，需要向系统查询；查不到时（测试中没有窗口）使用最后一次
    /// 鼠标移动的位置。Wayland 上 winit 不传递拖入的文件，不会走到这里。
    fn drop_point(&self) -> (f32, f32) {
        #[cfg(target_os = "macos")]
        let query = crate::macos::mouse_location;
        #[cfg(windows)]
        let query = crate::windows::mouse_location;
        #[cfg(all(unix, not(target_os = "macos")))]
        let query = crate::x11::mouse_location;
        #[cfg(any(unix, windows))]
        if let Some((x, y)) = self.window.handle.as_ref().and_then(|w| query(w)) {
            return (x / self.zoom(), y / self.zoom());
        }
        self.pointer.mouse
    }

    /// 处理拖进窗口松手的文件或目录 `path`，规则见 [`Self::drop_file_at`]。
    pub(in crate::app) fn drop_file(&mut self, path: &Path) {
        let (x, y) = self.drop_point();
        self.drop_file_at(path, x, y);
    }

    /// 将拖入的图片或文件以相对链接形式插入当前编辑中的 Markdown 笔记。
    pub(in crate::app) fn insert_dropped_file_link(&mut self, path: &Path) {
        self.focus = Focus::Editor;
        self.paste_files(&[path.to_path_buf()]);
        if self.markdown_live() {
            self.finish_live_edit();
        }
        self.relayout();
        self.request_redraw();
    }

    /// 在侧栏文件树中定位并选中 `path`，不复制、不移动、不切换工作区。
    pub(in crate::app) fn reveal_tree_target(&mut self, path: &Path) {
        let canon = plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !self.panels.sidebar.visible && !self.window.standalone_doc {
            self.set_sidebar(true);
        }
        self.panels.sidebar.view = SidebarView::Files;
        if let Some(ws) = self.editor.workspace.as_mut() {
            let ws_root =
                plinth_config::files::canonicalize(&ws.root).unwrap_or_else(|_| ws.root.clone());
            if canon != ws_root {
                ws.reveal(&canon);
            }
            self.panels.tree.motion = None;
            self.focus = Focus::Tree;
            if let Some(index) = ws.selected {
                self.scroll_tree_to(index, false);
            }
        }
        self.relayout();
        self.request_redraw();
    }

    /// 配置为「每次询问」且向 Markdown 正文拖入普通文件时，弹窗让用户选择插入相对链接或打开文件。
    fn ask_drop_file_action(&mut self, path: &Path) {
        use crate::app::lifecycle::alert::AlertButton;

        let name = plinth_editor::display_name(path);
        let message = t!("workspace-drop-file-ask", name = name.as_ref());
        let detail = t!("workspace-drop-file-ask-detail");
        let buttons = vec![
            AlertButton::new(t!("workspace-drop-file-insert-link")),
            AlertButton::new(t!("workspace-drop-file-open")),
            AlertButton::cancel(t!("common-cancel")),
        ];
        let asked = Some((t!("workspace-tree-dont-ask"), false));
        let target = path.to_path_buf();
        self.show_alert(&message, detail, buttons, asked, move |index, never| {
            (index < 2).then(|| UserEvent::DropFileChoice(target.clone(), index == 0, never))
        });
    }

    /// 处理用户对拖入普通文件询问框做出的选择。
    pub(in crate::app) fn finish_drop_file_choice(
        &mut self,
        path: &Path,
        insert_link: bool,
        remember: bool,
    ) {
        if remember {
            self.config.markdown_drop_file_action = Some(if insert_link {
                plinth_config::DropFileAction::InsertLink
            } else {
                plinth_config::DropFileAction::Open
            });
            self.save_config();
        }
        if insert_link {
            self.insert_dropped_file_link(path);
        } else {
            self.drop_plain(path, None);
        }
    }

    /// 将单条外部移动请求并入当前批次，并在本批次首次入队时通过 `EventLoopProxy`
    /// 延后到事件循环下一拍弹出合并确认框。
    pub(in crate::app) fn queue_external_move(
        &mut self,
        path: PathBuf,
        dir: PathBuf,
        restore: super::tree_drag::MoveCancelRestore,
    ) {
        if let Some(pending) = self.panels.pending_external_move.as_mut() {
            if pending.dir == dir {
                if !pending.paths.contains(&path) {
                    pending.paths.push(path);
                }
                for expanded in restore.temp_expanded {
                    if !pending.restore.temp_expanded.contains(&expanded) {
                        pending.restore.temp_expanded.push(expanded);
                    }
                }
                return;
            }
            self.flush_pending_external_move();
        }
        self.panels.pending_external_move = Some(PendingExternalMove {
            paths: vec![path],
            dir,
            restore,
        });
        if let Some(proxy) = &self.link.proxy {
            let _ = proxy.send_event(UserEvent::ExternalMoveAsk);
        }
    }

    /// 派发并清空暂存的外部移动确认批次。
    pub(in crate::app) fn flush_pending_external_move(&mut self) {
        let Some(pending) = self.panels.pending_external_move.take() else {
            return;
        };
        self.ask_move_with_restore(pending.paths, pending.dir, pending.restore);
    }

    /// 处理在 (`x`, `y`) 处放下的外部文件或目录 `path`，按 [`Self::path_drop_zone_for_paths`] 执行对应动作。
    pub(in crate::app) fn drop_file_at(&mut self, path: &Path, x: f32, y: f32) {
        self.clear_markdown_trigger();
        let saved_selection: Vec<PathBuf> = self
            .editor
            .workspace
            .as_ref()
            .map(|ws| {
                ws.rows()
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| ws.is_selected(*i))
                    .map(|(_, e)| e.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        let move_restore = super::tree_drag::MoveCancelRestore {
            temp_expanded: self.panels.file_hover_state.temp_expanded.clone(),
            saved_selection,
            saved_scroll: self.panels.file_hover_state.saved_scroll,
        };
        self.end_file_hover();
        let is_dir = plinth_backend::fs::is_dir(path);
        let is_image = !is_dir
            && plinth_backend::fs::is_file(path)
            && plinth_editor::paste::is_markdown_image(path);
        let zone = self.path_drop_zone_for_paths(&[path.to_path_buf()], x, y);
        let into = match zone {
            DropZone::Forbidden(reason) => {
                self.flash(reason.message());
                return;
            }
            DropZone::Locate(target) => {
                self.reveal_tree_target(&target);
                return;
            }
            DropZone::NotebookSwitch => {
                self.open_folder(path);
                return;
            }
            DropZone::EmbedImage | DropZone::InsertLink => {
                self.insert_dropped_file_link(path);
                return;
            }
            DropZone::Tree(dir, TreeDropOp::Move) => {
                let canon =
                    plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                if self.window.handle.is_some() && self.link.proxy.is_some() {
                    self.queue_external_move(canon, dir, move_restore);
                } else {
                    self.ask_move_with_restore(vec![canon], dir, move_restore);
                }
                return;
            }
            DropZone::Tree(dir, TreeDropOp::Copy) => {
                if self.writing_workspace() || !is_dir {
                    let canon = plinth_config::files::canonicalize(path)
                        .unwrap_or_else(|_| path.to_path_buf());
                    self.copy_entries_into(vec![canon], dir);
                    return;
                }
                Some(dir)
            }
            DropZone::Terminal => {
                self.drop_path_on_terminal(path);
                return;
            }
            DropZone::Open(Some(PaneDrop {
                pane,
                edge: Some(edge),
            })) if plinth_backend::fs::is_file(path) => {
                self.open_dropped_in_split(path, pane, edge);
                self.note_opened_file(path);
                return;
            }
            DropZone::Open(drop) => {
                if let Some(drop) = drop {
                    self.focus_pane(drop.pane);
                }
                if !is_dir
                    && !is_image
                    && plinth_backend::fs::is_file(path)
                    && drop.is_none_or(|d| d.edge.is_none())
                    && self.can_embed_dropped_image()
                    && self.effective_drop_file_action() == plinth_config::DropFileAction::Ask
                {
                    self.ask_drop_file_action(path);
                    return;
                }
                None
            }
        };
        self.drop_folder(path, into);
    }

    /// 按落点处理放下的 `path`：`into` 是文件树上的目标目录，为 `None` 时落在编辑区。
    ///
    /// 落在编辑区时打开它。落在文件树上时复制进目标目录；已在目标目录中时不复制，只在树中
    /// 选中它。
    pub(in crate::app) fn drop_plain(&mut self, path: &Path, into: Option<PathBuf>) {
        let Some(dir) = into else {
            let is_dir = self.is_folder(path);
            if !is_dir {
                let canon =
                    plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                if self
                    .editor
                    .root()
                    .is_none_or(|root| !canon.starts_with(root))
                    && let Some(ws_root) = self.state.recorded_workspace_for(path)
                {
                    if let Some(key) = self.link.shared.window_with(&ws_root, self.link.key) {
                        self.link
                            .shared
                            .request(crate::plinth::Request::OpenFileIn(key, path.to_path_buf()));
                        return;
                    }
                    if self.writing_workspace() {
                        let target = crate::cli::Target {
                            path: path.to_path_buf(),
                            line: None,
                            col: None,
                        };
                        if self.switch_folder_for(&ws_root, &[target]) {
                            return;
                        }
                    }
                }
            }
            self.open_path(path);
            if self.writing_workspace() {
                self.when_loaded(|app| {
                    if app.editor.active().is_some_and(|doc| {
                        doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                            && doc.preview_mode() != plinth_editor::PreviewMode::Preview
                    }) {
                        app.set_preview_mode(plinth_editor::PreviewMode::Preview);
                    }
                });
            }
            self.note_opened_file(path);
            if self.editor.workspace.is_none() && self.panels.sidebar.visible {
                self.set_sidebar(false);
            }
            return;
        };
        // 文件树里的路径是规范化的（例如 `/private/var` 而不是 `/var`），比较之前先规范化。
        let path = &plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());

        let Some(ws) = self.editor.workspace.as_mut() else {
            return;
        };
        if path.parent() != Some(dir.as_path()) {
            self.copy_entries_into(vec![path.to_path_buf()], dir);
            return;
        }
        ws.reveal(path);
        self.panels.tree.motion = None;
        self.focus = Focus::Tree;
        if let Some(index) = ws.selected {
            self.scroll_tree_to(index, false);
        }
        self.relayout();
        self.request_redraw();
    }
}

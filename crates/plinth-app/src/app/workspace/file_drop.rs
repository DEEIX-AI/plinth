//! 处理从系统文件管理器等来源拖入窗口的文件和目录。
//!
//! 拖动经过窗口时标出松手后的落点：拖目录到笔记侧栏会切换工作区，普通文件树接收副本，落在终端上时输入转义
//! 后的路径，落在其他位置（编辑区等）时打开。
//!
//! 系统只在拖入窗口、拖出窗口和松手时各通知一次（`HoveredFile`、`HoveredFileCancelled`、
//! `DroppedFile`），拖动移动过程中既没有通知也没有鼠标移动事件。经过窗口期间按 [`POLL`] 的间隔
//! 查询鼠标位置，落点随之更新。

use std::path::{Path, PathBuf};
use web_time::{Duration, Instant};

use super::*;

/// 拖动文件经过窗口时查询鼠标位置的间隔。
///
/// 取 16 667 µs，即 60 Hz 的一帧；系统在拖动期间不发送鼠标移动事件，落点更新频率不能低于帧率。
const POLL: Duration = Duration::from_micros(16_667);

/// 拖入窗口的文件或目录此刻松手时的落点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropZone {
    /// 文件树中的目录：文件复制进去。
    Tree(PathBuf),
    /// 我的文档：打开这个目录并切换工作区，不复制。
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
            Some(dir) => DropZone::Tree(dir),
            None => DropZone::Open((self.pane_drop_at((x, y))).map(|(pane, edge)| PaneDrop {
                pane: pane.id,
                edge,
            })),
        }
    }

    fn should_insert_dropped_file_link(&self) -> bool {
        self.pointer.modifiers.alt_key()
            || self.pointer.modifiers.shift_key()
            || self.config.markdown_drop_file_action
                == Some(plinth_config::DropFileAction::InsertLink)
    }

    fn path_drop_zone(&self, x: f32, y: f32, directory: bool, image: bool) -> DropZone {
        if self.terminal_takes_drop(x, y) {
            return DropZone::Terminal;
        }
        if self.writing_workspace() {
            if directory {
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

    /// 拖动中的落点（见 [`DropZone`]），绘制时据此铺底色；没有拖动时为 `None`。
    pub(crate) fn file_hover(&self) -> Option<&DropZone> {
        self.panels.file_hover.as_ref()
    }

    /// 文件或目录拖入了窗口（`HoveredFile`；同时拖动多项时每项触发一次）：开始跟踪落点。
    pub(in crate::app) fn hover_file(&mut self, path: &Path) {
        self.panels.file_hover_directory |=
            self.writing_workspace() && plinth_backend::fs::is_dir(path);
        self.panels.file_hover_image |=
            plinth_backend::fs::is_file(path) && plinth_editor::paste::is_markdown_image(path);
        self.panes.dropped_into = None;
        // 从 Plinth 拖出的文件不放回 Plinth 的窗口，不标出落点。
        #[cfg(target_os = "macos")]
        if crate::macos::dragging_out() {
            return;
        }
        self.update_file_hover();
    }

    /// 拖出了窗口或松了手：不再标出落点。
    pub(in crate::app) fn end_file_hover(&mut self) {
        self.panels.file_hover_directory = false;
        self.panels.file_hover_image = false;
        if self.panels.file_hover.take().is_some() {
            self.request_redraw();
        }
    }

    /// 拖动文件经过窗口时，按 [`POLL`] 的间隔查询鼠标位置并更新落点，返回下一次查询的时刻；
    /// 没有拖动时返回 `None`。
    pub(in crate::app) fn file_hover_tick(&mut self, now: Instant) -> Option<Instant> {
        self.panels.file_hover.as_ref()?;
        self.update_file_hover();
        Some(now + POLL)
    }

    /// 按鼠标当前位置重新计算落点，落点变化时才请求重绘。
    fn update_file_hover(&mut self) {
        let (x, y) = self.drop_point();
        let zone = Some(self.path_drop_zone(
            x,
            y,
            self.panels.file_hover_directory,
            self.panels.file_hover_image,
        ));
        if zone != self.panels.file_hover {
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

    /// 配置为「每次询问」且向 Markdown 正文拖入普通文件时，弹窗让用户选择插入相对链接或打开文件。
    fn ask_drop_file_action(&mut self, path: &Path) {
        use crate::app::lifecycle::alert::AlertButton;
        use plinth_i18n::t;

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

    /// 处理在 (`x`, `y`) 处放下的外部文件或目录 `path`，按 [`Self::drop_zone`] 的结果选择处理方式。
    ///
    /// 可以加为附加目录的目录先按设置询问或添加（见 [`App::drop_folder`]）。
    pub(in crate::app) fn drop_file_at(&mut self, path: &Path, x: f32, y: f32) {
        self.clear_markdown_trigger();
        self.end_file_hover();
        let is_dir = plinth_backend::fs::is_dir(path);
        let is_image = !is_dir
            && plinth_backend::fs::is_file(path)
            && plinth_editor::paste::is_markdown_image(path);
        let into = match self.path_drop_zone(x, y, self.writing_workspace() && is_dir, is_image) {
            DropZone::NotebookSwitch => {
                self.open_folder(path);
                return;
            }
            DropZone::EmbedImage | DropZone::InsertLink => {
                self.insert_dropped_file_link(path);
                return;
            }
            DropZone::Tree(dir) => Some(dir),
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
                if self.active_is_markdown() && self.outline_view_available() {
                    self.open_sidebar_outline_for_markdown();
                }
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
                    && self.config.markdown_drop_file_action
                        == Some(plinth_config::DropFileAction::Ask)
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
            if !is_dir && self.active_is_markdown() && self.outline_view_available() {
                self.open_sidebar_outline_for_markdown();
            } else if self.editor.workspace.is_none() && self.panels.sidebar.visible {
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

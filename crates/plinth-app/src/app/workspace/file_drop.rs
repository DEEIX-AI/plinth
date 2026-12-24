//! 处理从系统文件管理器等来源拖入窗口的文件和目录。
//!
//! 拖动经过窗口时标出落点：文件树上标出目标目录及其已展开的子行，终端上标出终端面板，
//! 编辑区上标出目标窗格或四条边拆分出的新窗格；目录拖入任意位置均经由 [`App::drop_folder`]
//! 询问添加为附加目录、打开或复制。
//!
//! 系统只在拖入窗口、拖出窗口和松手时各通知一次（`HoveredFile`、`HoveredFileCancelled`、
//! `DroppedFile`），拖动移动过程中既没有通知也没有鼠标移动事件。经过窗口期间按 [`POLL`] 的间隔
//! 查询鼠标位置，落点随之更新。

use std::path::{Path, PathBuf};
use web_time::{Duration, Instant};

use plinth_i18n::t;

use super::*;

/// 拖动文件经过窗口时查询鼠标位置的间隔。
///
/// 取 16 667 µs，即 60 Hz 的一帧；系统在拖动期间不发送鼠标移动事件，落点更新频率不能低于帧率。
const POLL: Duration = Duration::from_micros(16_667);

/// 拖入窗口的文件或目录此刻松手时的落点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropZone {
    /// 文件树中的目录：文件复制进去，目录询问添加为附加目录或复制进去。
    Tree(PathBuf),
    /// 将图片嵌入目标窗格正在编辑的 Markdown 笔记中。
    EmbedImage,
    /// 将非图片文件作为相对路径 Markdown 链接插入目标窗格正在编辑的 Markdown 笔记中。
    InsertLink,
    /// 终端：输入转义过的路径。
    Terminal,
    /// 其他位置：文件在编辑区打开，目录询问添加为附加目录或打开。落在编辑区里时记着落点所在的
    /// 窗格，以及贴近的那条边（文件在那一侧拆出的新窗格里打开）。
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

    /// 指定窗格（`None` 表示前台窗格）当前是否可以将拖入的图片或文件链接插入编辑中的 Markdown 笔记。
    fn pane_can_embed_dropped_image(&self, pane: Option<plinth_editor::panes::PaneId>) -> bool {
        let doc = match pane {
            Some(id) if id != self.editor.panes.focused => self
                .editor
                .panes
                .others
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| p.active)
                .and_then(|doc_id| self.editor.document(doc_id)),
            _ => self.editor.active(),
        };
        doc.is_some_and(|doc| {
            doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                && doc.diff.is_none()
                && doc.edits_text()
        })
    }

    fn should_insert_dropped_file_link(&self) -> bool {
        let mods = self.live_modifiers();
        mods.alt_key()
            || mods.shift_key()
            || self.effective_drop_file_action() == plinth_config::DropFileAction::InsertLink
    }

    /// 返回在 (`x`, `y`) 处松手时拖入的文件或目录的落点。
    ///
    /// 文件树显示搜索面板、平铺列表或侧栏收起时，落在侧栏位置上也算打开。
    #[cfg(all(test, unix, feature = "experimental-modules"))]
    pub(in crate::app) fn drop_zone(&self, x: f32, y: f32) -> DropZone {
        if self.terminal_takes_drop(x, y) {
            return DropZone::Terminal;
        }
        let on_tree = self.panels.sidebar.view == SidebarView::Files
            && !self.sidebar_flat_list()
            && self.layout.sidebar.right() > 0.0;
        match on_tree.then(|| self.tree_dir_at(x, y)).flatten() {
            Some(dir) => DropZone::Tree(dir),
            None => DropZone::Open((self.pane_drop_at((x, y))).map(|(pane, edge)| PaneDrop {
                pane: pane.id,
                edge,
            })),
        }
    }

    /// 根据待拖入的路径集合与窗口坐标 (`x`, `y`) 判定落点。
    pub(in crate::app) fn path_drop_zone_for_paths(
        &self,
        paths: &[PathBuf],
        x: f32,
        y: f32,
    ) -> DropZone {
        if self.terminal_takes_drop(x, y) {
            return DropZone::Terminal;
        }
        let on_tree = self.panels.sidebar.view == SidebarView::Files
            && !self.sidebar_flat_list()
            && self.layout.sidebar.right() > 0.0;
        if on_tree && let Some(dir) = self.tree_dir_at(x, y) {
            return DropZone::Tree(dir);
        }
        let directory = paths.iter().any(plinth_backend::fs::is_dir);
        if directory {
            return DropZone::Open(None);
        }
        let hit = self.pane_drop_at((x, y));
        let pane_drop = hit.map(|(pane, raw_edge)| PaneDrop {
            pane: pane.id,
            edge: if self.has_splittable_tab() {
                raw_edge
            } else {
                None
            },
        });
        let in_pane_body = hit.is_some_and(|(pane, _)| y >= pane.editor.y);
        if in_pane_body
            && pane_drop.is_none_or(|d| d.edge.is_none())
            && self.pane_can_embed_dropped_image(pane_drop.map(|d| d.pane))
        {
            let image = !paths.is_empty()
                && paths.iter().all(|p| {
                    plinth_backend::fs::is_file(p) && plinth_editor::paste::is_markdown_image(p)
                });
            if image {
                return DropZone::EmbedImage;
            }
            if self.should_insert_dropped_file_link() {
                return DropZone::InsertLink;
            }
        }
        DropZone::Open(pane_drop)
    }

    /// 拖动中的落点（见 [`DropZone`]），绘制时据此铺底色；没有拖动时为 `None`。
    pub(crate) fn file_hover(&self) -> Option<&DropZone> {
        self.panels.file_hover.as_ref()
    }

    /// 文件或目录拖入了窗口（`HoveredFile`；同时拖动多项时每项触发一次）：开始跟踪落点。
    pub(in crate::app) fn hover_file(&mut self, path: &Path) {
        self.panes.dropped_into = None;
        // 从 Plinth 拖出的文件不放回 Plinth 的窗口，不标出落点也不记入悬停路径。
        #[cfg(target_os = "macos")]
        if crate::macos::dragging_out() {
            return;
        }
        let owned = path.to_path_buf();
        if !self.panels.file_hover_paths.contains(&owned) {
            self.panels.file_hover_paths.push(owned);
        }
        self.update_file_hover();
    }

    /// 拖出了窗口或松了手：不再标出落点。
    pub(in crate::app) fn end_file_hover(&mut self) {
        self.panels.file_hover_paths.clear();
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
    pub(in crate::app) fn update_file_hover(&mut self) {
        let (x, y) = self.drop_point();
        let zone = Some(self.path_drop_zone_for_paths(&self.panels.file_hover_paths, x, y));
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
        #[cfg(target_os = "macos")]
        if crate::macos::dragging_out() {
            self.end_file_hover();
            return;
        }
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

        let name = plinth_editor::display_name(path);
        let message = t!("workspace-drop-file-ask", name = name.as_ref());
        let detail = t!("workspace-drop-file-ask-detail");
        let buttons = vec![
            AlertButton::new(t!("workspace-drop-file-insert-link")),
            AlertButton::new(t!("workspace-drop-file-open")),
            AlertButton::cancel(t!("common-cancel")),
        ];
        let asked = self
            .panels
            .project_markdown
            .drop_file_action
            .is_none()
            .then(|| (t!("workspace-tree-dont-ask"), false));
        let target = path.to_path_buf();
        self.show_alert(&message, detail, buttons, asked, move |index, never| {
            let action = match index {
                0 => DroppedFileAction::InsertLink,
                1 => DroppedFileAction::Open,
                _ => return None,
            };
            Some(UserEvent::WorkspaceTransfer(
                crate::app::WorkspaceTransferEvent::DropFileChoice {
                    path: target.clone(),
                    action,
                    ask: AskAgain::from_dont_ask(never),
                },
            ))
        });
    }

    /// 处理用户对拖入普通文件询问框做出的选择。
    pub(in crate::app) fn finish_drop_file_choice(
        &mut self,
        path: &Path,
        action: DroppedFileAction,
        ask: AskAgain,
    ) {
        let insert_link = action == DroppedFileAction::InsertLink;
        let remember = ask.suppress_future();
        if remember && self.panels.project_markdown.drop_file_action.is_none() {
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

    /// 处理在 (`x`, `y`) 处放下的外部文件或目录 `path`，按 [`Self::path_drop_zone_for_paths`] 执行对应动作。
    ///
    /// 可以加为附加目录的目录先按设置询问或添加（见 [`App::drop_folder`]）。
    pub(in crate::app) fn drop_file_at(&mut self, path: &Path, x: f32, y: f32) {
        self.clear_markdown_trigger();
        self.end_file_hover();
        let is_dir = plinth_backend::fs::is_dir(path);
        // 同一批外部多文件放下时，后续文件统一在首个文件落下的窗格中新建标签，避免拆分后坐标变化或原地覆盖。
        if !is_dir
            && plinth_backend::fs::is_file(path)
            && let Some(into) = self.panes.dropped_into.filter(|&p| self.has_pane(p))
        {
            self.focus_pane(into);
            self.open_external_file(path, true);
            self.note_opened_file(path);
            return;
        }
        let is_image = !is_dir
            && plinth_backend::fs::is_file(path)
            && plinth_editor::paste::is_markdown_image(path);
        let zone = self.path_drop_zone_for_paths(&[path.to_path_buf()], x, y);
        let into = match zone {
            DropZone::Tree(dir) => Some(dir),
            DropZone::Terminal => {
                self.drop_path_on_terminal(path);
                return;
            }
            DropZone::EmbedImage | DropZone::InsertLink => {
                if let Some((pane, _)) = self.pane_drop_at((x, y)) {
                    self.focus_pane(pane.id);
                }
                self.insert_dropped_file_link(path);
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
                    && self.pane_can_embed_dropped_image(drop.map(|d| d.pane))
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
            if self.is_folder(path) {
                self.open_folder(path);
                return;
            }
            if !self.window.standalone_doc {
                let canon =
                    plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                if self
                    .editor
                    .workspace
                    .as_ref()
                    .is_none_or(|ws| ws.folder_of(&canon).is_none())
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
            self.open_external_file(path, false);
            self.note_opened_file(path);
            self.panes.dropped_into = Some(self.editor.panes.focused);
            if self.editor.workspace.is_none()
                && !self.window.standalone_doc
                && self.panels.sidebar.visible
            {
                self.set_sidebar(false);
            }
            return;
        };
        // 文件树里的路径是规范化的（例如 `/private/var` 而不是 `/var`），比较之前先规范化。
        let canon = plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let canon_dir = plinth_config::files::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if self.is_folder(&canon) && canon_dir.starts_with(&canon) && canon_dir != canon {
            self.notify(
                NoticeKind::Error,
                t!(
                    "workspace-tree-move-failed",
                    name = plinth_editor::display_name(&canon),
                    error = t!("workspace-tree-move-into-itself")
                ),
            );
            return;
        }
        let Some(ws) = self.editor.workspace.as_mut() else {
            return;
        };
        if canon.parent() != Some(canon_dir.as_path()) && canon != canon_dir {
            self.copy_entries_into(vec![canon], dir);
            return;
        }
        ws.reveal(&canon);
        self.panels.tree.motion = None;
        self.focus = Focus::Tree;
        if let Some(index) = ws.selected {
            self.scroll_tree_to(index, false);
        }
        self.relayout();
        self.request_redraw();
    }
}

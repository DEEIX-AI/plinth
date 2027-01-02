//! 文件的打开与保存、标签的切换与多选，以及无法打开的文件在编辑区给出的操作。
//!
//! 系统文件面板由 [`Pick`] 描述用途，[`App::pick`] 弹出，选择结果经事件循环回到
//! [`App::on_picked`]。保存有界面线程与后台两条路径，后台保存见 `background_save.rs`。

use std::collections::VecDeque;
use std::io;

use web_time::{Duration, Instant};

use plinth_editor::{Document, SaveConfirmation};
use plinth_i18n::t;

use super::*;
use crate::system;

mod naming;
mod pick;
mod picker;
pub use picker::PickEvent;

#[cfg(test)]
pub(crate) use naming::suggested_markdown_stem;

/// 只有浏览中的标签可以原地替换。保存和撤销都不代表用户已结束编辑。
fn can_replace_tab(doc: &Document) -> bool {
    !doc.is_pinned()
        && !doc.is_dirty()
        && !doc.history.has_changes()
        && !doc.in_conflict()
        && !doc.is_deleted_on_disk()
}

/// Original files only follow idle time. Recovery copies have their own bounded timer.
#[derive(Debug)]
struct PendingSave {
    draft: SaveConfirmation,
    /// None after an attempt. A failed revision must not start a retry loop.
    last_edit: Option<Instant>,
    /// Cleared after each scan so closed and clean documents can be dropped in one pass.
    seen: bool,
}

impl PendingSave {
    fn new(doc: &Document, now: Instant) -> Self {
        Self {
            draft: doc.save_confirmation(),
            last_edit: Some(now),
            seen: false,
        }
    }

    fn observe(&mut self, doc: &Document, now: Instant) -> Option<Instant> {
        self.seen = true;
        if !self.draft.matches(doc) {
            self.draft = doc.save_confirmation();
            self.last_edit = Some(now);
        }
        self.last_edit
    }
}

#[derive(Debug, Default)]
pub(crate) struct AutoSaveWatch {
    in_editor: bool,
    pending: HashMap<DocumentId, PendingSave>,
    /// A real focus change while the IME still owns the next edit.
    deferred_focus: Option<DocumentId>,
}

impl AutoSaveWatch {
    pub(in crate::app) fn forget(&mut self, id: DocumentId) {
        self.pending.remove(&id);
        if self.deferred_focus == Some(id) {
            self.deferred_focus = None;
        }
    }
}

/// A batch keeps the workspace's saves in sequence until background writes release the lock.
#[derive(Default)]
pub(in crate::app) struct SaveBatch {
    files: VecDeque<DocumentId>,
    conflicts: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum SaveMode {
    Sync,
    Background,
    Recreate,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct SaveReport {
    pub(super) quiet: bool,
    pub(super) edited: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub(in crate::app) struct OpenTabOptions {
    pub(in crate::app) preview: bool,
    pub(in crate::app) force_new_tab: bool,
}

impl OpenTabOptions {
    pub(in crate::app) const NEW_TAB: Self = Self {
        preview: false,
        force_new_tab: true,
    };

    pub(in crate::app) const fn preview(preview: bool) -> Self {
        Self {
            preview,
            force_new_tab: false,
        }
    }

    pub(in crate::app) const fn force_new_tab(force_new_tab: bool) -> Self {
        Self {
            preview: false,
            force_new_tab,
        }
    }
}

/// Desktop-only system file dialog kinds gated behind `not(target_arch = "wasm32")`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub enum DesktopPick {
    /// Keep the exported theme fixed while the save dialog is open.
    ExportTheme(std::sync::Arc<str>),
    /// Install a local theme package manifest.
    InstallTheme,
    /// Create a new project directory at the selected path.
    CreateExtension(plinth_plugin::Starter),
    /// Choose a plugin directory or ZIP archive. Updates bind to the existing package ID.
    PluginPackage {
        /// Existing plugin ID when updating; `None` for new installs.
        target: Option<String>,
        /// Choose a folder when `true`, or a ZIP file when `false`.
        folder: bool,
    },
    /// Import local font faces or a font ZIP archive into the private font library.
    ImportFonts,
    /// Export a document to the given target format and save path.
    Export(crate::app::export::ExportFormat, DocumentId),
    /// Export an arbitrary Markdown file path in the tree to the given target format and save path.
    ExportPath(crate::app::export::ExportFormat, PathBuf),
    /// Import notes from a file, archive, or folder using the specified importer mode.
    Import(crate::app::import::ImportFormat),
    /// Choose a parent folder and run a new preflight.
    ImportTarget(Box<crate::app::import::ImportRequest>),
    /// Choose a destination directory for moving selected files or folders.
    MoveTo(Vec<PathBuf>),
    /// Choose a directory to add to the common folders and sync list.
    AddSyncFolder,
    /// Choose the directory for the default file location setting.
    DefaultFileLocation,
    /// A native directory selection belonging to one image settings request.
    ImageFolder(u64),
}

#[cfg(not(target_arch = "wasm32"))]
impl From<DesktopPick> for Pick {
    fn from(kind: DesktopPick) -> Self {
        Self::Desktop(kind)
    }
}

/// 系统文件对话框的用途。
#[derive(Debug, Clone)]
pub enum Pick {
    /// 可选择文件和目录（`⌘O`）。
    Open,
    /// 只能选择目录。
    OpenFolder,
    /// 把文档另存为，参数为要保存的文档。
    SaveAs(DocumentId),
    /// 选择要加为附加目录的目录。
    AddFolder,
    /// Desktop-only native picker kinds.
    #[cfg(not(target_arch = "wasm32"))]
    Desktop(DesktopPick),
    /// 在 Markdown 文档中插入图片或媒体文件。
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; not called on wasm32")
    )]
    InsertImage(DocumentId),
    /// 在 Markdown 文档中附加任意文件。
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "desktop-only; not called on wasm32")
    )]
    AttachFile(DocumentId),
}

/// 无法打开的文件在编辑区中给出的操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceholderAction {
    /// 以文本方式打开二进制文件，只读。
    OpenAsText,
    /// 读取失败时重试。
    Retry,
    /// 用系统默认应用打开。
    OpenWithDefaultApp,
    /// 在系统文件管理器中显示。
    Reveal,
    /// SVG 预览无法绘制时切回源代码。
    ShowSource,
    /// 阅读标签的内容未能取回时，在浏览器中查看。
    OpenInBrowser,
}

/// 一个标签在标签栏上的位置，绘制时记录，点击时使用。
#[derive(Debug, Clone, Copy)]
pub struct TabHit {
    /// 标签在 `documents` 中的下标。
    pub index: usize,
    /// 标签的矩形（窗口坐标，逻辑像素）。
    pub tab: Rect,
    /// 关闭按钮的矩形（窗口坐标，逻辑像素）。
    pub close: Rect,
}

/// 标签栏的滚动位置，以及绘制时记录的几何信息，供点击和滚轮使用。
#[derive(Debug, Default)]
pub struct TabBar {
    /// 标签的可见范围；放不下全部标签时，右侧为新建按钮和「⌄」留出位置。
    pub view: Rect,
    /// 新建按钮的矩形。
    pub new_tab: Rect,
    /// 放不下全部标签时最右端的「⌄」按钮，点击后列出全部标签；放得下时为 `None`。
    pub list: Option<Rect>,
    /// 全部标签排开的总宽度（逻辑像素）。
    pub content: f32,
    /// 每个标签的宽度（逻辑像素），顺序与标签一致。
    pub widths: Vec<f32>,
    /// 用鼠标关闭标签时锁定的宽度：关掉的标签的下标和宽度。
    ///
    /// 标签宽度贴合文件名，关掉一个以后右边的标签移过来，它的关闭按钮一般不在鼠标下面。锁定期间
    /// 移到该下标上的标签暂用被关闭标签的宽度，关闭按钮正好在鼠标下面，可以继续关闭；
    /// 鼠标离开顶栏后解除。
    pub width_lock: Option<(usize, f32)>,
    /// 横向滚动位置（逻辑像素）。
    pub scroll: f32,
    /// 上次滚入可见范围的标签。
    ///
    /// 当前标签变化时才自动滚动，避免打断手动滚动；刚打开的标签展开完成后才记入。
    pub revealed: Option<DocumentId>,
    /// 按住的标签的拖动状态。
    pub drag: Option<TabDrag>,
    /// 本次标签拖动开始前的文档顺序，用于 `Esc` 取消时无损还原。
    pub(crate) drag_initial_order: Vec<DocumentId>,
    /// 本次标签拖动开始前的活动文档，用于 `Esc` 取消时还原。
    pub(crate) drag_initial_active: Option<DocumentId>,
    /// 当前向另一个窗口发送过的远端悬停目标窗口键（离开或结束拖放时用于发送清理请求）。
    pub(crate) remote_hover_target: Option<crate::plinth::WindowKey>,
    /// 其他窗口拖着标签悬停到本窗口时的实时落点预览。
    pub(crate) remote_tab_drop: Option<RemoteTabDrop>,
    /// 正在滑动的标签。
    pub slides: Vec<TabSlide>,
    /// 刚关掉、正在原地淡出的标签（右边的标签同时滑过来补上它的位置）。
    pub closing: Vec<TabGhost>,
    /// 上一帧有哪些标签（`None`：还没画过）：多出来的一个是刚打开的，从零宽过渡到原宽并淡入。
    pub known: Option<Vec<DocumentId>>,
    /// 刚打开、正在展开的标签。
    pub opening: Vec<(DocumentId, crate::app::animation::Clock)>,
    /// `⌘` 单击、`⇧` 单击选中的各个标签。
    ///
    /// 当前标签在其中、且不止一个时才算多选（见
    /// `App::tab_selection`）：通过其他方式切换到别的标签后不再计入。
    pub marked: Vec<DocumentId>,
    /// 按 `⇧` 扩展选区时的起点。
    pub anchor: Option<DocumentId>,
}

/// 其他窗口拖着标签经过本窗口时的实时落点预览。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RemoteTabDrop {
    pub from: crate::plinth::WindowKey,
    pub pane: plinth_editor::panes::PaneId,
    pub area: Rect,
    pub in_tabs: bool,
    pub count: usize,
    pub copy: bool,
}

/// 刚关闭的一个标签：内容在原位淡出，之后宽度收起，右侧的标签滑入（`App::animate_tab_close`）。
#[derive(Debug, Clone)]
pub struct TabGhost {
    /// 原来的左边在全部标签里的横坐标（从第一个标签的左边起算，逻辑像素）。
    pub left: f32,
    /// 原来的宽度。
    pub width: f32,
    /// 标签上的名字。
    pub name: String,
    /// 画图标用的文件名。
    pub icon: String,
    /// 关掉时是当前标签（凸起的底色跟着淡出）。
    pub active: bool,
    /// 内容淡出的时钟。
    pub fade: crate::app::animation::Clock,
    /// 宽度收起的时钟，在 `fade` 结束时开始。
    pub clock: crate::app::animation::Clock,
}

impl TabBar {
    /// 返回最大横向滚动位置（逻辑像素）：全部标签的总宽度超出可见范围的部分。
    pub fn max_scroll(&self) -> f32 {
        (self.content - self.view.w).max(0.0)
    }
}

impl App {
    /// 返回坐标 (`x`, `y`) 处的标签下标，以及该点是否在该标签的关闭按钮上。
    ///
    /// 不在任何标签上时返回 `None`。关闭按钮的判定范围向四周各扩大 2 逻辑像素。
    pub(in crate::app) fn tab_at(&self, x: f32, y: f32) -> Option<(usize, bool)> {
        if !self.tabs.view.contains(x, y) {
            return None;
        }

        // 被拖动的标签最后绘制、压在其他标签之上，因此从后向前查找，先判断被拖动的标签。
        let hit = self.hits.tabs.iter().rev().find(|h| h.tab.contains(x, y))?;
        let on_close =
            hit.close.w > 0.0 && hit.close.h > 0.0 && hit.close.inset(-2.0, -2.0).contains(x, y);
        Some((hit.index, on_close))
    }

    /// 打开文件或目录 `path`（拖入窗口的，或在「打开」面板中选择的）。
    ///
    /// 文件总会打开一个标签，无法打开的在编辑区中说明原因；只打开该文件，还没有打开目录时
    /// 不把它所在的目录当作项目打开（那可能是「下载」或主目录）。目录见 [`Self::open_folder`]。
    /// 文件在预览标签中时，该标签成为普通标签。
    pub(crate) fn open_path(&mut self, path: &Path) {
        self.open_file(path, false);
    }

    /// 从窗口外打开了文件 `path`（命令行、文件管理器、程序坞、拖入、「打开」面板）：记入最近
    /// 打开的文件；目录不记。
    pub(in crate::app) fn note_opened_file(&mut self, path: &Path) {
        let path = plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if self.is_folder(&path) || !self.may_be_file(&path) {
            return;
        }
        self.remember_recent_file(&path);
    }

    /// 在预览标签中打开文件 `path`。
    ///
    /// 文件已打开时切换到其标签；否则替换现有的预览标签，没有预览标签时新建一个。
    pub(in crate::app) fn preview_path(&mut self, path: &Path) {
        self.open_file(path, true);
    }

    /// 设置中是否启用了预览标签（`tree.previewOnClick`）。
    pub(in crate::app) fn preview_on_click(&self) -> bool {
        self.config.preview_on_click == Some(true)
    }

    /// 返回预览标签的序号；未启用预览标签、预览标签已关闭或已修改时为 `None`。
    ///
    /// 修改过（有可撤销或重做的修改）的预览标签成为普通标签，撤销修改后仍是普通标签。
    pub(crate) fn preview_index(&self) -> Option<usize> {
        let id = self.preview_tab.filter(|_| self.preview_on_click())?;
        let index = self.editor.index_of(id)?;
        let doc = &self.editor.documents[index];
        can_replace_tab(doc).then_some(index)
    }

    /// 第 `index` 个标签是预览标签时，使其成为普通标签。
    pub(in crate::app) fn keep_tab(&mut self, index: usize) {
        if self.preview_index() == Some(index) {
            self.preview_tab = None;
            self.request_redraw();
        }
    }

    /// 返回 `path` 作为操作目标时的目录：目录取它自己，文件取所在的目录。
    pub(in crate::app) fn folder_of(&self, path: &Path) -> PathBuf {
        if self.is_folder(path) {
            path.to_path_buf()
        } else {
            path.parent().unwrap_or(path).to_path_buf()
        }
    }

    /// `path` 是否目录。
    pub(in crate::app) fn is_folder(&self, path: &Path) -> bool {
        plinth_backend::fs::is_dir(path)
    }

    /// `path` 是否可以当作文件打开。
    pub(in crate::app) fn may_be_file(&self, path: &Path) -> bool {
        plinth_backend::fs::is_file(path)
    }

    /// `path` 是否存在。
    pub(crate) fn may_exist(&self, path: &Path) -> bool {
        plinth_backend::fs::exists(path)
    }

    /// 终端输出中的路径 `path` 是否可以作为跳转的目标。
    pub(in crate::app) fn terminal_target(&self, path: &Path, _numbered: bool) -> bool {
        plinth_backend::fs::exists(path)
    }

    /// 打开文件或目录 `path`；`preview` 为真时在预览标签中打开文件（见 [`Self::preview_path`]）。
    pub(in crate::app) fn open_file(&mut self, path: &Path, preview: bool) -> bool {
        self.open_file_with(path, OpenTabOptions::preview(preview))
    }

    /// 拖入或从系统打开文件。新打开的 Markdown 沿用当前偏好的显示方式，已有标签保留编辑模式。
    pub(in crate::app) fn open_external_file(&mut self, path: &Path, force_new_tab: bool) {
        let preview_new = self.writing_workspace()
            && self
                .open_document(&plinth_editor::canonical_path(path))
                .is_none();
        if self.open_file_with(path, OpenTabOptions::force_new_tab(force_new_tab)) && preview_new {
            self.when_loaded(|app| {
                let preferred = app.preferred_markdown_mode();
                if app.editor.active().is_some_and(|doc| {
                    doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                        && doc.preview_mode() != preferred
                }) {
                    app.set_preview_mode(preferred);
                }
            });
        }
    }

    fn open_file_tab(&mut self, path: &Path) -> usize {
        let index = self.editor.open_tab(path);
        self.restore_file_lock(index);
        index
    }

    pub(in crate::app) fn restore_file_lock(&mut self, index: usize) {
        let doc = &mut self.editor.documents[index];
        if doc
            .path
            .as_ref()
            .is_some_and(|path| self.state.readonly_files.contains(path))
        {
            doc.set_locked(true);
        }
    }

    pub(in crate::app) fn open_file_with(&mut self, path: &Path, options: OpenTabOptions) -> bool {
        let OpenTabOptions {
            preview,
            force_new_tab,
        } = options;
        if self.is_folder(path) {
            self.open_folder(path);
            return true;
        }

        let previous = self.editor.active().map(|doc| doc.id);
        let writing = self.writing_workspace();
        let canonical = plinth_editor::canonical_path(path);
        if self.active_save_target().and_then(|doc| doc.path.as_ref()) != Some(&canonical) {
            self.auto_save_active();
        }
        if writing {
            let already_in_pane = self
                .editor
                .tabs()
                .iter()
                .any(|doc| doc.path.as_deref() == Some(canonical.as_path()));
            let replaceable = (!force_new_tab)
                .then(|| self.replaceable_active_tab())
                .flatten();
            let placeholder_to_drop = replaceable.and_then(|(index, id)| {
                matches!(
                    self.editor.documents[index].reading,
                    Some(plinth_editor::Reading::NewTab)
                )
                .then_some(id)
            });
            self.preview_tab = None;
            let count = self.editor.tab_count();
            let index = self.open_file_tab(path);
            let id = self.editor.documents[index].id;
            if already_in_pane {
                if let Some(drop_id) = placeholder_to_drop
                    && drop_id != id
                {
                    self.discard_tab(drop_id);
                }
            } else if let Some((old_idx, _)) = replaceable
                && self.editor.tab_count() > count
            {
                self.replace_preview_tab(old_idx, index);
            }
            self.load_or_recheck_active(previous);
            self.make_room_for_editor();
            self.focus = Focus::Editor;
            self.note_recent_file();
            self.relayout();
            self.reveal_active();
            self.announce_readonly();
            self.ensure_caret_visible();
            self.reset_blink();
            self.track_navigation();
            self.prepare_previews_after_switch(None);
            self.request_redraw();
            return true;
        }

        let pristine_untitled = (!force_new_tab)
            .then(|| {
                let already_open = self
                    .editor
                    .documents
                    .iter()
                    .any(|doc| doc.path.as_ref() == Some(&canonical));
                (!already_open)
                    .then(|| {
                        self.editor.active.filter(|&i| {
                            let doc = &self.editor.documents[i];
                            doc.path.is_none()
                                && can_replace_tab(doc)
                                && doc.text().rope().is_some_and(|r| r.len_chars() == 0)
                                && doc.reading.is_none()
                        })
                    })
                    .flatten()
            })
            .flatten();
        let replace = if pristine_untitled.is_some() {
            pristine_untitled
        } else {
            self.preview_index()
        };
        if !preview && pristine_untitled.is_none() && replace.is_none() {
            self.preview_tab = None;
        }
        let count = self.editor.tab_count();
        let index = self.open_file_tab(path);
        let id = self.editor.documents[index].id;
        if let Some(old) = pristine_untitled
            && self.editor.tab_count() > count
        {
            self.replace_preview_tab(old, index);
        } else if !preview {
            // 以其他方式打开预览标签中的文件时，该标签成为普通标签。
            if self.preview_tab == Some(id) {
                self.preview_tab = None;
            }
        } else if self.editor.tab_count() > count {
            if let Some(old) = replace {
                self.replace_preview_tab(old, index);
            }
            self.preview_tab = Some(id);
        }
        self.load_or_recheck_active(previous);

        self.make_room_for_editor();
        self.focus = Focus::Editor;
        self.note_recent_file();
        self.relayout();
        self.reveal_active();
        self.announce_readonly();
        self.ensure_caret_visible();
        self.reset_blink();
        self.track_navigation();
        self.prepare_previews_after_switch(None);
        self.request_redraw();
        true
    }

    /// 返回当前窗格中仍可被下一次浏览替换的活动标签（下标、文档编号）。
    pub(in crate::app) fn replaceable_active_tab(&self) -> Option<(usize, DocumentId)> {
        let index = self
            .editor
            .active
            .filter(|&i| i < self.editor.tab_count())?;
        let doc = &self.editor.documents[index];
        can_replace_tab(doc).then_some((index, doc.id))
    }

    /// 用新打开的第 `new` 个标签替换预览标签（第 `old` 个）：新标签移到原位置，原标签关闭，
    /// 不播放动画，不记入最近关闭的标签。
    pub(in crate::app) fn replace_preview_tab(&mut self, old: usize, new: usize) {
        let id = self.editor.documents[new].id;
        let replaced = self.editor.documents[old].id;
        self.editor.move_document(new, old);
        // 标签栏将新标签视为原标签，不播放打开动画。
        if let Some(known) = &mut self.tabs.known
            && let Some(slot) = known.iter_mut().find(|k| **k == replaced)
        {
            *slot = id;
        }
        self.discard_tab(replaced);
    }

    /// 在 `from`（文件或目录）移到 `to` 之后，同步更新各处的记录。
    ///
    /// 已打开的文档、`⌘P` 面板的最近文件、已关闭标签（`⇧⌘T`）的记录和后退前进历史都换成新路径；
    /// `⌘P` 的文件表只更新 `from` 和 `to` 这两项；全局搜索结果重新搜索。
    pub(in crate::app) fn paths_moved(&mut self, from: &Path, to: &Path) {
        self.relocate_history(from, to);
        self.refresh_moved_paths(from, to);
    }

    fn refresh_moved_paths(&mut self, from: &Path, to: &Path) {
        self.editor.moved(from, to);
        self.invalidate_flat_notes();
        let relocate = |path: &mut PathBuf| {
            if let Ok(rest) = path.strip_prefix(from) {
                *path = if rest.as_os_str().is_empty() {
                    to.to_path_buf()
                } else {
                    to.join(rest)
                };
            }
        };
        let pin_relocated = self
            .editor
            .workspace
            .as_mut()
            .is_some_and(|ws| ws.relocate_pinned_notes(from, to))
            || self
                .editor
                .workspace
                .as_ref()
                .is_some_and(|ws| ws.pinned_notes().iter().any(|pin| pin.starts_with(to)));
        self.history.files.iter_mut().for_each(relocate);
        if self
            .state
            .recent_files
            .iter()
            .any(|path| path.starts_with(from))
        {
            self.update_state(|state| state.recent_files.iter_mut().for_each(relocate));
        }
        self.history.closed.iter_mut().for_each(|entry| {
            if let super::ClosedTabContent::File(path) = &mut entry.content {
                relocate(path);
            }
        });
        self.jumps.navigation.relocate(from, to);
        self.relocate_workspace_references(from, to);
        if pin_relocated {
            self.sync_workspace_pins();
            self.remember_session();
        }
        let moved = vec![from.to_path_buf(), to.to_path_buf()];
        self.notebook_search_changed(false, &moved);
        self.picker_touched(moved);
        self.files_changed_under_results();
    }

    /// 别的窗口把 `from` 移到了 `to`（在那里粘贴了本窗口中剪切的文件）：更新打开的文件、
    /// 最近的文件和文件树。
    pub(crate) fn moved_elsewhere(&mut self, from: &Path, to: &Path) {
        // 发起移动的窗口已搬迁过历史，广播只刷新各窗口状态。
        self.refresh_moved_paths(from, to);
        if let Some(ws) = self.sidebar_tree_mut()
            && ws.refresh_paths(&[from.to_path_buf(), to.to_path_buf()])
        {
            self.relayout();
        }
        self.request_redraw();
    }

    /// Toggle the file lock without silently changing what stays locked on leaving read-only mode.
    pub(in crate::app) fn toggle_read_only(&mut self) {
        if self.editor.all_locked() {
            self.flash(t!("editor-readonly-all"));
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        match doc.unwritable_reason() {
            Some(reason) => self.flash(reason),
            None => self.set_read_only(doc.id, !doc.is_locked()),
        }
    }

    /// 把文档 `id` 设为只读（`on`）或恢复为可以编辑，并记入会话。
    pub(in crate::app) fn set_read_only(&mut self, id: DocumentId, on: bool) {
        let Some(doc) = self.editor.document_mut(id) else {
            return;
        };
        doc.set_locked(on);
        if let Some(path) = doc.path.clone() {
            self.update_preference(|state| state.set_file_readonly(path, on));
        } else {
            self.remember_session();
        }
        self.request_redraw();
    }

    /// Pin or unpin tab `id`, keeping pinned tabs grouped at the left of the active pane.
    pub(in crate::app) fn set_tab_pinned(&mut self, id: DocumentId, pinned: bool) {
        let Some(index) = self
            .editor
            .index_of(id)
            .filter(|&i| i < self.editor.tab_count())
        else {
            return;
        };
        if self.editor.documents[index].is_pinned() == pinned {
            return;
        }
        if pinned && self.preview_tab == Some(id) {
            self.preview_tab = None;
        }
        let pinned_before = self.editor.tabs().iter().filter(|d| d.is_pinned()).count();
        self.editor.documents[index].set_pinned(pinned);
        let target = if pinned {
            pinned_before
        } else {
            pinned_before.saturating_sub(1)
        };
        if index != target {
            self.editor.move_document(index, target);
        }
        self.tabs.widths.clear();
        if self.tabs.revealed == Some(id) {
            self.tabs.revealed = None;
        }
        self.remember_session();
        self.relayout();
        self.request_redraw();
    }

    /// 把窗口里的全部标签设为只读（`on`）或恢复，并记入会话。
    pub(in crate::app) fn set_read_only_all(&mut self, on: bool) {
        self.editor.set_all_locked(on);
        self.remember_session();
        self.request_redraw();
    }

    /// 当前文档只读时，在状态栏说明原因；无法打开的文件已在编辑区说明，不重复提示。
    pub(in crate::app) fn announce_readonly(&mut self) {
        if let Some(reason) = self
            .editor
            .active()
            // 尚未读取完成的文档不提示：读取完成后再判断（`loading.rs`）。
            .filter(|d| d.shows_text() && !d.is_pending())
            .and_then(|d| d.unwritable_reason())
        {
            self.flash(reason);
        }
    }

    /// 当前标签的编辑区是否显示文本（不是图片、无法打开的文件或 SVG、Markdown 的预览）。
    pub(in crate::app) fn active_shows_text(&self) -> bool {
        self.editor.active().is_some_and(|d| d.shows_text())
    }

    /// 执行无法打开的文件在编辑区中的按钮操作 `action`。
    pub(in crate::app) fn run_placeholder_action(&mut self, action: PlaceholderAction) {
        let Some(index) = self.editor.active else {
            return;
        };
        // 「更新日志」标签没有对应的文件：重新取回或在浏览器中查看。
        if self.is_release_notes_tab(index) {
            match action {
                PlaceholderAction::Retry => self.reload_release_notes(),
                PlaceholderAction::OpenInBrowser => self.open_release_notes_page(),
                _ => {}
            }
            return;
        }
        let Some(path) = self.editor.documents[index].path.clone() else {
            return;
        };

        match action {
            PlaceholderAction::ShowSource => self.toggle_preview(),
            PlaceholderAction::OpenAsText | PlaceholderAction::Retry => {
                let as_text = action == PlaceholderAction::OpenAsText;
                // 读好后由 `poll_loads` 换入标签并提示只读的原因。
                if self.editor.reopen(index, as_text) {
                    self.load_active_in_background();
                }
            }
            PlaceholderAction::OpenWithDefaultApp => {
                if let Err(e) = system::open_with_default_app(&path) {
                    self.notify(
                        NoticeKind::Error,
                        t!("workspace-open-default-app-failed", error = e.to_string()),
                    );
                }
            }
            PlaceholderAction::Reveal => self.reveal_in_file_manager(&path),
            PlaceholderAction::OpenInBrowser => {}
        }

        self.relayout();
        self.request_redraw();
    }

    /// 在系统文件管理器中显示 `path`；失败时提示原因。
    pub(in crate::app) fn reveal_in_file_manager(&mut self, path: &Path) {
        if let Err(e) = system::reveal_in_file_manager(path) {
            self.notify(
                NoticeKind::Error,
                t!(
                    "workspace-reveal-failed",
                    action = system::reveal_label(),
                    error = e.to_string()
                ),
            );
        }
    }

    /// 在外部终端中打开 `path`。
    ///
    /// 目录打开它自己，文件打开它所在的目录；`path` 为 `None`（没有选中项，也没有打开的文件）
    /// 时打开工作区的目录，没有工作区时打开环境变量 `HOME` 指定的主目录（未设置时为 `/`）。
    /// 终端程序由配置项 `terminal.external` 指定。基准测量和测试中不启动终端，只记录目录。
    pub(in crate::app) fn open_in_terminal(&mut self, path: Option<&Path>) {
        let dir = match path {
            Some(path) => self.folder_of(path),
            None => match self.editor.root() {
                Some(root) => root.to_path_buf(),
                None => system::home_dir().unwrap_or_else(|| PathBuf::from("/")),
            },
        };
        if self.open_in_builtin_terminal(&dir) {
            return;
        }
        if self.frame.bench.silent() || cfg!(test) {
            self.opened_terminal = Some(dir.clone());
            return;
        }
        if let Err(e) = system::open_terminal(&dir, self.config.external_terminal.as_deref()) {
            let app = self.config.external_terminal.as_deref();
            let app = app.unwrap_or(t!("workspace-terminal-app-fallback"));
            self.notify(
                NoticeKind::Error,
                t!(
                    "workspace-open-app-failed",
                    app = app,
                    error = e.to_string()
                ),
            );
        }
    }

    /// 在标签栏最右端的「⌄」下方弹出标签列表，菜单右端与按钮对齐；选择一项即切换到该标签。
    pub(in crate::app) fn open_tab_list_menu(&mut self) {
        use crate::app::input::context_menu::{MenuButton, MenuTarget, menu_below};
        let Some(list) = self.tabs.list else {
            return;
        };
        let (_, y) = menu_below(list);
        self.open_button_menu(MenuButton::TabList, MenuTarget::TabList, (list.right(), y));
    }

    /// 从文件树、窗格或标签栏切回的已加载文件可能错过通知。首次加载由 `poll_loads` 复核。
    pub(super) fn load_or_recheck_active(&mut self, previous: Option<DocumentId>) {
        self.finish_document_switch(previous);
        if let Some(doc) = self.editor.active()
            && !doc.is_pending()
            && previous != Some(doc.id)
            && let Some(path) = doc.path.clone()
        {
            self.sync_documents(Some(&[path]));
        }
        self.load_active_in_background();
    }

    /// 切换到第 `index` 个文档；它只在其他窗格里打开时先成为前台窗格的标签。下标超出范围时不
    /// 处理。
    pub(in crate::app) fn activate_tab(&mut self, index: usize) {
        if index >= self.editor.documents.len() {
            return;
        }
        let index = self.editor.bring(index);

        let previous = self.editor.active().map(|doc| doc.id);
        if self.editor.active != Some(index) {
            self.auto_save_active();
        }
        self.editor.active = Some(index);
        self.load_or_recheck_active(previous);
        self.make_room_for_editor();
        self.focus = Focus::Editor;
        self.note_recent_file();
        self.relayout();
        self.reveal_active();
        self.prepare_previews_after_switch(None);
        self.request_redraw();
    }

    /// 返回选中的标签，按标签顺序排列：多选时是 `TabBar::marked` 中仍然打开的标签，否则只含当前
    /// 标签；没有标签时为空。
    pub(crate) fn tab_selection(&self) -> Vec<DocumentId> {
        let active = self.editor.active().map(|d| d.id);
        let marked = &self.tabs.marked;
        if marked.len() > 1 && active.is_some_and(|a| marked.contains(&a)) {
            return self
                .editor
                .documents
                .iter()
                .map(|d| d.id)
                .filter(|id| marked.contains(id))
                .collect();
        }
        active.into_iter().collect()
    }

    /// 是否选中了不止一个标签。
    pub(crate) fn tabs_multi_selected(&self) -> bool {
        self.tab_selection().len() > 1
    }

    /// 把第 `index` 个标签加入或移出选区（`⌘` 单击）；加入时切到它，移出的是当前标签时切到选区里
    /// 剩下的最后一个。
    ///
    /// 只剩一个时不移出。
    pub(in crate::app) fn toggle_tab_selected(&mut self, index: usize) {
        let Some(id) = self.editor.documents.get(index).map(|d| d.id) else {
            return;
        };
        let mut marked = self.tab_selection();
        self.tabs.anchor = Some(id);
        if let Some(at) = marked.iter().position(|m| *m == id) {
            if marked.len() == 1 {
                return;
            }
            marked.remove(at);
            let active = self.editor.active().map(|d| d.id);
            let next = marked.last().copied();
            self.tabs.marked = marked;
            if active == Some(id)
                && let Some(next) = next.and_then(|n| self.editor.index_of(n))
            {
                self.activate_tab(next);
            }
        } else {
            marked.push(id);
            self.tabs.marked = marked;
            self.activate_tab(index);
        }
        self.request_redraw();
    }

    /// 选中从扩展选区的起点（没有时是当前标签）到第 `index` 个之间的标签（`⇧` 单击），切到第
    /// `index` 个。
    pub(in crate::app) fn select_tab_range(&mut self, index: usize) {
        let docs = &self.editor.documents;
        if index >= docs.len() {
            return;
        }
        let from = self
            .tabs
            .anchor
            .and_then(|a| self.editor.index_of(a))
            .or(self.editor.active)
            .unwrap_or(index);
        self.tabs.anchor = Some(docs[from].id);
        self.tabs.marked = docs[from.min(index)..=from.max(index)]
            .iter()
            .map(|d| d.id)
            .collect();
        self.activate_tab(index);
    }

    fn insert_initial_heading(&mut self) {
        if self.config.markdown_new_doc_default_h1 == Some(true)
            && self.active_is_markdown()
            && self
                .editor
                .active()
                .is_some_and(|doc| doc.text().rope().is_some_and(|r| r.len_chars() == 0))
        {
            self.run(Command::Insert("# ".into()));
        }
    }

    /// 新建未命名笔记，直接在排版视图里放好光标；写作工作区下优先在当前目录建文件并替换可复用标签。
    pub(in crate::app) fn new_file(&mut self) {
        if self.writing_workspace()
            && let Some(dir) = self.current_note_dir()
            && self.create_note_in_dir(dir, false)
        {
            return;
        }
        self.auto_save_active();
        let replace_here = self.writing_workspace()
            || self
                .editor
                .active()
                .is_some_and(|d| d.reading == Some(plinth_editor::Reading::NewTab));
        let replaceable = replace_here
            .then(|| self.replaceable_active_tab())
            .flatten();
        let count = self.editor.tab_count();
        let previous = self.editor.active().map(|doc| doc.id);
        let index = self.editor.new_untitled_note();
        self.finish_document_switch(previous);
        let preferred = self.preferred_markdown_mode();
        if preferred != plinth_editor::PreviewMode::Preview {
            self.editor.documents[index].set_preview_mode(preferred);
        }
        if let Some((old_idx, _)) = replaceable
            && self.editor.tab_count() > count
        {
            self.replace_preview_tab(old_idx, index);
        }
        self.insert_initial_heading();
        self.focus = Focus::Editor;
        self.relayout();
        if self.markdown_live() {
            self.start_live_editing();
            self.reset_blink();
        }
        self.request_redraw();
    }

    /// 用选区或拖入的文本新建未命名笔记。
    pub(in crate::app) fn new_file_with_text(&mut self, content: &str) {
        self.auto_save_active();
        let replaceable = self
            .writing_workspace()
            .then(|| self.replaceable_active_tab())
            .flatten();
        let count = self.editor.tab_count();
        let previous = self.editor.active().map(|doc| doc.id);
        let index = self.editor.new_untitled_note();
        self.finish_document_switch(previous);
        let preferred = self.preferred_markdown_mode();
        if preferred != plinth_editor::PreviewMode::Preview {
            self.editor.documents[index].set_preview_mode(preferred);
        }
        if let Some((old_idx, _)) = replaceable
            && self.editor.tab_count() > count
        {
            self.replace_preview_tab(old_idx, index);
        }
        if !content.is_empty() {
            self.run_source_edit(plinth_editor::Command::Insert(content.to_owned()));
            if let Some(doc) = self.editor.active_mut() {
                doc.selection = plinth_core::Selection::point(0);
                doc.history.seal();
            }
        }
        self.focus = Focus::Editor;
        self.relayout();
        if self.markdown_live() {
            self.start_live_editing();
            self.reset_blink();
        }
        self.request_redraw();
    }

    /// 返回新建笔记应落入的目录：优先取当前文档所在的
    /// 工作区（含附加目录）子目录，最后回退到工作区根目录；无工作区时返回 `None`。
    pub(in crate::app) fn current_note_dir(&self) -> Option<PathBuf> {
        let ws = self.editor.workspace.as_ref()?;
        if let Some(dir) = self
            .editor
            .active()
            .and_then(|doc| doc.path.as_deref())
            .and_then(Path::parent)
        {
            let dir_canon =
                plinth_config::files::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
            if ws.folders().any(|folder| {
                let canon = plinth_config::files::canonicalize(folder)
                    .unwrap_or_else(|_| folder.to_path_buf());
                dir_canon.starts_with(&canon)
            }) {
                return Some(dir_canon);
            }
        }
        let dir = ws.target_dir();
        let dir_canon = plinth_config::files::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if ws.folders().any(|folder| {
            let canon =
                plinth_config::files::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
            dir_canon.starts_with(&canon)
        }) {
            return Some(dir_canon);
        }
        Some(plinth_config::files::canonicalize(&ws.root).unwrap_or_else(|_| ws.root.clone()))
    }

    /// 直接在 `dir` 中创建一篇空笔记（默认扩展名由 `files.defaultExtension` 决定）并在编辑区打开；
    /// `new_tab` 为 `true` 时保留已有标签页并新建标签页。
    pub(in crate::app) fn create_note_in_dir(&mut self, dir: PathBuf, new_tab: bool) -> bool {
        let Some(root) = self.sidebar_folder_of(&dir) else {
            return false;
        };
        let default_ext = self.default_file_extension().dot_ext();
        let created = super::note_io::with_write_locks([root.as_path()], || {
            let root = plinth_config::files::canonicalize(&root)?;
            let dir = plinth_config::files::canonicalize(&dir)?;
            if !dir.starts_with(&root) {
                return Err(io::Error::from(io::ErrorKind::PermissionDenied));
            }
            for n in 1..=1000 {
                let name = if n == 1 {
                    format!("untitled{default_ext}")
                } else {
                    format!("untitled-{n}{default_ext}")
                };
                match plinth_editor::create_at(&root, &dir, &name, EntryKind::File, &[]) {
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    result => return result,
                }
            }
            Err(io::Error::from(io::ErrorKind::AlreadyExists))
        });
        match created {
            Ok(path) => {
                if let Some(ws) = self.sidebar_tree_mut() {
                    ws.created(&path);
                }
                self.picker_touched(vec![path.clone()]);
                self.note_links_changed(false, std::slice::from_ref(&path));
                self.open_then_with(&path, OpenTabOptions::force_new_tab(new_tab), |app| {
                    app.insert_initial_heading();
                    if app.markdown_live() {
                        app.start_live_editing();
                        app.reset_blink();
                    }
                });
                true
            }
            Err(error) => {
                self.flash(t!(
                    "workspace-library-create-failed",
                    error = error.to_string()
                ));
                false
            }
        }
    }

    /// 仅在没有可恢复的文稿时显示新标签页。
    pub(crate) fn ensure_default_home_tab(&mut self) {
        if !self.writing_workspace()
            || self.editor.root().is_none()
            || !self.editor.documents.is_empty()
        {
            return;
        }
        let previous = self.editor.active().map(|doc| doc.id);
        self.editor.new_empty_tab(t!("workspace-new-tab"));
        self.finish_document_switch(previous);
        if self.focus == Focus::Tree {
            self.focus = Focus::Editor;
        }
    }

    /// 回到已有的新标签页，保留正在编辑的文稿。重复点击空白不会堆叠标签。
    pub(in crate::app) fn return_to_new_tab(&mut self) {
        if let Some(ws) = &mut self.editor.workspace {
            ws.select(None);
        }
        if !self.start_page_shown() {
            let tab = self
                .editor
                .tabs()
                .iter()
                .position(|doc| doc.reading == Some(plinth_editor::Reading::NewTab));
            if let Some(index) = tab {
                self.activate_tab(index);
            } else {
                self.new_tab();
            }
        }
        self.focus = Focus::Editor;
        self.request_redraw();
    }

    pub(crate) fn new_tab_shown(&self) -> bool {
        self.editor
            .active()
            .is_some_and(|doc| doc.reading == Some(plinth_editor::Reading::NewTab))
    }

    pub(crate) fn start_page_shown(&self) -> bool {
        self.new_tab_shown() || self.is_start_home()
    }

    /// 打开一个新的空标签页（不新建磁盘文件，由编辑区显示快捷入口）。
    pub(in crate::app) fn new_tab(&mut self) {
        self.auto_save_active();
        let previous = self.editor.active().map(|doc| doc.id);
        self.editor.new_empty_tab(t!("workspace-new-tab"));
        self.finish_document_switch(previous);
        self.focus = Focus::Editor;
        self.relayout();
        self.prepare_previews_after_switch(None);
        self.request_redraw();
    }

    /// 循环切换标签：`forward` 为 `true` 时切到下一个，否则切到上一个；到两端后绕回。
    pub(in crate::app) fn cycle_tab(&mut self, forward: bool) {
        let n = self.editor.tab_count();

        if n > 0 {
            let current = self.editor.active.unwrap_or(0);
            self.activate_tab(if forward {
                (current + 1) % n
            } else {
                (current + n - 1) % n
            });
        }
    }

    /// 保存当前文档（`⌘S`）。
    ///
    /// 未命名的文档弹出「另存为」面板；开启了「保存时格式化」时先格式化再保存。
    pub(in crate::app) fn save_active(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let id = doc.id;

        if doc.title.is_some() {
            // 格式化工具的输出标签只用于查看，不可保存。
            if let Some(reason) = doc.unwritable_reason() {
                self.flash(reason);
            }
        } else if doc.path.is_none() {
            self.pick(Pick::SaveAs(id));
        } else if !self.confirm_overwrite(id) && !self.confirm_recreate_deleted(id) {
            self.save_by_id(id);
        }
    }

    pub(in crate::app) fn save_all(&mut self) {
        if self.disk.save_all.is_some()
            || !self.disk.save_all_drafts.is_empty()
            || self.closing.continuation.is_some()
        {
            return;
        }
        let mut batch = SaveBatch::default();
        for doc in self
            .editor
            .documents
            .iter()
            .filter(|doc| doc.is_dirty() && doc.unwritable_reason().is_none())
        {
            if doc.path.is_some() {
                batch.files.push_back(doc.id);
            } else if self.window.handle.is_some() {
                self.disk.save_all_drafts.push_back(doc.id);
            }
        }
        self.disk.save_all = Some(batch);
        self.advance_save_all();
    }

    pub(in crate::app) fn advance_save_all(&mut self) {
        // Tests and some hosts complete a save inline. Taking the batch keeps its position through
        // callbacks that could otherwise reenter this loop.
        let Some(mut batch) = self.disk.save_all.take() else {
            return;
        };
        loop {
            if !self.disk.saves.running.is_empty() || self.overlays.alert.is_some() {
                self.disk.save_all = Some(batch);
                return;
            }
            let Some(id) = batch.files.pop_front() else {
                break;
            };
            let Some(doc) = self.editor.document_mut(id).filter(|doc| {
                doc.path.is_some() && doc.is_dirty() && doc.unwritable_reason().is_none()
            }) else {
                continue;
            };
            if doc.deleted_on_disk() {
                doc.set_disk_deleted(true);
                batch.conflicts += 1;
            } else if doc.check_overwrite() {
                batch.conflicts += 1;
            } else {
                self.save_by_id(id);
            }
        }
        if batch.conflicts > 0 {
            self.notify(
                NoticeKind::Warning,
                t!("workspace-save-all-conflicts", count = batch.conflicts),
            );
        }
        self.pick_next_draft();
    }

    fn pick_next_draft(&mut self) {
        while let Some(&id) = self.disk.save_all_drafts.front() {
            if self
                .editor
                .document(id)
                .is_some_and(|doc| doc.path.is_none() && doc.is_dirty())
            {
                self.pick(Pick::SaveAs(id));
                return;
            }
            self.disk.save_all_drafts.pop_front();
        }
    }

    /// 显式保存已有路径的文档。写入前仍会复核磁盘冲突。
    pub(in crate::app) fn save_by_id(&mut self, id: DocumentId) {
        self.write_document_with(id, None, false, SaveMode::Background);
    }

    pub(in crate::app) fn recreate_deleted(&mut self, id: DocumentId) {
        self.write_document_guarded(id, None, false, SaveMode::Recreate, None);
    }

    pub(in crate::app) fn reset_auto_save(&mut self) {
        self.auto_save_watch = Default::default();
        self.disk.saves.again.retain(|_, draft| draft.is_none());
    }

    /// 只判断自动写回是否启用。停笔与切换分别检查自己的触发条件。
    pub(crate) fn auto_save_enabled_for(&self, doc: &Document) -> bool {
        doc.auto_save_path().is_some()
            && (self.config.save_after_idle() || self.config.save_on_switch())
    }

    /// Diff editing forwards commands to the right-hand file, never to the view.
    pub(super) fn active_save_target(&self) -> Option<&plinth_editor::Document> {
        let doc = self.editor.active()?;
        if let Some(view) = doc.diff.as_deref() {
            return self.open_document(view.new.path.as_deref()?);
        }
        Some(doc)
    }

    // closing_pending 包含退出及更新重启的确认框，quit_requested 还覆盖等待其他窗口的阶段。
    fn auto_save_paused(&self) -> bool {
        if self.closing_pending() || self.closing.quit_requested || self.overlays.alert.is_some() {
            return true;
        }
        #[cfg(target_os = "macos")]
        if self
            .window
            .handle
            .as_deref()
            .is_some_and(crate::macos::has_sheet)
        {
            return true;
        }
        false
    }

    /// 事件循环空闲时调用：焦点离开编辑区（例如切到终端）时保存当前文档；「停止输入后」时，有
    /// 修改的文档从最后一次修改起等待设定的时间。返回下一次需要调用的时刻。
    pub(in crate::app) fn auto_save_tick(&mut self, now: Instant) -> Option<Instant> {
        // 等待确认时保留计时器，取消关闭后继续计时。
        if self.frame.bench.silent() || self.auto_save_paused() {
            return None;
        }
        if let Some(id) = self.auto_save_watch.deferred_focus
            && self.composing_document() != Some(id)
        {
            self.auto_save_watch.deferred_focus = None;
            self.auto_save(&[id]);
        }
        // 查找条和跳转条在编辑区之内，不算离开。
        let in_editor = matches!(
            self.focus,
            Focus::Editor | Focus::Search | Focus::Replace | Focus::Prompt
        );
        let left = self.auto_save_watch.in_editor && !in_editor;
        self.auto_save_watch.in_editor = in_editor;
        if left && self.config.legacy_focus_save() {
            self.auto_save_active();
        }

        if !self.config.save_after_idle() {
            self.auto_save_watch.pending.clear();
            return None;
        }
        // Keep elapsed idle time when the user changes the delay in another window.
        let delay = Duration::from_millis(self.config.auto_save_delay_ms().into());
        let composing = self.composing_document();
        let mut ready = Vec::new();
        let mut next = None;
        for doc in &self.editor.documents {
            if !doc.is_dirty() || doc.in_conflict() || doc.auto_save_path().is_none() {
                continue;
            }
            let timer = self
                .auto_save_watch
                .pending
                .entry(doc.id)
                .or_insert_with(|| PendingSave::new(doc, now));
            let Some(last_edit) = timer.observe(doc, now) else {
                continue;
            };
            // The next IME event wakes the loop. Do not spin on an expired deadline.
            if Some(doc.id) == composing {
                continue;
            }
            let due = last_edit + delay;
            if due <= now {
                timer.last_edit = None;
                ready.push(doc.id);
            } else {
                next = Some(next.map_or(due, |other: Instant| other.min(due)));
            }
        }
        self.auto_save_watch
            .pending
            .retain(|_, timer| std::mem::take(&mut timer.seen));
        if !ready.is_empty() {
            self.auto_save(&ready);
        }
        next
    }

    pub(in crate::app) fn composing_document(&self) -> Option<DocumentId> {
        if self.preedit_at(Focus::Editor).is_empty() {
            return None;
        }
        self.active_save_target().map(|doc| doc.id)
    }

    /// A real document switch is independent of the per-document idle timer.
    pub(super) fn auto_save_active(&mut self) {
        if self.config.save_on_switch()
            && let Some(id) = self.active_save_target().map(|d| d.id)
        {
            self.auto_save(&[id]);
        }
    }

    /// 开启「自动保存」时，保存 `ids` 中有修改的文档。
    ///
    /// 只保存有路径且可写的文档，跳过几种情况：不格式化，因为用户不在操作，不应产生额外改动；正在
    /// 格式化的文档，格式化结果返回时会修改内容；磁盘上已被其他程序修改的文档，避免未经提示覆盖；
    /// 窗口上有提示框时也不保存，提示框会使窗口失去焦点，用户随后点「不保存」就不再有效。保存成功
    /// 时不提示，失败时仍然提示。
    pub(in crate::app) fn auto_save(&mut self, ids: &[DocumentId]) {
        if self.auto_save_paused() {
            return;
        }
        let composing = self.composing_document();
        for &id in ids {
            let Some(doc) = self.editor.document(id) else {
                continue;
            };
            if !self.auto_save_enabled_for(doc) {
                continue;
            }
            if Some(id) == composing {
                self.auto_save_watch.deferred_focus = Some(id);
                continue;
            }
            let candidate =
                doc.is_dirty() && doc.title.is_none() && doc.unwritable_reason().is_none();
            if !candidate || self.save_target_missing(id) {
                continue;
            }
            // 这里仅看元数据。拿到锁后由 write_document_with 核对原文，避免重复读盘。
            if self
                .editor
                .document(id)
                .is_some_and(|doc| doc.can_attempt_auto_save())
            {
                self.write_document_with(id, None, true, SaveMode::Background);
            }
        }
    }

    /// A queued save never grants permission to recreate a moved file. Keep
    /// the draft dirty and direct the user back to an explicit save.
    pub(super) fn save_target_missing(&mut self, id: DocumentId) -> bool {
        let Some(doc) = self.editor.document(id) else {
            return true;
        };
        if !doc.deleted_on_disk() {
            self.deleted_told.remove(&id);
            return false;
        }
        if self.deleted_told.insert(id) {
            let name = doc.name().into_owned();
            let message = match crate::keymap::shortcut(crate::keymap::Action::Save) {
                Some(key) => t!("workspace-deleted-on-disk-key", name = name, key = key),
                None => t!("workspace-deleted-on-disk", name = name),
            };
            self.notify(NoticeKind::Warning, message);
        }
        true
    }

    /// 同步保存文档 `id`，返回是否写入成功。给出 `to` 时另存为到该路径。
    ///
    /// 另存为成功后刷新文件树和快速打开面板的文件表。
    pub(in crate::app) fn save_document(&mut self, id: DocumentId, to: Option<PathBuf>) -> bool {
        self.write_document(id, to, false)
    }

    /// 同步写入，返回是否成功。`quiet` 沿用 [`App::write_document_with`] 的自动保存语义。
    pub(in crate::app) fn write_document(
        &mut self,
        id: DocumentId,
        to: Option<PathBuf>,
        quiet: bool,
    ) -> bool {
        self.write_document_with(id, to, quiet, SaveMode::Sync)
    }

    /// `quiet` 为真时按自动保存处理。排队时记录稿件版本，遇到冲突不切换标签，
    /// 清理行尾空白时跳过光标或选区所在行，限制历史快照频率，省略常规成功提示。
    ///
    /// 同步写入返回是否成功。允许后台写入时，`true` 也可能表示请求已排队或任务已启动。
    /// 需要确认写入结果的调用方应使用同步保存。
    pub(in crate::app) fn write_document_with(
        &mut self,
        id: DocumentId,
        to: Option<PathBuf>,
        quiet: bool,
        mode: SaveMode,
    ) -> bool {
        self.write_document_guarded(id, to, quiet, mode, None)
    }

    /// 改链与表格编辑在修改缓冲区前就获取了锁，同步保存时复用同一把锁。
    pub(in crate::app) fn save_edited_note(
        &mut self,
        id: DocumentId,
        held: Option<&plinth_config::WorkspaceLock>,
    ) -> bool {
        self.write_document_guarded(id, None, false, SaveMode::Sync, held)
    }

    fn write_document_guarded(
        &mut self,
        id: DocumentId,
        to: Option<PathBuf>,
        quiet: bool,
        mode: SaveMode,
        held: Option<&plinth_config::WorkspaceLock>,
    ) -> bool {
        let accepted = self.try_write_document(id, to, quiet, mode, held);
        // 加锁、选址等准备失败也算一次尝试，不能把确认留给下次自动保存。
        if !accepted && let Some(doc) = self.editor.document_mut(id) {
            doc.cancel_overwrite();
        }
        accepted
    }

    fn try_write_document(
        &mut self,
        id: DocumentId,
        to: Option<PathBuf>,
        quiet: bool,
        mode: SaveMode,
        held: Option<&plinth_config::WorkspaceLock>,
    ) -> bool {
        // 测量会真的模拟输入。窗口失焦、切换标签和关闭窗口也能绕过定时器触发保存。
        if self.frame.bench.silent() {
            return false;
        }
        // 保持写入顺序。后台请求排队，同步请求等上一次保存完成。
        if self.saving(id) {
            if mode == SaveMode::Background && to.is_none() {
                let Some(doc) = self.editor.document(id) else {
                    return false;
                };
                self.disk
                    .saves
                    .queue(id, quiet.then(|| doc.save_confirmation()));
                return true;
            }
            self.wait_for_save(id);
        }
        // 另存为到已在其他标签中打开的文件时，两个标签对应同一个文件，但内容各自独立，
        // 先保存哪一个都会覆盖另一个的内容。因此对方有未保存的修改时不保存；对方没有修改时
        // 关闭对方的标签，内容以本次保存的为准。
        let to = to.map(|path| plinth_editor::canonical_path(&path));
        let mut other = None;
        if let Some(path) = &to {
            for doc in self.editor.documents.iter().filter(|d| d.id != id) {
                if doc.is_dirty() {
                    match doc.shares_file(path) {
                        Ok(false) => continue,
                        Ok(true) => {
                            let name = plinth_editor::display_name(path);
                            self.notify(
                                NoticeKind::Error,
                                t!("workspace-save-as-dirty-elsewhere", name = name.as_ref()),
                            );
                        }
                        Err(e) => self.notify(NoticeKind::Error, e.to_string()),
                    }
                    return false;
                }
                if doc.path.as_ref() == Some(path) {
                    other = Some(doc.id);
                }
            }
        }

        let Some(doc) = self.editor.document(id) else {
            return false;
        };
        let root = to
            .as_deref()
            .or(doc.path.as_deref())
            .and_then(|path| self.workspace_folder_of(path));
        let lock = match super::note_io::lock_for_save(root.as_deref(), held) {
            Ok(lock) => lock,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if let Some(reason) = self.back_up_after_save_error(id) {
                    self.notify(
                        NoticeKind::Error,
                        format!("{} {reason}", t!("workspace-save-locked")),
                    );
                } else {
                    self.notify(NoticeKind::Warning, t!("workspace-save-locked"));
                }
                return false;
            }
            Err(error) => {
                let name = doc.name().into_owned();
                self.save_failed(id, &name, &error);
                return false;
            }
        };
        let Some(doc) = self.editor.document_mut(id) else {
            return false;
        };
        let saved_as = to.is_some();
        if !saved_as && mode != SaveMode::Recreate && doc.deleted_on_disk() {
            doc.set_disk_deleted(true);
            let name = doc.name().into_owned();
            self.notify(
                NoticeKind::Warning,
                t!("workspace-deleted-on-disk", name = name),
            );
            return false;
        }
        // 所有保存都经过这里：磁盘上的文件已被其他程序修改、用户还没选择保留哪一边时不写，
        // 主动保存时切到该标签。自动保存发现冲突时保留当前焦点。
        if !saved_as && doc.check_overwrite() {
            drop(lock);
            let name = doc.name().into_owned();
            if !quiet && let Some(index) = self.editor.index_of(id) {
                self.activate_tab(index);
            }
            self.notify(
                NoticeKind::Error,
                t!("workspace-save-conflict", name = name),
            );
            return false;
        }
        let Some(doc) = self.editor.document_mut(id) else {
            return false;
        };
        // 覆盖只允许写出刚刚确认的稿件，不能在确认后另起格式化编辑。
        if !doc.overwrite_approved() {
            self.ime.tidy_with_composition(doc, |doc| {
                doc.tidy_for_save_with_formatting(
                    to.as_deref(),
                    quiet,
                    self.config.insert_final_newline,
                    self.config.trim_trailing_whitespace,
                )
            });
        }
        let Some(doc) = self.editor.document_mut(id) else {
            return false;
        };
        let edited = doc.is_dirty();
        let result = match (to, mode) {
            (Some(path), _) => doc.save_as(path).map(|()| None),
            (None, SaveMode::Recreate) => doc.recreate(),
            (None, SaveMode::Sync) => doc.save().map(|()| None),
            (None, SaveMode::Background) => match doc.begin_save() {
                Ok(None) => doc.save().map(|()| None),
                result => result,
            },
        };
        let name = doc.name().into_owned();

        let report = SaveReport { quiet, edited };
        match result {
            Ok(Some(job)) => {
                self.save_in_background(id, job, report, lock);
                true
            }
            Ok(None) => {
                self.document_saved(id, &name, report);
                drop(lock);
                if saved_as {
                    if let Some(other) = other {
                        self.close_documents(&[other]);
                    }
                    let path = self.editor.document(id).and_then(|d| d.path.clone());
                    if let Some(path) = &path {
                        self.remember_recent_file(path);
                        if self.editor.active().is_some_and(|doc| doc.id == id) {
                            self.note_recent_file();
                        }
                    }
                    if let (Some(ws), Some(path)) = (self.sidebar_tree_mut(), &path) {
                        ws.refresh_paths(std::slice::from_ref(path));
                    }
                    if self.window.standalone_doc
                        && self.editor.active().is_some_and(|doc| doc.id == id)
                    {
                        self.reveal_active();
                    }
                    self.picker_touched(path.into_iter().collect());
                }
                self.request_redraw();
                true
            }
            // 另存为的新位置不以管理员身份重试：那是用户刚选的地方，可以换一个。
            Err(e) if saved_as => {
                self.report_save_error(id, &name, &e, false);
                false
            }
            Err(e) => {
                self.save_failed(id, &name, &e);
                false
            }
        }
    }

    /// 同步写入或后台任务确认成功后才更新历史、索引和界面。排队不算完成。
    pub(super) fn document_saved(&mut self, id: DocumentId, name: &str, report: SaveReport) {
        let SaveReport { quiet, edited } = report;
        if self.editor.document(id).is_some_and(|doc| !doc.is_dirty()) {
            self.auto_save_watch.forget(id);
            self.record_local_history(id, quiet);
        }
        // A locked draft or Save As acquires a new path only after a successful write.
        if let Some(doc) = self.editor.document(id)
            && doc.is_locked()
            && let Some(path) = &doc.path
            && !self.state.readonly_files.contains(path)
        {
            let path = path.clone();
            self.update_preference(|state| state.set_file_readonly(path, true));
        }
        self.note_edit_saved(id, edited);
        self.mark_document_saved(id);
        if let Some(copy) = self
            .editor
            .document_mut(id)
            .and_then(|doc| doc.take_recovery_copy())
        {
            self.notify_with(
                NoticeKind::Done,
                t!(
                    "editor-disk-recovered-original",
                    path = copy.path().display().to_string()
                ),
                NoticeAction::OpenCopy(copy),
            );
        } else if !quiet && !self.writing_workspace() {
            self.flash(t!("workspace-saved", name = name));
        }
    }

    /// 另存为沿用已有文件名，未命名的笔记默认按 `files.defaultFileName` 和 `files.defaultExtension` 生成建议文件名。
    pub(in crate::app) fn save_as_name(&self, id: DocumentId) -> String {
        let default_ext = self.default_file_extension().dot_ext();
        let naming = self.default_file_name();
        self.editor.document(id).map_or_else(
            || "untitled.txt".into(),
            |doc| {
                if doc.path.is_none()
                    && doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                {
                    let stem = if naming == plinth_config::DefaultFileName::FirstHeading {
                        doc.text()
                            .rope()
                            .and_then(|r| naming::suggested_markdown_stem(&r.to_string()))
                            .unwrap_or_else(|| "untitled".to_owned())
                    } else {
                        "untitled".to_owned()
                    };
                    format!("{stem}{default_ext}")
                } else {
                    doc.name().into_owned()
                }
            },
        )
    }

    /// 窗口重新获得焦点时检查外部修改。
    ///
    /// 所有已打开的文档都与磁盘比对，因为不在已打开目录中的文件不受监视。
    /// 根目录或任一附加目录缺少可靠监视时，重读文件树，并让 `⌘P` 下次使用时重新建表。
    pub(in crate::app) fn check_disk(&mut self) {
        self.sync_documents(None);
        self.preview.markdown.images.evict_changed_local();

        if !self.workspace_fully_watched() {
            self.invalidate_flat_notes();
            if let Some(ws) = self.editor.workspace.as_mut() {
                ws.refresh();
            } else {
                self.refresh_parent_tree();
            }
            self.overlays.picker.stale = true;
        }

        self.relayout();
        self.clamp_scroll();
        self.request_redraw();
    }
}

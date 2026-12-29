//! Navigation for the current local workspace.

use super::*;
use std::path::{Path, PathBuf};

const ROW: f32 = 30.0;
pub(crate) const FOOTER: f32 = 38.0;
pub(crate) const EXPLORER_BAR_H: f32 = 26.0;
const RECENT_LIMIT: usize = 8;
/// 写作侧栏分组标题行的高度（逻辑像素）。
pub(crate) const SECTION_H: f32 = 26.0;
/// 写作侧栏置顶分组中每一行的高度（逻辑像素）。
pub(crate) const QUICK_ROW: f32 = 28.0;
/// 置顶分组最多列出的条目数（目录或笔记）。
const PINNED_LIMIT: usize = 8;

/// 写作侧栏中可以折叠的分组。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarSection {
    Pinned,
    Docs,
}

impl SidebarSection {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Pinned => 0,
            Self::Docs => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarTarget {
    FilesTab,
    Search,
    NewNote,
    NewMenu,
    NewFolder,
    CollapseAll,
    TreeMenu,
    FolderMenu,
    ViewModeToggle,
    Settings,
    Update(crate::app::WindowUpdate),
    Background,
    FlatRow(usize),
    OpenTab(usize),
    OpenFolder,
    Recent(usize),
    ForgetRecent(usize),
    MoreFolders,
    PinnedItem(usize),
    Section(SidebarSection),
}

#[derive(Default)]
pub(crate) struct Navigation {
    pub(crate) files_tab: Rect,
    pub(crate) search: Rect,
    pub(crate) explorer_bar: Rect,
    pub(crate) new_note: Rect,
    pub(crate) new_menu: Rect,
    pub(crate) new_folder: Rect,
    pub(crate) collapse_all: Rect,
    pub(crate) tree_menu: Rect,
    pub(crate) folder_menu: Rect,
    pub(crate) view_mode: Rect,
    pub(crate) settings: Rect,
    pub(crate) update: Rect,
    pub(crate) footer: Rect,
    pub(crate) open_folder: Rect,
    pub(crate) open_tabs: Vec<(Rect, usize)>,
    pub(crate) recent: Vec<(Rect, usize)>,
    pub(crate) recent_forget: Vec<(Rect, usize)>,
    pub(crate) more: Rect,
    pub(crate) sections: Vec<(Rect, SidebarSection)>,
    /// 置顶条目区域：`(行矩形, 归一化路径, 是否为目录)`。
    pub(crate) pinned_items: Vec<(Rect, PathBuf, bool)>,
}

impl Navigation {
    /// 搜索与新建始终靠右并排，工作区名称使用剩余宽度。
    fn place_header(&mut self, side: Rect, floating: bool) {
        const INSET: f32 = 10.0;
        const BUTTON: f32 = 30.0;
        const CREATE_GAP: f32 = 6.0;
        const SEARCH_GAP: f32 = 4.0;
        let x = side.x + INSET;
        let y = if floating {
            side.y + INSET
        } else {
            (side.y + INSET).max(TOP_BAR_END + 2.0)
        };
        // 侧栏收起动画期间也保留三个互不重叠的命中区。
        let available = (side.w - INSET * 2.0 - SEARCH_GAP - CREATE_GAP).max(0.0);
        let button_w = BUTTON.min((available / 3.0).floor());
        let folder_w = available - button_w * 2.0;
        let search_x = x + folder_w + SEARCH_GAP;
        let create_x = search_x + button_w + CREATE_GAP;
        self.folder_menu = Rect::new(x, y, folder_w, BUTTON).intersect(side);
        self.search = Rect::new(search_x, y, button_w, BUTTON).intersect(side);
        self.new_menu = Rect::new(create_x, y, button_w, BUTTON).intersect(side);
    }
}

pub(crate) fn note_in(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|relative| {
        !relative.as_os_str().is_empty()
            && relative
                .components()
                .all(|part| !part.as_os_str().to_string_lossy().starts_with('.'))
            && plinth_preview::markdown::is_markdown(path)
    })
}

/// 把可能经 `canonicalize` 解析过的条目路径映射回工作区 `root` 下，便于匹配并保持树显示路径一致。
fn normalize_library_entry(root: &Path, canon_root: Option<&Path>, path: &Path) -> Option<PathBuf> {
    let valid_rel = |base: &Path| -> Option<PathBuf> {
        let rel = path.strip_prefix(base).ok()?;
        if rel.as_os_str().is_empty()
            || rel
                .components()
                .any(|part| part.as_os_str().to_string_lossy().starts_with('.'))
        {
            return None;
        }
        Some(root.join(rel))
    };
    valid_rel(root).or_else(|| canon_root.and_then(valid_rel))
}

impl App {
    /// Local writing windows use one document instead of a tab strip.
    pub(crate) fn writing_workspace(&self) -> bool {
        #[cfg(test)]
        if self.panels.sidebar.legacy_chrome {
            return false;
        }
        true
    }

    pub(crate) fn notebook_sidebar(&self) -> bool {
        self.writing_workspace() && self.sidebar_tree().is_some()
    }

    pub(crate) fn sidebar_card(&self) -> Option<(Rect, f32)> {
        if !self.notebook_sidebar()
            || self.panels.sidebar.peek
            || !matches!(
                self.panels.sidebar.view,
                SidebarView::Files | SidebarView::Search
            )
        {
            return None;
        }
        self.docked_card(self.layout.sidebar, self.config.ui_sidebar_surface)
    }

    pub(crate) fn right_sidebar_card(&self) -> Option<(Rect, f32)> {
        if !self.writing_workspace() || self.panels.right_sidebar.peek {
            return None;
        }
        self.docked_card(
            self.layout.right_sidebar,
            self.config.ui_right_sidebar_surface,
        )
    }

    pub(crate) fn sidebar_metrics(
        &self,
        style: Option<plinth_config::SurfaceStyle>,
    ) -> Option<(f32, f32)> {
        let layout = &self.theme.active.layout;
        Some(match style.unwrap_or_default() {
            plinth_config::SurfaceStyle::Flat => return None,
            plinth_config::SurfaceStyle::Card => {
                (crate::theme::CARD_MARGIN, crate::theme::RADIUS_ISLAND)
            }
            plinth_config::SurfaceStyle::Theme => (
                f32::from(layout.sidebar_inset?),
                f32::from(layout.sidebar_radius.unwrap_or(0)),
            ),
        })
    }

    /// A separate title bar stays outside all three cards. Splitters keep the full dock bounds.
    fn docked_card(
        &self,
        side: Rect,
        style: Option<plinth_config::SurfaceStyle>,
    ) -> Option<(Rect, f32)> {
        let (inset, radius) = self.sidebar_metrics(style)?;
        let top = if self.window.controls || self.layout.card.y >= self.layout.top_bar.bottom() {
            self.layout.top_bar.bottom().max(side.y + inset)
        } else {
            side.y + inset
        };
        let area = Rect::new(
            side.x + inset,
            top,
            side.w - 2. * inset,
            side.bottom() - inset - top,
        );
        (area.w > 0. && area.h > 0.).then_some((area, radius))
    }

    pub(crate) fn note_in_library(&self, path: &Path) -> bool {
        self.editor
            .workspace
            .as_ref()
            .is_some_and(|ws| ws.folders().any(|root| note_in(root, path)))
    }

    pub(crate) fn tree_depth_offset(&self) -> usize {
        0
    }

    pub(in crate::app) fn refresh_sidebar_entries(&mut self) {
        self.panels.tree.motion = None;
        self.relayout();
        self.clamp_tree_scroll();
        if let Some(row) = self.sidebar_tree().and_then(|ws| ws.selected) {
            self.scroll_tree_to(row, false);
        }
    }

    pub(crate) fn place_notebook_sidebar(&mut self) {
        let notebook = self.notebook_sidebar();
        let rules = self.effective_visibility_rules();
        let excludes = self.effective_file_filters().1.to_vec();
        if let Some(ws) = self.editor.workspace.as_mut().or(self
            .panels
            .sidebar
            .parent_tree
            .as_mut())
        {
            ws.set_visibility_rules(rules);
            ws.set_reverse_name_order(notebook && self.panels.sidebar.reverse_name_order);
            ws.set_sort_by_modified(self.panels.sidebar.sort_by_modified);
            ws.set_sort_by_created(self.panels.sidebar.sort_by_created);
            ws.set_manual_sort(notebook && self.panels.sidebar.manual_sort);
            ws.set_excludes(&excludes);
        }
        self.panels.sidebar.navigation = Navigation::default();
        if !self.writing_workspace() {
            return;
        }

        let side = self
            .sidebar_card()
            .map_or(self.layout.sidebar, |(rect, _)| rect);
        let pinned_items = self.sidebar_pinned_items();
        let recent_workspaces = if !notebook && self.panels.sidebar.view == SidebarView::Files {
            self.recent_workspace_items(true, RECENT_LIMIT)
        } else {
            Vec::new()
        };
        let collapsed = self.panels.sidebar.collapsed_sections;
        let update_width = self.window_update().and_then(|update| {
            self.frame.renderer.as_ref().map(|renderer| {
                renderer
                    .measure(
                        plinth_render::FontKind::Ui,
                        self.fonts.ui_small,
                        update.title(),
                    )
                    .ceil()
                    + 34.0
            })
        });
        let nav = &mut self.panels.sidebar.navigation;

        match (notebook, self.panels.sidebar.view) {
            (true, SidebarView::Files | SidebarView::Search) => {
                nav.place_header(side, self.layout.sidebar.y > 0.5);

                let footer = Rect::new(
                    side.x,
                    (side.bottom() - FOOTER).max(side.y),
                    side.w,
                    FOOTER.min(side.h),
                )
                .intersect(side);
                nav.footer = footer;
                let settings_w = (footer.w - 12.0).max(0.0);
                let settings_h = 28.0_f32.min(footer.h);
                nav.settings = Rect::new(
                    footer.x + 6.0,
                    (footer.bottom() - 6.0 - settings_h).max(footer.y),
                    settings_w,
                    settings_h,
                )
                .intersect(side);

                if let Some(width) = update_width {
                    let room = nav.settings.w - 36.0;
                    let width = if width <= room { width } else { 26.0 };
                    if room >= width {
                        nav.update = Rect::new(
                            nav.settings.right() - width,
                            nav.settings.y + 2.0,
                            width,
                            24.0,
                        )
                        .intersect(side);
                        nav.settings.w -= width + 4.0;
                    }
                }
                nav.sections.clear();
                nav.pinned_items.clear();
                if self.panels.sidebar.view == SidebarView::Files {
                    let row_x = side.x + 8.0;
                    let row_w = (side.w - 16.0).max(0.0);
                    let mut y = nav.folder_menu.bottom();
                    if !pinned_items.is_empty() {
                        let head = Rect::new(row_x, y, row_w, SECTION_H).intersect(side);
                        nav.sections.push((head, SidebarSection::Pinned));
                        y += SECTION_H;
                        let pin_collapsed = collapsed[SidebarSection::Pinned.index()];
                        if !pin_collapsed {
                            for (path, is_dir) in pinned_items {
                                let row = Rect::new(row_x, y, row_w, QUICK_ROW).intersect(side);
                                nav.pinned_items.push((row, path, is_dir));
                                y += QUICK_ROW;
                            }
                        }
                        y += if pin_collapsed { 4.0 } else { 8.0 };
                    }

                    let exp = Rect::new(side.x, y, side.w, EXPLORER_BAR_H).intersect(side);
                    nav.explorer_bar = exp;
                    let flat = self.panels.sidebar.file_mode == super::SidebarFileMode::FlatList;
                    let btn = 22.0_f32;
                    let gap = 3.0_f32;
                    let btn_y = exp.y + (exp.h - btn) * 0.5;
                    let right_edge = (exp.right() - 10.0).max(exp.x);
                    let mut slots = Vec::with_capacity(4);
                    let count = if flat { 3usize } else { 4usize };
                    for idx in 0..count {
                        let x = right_edge
                            - (count - idx) as f32 * btn
                            - (count - 1 - idx) as f32 * gap;
                        slots.push(Rect::new(x, btn_y, btn, btn).intersect(exp));
                    }
                    nav.new_folder = slots[0];
                    nav.tree_menu = slots[1];
                    nav.view_mode = slots[2];
                    if !flat {
                        nav.collapse_all = slots[3];
                    }
                    let tree_top = exp.bottom() + 2.0;
                    let tree_h = if collapsed[SidebarSection::Docs.index()] {
                        0.0
                    } else {
                        (footer.y - 4.0 - tree_top).max(0.0)
                    };
                    self.layout.tree = Rect::new(side.x, tree_top, side.w, tree_h);
                }
            }
            (false, SidebarView::Files) => {
                // 与工作区侧栏的第一行对齐。按钮、文稿和最近目录共用行宽与点击区域。
                let x = side.x + 10.0;
                let width = (side.w - 20.0).max(0.0);
                let top = if side.y > 0.5 {
                    side.y + 10.0
                } else {
                    TOP_BAR_END + 4.0
                };
                let more_w = ROW.min(width * 0.25);
                nav.open_folder =
                    Rect::new(x, top, (width - more_w - 4.0).max(0.0), ROW).intersect(side);
                nav.more = Rect::new(x + width - more_w, top, more_w, ROW).intersect(side);
                let mut y = top + ROW + 16.0 + SECTION_H;
                let tabs = self.editor.tabs();
                const FILE_ROW: f32 = 44.0;
                let capacity = (((side.bottom() - y) / FILE_ROW).max(0.0) as usize).min(6);
                // 空标签页不占文稿行。从活动标签往前找，最多需要六篇文稿。
                let is_document =
                    |&i: &usize| tabs[i].reading != Some(plinth_editor::Reading::NewTab);
                let end = self.editor.active.map_or(0, |i| i + 1).min(tabs.len());
                let first = (0..end)
                    .rev()
                    .filter(is_document)
                    .nth(capacity.saturating_sub(1))
                    .unwrap_or(0);
                for index in (first..tabs.len()).filter(is_document).take(capacity) {
                    let doc = &tabs[index];
                    let h = if doc.path.is_some() { FILE_ROW } else { ROW };
                    nav.open_tabs.push((Rect::new(x, y, width, h), index));
                    y += h;
                }
                if !nav.open_tabs.is_empty() {
                    y += 12.0 + SECTION_H;
                }
                for item in recent_workspaces {
                    let row_h = 44.0;
                    if y + row_h > side.bottom() {
                        break;
                    }
                    let row = Rect::new(x, y, width, row_h);
                    let close = Rect::new(
                        row.right() - 8.0 - BUTTON_SMALL,
                        row.y + (row.h - BUTTON_SMALL) * 0.5,
                        BUTTON_SMALL,
                        BUTTON_SMALL,
                    );
                    nav.recent.push((row, item.state_index));
                    nav.recent_forget.push((close, item.state_index));
                    y += row_h;
                }
                self.layout.tree.h = 0.0;
            }
            _ => {}
        }
    }

    pub(crate) fn notebook_menu_open(&self, target: SidebarTarget) -> bool {
        use crate::app::input::context_menu::MenuTarget;
        let menu = self.overlays.context_menu.as_ref().map(|menu| &menu.target);
        matches!(
            (target, menu),
            (
                SidebarTarget::FolderMenu,
                Some(MenuTarget::NotebookWorkspaces { .. })
            ) | (SidebarTarget::TreeMenu, Some(MenuTarget::TreeTools))
                | (SidebarTarget::NewMenu, Some(MenuTarget::SidebarNew))
        )
    }

    /// 写作侧栏「置顶」分组要列出的条目（目录与文件，均在当前工作区或其附加目录内，路径归一化到对应根目录）。
    pub(crate) fn sidebar_pinned_items(&self) -> Vec<(PathBuf, bool)> {
        let Some(ws) = self.editor.workspace.as_ref() else {
            return Vec::new();
        };
        let folders: Vec<(PathBuf, Option<PathBuf>)> = ws
            .folders()
            .map(|root| {
                let canon = plinth_config::files::canonicalize(root).ok();
                (root.to_path_buf(), canon)
            })
            .collect();
        let mut pinned: Vec<(PathBuf, bool)> = Vec::new();
        for path in ws.pinned_notes() {
            let norm = folders
                .iter()
                .find_map(|(root, canon)| normalize_library_entry(root, canon.as_deref(), &path));
            if let Some(norm) = norm
                && !pinned.iter().any(|(existing, _)| existing == &norm)
                && let Ok(meta) = plinth_backend::fs::metadata(&norm)
            {
                if meta.is_dir() {
                    pinned.push((norm, true));
                } else if meta.is_file() {
                    pinned.push((norm, false));
                }
            }
        }
        pinned.sort_by(|(pa, da), (pb, db)| db.cmp(da).then_with(|| pa.cmp(pb)));
        pinned.truncate(PINNED_LIMIT);
        pinned
    }

    /// 返回侧栏「置顶」分组在 (`x`, `y`) 处的条目路径，供右键菜单使用。
    pub(crate) fn sidebar_pinned_item_at(&self, x: f32, y: f32) -> Option<PathBuf> {
        self.panels
            .sidebar
            .navigation
            .pinned_items
            .iter()
            .find_map(|(r, p, _)| r.contains(x, y).then(|| p.clone()))
    }

    /// 打开侧栏快捷行（置顶 / 最近）对应的笔记；双击在独立窗口中打开。
    pub(in crate::app) fn open_sidebar_note(&mut self, path: PathBuf, keep: bool) {
        if keep {
            self.link
                .shared
                .request(crate::plinth::Request::OpenStandaloneFile(path));
            return;
        }
        let already_active =
            self.editor.active().and_then(|d| d.path.as_deref()) == Some(path.as_path());
        if already_active {
            self.focus = Focus::Tree;
        } else {
            self.open_path(&path);
            self.focus = Focus::Editor;
        }
    }

    pub(crate) fn notebook_folder_heading(&self) -> Option<Rect> {
        if !self.sidebar_footer_present() {
            return None;
        }
        let rect = self.panels.sidebar.navigation.folder_menu;
        (rect.w > 0.0 && rect.h > 0.0).then_some(rect)
    }

    pub(in crate::app) fn open_notebook_workspaces(&mut self, at: (f32, f32)) {
        use crate::app::input::context_menu::{MenuTarget, NotebookWorkspace};
        let Some(root) = self.sidebar_root() else {
            return;
        };
        let paths = std::iter::once(root)
            .chain(
                self.registries
                    .workspaces
                    .workspaces
                    .iter()
                    .map(|w| w.path.as_path()),
            )
            .chain(self.state.notebook_workspaces.iter().map(PathBuf::as_path));
        // 置顶项只改变顺序，不能让已从切换器移除的路径重新出现。
        let mut remaining: std::collections::HashSet<_> = paths.clone().collect();
        let pinned = self
            .state
            .pinned_folders
            .iter()
            .map(|p| (p.as_path(), true));
        let registered = self.workspace_index();
        let mut titles = HashMap::new();
        let mut items = Vec::with_capacity(remaining.len());
        for (path, pinned) in pinned.chain(paths.map(|p| (p, false))) {
            if !remaining.remove(path) {
                continue;
            }
            let entry = registered.get(path).or_else(|| {
                let canonical = plinth_config::files::canonicalize(path).ok()?;
                registered.get(canonical.as_path())
            });
            #[cfg(test)]
            self.settings
                .workspace_titles
                .set(self.settings.workspace_titles.get() + 1);
            let title = entry
                .map(|w| std::borrow::Cow::Borrowed(w.name.as_str()))
                .unwrap_or_else(|| plinth_editor::display_name(path))
                .replace(['\n', '\r', '\t'], " ");
            *titles.entry(title.clone()).or_insert(0usize) += 1;
            items.push(NotebookWorkspace {
                path: path.to_owned(),
                title,
                duplicate: false,
                managed: entry.is_some_and(|w| w.kind == plinth_config::WorkspaceKind::Managed),
                pinned,
            });
        }
        for item in &mut items {
            item.duplicate = titles[&item.title] > 1;
        }
        self.open_context_menu(MenuTarget::NotebookWorkspaces { items }, at);
    }

    pub(crate) fn sidebar_flat_list(&self) -> bool {
        self.notebook_sidebar()
            && self.panels.sidebar.view == SidebarView::Files
            && self.panels.sidebar.file_mode == super::SidebarFileMode::FlatList
    }

    pub(crate) fn sidebar_footer_present(&self) -> bool {
        self.notebook_sidebar()
            && matches!(
                self.panels.sidebar.view,
                SidebarView::Files | SidebarView::Search
            )
            && (self.panels.sidebar.visible || self.panels.sidebar.peek)
    }

    pub(crate) fn sidebar_footer_opacity(&self) -> f32 {
        if self.sidebar_footer_present() {
            1.0
        } else {
            0.0
        }
    }

    pub(crate) fn sync_flat_notes(&mut self) {
        let Some(ws) = self.sidebar_tree() else {
            return;
        };
        let folders: Vec<PathBuf> = ws.folders().map(Path::to_path_buf).collect();
        let show_hidden = self.config.files_show_hidden == Some(true);
        let reverse = self.panels.sidebar.reverse_name_order;
        let pinned_notes = ws.pinned_notes();
        self.panels
            .sidebar
            .flat_notes
            .sync(super::flat_list::FlatNotesQuery {
                folders: &folders,
                show_hidden,
                reverse,
                pinned_notes: &pinned_notes,
            });
    }

    pub(in crate::app) fn invalidate_flat_notes(&mut self) {
        self.panels.sidebar.flat_notes.invalidate();
    }

    pub(crate) fn flat_notes_has_scrollbar(&self) -> bool {
        self.sidebar_flat_list() && self.flat_viewport().metrics().can_scroll()
    }

    pub(crate) fn flat_viewport(&self) -> crate::ui::ScrollViewport {
        let notes = &self.panels.sidebar.flat_notes;
        self.scroll_viewport(
            ScrollTarget::Tree,
            self.layout.tree,
            notes.content_height(),
            notes.scroll,
        )
    }

    pub(crate) fn flat_row_at(&self, y: f32) -> Option<usize> {
        self.flat_viewport().row_at(
            y,
            super::flat_list::FLAT_ROW,
            self.panels.sidebar.flat_notes.items.len(),
        )
    }

    pub(crate) fn clamp_flat_scroll(&mut self) {
        self.panels.sidebar.flat_notes.scroll = self.flat_viewport().metrics().offset;
    }

    pub(in crate::app) fn notebook_sidebar_at(&self, x: f32, y: f32) -> Option<SidebarTarget> {
        let nav = &self.panels.sidebar.navigation;
        if self.sidebar_footer_present() {
            if nav.update.contains(x, y)
                && let Some(update) = self.window_update()
            {
                return Some(SidebarTarget::Update(update));
            }
            if nav.settings.contains(x, y) {
                return Some(SidebarTarget::Settings);
            }
            if nav.folder_menu.contains(x, y) {
                return Some(SidebarTarget::FolderMenu);
            }
            if nav.new_menu.contains(x, y) {
                return Some(SidebarTarget::NewMenu);
            }
            if nav.footer.contains(x, y) {
                return Some(SidebarTarget::Background);
            }
        }
        [
            (nav.files_tab, SidebarTarget::FilesTab),
            (nav.search, SidebarTarget::Search),
            (nav.new_note, SidebarTarget::NewNote),
            (nav.new_folder, SidebarTarget::NewFolder),
            (nav.view_mode, SidebarTarget::ViewModeToggle),
            (nav.tree_menu, SidebarTarget::TreeMenu),
            (nav.collapse_all, SidebarTarget::CollapseAll),
            (nav.open_folder, SidebarTarget::OpenFolder),
            (nav.more, SidebarTarget::MoreFolders),
        ]
        .into_iter()
        .chain(
            nav.open_tabs
                .iter()
                .map(|&(r, i)| (r, SidebarTarget::OpenTab(i))),
        )
        .chain(
            nav.recent_forget
                .iter()
                .map(|&(r, i)| (r, SidebarTarget::ForgetRecent(i))),
        )
        .chain(
            nav.recent
                .iter()
                .map(|&(r, i)| (r, SidebarTarget::Recent(i))),
        )
        .chain(
            nav.pinned_items
                .iter()
                .enumerate()
                .map(|(i, (r, _, _))| (*r, SidebarTarget::PinnedItem(i))),
        )
        .chain(
            nav.sections
                .iter()
                .map(|&(r, s)| (r, SidebarTarget::Section(s))),
        )
        .chain(std::iter::once((
            nav.explorer_bar,
            SidebarTarget::Section(SidebarSection::Docs),
        )))
        .find_map(|(rect, target)| rect.contains(x, y).then_some(target))
        .or_else(|| {
            if self.sidebar_flat_list() {
                let tree = self.layout.tree;
                if tree.contains(x, y)
                    && !(self.flat_notes_has_scrollbar()
                        && x >= tree.right() - crate::theme::SCROLLBAR_HIT)
                {
                    return Some(
                        self.flat_row_at(y)
                            .map_or(SidebarTarget::Background, SidebarTarget::FlatRow),
                    );
                }
            }
            // 没有文件夹或「文档」已折叠时，文件树高度为零，空白仍可点击。
            let tree = self.layout.tree;
            (self.writing_workspace()
                && self.panels.sidebar.view == SidebarView::Files
                && tree.h == 0.0
                && y >= tree.y
                && self.layout.sidebar.contains(x, y))
            .then_some(SidebarTarget::Background)
        })
    }

    pub(in crate::app) fn press_notebook_sidebar(&mut self, target: SidebarTarget) {
        use crate::app::input::context_menu::{MenuTarget, menu_below};
        match target {
            SidebarTarget::FilesTab => {
                if self.panels.sidebar.view != SidebarView::Files {
                    self.show_files();
                }
            }
            SidebarTarget::Search => {
                if self.notebook_sidebar() {
                    self.open_picker();
                } else if self.panels.sidebar.view == SidebarView::Search {
                    self.show_files();
                } else {
                    self.focus_global_search(false, None);
                }
            }
            SidebarTarget::NewNote => self.new_file(),
            SidebarTarget::NewFolder => self.start_new_entry(true),
            SidebarTarget::CollapseAll => {
                self.toggle_tree_expand_all();
            }
            SidebarTarget::FolderMenu => {
                let menu = self.panels.sidebar.navigation.folder_menu;
                self.open_notebook_workspaces((menu.x, menu.bottom() + 4.0));
            }
            SidebarTarget::ViewModeToggle => {
                use super::SidebarFileMode::{FlatList, Tree};
                self.panels.sidebar.file_mode = match self.panels.sidebar.file_mode {
                    Tree => FlatList,
                    FlatList => Tree,
                };
                if self.panels.sidebar.view != SidebarView::Files {
                    self.set_sidebar_view(SidebarView::Files);
                }
                if self.panels.sidebar.file_mode == FlatList {
                    self.sync_flat_notes();
                    self.clamp_flat_scroll();
                }
                self.relayout();
                self.request_redraw();
            }
            SidebarTarget::Update(update) => self.activate_window_update(update),
            SidebarTarget::Settings => {
                let _ = self.run_action(crate::keymap::Action::Settings);
            }
            SidebarTarget::Background => {
                if !self.command_held()
                    && !self.pointer.modifiers.shift_key()
                    && self.window.standalone_doc
                {
                    if let Some(ws) = self.sidebar_tree_mut() {
                        ws.select(None);
                    }
                    self.request_redraw();
                }
            }
            SidebarTarget::FlatRow(index) => {
                let Some(path) = self
                    .panels
                    .sidebar
                    .flat_notes
                    .items
                    .get(index)
                    .map(|item| item.path.clone())
                else {
                    return;
                };
                let (x, y) = self.pointer.mouse;
                let keep = self.click_count(x, y) == 2;
                self.begin_exclusive_drag(
                    crate::app::input::mouse::drag_session::ActiveDragKind::Tree,
                );
                self.panels.tree.drag =
                    Some(super::tree_drag::TreeDrag::from_note(path, (x, y), keep));
            }
            SidebarTarget::TreeMenu => {
                let menu = self.panels.sidebar.navigation.tree_menu;
                self.open_context_menu(MenuTarget::TreeTools, menu_below(menu));
            }
            SidebarTarget::OpenTab(index) => self.activate_tab(index),
            SidebarTarget::OpenFolder => self.pick(Pick::OpenFolder),
            SidebarTarget::Recent(i) => {
                if self.pointer.modifiers.alt_key() {
                    self.open_recent_in_new_window(i);
                } else {
                    self.run_start_action(StartAction::Recent(i));
                }
            }
            SidebarTarget::ForgetRecent(i) => {
                self.run_start_action(StartAction::Forget(i));
            }
            SidebarTarget::MoreFolders => {
                let button = self.panels.sidebar.navigation.more;
                self.open_context_menu(MenuTarget::Project, menu_below(button));
            }
            SidebarTarget::NewMenu => {
                let button = self.panels.sidebar.navigation.new_menu;
                self.open_context_menu(MenuTarget::SidebarNew, menu_below(button));
            }
            SidebarTarget::PinnedItem(i) => {
                let Some((path, is_dir)) = self
                    .panels
                    .sidebar
                    .navigation
                    .pinned_items
                    .get(i)
                    .map(|(_, p, d)| (p.clone(), *d))
                else {
                    return;
                };
                if !is_dir {
                    let (x, y) = self.pointer.mouse;
                    let keep = self.click_count(x, y) == 2;
                    self.begin_exclusive_drag(
                        crate::app::input::mouse::drag_session::ActiveDragKind::Tree,
                    );
                    self.panels.tree.drag =
                        Some(super::tree_drag::TreeDrag::from_note(path, (x, y), keep));
                    return;
                }
                if self.click_count(self.pointer.mouse.0, self.pointer.mouse.1) == 2 {
                    self.open_in_new_window(&path);
                    return;
                }
                self.panels.sidebar.collapsed_sections[SidebarSection::Docs.index()] = false;
                if self.panels.sidebar.file_mode == super::SidebarFileMode::FlatList {
                    self.panels.sidebar.file_mode = super::SidebarFileMode::Tree;
                }
                let was_selected = self
                    .editor
                    .workspace
                    .as_ref()
                    .and_then(|ws| ws.selected_entry())
                    .is_some_and(|e| e.path == path);
                if let Some(ws) = &mut self.editor.workspace {
                    ws.reveal(&path);
                }
                if let Some(row) = self
                    .editor
                    .workspace
                    .as_ref()
                    .and_then(|ws| ws.row_of(&path))
                {
                    if was_selected {
                        self.set_dir_expanded(row, None);
                    } else if !self.editor.workspace.as_ref().unwrap().rows()[row].expanded {
                        self.set_dir_expanded(row, Some(true));
                    }
                    self.relayout();
                    self.scroll_tree_to(row, true);
                } else {
                    self.relayout();
                }
                self.focus = Focus::Tree;
                self.request_redraw();
            }
            SidebarTarget::Section(section) => {
                let slot = &mut self.panels.sidebar.collapsed_sections[section.index()];
                *slot = !*slot;
                self.relayout();
                self.request_redraw();
            }
        }
    }

    pub(super) fn note_edit_saved(&mut self, id: DocumentId, edited: bool) {
        if !edited {
            return;
        }
        if let Some(path) = self.editor.document(id).and_then(|doc| doc.path.clone()) {
            self.invalidate_flat_notes();
            if self.note_in_library(&path) {
                self.note_links_changed(false, std::slice::from_ref(&path));
                self.notebook_search_changed(false, std::slice::from_ref(&path));
            }
        }
    }
}

#[test]
fn header_keeps_search_between_workspace_and_create_at_every_width() {
    for floating in [false, true] {
        for width in [250.0, 155.0, 100.0, 80.0] {
            let side = Rect::new(8.0, 8.0, width, 600.0);
            let mut nav = Navigation::default();
            nav.place_header(side, floating);
            assert!(nav.folder_menu.w > 0.0);
            assert_eq!(nav.folder_menu.y, nav.search.y);
            assert_eq!(nav.search.y, nav.new_menu.y);
            assert!(nav.search.x >= nav.folder_menu.right());
            assert!(nav.search.w > 0.0 && nav.search.w == nav.new_menu.w);
            assert!(nav.search.right() <= nav.new_menu.x);
            assert!(nav.new_menu.right() <= side.right());
        }
    }
}

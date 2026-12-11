//! Navigation for the current local workspace.

use super::*;
use std::path::{Path, PathBuf};

const ROW: f32 = 30.0;
pub(crate) const FOOTER: f32 = 34.0;
pub(crate) const EXPLORER_BAR_H: f32 = 34.0;
pub(crate) const FOOTER_IDLE_OPACITY: f32 = 1.0;
const RECENT_LIMIT: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarTarget {
    FilesTab,
    Search,
    OutlineToggle,
    NewNote,
    NewFolder,
    CollapseAll,
    TreeMenu,
    RootRow,
    FolderMenu,
    ViewModeToggle,
    Settings,
    FooterBg,
    FlatRow(usize),
    OpenFolder,
    Recent(usize),
    MoreFolders,
    FolderNew(usize),
    FolderContext(usize),
}

#[derive(Default)]
pub(crate) struct Navigation {
    pub(crate) files_tab: Rect,
    pub(crate) search: Rect,
    pub(crate) outline: Rect,
    pub(crate) explorer_bar: Rect,
    pub(crate) new_note: Rect,
    pub(crate) new_folder: Rect,
    pub(crate) collapse_all: Rect,
    pub(crate) tree_menu: Rect,
    pub(crate) root_row: Rect,
    pub(crate) folder_menu: Rect,
    pub(crate) view_mode: Rect,
    pub(crate) settings: Rect,
    pub(crate) footer: Rect,
    pub(crate) open_folder: Rect,
    pub(crate) recent: Vec<(Rect, usize)>,
    pub(crate) more: Rect,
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
        self.writing_workspace() && self.library_root().is_some()
    }

    pub(crate) fn note_in_library(&self, path: &Path) -> bool {
        self.library_root().is_some_and(|root| note_in(root, path))
    }

    pub(crate) fn tree_depth_offset(&self) -> usize {
        0
    }

    pub(crate) fn place_notebook_sidebar(&mut self) {
        let notebook = self.notebook_sidebar();
        let (supported_only, excludes) = {
            let (s, e) = self.effective_file_filters();
            (s, e.to_vec())
        };
        if let Some(ws) = &mut self.editor.workspace {
            ws.set_hide_dot_entries(notebook && !self.panels.sidebar.show_hidden_files);
            ws.set_reverse_name_order(notebook && self.panels.sidebar.reverse_name_order);
            ws.set_sort_by_modified(self.panels.sidebar.sort_by_modified);
            ws.set_manual_sort(notebook && self.panels.sidebar.manual_sort);
            ws.set_supported_only(supported_only);
            ws.set_excludes(&excludes);
        }
        self.panels.sidebar.navigation = Navigation::default();
        if !self.writing_workspace() {
            if self.panels.sidebar.view == SidebarView::Files && self.library_root().is_some() {
                let row = super::library::HOME_ROW;
                self.layout.tree.y += row;
                self.layout.tree.h = (self.layout.tree.h - row).max(0.0);
            }
            return;
        }

        let side = self.layout.sidebar;
        let bar = self.layout.sidebar_header;
        let header = Rect::new(bar.x + 8.0, bar.y, (bar.w - 20.0).max(0.0), 25.0);
        let nav = &mut self.panels.sidebar.navigation;

        match (notebook, self.panels.sidebar.view) {
            (true, SidebarView::Files | SidebarView::Outline | SidebarView::Search) => {
                use crate::theme::TOP_BAR;
                let toggle = self.layout.sidebar_button;
                let btn_size = 26.0_f32;
                let btn_y = (TOP_BAR - btn_size) * 0.5;
                let step = btn_size + 4.0;
                let lights = crate::layout::traffic_lights_end();
                let start_x = if self.layout.app_menu_button.w > 0.0 {
                    self.layout.app_menu_button.right() + 6.0
                } else if lights > 0.0 {
                    lights + 10.0
                } else {
                    10.0
                };
                let tab_slot = |idx: usize| {
                    let x = start_x + idx as f32 * step;
                    if x + btn_size + 4.0 <= toggle.x {
                        Rect::new(x, btn_y, btn_size, btn_size).intersect(side)
                    } else {
                        Rect::default()
                    }
                };
                nav.files_tab = tab_slot(0);
                nav.search = tab_slot(1);
                nav.outline = tab_slot(2);
                let footer = Rect::new(
                    side.x,
                    (side.bottom() - FOOTER).max(side.y),
                    side.w,
                    FOOTER.min(side.h),
                )
                .intersect(side);
                nav.footer = footer;
                let body_y = (footer.y + 1.0).min(footer.bottom());
                let body_h = (footer.bottom() - body_y).max(0.0);
                let settings_size = 26.0_f32.min(body_h).min(footer.w);
                let settings_btn = Rect::new(
                    (footer.right() - 8.0 - settings_size).max(footer.x),
                    body_y + (body_h - settings_size) / 2.0,
                    settings_size,
                    settings_size,
                )
                .intersect(side);
                nav.settings = settings_btn;
                let folder_x = footer.x + 6.0;
                let folder_w = (settings_btn.x - 4.0 - folder_x).max(0.0);
                nav.folder_menu =
                    Rect::new(folder_x, body_y + 3.0, folder_w, (body_h - 6.0).max(0.0))
                        .intersect(side);
                if self.panels.sidebar.view == SidebarView::Files {
                    let exp =
                        Rect::new(side.x, TOP_BAR_END, side.w, EXPLORER_BAR_H).intersect(side);
                    nav.explorer_bar = exp;
                    let exp_btn = 26.0_f32;
                    let btn_step = exp_btn + 4.0;
                    let exp_start = exp.x + 12.0;
                    let exp_y = exp.y + (exp.h - exp_btn) * 0.5;
                    let exp_slot = |idx: usize| {
                        Rect::new(exp_start + idx as f32 * btn_step, exp_y, exp_btn, exp_btn)
                            .intersect(exp)
                    };
                    nav.new_note = exp_slot(0);
                    nav.new_folder = exp_slot(1);
                    nav.tree_menu = exp_slot(2);
                    nav.view_mode = exp_slot(3);
                    nav.collapse_all = exp_slot(4);
                    let tree_top = exp.bottom() + 2.0;
                    self.layout.tree =
                        Rect::new(side.x, tree_top, side.w, (footer.y - tree_top).max(0.0));
                }
            }
            (false, SidebarView::Files | SidebarView::Outline) => {
                use crate::theme::BUTTON_GAP;
                let toggle = self.layout.sidebar_button;
                let lights = crate::layout::traffic_lights_end();
                let x = if self.layout.app_menu_button.w > 0.0 {
                    self.layout.app_menu_button.right() + 6.0
                } else if lights > 0.0 {
                    lights + 10.0
                } else {
                    10.0
                };
                if self.config.outline != Some(false) && x + toggle.w + BUTTON_GAP <= toggle.x {
                    nav.outline = Rect::new(x, toggle.y, toggle.w, toggle.h).intersect(side);
                }
                if self.panels.sidebar.view == SidebarView::Files {
                    let width = (side.w - 44.0).clamp(0.0, 212.0);
                    let x = side.x + (side.w - width) / 2.0;
                    let recent = (0..self.state.recent.len())
                        .take(RECENT_LIMIT)
                        .collect::<Vec<_>>();
                    let top = header.bottom();
                    let height = 64.0 + ROW * (recent.len() + 2) as f32;
                    let mut y = top + ((side.bottom() - top - height) * 0.46).max(0.0) + 56.0;
                    let clipped = |y| Rect::new(x, y, width, ROW).intersect(side);
                    let button_width = 133.0_f32.min(width);
                    nav.open_folder =
                        Rect::new(x + (width - button_width) / 2.0, y, button_width, ROW)
                            .intersect(side);
                    y += ROW + 14.0;
                    for i in recent {
                        nav.recent.push((clipped(y), i));
                        y += ROW;
                    }
                    nav.more = clipped(y);
                    self.layout.tree.h = 0.0;
                }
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
        )
    }

    pub(crate) fn notebook_folder_heading(&self) -> Option<Rect> {
        if !self.sidebar_footer_present() {
            return None;
        }
        let rect = self.panels.sidebar.navigation.folder_menu;
        (rect.w > 0.0 && rect.h > 0.0).then_some(rect)
    }

    pub(in crate::app) fn open_notebook_workspaces(&mut self, at: (f32, f32)) {
        use crate::app::input::context_menu::MenuTarget;
        let Some(root) = self.library_root() else {
            return;
        };
        let roots = std::iter::once(root)
            .chain(
                self.state
                    .notebook_workspaces
                    .iter()
                    .map(PathBuf::as_path)
                    .filter(|path| *path != root),
            )
            .map(Path::to_path_buf)
            .collect();
        self.open_context_menu(
            MenuTarget::NotebookWorkspaces {
                roots,
                typora: self
                    .window
                    .handle
                    .as_ref()
                    .and_then(|_| crate::system::typora_app()),
            },
            at,
        );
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
                SidebarView::Files | SidebarView::Outline
            )
            && self.panels.sidebar.visible
    }

    pub(crate) fn sidebar_footer_wanted(&self) -> bool {
        self.sidebar_footer_present()
            && (self.notebook_menu_open(SidebarTarget::FolderMenu) || self.panels.sidebar.hovered)
    }

    pub(crate) fn sidebar_footer_opacity(&self) -> f32 {
        if !self.sidebar_footer_present() {
            return 0.0;
        }
        if let Some((from, to, clock)) = self.panels.sidebar.footer_fade {
            return clock.between(from, to);
        }
        if self.sidebar_footer_wanted() {
            1.0
        } else {
            FOOTER_IDLE_OPACITY
        }
    }

    pub(in crate::app) fn sync_sidebar_footer(&mut self) {
        if !self.sidebar_footer_present() {
            self.panels.sidebar.footer_shown = false;
            self.panels.sidebar.footer_fade = None;
            return;
        }
        let wanted = self.sidebar_footer_wanted();
        if wanted == self.panels.sidebar.footer_shown {
            return;
        }
        let current = match self.panels.sidebar.footer_fade {
            Some((from, to, clock)) => clock.between(from, to),
            None => {
                if self.panels.sidebar.footer_shown {
                    1.0
                } else {
                    FOOTER_IDLE_OPACITY
                }
            }
        };
        let target = if wanted { 1.0 } else { FOOTER_IDLE_OPACITY };
        let duration = if wanted {
            crate::app::animation::FOOTER_FADE_IN
        } else {
            crate::app::animation::FOOTER_FADE_OUT
        };
        self.panels.sidebar.footer_shown = wanted;
        self.panels.sidebar.footer_fade =
            self.clock(duration).map(|clock| (current, target, clock));
        self.request_redraw();
    }

    pub(crate) fn sync_flat_notes(&mut self) {
        let Some(root) = self.library_root().map(Path::to_path_buf) else {
            return;
        };
        let show_hidden = self.panels.sidebar.show_hidden_files;
        let reverse = self.panels.sidebar.reverse_name_order;
        self.panels
            .sidebar
            .flat_notes
            .sync(&root, show_hidden, reverse);
    }

    pub(in crate::app) fn invalidate_flat_notes(&mut self) {
        self.panels.sidebar.flat_notes.invalidate();
    }

    pub(crate) fn flat_notes_max_scroll(&self) -> f32 {
        (self.panels.sidebar.flat_notes.content_height() - self.layout.tree.h).max(0.0)
    }

    pub(crate) fn flat_notes_has_scrollbar(&self) -> bool {
        self.sidebar_flat_list() && self.flat_notes_max_scroll() > 0.0
    }

    pub(crate) fn flat_row_at(&self, y: f32) -> Option<usize> {
        let tree = self.layout.tree;
        if !tree.contains(tree.x, y) {
            return None;
        }
        let y_in = y - tree.y + self.panels.sidebar.flat_notes.scroll;
        if y_in < 0.0 {
            return None;
        }
        let index = (y_in / super::flat_list::FLAT_ROW) as usize;
        (index < self.panels.sidebar.flat_notes.items.len()).then_some(index)
    }

    pub(crate) fn clamp_flat_scroll(&mut self) {
        let max = self.flat_notes_max_scroll();
        self.panels.sidebar.flat_notes.scroll =
            self.panels.sidebar.flat_notes.scroll.clamp(0.0, max);
    }

    pub(crate) fn notebook_folder_actions(&self, _x: f32, _y: f32) -> Option<(usize, Rect, Rect)> {
        None
    }

    pub(in crate::app) fn notebook_sidebar_at(&self, x: f32, y: f32) -> Option<SidebarTarget> {
        let nav = &self.panels.sidebar.navigation;
        if self.sidebar_footer_present() {
            if nav.settings.contains(x, y) {
                return Some(SidebarTarget::Settings);
            }
            if nav.folder_menu.contains(x, y) {
                return Some(SidebarTarget::FolderMenu);
            }
            if nav.footer.contains(x, y) {
                return Some(SidebarTarget::FooterBg);
            }
        }
        [
            (nav.files_tab, SidebarTarget::FilesTab),
            (nav.search, SidebarTarget::Search),
            (nav.outline, SidebarTarget::OutlineToggle),
            (nav.new_note, SidebarTarget::NewNote),
            (nav.new_folder, SidebarTarget::NewFolder),
            (nav.view_mode, SidebarTarget::ViewModeToggle),
            (nav.tree_menu, SidebarTarget::TreeMenu),
            (nav.collapse_all, SidebarTarget::CollapseAll),
            (nav.root_row, SidebarTarget::RootRow),
            (nav.open_folder, SidebarTarget::OpenFolder),
            (nav.more, SidebarTarget::MoreFolders),
        ]
        .into_iter()
        .chain(
            nav.recent
                .iter()
                .map(|&(r, i)| (r, SidebarTarget::Recent(i))),
        )
        .find_map(|(rect, target)| rect.contains(x, y).then_some(target))
        .or_else(|| {
            if self.sidebar_flat_list() {
                let tree = self.layout.tree;
                if tree.contains(x, y)
                    && !(self.flat_notes_has_scrollbar()
                        && x >= tree.right() - crate::theme::SCROLLBAR_HIT)
                {
                    return self.flat_row_at(y).map(SidebarTarget::FlatRow);
                }
                return None;
            }
            let (index, new, more) = self.notebook_folder_actions(x, y)?;
            if new.contains(x, y) {
                Some(SidebarTarget::FolderNew(index))
            } else {
                more.contains(x, y)
                    .then_some(SidebarTarget::FolderContext(index))
            }
        })
    }

    pub(in crate::app) fn press_notebook_sidebar(&mut self, target: SidebarTarget) {
        use crate::app::input::context_menu::{MenuTarget, menu_below};
        match target {
            SidebarTarget::FilesTab => {
                if self.panels.sidebar.view != SidebarView::Files {
                    self.show_files();
                } else if self.editor.documents.is_empty() {
                    self.browse_library();
                }
            }
            SidebarTarget::Search => {
                if self.panels.sidebar.view == SidebarView::Search {
                    if self.state.sidebar_outline && self.outline_view_available() {
                        self.show_outline();
                    } else {
                        self.show_files();
                    }
                } else {
                    self.focus_global_search(false, None);
                }
            }
            SidebarTarget::OutlineToggle => {
                if self.panels.sidebar.view == SidebarView::Outline {
                    self.show_files();
                } else {
                    self.show_outline();
                }
            }
            SidebarTarget::NewNote => self.new_file(),
            SidebarTarget::NewFolder => self.start_new_entry(true),
            SidebarTarget::CollapseAll => {
                self.run_tree_tool(crate::layout::TreeTool::CollapseAll);
            }
            SidebarTarget::FolderMenu => {
                let menu = self.panels.sidebar.navigation.folder_menu;
                self.open_notebook_workspaces((menu.x + 8.0, menu.y - 4.0));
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
                self.remember_sidebar_outline(false);
                if self.panels.sidebar.file_mode == FlatList {
                    self.sync_flat_notes();
                    self.clamp_flat_scroll();
                }
                self.relayout();
                self.request_redraw();
            }
            SidebarTarget::Settings => {
                let _ = self.run_action(crate::keymap::Action::Settings);
            }
            SidebarTarget::FooterBg => {}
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
                if self.click_count(self.pointer.mouse.0, self.pointer.mouse.1) == 2 {
                    self.link
                        .shared
                        .request(crate::plinth::Request::OpenStandaloneFile(path));
                } else {
                    self.open_path(&path);
                    self.focus = Focus::Editor;
                }
            }
            SidebarTarget::TreeMenu => {
                let menu = self.panels.sidebar.navigation.tree_menu;
                self.open_context_menu(MenuTarget::TreeTools, menu_below(menu));
            }
            SidebarTarget::RootRow => {
                self.browse_library();
                if self
                    .editor
                    .workspace
                    .as_ref()
                    .is_some_and(plinth_editor::Workspace::has_expanded_subfolders)
                {
                    self.run_tree_tool(crate::layout::TreeTool::CollapseAll);
                }
            }
            SidebarTarget::OpenFolder => self.pick(Pick::OpenFolder),
            SidebarTarget::Recent(i) => {
                if self.pointer.modifiers.alt_key() {
                    self.open_recent_in_new_window(i);
                } else {
                    self.run_start_action(StartAction::Recent(i));
                }
            }
            SidebarTarget::MoreFolders => {
                let button = self.panels.sidebar.navigation.more;
                self.open_context_menu(MenuTarget::Project, menu_below(button));
            }
            SidebarTarget::FolderNew(index) | SidebarTarget::FolderContext(index) => {
                let Some(ws) = &mut self.editor.workspace else {
                    return;
                };
                let Some(entry) = ws.rows().get(index) else {
                    return;
                };
                let path = entry.path.clone();
                ws.select(Some(index));
                self.focus = Focus::Tree;
                if target == SidebarTarget::FolderNew(index) {
                    self.start_new_entry(false);
                } else {
                    self.open_context_menu(MenuTarget::Tree(Some(path)), self.pointer.mouse);
                }
            }
        }
    }

    pub(crate) fn apply_manual_reorder(&mut self, dir: &Path, names: Vec<String>) {
        self.panels
            .sidebar
            .manual_orders
            .insert(dir.to_path_buf(), names.clone());
        self.panels.sidebar.manual_sort = true;
        self.panels.sidebar.sort_by_modified = false;
        let notebook = self.notebook_sidebar();
        if let Some(ws) = &mut self.editor.workspace {
            ws.set_dir_manual_order(dir.to_path_buf(), names.clone());
            ws.set_manual_sort(notebook);
        }
        self.reorder_library_cards_in_place(dir, &names);
        self.remember_session();
        self.relayout();
        self.request_redraw();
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

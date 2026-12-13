//! Navigation for the current local workspace.

use super::*;
use std::path::{Path, PathBuf};

const ROW: f32 = 30.0;
pub(crate) const FOOTER: f32 = 46.0;
pub(crate) const EXPLORER_BAR_H: f32 = 26.0;
const RECENT_LIMIT: usize = 2;
/// 写作侧栏分组标题行的高度（逻辑像素）。
pub(crate) const SECTION_H: f32 = 26.0;
/// 置顶、最近分组中每一行的高度（逻辑像素）。
pub(crate) const QUICK_ROW: f32 = 28.0;
/// 置顶分组最多列出的笔记数。
const PINNED_LIMIT: usize = 6;
/// 最近分组最多列出的笔记数。
const RECENT_NOTES_LIMIT: usize = 4;

/// 写作侧栏中可以折叠的分组。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarSection {
    Pinned,
    Recent,
    Docs,
}

impl SidebarSection {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::Pinned => 0,
            Self::Recent => 1,
            Self::Docs => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarTarget {
    FilesTab,
    Search,
    OutlineToggle,
    NewNote,
    NewMenu,
    NewFolder,
    CollapseAll,
    TreeMenu,
    FolderMenu,
    ViewModeToggle,
    Settings,
    FooterBg,
    FlatRow(usize),
    OpenFolder,
    Recent(usize),
    MoreFolders,
    PinnedNote(usize),
    RecentNote(usize),
    Section(SidebarSection),
}

#[derive(Default)]
pub(crate) struct Navigation {
    pub(crate) files_tab: Rect,
    pub(crate) search: Rect,
    pub(crate) outline: Rect,
    pub(crate) explorer_bar: Rect,
    pub(crate) new_note: Rect,
    pub(crate) new_menu: Rect,
    pub(crate) new_folder: Rect,
    pub(crate) collapse_all: Rect,
    pub(crate) tree_menu: Rect,
    pub(crate) folder_menu: Rect,
    pub(crate) view_mode: Rect,
    pub(crate) settings: Rect,
    pub(crate) footer: Rect,
    pub(crate) open_folder: Rect,
    pub(crate) recent: Vec<(Rect, usize)>,
    pub(crate) more: Rect,
    pub(crate) sections: Vec<(Rect, SidebarSection)>,
    pub(crate) pinned_notes: Vec<(Rect, PathBuf)>,
    pub(crate) recent_notes: Vec<(Rect, PathBuf, Option<u64>)>,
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

/// 把可能经 `canonicalize` 解析过的笔记路径映射回工作区 `root` 下，便于匹配并保持树显示路径一致。
fn normalize_library_note(root: &Path, canon_root: Option<&Path>, path: &Path) -> Option<PathBuf> {
    if note_in(root, path) {
        return Some(path.to_path_buf());
    }
    let cr = canon_root?;
    if note_in(cr, path)
        && let Ok(rel) = path.strip_prefix(cr)
    {
        return Some(root.join(rel));
    }
    None
}

/// 在工作区内按深度扫描最近修改的 Markdown 笔记（跳过软链、`.git`、`.plinth` 与点开头条目）。
fn collect_recent_notes(root: &Path) -> Vec<(PathBuf, Option<u64>)> {
    const MAX_DEPTH: usize = 4;
    const MAX_ENTRIES: usize = 512;
    const KEEP_TOP: usize = 12;

    fn walk(dir: &Path, depth: usize, seen: &mut usize, out: &mut Vec<(PathBuf, Option<u64>)>) {
        if depth > MAX_DEPTH || *seen >= MAX_ENTRIES {
            return;
        }
        let Ok(entries) = plinth_editor::list_dir(dir) else {
            return;
        };
        for entry in entries {
            if *seen >= MAX_ENTRIES {
                return;
            }
            *seen += 1;
            if entry.symlink
                || entry.name == ".git"
                || entry.name == plinth_config::WORKSPACE_DIR
                || entry.name.starts_with('.')
            {
                continue;
            }
            match entry.kind {
                plinth_editor::EntryKind::Dir => walk(&entry.path, depth + 1, seen, out),
                plinth_editor::EntryKind::File
                    if plinth_preview::markdown::is_markdown(&entry.path) =>
                {
                    let modified_secs = plinth_backend::fs::metadata(&entry.path)
                        .ok()
                        .and_then(|meta| meta.modified)
                        .and_then(|stamp| u64::try_from(stamp.secs).ok());
                    out.push((entry.path, modified_secs));
                }
                plinth_editor::EntryKind::File => {}
            }
        }
    }

    let mut out = Vec::new();
    let mut seen = 0;
    walk(root, 0, &mut seen, &mut out);
    out.sort_by(|(pa, ma), (pb, mb)| mb.cmp(ma).then_with(|| pa.cmp(pb)));
    out.truncate(KEEP_TOP);
    out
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
        self.writing_workspace() && !self.window.standalone_doc && self.library_root().is_some()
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
            ws.set_sort_by_created(self.panels.sidebar.sort_by_created);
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

        if notebook {
            self.sync_quick_recent();
        }
        let side = self.layout.sidebar;
        let bar = self.layout.sidebar_header;
        let header = Rect::new(bar.x + 8.0, bar.y, (bar.w - 20.0).max(0.0), 25.0);
        let (pinned_paths, recent_paths) = self.sidebar_quick_notes();
        let controls_end =
            crate::layout::traffic_lights_end().max(self.layout.app_menu_button.right());
        let toggle = self.layout.sidebar_button;
        let collapsed = self.panels.sidebar.collapsed_sections;
        let nav = &mut self.panels.sidebar.navigation;

        match (notebook, self.panels.sidebar.view) {
            (true, SidebarView::Files | SidebarView::Outline | SidebarView::Search) => {
                // 写作工作区侧栏：标题栏行内红绿灯之后是工作区切换器、右端是侧栏开关；其下是搜索胶囊，
                // 然后是「置顶 / 最近 / 文档」三个可折叠分组，底栏放「新建」与设置。
                nav.files_tab = Rect::default();
                nav.outline = Rect::default();
                nav.new_note = Rect::default();
                let header_x = side.x + 10.0;
                let header_w = (side.w - 20.0).max(0.0);
                let switch_x = (controls_end + 10.0).max(header_x);
                let switch_right = if toggle.x > switch_x && toggle.x < side.right() {
                    toggle.x - 4.0
                } else {
                    side.right() - 10.0
                };
                nav.folder_menu = Rect::new(
                    switch_x,
                    ISLAND_MARGIN + (TOP_BAR - 28.0) / 2.0,
                    (switch_right - switch_x).max(0.0),
                    28.0,
                )
                .intersect(side);

                let search_y = TOP_BAR_END + 2.0;
                nav.search = Rect::new(header_x, search_y, header_w, 30.0).intersect(side);

                let footer = Rect::new(
                    side.x,
                    (side.bottom() - FOOTER).max(side.y),
                    side.w,
                    FOOTER.min(side.h),
                )
                .intersect(side);
                nav.footer = footer;
                let new_w = 74.0_f32.min((footer.w - 56.0).max(0.0));
                nav.new_menu = Rect::new(
                    footer.x + 10.0,
                    footer.y + (footer.h - 30.0) / 2.0,
                    new_w,
                    30.0,
                )
                .intersect(side);
                nav.settings = Rect::new(
                    footer.right() - 10.0 - 28.0,
                    footer.y + (footer.h - 28.0) / 2.0,
                    28.0,
                    28.0,
                )
                .intersect(side);

                nav.sections.clear();
                nav.pinned_notes.clear();
                nav.recent_notes.clear();
                if self.panels.sidebar.view == SidebarView::Files {
                    let row_x = side.x + 8.0;
                    let row_w = (side.w - 16.0).max(0.0);
                    let pinned_entries: Vec<(PathBuf, Option<u64>)> =
                        pinned_paths.into_iter().map(|p| (p, None)).collect();
                    let mut y = nav.search.bottom() + 10.0;
                    for (section, items) in [
                        (SidebarSection::Pinned, pinned_entries),
                        (SidebarSection::Recent, recent_paths),
                    ] {
                        if items.is_empty() {
                            continue;
                        }
                        let head = Rect::new(row_x, y, row_w, SECTION_H).intersect(side);
                        nav.sections.push((head, section));
                        y += SECTION_H;
                        if !collapsed[section.index()] {
                            for (path, modified_secs) in items {
                                let row = Rect::new(row_x, y, row_w, QUICK_ROW).intersect(side);
                                match section {
                                    SidebarSection::Pinned => nav.pinned_notes.push((row, path)),
                                    _ => nav.recent_notes.push((row, path, modified_secs)),
                                }
                                y += QUICK_ROW;
                            }
                        }
                        y += 8.0;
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
                        (footer.y - 6.0 - tree_top).max(0.0)
                    };
                    self.layout.tree = Rect::new(side.x, tree_top, side.w, tree_h);
                }
            }
            (false, SidebarView::Files | SidebarView::Outline) => {
                if self.window.standalone_doc {
                    self.layout.tree.h = 0.0;
                    return;
                }
                use crate::theme::BUTTON_GAP;
                let toggle = self.layout.sidebar_button;
                let x = (side.right() - 10.0 - toggle.w).max(toggle.right() + BUTTON_GAP);
                if self.config.outline != Some(false)
                    && x >= toggle.right() + BUTTON_GAP
                    && x + toggle.w + 8.0 <= side.right()
                {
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
                | (SidebarTarget::NewMenu, Some(MenuTarget::SidebarNew))
        )
    }

    /// 同步当前工作区「最近」分组的磁盘最近笔记缓存。
    fn sync_quick_recent(&mut self) {
        let Some(root) = self.library_root().map(Path::to_path_buf) else {
            return;
        };
        if self.panels.sidebar.quick_recent.root.as_deref() == Some(root.as_path()) {
            return;
        }
        let entries = collect_recent_notes(&root);
        self.panels.sidebar.quick_recent.root = Some(root);
        self.panels.sidebar.quick_recent.entries = entries;
    }

    /// 写作侧栏「置顶」与「最近」两组要列出的笔记（都在当前工作区内，路径归一化到工作区根目录）。
    pub(crate) fn sidebar_quick_notes(&self) -> (Vec<PathBuf>, Vec<(PathBuf, Option<u64>)>) {
        let Some(root) = self.library_root() else {
            return (Vec::new(), Vec::new());
        };
        let canon_root = plinth_config::files::canonicalize(root).ok();
        let mut pinned: Vec<PathBuf> = Vec::with_capacity(PINNED_LIMIT);
        for path in self
            .editor
            .workspace
            .as_ref()
            .map(plinth_editor::Workspace::pinned_notes)
            .unwrap_or_default()
        {
            if pinned.len() >= PINNED_LIMIT {
                break;
            }
            if let Some(norm) = normalize_library_note(root, canon_root.as_deref(), &path)
                && plinth_backend::fs::is_file(&norm)
                && !pinned.contains(&norm)
            {
                pinned.push(norm);
            }
        }
        let cached = &self.panels.sidebar.quick_recent.entries;
        let cached_mtime = |target: &Path| -> Option<u64> {
            cached
                .iter()
                .find(|(p, _)| p == target)
                .and_then(|(_, secs)| *secs)
        };
        let mut recent: Vec<(PathBuf, Option<u64>)> = Vec::with_capacity(RECENT_NOTES_LIMIT);
        let active = self.editor.active().and_then(|doc| doc.path.clone());
        for path in active
            .iter()
            .chain(self.history.files.iter())
            .chain(self.state.recent_files.iter())
        {
            if recent.len() >= RECENT_NOTES_LIMIT {
                break;
            }
            let Some(norm) = normalize_library_note(root, canon_root.as_deref(), path) else {
                continue;
            };
            if recent.iter().any(|(existing, _)| existing == &norm) {
                continue;
            }
            let secs = cached_mtime(&norm).or_else(|| {
                let meta = plinth_backend::fs::metadata(&norm).ok()?;
                if !meta.is_file() {
                    return None;
                }
                Some(
                    meta.modified
                        .and_then(|s| u64::try_from(s.secs).ok())
                        .unwrap_or(0),
                )
            });
            let Some(secs) = secs else {
                continue;
            };
            let modified = (secs > 0).then_some(secs).or_else(|| cached_mtime(&norm));
            recent.push((norm, modified));
        }
        for (path, secs) in cached {
            if recent.len() >= RECENT_NOTES_LIMIT {
                break;
            }
            if !recent.iter().any(|(existing, _)| existing == path) {
                recent.push((path.clone(), *secs));
            }
        }
        (pinned, recent)
    }

    /// 返回侧栏快捷区（「置顶」或「最近」）在 (`x`, `y`) 处的笔记路径，供右键菜单使用。
    pub(crate) fn sidebar_quick_note_at(&self, x: f32, y: f32) -> Option<PathBuf> {
        let nav = &self.panels.sidebar.navigation;
        nav.pinned_notes
            .iter()
            .find_map(|(r, p)| r.contains(x, y).then(|| p.clone()))
            .or_else(|| {
                nav.recent_notes
                    .iter()
                    .find_map(|(r, p, _)| r.contains(x, y).then(|| p.clone()))
            })
    }

    /// 打开侧栏快捷行（置顶 / 最近）对应的笔记；双击在独立窗口中打开。
    fn open_sidebar_note(&mut self, path: PathBuf) {
        if self.click_count(self.pointer.mouse.0, self.pointer.mouse.1) == 2 {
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
        use crate::app::input::context_menu::MenuTarget;
        let Some(root) = self.library_root() else {
            return;
        };
        let mut unique = Vec::new();
        for path in std::iter::once(root)
            .chain(self.workspaces.workspaces.iter().map(|w| w.path.as_path()))
            .chain(self.state.notebook_workspaces.iter().map(PathBuf::as_path))
        {
            let buf = path.to_path_buf();
            if !unique.contains(&buf) {
                unique.push(buf);
            }
        }
        let mut roots = Vec::with_capacity(unique.len());
        for path in &self.state.pinned_folders {
            if unique.contains(path) && !roots.contains(path) {
                roots.push(path.clone());
            }
        }
        for path in unique {
            if !roots.contains(&path) {
                roots.push(path);
            }
        }
        self.open_context_menu(MenuTarget::NotebookWorkspaces { roots }, at);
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
                SidebarView::Files | SidebarView::Outline | SidebarView::Search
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
        let Some(root) = self.library_root().map(Path::to_path_buf) else {
            return;
        };
        let show_hidden = self.panels.sidebar.show_hidden_files;
        let reverse = self.panels.sidebar.reverse_name_order;
        let pinned_notes = self
            .editor
            .workspace
            .as_ref()
            .map(plinth_editor::Workspace::pinned_notes)
            .unwrap_or_default();
        self.panels
            .sidebar
            .flat_notes
            .sync(&root, show_hidden, reverse, &pinned_notes);
    }

    pub(in crate::app) fn invalidate_flat_notes(&mut self) {
        self.panels.sidebar.flat_notes.invalidate();
        self.panels.sidebar.quick_recent.root = None;
        self.panels.sidebar.quick_recent.entries.clear();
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

    pub(in crate::app) fn notebook_sidebar_at(&self, x: f32, y: f32) -> Option<SidebarTarget> {
        let nav = &self.panels.sidebar.navigation;
        if self.sidebar_footer_present() {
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
            (nav.open_folder, SidebarTarget::OpenFolder),
            (nav.more, SidebarTarget::MoreFolders),
        ]
        .into_iter()
        .chain(
            nav.recent
                .iter()
                .map(|&(r, i)| (r, SidebarTarget::Recent(i))),
        )
        .chain(
            nav.pinned_notes
                .iter()
                .enumerate()
                .map(|(i, (r, _))| (*r, SidebarTarget::PinnedNote(i))),
        )
        .chain(
            nav.recent_notes
                .iter()
                .enumerate()
                .map(|(i, (r, _, _))| (*r, SidebarTarget::RecentNote(i))),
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
                    return self.flat_row_at(y).map(SidebarTarget::FlatRow);
                }
            }
            None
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
                if self.notebook_sidebar() {
                    self.open_picker();
                } else if self.panels.sidebar.view == SidebarView::Search {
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
                    let already_active = self.editor.active().and_then(|d| d.path.as_deref())
                        == Some(path.as_path());
                    if already_active {
                        self.focus = Focus::Tree;
                    } else {
                        self.open_path(&path);
                        self.focus = Focus::Editor;
                    }
                }
            }
            SidebarTarget::TreeMenu => {
                let menu = self.panels.sidebar.navigation.tree_menu;
                self.open_context_menu(MenuTarget::TreeTools, menu_below(menu));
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
            SidebarTarget::NewMenu => {
                let button = self.panels.sidebar.navigation.new_menu;
                // 菜单向上弹出：底栏贴着窗口下沿，向下没有空间。
                self.open_context_menu(MenuTarget::SidebarNew, (button.x, button.y - 6.0));
            }
            SidebarTarget::PinnedNote(i) => {
                if let Some(path) = self
                    .panels
                    .sidebar
                    .navigation
                    .pinned_notes
                    .get(i)
                    .map(|(_, p)| p.clone())
                {
                    self.open_sidebar_note(path);
                }
            }
            SidebarTarget::RecentNote(i) => {
                if let Some(path) = self
                    .panels
                    .sidebar
                    .navigation
                    .recent_notes
                    .get(i)
                    .map(|(_, p, _)| p.clone())
                {
                    self.open_sidebar_note(path);
                }
            }
            SidebarTarget::Section(section) => {
                let slot = &mut self.panels.sidebar.collapsed_sections[section.index()];
                *slot = !*slot;
                self.relayout();
                self.request_redraw();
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
        self.panels.sidebar.sort_by_created = false;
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

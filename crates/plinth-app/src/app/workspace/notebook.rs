//! Navigation for the current local workspace.

use super::*;
use std::path::{Path, PathBuf};

const ROW: f32 = 30.0;
pub(crate) const FOOTER: f32 = 38.0;
const RECENT_LIMIT: usize = 8;
/// 写作侧栏分组标题行的高度（逻辑像素）。
pub(crate) const SECTION_H: f32 = 26.0;
/// 写作侧栏置顶分组中每一行的高度（逻辑像素）。
pub(crate) const QUICK_ROW: f32 = 28.0;
/// 置顶分组最多列出的条目数（目录或笔记）。
const PINNED_LIMIT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarTarget {
    ModeTab(super::SidebarFileMode),
    Search,
    NewNote,
    NewMenu,
    Locate,
    TreeMenu,
    FolderMenu,
    Settings,
    Update(crate::app::WindowUpdate),
    Background,
    FlatRow(usize),
    OutlineItem(usize),
    OutlineFold(usize),
    OpenTab(usize),
    OpenFolder,
    Recent(usize),
    ForgetRecent(usize),
    MoreFolders,
    PinnedItem(usize),
    PinnedHeading,
}

#[derive(Default)]
pub(crate) struct Navigation {
    pub(crate) mode_track: Rect,
    pub(crate) mode_tabs: [(Rect, super::SidebarFileMode); 3],
    pub(crate) search: Rect,
    pub(crate) new_note: Rect,
    pub(crate) new_label: Option<&'static str>,
    pub(crate) new_menu: Rect,
    pub(crate) locate: Rect,
    pub(crate) tree_menu: Rect,
    pub(crate) folder_menu: Rect,
    pub(crate) settings: Rect,
    pub(crate) update: Rect,
    pub(crate) footer: Rect,
    pub(crate) open_folder: Rect,
    pub(crate) open_tabs: Vec<(Rect, usize)>,
    pub(crate) recent: Vec<(Rect, usize)>,
    pub(crate) recent_forget: Vec<(Rect, usize)>,
    pub(crate) more: Rect,
    pub(crate) pinned_heading: Option<Rect>,
    /// 置顶条目区域：`(行矩形, 归一化路径, 是否为目录)`。
    pub(crate) pinned_items: Vec<(Rect, PathBuf, bool)>,
    /// 左栏大纲行命中区域：`(行矩形, 原始标题下标, 折叠箭头矩形)`。
    pub(crate) outline_rows: Vec<(Rect, usize, Option<Rect>)>,
}

impl Navigation {
    /// 标题栏右侧的分段切换器。
    fn place_mode_tabs(&mut self, side: Rect, anchor: Option<Rect>, compact: bool) {
        const SEG_H: f32 = 22.0;
        const GAP: f32 = 2.0;
        const TRACK_PAD: f32 = 2.0;
        // 优先给工作区名称留出 116 像素；按钮宽度不小于自身高度。
        let min_left = if compact {
            side.x + 8.0 + 116.0 + 4.0
        } else if let Some(toggle) = anchor {
            (toggle.right() + 6.0).max(side.x + 8.0)
        } else {
            side.x + 10.0
        };
        let right_edge = side.right() - if anchor.is_some() { 8.0 } else { 10.0 };
        let avail = (right_edge - min_left).max(0.0);
        let seg_w = ((avail - TRACK_PAD * 2.0 - GAP * 2.0) / 3.0)
            .floor()
            .clamp(if compact { SEG_H } else { 16.0 }, 28.0);
        let track_w = seg_w * 3.0 + GAP * 2.0 + TRACK_PAD * 2.0;
        let track_x = (right_edge - track_w).max(side.x + 4.0);
        let cy = anchor.map_or(side.y + 20.0, |row| row.y + row.h * 0.5);
        let track_y = cy - (SEG_H + TRACK_PAD * 2.0) * 0.5;
        self.mode_track = Rect::new(track_x, track_y, track_w, SEG_H + TRACK_PAD * 2.0);
        let y = track_y + TRACK_PAD;
        let mut x = track_x + TRACK_PAD;
        for (slot, mode) in self.mode_tabs.iter_mut().zip(super::SidebarFileMode::ALL) {
            *slot = (Rect::new(x, y, seg_w, SEG_H).intersect(side), mode);
            x += seg_w + GAP;
        }
    }

    /// 搜索与排序筛选按钮靠右并排，工作区名称使用剩余宽度；大纲模式省略排序筛选按钮。
    fn place_header(&mut self, side: Rect, top_y: f32, show_filter: bool) {
        const INSET: f32 = 8.0;
        const BUTTON: f32 = 28.0;
        const GAP: f32 = 4.0;
        let x = side.x + INSET;
        let y = top_y;
        if !show_filter {
            let available = (side.w - INSET * 2.0 - GAP).max(0.0);
            let button_w = BUTTON.min((available * 0.5).floor());
            let folder_w = available - button_w;
            let search_x = x + folder_w + GAP;
            self.folder_menu = Rect::new(x, y, folder_w, BUTTON).intersect(side);
            self.search = Rect::new(search_x, y, button_w, BUTTON).intersect(side);
            self.tree_menu = Rect::default();
            return;
        }
        // 侧栏收起动画期间也保留三个互不重叠的命中区。
        let available = (side.w - INSET * 2.0 - GAP * 2.0).max(0.0);
        let button_w = BUTTON.min((available / 3.0).floor());
        let folder_w = available - button_w * 2.0;
        let search_x = x + folder_w + GAP;
        let filter_x = search_x + button_w + GAP;
        self.folder_menu = Rect::new(x, y, folder_w, BUTTON).intersect(side);
        self.search = Rect::new(search_x, y, button_w, BUTTON).intersect(side);
        self.tree_menu = Rect::new(filter_x, y, button_w, BUTTON).intersect(side);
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

    pub(crate) fn sidebar_workspace_name(&self, root: &Path) -> String {
        let name = self
            .registries
            .workspaces
            .find_by_path(root)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| plinth_editor::display_name(root).into_owned());
        match self.sidebar_tree() {
            Some(ws) if !ws.extra_folders().is_empty() => {
                ws.alias().map(str::to_owned).unwrap_or_else(|| {
                    plinth_i18n::t!(
                        "workspace-group-count",
                        name = name,
                        count = ws.extra_folders().len()
                    )
                })
            }
            _ => name,
        }
    }

    pub(crate) fn sidebar_heading_center(&self) -> f32 {
        // The nav row is placed before view_header, so use their shared dimensions.
        self.layout.top_bar.bottom() + super::doc_chrome::VIEW_HEADER_H * 0.5
    }

    pub(in crate::app) fn sidebar_card_metrics(&self) -> Option<(f32, f32)> {
        if !self.notebook_sidebar()
            || self.panels.sidebar.peek
            || !matches!(
                self.panels.sidebar.view,
                SidebarView::Files | SidebarView::Search
            )
        {
            return None;
        }
        self.sidebar_metrics()
    }

    pub(crate) fn sidebar_card(&self) -> Option<(Rect, f32)> {
        let (inset, radius) = self.sidebar_card_metrics()?;
        let side = self.layout.sidebar;
        (side.w > 2. * inset && side.h > 2. * inset).then(|| (side.inset(inset, inset), radius))
    }

    /// 左侧栏连同窗口按钮整块内嵌，与主区域的标签栏位置无关。
    pub(crate) fn sidebar_metrics(&self) -> Option<(f32, f32)> {
        use plinth_config::SurfaceStyle;
        let layout = &self.theme.active.layout;
        let themed = layout.sidebar_inset.filter(|&v| v > 0).map(|inset| {
            (
                f32::from(inset),
                f32::from(layout.sidebar_radius.unwrap_or(0)),
            )
        });
        match self.config.ui_sidebar_surface.unwrap_or_default() {
            SurfaceStyle::Theme => themed,
            SurfaceStyle::Flat => None,
            SurfaceStyle::Card => themed.or(Some((
                crate::theme::CARD_MARGIN,
                crate::theme::RADIUS_ISLAND,
            ))),
        }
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
        self.sync_sidebar_sort();
        self.panels.tree.motion = None;
        self.relayout();
        self.clamp_tree_scroll();
        if let Some(row) = self.sidebar_tree().and_then(|ws| ws.selected) {
            self.scroll_tree_to(row, false);
        }
    }

    pub(crate) fn compact_file_header(&self) -> bool {
        self.layout.title_menu.height > 0.0 && self.panels.sidebar.view == SidebarView::Files
    }

    pub(crate) fn place_notebook_sidebar(&mut self) {
        let notebook = self.notebook_sidebar();
        self.panels.sidebar.navigation = Navigation::default();
        if !self.writing_workspace() {
            return;
        }

        let side = self
            .sidebar_card()
            .map_or(self.layout.sidebar, |(rect, _)| rect);
        let pinned_items = if notebook
            && self.panels.sidebar.view == SidebarView::Files
            && self.panels.sidebar.file_mode == super::SidebarFileMode::Tree
        {
            self.sidebar_pinned_items()
        } else {
            Vec::new()
        };
        let recent_workspaces = if !notebook && self.panels.sidebar.view == SidebarView::Files {
            self.recent_workspace_items(true, RECENT_LIMIT)
        } else {
            Vec::new()
        };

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
        let new_labels = [
            plinth_i18n::t!("workspace-tip-new-note"),
            plinth_i18n::t!("sidebar-new-short"),
        ]
        .map(|text| {
            let width = self.frame.renderer.as_ref().map_or(56., |renderer| {
                renderer
                    .measure(plinth_render::FontKind::Ui, self.fonts.ui, text)
                    .ceil()
            });
            (text, width + 32.)
        });
        let center_y = self.sidebar_heading_center();
        let floating = self.panels.sidebar.peek && !self.panels.sidebar.visible;
        let anchor = (!floating).then(|| self.layout.sidebar_row_anchor());
        let compact = self.compact_file_header();
        let show_locate = self.active_sidebar_path().is_some();
        let show_filter = !self.sidebar_left_outline();
        let nav = &mut self.panels.sidebar.navigation;

        match (notebook, self.panels.sidebar.view) {
            (true, SidebarView::Files | SidebarView::Search) => {
                nav.place_mode_tabs(side, anchor, compact);
                let header_y = if floating {
                    side.y + 38.0
                } else {
                    side.y.max(center_y - 14.0)
                };
                if compact {
                    // 与视图切换器共用首行，文件树直接从工作区名称下方开始。
                    nav.folder_menu = Rect::new(
                        side.x + 8.0,
                        nav.mode_track.y,
                        (nav.mode_track.x - side.x - 12.0).max(0.0),
                        nav.mode_track.h,
                    )
                    .intersect(side);
                } else {
                    nav.place_header(side, header_y, show_filter);
                }

                let footer = Rect::new(
                    side.x,
                    (side.bottom() - FOOTER).max(side.y),
                    side.w,
                    FOOTER.min(side.h),
                )
                .intersect(side);
                nav.footer = footer;

                // 设置固定靠右。没有可定位的文档时，把空间留给更新和新建。
                let mut icon_btn = BUTTON.min(footer.h);
                if compact {
                    // 给新建、下拉、搜索、设置和可选工具都留出独立的点击区域。
                    let count = 4
                        + usize::from(show_filter)
                        + usize::from(show_locate)
                        + usize::from(update_width.is_some());
                    icon_btn =
                        icon_btn.min(((footer.w - 16.0) / count as f32 - 4.0).floor().max(0.0));
                }
                let btn_y = footer.y + (footer.h - icon_btn) * 0.5;
                let mut rx = footer.right() - 8.0;
                nav.settings = Rect::new(rx - icon_btn, btn_y, icon_btn, icon_btn).intersect(side);
                rx -= icon_btn + 4.0;
                if show_locate {
                    nav.locate =
                        Rect::new(rx - icon_btn, btn_y, icon_btn, icon_btn).intersect(side);
                    rx -= icon_btn + 4.0;
                }
                if compact {
                    if show_filter {
                        nav.tree_menu =
                            Rect::new(rx - icon_btn, btn_y, icon_btn, icon_btn).intersect(side);
                        rx -= icon_btn + 4.0;
                    }
                    nav.search =
                        Rect::new(rx - icon_btn, btn_y, icon_btn, icon_btn).intersect(side);
                    rx -= icon_btn + 4.0;
                }
                let split_x = footer.x + 8.0;
                let split_gap = 2.0;
                if let Some(width) = update_width {
                    let min_split = icon_btn * 2.0 + split_gap;
                    let room = (rx - split_x - min_split - 4.0).max(0.0);
                    let w = if width <= room {
                        width
                    } else if room >= icon_btn {
                        icon_btn
                    } else {
                        0.0
                    };
                    if w > 0.0 {
                        nav.update = Rect::new(rx - w, footer.y + (footer.h - 26.0) * 0.5, w, 26.0)
                            .intersect(side);
                        rx -= w + 4.0;
                    }
                }

                // 宽裕时在右侧留出一个按钮宽度的「更新」占位间距，新建与「▾」展开填充其余空间。
                let max_room = (rx - split_x).max(0.0);
                let reserve = if compact || nav.update.w > 0.0 {
                    0.0
                } else {
                    icon_btn + 4.0
                };
                let preferred_room = (max_room - reserve).max(0.0);
                let chev_w = icon_btn.min((max_room * 0.45).floor());
                let min_labeled = new_labels[1].1 + split_gap + chev_w;
                let split_total = if preferred_room >= min_labeled || nav.update.w > 0.0 {
                    preferred_room
                } else {
                    // 极窄侧栏优先借用空的更新预留位，再退化为纯加号。
                    max_room.min(min_labeled)
                };
                let available = (split_total - chev_w - split_gap).max(0.0);
                let main_w = if let Some((label, min_w)) = new_labels
                    .into_iter()
                    .find(|&(_, min_w)| min_w <= available)
                {
                    nav.new_label = Some(label);
                    (min_w + 4.0).max(82.0).min(available)
                } else {
                    available.min(icon_btn)
                };
                nav.new_note = Rect::new(split_x, btn_y, main_w, icon_btn).intersect(side);
                nav.new_menu = Rect::new(split_x + main_w + split_gap, btn_y, chev_w, icon_btn)
                    .intersect(side);

                if self.panels.sidebar.view == SidebarView::Files {
                    let row_x = side.x + 8.0;
                    let row_w = (side.w - 16.0).max(0.0);
                    let mut y = nav.folder_menu.bottom() + if compact { 8.0 } else { 4.0 };
                    if self.panels.sidebar.file_mode == super::SidebarFileMode::Tree
                        && !pinned_items.is_empty()
                    {
                        let head = Rect::new(row_x, y, row_w, SECTION_H).intersect(side);
                        nav.pinned_heading = Some(head);
                        y += SECTION_H;
                        let pin_collapsed = self.panels.sidebar.pinned_collapsed;
                        if !pin_collapsed {
                            for (path, is_dir) in pinned_items {
                                let row = Rect::new(row_x, y, row_w, QUICK_ROW).intersect(side);
                                nav.pinned_items.push((row, path, is_dir));
                                y += QUICK_ROW;
                            }
                        }
                        y += if pin_collapsed { 6.0 } else { 9.0 };
                    }
                    let tree_h = (footer.y - y).max(0.0);
                    self.layout.tree = Rect::new(side.x, y, side.w, tree_h);
                }
            }
            (false, SidebarView::Files) => {
                // 与工作区侧栏的第一行对齐。按钮、文稿和最近目录共用行宽与点击区域。
                let x = side.x + 10.0;
                let width = (side.w - 20.0).max(0.0);
                let top = if floating || self.layout.title_menu.height > 0. {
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
        let raw_pinned = ws.pinned_notes();
        if raw_pinned.is_empty() {
            return Vec::new();
        }
        let folders: Vec<(PathBuf, Option<PathBuf>)> = ws
            .folders()
            .map(|root| {
                let canon = plinth_config::files::canonicalize(root).ok();
                (root.to_path_buf(), canon)
            })
            .collect();
        let mut pinned: Vec<(PathBuf, bool)> = Vec::new();
        for path in raw_pinned {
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

    pub(crate) fn tree_rows_visible(&self) -> bool {
        self.panels.sidebar.view == SidebarView::Files
            && (!self.notebook_sidebar()
                || self.panels.sidebar.file_mode == super::SidebarFileMode::Tree)
    }

    pub(crate) fn sidebar_flat_list(&self) -> bool {
        self.notebook_sidebar()
            && self.panels.sidebar.view == SidebarView::Files
            && self.panels.sidebar.file_mode == super::SidebarFileMode::FlatList
    }

    pub(crate) fn sidebar_left_outline(&self) -> bool {
        self.notebook_sidebar()
            && self.panels.sidebar.view == SidebarView::Files
            && self.panels.sidebar.file_mode == super::SidebarFileMode::Outline
    }

    pub(in crate::app) fn set_notebook_file_mode(&mut self, mode: super::SidebarFileMode) {
        use super::SidebarFileMode::{FlatList, Outline, Tree};
        let prev = self.panels.sidebar.file_mode;
        let was_files = self.panels.sidebar.view == SidebarView::Files;
        if !was_files {
            self.set_sidebar_view(SidebarView::Files);
        }
        self.focus = Focus::Tree;
        if prev == mode {
            if !was_files {
                self.relayout();
                self.request_redraw();
            }
            return;
        }
        self.panels.tree.overflow = None;
        self.hits.tree_segments.clear();
        self.hits.tree_row_actions.clear();
        self.hits.cloud_badges.clear();
        self.panels.sidebar.file_mode = mode;
        self.panels.sidebar.file_mode_slide = self
            .motion_clock(
                plinth_config::Motion::Sidebar,
                crate::app::animation::SIDEBAR_ANIMATION,
            )
            .map(|clock| (prev, clock));
        match mode {
            FlatList => {
                self.sync_flat_notes();
                self.clamp_flat_scroll();
            }
            Outline => {
                self.sync_outline(web_time::Instant::now());
                self.panels.sidebar.left_outline_scroll =
                    self.left_outline_viewport().metrics().offset;
            }
            Tree => {}
        }
        self.relayout();
        self.request_redraw();
    }

    pub(crate) fn sidebar_list_row_height(&self) -> f32 {
        (self.fonts.ui + 14.0).max(27.0)
    }

    pub(crate) fn left_outline_viewport(&self) -> crate::ui::ScrollViewport {
        let count = self.panels.outline.left_visible.len();
        let content = count as f32 * self.sidebar_list_row_height() + 12.0;
        self.scroll_viewport(
            ScrollTarget::Tree,
            self.layout.tree,
            content,
            self.panels.sidebar.left_outline_scroll,
        )
    }

    fn active_sidebar_path(&self) -> Option<&Path> {
        let path = self.editor.active()?.path.as_deref()?;
        self.sidebar_tree()?.folder_of(path)?;
        Some(path)
    }

    pub(crate) fn left_outline_has_scrollbar(&self) -> bool {
        self.sidebar_left_outline() && self.left_outline_viewport().metrics().can_scroll()
    }

    pub(in crate::app) fn locate_active_note_in_tree(&mut self) {
        let Some(path) = self.active_sidebar_path().map(Path::to_owned) else {
            return;
        };
        if self.panels.sidebar.view != SidebarView::Files {
            self.set_sidebar_view(SidebarView::Files);
        }
        if self.panels.sidebar.file_mode != super::SidebarFileMode::Tree {
            self.set_notebook_file_mode(super::SidebarFileMode::Tree);
        }
        if let Some(ws) = self.sidebar_tree_mut() {
            ws.reveal(&path);
        }
        if let Some(row) = self.sidebar_tree().and_then(|ws| ws.row_of(&path)) {
            self.relayout();
            self.scroll_tree_to(row, true);
        } else {
            self.relayout();
        }
        self.focus = Focus::Tree;
        self.request_redraw();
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
            if nav.locate.contains(x, y) {
                return Some(SidebarTarget::Locate);
            }
            if nav.folder_menu.contains(x, y) {
                return Some(SidebarTarget::FolderMenu);
            }
            if nav.new_note.contains(x, y) {
                return Some(SidebarTarget::NewNote);
            }
            if nav.new_menu.contains(x, y) {
                return Some(SidebarTarget::NewMenu);
            }
            if nav.search.contains(x, y) {
                return Some(SidebarTarget::Search);
            }
            if nav.tree_menu.contains(x, y) {
                return Some(SidebarTarget::TreeMenu);
            }
            if nav.footer.contains(x, y) {
                return Some(SidebarTarget::Background);
            }
        }
        if self.notebook_sidebar()
            && matches!(
                self.panels.sidebar.view,
                SidebarView::Files | SidebarView::Search
            )
        {
            for &(rect, mode) in &nav.mode_tabs {
                if rect.w > 0.0 && rect.contains(x, y) {
                    return Some(SidebarTarget::ModeTab(mode));
                }
            }
            if self.sidebar_left_outline()
                && x < self.layout.tree.right() - crate::theme::SCROLLBAR_HIT
            {
                for &(row, idx, disclosure) in &nav.outline_rows {
                    if disclosure.is_some_and(|r| r.contains(x, y)) {
                        return Some(SidebarTarget::OutlineFold(idx));
                    }
                    if row.contains(x, y) {
                        return Some(SidebarTarget::OutlineItem(idx));
                    }
                }
            }
        }
        [
            (nav.new_note, SidebarTarget::NewNote),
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
            nav.pinned_heading
                .map(|r| (r, SidebarTarget::PinnedHeading)),
        )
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
            if self.sidebar_left_outline() {
                let tree = self.layout.tree;
                if tree.contains(x, y)
                    && !(self.left_outline_has_scrollbar()
                        && x >= tree.right() - crate::theme::SCROLLBAR_HIT)
                {
                    return Some(SidebarTarget::Background);
                }
            }
            // 文件树高度为零时，空白仍可点击。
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
            SidebarTarget::ModeTab(mode) => {
                self.set_notebook_file_mode(mode);
            }
            SidebarTarget::OutlineItem(idx) => {
                self.jump_to_outline(idx);
            }
            SidebarTarget::OutlineFold(idx) => {
                let folded = self.panels.sidebar.left_outline_folded.contains(&idx);
                self.set_left_heading_folded(idx, !folded);
            }
            SidebarTarget::Locate => {
                self.locate_active_note_in_tree();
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
            SidebarTarget::FolderMenu => {
                let menu = self.panels.sidebar.navigation.folder_menu;
                self.open_notebook_workspaces((menu.x, menu.bottom() + 4.0));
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
                let at = if menu.y >= self.panels.sidebar.navigation.footer.y {
                    (menu.x, menu.y - 4.0)
                } else {
                    menu_below(menu)
                };
                self.open_context_menu(MenuTarget::TreeTools, at);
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
                let button = self.panels.sidebar.navigation.new_note;
                let anchor_x = if button.w > 0.0 {
                    button.x
                } else {
                    self.panels.sidebar.navigation.new_menu.x
                };
                let anchor_y = self.panels.sidebar.navigation.new_menu.y - 4.0;
                self.open_context_menu(MenuTarget::SidebarNew, (anchor_x, anchor_y));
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
                if self.panels.sidebar.file_mode != super::SidebarFileMode::Tree {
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
            SidebarTarget::PinnedHeading => {
                let slot = &mut self.panels.sidebar.pinned_collapsed;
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
            self.refresh_flat_note(&path);
            if self.note_in_library(&path) {
                self.note_links_changed(false, std::slice::from_ref(&path));
                self.notebook_search_changed(false, std::slice::from_ref(&path));
            }
        }
    }
}

#[test]
fn header_keeps_search_between_workspace_and_filter_at_every_width() {
    for width in [250.0, 155.0, 100.0, 80.0] {
        let side = Rect::new(8.0, 8.0, width, 600.0);
        let mut nav = Navigation::default();
        nav.place_header(side, TOP_BAR_END + 4., true);
        assert!(nav.folder_menu.w > 0.0);
        assert_eq!(nav.folder_menu.y, nav.search.y);
        assert_eq!(nav.search.y, nav.tree_menu.y);
        assert!(nav.search.x >= nav.folder_menu.right());
        assert!(nav.search.w > 0.0 && nav.search.w == nav.tree_menu.w);
        assert!(nav.search.right() <= nav.tree_menu.x);
        assert!(nav.tree_menu.right() <= side.right());

        let mut outline_nav = Navigation::default();
        outline_nav.place_header(side, TOP_BAR_END + 4., false);
        assert!(outline_nav.folder_menu.w > 0.0);
        assert_eq!(outline_nav.tree_menu.w, 0.0);
        assert!(outline_nav.search.x >= outline_nav.folder_menu.right());
        assert!(outline_nav.search.right() <= side.right());
    }
}

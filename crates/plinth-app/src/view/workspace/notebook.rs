//! Compact file navigation for local writing windows.

use super::*;
use crate::app::workspace::notebook::SidebarTarget;
use plinth_i18n::t;

pub(super) fn outline_tab_icon(app: &App) -> icons::LucideIcon {
    if app.window.app_menu {
        icons::LucideIcon::ListTree
    } else {
        icons::LucideIcon::List
    }
}

pub(super) fn draw_top_tools(app: &App, frame: &mut Frame<'_>) {
    use crate::layout::SidebarView;

    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let top_bar = Rect::new(clip.x, 0.0, clip.w, TOP_BAR_END);
    frame.rect_clipped(top_bar, crate::view::workspace_sidebar_bg(app), 0.0, clip);
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);

    if nav.outline.w > 0.0 {
        let outline = nav.outline;
        let outline_active = app.panels.sidebar.view == SidebarView::Outline;
        let hovered = hot(SidebarTarget::OutlineToggle);
        draw_button(frame, p, outline, clip, hovered, outline_active);
        let color = if outline_active || hovered {
            p.text
        } else {
            p.chrome_icon()
        };
        icons::lucide(
            frame,
            outline_tab_icon(app),
            center(outline),
            14.5,
            color,
            outline,
        );
    }
}

/// 绘制写作工作区侧栏顶部的两段产品入口：
/// 1) 标题栏行内的工作区下拉切换器（语义图标 + 名称 + 下箭头）；
/// 2) 无边框半透明搜索胶囊（右侧附 `⌘P` 键帽），点击打开统一命令与搜索面板。
pub(super) fn draw_workspace_header(app: &App, frame: &mut Frame<'_>) {
    let Some(root) = app.library_root() else {
        return;
    };
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let side_bg = crate::view::workspace_sidebar_bg(app);
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);
    let folders_open = app.notebook_menu_open(SidebarTarget::FolderMenu);
    let switching = matches!(app.file_hover(), Some(crate::app::DropZone::NotebookSwitch));

    let switcher = nav.folder_menu;
    if switcher.w > 0.0 && switcher.h > 0.0 {
        let hovered = hot(SidebarTarget::FolderMenu);
        draw_button(frame, p, switcher, clip, hovered, folders_open);
        if switching {
            frame.rect_clipped(switcher, p.accent.alpha(0.13), RADIUS_ROW, clip);
        }
        let raw_name = app
            .workspaces
            .find_by_path(root)
            .map(|w| w.name.clone())
            .unwrap_or_else(|| plinth_editor::display_name(root).into_owned());
        let cy = center(switcher).1;
        let kind_icon = match app.workspace_menu_icon_kind(root) {
            crate::app::WorkspaceMenuIcon::Builtin => (icons::LucideIcon::Bookmark, p.accent),
            crate::app::WorkspaceMenuIcon::Cloud => (icons::LucideIcon::Cloud, p.accent),
            crate::app::WorkspaceMenuIcon::Local => (icons::LucideIcon::Folder, p.text_muted),
        };
        icons::lucide(
            frame,
            kind_icon.0,
            (switcher.x + 13.0, cy),
            14.5,
            kind_icon.1,
            switcher,
        );

        let size = app.fonts.ui;
        let name_x = switcher.x + 26.0;
        let max_w = (switcher.right() - 20.0 - name_x).max(0.0);
        let semibold = plinth_render::Faux {
            bold: false,
            italic: false,
            weight: Some(600),
        };
        let label = crate::layout::fit_text(&raw_name, max_w, false, |text| {
            frame.measure_faux(FontKind::Ui, semibold, size, text)
        });
        let name_base = super::super::text::ui_baseline(app, switcher, size);
        let name_end = frame.text_faux(
            FontKind::Ui,
            semibold,
            size,
            name_x,
            name_base,
            &label,
            p.text,
            switcher,
        );
        let chev_color = if hovered || folders_open {
            p.text
        } else {
            p.chrome_icon()
        };
        icons::chevron(
            frame,
            (name_end + 7.0, cy + 0.5),
            5.5,
            crate::icons::Direction::Down,
            chev_color,
            switcher,
        );
    }

    let search = nav.search;
    if search.w > 0.0 && search.h > 0.0 {
        let hovered = hot(SidebarTarget::Search);
        let fill = if p.dark {
            over(
                side_bg,
                Color::hex(0xFFFFFF).alpha(if hovered { 0.09 } else { 0.055 }),
            )
        } else {
            over(
                side_bg,
                Color::hex(0xFFFFFF).alpha(if hovered { 0.90 } else { 0.64 }),
            )
        };
        frame.rect_clipped(search, fill, 8.0, clip);
        let cy = center(search).1;
        let icon_color = if hovered { p.text } else { p.text_dim };
        icons::lucide(
            frame,
            icons::LucideIcon::Search,
            (search.x + 14.0, cy),
            13.5,
            icon_color,
            search,
        );
        let key = crate::keymap::shortcut(Action::QuickOpen).unwrap_or_else(|| "⌘P".to_owned());
        let key_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &key);
        let badge_w = key_w + 10.0;
        let badge = Rect::new(
            search.right() - 6.0 - badge_w,
            (cy - 9.0).round(),
            badge_w,
            18.0,
        );
        if badge.x > search.x + 36.0 {
            frame.rect_clipped(badge, p.tab_strip_hover(), 4.0, search);
            ui_text_small(frame, app, badge.x + 5.0, badge, &key, p.text_dim, badge);
        }
        let text_x = search.x + 28.0;
        let text_max = ((if badge.x > text_x {
            badge.x - 6.0
        } else {
            search.right() - 8.0
        }) - text_x)
            .max(0.0);
        let placeholder = ellipsize(
            frame,
            t!("workspace-sidebar-search-placeholder"),
            app.fonts.ui_small,
            text_max,
        );
        ui_text_small(
            frame,
            app,
            text_x,
            search,
            &placeholder,
            if hovered { p.text_muted } else { p.text_dim },
            search,
        );
    }
}

/// 绘制写作侧栏分组标题（「置顶 / 最近 / 文档」）：左对齐小号半粗体标题，悬停或已折叠时在文字后显示折叠箭头。
fn draw_section_heading(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    title: &str,
    max_title_right: f32,
    collapsed: bool,
    hovered: bool,
) {
    let p = &app.palette;
    let clip = app.layout.sidebar;
    let text_x = app.layout.sidebar.x + 14.0;
    let chevron_space = if collapsed || hovered { 18.0 } else { 0.0 };
    let max_w = (max_title_right - text_x - chevron_space).max(0.0);
    let shown = ellipsize(frame, title, app.fonts.ui_small, max_w);
    let semibold = plinth_render::Faux {
        bold: false,
        italic: false,
        weight: Some(600),
    };
    let color = if hovered { p.text_muted } else { p.text_dim };
    let baseline = super::super::text::ui_baseline(app, row, app.fonts.ui_small);
    let end_x = frame.text_faux(
        FontKind::Ui,
        semibold,
        app.fonts.ui_small,
        text_x,
        baseline,
        &shown,
        color,
        row.intersect(clip),
    );
    if collapsed || hovered {
        let dir = if collapsed {
            crate::icons::Direction::Right
        } else {
            crate::icons::Direction::Down
        };
        icons::chevron(
            frame,
            (end_x + 8.0, center(row).1 + 0.5),
            4.8,
            dir,
            color,
            row.intersect(clip),
        );
    }
}

/// 绘制写作侧栏「置顶」与「最近」可折叠快捷分组及各自列表行。
pub(super) fn draw_quick_sections(app: &App, frame: &mut Frame<'_>) {
    use crate::app::workspace::notebook::SidebarSection;
    if app.panels.sidebar.view != crate::layout::SidebarView::Files {
        return;
    }
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let side_bg = crate::view::workspace_sidebar_bg(app);
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);
    let active_path = app
        .editor
        .active()
        .filter(|_| !app.library_shown() && !app.tree_open_pending())
        .and_then(|d| d.path.as_deref());
    let active_fill = over(side_bg, p.accent.alpha(if p.dark { 0.17 } else { 0.11 }));
    let active_text = if p.dark {
        over(p.text, p.accent.alpha(0.35))
    } else {
        over(p.accent, p.text.alpha(0.28))
    };
    let medium = plinth_render::Faux {
        bold: false,
        italic: false,
        weight: Some(500),
    };

    for &(head, section) in &nav.sections {
        if head.w <= 0.0 || head.h <= 0.0 {
            continue;
        }
        let label = match section {
            SidebarSection::Pinned => t!("workspace-sidebar-pinned"),
            SidebarSection::Recent => t!("workspace-sidebar-recent"),
            SidebarSection::Docs => t!("workspace-sidebar-documents"),
        };
        let collapsed = app.panels.sidebar.collapsed_sections[section.index()];
        draw_section_heading(
            app,
            frame,
            head,
            label,
            head.right() - 8.0,
            collapsed,
            hot(SidebarTarget::Section(section)),
        );
        if collapsed {
            continue;
        }
        match section {
            SidebarSection::Pinned => {
                for (i, (row, path)) in nav.pinned_notes.iter().enumerate() {
                    if row.w <= 0.0 || row.h <= 0.0 {
                        continue;
                    }
                    let active = active_path == Some(path.as_path());
                    let hovered = hot(SidebarTarget::PinnedNote(i));
                    let pill = Rect::new(row.x, row.y + 1.0, row.w, (row.h - 2.0).max(0.0));
                    if active {
                        frame.rect_clipped(pill, active_fill, 6.0, clip);
                    } else if hovered {
                        frame.rect_clipped(pill, over(side_bg, p.tab_strip_hover()), 6.0, clip);
                    }
                    let cy = center(*row).1;
                    icons::lucide(
                        frame,
                        icons::LucideIcon::Pin,
                        (row.x + 13.0, cy),
                        13.0,
                        p.accent.alpha(0.9),
                        *row,
                    );
                    let raw = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default();
                    let name = app.note_display_name(raw);
                    let text_x = row.x + 25.0;
                    let text_w = (row.right() - 8.0 - text_x).max(0.0);
                    let shown = ellipsize(frame, name, app.fonts.ui, text_w);
                    if active {
                        let base = super::super::text::ui_baseline(app, *row, app.fonts.ui);
                        frame.text_faux(
                            FontKind::Ui,
                            medium,
                            app.fonts.ui,
                            text_x,
                            base,
                            &shown,
                            active_text,
                            *row,
                        );
                    } else {
                        ui_text(frame, app, text_x, *row, &shown, p.text, *row);
                    }
                }
            }
            SidebarSection::Recent => {
                for (i, (row, path, modified_secs)) in nav.recent_notes.iter().enumerate() {
                    if row.w <= 0.0 || row.h <= 0.0 {
                        continue;
                    }
                    let active = active_path == Some(path.as_path());
                    let hovered = hot(SidebarTarget::RecentNote(i));
                    let pill = Rect::new(row.x, row.y + 1.0, row.w, (row.h - 2.0).max(0.0));
                    if active {
                        frame.rect_clipped(pill, active_fill, 6.0, clip);
                    } else if hovered {
                        frame.rect_clipped(pill, over(side_bg, p.tab_strip_hover()), 6.0, clip);
                    }
                    let cy = center(*row).1;
                    let icon_color = if active { p.accent } else { p.text_dim };
                    icons::file(
                        frame,
                        (row.x + 13.0 - icons::FILE_WIDTH * 0.5, (cy - 7.5).round()),
                        crate::icons::FileGlyph::Text,
                        icon_color,
                        *row,
                    );
                    let meta =
                        crate::app::workspace::flat_list::format_relative_time(*modified_secs);
                    let meta_w = if meta.is_empty() {
                        0.0
                    } else {
                        frame.measure(FontKind::Ui, app.fonts.ui_small, &meta)
                    };
                    let text_x = row.x + 25.0;
                    let text_right = if !meta.is_empty() && row.w > meta_w + 76.0 {
                        let meta_x = row.right() - 8.0 - meta_w;
                        ui_text_small(frame, app, meta_x, *row, &meta, p.text_dim, *row);
                        meta_x - 8.0
                    } else {
                        row.right() - 8.0
                    };
                    let raw = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default();
                    let name = app.note_display_name(raw);
                    let shown =
                        ellipsize(frame, name, app.fonts.ui, (text_right - text_x).max(0.0));
                    if active {
                        let base = super::super::text::ui_baseline(app, *row, app.fonts.ui);
                        frame.text_faux(
                            FontKind::Ui,
                            medium,
                            app.fonts.ui,
                            text_x,
                            base,
                            &shown,
                            active_text,
                            *row,
                        );
                    } else {
                        ui_text(frame, app, text_x, *row, &shown, p.text, *row);
                    }
                }
            }
            SidebarSection::Docs => {}
        }
    }
}

pub(super) fn draw_explorer_bar(app: &App, frame: &mut Frame<'_>) {
    use crate::app::workspace::notebook::SidebarSection;
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let exp = nav.explorer_bar;
    if exp.w <= 0.0 || exp.h <= 0.0 {
        return;
    }
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);
    let flat = app.panels.sidebar.file_mode == crate::app::workspace::SidebarFileMode::FlatList;
    let tools_open = app.notebook_menu_open(SidebarTarget::TreeMenu);
    let (mx, my) = app.mouse();
    let show_tools = tools_open
        || exp.contains(mx, my)
        || matches!(
            app.pointer.hover,
            Hover::NotebookNav(
                SidebarTarget::NewFolder
                    | SidebarTarget::TreeMenu
                    | SidebarTarget::ViewModeToggle
                    | SidebarTarget::CollapseAll
            )
        );
    let collapsed = app.panels.sidebar.collapsed_sections[SidebarSection::Docs.index()];
    let max_title_right = if show_tools && nav.new_folder.w > 0.0 {
        nav.new_folder.x - 4.0
    } else {
        exp.right() - 10.0
    };
    draw_section_heading(
        app,
        frame,
        exp,
        t!("workspace-sidebar-documents"),
        max_title_right,
        collapsed,
        exp.contains(mx, my) || hot(SidebarTarget::Section(SidebarSection::Docs)),
    );
    if !show_tools {
        return;
    }

    let items = [
        (
            nav.new_folder,
            SidebarTarget::NewFolder,
            false,
            icons::LucideIcon::FolderPlus,
            13.5_f32,
        ),
        (
            nav.tree_menu,
            SidebarTarget::TreeMenu,
            tools_open,
            icons::LucideIcon::ArrowUpNarrowWide,
            13.5_f32,
        ),
        (
            nav.view_mode,
            SidebarTarget::ViewModeToggle,
            flat,
            if flat {
                icons::LucideIcon::FolderTree
            } else {
                icons::LucideIcon::LayoutList
            },
            13.5_f32,
        ),
        (
            nav.collapse_all,
            SidebarTarget::CollapseAll,
            false,
            if app.tree_has_expanded_folders() {
                icons::LucideIcon::ChevronsDownUp
            } else {
                icons::LucideIcon::ChevronsUpDown
            },
            13.5_f32,
        ),
    ];
    for (rect, target, pressed, icon, size) in items {
        if rect.w <= 0.0 {
            continue;
        }
        let hovered = hot(target);
        draw_button(frame, p, rect, clip, hovered, pressed);
        let color = if pressed {
            p.accent
        } else if hovered {
            p.text
        } else {
            p.text_dim
        };
        icons::lucide(frame, icon, center(rect), size, color, rect);
    }
}

pub(super) fn draw_footer(app: &App, frame: &mut Frame<'_>) {
    let opacity = app.sidebar_footer_opacity();
    if opacity <= 0.0 || app.library_root().is_none() {
        return;
    }
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let footer = nav.footer;
    if footer.w <= 0.0 || footer.h <= 0.0 {
        return;
    }
    let side_bg = crate::view::workspace_sidebar_bg(app);
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);

    frame.rect_clipped(footer, side_bg, 0.0, clip);
    frame.with_opacity(opacity, |frame| {
        let new_menu = nav.new_menu;
        if new_menu.w > 0.0 && new_menu.h > 0.0 {
            let new_open = app.notebook_menu_open(SidebarTarget::NewMenu);
            let new_hovered = hot(SidebarTarget::NewMenu);
            let pill_fill = if p.dark {
                over(
                    side_bg,
                    Color::hex(0xFFFFFF).alpha(if new_open || new_hovered { 0.10 } else { 0.06 }),
                )
            } else {
                over(
                    side_bg,
                    Color::hex(0xFFFFFF).alpha(if new_open || new_hovered { 0.92 } else { 0.66 }),
                )
            };
            frame.rect_clipped(new_menu, pill_fill, 8.0, clip);
            icons::lucide(
                frame,
                icons::LucideIcon::Plus,
                (new_menu.x + 15.0, center(new_menu).1),
                14.0,
                p.accent,
                new_menu,
            );
            let medium = plinth_render::Faux {
                bold: false,
                italic: false,
                weight: Some(500),
            };
            let text_x = new_menu.x + 26.0;
            let text_w = (new_menu.right() - 8.0 - text_x).max(0.0);
            let label = ellipsize(frame, t!("workspace-sidebar-new"), app.fonts.ui, text_w);
            let base = super::super::text::ui_baseline(app, new_menu, app.fonts.ui);
            frame.text_faux(
                FontKind::Ui,
                medium,
                app.fonts.ui,
                text_x,
                base,
                &label,
                p.text,
                new_menu,
            );
        }

        let settings = nav.settings;
        if settings.w > 0.0 && settings.h > 0.0 {
            let hovered = hot(SidebarTarget::Settings);
            draw_button(frame, p, settings, clip, hovered, false);
            let color = if hovered { p.text } else { p.text_muted };
            icons::lucide(
                frame,
                icons::LucideIcon::Settings,
                center(settings),
                15.0,
                color,
                settings,
            );
        }
    });
}

pub(super) fn draw_empty_sidebar(app: &App, frame: &mut Frame<'_>) {
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let open = nav.open_folder;
    if open.h <= 0.0 {
        return;
    }
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);
    let (cx, _) = center(open);
    let tile = Rect::new(cx - 18.0, open.y - 46.0, 36.0, 36.0);
    frame.rect_clipped(tile, p.editor_bg, 8.0, clip);
    let tile_outline = icons::rounded_outline(tile.x, tile.y, tile.w, tile.h, 8.0);
    frame.stroke(&tile_outline, 1.0, p.chrome_border(), clip);
    icons::folder_small(frame, center(tile), p.accent, clip);

    let text = t!("workspace-notebook-open-folder");
    let button = open;
    let open_hovered = hot(SidebarTarget::OpenFolder);
    frame.rect_clipped(
        button,
        if open_hovered { p.hover } else { p.editor_bg },
        RADIUS_ROW,
        clip,
    );
    let btn_outline = icons::rounded_outline(button.x, button.y, button.w, button.h, RADIUS_ROW);
    frame.stroke(
        &btn_outline,
        1.0,
        if open_hovered {
            p.accent.alpha(0.55)
        } else {
            p.chrome_border()
        },
        clip,
    );
    let label = ellipsize(frame, text, app.fonts.ui, (button.w - 12.0).max(0.0));
    let left = cx - frame.measure(FontKind::Ui, app.fonts.ui, &label) / 2.0;
    ui_text(frame, app, left, button, &label, p.text, button);

    if !nav.recent.is_empty() {
        let sep_y = open.bottom() + 7.0;
        frame.rect_clipped(
            Rect::new(clip.x + 18.0, sep_y, (clip.w - 36.0).max(0.0), 1.0),
            p.separator,
            0.0,
            clip,
        );
    }

    for &(row, i) in &nav.recent {
        let Some(path) = app.state.recent.get(i) else {
            continue;
        };
        let hovered = hot(SidebarTarget::Recent(i));
        draw_button(frame, p, row, clip, hovered, false);
        let name = app.recent_title(path);
        let dot_color = p
            .project_badge(&name, app.state.badge_color(path))
            .background;
        let dot = Rect::new(row.x + 10.0, (center(row).1 - 3.5).round(), 7.0, 7.0);
        frame.rect_clipped(dot, dot_color, 3.5, row);
        let name = ellipsize(frame, &name, app.fonts.ui, (row.w - 30.0).max(0.0));
        let color = if hovered { p.text } else { p.text_muted };
        ui_text(frame, app, row.x + 25.0, row, &name, color, row);
    }
    let more = nav.more;
    let more_hovered = hot(SidebarTarget::MoreFolders);
    draw_button(frame, p, more, clip, more_hovered, false);
    icons::more(frame, (more.x + 13.0, center(more).1), p.text_muted, more);
    ui_text(
        frame,
        app,
        more.x + 25.0,
        more,
        t!("workspace-notebook-more-folders"),
        if more_hovered { p.text } else { p.text_muted },
        more,
    );
}

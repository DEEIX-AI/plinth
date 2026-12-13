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
    frame.rect_clipped(top_bar, p.secondary_bg(), 0.0, clip);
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
/// 1) 工作区下拉切换器 + 右侧新建笔记按钮；
/// 2) 打开统一 `⌘P` 命令与搜索面板的触发搜索栏。
pub(super) fn draw_workspace_header(app: &App, frame: &mut Frame<'_>) {
    let Some(root) = app.library_root() else {
        return;
    };
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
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
        let badge = p.project_badge(&raw_name, app.state.badge_color(root));
        let badge_rect = Rect::new(switcher.x + 6.0, (cy - 9.0).round(), 18.0, 18.0);
        frame.rect_clipped(badge_rect, badge.background, 5.0, switcher);
        let bold = plinth_render::Faux {
            bold: true,
            italic: false,
            weight: None,
        };
        let initials_w = frame.measure_faux(FontKind::Ui, bold, 9.5, &badge.initials);
        let initials_base = super::super::text::ui_baseline(app, badge_rect, 9.5);
        frame.text_faux(
            FontKind::Ui,
            bold,
            9.5,
            badge_rect.x + (badge_rect.w - initials_w) / 2.0,
            initials_base,
            &badge.initials,
            badge.text,
            switcher,
        );

        let size = app.fonts.ui;
        let name_x = badge_rect.right() + 7.0;
        let max_w = (switcher.right() - 22.0 - name_x).max(0.0);
        let medium = plinth_render::Faux {
            bold: false,
            italic: false,
            weight: Some(500),
        };
        let label = crate::layout::fit_text(&raw_name, max_w, false, |text| {
            frame.measure_faux(FontKind::Ui, medium, size, text)
        });
        let name_base = super::super::text::ui_baseline(app, switcher, size);
        let name_end = frame.text_faux(
            FontKind::Ui,
            medium,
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
            (name_end + 8.0, cy + 0.5),
            5.5,
            crate::icons::Direction::Down,
            chev_color,
            switcher,
        );
    }

    let new_note = nav.new_note;
    if new_note.w > 0.0 && new_note.h > 0.0 {
        let hovered = hot(SidebarTarget::NewNote);
        let bg = if hovered { p.hover } else { p.editor_bg };
        frame.rect_clipped(new_note, bg, 6.0, clip);
        let outline = icons::rounded_outline(new_note.x, new_note.y, new_note.w, new_note.h, 6.0);
        frame.stroke(&outline, 1.0, p.chrome_border(), clip);
        let color = if hovered { p.text } else { p.chrome_icon() };
        icons::lucide(
            frame,
            icons::LucideIcon::FilePlus,
            center(new_note),
            14.5,
            color,
            new_note,
        );
    }

    let search = nav.search;
    if search.w > 0.0 && search.h > 0.0 {
        let hovered = hot(SidebarTarget::Search);
        let fill = if hovered {
            over(p.secondary_bg(), p.hover)
        } else {
            p.editor_bg
        };
        frame.rect_clipped(search, fill, 7.0, clip);
        let outline = icons::rounded_outline(search.x, search.y, search.w, search.h, 7.0);
        frame.stroke(
            &outline,
            1.0,
            if hovered {
                p.accent.alpha(0.45)
            } else {
                p.chrome_border()
            },
            clip,
        );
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
            frame.rect_clipped(badge, p.hover, 4.0, search);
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

pub(super) fn draw_explorer_bar(app: &App, frame: &mut Frame<'_>) {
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

    let title = ellipsize(
        frame,
        t!("workspace-sidebar-documents"),
        app.fonts.ui_small,
        (nav.new_folder.x - (exp.x + 14.0) - 6.0).max(0.0),
    );
    ui_text_small(frame, app, exp.x + 14.0, exp, &title, p.text_dim, exp);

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
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);

    frame.rect_clipped(footer, p.secondary_bg(), 0.0, clip);
    frame.with_opacity(opacity, |frame| {
        frame.rect_clipped(
            Rect::new(footer.x, footer.y, footer.w, 1.0),
            p.chrome_border(),
            0.0,
            clip,
        );

        let settings = nav.settings;
        if settings.w > 0.0 {
            let hovered = hot(SidebarTarget::Settings);
            draw_button(frame, p, settings, clip, hovered, false);
            let color = if hovered { p.text } else { p.text_muted };
            let cy = center(settings).1;
            icons::lucide(
                frame,
                icons::LucideIcon::Settings,
                (settings.x + 14.0, cy),
                14.0,
                color,
                settings,
            );
            let shortcut =
                crate::keymap::shortcut(Action::Settings).unwrap_or_else(|| "⌘,".to_owned());
            let sw = frame.measure(FontKind::Ui, app.fonts.ui_small, &shortcut);
            if settings.w > sw + 56.0 {
                ui_text_small(
                    frame,
                    app,
                    settings.right() - sw - 8.0,
                    settings,
                    &shortcut,
                    p.text_dim,
                    settings,
                );
            }
            let label = ellipsize(
                frame,
                t!("workspace-tip-settings"),
                app.fonts.ui_small,
                (settings.w - sw - 44.0).max(0.0),
            );
            ui_text_small(
                frame,
                app,
                settings.x + 28.0,
                settings,
                &label,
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

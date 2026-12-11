//! Compact file navigation for local writing windows.

use super::*;
use crate::app::workspace::notebook::SidebarTarget;
use plinth_i18n::t;

pub(super) fn draw_top_tools(app: &App, frame: &mut Frame<'_>) {
    use crate::layout::SidebarView;

    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let top_bar = Rect::new(clip.x, 0.0, clip.w, (TOP_BAR_END - 1.0).max(0.0));
    frame.rect_clipped(top_bar, p.secondary_bg(), 0.0, clip);
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);

    if nav.files_tab.w > 0.0 {
        let tabs = [
            (
                nav.files_tab,
                SidebarView::Files,
                SidebarTarget::FilesTab,
                icons::LucideIcon::Folder,
            ),
            (
                nav.search,
                SidebarView::Search,
                SidebarTarget::Search,
                icons::LucideIcon::Search,
            ),
            (
                nav.outline,
                SidebarView::Outline,
                SidebarTarget::OutlineToggle,
                icons::LucideIcon::ListTree,
            ),
        ];
        let track_bounds =
            tabs.iter()
                .filter(|(r, ..)| r.w > 0.0)
                .fold(None::<Rect>, |acc, (r, ..)| {
                    Some(match acc {
                        Some(a) => Rect::new(
                            a.x.min(r.x),
                            a.y.min(r.y),
                            a.right().max(r.right()) - a.x.min(r.x),
                            a.bottom().max(r.bottom()) - a.y.min(r.y),
                        ),
                        None => *r,
                    })
                });
        if let Some(group) = track_bounds {
            let track = Rect::new(group.x - 2.0, group.y - 2.0, group.w + 4.0, group.h + 4.0);
            frame.rect_clipped(track, p.hover, RADIUS_TAB, clip);
        }

        let track_bg = over(crate::view::workspace_sidebar_bg(app), p.hover);
        let (raised, edge) = segment_colors(p, track_bg);
        let at = |view: SidebarView| {
            tabs.iter()
                .find(|(r, v, ..)| *v == view && r.w > 0.0)
                .map(|(r, ..)| *r)
        };
        if let Some(to) = at(app.panels.sidebar.view) {
            let slot = match app
                .panels
                .sidebar
                .view_slide
                .and_then(|(from, clock)| Some((at(from)?, clock)))
            {
                Some((from, clock)) => Rect::new(clock.between(from.x, to.x), to.y, to.w, to.h),
                None => to,
            };
            frame.rect_clipped(slot, edge, RADIUS_ROW, clip);
            frame.rect_clipped(slot.inset(0.5, 0.5), raised, RADIUS_ROW - 0.5, clip);
        }

        for &(rect, view, target, icon) in &tabs {
            if rect.w <= 0.0 {
                continue;
            }
            let on = app.panels.sidebar.view == view;
            let hovered = hot(target);
            if !on && hovered {
                frame.rect_clipped(rect, p.hover, RADIUS_ROW, clip);
            }
            let color = if hovered { p.text } else { p.text_muted };
            icons::lucide(frame, icon, center(rect), 14.5, color, clip);
        }
    } else if nav.outline.w > 0.0 {
        let outline = nav.outline;
        let outline_active = app.panels.sidebar.view == SidebarView::Outline;
        let hovered = hot(SidebarTarget::OutlineToggle);
        draw_button(frame, p, outline, clip, hovered, outline_active);
        let color = if outline_active || hovered {
            p.text
        } else {
            p.text_muted
        };
        icons::lucide(
            frame,
            icons::LucideIcon::ListTree,
            center(outline),
            15.0,
            color,
            outline,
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

    let items = [
        (
            nav.new_note,
            SidebarTarget::NewNote,
            false,
            icons::LucideIcon::FilePlus,
            15.5_f32,
        ),
        (
            nav.new_folder,
            SidebarTarget::NewFolder,
            false,
            icons::LucideIcon::FolderPlus,
            15.5_f32,
        ),
        (
            nav.tree_menu,
            SidebarTarget::TreeMenu,
            tools_open,
            icons::LucideIcon::ArrowUpNarrowWide,
            15.0_f32,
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
            15.0_f32,
        ),
        (
            nav.collapse_all,
            SidebarTarget::CollapseAll,
            false,
            icons::LucideIcon::ChevronsDownUp,
            15.0_f32,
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
            p.text_muted
        };
        icons::lucide(frame, icon, center(rect), size, color, rect);
    }
}

pub(super) fn draw_footer(app: &App, frame: &mut Frame<'_>) {
    let opacity = app.sidebar_footer_opacity();
    if opacity <= 0.0 {
        return;
    }
    let Some(root) = app.library_root() else {
        return;
    };
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let footer = nav.footer;
    if footer.w <= 0.0 || footer.h <= 0.0 {
        return;
    }
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);
    let folders_open = app.notebook_menu_open(SidebarTarget::FolderMenu);
    let switching = matches!(app.file_hover(), Some(crate::app::DropZone::NotebookSwitch));

    frame.rect_clipped(footer, p.secondary_bg(), 0.0, clip);
    frame.with_opacity(opacity, |frame| {
        frame.rect_clipped(
            Rect::new(footer.x, footer.y, footer.w, 1.0),
            p.chrome_border(),
            0.0,
            clip,
        );

        let title = nav.folder_menu;
        if title.w > 0.0 {
            draw_button(
                frame,
                p,
                title,
                clip,
                hot(SidebarTarget::FolderMenu),
                folders_open,
            );
            if switching {
                frame.rect_clipped(title, p.accent.alpha(0.13), RADIUS_ROW, clip);
            }
            let name = plinth_editor::display_name(root);
            let cy = center(title).1;
            let badge = p.project_badge(&name, app.state.badge_color(root));
            let badge_rect = Rect::new(title.x + 8.0, (cy - 9.0).round(), 18.0, 18.0);
            frame.rect_clipped(badge_rect, badge.background, 5.0, title);
            let w = frame.measure(FontKind::Ui, app.fonts.initials, &badge.initials);
            caps_label(
                frame,
                app,
                app.fonts.initials,
                (badge_rect.x + (badge_rect.w - w) / 2.0, badge_rect),
                &badge.initials,
                badge.text,
                badge_rect,
            );

            let size = app.fonts.ui;
            let name_x = badge_rect.right() + 7.0;
            let max_w = (title.right() - 20.0 - name_x).max(0.0);
            let name = crate::layout::fit_text(&name, max_w, false, |text| {
                frame.measure(FontKind::Ui, size, text)
            });
            let end_x = ui_text(frame, app, name_x, title, &name, p.text, title);
            let arrow_x = (end_x + 8.0).min(title.right() - 8.0);
            if arrow_x > end_x + 3.0 {
                icons::chevron(
                    frame,
                    (arrow_x, cy + 0.5),
                    5.5,
                    icons::Direction::Down,
                    p.text_muted,
                    title,
                );
            }
        }

        let settings = nav.settings;
        if settings.w > 0.0 {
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

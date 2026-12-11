//! Compact file navigation for local writing windows.

use super::*;
use crate::app::workspace::notebook::SidebarTarget;
use plinth_i18n::t;

pub(super) fn draw_top_tools(app: &App, frame: &mut Frame<'_>) {
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let top_bar = Rect::new(clip.x, 0.0, clip.w, (TOP_BAR_END - 1.0).max(0.0));
    frame.rect_clipped(top_bar, p.tab_strip_bg(), 0.0, clip);
    let hot = |target| app.pointer.hover == Hover::NotebookNav(target);
    let files_active = app.panels.sidebar.view == crate::layout::SidebarView::Files;
    let outline_active = app.panels.sidebar.view == crate::layout::SidebarView::Outline;
    let search_active = app.panels.sidebar.view == crate::layout::SidebarView::Search;

    let files = nav.files_tab;
    if files.w > 0.0 {
        draw_button(
            frame,
            p,
            files,
            clip,
            hot(SidebarTarget::FilesTab),
            files_active,
        );
        let color = if files_active { p.text } else { p.text_muted };
        icons::folder_small(frame, center(files), color, files);
    }

    let search = nav.search;
    if search.w > 0.0 {
        draw_button(
            frame,
            p,
            search,
            clip,
            hot(SidebarTarget::Search),
            search_active,
        );
        let color = if search_active { p.text } else { p.text_muted };
        icons::magnifier(frame, center(search), color, search);
    }

    let outline = nav.outline;
    if outline.w > 0.0 {
        draw_button(
            frame,
            p,
            outline,
            clip,
            hot(SidebarTarget::OutlineToggle),
            outline_active,
        );
        let color = if outline_active { p.text } else { p.text_muted };
        icons::outline_view(frame, center(outline), color, outline);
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
        (nav.new_note, SidebarTarget::NewNote, false),
        (nav.new_folder, SidebarTarget::NewFolder, false),
        (nav.view_mode, SidebarTarget::ViewModeToggle, flat),
        (nav.tree_menu, SidebarTarget::TreeMenu, tools_open),
        (nav.collapse_all, SidebarTarget::CollapseAll, false),
    ];
    for (rect, target, pressed) in items {
        if rect.w <= 0.0 {
            continue;
        }
        let hovered = hot(target);
        draw_button(frame, p, rect, clip, hovered, pressed);
        let color = if pressed || hovered {
            p.text
        } else {
            p.text_muted
        };
        match target {
            SidebarTarget::NewNote => icons::add_file(frame, center(rect), color, rect),
            SidebarTarget::NewFolder => icons::add_folder(frame, center(rect), color, rect),
            SidebarTarget::ViewModeToggle => {
                if flat {
                    icons::file_tree(frame, center(rect), color, rect);
                } else {
                    icons::flat_list(frame, center(rect), color, rect);
                }
            }
            SidebarTarget::TreeMenu => icons::filter(frame, center(rect), color, rect),
            SidebarTarget::CollapseAll => icons::collapse_all(frame, center(rect), color, rect),
            _ => {}
        }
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

    frame.rect_clipped(footer, p.sidebar_bg, 0.0, clip);
    frame.with_opacity(opacity, |frame| {
        frame.rect_clipped(
            Rect::new(footer.x, footer.y, footer.w, 1.0),
            p.chrome_border(),
            0.0,
            clip,
        );

        let title = nav.folder_menu;
        if title.w > 0.0 {
            if hot(SidebarTarget::FolderMenu) || folders_open {
                frame.rect_clipped(title, p.hover, 0.0, clip);
            }
            if switching {
                frame.rect_clipped(title, p.accent.alpha(0.13), 0.0, clip);
            }
            let name = plinth_editor::display_name(root);
            let size = app.fonts.ui;
            let arrow_x = title.x + 14.0;
            let arrow_y = center(title).1;
            for (dy, direction) in [(-2.5, icons::Direction::Up), (2.5, icons::Direction::Down)] {
                icons::chevron(
                    frame,
                    (arrow_x, arrow_y + dy),
                    5.0,
                    direction,
                    p.text_muted,
                    title,
                );
            }
            let name_x = title.x + 25.0;
            let max_w = (title.right() - 8.0 - name_x).max(0.0);
            let name = crate::layout::fit_text(&name, max_w, false, |text| {
                frame.measure(FontKind::Ui, size, text)
            });
            ui_text(frame, app, name_x, title, &name, p.text, title);
        }

        let settings = nav.settings;
        if settings.w > 0.0 {
            let hovered = hot(SidebarTarget::Settings);
            draw_button(frame, p, settings, clip, hovered, false);
            let color = if hovered { p.text } else { p.text_muted };
            icons::gear(frame, center(settings), color, settings);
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

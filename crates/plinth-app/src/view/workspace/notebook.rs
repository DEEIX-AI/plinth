//! Compact file navigation for local writing windows.

use super::*;
use crate::app::workspace::notebook::SidebarTarget;
use plinth_i18n::t;

pub(super) fn outline_tab_icon(app: &App) -> icons::UiIcon {
    if app.window.app_menu {
        icons::UiIcon::ListTree
    } else {
        icons::UiIcon::List
    }
}

pub(super) fn draw_top_tools(app: &App, frame: &mut Frame<'_>) {
    use crate::layout::SidebarView;

    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    if clip.y < 0.5 {
        let top_bar = Rect::new(clip.x, 0.0, clip.w, TOP_BAR_END);
        if crate::view::sidebar_backdrop_translucent(app) {
            frame.clear_rect_clipped(top_bar, crate::view::sidebar_vibrancy_tint(app), clip);
        } else {
            frame.rect_clipped(top_bar, crate::view::workspace_sidebar_bg(app), 0.0, clip);
        }
    }

    if nav.outline.w > 0.0 {
        let outline = nav.outline;
        let outline_active = app.panels.sidebar.view == SidebarView::Outline;
        let hovered = app.shell_hovered(outline, clip);
        draw_button(frame, p, outline, clip, hovered, outline_active);
        let color = if outline_active || hovered {
            p.text
        } else {
            p.chrome_icon()
        };
        icons::ui(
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
/// 1) 主栏首行的工作区下拉切换器 + 右侧新建图标按钮（`SquarePen`）；
/// 2) 无边框柔和搜索胶囊（右侧附 `⌘P` 键帽），点击打开统一命令与搜索面板。
pub(super) fn draw_workspace_header(app: &App, frame: &mut Frame<'_>) {
    let Some(root) = app.library_root() else {
        return;
    };
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let side_bg = crate::view::workspace_sidebar_bg(app);
    let folders_open = app.notebook_menu_open(SidebarTarget::FolderMenu);
    let switching = matches!(app.file_hover(), Some(crate::app::DropZone::NotebookSwitch));

    let switcher = nav.folder_menu;
    if switcher.w > 0.0 && switcher.h > 0.0 {
        let hovered = app.shell_hovered(switcher, clip);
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
            crate::app::WorkspaceMenuIcon::Builtin => (icons::UiIcon::Bookmark, p.accent),
            crate::app::WorkspaceMenuIcon::Cloud => (icons::UiIcon::Cloud, p.accent),
            crate::app::WorkspaceMenuIcon::Local => (icons::UiIcon::Folder, p.text_muted),
        };
        icons::with_emphasized(true, || {
            icons::ui(
                frame,
                kind_icon.0,
                (switcher.x + 12.0, cy),
                14.5,
                kind_icon.1,
                switcher,
            );
        });

        let size = app.fonts.ui;
        let name_x = switcher.x + 25.0;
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

    let new_menu = nav.new_menu;
    if new_menu.w > 0.0 && new_menu.h > 0.0 {
        let new_open = app.notebook_menu_open(SidebarTarget::NewMenu);
        let new_hovered = app.shell_hovered(new_menu, clip);
        draw_button(frame, p, new_menu, clip, new_hovered, new_open);
        let color = if new_open || new_hovered {
            p.text
        } else {
            p.chrome_icon()
        };
        icons::with_emphasized(new_open, || {
            icons::compose_new(frame, center(new_menu), color, new_menu);
        });
    }

    let search = nav.search;
    if search.w > 0.0 && search.h > 0.0 {
        let hovered = app.shell_hovered(search, clip);
        if search.w <= 30.0 {
            draw_button(frame, p, search, clip, hovered, false);
            icons::ui(
                frame,
                icons::UiIcon::Search,
                center(search),
                15.0,
                if hovered { p.text } else { p.text_muted },
                search,
            );
            return;
        }
        let fill = if crate::view::sidebar_backdrop_translucent(app) {
            p.sidebar_search_bg(hovered)
        } else {
            over(side_bg, p.sidebar_search_bg(hovered))
        };
        frame.rect_clipped(search, fill, 8.0, clip);
        let cy = center(search).1;
        let icon_color = if hovered { p.text } else { p.text_dim };
        icons::ui(
            frame,
            icons::UiIcon::Search,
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
            let theme = p.cpui_theme();
            crate::ui::widgets::paint_keycap(
                frame,
                &theme,
                crate::ui::text_basis(app.fonts.ui, app.metrics.ui),
                badge,
                &key,
                app.fonts.ui_small,
                search,
            );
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

/// 绘制写作侧栏「置顶」可折叠快捷分组及列表行（支持文件夹与笔记）。
pub(super) fn draw_quick_sections(app: &App, frame: &mut Frame<'_>) {
    use crate::app::workspace::notebook::SidebarSection;
    if app.panels.sidebar.view != crate::layout::SidebarView::Files {
        return;
    }
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let side_bg = crate::view::workspace_sidebar_bg(app);
    let active_path = app
        .editor
        .active()
        .filter(|_| !app.library_shown() && !app.tree_open_pending())
        .and_then(|d| d.path.as_deref());
    let selected_tree_dir = (app.focus == crate::app::Focus::Tree)
        .then(|| {
            app.editor
                .workspace
                .as_ref()
                .and_then(|ws| ws.selected_entry())
                .filter(|e| e.kind == plinth_editor::EntryKind::Dir)
                .map(|e| e.path.as_path())
        })
        .flatten();
    let active_fill = if crate::view::sidebar_backdrop_translucent(app) {
        p.accent.alpha(if p.dark { 0.24 } else { 0.16 })
    } else {
        over(side_bg, p.accent.alpha(if p.dark { 0.17 } else { 0.11 }))
    };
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
        if head.w <= 0.0 || head.h <= 0.0 || section != SidebarSection::Pinned {
            continue;
        }
        let collapsed = app.panels.sidebar.collapsed_sections[section.index()];
        draw_section_heading(
            app,
            frame,
            head,
            t!("workspace-sidebar-pinned"),
            head.right() - 8.0,
            collapsed,
            app.shell_hovered(head, clip),
        );
        if collapsed {
            continue;
        }
        for (row, path, is_dir) in &nav.pinned_items {
            if row.w <= 0.0 || row.h <= 0.0 {
                continue;
            }
            let active = if *is_dir {
                selected_tree_dir == Some(path.as_path())
            } else {
                active_path == Some(path.as_path())
            };
            let hovered = app.shell_hovered(*row, clip);
            let pill = Rect::new(row.x, row.y + 1.0, row.w, (row.h - 2.0).max(0.0));
            if active {
                frame.rect_clipped(pill, active_fill, 6.0, clip);
            } else if hovered {
                frame.rect_clipped(pill, over(side_bg, p.tab_strip_hover()), 6.0, clip);
            }
            let cy = center(*row).1;
            if *is_dir {
                icons::with_emphasized(true, || {
                    icons::ui(
                        frame,
                        icons::UiIcon::Folder,
                        (row.x + 13.0, cy),
                        13.5,
                        p.accent,
                        *row,
                    );
                });
            } else {
                let icon_color = if active { p.accent } else { p.text_muted };
                icons::with_emphasized(active, || {
                    icons::file(
                        frame,
                        (row.x + 13.0 - icons::FILE_WIDTH * 0.5, (cy - 7.5).round()),
                        crate::icons::FileGlyph::Text,
                        icon_color,
                        *row,
                    );
                });
            }
            let label_cow = if *is_dir {
                plinth_editor::display_name(path)
            } else {
                let raw = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                std::borrow::Cow::Borrowed(app.note_display_name(raw))
            };
            let text_x = row.x + 25.0;
            let text_w = (row.right() - 8.0 - text_x).max(0.0);
            let shown = ellipsize(frame, label_cow.as_ref(), app.fonts.ui, text_w);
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
    let flat = app.panels.sidebar.file_mode == crate::app::workspace::SidebarFileMode::FlatList;
    let tools_open = app.notebook_menu_open(SidebarTarget::TreeMenu);
    let pointer = app.shell_pointer_in(clip);
    let in_exp = pointer.is_some_and(|(mx, my)| exp.contains(mx, my));
    let show_tools = tools_open
        || in_exp
        || [
            nav.new_folder,
            nav.tree_menu,
            nav.view_mode,
            nav.collapse_all,
        ]
        .into_iter()
        .any(|rect| rect.w > 0.0 && pointer.is_some_and(|(mx, my)| rect.contains(mx, my)));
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
        in_exp,
    );
    if !show_tools {
        return;
    }

    let items = [
        (
            nav.new_folder,
            SidebarTarget::NewFolder,
            false,
            icons::UiIcon::FolderPlus,
            13.5_f32,
        ),
        (
            nav.tree_menu,
            SidebarTarget::TreeMenu,
            tools_open,
            icons::UiIcon::ArrowUpNarrowWide,
            13.5_f32,
        ),
        (
            nav.view_mode,
            SidebarTarget::ViewModeToggle,
            flat,
            if flat {
                icons::UiIcon::FolderTree
            } else {
                icons::UiIcon::LayoutList
            },
            13.5_f32,
        ),
        (
            nav.collapse_all,
            SidebarTarget::CollapseAll,
            false,
            if app.tree_has_expanded_folders() {
                icons::UiIcon::ChevronsDownUp
            } else {
                icons::UiIcon::ChevronsUpDown
            },
            13.5_f32,
        ),
    ];
    for (rect, _target, pressed, icon, size) in items {
        if rect.w <= 0.0 {
            continue;
        }
        let hovered = app.shell_hovered(rect, clip);
        draw_button(frame, p, rect, clip, hovered, pressed);
        let color = if pressed {
            p.accent
        } else if hovered {
            p.text
        } else {
            p.text_dim
        };
        icons::with_emphasized(pressed, || {
            icons::ui(frame, icon, center(rect), size, color, rect);
        });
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

    if clip.y > 0.5 {
        frame.rect_corners(
            footer,
            side_bg,
            [0.0, 0.0, RADIUS_ISLAND, RADIUS_ISLAND],
            clip,
        );
    } else if app.theme_variant().backdrop.is_some() {
        // 文件列表止于页脚上方，保留窗口底面的连续渐变。
    } else if crate::view::sidebar_backdrop_translucent(app) {
        frame.clear_rect_clipped(footer, crate::view::sidebar_vibrancy_tint(app), clip);
        frame.rect_clipped(
            Rect::new(footer.x, footer.y, footer.w, 1.0),
            p.separator,
            0.0,
            clip,
        );
    } else {
        frame.rect_clipped(footer, side_bg, 0.0, clip);
    }
    frame.with_opacity(opacity, |frame| {
        let settings = nav.settings;
        if settings.w > 0.0 && settings.h > 0.0 {
            let hovered = app.shell_hovered(settings, clip);
            draw_button(frame, p, settings, clip, hovered, false);
            let color = if hovered { p.text } else { p.text_muted };
            icons::with_emphasized(app.settings.open, || {
                icons::ui(
                    frame,
                    icons::UiIcon::Settings,
                    (settings.x + 12.0, center(settings).1),
                    14.5,
                    color,
                    settings,
                );
            });
            let text_x = settings.x + 24.0;
            let text_w = (settings.right() - 8.0 - text_x).max(0.0);
            let label = ellipsize(frame, t!("settings-title"), app.fonts.ui, text_w);
            let base = super::super::text::ui_baseline(app, settings, app.fonts.ui);
            frame.text(
                FontKind::Ui,
                app.fonts.ui,
                text_x,
                base,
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
    let (cx, _) = center(open);
    let tile = Rect::new(cx - 18.0, open.y - 46.0, 36.0, 36.0);
    frame.rect_clipped(tile, p.editor_bg, 8.0, clip);
    let tile_outline = icons::rounded_outline(tile.x, tile.y, tile.w, tile.h, 8.0);
    frame.stroke(&tile_outline, 1.0, p.chrome_border(), clip);
    icons::with_emphasized(true, || {
        icons::folder_small(frame, center(tile), p.accent, clip);
    });

    let text = t!("workspace-notebook-open-folder");
    let button = open;
    let open_hovered = app.shell_hovered(button, clip);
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
        let hovered = app.shell_hovered(row, clip);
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
    let more_hovered = app.shell_hovered(more, clip);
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

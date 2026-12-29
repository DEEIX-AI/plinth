//! Compact file navigation for local writing windows.

use super::*;
use crate::app::workspace::notebook::SidebarTarget;
use plinth_i18n::t;

pub(super) fn draw_top_tools(app: &App, frame: &mut Frame<'_>) {
    if crate::view::sidebar_has_custom_surface(app) {
        return;
    }
    let clip = app.layout.sidebar;
    if clip.y < 0.5 {
        let top_bar = Rect::new(clip.x, 0.0, clip.w, TOP_BAR_END);
        if crate::view::sidebar_backdrop_translucent(app) {
            frame.clear_rect_clipped(top_bar, crate::view::sidebar_vibrancy_tint(app), clip);
        } else {
            frame.rect_clipped(top_bar, crate::view::workspace_sidebar_bg(app), 0.0, clip);
        }
    }
}

/// 工作区切换、统一搜索和新建菜单位于侧栏首行。
pub(super) fn draw_workspace_header(app: &App, frame: &mut Frame<'_>) {
    let Some(root) = app.sidebar_root() else {
        return;
    };
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let folders_open = app.notebook_menu_open(SidebarTarget::FolderMenu);

    let switcher = nav.folder_menu;
    if switcher.w > 0.0 && switcher.h > 0.0 {
        let hovered = app.shell_hovered(switcher, clip);
        draw_button(
            frame,
            p,
            switcher,
            clip,
            ButtonState {
                hovered,
                active: folders_open,
            },
        );
        let workspace = app.registries.workspaces.find_by_path(root);
        let base_name = workspace
            .map(|w| w.name.clone())
            .unwrap_or_else(|| plinth_editor::display_name(root).into_owned());
        let raw_name = match app.sidebar_tree() {
            Some(ws) if !ws.extra_folders().is_empty() => {
                ws.alias().map(str::to_owned).unwrap_or_else(|| {
                    t!(
                        "workspace-group-count",
                        name = base_name,
                        count = ws.extra_folders().len()
                    )
                })
            }
            _ => base_name,
        };
        let cy = center(switcher).1;
        let managed = workspace.is_some_and(|w| w.kind == plinth_config::WorkspaceKind::Managed);
        let kind_icon = match crate::app::WorkspaceMenuIcon::for_path(root, managed) {
            crate::app::WorkspaceMenuIcon::Builtin => (icons::UiIcon::Notebook, p.accent),
            crate::app::WorkspaceMenuIcon::Cloud => (icons::UiIcon::Cloud, p.accent),
            crate::app::WorkspaceMenuIcon::Local => (icons::UiIcon::Folder, p.text_muted),
        };
        icons::with_emphasized(true, || {
            icons::ui(
                frame,
                kind_icon.0,
                (switcher.x + 12.0, cy),
                14.5,
                if app.cloud_upload_issue().is_some() {
                    p.warning
                } else {
                    kind_icon.1
                },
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
        draw_button(
            frame,
            p,
            new_menu,
            clip,
            ButtonState {
                hovered: new_hovered,
                active: new_open,
            },
        );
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
        let colors = p.sidebar.row.resolve(false, hovered);
        if hovered {
            frame.rect_clipped(search, colors.background, p.control_radius, clip);
        }
        icons::ui(
            frame,
            icons::UiIcon::Search,
            center(search),
            15.0,
            colors.foreground,
            search,
        );
    }
}

#[derive(Clone, Copy)]
struct SectionHeadingState {
    collapsed: bool,
    hovered: bool,
}

/// 绘制写作侧栏分组标题（「置顶 / 最近 / 文档」）：左对齐小号半粗体标题，悬停或已折叠时在文字后显示折叠箭头。
fn draw_section_heading(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    title: &str,
    max_title_right: f32,
    state: SectionHeadingState,
) {
    let SectionHeadingState { collapsed, hovered } = state;
    let p = &app.palette;
    let clip = app
        .sidebar_card()
        .map_or(app.layout.sidebar, |(rect, _)| rect);
    let text_x = clip.x + 14.0;
    let chevron_space = if collapsed || hovered { 18.0 } else { 0.0 };
    let max_w = (max_title_right - text_x - chevron_space).max(0.0);
    let shown = ellipsize(frame, title, app.fonts.ui_small, max_w);
    let semibold = plinth_render::Faux {
        bold: false,
        italic: false,
        weight: Some(600),
    };
    let color = if hovered { p.text } else { p.text_muted };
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
        .filter(|_| !app.tree_open_pending())
        .and_then(|d| d.path.as_deref());
    let window_active = app.window_active();
    let selected_tree_dir = (app.focus == crate::app::Focus::Tree && window_active)
        .then(|| {
            app.sidebar_tree()
                .and_then(|ws| ws.selected_entry())
                .filter(|e| e.kind == plinth_editor::EntryKind::Dir)
                .map(|e| e.path.as_path())
        })
        .flatten();
    let active_fill = if !window_active {
        if crate::view::sidebar_backdrop_translucent(app) {
            p.sidebar_selected()
        } else {
            over(side_bg, p.sidebar_selected())
        }
    } else if crate::view::sidebar_backdrop_translucent(app) {
        p.tint_accent(TintTier::Hover)
    } else {
        over(side_bg, p.tint_accent(TintTier::Soft))
    };
    let active_text = if !window_active {
        p.text
    } else if p.dark {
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
            SectionHeadingState {
                collapsed,
                hovered: app.shell_hovered(head, clip),
            },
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
                frame.rect_clipped(
                    pill,
                    over(side_bg, p.sidebar.row.hover.background),
                    6.0,
                    clip,
                );
            }
            let cy = center(*row).1;
            let raw = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if app.file_icons().prefers_icons() {
                let kind = if *is_dir {
                    EntryKind::Dir
                } else {
                    EntryKind::File
                };
                draw_tree_icon(
                    frame,
                    app,
                    (row.x + 13.0 - icons::FOLDER_WIDTH * 0.5, cy),
                    IconTarget::entry(kind, raw, false),
                    *row,
                );
            } else if *is_dir {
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
                ui_text(
                    frame,
                    app,
                    text_x,
                    *row,
                    &shown,
                    if hovered {
                        p.sidebar.row.hover.foreground
                    } else {
                        p.text
                    },
                    *row,
                );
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
        SectionHeadingState {
            collapsed,
            hovered: in_exp,
        },
    );
    if !show_tools {
        return;
    }

    let items = [
        (nav.new_folder, false, icons::UiIcon::FolderPlus),
        (nav.tree_menu, tools_open, icons::UiIcon::SortLines),
        (
            nav.view_mode,
            flat,
            if flat {
                icons::UiIcon::FolderTree
            } else {
                icons::UiIcon::FlatList
            },
        ),
        (
            nav.collapse_all,
            false,
            if app.tree_has_expanded_folders() {
                icons::UiIcon::CollapseRows
            } else {
                icons::UiIcon::ExpandRows
            },
        ),
    ];
    for (rect, pressed, icon) in items {
        if rect.w <= 0.0 {
            continue;
        }
        let hovered = app.shell_hovered(rect, clip);
        draw_button(
            frame,
            p,
            rect,
            clip,
            ButtonState {
                hovered,
                active: pressed,
            },
        );
        let color = if pressed {
            p.accent
        } else if hovered {
            p.text
        } else {
            p.text_dim
        };
        icons::with_emphasized(pressed, || {
            icons::ui(frame, icon, center(rect), 15.0, color, rect);
        });
    }
}

pub(super) fn draw_footer(app: &App, frame: &mut Frame<'_>) {
    let opacity = app.sidebar_footer_opacity();
    if opacity <= 0.0 || app.editor.root().is_none() {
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
    } else if crate::view::sidebar_has_custom_surface(app) {
        // 文件列表止于页脚上方，保留窗口底面的连续渐变。
    } else if crate::view::sidebar_backdrop_translucent(app) {
        frame.clear_rect_clipped(footer, crate::view::sidebar_vibrancy_tint(app), clip);
    } else {
        frame.rect_clipped(footer, side_bg, 0.0, clip);
    }
    frame.with_opacity(opacity, |frame| {
        if nav.update.w > 0.0
            && let Some(update) = app.window_update()
        {
            crate::view::status::draw_update_entry(app, frame, nav.update, update);
        }
        let settings = nav.settings;
        if settings.w > 0.0 && settings.h > 0.0 {
            let hovered = app.shell_hovered(settings, clip);
            draw_button(frame, p, settings, clip, ButtonState::hover(hovered));
            let color = if hovered { p.text } else { p.text_muted };
            icons::with_emphasized(app.settings.open, || {
                icons::gear(
                    frame,
                    (settings.x + 12.0, center(settings).1),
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
    let hover = app.shell_hovered(open, clip);
    let fill = if hover {
        p.hover_fill()
    } else {
        p.text.alpha(0.045)
    };
    frame.rect_clipped(open, fill, 8.0, clip);
    icons::ui(
        frame,
        icons::UiIcon::FolderOpen,
        (open.x + 17.0, center(open).1),
        16.0,
        p.accent,
        open,
    );
    let label = ellipsize(
        frame,
        t!("workspace-notebook-open-folder"),
        app.fonts.ui,
        (open.w - 40.0).max(0.0),
    );
    ui_text(frame, app, open.x + 32.0, open, &label, p.text, open);
    let more = nav.more;
    let hover = app.shell_hovered(more, clip);
    draw_button(frame, p, more, clip, ButtonState::hover(hover));
    icons::more(
        frame,
        center(more),
        if hover { p.text } else { p.text_muted },
        more,
    );

    for (rows, title) in [
        (&nav.open_tabs, t!("workspace-notebook-open-tabs")),
        (&nav.recent, t!("workspace-notebook-recent-workspaces")),
    ] {
        if let Some((first, _)) = rows.first() {
            let h = crate::app::workspace::notebook::SECTION_H;
            let heading = Rect::new(first.x, first.y - h, first.w, h);
            let baseline = super::super::text::ui_baseline(app, heading, app.fonts.ui_small);
            frame.text_faux(
                FontKind::Ui,
                plinth_render::Faux {
                    bold: false,
                    italic: false,
                    weight: Some(500),
                },
                app.fonts.ui_small,
                first.x + 8.0,
                baseline,
                title,
                p.text_muted,
                clip,
            );
        }
    }
    for &(row, index) in &nav.open_tabs {
        let Some(doc) = app.editor.tabs().get(index) else {
            continue;
        };
        let selected = app.editor.active == Some(index);
        draw_button(
            frame,
            p,
            row,
            clip,
            ButtonState {
                hovered: app.shell_hovered(row, clip),
                active: selected,
            },
        );
        let name = doc.name();
        draw_file_icon(frame, app, (row.x + 9.0, center(row).1), &name, row);
        let x = row.x + 32.0;
        let room = (row.right() - x - 9.0).max(0.0);
        let label = Rect::new(x, row.y, room, row.h);
        let parent = doc.path.as_deref().and_then(std::path::Path::parent);
        draw_location_label(app, frame, label, &name, parent, row);
    }
    let recent_items = app.recent_workspace_items(true, usize::MAX);
    for &(row, state_index) in &nav.recent {
        let Some(item) = recent_items
            .iter()
            .find(|item| item.state_index == state_index)
        else {
            continue;
        };
        let hovered = app.shell_hovered(row, clip);
        super::draw_recent_workspace_row(app, frame, row, item, hovered, clip);
    }
}

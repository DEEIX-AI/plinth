//! Compact file navigation for local writing windows.

use super::*;
use crate::app::workspace::notebook::SidebarTarget;
use plinth_i18n::t;

pub(super) fn draw_top_tools(app: &App, frame: &mut Frame<'_>) {
    if crate::view::sidebar_has_custom_surface(app) {
        return;
    }
    let clip = app.layout.sidebar;
    if !app.panels.sidebar.peek {
        let top_bar = Rect::new(clip.x, clip.y, clip.w, TOP_BAR_END);
        if crate::view::sidebar_backdrop_translucent(app) {
            frame.clear_rect_clipped(top_bar, crate::view::sidebar_vibrancy_tint(app), clip);
        } else {
            frame.rect_clipped(top_bar, crate::view::workspace_sidebar_bg(app), 0.0, clip);
        }
    }
}

/// 标题栏右侧的目录树、平铺和大纲切换器（搜索视图下仍保留，便于一键返回）。
pub(super) fn draw_mode_tabs(app: &App, frame: &mut Frame<'_>) {
    if !matches!(
        app.panels.sidebar.view,
        crate::layout::SidebarView::Files | crate::layout::SidebarView::Search
    ) {
        return;
    }
    let nav = &app.panels.sidebar.navigation;
    let track = nav.mode_track;
    if track.w <= 0.0 || track.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let clip = app
        .sidebar_card()
        .map_or(app.layout.sidebar, |(rect, _)| rect);
    let track_clip = clip.intersect(app.layout.window);

    let active = (app.panels.sidebar.view == crate::layout::SidebarView::Files)
        .then_some(app.panels.sidebar.file_mode);
    let slot_of = |mode| {
        nav.mode_tabs
            .iter()
            .find(|(_, m)| *m == mode)
            .map(|(r, _)| *r)
    };
    if let Some(active_mode) = active
        && let Some(to) = slot_of(active_mode)
    {
        let slot = match app
            .panels
            .sidebar
            .file_mode_slide
            .and_then(|(from, clock)| Some((slot_of(from)?, clock)))
        {
            Some((from, clock)) => Rect::new(clock.between(from.x, to.x), to.y, to.w, to.h),
            None => to,
        };
        frame.rect_clipped(slot, p.tint_neutral(TintTier::Soft), RADIUS_ROW, track_clip);
    }

    for &(rect, mode) in &nav.mode_tabs {
        if rect.w <= 0.0 {
            continue;
        }
        let on = Some(mode) == active;
        let hovered = app.shell_hovered(rect, track_clip);
        let pressed = hovered
            && app.pointer.armed_press
                == Some(crate::app::input::ArmedPress::Notebook(
                    SidebarTarget::ModeTab(mode),
                ));
        if pressed {
            frame.rect_clipped(
                rect,
                p.controls().ghost.pressed.background,
                RADIUS_ROW,
                track_clip,
            );
        } else if !on && hovered {
            frame.rect_clipped(rect, p.hover_fill(), RADIUS_ROW, track_clip);
        }
        let color = if on || hovered {
            p.text
        } else {
            p.chrome_icon()
        };
        let icon = match mode {
            crate::app::workspace::SidebarFileMode::Tree => icons::UiIcon::FolderTree,
            crate::app::workspace::SidebarFileMode::FlatList => icons::UiIcon::FlatList,
            crate::app::workspace::SidebarFileMode::Outline => icons::UiIcon::Outline,
        };
        icons::with_emphasized(on, || {
            icons::ui(frame, icon, center(rect), 15.0, color, track_clip);
        });
    }
}

/// 左栏文档大纲列表（共用 `panels.outline` 增量解析结果）。
pub(super) fn draw_left_outline(app: &mut App, frame: &mut Frame<'_>) {
    app.sync_outline(web_time::Instant::now());
    let tree = app.layout.tree;
    app.panels.sidebar.navigation.outline_rows.clear();
    if tree.h <= 0.0 || tree.w <= 0.0 {
        return;
    }
    let items = &app.panels.outline.items;
    if items.is_empty() {
        draw_empty_state(
            app,
            frame,
            (tree, tree),
            t!("workspace-status-outline-empty"),
            None,
        );
        return;
    }
    let p = &app.palette;
    let row_h = app.sidebar_list_row_height();
    let visible = &app.panels.outline.left_visible;
    let view = app.left_outline_viewport();
    let current = app.outline_current();
    let folded = &app.panels.sidebar.left_outline_folded;
    let depths = &app.panels.outline.depths;
    let expandable = app.panels.outline.has_parents;
    let clip = tree.intersect(app.layout.window);
    let side_bg = crate::view::workspace_sidebar_bg(app);
    let sel_style = TreeSelectionStyle::resolve(
        &app.theme.active.layout,
        app.theme_variant(),
        p,
        side_bg,
        crate::view::sidebar_backdrop_translucent(app),
    );
    let active_fill = if app.window_active() {
        sel_style.fill
    } else {
        sel_style.fill.mix(side_bg, 0.38)
    };
    let selected = plinth_theme::ColorPair::on(
        side_bg.over(p.frame_bg),
        active_fill,
        p.sidebar.row.selected.foreground,
    );

    let mut recorded = std::mem::take(&mut app.panels.sidebar.navigation.outline_rows);
    for pos in view.visible_rows(row_h, visible.len()) {
        let idx = visible[pos];
        let item = &items[idx];
        let depth = depths.get(idx).copied().unwrap_or(0);
        let has_children = depths.get(idx + 1).is_some_and(|&next| next > depth);
        let row = view.row(pos, row_h).inset(8., 1.);
        if row.bottom() <= clip.y || row.y >= clip.bottom() {
            continue;
        }
        let active = current == Some(idx);
        let hovered = app.shell_hovered(row, clip);
        let pressed = hovered
            && app.pointer.armed_press
                == Some(crate::app::input::ArmedPress::Notebook(
                    SidebarTarget::OutlineItem(idx),
                ));
        if active {
            frame.rect_clipped(row, active_fill, RADIUS_ROW, clip);
            sidebar_focus_ring(app, frame, crate::app::Focus::Tree, row, clip);
        } else if pressed {
            frame.rect_clipped(row, p.controls().ghost.pressed.background, RADIUS_ROW, clip);
        } else if hovered {
            frame.rect_clipped(row, p.sidebar.row.hover.background, RADIUS_ROW, clip);
        }
        let text_x = outline_text_x(row, depth, expandable);
        let disc = has_children.then(|| outline_disclosure_rect(row, text_x));
        if let Some(d) = disc {
            let dir = if folded.contains(&idx) {
                icons::Direction::Right
            } else {
                icons::Direction::Down
            };
            icons::chevron(
                frame,
                center(d),
                5.5,
                dir,
                if active {
                    selected.foreground
                } else {
                    p.text_muted
                },
                clip,
            );
        }
        let max_w = (row.right() - 8.0 - text_x).max(0.0);
        let label = ellipsize(frame, &item.name, app.fonts.ui, max_w);
        let color = if active {
            selected.foreground
        } else if hovered {
            p.sidebar.row.hover.foreground
        } else {
            p.text_muted
        };
        if active {
            let medium = plinth_render::Faux {
                bold: false,
                italic: false,
                weight: Some(500),
            };
            let base = super::super::text::ui_baseline(app, row, app.fonts.ui);
            frame.text_faux(
                FontKind::Ui,
                medium,
                app.fonts.ui,
                text_x,
                base,
                &label,
                color,
                clip,
            );
        } else {
            ui_text(frame, app, text_x, row, &label, color, clip);
        }
        recorded.push((row.intersect(clip), idx, disc.map(|d| d.intersect(clip))));
    }
    app.panels.sidebar.navigation.outline_rows = recorded;
    draw_sidebar_scroll_edges(app, frame, view);
    draw_viewport_scrollbar(app, frame, crate::app::ScrollArea::Tree, 0, view);
}

/// 横向菜单模式下，工作区名称与视图切换器共用一行。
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
        let raw_name = app.sidebar_workspace_name(root);
        let cy = center(switcher).1;
        let managed = workspace.is_some_and(|w| w.kind == plinth_config::WorkspaceKind::Managed);
        let kind_icon = match crate::app::WorkspaceMenuIcon::for_path(root, managed) {
            crate::app::WorkspaceMenuIcon::Builtin => (icons::UiIcon::Notebook, p.text_muted),
            crate::app::WorkspaceMenuIcon::Cloud => (icons::UiIcon::Cloud, p.text_muted),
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

    if !app.compact_file_header() {
        draw_workspace_tools(app, frame);
    }
}

fn draw_workspace_tools(app: &App, frame: &mut Frame<'_>) {
    let p = &app.palette;
    let nav = &app.panels.sidebar.navigation;
    let clip = app.layout.sidebar;
    let search = nav.search;
    if search.w > 0.0 && search.h > 0.0 {
        let hovered = app.shell_hovered(search, clip);
        let pressed = app.pointer.armed_press
            == Some(crate::app::input::ArmedPress::Notebook(
                SidebarTarget::Search,
            ));
        let colors = p
            .controls()
            .ghost
            .resolve(true, hovered, pressed && hovered);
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

    let filter = nav.tree_menu;
    if filter.w > 0.0 && filter.h > 0.0 {
        let filter_open = app.notebook_menu_open(SidebarTarget::TreeMenu);
        let filter_hovered = app.shell_hovered(filter, clip);
        draw_button(
            frame,
            p,
            filter,
            clip,
            ButtonState {
                hovered: filter_hovered,
                active: filter_open,
            },
        );
        let color = if filter_open || filter_hovered {
            p.text
        } else {
            p.chrome_icon()
        };
        icons::with_emphasized(filter_open, || {
            icons::ui(
                frame,
                icons::UiIcon::ListFilter,
                center(filter),
                15.0,
                color,
                filter,
            );
        });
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
    if app.panels.sidebar.view != crate::layout::SidebarView::Files
        || app.panels.sidebar.file_mode != crate::app::workspace::SidebarFileMode::Tree
    {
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
    let fill = if window_active {
        p.sidebar.row.selected.background
    } else {
        p.hover_fill()
    };
    let pair = plinth_theme::ColorPair::on(
        side_bg.over(p.frame_bg),
        fill,
        p.sidebar.row.selected.foreground,
    );
    let active_fill = pair.background;
    let active_text = pair.foreground;
    let medium = plinth_render::Faux {
        bold: false,
        italic: false,
        weight: Some(500),
    };

    if let Some(head) = nav.pinned_heading {
        let collapsed = app.panels.sidebar.pinned_collapsed;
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
            return;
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
            let text_x = if app.show_tree_icons() {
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
                row.x + 25.0
            } else {
                row.x + 9.0
            };
            let label_cow = if *is_dir {
                plinth_editor::display_name(path)
            } else {
                std::borrow::Cow::Borrowed(app.note_display_name(raw))
            };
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

    if app.panels.sidebar.peek {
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
        if app.compact_file_header() {
            draw_workspace_tools(app, frame);
        }
        // 左侧宽幅拆分按钮：[+ 新建笔记] [▾]，与右侧按钮组保持「更新」占位间距。
        let new_note = nav.new_note;
        let new_menu = nav.new_menu;
        if new_note.w > 0.0 && new_menu.w > 0.0 {
            let new_open = app.notebook_menu_open(SidebarTarget::NewMenu);
            let note_hover = app.shell_hovered(new_note, clip);
            let menu_hover = app.shell_hovered(new_menu, clip);
            let rest_bg = p.tint_neutral(TintTier::Subtle);
            let base_bg = side_bg.over(p.frame_bg);
            let engaged = note_hover || menu_hover || new_open;
            if engaged {
                frame.rect_clipped(new_note, rest_bg, p.control_radius, clip);
                frame.rect_clipped(new_menu, rest_bg, p.control_radius, clip);
            }
            draw_button(
                frame,
                p,
                new_note,
                clip,
                ButtonState {
                    hovered: note_hover,
                    active: note_hover
                        && app.pointer.armed_press
                            == Some(crate::app::input::ArmedPress::Notebook(
                                SidebarTarget::NewNote,
                            )),
                },
            );
            draw_button(
                frame,
                p,
                new_menu,
                clip,
                ButtonState {
                    hovered: menu_hover,
                    active: new_open,
                },
            );
            let ink = if note_hover {
                p.text
            } else if engaged {
                plinth_theme::ColorPair::on(base_bg, rest_bg, p.text_muted).foreground
            } else {
                p.text_muted
            };
            if let Some(label) = nav.new_label {
                let text_w = frame.measure(FontKind::Ui, app.fonts.ui, label);
                let content_w = 17.0 + text_w;
                let start_x = (new_note.x + (new_note.w - content_w) * 0.5).max(new_note.x + 7.5);
                icons::plus(
                    frame,
                    (start_x + 5.25, center(new_note).1),
                    10.5,
                    ink,
                    new_note,
                );
                ui_text(frame, app, start_x + 17.0, new_note, label, ink, new_note);
            } else {
                icons::plus(frame, center(new_note), 11.0, ink, new_note);
            }
            let chev_ink = if new_open || menu_hover {
                p.text
            } else if engaged {
                plinth_theme::ColorPair::on(base_bg, rest_bg, p.text_muted).foreground
            } else {
                p.text_muted
            };
            icons::chevron(
                frame,
                center(new_menu),
                6.0,
                icons::Direction::Down,
                chev_ink,
                new_menu,
            );
        }

        if nav.update.w > 0.0
            && let Some(update) = app.window_update()
        {
            crate::view::status::draw_update_entry(app, frame, nav.update, update);
        }

        let locate = nav.locate;
        let locate_opacity = app.sidebar_locate_hover_opacity();
        if locate.w > 0.0 && locate.h > 0.0 && locate_opacity > 0.0 {
            frame.with_opacity(locate_opacity, |frame| {
                let hovered = app.shell_hovered(locate, clip);
                draw_button(
                    frame,
                    p,
                    locate,
                    clip,
                    ButtonState {
                        hovered,
                        active: hovered
                            && app.pointer.armed_press
                                == Some(crate::app::input::ArmedPress::Notebook(
                                    SidebarTarget::Locate,
                                )),
                    },
                );
                let color = if hovered { p.text } else { p.chrome_icon() };
                icons::locate(frame, center(locate), color, locate);
            });
        }

        // 紧凑设置齿轮按钮
        let settings = nav.settings;
        if settings.w > 0.0 && settings.h > 0.0 {
            let hovered = app.shell_hovered(settings, clip);
            draw_button(
                frame,
                p,
                settings,
                clip,
                ButtonState {
                    hovered,
                    active: app.settings.open
                        || (hovered
                            && app.pointer.armed_press
                                == Some(crate::app::input::ArmedPress::Notebook(
                                    SidebarTarget::Settings,
                                ))),
                },
            );
            let color = if hovered || app.settings.open {
                p.text
            } else {
                p.chrome_icon()
            };
            icons::with_emphasized(app.settings.open, || {
                icons::gear(frame, center(settings), color, settings);
            });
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
        let x = row.x + if app.show_file_icons() { 32.0 } else { 9.0 };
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

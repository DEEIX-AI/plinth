//! 配置组合、三栏边界和书签接缝。
use super::*;
use crate::layout::Setting;
use SurfaceStyle::{Card, Flat};
use plinth_config::{SurfaceStyle, TabBarMode, TabStyle};

#[cfg(windows)]
#[test]
fn windows_caption_buttons_keep_their_size_across_scales() {
    let (mut app, root) = wide_notebook_app("caption-buttons");
    app.config.ui_animations = Some(false);
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    for menu in [false, true] {
        app.config.ui_menu_bar = Some(menu);
        app.sync_title_bar();
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            app.frame
                .renderer
                .as_mut()
                .unwrap()
                .resize_offscreen(900., 480., scale);
            settle_sidebars(&mut app);
            let l = app.layout;
            assert_eq!(l.caption_bottom(), 34.);
            assert_eq!(l.title_menu.height > 0., menu);
            shoot(
                &mut app,
                &format!("caption-{menu}-{}", (scale * 100.) as u32),
            );
            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
            let widths = app.window_control_rects().map(|(r, control)| {
                assert_eq!((r.w, r.h), (28., 28.));
                assert_eq!(r.y + r.h / 2., 17.);
                assert!(app.resize_edge_at(r.x + 14., r.y).is_none());
                assert_eq!(app.window_control_at(r.x + 14., r.y), Some(control));
                let (cx, cy) = rect_center(r);
                let near = |v: f32| {
                    ((v - 9.) * scale).round() as usize..((v + 9.) * scale).round() as usize
                };
                let pixel = |x: usize, y: usize| {
                    image.pixels[y * image.width as usize + x].to_ne_bytes()[1]
                };
                let bg = pixel(near(cx).start, near(cy).start);
                near(cx)
                    .filter(|&x| near(cy).any(|y| pixel(x, y).abs_diff(bg) > 32))
                    .count()
            });
            let min = *widths.iter().min().unwrap();
            let max = *widths.iter().max().unwrap();
            assert!(
                min as f32 >= 9. * scale && max - min <= 2,
                "{scale}: {widths:?}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn title_menu_keeps_workspace_rows_aligned_across_themes() {
    let (mut app, root) = wide_notebook_app("menu-surfaces");
    app.config.ui_animations = Some(false);
    app.config.ui_menu_bar = Some(true);
    app.config.ui_tab_bar_mode = Some(TabBarMode::Always);
    app.sync_title_bar();
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = true;
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    app.new_tab();
    app.new_tab();
    for theme in plinth_theme::builtin_themes() {
        app.config.light_theme = Some(theme.meta.id.clone());
        app.config.dark_theme = app.config.light_theme.clone();
        for (choice, mode) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            app.apply_theme(choice);
            let surfaces = [None, Some(Flat), Some(Card)];
            for side in surfaces {
                for editor in surfaces {
                    for style in [None, Some(TabStyle::Pill), Some(TabStyle::Joined)] {
                        app.config.ui_sidebar_surface = side;
                        app.config.ui_editor_surface = editor;
                        app.config.ui_tab_style = style;
                        settle_sidebars(&mut app);
                        let l = app.layout;
                        let nav = &app.panels.sidebar.navigation;
                        let center = |r: plinth_render::Rect| r.y + r.h * 0.5;
                        assert!(
                            l.title_menu.height > 0.0 && l.controls.bottom() <= l.title_menu.height
                        );
                        assert!(
                            l.sidebar.y >= l.title_menu.height
                                && l.right_sidebar.y >= l.title_menu.height
                        );
                        assert!(
                            nav.folder_menu.w > 0. && nav.folder_menu.y >= nav.mode_track.bottom()
                        );
                        assert_eq!(center(nav.folder_menu), center(nav.search));
                        assert!(l.sidebar_button.right() <= nav.mode_track.x);
                        assert_eq!(app.hits.tabs.len(), 3);
                        let tab = app.hits.tabs[0].tab;
                        assert!(tab.y >= l.title_menu.height && tab.x >= l.sidebar.right());
                        assert_eq!(
                            center(tab),
                            center(nav.mode_track),
                            "{side:?} {editor:?} {style:?}"
                        );
                        assert_eq!(center(l.sidebar_button), center(l.right_sidebar_button));
                        assert!(l.right_sidebar_button.y >= l.title_menu.height);
                        assert!(l.title_menu.items[4].right() + 48. <= l.controls.x);
                        if app.effective_tab_style() == TabStyle::Joined {
                            assert_eq!(tab.bottom(), l.card.y);
                        }
                        // 渐变必须贯穿标题栏，采样时避开菜单文字和窗口按钮。
                        if theme.meta.id == "plinth.pastel"
                            && app.theme_variant().backdrop.is_some()
                        {
                            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
                            let row = image.width as usize * (l.title_menu.height / 2.) as usize;
                            assert_ne!(image.pixels[row + 600], image.pixels[row + 1000]);
                        }
                        if side.is_none() && editor.is_none() && style.is_none() {
                            shoot(&mut app, &format!("menu-{}-{mode}", theme.meta.id));
                        }
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn title_menu_preserves_backdrop_in_split_view() {
    let (mut app, root) = wide_notebook_app("menu-split");
    app.config.ui_menu_bar = Some(true);
    app.config.ui_animations = Some(false);
    app.config.light_theme = Some("plinth.pastel".into());
    app.apply_theme(ThemeChoice::Light);
    app.sync_title_bar();
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    app.config.ui_tab_bar_mode = Some(TabBarMode::MultiOnly);
    app.panels.sidebar.visible = false;
    app.panels.right_sidebar.visible = false;
    settle_sidebars(&mut app);
    assert!(app.hits.tabs.is_empty());
    shoot(&mut app, "menu-path");
    let sample = |app: &App| {
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let sample_row = |y: f32| {
            let row = image.width as usize * y as usize;
            [image.pixels[row + 500], image.pixels[row + 1000]]
        };
        let h = app.layout.title_menu.height;
        let path = sample_row(h + 16.);
        assert_ne!(path[0], path[1]);
        sample_row(h * 0.5)
    };
    let before = sample(&app);
    assert!(app.run_action(Action::SplitRight));
    for style in [TabStyle::Pill, TabStyle::Joined] {
        app.config.ui_tab_style = Some(style);
        app.config.ui_tab_bar_mode = Some(TabBarMode::Always);
        settle_sidebars(&mut app);
        assert!(app.editor.panes.is_split());
        shoot(&mut app, &format!("menu-split-{style:?}"));
        assert_eq!(sample(&app), before);
    }
    app.panels.right_sidebar.visible = true;
    settle_sidebars(&mut app);
    assert!(app.layout.right_sidebar.x < app.layout.window.right());
    shoot(&mut app, "menu-split-right");
    let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
    let at = |y: usize| image.pixels[(y + 1) * image.width as usize - 5];
    assert_ne!(at(100), at(700));
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn title_menu_sidebar_edges_follow_the_surface() {
    let (mut app, root) = wide_notebook_app("menu-edges");
    app.config.ui_animations = Some(false);
    app.config.ui_menu_bar = Some(true);
    app.config.ui_tab_bar_mode = Some(TabBarMode::Always);
    app.config.ui_tab_style = Some(TabStyle::Pill);
    app.sync_title_bar();
    app.panels.sidebar.width = 229.;
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = false;
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    app.new_tab();
    for (theme, side, editor) in [
        ("plinth.pastel", Flat, Card),
        ("plinth.default", Flat, Flat),
        ("plinth.ignorance", Card, Flat),
    ] {
        app.config.light_theme = Some(theme.into());
        app.config.dark_theme = app.config.light_theme.clone();
        app.config.ui_sidebar_surface = Some(side);
        app.config.ui_editor_surface = Some(editor);
        for (choice, mode) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            app.apply_theme(choice);
            settle_sidebars(&mut app);
            let nav = &app.panels.sidebar.navigation;
            let folder = nav.folder_menu;
            assert!(folder.y >= nav.mode_track.bottom());
            assert_eq!(folder.y, nav.search.y);
            app.on_mouse_move(folder.x + 10., folder.y + 10.);
            shoot(&mut app, &format!("edges-{theme}-{mode}"));
            let l = app.layout;
            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
            let pixel =
                |x: f32, y: f32| image.pixels[y as usize * image.width as usize + x as usize];
            if editor == Flat {
                let edge = l.sidebar.right() - 1.;
                let top = l.sidebar.y + 1.;
                assert_eq!(pixel(edge, top), pixel(edge, top - 3.), "{theme} {mode}");
                if side == Flat {
                    assert_ne!(
                        pixel(edge, l.card.y + 10.),
                        pixel(edge - 1., l.card.y + 10.)
                    );
                }
            } else {
                // 工具条空白处与上一行应是同一渐变，不允许出现侧栏纯色块。
                let y = app.panels.sidebar.navigation.footer.y;
                let above = pixel(4., y - 1.).to_ne_bytes();
                let below = pixel(4., y).to_ne_bytes();
                assert!(
                    above
                        .into_iter()
                        .zip(below)
                        .all(|(a, b)| a.abs_diff(b) <= 2),
                    "{theme} {mode}"
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[cfg(windows)]
#[test]
fn study_uses_one_surface_around_the_sidebar_and_behind_navigation() {
    let (mut app, root) = wide_notebook_app("study-caption");
    app.config.ui_animations = Some(false);
    app.config.light_theme = Some("plinth.ignorance".into());
    app.config.dark_theme = app.config.light_theme.clone();
    app.panels.sidebar.visible = true;
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    for mode in [ThemeChoice::Light, ThemeChoice::Dark] {
        app.apply_theme(mode);
        for (native, menu) in [(false, false), (true, false), (false, true)] {
            app.config.ui_native_title_bar = Some(native);
            app.config.ui_menu_bar = Some(menu);
            app.sync_title_bar();
            for tabs in [TabBarMode::MultiOnly, TabBarMode::Always] {
                app.config.ui_tab_bar_mode = Some(tabs);
                settle_sidebars(&mut app);
                let l = app.layout;
                let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
                let pixel = |x: usize, y: f32| image.pixels[y as usize * image.width as usize + x];
                let paper = pixel(900, l.editor.y + 50.);
                assert_eq!(pixel(900, l.top_bar.y + 12.), paper);
                assert_eq!(pixel(4, l.sidebar.y + 16.), paper);
                if menu {
                    assert_eq!(pixel(900, 12.), paper);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn inset_sidebar_keeps_an_edge_on_a_matching_shell() {
    let (mut app, root) = wide_notebook_app("sidebar-edge");
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    app.panels.sidebar.visible = true;
    app.config.ui_sidebar_surface = Some(Card);
    app.config.ui_editor_surface = Some(Card);
    app.config.light_theme = Some("plinth.ignorance".into());
    app.config.dark_theme = app.config.light_theme.clone();
    for mode in [ThemeChoice::Light, ThemeChoice::Dark] {
        app.apply_theme(mode);
        settle_sidebars(&mut app);
        assert!(app.layout.card_radius > 0.);
        let (card, _) = app.sidebar_card().unwrap();
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let start = (card.y + card.h * 0.5) as usize * image.width as usize;
        let edge = card.x as usize;
        let line = &image.pixels[start + edge - 2..=start + edge + 2];
        assert!(line.iter().any(|&px| px != line[0]));
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn joined_tabs_continue_the_sidebar_divider_below_the_menu() {
    let (mut app, root) = wide_notebook_app("bookmark-divider");
    app.config.ui_animations = Some(false);
    app.config.ui_tab_style = Some(TabStyle::Joined);
    app.panels.sidebar.visible = true;
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    app.new_tab();
    for (native, menu) in [(false, true), (true, false), (false, false)] {
        app.config.ui_native_title_bar = Some(native);
        app.config.ui_menu_bar = Some(menu);
        app.sync_title_bar();
        for (choice, mode) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            app.apply_theme(choice);
            settle_sidebars(&mut app);
            let l = app.layout;
            assert_eq!(l.title_menu.height > 0., menu);
            assert_eq!(l.sidebar.y, l.title_menu.height);
            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
            let x = l.sidebar.right() as usize - 1;
            let pixel = |x: usize, y: usize| image.pixels[y * image.width as usize + x];
            let ink = pixel(x, l.card.y as usize + 10);
            assert_ne!(ink, pixel(x - 1, l.card.y as usize + 10));
            for y in l.sidebar.y as usize + 1..=l.card.y as usize {
                assert_eq!(pixel(x, y), ink, "{mode} native={native} menu={menu} y={y}");
            }
            if menu {
                shoot(&mut app, &format!("bookmark-divider-{mode}"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn first_bookmark_has_a_complete_join_on_flat_surfaces() {
    let (mut app, root) = wide_notebook_app("bookmark-join");
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    app.config.ui_tab_bar_mode = Some(TabBarMode::Always);
    app.config.ui_tab_style = Some(TabStyle::Joined);
    app.config.ui_editor_surface = Some(Flat);
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = false;
    for (i, (theme, sidebar)) in [
        ("plinth.ignorance", Card),
        ("plinth.ignorance", Flat),
        ("plinth.newsprint", Flat),
    ]
    .into_iter()
    .enumerate()
    {
        app.config.light_theme = Some(theme.into());
        app.apply_theme(ThemeChoice::Light);
        app.config.ui_sidebar_surface = Some(sidebar);
        settle_sidebars(&mut app);
        assert_eq!(app.hits.tabs.len(), 1);
        let tab = app.hits.tabs[0].tab;
        assert!(tab.x - app.layout.card.x >= crate::theme::TAB_FLARE_RADIUS);
        assert_eq!(tab.bottom(), app.layout.card.y);
        shoot(&mut app, &format!("first-{}", i + 1));
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn right_sidebar_layout_and_tab_choices_are_independent() {
    let (mut app, root) = wide_notebook_app("layout-choices");
    let path = root.parent().unwrap().join("choices.json");
    app.store.config_path = Some(path.clone());
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = true;
    app.config.light_theme = Some("plinth.ignorance".into());
    app.apply_theme(ThemeChoice::Light);
    // 主题为内嵌侧栏、平铺主区域。每次只改变一项，也覆盖从显式值切回主题。
    let settings = [
        Setting::SidebarSurface,
        Setting::EditorSurface,
        Setting::TabStyle,
    ];
    for n in (0..27).rev() {
        let selected = [n % 3, n / 3 % 3, n / 9];
        for (setting, index) in settings.into_iter().zip(selected) {
            if app.segmented_index(setting) != index {
                app.set_segmented_choice(setting, index);
            }
        }
        assert_eq!(settings.map(|s| app.segmented_index(s)), selected);
        let [left, editor, tabs] = selected;
        let (saved, warnings) = plinth_config::Config::load_from(&path);
        assert!(warnings.is_empty(), "{warnings:?}");
        let values = [None, Some(Flat), Some(Card)];
        assert_eq!(
            [saved.ui_sidebar_surface, saved.ui_editor_surface],
            [left, editor].map(|i| values[i])
        );
        assert_eq!(
            saved.ui_tab_style,
            [None, Some(TabStyle::Pill), Some(TabStyle::Joined)][tabs]
        );
        assert_eq!(app.sidebar_card().is_some(), left != 1);
        assert_eq!(app.writing_surface(1.).is_inset(), editor == 2);
        assert_eq!(app.effective_tab_style() == TabStyle::Joined, tabs == 2);
    }
    // 三项恢复跟随主题后，切换主题应同时更新左栏、主区域和标签页。
    app.config.light_theme = Some("plinth.github".into());
    app.apply_theme(ThemeChoice::Light);
    settle_sidebars(&mut app);
    assert!(app.sidebar_card().is_none());
    assert!(!app.writing_surface(1.).is_inset());
    assert_eq!(app.effective_tab_style(), TabStyle::Pill);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn workspace_surfaces_fit_single_and_multiple_tabs() {
    let (mut app, root) = wide_notebook_app("workspace-surfaces");
    app.panels.sidebar.visible = true;
    app.panels.right_sidebar.visible = true;
    app.open_path(&root.join("Recipes/茶.md"));
    app.wait_for_markdown();
    for kind in ["path", "single", "multiple"] {
        app.config.ui_tab_bar_mode = Some(if kind == "path" {
            TabBarMode::MultiOnly
        } else {
            TabBarMode::Always
        });
        if kind == "multiple" {
            app.new_tab();
            app.open_path(&root.join("薄荷.md"));
            app.wait_for_markdown();
        }
        let doc = app.editor.active().unwrap();
        let before = (doc.id, doc.revision, doc.selection);
        for (mode, name) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            app.apply_theme(mode);
            for controls in [false, true] {
                app.window.controls = controls;
                app.window.app_menu = controls;
                let bar = if controls { "custom" } else { "native" };
                for mask in 0..8 {
                    if kind == "path" && mask >= 4 {
                        continue;
                    }
                    let [left, editor] =
                        [1, 2].map(|bit| if mask & bit != 0 { Card } else { Flat });
                    let style = if mask & 4 != 0 {
                        TabStyle::Joined
                    } else {
                        TabStyle::Pill
                    };
                    app.config.ui_sidebar_surface = Some(left);
                    app.config.ui_editor_surface = Some(editor);
                    app.config.ui_tab_style = Some(style);
                    app.relayout();
                    shoot(&mut app, &format!("surfaces-{mask}-{kind}-{name}-{bar}"));
                    let l = app.layout;
                    assert_eq!(app.sidebar_card().is_some(), left == Card);
                    if let Some((side, _)) = app.sidebar_card() {
                        assert_eq!(
                            side,
                            l.sidebar
                                .inset(crate::theme::CARD_MARGIN, crate::theme::CARD_MARGIN)
                        );
                        let (x, y) = rect_center(l.sidebar_button);
                        assert!(side.contains(x, y));
                        let nav = &app.panels.sidebar.navigation;
                        assert!(
                            nav.mode_track.y >= side.y + (l.top_bar.h - nav.mode_track.h) * 0.5
                        );
                        assert_eq!(rect_center(nav.mode_track).1, y);
                        assert!(nav.mode_track.bottom() < nav.folder_menu.y);
                        if controls {
                            assert_eq!(rect_center(l.controls).1, y);
                        }
                    }
                    assert_eq!(l.card_radius > 0., editor == Card);
                    assert!(
                        l.editor.x >= l.sidebar.right() && l.editor.right() <= l.right_sidebar.x
                    );
                    assert_eq!(
                        app.hits.tabs.len(),
                        match kind {
                            "path" => 0,
                            "single" => 1,
                            _ => 2,
                        }
                    );
                    if kind != "path" {
                        let first = app.hits.tabs[0].tab;
                        if left == Card {
                            assert_eq!(rect_center(first).1, rect_center(l.sidebar_button).1);
                        }
                        assert_eq!(
                            rect_center(app.panels.sidebar.navigation.folder_menu).1,
                            rect_center(l.view_header).1
                        );
                        assert_eq!(first.h == crate::theme::TAB_HEIGHT, style == TabStyle::Pill);
                        if style == TabStyle::Joined {
                            assert_eq!(first.bottom(), l.card.y);
                            assert_eq!(first.x == l.card.x, editor == Card);
                        }
                    }
                    let doc = app.editor.active().unwrap();
                    assert_eq!((doc.id, doc.revision, doc.selection), before);
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn narrow_sidebar_modes_keep_hits_and_selection_separate() {
    use crate::app::workspace::SidebarFileMode;

    let (mut app, root) = wide_notebook_app("narrow-sidebar-modes");
    app.config.ui_animations = Some(false);
    app.panels.sidebar.visible = true;
    app.panels.sidebar.width = 180.;
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    for surface in [Flat, Card] {
        app.config.ui_sidebar_surface = Some(surface);
        settle_sidebars(&mut app);
        let nav = &app.panels.sidebar.navigation;
        assert!(nav.mode_track.x >= app.layout.sidebar_button.right());
        assert!(nav.new_menu.right() <= nav.locate.x);
        let [(tree, _), (flat, _), (outline, _)] = nav.mode_tabs;
        let (x, y) = rect_center(flat);
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        let (ox, oy) = rect_center(outline);
        app.on_mouse_move(ox, oy);
        app.on_mouse_up(MouseButton::Left);
        assert_eq!(app.panels.sidebar.file_mode, SidebarFileMode::Tree);
        click_at(&mut app, x, y);
        settle_sidebars(&mut app);
        assert!(app.sidebar_flat_list() && !app.tree_rows_visible());
        let index = app
            .panels
            .sidebar
            .flat_notes
            .items
            .iter()
            .position(|item| item.relative == "Recipes/茶.md")
            .unwrap();
        let row = app
            .flat_viewport()
            .row(index, crate::app::workspace::flat_list::FLAT_ROW);
        right_click(&mut app, rect_center(row));
        app.run_menu_command(MenuCommand::CopyRelativePath);
        let relative = PathBuf::from("Recipes").join("茶.md");
        assert_eq!(app.clipboard.copied.as_deref(), relative.to_str());
        click_at(&mut app, ox, oy);
        settle_sidebars(&mut app);
        assert!(app.sidebar_left_outline() && !app.tree_rows_visible());
        right_click(&mut app, rect_center(row));
        assert!(app.overlays.context_menu.is_none());
        press(&mut app, tree);
        assert!(app.tree_rows_visible());
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn sidebar_tooltip_warmth_stays_with_the_visible_group() {
    let (mut app, root) = wide_notebook_app("sidebar-tips");
    app.panels.sidebar.visible = true;
    settle_sidebars(&mut app);
    let nav = &app.panels.sidebar.navigation;
    let [(tree, _), (flat, _), _] = nav.mode_tabs;
    let search = nav.search;
    let (x, y) = rect_center(tree);
    app.on_mouse_move(x, y);
    assert!(!app.overlays.tooltip.shown);
    app.overlays.tooltip.shown = true;
    app.overlays
        .tooltip
        .last
        .replace(Some((tree, "Tree".into(), false)));
    let (x, y) = rect_center(flat);
    app.on_mouse_move(x, y);
    assert!(app.overlays.tooltip.shown);
    app.overlays
        .tooltip
        .last
        .replace(Some((flat, "List".into(), false)));
    let (x, y) = rect_center(search);
    app.on_mouse_move(x, y);
    assert!(!app.overlays.tooltip.shown);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn title_menu_toggle_opens_and_closes_the_right_panel() {
    let (mut app, root) = wide_notebook_app("menu-toggle");
    app.config.ui_menu_bar = Some(true);
    app.config.ui_animations = Some(false);
    app.sync_title_bar();
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    app.panels.right_sidebar.visible = false;
    settle_sidebars(&mut app);
    for open in [true, false] {
        let (x, y) = rect_center(app.layout.right_sidebar_button);
        assert!(app.layout.title_menu.height > 0. && y > app.layout.title_menu.height);
        assert_eq!(y, rect_center(app.layout.sidebar_button).1);
        click_at(&mut app, x, y);
        settle_sidebars(&mut app);
        assert_eq!(app.right_sidebar_open(), open);
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[cfg(windows)]
#[test]
fn gradient_navigation_stays_outside_the_card_with_native_caption() {
    let (mut app, root) = wide_notebook_app("gradient-caption");
    app.config.light_theme = Some("plinth.pastel".into());
    app.config.ui_tab_bar_mode = Some(TabBarMode::MultiOnly);
    app.apply_theme(ThemeChoice::Light);
    app.open_path(&root.join("薄荷.md"));
    app.wait_for_markdown();
    for native in [false, true] {
        app.config.ui_native_title_bar = Some(native);
        app.sync_title_bar();
        settle_sidebars(&mut app);
        assert!(app.layout.card.w > 0.);
        assert_eq!(app.layout.top_bar.bottom(), app.layout.card.y);
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let delta = |y: usize| {
            let row = y * image.width as usize;
            image.pixels[row + 380]
                .to_ne_bytes()
                .into_iter()
                .zip(image.pixels[row + 1100].to_ne_bytes())
                .map(|(a, b)| a.abs_diff(b))
                .max()
                .unwrap()
        };
        if native {
            assert!(delta(0) <= 2);
        }
        assert!(delta((app.layout.card.y - 4.) as usize) > 2);
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

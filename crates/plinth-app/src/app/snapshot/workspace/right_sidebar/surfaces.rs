//! 配置组合、三栏边界和书签接缝。
use super::*;
use crate::layout::Setting;
use SurfaceStyle::{Card, Flat};
use plinth_config::{SurfaceStyle, TabBarMode, TabStyle};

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
        // Study 的主区域是直角，内嵌后仍应留出窗口底色。
        assert!(app.layout.card_inset);
        assert!(app.layout.card.bottom() < app.layout.window.bottom());
        assert_eq!(app.layout.card_radius, 0.);
        let (card, _) = app.sidebar_card().unwrap();
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let start = (card.y + card.h * 0.5) as usize * image.width as usize;
        let edge = card.x as usize;
        let line = &image.pixels[start + edge - 2..=start + edge + 2];
        assert!(line.iter().any(|&px| px != line[0]));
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
fn forced_cards_keep_theme_radii_and_explicit_zero_border() {
    let (mut app, root) = wide_notebook_app("surface-inheritance");
    app.open_path(&root.join("Recipes/茶.md"));
    app.wait_for_markdown();
    app.panels.sidebar.visible = true;
    app.config.ui_tab_bar_mode = Some(TabBarMode::Always);
    app.config.ui_tab_style = Some(TabStyle::Joined);
    let source = r##"
schema_version = 2
id = "test.surfaces"
name = "Surfaces"
version = "1.0.0"
color_scheme = "light"
[palette]
frame = "#ECEEE9"
card = "#FFFFFF"
text = "#252725"
text_muted = "#535950"
accent = "#29614A"
[layout]
window_frame = "docked"
[shape]
radius = 0
[border]
width = 2
[components.sidebar]
border_width = 0
radius = 3
"##;
    let preview = plinth_theme::parse_manifest(source)
        .and_then(plinth_theme::resolve_theme)
        .unwrap();
    app.adopt_theme_preview(Some(std::sync::Arc::new(preview)));
    for mode in [Some(Card), Some(Flat), None] {
        app.config.ui_sidebar_surface = mode;
        app.config.ui_editor_surface = mode;
        settle_sidebars(&mut app);
        let surface = app.writing_surface(1.);
        assert_eq!(app.layout.card_inset, mode == Some(Card));
        if mode == Some(Card) {
            shoot(&mut app, "forced-cards");
            let (_, radius) = app.sidebar_card().unwrap();
            assert_eq!(
                (radius, surface.radius, app.layout.card_radius),
                (3., 0., 0.)
            );
            assert_eq!(app.palette.sidebar_border_width, Some(0.));
            assert_eq!(app.palette.card_border_width, 2.);
            // A square bookmark needs the same top stroke as the writing surface.
            let tab = app.hits.tabs[0].tab;
            assert_eq!(app.palette.tab_radius, 0.);
            let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
            let x = rect_center(tab).0 as usize;
            let pixel = |y: usize| image.pixels[y * image.width as usize + x];
            let top = tab.y as usize;
            assert!(top > 1);
            assert_ne!(pixel(top - 1), pixel(top - 2));
        } else {
            assert!(app.sidebar_card().is_none());
        }
    }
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
                        assert!(nav.mode_track.y >= side.y + 5.);
                        assert_eq!(rect_center(nav.mode_track).1, y);
                        assert!(nav.mode_track.bottom() < nav.folder_menu.y);
                        if controls {
                            assert_eq!(rect_center(l.controls).1, y);
                        }
                    }
                    assert_eq!(l.card_inset, editor == Card);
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

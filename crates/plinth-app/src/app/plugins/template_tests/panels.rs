//! Install temporary template packages in the same isolated desktop environment as the palette tests.
use super::*;
use crate::app::{
    ScrollTarget,
    hits::PanelHit,
    input::keyboard::KeyPress,
    snapshot::{click, paint},
};
use winit::event::ElementState;
use winit::keyboard::{Key, KeyCode, KeyLocation, NamedKey, PhysicalKey};

fn window(name: &str) -> (App, PathBuf) {
    let (mut app, root) = manager(name);
    app.close_settings();
    app.panels.sidebar.legacy_chrome = false;
    app.panels.sidebar.visible = false;
    let path = root.parent().unwrap().join(format!("{name}.md"));
    fs::write(&path, "# 城市与记忆\n\n").unwrap();
    app.open_path(&path);
    let end = app.editor.active().unwrap().text().end_pos();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    app.focus = Focus::Editor;
    (app, root)
}

fn install(app: &mut App, root: &Path, src: &Path) {
    app.apply_plugin_change(plinth_plugin::Change::stage(root, src, None).unwrap());
    app.dismiss_notice();
    app.clear_flash();
}

fn settle(app: &mut App) {
    app.panels.right_sidebar.motion = None;
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(app);
}

fn at(app: &App, hit: PanelHit) -> (f32, f32) {
    let r = app
        .hits
        .panel
        .rows
        .rect_of(&hit)
        .unwrap_or_else(|| panic!("no hit {hit:?}"));
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn press(app: &mut App, hit: PanelHit) {
    let pos = at(app, hit);
    click(app, pos);
    paint(app);
}

fn key(app: &mut App, key: NamedKey) {
    app.on_key_press(
        &KeyPress {
            state: ElementState::Pressed,
            logical_key: Key::Named(key),
            physical_key: PhysicalKey::Code(match key {
                NamedKey::Enter => KeyCode::Enter,
                NamedKey::Space => KeyCode::Space,
                NamedKey::ArrowDown => KeyCode::ArrowDown,
                NamedKey::Tab => KeyCode::Tab,
                _ => KeyCode::Escape,
            }),
            location: KeyLocation::Standard,
            text: None,
            repeat: false,
        },
        "",
        None,
    );
    paint(app);
}

/// Point `PLINTH_OFFICIAL_PACKS` at the extensions repository's generated dist directory.
#[test]
#[ignore = "requires the separately built callouts ZIP and isolated storage"]
fn official_callouts_insert_and_undo_from_right_sidebar() {
    let dist = PathBuf::from(std::env::var_os("PLINTH_OFFICIAL_PACKS").unwrap());
    let (mut app, root) = window("writing");
    app.config.language = Some(LocaleChoice::Fixed(Locale::ZhCn));
    plinth_i18n::set_locale(Locale::ZhCn);
    let data = std::fs::read(dist.join("index.json")).unwrap();
    let release = plinth_plugin::catalog::parse(&data)
        .unwrap()
        .into_iter()
        .find(|r| r.official && r.id == "plinth.callouts")
        .expect("official callouts package");
    let url = release.url();
    let zip = dist.join(url.rsplit('/').next().unwrap());
    install(&mut app, &root, &zip);
    app.clear_flash();
    let original = text(&app);
    app.open_palette();
    app.on_ime(Ime::Commit("打开提示块".into()));
    assert!(matches!(
        app.palette_command(0),
        Some(PaletteCommand::Panel(_))
    ));
    app.picker_accept();
    settle(&mut app);
    for (i, kind) in ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"]
        .iter()
        .enumerate()
    {
        press(&mut app, PanelHit::Action(i));
        assert!(text(&app).contains(&format!("> [!{kind}]\n> ")));
        if i == 1 {
            app.on_ime(Ime::Commit("先写下你最想让读者记住的一句话。".into()));
            assert!(text(&app).contains("> [!TIP]\n> 先写下"));
            shoot(&mut app, "official-callouts");
            assert!(app.run_action(Action::Undo));
        }
        assert!(app.run_action(Action::Undo));
        assert_eq!(text(&app), original);
        settle(&mut app);
    }
}

#[test]
fn right_sidebar_action_matches_palette_and_rechecks_the_target_and_package() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("tools");
    app.config.language = Some(LocaleChoice::Fixed(Locale::ZhCn));
    plinth_i18n::set_locale(Locale::ZhCn);
    install(&mut app, &root, template_source().path());
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.right_sidebar_present());
    let original = text(&app);
    app.open_palette();
    app.on_ime(Ime::Commit("打开测试面板".into()));
    assert!(matches!(
        app.palette_command(0),
        Some(PaletteCommand::Panel(_))
    ));
    app.picker_accept();
    settle(&mut app);
    assert_eq!(app.focus, Focus::RightSidebar);
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Selector).is_none());
    shoot(&mut app, "panel-template");
    press(&mut app, PanelHit::Action(0));
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.right_sidebar_open());
    let inserted = text(&app);
    assert!(inserted.contains("## 日期行 · "), "{inserted}");
    let caret = app.editor.active().unwrap().selection;
    shoot(&mut app, "panel-inserted");
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), original);
    app.open_palette();
    app.on_ime(Ime::Commit("插入日期行".into()));
    app.picker_accept();
    assert_eq!(text(&app), inserted);
    assert_eq!(app.editor.active().unwrap().selection, caret);
    assert!(app.run_action(Action::Undo));
    paint(&mut app);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    press(&mut app, PanelHit::Action(0));
    assert_eq!(text(&app), original);
    app.dismiss_notice();
    app.clear_flash();
    let path = root.join("example.actions/plugin.json");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        manifest.replace("[\"stamp\", \"marker\"]", "[\"marker\", \"stamp\"]"),
    )
    .unwrap();
    press(&mut app, PanelHit::Action(0));
    assert_eq!(text(&app), original);
    app.editor.active_mut().unwrap().set_locked(true);
    paint(&mut app);
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Action(0)).is_none());
}

#[test]
fn right_sidebar_narrow_sheet_keyboard_focus_and_split_pane() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("narrow");
    app.config.language = Some(LocaleChoice::Fixed(Locale::EnUs));
    plinth_i18n::set_locale(Locale::EnUs);
    install(&mut app, &root, template_source().path());
    assert_eq!(app.plugin_panels()[0].title, "Test Panel");
    app.select_theme(true);
    app.split_editor(plinth_editor::panes::Axis::Row);
    app.cycle_pane(true);
    let pane = app.editor.panes.focused;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(760., 540., 2.);
    settle(&mut app);
    let original = text(&app);
    app.open_plugin_panel("example.actions", "tools");
    settle(&mut app);
    assert!(app.panels.right_sidebar.peek);
    key(&mut app, NamedKey::ArrowDown);
    assert_eq!(app.panels.right_sidebar.plugin.selected, 1);
    shoot(&mut app, "panel-narrow-dark");
    key(&mut app, NamedKey::Enter);
    assert!(!app.panels.right_sidebar.peek);
    assert_eq!(app.focus, Focus::Editor);
    assert!(text(&app).contains("标记行"));
    assert_eq!(app.editor.panes.focused, pane);
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), original);
    app.open_plugin_panel("example.actions", "tools");
    settle(&mut app);
    key(&mut app, NamedKey::Escape);
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.panels.right_sidebar.peek);
    app.open_plugin_panel("example.actions", "tools");
    settle(&mut app);
    press(&mut app, PanelHit::Action(1));
    assert!(!app.panels.right_sidebar.peek);
    assert!(text(&app).contains("标记行"));
    assert_eq!(app.editor.panes.focused, pane);
}

fn second_package() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let ids: Vec<_> = (0..40).map(|i| format!("item-{i}")).collect();
    let templates: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            serde_json::json!({
                "id":id,"title":format!("插入条目 {}",i+1),"path":"item.md"
            })
        })
        .collect();
    let manifest = serde_json::json!({
        "id":"example.rows","name":"长列表","version":"1.0.0",
        "contributes":{"templates":templates,"panels":[
            {"id":"tools","title":"列表面板","actions":ids}
        ]}
    });
    fs::write(dir.path().join("item.md"), "条目").unwrap();
    fs::write(dir.path().join("plugin.json"), manifest.to_string()).unwrap();
    dir
}

#[test]
fn right_sidebar_and_palette_keep_visual_insert_positions() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("visual-insert");
    install(&mut app, &root, second_package().path());
    for sidebar in [true, false] {
        for table in [false, true] {
            let source = if table {
                "| A | B | C |\n|---|---|---|\n| 雨棚 |"
            } else {
                "上段"
            };
            let path = root
                .parent()
                .unwrap()
                .join(format!("visual-{sidebar}-{table}.md"));
            fs::write(&path, source).unwrap();
            app.open_path(&path);
            app.set_preview_mode(plinth_editor::PreviewMode::Preview);
            crate::app::snapshot::settle_markdown(&mut app, 4);
            if table {
                let at = source[..source.find('雨').unwrap()].chars().count();
                app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(at);
                key(&mut app, NamedKey::Tab);
                key(&mut app, NamedKey::Tab);
                assert_eq!(app.selected_missing_cell().unwrap().position, (1, 2));
            } else {
                let laid = app.preview.markdown.session.layout.as_ref().unwrap();
                let below = (
                    laid.column_bounds().0 + 10.,
                    app.preview.markdown.area.y + laid.height() + 20.,
                );
                click(&mut app, below);
                assert!(app.virtual_tail_active());
            }
            let target = app.plugin_template_target();
            if sidebar {
                let r = app.layout.right_sidebar_button;
                click(&mut app, (r.x + r.w / 2., r.y + r.h / 2.));
                settle(&mut app);
                assert_eq!(app.focus, Focus::RightSidebar);
                assert_eq!(target, app.plugin_template_target());
                let pos = at(&app, PanelHit::Action(0));
                app.scroll_target_by(ScrollTarget::PluginPanel, pos, false, (0., -5000.));
                paint(&mut app);
                key(&mut app, NamedKey::Enter);
                assert_eq!(text(&app), source);
                assert_eq!(target, app.plugin_template_target());
                key(&mut app, NamedKey::Enter);
                app.set_right_sidebar(false);
                settle(&mut app);
            } else {
                app.open_palette();
                app.on_ime(Ime::Commit("item-0".into()));
                assert!(matches!(
                    app.palette_command(0),
                    Some(PaletteCommand::Template(_))
                ));
                assert_eq!(target, app.plugin_template_target());
                app.picker_accept();
            }
            let expected = if table {
                format!("{source}  | 条目 |")
            } else {
                format!("{source}\n\n条目")
            };
            assert_eq!(text(&app), expected);
            assert!(app.run_action(Action::Undo));
            assert_eq!(text(&app), source);
            assert!(app.run_action(Action::Redo));
            assert_eq!(text(&app), expected);
        }
    }
}

#[test]
fn right_sidebar_click_settles_inline_rename_without_editing_the_note() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("panel-rename");
    let folder = crate::app::snapshot::empty_folder("panel-rename-tree");
    let path = folder.join("draft.md");
    fs::write(&path, "原文").unwrap();
    app.open_path(&folder);
    app.open_path(&path);
    app.panels.sidebar.visible = true;
    app.panels.sidebar.view = crate::layout::SidebarView::Files;
    install(&mut app, &root, template_source().path());
    app.toggle_right_sidebar();
    settle(&mut app);
    let path = app.editor.active().unwrap().path.clone().unwrap();
    app.start_rename(&path);
    assert!(app.panels.name_input.is_some());
    paint(&mut app);
    press(&mut app, PanelHit::Action(0));
    assert!(app.panels.name_input.is_none());
    assert_eq!(text(&app), "原文");

    app.config.terminal_enabled = Some(true);
    app.terminal.open = true;
    app.terminal.height = crate::app::terminal::DEFAULT_HEIGHT;
    app.relayout();
    app.terminal.tabs = vec![crate::app::terminal::TermTab::new(1, app.terminal_size())];
    app.open_terminal_rename(0);
    app.terminal.rename.as_mut().unwrap().1.set_text("tools");
    paint(&mut app);
    press(&mut app, PanelHit::Action(0));
    assert!(app.terminal.rename.is_none());
    assert_eq!(app.terminal.tabs[0].label(), "tools");
    assert_eq!(text(&app), "原文");
}

#[test]
fn right_sidebar_scroll_requires_a_visible_selection_before_activation() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("panel-scroll");
    install(&mut app, &root, second_package().path());
    let original = text(&app);
    app.open_plugin_panel("example.rows", "tools");
    settle(&mut app);
    assert!(app.right_sidebar_open());
    let pos = at(&app, PanelHit::Action(0));
    app.scroll_target_by(ScrollTarget::PluginPanel, pos, false, (0., -9000.));
    paint(&mut app);
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Action(0)).is_none());
    key(&mut app, NamedKey::Enter);
    assert_eq!(text(&app), original);
    assert_eq!(app.focus, Focus::RightSidebar);
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Action(0)).is_some());
    key(&mut app, NamedKey::Enter);
    assert_ne!(text(&app), original);
    assert!(app.run_action(Action::Undo));

    app.toggle_right_sidebar();
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(760., 540., 2.);
    settle(&mut app);
    app.open_plugin_panel("example.rows", "tools");
    settle(&mut app);
    assert!(app.panels.right_sidebar.peek);
    let pos = at(&app, PanelHit::Action(0));
    app.scroll_target_by(ScrollTarget::PluginPanel, pos, false, (0., -9000.));
    // A key can arrive before the wheel event has been painted.
    key(&mut app, NamedKey::Space);
    assert_eq!(text(&app), original);
    assert!(app.panels.right_sidebar.peek);
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Action(0)).is_some());
    key(&mut app, NamedKey::ArrowDown);
    assert_eq!(app.panels.right_sidebar.plugin.selected, 1);
    key(&mut app, NamedKey::Space);
    assert_ne!(text(&app), original);
    assert!(!app.panels.right_sidebar.peek);
}

#[test]
fn right_sidebar_scroll_does_not_choose_hidden_panel() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("panel-menu-scroll");
    install(&mut app, &root, template_source().path());
    let panel = app.plugin_panels()[0].clone();
    for i in 1..40 {
        let mut other = panel.clone();
        other.plugin_id = format!("example.panel-{i}");
        other.tool_id = format!("plugin:{}/{}", other.plugin_id, other.id);
        app.extensions.panels.push(other);
    }
    app.toggle_right_sidebar();
    settle(&mut app);
    key(&mut app, NamedKey::Tab);
    key(&mut app, NamedKey::ArrowDown);
    let pos = at(&app, PanelHit::Panel(1));
    app.scroll_target_by(ScrollTarget::PluginPanel, pos, false, (0., -9000.));
    paint(&mut app);
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Panel(1)).is_none());
    key(&mut app, NamedKey::Space);
    assert!(app.panels.right_sidebar.plugin.menu);
    assert_eq!(app.active_plugin_panel(), Some(&panel));
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Panel(1)).is_some());
    key(&mut app, NamedKey::Enter);
    assert_eq!(
        app.active_plugin_panel().unwrap().plugin_id,
        "example.panel-1"
    );
}

#[test]
fn right_sidebar_independent_plugin_slots_survive_reload_and_disable() {
    use crate::app::workspace::right_sidebar::{order::Edit, tools::Tool};
    use winit::event::MouseButton;
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("panel-order");
    install(&mut app, &root, template_source().path());
    install(&mut app, &root, second_package().path());
    app.config.ui_right_sidebar_tools = vec!["plugins".into(), "outline".into()];
    app.toggle_right_sidebar();
    settle(&mut app);
    let (a, b) = (Tool::Plugin(0), Tool::Plugin(1));
    assert_eq!(&*app.sidebar_tools(), &[a, b, Tool::Outline]);
    assert_eq!(app.sidebar_tool_title(b), "列表面板");
    press(&mut app, PanelHit::Tool(b));
    assert_eq!(app.active_plugin_panel().unwrap().plugin_id, "example.rows");
    assert!(app.right_panel_key(&Key::Named(NamedKey::ArrowLeft), false));
    assert_eq!(app.sidebar_tool(), a);
    app.edit_sidebar_tools(b, Edit::Left);
    app.edit_sidebar_tools(a, Edit::Toggle(a));
    assert_eq!(app.sidebar_tool(), b);
    assert_eq!(
        app.config.ui_right_sidebar_tools,
        ["plugin:example.rows/tools", "outline"]
    );
    settle(&mut app);
    let (x, y) = at(&app, PanelHit::Tool(b));
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.edit_extension_state(|s| s.set_enabled("example.rows", false)));
    app.sync_extensions();
    settle(&mut app);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(&*app.sidebar_tools(), &[Tool::Outline]);
    app.edit_sidebar_tools(Tool::Outline, Edit::Toggle(Tool::Tags));
    assert!(app.edit_extension_state(|s| s.set_enabled("example.rows", true)));
    app.sync_extensions();
    settle(&mut app);
    assert_eq!(&*app.sidebar_tools(), &[b, Tool::Outline, Tool::Tags]);
    assert_eq!(app.sidebar_tool(), Tool::Outline);
    app.open_plugin_panel("example.actions", "tools");
    assert_eq!(app.sidebar_tool(), a);
    assert!(!app.configured_tools().contains(&a));
    assert!(app.sidebar_tools().contains(&a));
    app.edit_sidebar_tools(a, Edit::Reset);
    settle(&mut app);
    assert!(app.configured_tools().contains(&a));
    assert!(app.configured_tools().contains(&b));
    shoot(&mut app, "sidebar-plugins");
}

#[test]
fn right_sidebar_two_windows_keep_distinct_panels_and_drop_obsolete_hits() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("first");
    app.config.language = Some(LocaleChoice::Fixed(Locale::ZhCn));
    plinth_i18n::set_locale(Locale::ZhCn);
    install(&mut app, &root, template_source().path());
    install(&mut app, &root, second_package().path());
    let (mut other, _) = window("second");
    assert_eq!(app.plugin_panels().len(), 2);
    for a in [&mut app, &mut other] {
        a.toggle_right_sidebar();
        settle(a);
    }
    press(&mut app, PanelHit::Selector);
    shoot(&mut app, "panel-choices");
    press(&mut app, PanelHit::Panel(1));
    assert_eq!(app.active_plugin_panel().unwrap().plugin_id, "example.rows");
    assert_eq!(
        other.active_plugin_panel().unwrap().plugin_id,
        "example.actions"
    );
    let pos = at(&app, PanelHit::Action(1));
    let target = app.scroll_target_at(pos.0, pos.1);
    assert_eq!(target, ScrollTarget::PluginPanel);
    assert!(app.hits.panel.max_scroll > 0.);
    let before = app.plugin_template_target();
    for _ in 0..2 {
        app.scroll_target_by(target, pos, false, (0., -9000.));
        paint(&mut app);
    }
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Action(39)).is_some());
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Action(0)).is_none());
    assert_eq!(app.plugin_template_target(), before);
    app.toggle_right_sidebar();
    settle(&mut app);
    app.toggle_right_sidebar();
    settle(&mut app);
    assert_eq!(app.active_plugin_panel().unwrap().plugin_id, "example.rows");
    key(&mut app, NamedKey::Tab);
    assert!(app.panels.right_sidebar.plugin.menu);
    key(&mut app, NamedKey::Escape);
    assert!(!app.panels.right_sidebar.plugin.menu);
    let old = at(&app, PanelHit::Action(0));
    assert!(app.edit_extension_state(|s| s.set_enabled("example.rows", false)));
    app.sync_extensions();
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(
        app.active_plugin_panel().unwrap().plugin_id,
        "example.actions"
    );
    assert!(app.hits.panel.at(old.0, old.1).is_none());
    click(&mut app, old);
    assert_eq!(app.plugin_template_target(), before);
    app.set_experimental_extensions(false);
    settle(&mut app);
    assert!(app.active_plugin_panel().is_none());
    assert!(app.hits.panel.rows.entries().all(|(_, hit)| matches!(
        hit,
        PanelHit::Tool(_) | PanelHit::Item(_) | PanelHit::Fold(_)
    )));
    assert_eq!(app.scroll_target_at(old.0, old.1), ScrollTarget::Blocked);
    assert!(other.active_plugin_panel().is_some());
}

#[test]
fn right_sidebar_returns_focus_and_never_activates_an_invisible_row() {
    let (mut app, root) = window("focus");
    install(&mut app, &root, template_source().path());
    app.toggle_right_sidebar();
    settle(&mut app);
    let original = text(&app);
    let pos = at(&app, PanelHit::Action(0));
    app.ime.preedit = "wen".into();
    click(&mut app, pos);
    assert_eq!(text(&app), original);
    app.ime.preedit.clear();
    app.apply_markdown_focus(true);
    settle(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.right_sidebar_present());
    assert!(app.hits.panel.at(pos.0, pos.1).is_none());
    app.apply_markdown_focus(false);
    settle(&mut app);
    assert!(app.right_sidebar_open());
    app.toggle_right_sidebar();
    settle(&mut app);

    // Use the terminal layout only, without launching a shell.
    app.config.terminal_enabled = Some(true);
    app.terminal.open = true;
    app.terminal.height = crate::app::terminal::DEFAULT_HEIGHT;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(760., 480., 1.);
    app.relayout();
    app.focus = Focus::Terminal;
    app.toggle_right_sidebar();
    settle(&mut app);
    assert!(app.panels.right_sidebar.peek);
    let sidebar = app.layout.right_sidebar;
    let (x, y) = (sidebar.x + 40., sidebar.bottom() - 40.);
    assert_eq!(app.scroll_target_at(x, y), ScrollTarget::PluginPanel);
    click(&mut app, (x, y));
    assert_eq!(app.focus, Focus::RightSidebar);
    key(&mut app, NamedKey::Escape);
    assert_eq!(app.focus, Focus::Terminal);
    assert_eq!(text(&app), original);
}

#[test]
fn right_sidebar_outline_survives_plugin_reload_and_blocks_stale_actions() {
    use crate::app::workspace::right_sidebar::RightPanel;
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("host");
    install(&mut app, &root, template_source().path());
    install(&mut app, &root, second_package().path());
    let (mut other, _) = window("other-host");
    other.open_plugin_panel("example.rows", "tools");
    settle(&mut other);
    let original = text(&app);
    app.toggle_right_sidebar();
    settle(&mut app);
    let old = at(&app, PanelHit::Action(0));
    key(&mut app, NamedKey::Tab);
    assert!(app.panels.right_sidebar.plugin.menu);
    app.open_right_panel(RightPanel::Outline);
    assert!(app.hits.panel.at(old.0, old.1).is_none());
    assert!(app.hits.panel.keyboard.is_none());
    assert!(!app.panels.right_sidebar.plugin.menu);
    for enabled in [true, false, true] {
        app.set_experimental_extensions(enabled);
        settle(&mut app);
        if !enabled {
            // 忽略已过期的插件命令，保留内置面板与焦点。
            app.open_plugin_panel("example.actions", "tools");
        }
        assert_eq!(app.active_right_panel(), Some(&RightPanel::Outline));
        assert_eq!(app.focus, Focus::RightSidebar);
        assert!(app.active_plugin_panel().is_none());
        assert!(app.hits.panel.rows.entries().all(|(_, hit)| matches!(
            hit,
            PanelHit::Tool(_) | PanelHit::Item(_) | PanelHit::Fold(_)
        )));
        assert_eq!(app.scroll_target_at(old.0, old.1), ScrollTarget::Blocked);
        click(&mut app, old);
        key(&mut app, NamedKey::Enter);
        assert_eq!(text(&app), original);
        assert_eq!(app.focus, Focus::RightSidebar);
    }
    assert_eq!(
        other.active_plugin_panel().unwrap().plugin_id,
        "example.rows"
    );
    assert_eq!(other.focus, Focus::RightSidebar);
    app.open_plugin_panel("example.actions", "tools");
    settle(&mut app);
    assert_eq!(app.active_plugin_panel().unwrap().id, "tools");
    assert_eq!(app.focus, Focus::RightSidebar);
    assert!(app.hits.panel.keyboard.is_some());
    key(&mut app, NamedKey::Escape);
    assert_eq!(app.focus, Focus::Editor);
}

#[test]
fn right_sidebar_groups_render_headers_icons_and_recheck_actions() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path();
    fs::create_dir_all(src.join("locales")).unwrap();
    fs::write(
        src.join("locales/zh-CN.json"),
        r#"{"panel":"写作工具","cycle":"周期记录","capture":"灵感速记"}"#,
    )
    .unwrap();
    fs::write(
        src.join("plugin.json"),
        r#"{
            "id": "example.writing-kit",
            "name": "Writing Kit",
            "version": "1.0.0",
            "contributes": {
                "templates": [
                    { "id": "quick", "title": "快速备注", "path": "quick.md" },
                    { "id": "daily", "title": "今日记录", "path": "daily.md" },
                    { "id": "weekly", "title": "周报框架", "path": "weekly.md" },
                    { "id": "inbox", "title": "灵感一条", "path": "inbox.md" }
                ],
                "panels": [{
                    "id": "main",
                    "title": "%panel%",
                    "description": "常用写作模板分组。",
                    "actions": ["quick", "daily", "weekly", "inbox"],
                    "groups": [
                        { "title": "%cycle%", "icon": "calendar", "actions": ["daily", "weekly"] },
                        { "title": "%capture%", "icon": "list-tree", "actions": ["inbox"] }
                    ]
                }]
            }
        }"#,
    )
    .unwrap();
    fs::write(src.join("quick.md"), "QUICK\n").unwrap();
    fs::write(src.join("daily.md"), "DAILY\n").unwrap();
    fs::write(src.join("weekly.md"), "---\ndraft: true\n---\n\n{{cursor}}").unwrap();
    fs::write(src.join("inbox.md"), "INBOX\n").unwrap();

    let (mut app, root) = window("grouped-tools");
    app.config.language = Some(LocaleChoice::Fixed(Locale::ZhCn));
    plinth_i18n::set_locale(Locale::ZhCn);
    install(&mut app, &root, src);
    let original = text(&app);

    app.open_plugin_panel("example.writing-kit", "main");
    settle(&mut app);
    let panel = app.active_plugin_panel().unwrap();
    assert_eq!(panel.ungrouped_len, 1);
    assert_eq!(panel.groups.len(), 2);
    assert_eq!(panel.groups[0].title, "周期记录");
    assert_eq!(panel.groups[0].icon, Some(crate::icons::UiIcon::Calendar));
    assert_eq!(panel.groups[1].title, "灵感速记");
    assert_eq!(panel.groups[1].icon, Some(crate::icons::UiIcon::ListTree));
    shoot(&mut app, "panel-groups-light");

    // Clicking a group header gap between Action(0) and Action(1) must not insert anything.
    let r0 = app.hits.panel.rows.rect_of(&PanelHit::Action(0)).unwrap();
    let r1 = app.hits.panel.rows.rect_of(&PanelHit::Action(1)).unwrap();
    let header_mid = (r0.x + r0.w * 0.5, (r0.bottom() + r1.y) * 0.5);
    assert!(app.hits.panel.at(header_mid.0, header_mid.1).is_none());
    click(&mut app, header_mid);
    assert_eq!(text(&app), original);

    // Keyboard navigation walks ungrouped then grouped actions in order.
    app.focus = Focus::RightSidebar;
    key(&mut app, NamedKey::ArrowDown);
    assert_eq!(app.panels.right_sidebar.plugin.selected, 1);
    assert_eq!(app.hits.panel.keyboard, Some(PanelHit::Action(1)));
    app.set_window_focused(false);
    key(&mut app, NamedKey::Enter);
    assert_eq!(text(&app), original);
    assert_eq!(app.hits.panel.keyboard, None);
    app.set_window_focused(true);
    paint(&mut app);
    assert_eq!(app.hits.panel.keyboard, Some(PanelHit::Action(1)));
    key(&mut app, NamedKey::Enter);
    assert!(text(&app).ends_with("DAILY\n"));
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), original);

    // A template that only edits front matter must still return typing to the note.
    for keyboard in [true, false] {
        app.focus = Focus::RightSidebar;
        if keyboard {
            key(&mut app, NamedKey::ArrowDown);
            assert_eq!(app.panels.right_sidebar.plugin.selected, 2);
            key(&mut app, NamedKey::Enter);
        } else {
            press(&mut app, PanelHit::Action(2));
        }
        let inserted = text(&app);
        assert!(
            inserted.contains("draft: true") && inserted.ends_with(&original),
            "{inserted:?}"
        );
        app.on_key_press(
            &KeyPress {
                state: ElementState::Pressed,
                logical_key: Key::Character("7".into()),
                physical_key: PhysicalKey::Code(KeyCode::Digit7),
                location: KeyLocation::Standard,
                text: Some("7".into()),
                repeat: false,
            },
            "7",
            None,
        );
        assert_eq!(text(&app), format!("{inserted}7"), "{:?}", app.focus);
        assert!(app.run_action(Action::Undo));
        assert_eq!(text(&app), inserted);
        assert!(app.run_action(Action::Undo));
        assert_eq!(text(&app), original);
        settle(&mut app);
    }

    // Dark theme visual snapshot.
    app.select_theme(true);
    settle(&mut app);
    shoot(&mut app, "panel-groups-dark");

    // Mutate manifest on disk so effective_actions() changes -> stale recheck blocks insertion.
    let manifest_path = root.join("example.writing-kit/plugin.json");
    let swapped = fs::read_to_string(&manifest_path)
        .unwrap()
        .replace(r#"["daily", "weekly"]"#, r#"["weekly", "daily"]"#);
    fs::write(&manifest_path, swapped).unwrap();
    press(&mut app, PanelHit::Action(1));
    assert_eq!(text(&app), original);

    // Disabling extension clears the grouped panel and commands cleanly.
    let idx = app
        .extensions
        .entries
        .iter()
        .position(|e| e.id == "example.writing-kit")
        .unwrap();
    app.toggle_extension(idx);
    settle(&mut app);
    assert!(app.active_plugin_panel().is_none());
    assert!(app.plugin_templates().is_empty());
}

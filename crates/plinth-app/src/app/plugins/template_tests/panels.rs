//! Install the real template package in the same isolated desktop environment as the palette tests.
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

#[test]
fn right_sidebar_action_matches_palette_and_rechecks_the_target_and_package() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("interview");
    app.config.language = Some(LocaleChoice::Fixed(Locale::ZhCn));
    plinth_i18n::set_locale(Locale::ZhCn);
    install(&mut app, &root, &sample());
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.right_sidebar_present());
    let original = text(&app);
    app.open_palette();
    app.on_ime(Ime::Commit("打开采访写作包".into()));
    assert!(matches!(
        app.palette_command(0),
        Some(PaletteCommand::Panel(_))
    ));
    app.picker_accept();
    settle(&mut app);
    assert_eq!(app.focus, Focus::PluginPanel);
    assert!(app.hits.panel.rows.rect_of(&PanelHit::Selector).is_none());
    shoot(&mut app, "panel-interview");
    press(&mut app, PanelHit::Action(0));
    assert_eq!(app.focus, Focus::Editor);
    assert!(app.right_sidebar_open());
    let inserted = text(&app);
    assert!(inserted.contains("## 采访记录 · "), "{inserted}");
    let caret = app.editor.active().unwrap().selection;
    shoot(&mut app, "panel-inserted");
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), original);
    app.open_palette();
    app.on_ime(Ime::Commit("插入采访记录".into()));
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
    let path = root.join("writer.interview/plugin.json");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        manifest.replace("[\"record\", \"followup\"]", "[\"followup\", \"record\"]"),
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
    install(&mut app, &root, &sample());
    assert_eq!(app.plugin_panels()[0].title, "Interview Kit");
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
    app.open_plugin_panel("writer.interview", "interview");
    settle(&mut app);
    assert!(app.panels.right_sidebar.peek);
    key(&mut app, NamedKey::ArrowDown);
    assert_eq!(app.panels.right_sidebar.panel.selected, 1);
    shoot(&mut app, "panel-narrow-dark");
    key(&mut app, NamedKey::Enter);
    assert!(!app.panels.right_sidebar.peek);
    assert_eq!(app.focus, Focus::Editor);
    assert!(text(&app).contains("追问"));
    assert_eq!(app.editor.panes.focused, pane);
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), original);
    app.open_plugin_panel("writer.interview", "interview");
    settle(&mut app);
    key(&mut app, NamedKey::Escape);
    assert_eq!(app.focus, Focus::Editor);
    assert!(!app.panels.right_sidebar.peek);
    app.open_plugin_panel("writer.interview", "interview");
    settle(&mut app);
    press(&mut app, PanelHit::Action(1));
    assert!(!app.panels.right_sidebar.peek);
    assert!(text(&app).contains("追问"));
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
                "id":id,"title":format!("插入问题 {}",i+1),"path":"question.md"
            })
        })
        .collect();
    let manifest = serde_json::json!({
        "id":"writer.questions","name":"问题清单","version":"1.0.0",
        "contributes":{"templates":templates,"panels":[
            {"id":"interview","title":"提问助手","actions":ids}
        ]}
    });
    fs::write(dir.path().join("question.md"), "问题").unwrap();
    fs::write(dir.path().join("plugin.json"), manifest.to_string()).unwrap();
    dir
}

#[test]
fn right_sidebar_two_windows_keep_distinct_panels_and_drop_obsolete_hits() {
    if !super::super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = window("first");
    app.config.language = Some(LocaleChoice::Fixed(Locale::ZhCn));
    plinth_i18n::set_locale(Locale::ZhCn);
    install(&mut app, &root, &sample());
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
    assert_eq!(
        app.active_plugin_panel().unwrap().plugin_id,
        "writer.questions"
    );
    assert_eq!(
        other.active_plugin_panel().unwrap().plugin_id,
        "writer.interview"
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
    assert_eq!(
        app.active_plugin_panel().unwrap().plugin_id,
        "writer.questions"
    );
    key(&mut app, NamedKey::Tab);
    assert!(app.panels.right_sidebar.panel.menu);
    key(&mut app, NamedKey::Escape);
    assert!(!app.panels.right_sidebar.panel.menu);
    let old = at(&app, PanelHit::Action(0));
    assert!(app.edit_extension_state(|s| s.set_enabled("writer.questions", false)));
    app.sync_extensions();
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(
        app.active_plugin_panel().unwrap().plugin_id,
        "writer.interview"
    );
    assert!(app.hits.panel.at(old.0, old.1).is_none());
    click(&mut app, old);
    assert_eq!(app.plugin_template_target(), before);
    app.set_experimental_extensions(false);
    settle(&mut app);
    assert!(app.active_plugin_panel().is_none());
    assert!(app.hits.panel.rows.entries().next().is_none());
    assert_eq!(app.scroll_target_at(old.0, old.1), ScrollTarget::Blocked);
    assert!(other.active_plugin_panel().is_some());
}

#[test]
fn right_sidebar_returns_focus_and_never_activates_an_invisible_row() {
    let (mut app, root) = window("focus");
    install(&mut app, &root, &sample());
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
    assert_eq!(app.focus, Focus::PluginPanel);
    key(&mut app, NamedKey::Escape);
    assert_eq!(app.focus, Focus::Terminal);
    assert_eq!(text(&app), original);
}

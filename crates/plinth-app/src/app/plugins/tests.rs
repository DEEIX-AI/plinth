//! 离屏命令面板与真实子进程。测试包、授权记录和文档都在临时目录内。
use super::*;
use crate::app::lifecycle::alert::AlertPart;
use crate::app::snapshot::{blank_app, click, paint, sample_folder, shoot};
use plinth_config::files::extensions_dir;
use std::{
    fs,
    time::{Duration, Instant},
};
use winit::keyboard::{Key, NamedKey};

const FORMAT: &str = r#"{
  "id":"test.words","name":"Words","version":"1.0.0","winc":">=0.3.0",
  "permissions":[{"kind":"process","command":"tr","args":["a-z","A-Z"]}],
  "contributes":{"commands":[{"id":"uppercase","title":"Uppercase","command":"tr",
    "args":["a-z","A-Z"],"in":"background","shell":false,"stdin":"selection",
    "output":"replaceSelection","when":{"extensions":["txt"]}}]}}"#;

fn setup(name: &str, source: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let root = extensions_dir().unwrap();
    let pack = root.join("test.words");
    fs::create_dir_all(&pack).unwrap();
    fs::write(pack.join("plugin.json"), source).unwrap();
    fs::write(dir.join("words.txt"), "one two 三").unwrap();
    let mut app = blank_app(false);
    app.open_path(&dir);
    app.open_path(&dir.join("words.txt"));
    app.config.experimental_extensions = Some(true);
    app.extensions.scan_dir(&root);
    assert!(!app.extensions.entries[0].enabled);
    let p = plinth_plugin::inspect(&pack).unwrap();
    assert!(p.can_activate(), "{:?}", p.warnings);
    app.review_plugin("test.words", true);
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .detail
            .contains("test.words")
    );
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert!(!extensions_state_path().unwrap().exists());
    app.review_plugin("test.words", true);
    approve(&mut app);
    // 设置窗口保存后，模拟主窗口经目录监听重新加载。
    app.extensions.state = commands::read_state(&extensions_state_path().unwrap()).unwrap();
    app.extensions.scan_dir(&root);
    assert!(app.extensions.entries[0].enabled);
    app.select(4, 7);
    (app, dir)
}

fn approve(app: &mut App) {
    press_first_action(app);
    assert!(app.overlays.alert.is_none());
}

fn press_first_action(app: &mut App) {
    paint(app);
    let rect = app
        .overlays
        .alert
        .as_ref()
        .unwrap()
        .hits
        .rect_of(&AlertPart::Button(1))
        .unwrap();
    click(app, (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
}

fn choose(app: &mut App) {
    app.open_palette();
    app.overlays.picker.input.set_text(">test.words");
    app.palette_refresh();
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.overlays.picker.selected = 0;
    app.palette_accept();
    let alert = app.overlays.alert.as_ref().expect("invocation review");
    assert!(alert.detail.contains("test.words"));
}

fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap()
}
fn finish(app: &mut App) {
    let until = Instant::now() + Duration::from_secs(10);
    while app.plugin_runs.task.is_some() {
        assert!(Instant::now() < until, "command did not complete");
        app.handle_event(UserEvent::PluginOutput(app.plugin_runs.number));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn palette_consent_process_and_single_undo() {
    let (mut app, _) = setup("plugin-undo", FORMAT);
    choose(&mut app);
    assert!(app.overlays.alert.as_ref().unwrap().detail.contains("A-Z"));
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert!(app.plugin_runs.task.is_none());
    assert_eq!(text(&app), "one two 三");
    choose(&mut app);
    approve(&mut app);
    assert!(app.plugin_runs.task.is_some());
    finish(&mut app);
    assert_eq!(text(&app), "one TWO 三");
    app.run(Command::Undo);
    assert_eq!(text(&app), "one two 三");
    assert_eq!(app.editor.active().unwrap().selection, Selection::new(4, 7));
}

#[test]
fn late_output_cannot_overwrite_typing_or_a_different_selection() {
    let (mut app, _) = setup("plugin-stale", FORMAT);
    choose(&mut app);
    approve(&mut app);
    app.run(Command::Paste("updated".into()));
    finish(&mut app);
    assert_eq!(text(&app), "one updated 三");
    app.select(0, 3);
    choose(&mut app);
    approve(&mut app);
    app.select(4, 11);
    finish(&mut app);
    assert_eq!(text(&app), "one updated 三");
}

#[test]
fn switch_away_and_back_invalidates_the_original_call() {
    let (mut app, dir) = setup("plugin-tabs", FORMAT);
    choose(&mut app);
    approve(&mut app);
    let i = app.editor.active.unwrap();
    app.open_path(&dir.join("a.txt"));
    app.activate_tab(i);
    finish(&mut app);
    assert_eq!(text(&app), "one two 三");
}

#[test]
fn changed_package_and_revoked_permission_invalidate_pending_results() {
    let (mut app, _) = setup("plugin-revoke", FORMAT);
    choose(&mut app);
    let pack = extensions_dir().unwrap().join("test.words");
    fs::write(pack.join("extra.txt"), "changed").unwrap();
    approve(&mut app);
    assert!(app.plugin_runs.task.is_none());
    fs::remove_file(pack.join("extra.txt")).unwrap();
    choose(&mut app);
    approve(&mut app);
    fs::remove_file(extensions_state_path().unwrap()).unwrap();
    finish(&mut app);
    assert_eq!(text(&app), "one two 三");
}

#[test]
#[ignore = "requires PLINTH_PTY pointing to a built helper and git on PATH"]
fn winc_git_status_uses_an_isolated_terminal() {
    use crate::app::terminal::TabEnd;
    let (mut app, dir) = setup(
        "plugin-terminal",
        r#"{
      "id":"test.words","name":"Git","version":"0.1.0","winc":">=0.3.0",
      "permissions":[{"kind":"process","command":"git"}],
      "contributes":{"commands":[{"id":"git-status","title":"Git status","command":"git",
        "args":["status","--short","--branch"],"in":"terminal","when":{"projectFiles":[".git"]}}]}}"#,
    );
    assert!(!app.plugin_available(&app.extensions.commands[0]));
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .unwrap()
            .success()
    );
    app.config.terminal_enabled = Some(true);
    choose(&mut app);
    approve(&mut app);
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        app.poll_terminal();
        paint(&mut app);
        app.after_terminal_frame();
        if app.terminal.tab().is_some_and(|t| {
            t.ended.is_some() && t.rows.iter().any(|r| r.text.contains("words.txt"))
        }) {
            break;
        }
        assert!(
            Instant::now() < until,
            "terminal: {:?}, error: {:?}, task: {}, lines: {:?}",
            app.terminal.tab().and_then(|tab| tab.ended),
            app.terminal.error,
            app.plugin_runs.task.is_some(),
            app.terminal
                .tab()
                .map(|t| t.rows.iter().map(|r| &r.text).collect::<Vec<_>>())
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let tab = app.terminal.tab().unwrap();
    assert!(matches!(tab.ended, Some(TabEnd::Exited(0))));
    assert!(tab.shell.is_none());
    assert!(
        tab.rows.iter().any(|r| r.text.contains("words.txt")),
        "{:?}",
        tab.rows.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    app.extensions.state.grants.clear();
    app.close_revoked_plugin_tabs();
    assert!(app.terminal.tab().is_none());
}

fn mapping() -> String {
    include_str!("../../../../../docs/examples/plugins/transform/plugin.json")
        .replace("example.transform", "test.words")
}

fn submit(app: &mut App, raw: &str) {
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text(raw);
    app.submit_form_dialog();
}

#[test]
fn context_menu_shortcut_and_cancelled_or_remembered_input() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    use plinth_plugin::interface::Place;
    let (mut app, dir) = setup(
        "plugin-context",
        &mapping().replace("\"remember\": false", "\"remember\": true"),
    );
    let i = app
        .extensions
        .items
        .iter()
        .position(|i| matches!(i.place, Place::Menu(..)))
        .unwrap();
    let editor = MenuTarget::Editor(app.editor.active().unwrap().id);
    app.open_context_menu(editor.clone(), (150.0, 150.0));
    app.run_menu_command(MenuCommand::Plugin(i));
    assert_eq!(
        app.overlays.form_dialog.as_ref().unwrap().name.text(),
        "A-Z"
    );
    submit(&mut app, " ");
    assert!(app.overlays.form_dialog.as_ref().unwrap().error.is_some());
    submit(&mut app, "B-Z");
    assert!(app.overlays.alert.as_ref().unwrap().detail.contains("B-Z"));
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    let saved = || commands::read_state(&extensions_state_path().unwrap()).unwrap();
    assert!(!saved().config.contains_key("test.words"));
    let (stroke, _) = crate::keymap::parse_spec("ctrl+alt+shift+u").unwrap();
    assert!(app.on_shortcut(stroke));
    submit(&mut app, "A-Z");
    approve(&mut app);
    finish(&mut app);
    assert_eq!(text(&app), "one TWO 三");
    let entry = &app.extensions.commands[0];
    assert_eq!(
        entry
            .schema
            .values(&saved(), &entry.id, app.editor.root())
            .inputs["target"]
            .as_str(),
        Some("A-Z")
    );
    assert!(
        entry
            .schema
            .values(&saved(), &entry.id, Some(&dir.join("another-project")))
            .inputs
            .is_empty()
    );
    app.select(0, 0);
    assert!(app.with_plugin_menu(&editor, vec![]).is_empty());
    assert!(!app.on_shortcut(stroke));
}

#[test]
fn toolbar_dialog_uses_current_draft_and_persists_only_approved_settings() {
    use crate::app::workspace::doc_chrome::DocActionButton;
    let (mut app, _) = setup("plugin-toolbar", &mapping());
    app.relayout();
    paint(&mut app);
    let (rect, _) = app
        .doc_action_rects()
        .into_iter()
        .find(|(_, b)| matches!(b, DocActionButton::Plugin(_)))
        .expect("plugin button");
    click(&mut app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    submit(&mut app, "tw");
    submit(&mut app, "TW");
    press_first_action(&mut app);
    assert!(app.overlays.alert.as_ref().unwrap().detail.contains("TW"));
    approve(&mut app);
    finish(&mut app);
    assert_eq!(text(&app), "one TWo 三");
    let state = commands::read_state(&extensions_state_path().unwrap()).unwrap();
    assert_eq!(state.config["test.words"]["source"], "tw");
    assert_eq!(state.config["test.words"].len(), 1);
    app.run(Command::Undo);
    assert_eq!(text(&app), "one two 三");
}

#[test]
fn plugin_preferences_apply_cancel_and_revocation() {
    use plinth_plugin::interface::Target;
    let (mut app, _) = setup("plugin-preferences", &mapping());
    let i = app
        .extensions
        .items
        .iter()
        .position(|i| i.target == Target::Settings)
        .unwrap();
    app.invoke_plugin_item(i, None);
    app.close_form_dialog();
    assert!(app.plugin_runs.form.is_none());
    app.invoke_plugin_item(i, None);
    submit(&mut app, "a-f");
    approve(&mut app);
    let path = extensions_state_path().unwrap();
    assert_eq!(
        commands::read_state(&path).unwrap().config["test.words"]["source"],
        "a-f"
    );
    app.invoke_plugin_item(i, None);
    assert_eq!(
        app.overlays.form_dialog.as_ref().unwrap().name.text(),
        "a-f"
    );
    submit(&mut app, "a-z");
    fs::remove_file(&path).unwrap();
    approve(&mut app);
    assert!(!path.exists());
    assert!(app.plugin_runs.form.is_none());
}

#[test]
fn shortcut_conflicts_and_active_composition_do_not_launch_a_command() {
    use plinth_plugin::interface::Place;
    let (mut app, _) = setup("plugin-shortcut-conflict", &mapping());
    let (stroke, _) = crate::keymap::parse_spec("ctrl+alt+shift+u").unwrap();
    app.ime.preedit = "拼".into();
    assert!(!app.try_plugin_shortcut(stroke));
    app.ime.preedit.clear();
    let shortcut = app
        .extensions
        .items
        .iter()
        .find(|i| matches!(i.place, Place::Shortcut(..)))
        .unwrap()
        .clone();
    app.extensions.items.push(shortcut);
    assert!(app.on_shortcut(stroke));
    assert!(app.plugin_runs.form.is_none() && app.plugin_runs.task.is_none());
    app.extensions.items.pop();
    let (select_all, _) = crate::keymap::parse_spec(if cfg!(target_os = "macos") {
        "cmd+a"
    } else {
        "ctrl+a"
    })
    .unwrap();
    if let Some(Place::Shortcut(key, _)) = app
        .extensions
        .items
        .iter_mut()
        .find(|i| matches!(i.place, Place::Shortcut(..)))
        .map(|i| &mut i.place)
    {
        *key = if cfg!(target_os = "macos") {
            "cmd+a"
        } else {
            "ctrl+a"
        }
        .into();
    }
    assert!(app.on_shortcut(select_all));
    assert!(app.plugin_runs.form.is_none() && app.plugin_runs.task.is_none());
    assert_eq!(app.editor.active().unwrap().selection.range(), 0..9);
}

#[test]
fn conditional_dialog_fields_follow_the_draft_and_cancel_as_one() {
    use plinth_plugin::interface::Target;
    let src = r#"{
      "id":"test.words","name":"Words","version":"1.0.0","winc":">=0.3.0",
      "permissions":[{"kind":"process","command":"tr"}],
      "contributes":{
        "commands":[{"id":"upper","title":"Upper","command":"tr","args":["a-z","A-Z"],"in":"background","shell":false}],
        "settings":[{"key":"enabled","title":"Enabled","type":"boolean","default":false},
          {"key":"mode","title":"Mode","type":"choice","options":["a","b"],"default":"b"}],
        "dialogs":[{"id":"settings","title":"Options","fields":["enabled",{"key":"mode","when":{"values":{"enabled":true}}}],
          "footer":{"right":[{"action":"apply"}]}}]
      }}"#;
    let (mut app, _) = setup("plugin-conditional", src);
    let i = app
        .extensions
        .items
        .iter()
        .position(|i| matches!(i.target, Target::Dialog(_)))
        .unwrap();
    app.invoke_plugin_item(i, None);
    press_first_action(&mut app);
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .message
            .contains("Mode")
    );
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert!(app.plugin_runs.form.is_none());
    assert!(!app.extensions.state.config.contains_key("test.words"));
    app.invoke_plugin_item(i, None);
    press_first_action(&mut app);
    press_first_action(&mut app);
    approve(&mut app);
    let saved = commands::read_state(&extensions_state_path().unwrap()).unwrap();
    assert_eq!(saved.config["test.words"]["enabled"], true);
    assert_eq!(saved.config["test.words"]["mode"], "a");
}

#[test]
fn stale_resource_toggle_cannot_overwrite_another_windows_plugin_settings() {
    let dir = sample_folder("plugin-settings-two-windows");
    let path = dir.join("extensions-state.json");
    let mut registry = crate::extensions::ExtensionRegistry::default();
    let mut settings = registry.state.clone();
    settings
        .config
        .entry("example.transform".into())
        .or_default()
        .insert("source".into(), "a-z".into());
    assert!(commands::save_state(&path, &registry.state, &settings).unwrap());
    let disable = |s: &mut plinth_ext::ExtensionsState| s.set_enabled("paper.icons", false);
    assert!(!registry.update_state(&path, disable));
    assert!(registry.state.is_l0_enabled("paper.icons"));
    assert_eq!(commands::read_state(&path).unwrap(), settings);
    registry.state = settings.clone();
    assert!(registry.update_state(&path, disable));
    disable(&mut settings);
    assert_eq!(commands::read_state(&path).unwrap(), settings);
}

fn example(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/examples/plugins")
        .join(name)
        .join("plugin.json");
    fs::read_to_string(path)
        .unwrap()
        .replace(&format!("example.{name}"), "test.words")
}

fn tool(app: &mut App, op: Operation) {
    use plinth_plugin::interface::{Place, Target};
    let i = app
        .extensions
        .items
        .iter()
        .position(|item| {
            item.target == Target::Command
                && matches!(item.place, Place::Palette)
                && app.extensions.commands[item.index].operation == op
        })
        .unwrap();
    assert!(
        app.plugin_item_available(i, None),
        "{op:?}, {}",
        app.editor.active().unwrap().highlighter.language().id
    );
    app.invoke_plugin_item(i, None);
    assert!(
        app.overlays.alert.is_some(),
        "tool approval missing for {op:?}"
    );
    approve(app);
    let until = Instant::now() + Duration::from_secs(35);
    while app.plugin_runs.task.is_some() {
        assert!(Instant::now() < until, "{op:?} did not complete");
        app.handle_event(UserEvent::PluginOutput(app.plugin_runs.number));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn formatter_and_fixer_run_on_snapshots_and_undo() {
    let src = r#"{
      "id":"test.words","name":"Tools","version":"1.0.0","winc":">=0.3.0",
      "permissions":[{"kind":"process","command":"tr"}],
      "contributes":{
        "formatters":[{"language":"text","command":"tr a-z A-Z"}],
        "fixers":[{"language":"text","command":"tr A-Z a-z"}]
      }}"#;
    let (mut app, dir) = setup("plugin-format", src);
    tool(&mut app, Operation::Formatter);
    assert_eq!(text(&app), "ONE TWO 三");
    assert_eq!(app.editor.active().unwrap().selection, Selection::new(4, 7));
    tool(&mut app, Operation::Fixer);
    assert_eq!(text(&app), "one two 三");
    app.run(Command::Undo);
    assert_eq!(text(&app), "ONE TWO 三");
    app.run(Command::Undo);
    assert_eq!(text(&app), "one two 三");
    assert_eq!(
        fs::read_to_string(dir.join("words.txt")).unwrap(),
        "one two 三"
    );
}

#[test]
fn snippet_mirrors_choices_and_transforms_track_unicode() {
    let dir = sample_folder("plugin-mirrors");
    let mut app = blank_app(false);
    fs::write(dir.join("words.md"), "文").unwrap();
    app.open_path(&dir.join("words.md"));
    app.select(1, 1);
    app.insert_code_snippet(
        r#"${1:名} [$1] ${1/(.*)/${1:/upcase}/} ${2|甲,乙|}$0"#,
        None,
        vec![],
    )
    .unwrap();
    assert_eq!(text(&app), "文名 [名] 名 甲");
    assert!(app.editor.active().unwrap().has_cursors());
    app.run(Command::Insert("abc".into()));
    assert!(app.plugin_snippet_key(&Key::Named(NamedKey::Tab)));
    assert_eq!(text(&app), "文abc [abc] ABC 甲");
    assert!(app.plugin_snippet_key(&Key::Named(NamedKey::ArrowDown)));
    assert_eq!(text(&app), "文abc [abc] ABC 乙");
    assert!(app.plugin_snippet_key(&Key::Named(NamedKey::Tab)));
    assert!(app.plugin_runs.snippet.is_none());
    assert_eq!(
        app.editor.active().unwrap().selection.head,
        text(&app).chars().count()
    );
}

#[test]
fn escape_stops_typing_at_mirror_cursors() {
    let (mut app, _) = setup("plugin-escape", &example("format-markdown"));
    app.insert_code_snippet("${1:x} / $1", None, vec![])
        .unwrap();
    assert!(app.editor.active().unwrap().has_cursors());
    assert!(app.plugin_snippet_key(&Key::Named(NamedKey::Escape)));
    app.run(Command::Insert("y".into()));
    assert_eq!(text(&app), "one y / x 三");
}

#[test]
fn notebook_theme_slash_and_palette_selection() {
    let dir = sample_folder("plugin-notebook");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/plugins/notebook");
    let root = dir.join("extensions");
    let dest = root.join("example.notebook");
    fs::create_dir_all(&dest).unwrap();
    for name in ["plugin.json", "lake.json", "markdown.json"] {
        fs::copy(source.join(name), dest.join(name)).unwrap();
    }
    let mut app = blank_app(false);
    fs::write(dir.join("周报.md"), "文稿").unwrap();
    app.open_path(&dir.join("周报.md"));
    app.config.experimental_extensions = Some(true);
    app.extensions.scan_dir(&root);
    assert!(
        app.extensions.entries[0].enabled,
        "{:?}",
        app.extensions.entries[0].errors
    );
    app.themes
        .set_extension_themes(app.extensions.themes.clone());
    let id = app.extensions.themes[0].meta.id.clone();
    assert_eq!(app.themes.select(Some(&id), false).meta.name, "Lake");
    app.select(0, 2);
    app.open_palette();
    app.overlays.picker.input.set_text(">Quote selection");
    app.palette_refresh();
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.overlays.picker.selected = 0;
    app.palette_accept();
    assert_eq!(text(&app), "> 文稿\n> — Source");
    assert!(app.plugin_snippet_key(&Key::Named(NamedKey::Escape)));
    app.run(Command::Undo);
    assert_eq!(text(&app), "文稿");
    app.select(2, 2);
    app.run(Command::Insert("\n/meeting".into()));
    app.track_suggest();
    let i = app
        .preview
        .markdown
        .suggest
        .hits
        .iter()
        .position(|h| {
            matches!(
                h,
                crate::app::preview::markdown::suggest::Hit::Snippet { dynamic: true, .. }
            )
        })
        .expect("dynamic snippet");
    paint(&mut app);
    app.accept_suggest(i);
    assert!(
        text(&app).starts_with("文稿\n## 周报 · "),
        "{:?}",
        text(&app)
    );
    assert!(!text(&app).contains('$'));
    app.run(Command::Undo);
    assert_eq!(text(&app), "文稿\n/meeting");
    assert!(!app.plugin_snippet_key(&Key::Named(NamedKey::Tab)));
}

#[test]
#[ignore = "requires prettier on PATH"]
fn prettier_accepts_file_paths_with_spaces() {
    let (mut app, dir) = setup("plugin-prettier", &example("format-markdown"));
    let file = dir.join("示例 文档.md");
    fs::write(&file, "#   Heading\n\n-   Item").unwrap();
    app.open_path(&file);
    tool(&mut app, Operation::Formatter);
    assert_eq!(text(&app), "# Heading\n\n- Item\n");
    app.run(Command::Undo);
    assert_eq!(text(&app), "#   Heading\n\n-   Item");
}

#[test]
#[ignore = "requires clangd on PATH"]
fn clangd_formats_and_checks_the_unsaved_snapshot() {
    use plinth_plugin::tools::Query;
    let (mut app, dir) = setup("plugin-clangd", &example("c-language"));
    let file = dir.join("code.c");
    fs::write(&file, "int main(){return 0;}\n").unwrap();
    app.open_path(&file);
    tool(&mut app, Operation::Lsp(Query::Format));
    assert_eq!(text(&app), "int main() { return 0; }\n");
    app.run(Command::Undo);
    assert_eq!(text(&app), "int main(){return 0;}\n");
    app.select(0, text(&app).chars().count());
    app.run(Command::Paste("int main(){return unknown_value;}\n".into()));
    tool(&mut app, Operation::Lsp(Query::Diagnostics));
    let report = &app.overlays.alert.as_ref().expect("diagnostics").detail;
    assert!(report.contains("unknown_value"), "{report}");
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    let code = "int counter = 1;\nint main(){return counter;}\n";
    app.select(0, text(&app).chars().count());
    app.run(Command::Paste(code.into()));
    let pos = code.rfind("counter").unwrap() + 2;
    app.select(pos, pos);
    tool(&mut app, Operation::Lsp(Query::Hover));
    let hover = &app.overlays.alert.as_ref().expect("hover").detail;
    assert!(hover.contains("counter"), "{hover}");
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    let prefix = "int counter = 1;\nint main(){return coun";
    app.select(0, text(&app).chars().count());
    app.run(Command::Paste(prefix.into()));
    tool(&mut app, Operation::Lsp(Query::Completions));
    let list = &app.overlays.alert.as_ref().expect("completions").detail;
    assert!(list.contains("counter"), "{list}");
    assert_eq!(text(&app), prefix);
    assert_eq!(fs::read_to_string(file).unwrap(), "int main(){return 0;}\n");
}

#[test]
fn snippet_language_filters_palette_and_slash_and_switching_ends_mirrors() {
    let dir = sample_folder("plugin-snippet-lang");
    let root = dir.join("extensions");
    let pack = root.join("example.snippets");
    fs::create_dir_all(&pack).unwrap();
    fs::write(
        pack.join("plugin.json"),
        r#"{
      "id":"example.snippets", "name":"Scoped", "version":"1.0.0", "winc":">=0.3.0",
      "contributes":{"snippets":[{"language":"*", "path":"all.json"}]}
    }"#,
    )
    .unwrap();
    fs::write(
        pack.join("all.json"),
        r#"{
      "Pair":{"scope":"rust,c","prefix":"pair","body":"${1:name} = $1"},
      "Common":{"prefix":"common","body":"$TM_FILENAME"}
    }"#,
    )
    .unwrap();
    let mut app = blank_app(false);
    let file = dir.join("sample.rs");
    fs::write(&file, "").unwrap();
    app.open_path(&file);
    let tab = app.editor.active.unwrap();
    app.config.experimental_extensions = Some(true);
    app.extensions.scan_dir(&root);
    let entry = |title| {
        app.extensions
            .items
            .iter()
            .position(|item| item.title == title)
            .unwrap()
    };
    let pair = entry("Pair");
    let common = entry("Common");
    assert!(app.plugin_item_available(pair, None));
    app.invoke_plugin_item(pair, None);
    assert_eq!(text(&app), "name = name");
    assert!(app.editor.active().unwrap().has_cursors());
    let markdown = dir.join("note.md");
    fs::write(&markdown, "").unwrap();
    app.open_path(&markdown);
    assert!(!app.plugin_item_available(pair, None));
    assert!(app.plugin_item_available(common, None));
    app.run(Command::Insert("/pair".into()));
    app.track_suggest();
    assert!(
        !app.preview.markdown.suggest.hits.iter().any(|h| matches!(h,
        crate::app::preview::markdown::suggest::Hit::Snippet {title,..} if title == "Pair"))
    );
    app.activate_tab(tab);
    assert!(app.plugin_runs.snippet.is_none());
    assert!(!app.editor.active().unwrap().has_cursors());
}

fn manager(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let root = extensions_dir().unwrap();
    fs::create_dir_all(&root).unwrap();
    let mut app = blank_app(false);
    app.store.config_path = Some(dir.join("config.json"));
    app.config.experimental_extensions = Some(true);
    app.open_settings_page(Some(crate::layout::SettingsPage::Extensions));
    app.settings.motion = None;
    app.sync_extensions();
    paint(&mut app);
    (app, root)
}

fn manage_click(app: &mut App, action: crate::layout::PluginAction) {
    paint(app);
    let view = app.extensions_layout(app.settings_layout().body);
    let r = view
        .parts
        .iter()
        .find(|(_, p)| *p == crate::layout::SettingsPart::Plugin(action))
        .expect("available plugin action")
        .0;
    assert!(
        view.body.contains(r.x + r.w / 2., r.y + r.h / 2.),
        "{action:?} {r:?} {:?}",
        view.body
    );
    click(app, (r.x + r.w / 2., r.y + r.h / 2.));
}

#[test]
fn desktop_plugin_archive_confirmation_permissions_and_recovery() {
    use crate::layout::PluginAction::*;
    let (mut app, root) = manager("plugin-desktop-install");
    let local = root.parent().unwrap().join("本机 示例");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("plugin.json"), FORMAT).unwrap();
    let archive = local.with_extension("zip");
    fs::write(&archive, plinth_plugin::pack(&local).unwrap()).unwrap();
    manage_click(&mut app, Install);
    assert_eq!(app.overlays.alert.as_ref().unwrap().buttons.len(), 4);
    shoot(&mut app, "plugin-package-source");
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    app.on_picked(
        crate::app::Pick::PluginPackage {
            folder: false,
            target: None,
        },
        Some(archive.clone()),
    );
    let detail = &app.overlays.alert.as_ref().unwrap().detail;
    assert!(
        detail.contains("test.words") && detail.contains("1.0.0") && detail.contains("tr"),
        "{detail}"
    );
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    app.prepare_local_plugin(None, archive);
    approve(&mut app);
    assert!(!app.extensions.entries[0].enabled);
    manage_click(&mut app, Details(0));
    manage_click(&mut app, Permissions(0));
    assert!(app.overlays.alert.as_ref().unwrap().detail.contains("tr"));
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    app.toggle_extension(0);
    approve(&mut app);
    assert!(app.extensions.entries[0].enabled);
    manage_click(&mut app, Update(0));
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .message
            .contains("test.words")
    );
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    fs::write(local.join("plugin.json"), FORMAT.replace("1.0.0", "2.0.0")).unwrap();
    app.on_picked(
        crate::app::Pick::PluginPackage {
            folder: true,
            target: Some("test.words".into()),
        },
        Some(local.clone()),
    );
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .detail
            .contains("1.0.0 → 2.0.0")
    );
    approve(&mut app);
    assert!(!app.extensions.entries[0].enabled);
    assert_eq!(app.extensions.entries[0].version, "2.0.0");
    manage_click(&mut app, Restore(0));
    approve(&mut app);
    assert_eq!(app.extensions.entries[0].version, "1.0.0");
    assert!(!app.extensions.entries[0].enabled);
    manage_click(&mut app, Remove(0));
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert!(root.join("test.words").is_dir());
    manage_click(&mut app, Remove(0));
    approve(&mut app);
    assert!(app.extensions.entries.is_empty());
    manage_click(&mut app, Restore(0));
    approve(&mut app);
    assert_eq!(app.extensions.entries[0].version, "1.0.0");
    assert!(!app.extensions.entries[0].enabled);
}

#[test]
fn plugin_manager_bounds_sources_and_ignores_disabled_or_late_confirmations() {
    use crate::layout::{PluginAction, SettingsPart};
    let (mut app, root) = manager("plugin-desktop-guard");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/plugins/notebook");
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(880., 710., 2.);
    app.relayout();
    let focus = app.focus;
    app.plugin_source(None, 2);
    assert!(app.settings.open);
    shoot(&mut app, "plugin-repository");
    let dialog = app.overlays.form_dialog.as_mut().unwrap();
    dialog.name.set_text("https://user:secret@example.org/repo");
    assert!(
        !app.form_plan(app.overlays.form_dialog.as_ref().unwrap())
            .enabled
    );
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("https://example.org/repo");
    assert!(
        app.form_plan(app.overlays.form_dialog.as_ref().unwrap())
            .enabled
    );
    let cancel = app.dialog_layout().cancel;
    click(
        &mut app,
        (cancel.x + cancel.w * 0.5, cancel.y + cancel.h * 0.5),
    );
    assert!(app.overlays.form_dialog.is_none());
    assert!(app.settings.open && app.focus == focus);
    app.prepare_local_plugin(None, source.clone());
    app.config.experimental_extensions = Some(false);
    approve(&mut app);
    assert!(!root.join("example.notebook").exists());
    app.config.experimental_extensions = Some(true);
    app.prepare_local_plugin(None, source.clone());
    approve(&mut app);
    assert!(app.extensions.entries[0].enabled);
    assert_eq!(app.extensions.themes.len(), 1);
    app.prepare_local_plugin(None, source.with_file_name("git-status"));
    shoot(&mut app, "plugin-package-preview");
    approve(&mut app);
    assert_eq!(app.extensions.entries.len(), 2);
    app.clear_flash();
    shoot(&mut app, "plugin-manager");
    app.prepare_local_plugin(
        Some("example.notebook".into()),
        source.with_file_name("git-status"),
    );
    assert!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .detail
            .contains("example.notebook")
    );
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    let body = plinth_render::Rect::new(0., 0., 320., 1100.);
    let view = app.extensions_layout(body);
    assert!(
        view.parts
            .iter()
            .any(|(_, p)| *p == SettingsPart::Plugin(PluginAction::Install))
    );
    for (r, _) in &view.parts {
        assert!(r.x >= body.x && r.right() <= body.right());
    }
    app.plugin_runs.transferring = true;
    assert!(
        !app.extensions_layout(body)
            .parts
            .iter()
            .any(|(_, p)| matches!(p, SettingsPart::Plugin(_)))
    );
    app.plugin_runs.transferring = false;
    app.set_experimental_extensions(false);
    app.manage_plugin(PluginAction::Install);
    assert!(app.overlays.alert.is_none());
    assert!(app.extensions.entries.is_empty());
}

#[test]
fn install_and_switch_language_packs_from_general_settings() {
    use crate::app::{MenuCommand, MenuTarget, snapshot::click_part};
    use crate::layout::{Setting, SettingsPage, SettingsPart};
    use plinth_i18n::{Locale, LocaleChoice};
    // Locale is process-wide. Keep other snapshot tests on their own language.
    if std::env::var_os("PLINTH_ISOLATED_LANGUAGE_TEST").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "app::plugins::tests::install_and_switch_language_packs_from_general_settings",
                "--nocapture",
            ])
            .env("PLINTH_ISOLATED_LANGUAGE_TEST", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let (mut app, root) = manager("language-packs");
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(900., 710., 2.);
    app.relayout();
    app.settings_show_page(SettingsPage::General);
    let menu = |app: &mut App| {
        paint(app);
        click_part(app, SettingsPart::Action(Setting::Language));
        assert_eq!(
            app.overlays.context_menu.as_ref().map(|m| &m.target),
            Some(&MenuTarget::SettingsLanguage)
        );
    };
    for (i, (tag, title, save)) in [
        ("ja-JP", "設定", "保存"),
        ("ko-KR", "설정", "저장"),
        ("de-DE", "Einstellungen", "Sichern"),
        ("fr-FR", "Réglages", "Enregistrer"),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(app.language_available(i));
        menu(&mut app);
        if i == 0 {
            shoot(&mut app, "language-choices");
        }
        app.run_menu_command(MenuCommand::InstallLanguage(i));
        assert_eq!(
            plinth_i18n::external_locale().as_deref(),
            Some(tag),
            "{:?}",
            app.extensions.entries
        );
        assert_eq!(t!("settings-title"), title);
        assert_eq!(t!("common-save"), save);
        assert_eq!(t!("common-save-as-label"), "Save As:");
        assert!(!app.language_available(i));
        app.clear_flash();
        shoot(&mut app, &format!("language-{tag}"));
    }
    assert_eq!(app.extensions.entries.len(), 4);
    let mut reopened = blank_app(false);
    reopened.config.experimental_extensions = Some(true);
    plinth_i18n::clear_external_locale();
    reopened.sync_extensions();
    assert_eq!(plinth_i18n::external_locale().as_deref(), Some("fr-FR"));
    let index = app
        .extensions
        .localizations
        .iter()
        .position(|l| l.locale == "ko-KR")
        .unwrap();
    menu(&mut app);
    app.run_menu_command(MenuCommand::SettingsExternalLocale(index));
    assert_eq!(plinth_i18n::external_locale().as_deref(), Some("ko-KR"));
    let installed = app
        .extensions
        .entries
        .iter()
        .position(|e| e.id == "plinth.locale-ko-kr")
        .unwrap();
    app.toggle_extension(installed);
    assert!(plinth_i18n::external_locale().is_none());
    app.toggle_extension(installed);
    assert_eq!(plinth_i18n::external_locale().as_deref(), Some("ko-KR"));
    plinth_plugin::remove("plinth.locale-ko-kr", &root).unwrap();
    app.sync_extensions();
    assert!(plinth_i18n::external_locale().is_none());
    assert!(app.language_available(1));
    menu(&mut app);
    app.run_menu_command(MenuCommand::SettingsLanguage(LocaleChoice::Fixed(
        Locale::EnUs,
    )));
    assert!(app.extensions.state.active_locale.is_none());
    assert_eq!(t!("settings-title"), "Settings");
    app.settings_show_page(SettingsPage::Extensions);
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(640., 740., 2.);
    app.relayout();
    app.clear_flash();
    shoot(&mut app, "extensions-english-narrow");
    manage_click(&mut app, crate::layout::PluginAction::ToggleInstalled);
    assert!(app.extension_browser().installed_collapsed);
}

#[test]
fn catalog_filters_locally_and_restores_installed_view_on_error() {
    use crate::app::CatalogView::*;
    use crate::layout::PluginAction::*;
    let (mut app, _) = manager("extension-catalog-filters");
    let item = serde_json::json!({
        "id":"writer.ink","name":"Ink","version":"1.2.0","minPlinth":"0.1.0-beta.1",
        "repository":"writer/ink","tag":"v1","asset":"ink.zip","official":false,
        "sha256":"a".repeat(64),"categories":["writing","icons"],"permissions":[],
        "summary":{"en":"Notes","zh":"笔记"}
    });
    app.finish_catalog(Err("offline".into()));
    assert_eq!(app.extension_browser().view, Installed);
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    app.finish_catalog(plinth_plugin::catalog::parse(
        &serde_json::to_vec(&serde_json::json!({"schema":1,"extensions":[item]})).unwrap(),
    ));
    manage_click(&mut app, Browse(All));
    let count = |app: &App| {
        app.extensions_layout(plinth_render::Rect::new(0., 0., 640., 920.))
            .items
            .len()
            - 1
    };
    assert_eq!(count(&app), 1);
    app.manage_plugin(Browse(Themes));
    assert_eq!(count(&app), 0);
    app.manage_plugin(Browse(Icons));
    assert_eq!(count(&app), 1);
    manage_click(&mut app, Search);
    assert_eq!(app.focus, crate::app::Focus::ExtensionSearch);
    app.settings.extension_query.set_text("none");
    assert_eq!(count(&app), 0);
    manage_click(&mut app, ClearSearch);
    assert_eq!(app.settings.extension_query.text(), "");
    app.settings.extension_query.set_text(" WRITER ");
    assert_eq!(count(&app), 1);
    app.manage_plugin(Browse(Updates));
    assert_eq!(count(&app), 0);
    app.open_catalog_category(Writing);
    assert_eq!(count(&app), 1);
    for (rect, _) in app
        .extensions_layout(plinth_render::Rect::new(0., 0., 320., 1200.))
        .parts
    {
        assert!(rect.x >= 0. && rect.right() <= 320.);
    }
    app.set_experimental_extensions(false);
    assert!(app.extension_browser().releases.is_empty());
}

#[test]
fn catalog_keeps_installed_controls_in_place_when_switching_categories() {
    use crate::app::CatalogView::*;
    use crate::layout::{PluginAction::*, SettingsPart};
    let (mut app, root) = manager("catalog-group-layout");
    let pack = root.join("test.words");
    fs::create_dir_all(&pack).unwrap();
    fs::write(pack.join("plugin.json"), FORMAT).unwrap();
    app.sync_extensions();
    let item = serde_json::json!({
        "id":"writer.ink","name":"Ink","version":"1.2.0","minPlinth":"0.1.0-beta.1",
        "repository":"writer/ink","tag":"v1","asset":"ink.zip","official":false,
        "sha256":"a".repeat(64),"categories":["themes","writing"],"permissions":[],
        "summary":{"en":"Paper and ink","zh":"纸与墨"}
    });
    app.finish_catalog(Ok(vec![serde_json::from_value(item).unwrap()]));
    manage_click(&mut app, Browse(All));
    let layout = |app: &App| app.extensions_layout(app.settings_layout().body);
    let before = layout(&app);
    assert_eq!(before.items.len(), 3);
    assert!(
        !before
            .parts
            .iter()
            .any(|(_, p)| *p == SettingsPart::Plugin(Browse(Icons)))
    );
    manage_click(&mut app, Browse(Themes));
    let themed = layout(&app);
    assert_eq!(before.filters[0].track, themed.filters[0].track);
    assert_eq!(before.items[1].rect, themed.items[1].rect);
    let (switch, _) = themed.items[1].toggle.unwrap();
    let installed = themed.items[1].rect;
    assert_eq!(switch.y + switch.h / 2., installed.y + installed.h / 2.);
    let download = themed
        .buttons
        .iter()
        .find(|b| b.part == SettingsPart::Plugin(Download(0)))
        .unwrap();
    let listing = &themed.items[2];
    assert_eq!(
        download.rect.y + download.rect.h / 2.,
        listing.rect.y + listing.rect.h / 2.
    );
    assert_eq!(listing.lines.len(), 1);
    manage_click(&mut app, ToggleInstalled);
    assert_eq!(layout(&app).items.len(), 2);
    app.settings.extension_query.set_text("words");
    let found = layout(&app);
    assert_eq!(found.items[1].title, "Words");
    manage_click(&mut app, ClearSearch);
    assert!(app.extension_browser().installed_collapsed);
    manage_click(&mut app, ToggleInstalled);
    manage_click(&mut app, Details(0));
    for width in [320., 382., 494., 626., 860.] {
        let pane = plinth_render::Rect::new(20., 0., width, 1800.);
        let layout = app.extensions_layout(pane);
        for &(r, p) in &layout.parts {
            assert!(r.x >= pane.x && r.right() <= pane.right(), "{r:?}");
            assert_eq!(
                layout.part_at(r.x + r.w / 2., r.y + r.h / 2.),
                Some(p),
                "{width}"
            );
        }
    }
    assert_eq!(app.focus, crate::app::Focus::Settings);
    app.select_theme(true);
    manage_click(&mut app, Search);
    shoot(&mut app, "extension-groups-dark");
}

#[test]
fn find_shortcut_selects_the_local_extension_query() {
    use winit::keyboard::{KeyCode, KeyLocation, ModifiersState, PhysicalKey};
    let (mut app, _) = manager("catalog-find");
    app.settings.extension_query.set_text("themes");
    app.settings.extension_query.move_to_edge(true, false);
    app.settings.scroll = 200.;
    app.pointer.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    app.on_key_press(
        &crate::app::input::keyboard::KeyPress {
            logical_key: Key::Character("f".into()),
            physical_key: PhysicalKey::Code(KeyCode::KeyF),
            state: winit::event::ElementState::Pressed,
            location: KeyLocation::Standard,
            text: None,
            repeat: false,
        },
        "f",
        None,
    );
    assert_eq!(app.focus, crate::app::Focus::ExtensionSearch);
    assert_eq!(app.settings.extension_query.selected_text(), "themes");
    assert_eq!(app.settings.scroll, 0.);
    assert!(app.extension_browser().releases.is_empty());
}

#[test]
#[ignore = "requires access to the published GitHub catalog"]
fn published_catalog_installs_official_resources_only_after_confirmation() {
    use crate::app::CatalogView::*;
    use crate::layout::PluginAction::*;
    let (mut app, root) = manager("extension-catalog-live");
    app.settings.standalone = true;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(806., 910., 2.);
    app.relayout();
    manage_click(&mut app, Browse(All));
    assert_eq!(
        app.extension_browser().view,
        All,
        "{:?}",
        app.overlays.alert.as_ref().map(|a| &a.detail)
    );
    let ids: Vec<_> = app
        .extension_browser()
        .releases
        .iter()
        .enumerate()
        .filter(|(_, r)| r.official && !r.needs_process() && r.compatible())
        .map(|(i, r)| (i, r.id.clone()))
        .collect();
    assert!(!ids.is_empty());
    shoot(&mut app, "extension-catalog");
    for (i, id) in ids {
        app.manage_plugin(Download(i));
        assert!(!root.join(&id).exists());
        let detail = &app.overlays.alert.as_ref().unwrap().detail;
        assert!(detail.contains(&id), "{id} review failed: {detail}");
        app.alert_key(&Key::Named(NamedKey::Escape), false);
        assert!(!root.join(&id).exists());
        app.manage_plugin(Download(i));
        let alert = app
            .overlays
            .alert
            .as_ref()
            .expect("expected install confirmation");
        assert!(
            alert.detail.contains(&id),
            "{id} on retry: {}",
            alert.detail
        );
        approve(&mut app);
        assert!(root.join(&id).join("plugin.json").is_file());
        assert!(
            app.extensions
                .entries
                .iter()
                .any(|e| e.id == id && e.is_valid())
        );
    }
    app.clear_flash();
    shoot(&mut app, "extension-installed");
    app.manage_plugin(Browse(Updates));
    let layout = app.extensions_layout(app.settings_layout().body);
    assert_eq!(layout.items.len(), 1 + app.extensions.entries.len());
    assert!(
        !layout
            .buttons
            .iter()
            .any(|b| matches!(b.part, crate::layout::SettingsPart::Plugin(Download(_))))
    );
}

#[test]
fn expanded_extension_options_commit_only_after_approval_without_executing() {
    use crate::layout::PluginAction::{Details, Options};
    let src = r#"{
      "id":"test.words","name":"Words","version":"1.0.0","winc":">=0.3.0",
      "permissions":[{"kind":"process","command":"tr"}],
      "contributes":{
        "commands":[{"id":"upper","title":"Upper","command":"tr","args":["a-z","A-Z"],"in":"background","shell":false}],
        "settings":[{"key":"enabled","title":"Enabled","type":"boolean","default":false}]
      }
    }"#;
    let (mut app, _) = setup("catalog-options", src);
    app.open_settings_page(Some(crate::layout::SettingsPage::Extensions));
    app.settings.motion = None;
    app.settings.standalone = true;
    assert!(app.extension_browser().expanded.is_empty());
    manage_click(&mut app, Options(0));
    press_first_action(&mut app);
    app.alert_key(&Key::Named(NamedKey::Escape), false);
    assert!(!app.extensions.state.config.contains_key("test.words"));
    manage_click(&mut app, Details(0));
    manage_click(&mut app, Options(0));
    press_first_action(&mut app);
    approve(&mut app);
    let state = commands::read_state(&extensions_state_path().unwrap()).unwrap();
    assert_eq!(state.config["test.words"]["enabled"], true);
    assert!(app.settings.open && app.plugin_runs.task.is_none());
    assert!(app.plugin_context(&app.extensions.commands[0]).is_none());
    manage_click(&mut app, Details(0));
    assert!(app.extension_browser().expanded.is_empty());
}

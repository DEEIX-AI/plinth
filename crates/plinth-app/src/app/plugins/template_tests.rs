//! End-to-end checks using the same folder that authors can pack and install.
use super::store_tests::{approve, manager};
use crate::app::{App, Focus, PaletteCommand, snapshot::shoot};
use crate::keymap::Action;
use plinth_backend::fs;
use plinth_core::Lines;
use plinth_i18n::{Locale, LocaleChoice};
use std::path::{Path, PathBuf};
use winit::event::Ime;

fn sample() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/writer.interview")
}

fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

#[test]
fn interview_zip_is_reviewed_and_inserted_via_palette_then_disabled() {
    if !super::language_tests::isolated() {
        return;
    }
    let (mut app, root) = manager("interview-zip");
    app.config.language = Some(LocaleChoice::Fixed(Locale::ZhCn));
    plinth_i18n::set_locale(Locale::ZhCn);
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("interview.zip");
    fs::write(&archive, plinth_plugin::pack(&sample()).unwrap()).unwrap();
    app.prepare_local_plugin(None, archive);
    assert!(!root.join("writer.interview").exists());
    let review = &app.overlays.alert.as_ref().unwrap().detail;
    assert!(
        review.contains("插入采访记录") && review.contains("插入追问"),
        "{review}"
    );
    assert!(review.contains("采访写作包") && review.contains("右侧栏"));
    shoot(&mut app, "interview-install");
    approve(&mut app);
    assert_eq!(app.plugin_templates().len(), 2);
    app.close_settings();
    app.clear_flash();
    app.dismiss_notice();
    let path = folder.path().join("访谈笔记.md");
    let original = "# 城市与记忆\n\n";
    fs::write(&path, original).unwrap();
    app.open_path(&path);
    let end = app.editor.active().unwrap().text().end_pos();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end);
    app.open_palette();
    app.on_ime(Ime::Preedit("cai".into(), Some((3, 3))));
    app.on_ime(Ime::Preedit(String::new(), None));
    assert_eq!(app.overlays.picker.input.text(), ">");
    app.on_ime(Ime::Preedit("caifang".into(), Some((7, 7))));
    app.on_ime(Ime::Commit("采访".into()));
    assert_eq!(app.overlays.picker.input.text(), ">采访");
    assert_eq!(text(&app), original);
    shoot(&mut app, "interview-palette");
    assert!(
        matches!(app.palette_command(0), Some(PaletteCommand::Template(t)) if t.id == "record")
    );
    app.palette_accept();
    assert_eq!(app.focus, Focus::Editor);
    let inserted = text(&app);
    assert!(
        inserted.starts_with("# 城市与记忆\n\n## 采访记录 · "),
        "{inserted:?}"
    );
    assert!(!inserted.contains("{{"));
    let pos = inserted.find("问题　").unwrap() + "问题　".len();
    assert_eq!(
        app.editor.active().unwrap().selection.head,
        inserted[..pos].chars().count()
    );
    shoot(&mut app, "interview-inserted");
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), original);
    assert!(app.run_action(Action::Redo));
    assert_eq!(text(&app), inserted);

    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(540., 480., 2.);
    app.relayout();
    app.open_palette();
    app.on_ime(Ime::Commit("追问".into()));
    shoot(&mut app, "interview-palette-narrow");
    assert!(
        matches!(app.palette_command(0), Some(PaletteCommand::Template(t)) if t.id == "followup")
    );
    app.close_picker();
    app.config.language = Some(LocaleChoice::Fixed(Locale::EnUs));
    plinth_i18n::set_locale(Locale::EnUs);
    app.sync_extensions();
    app.select_theme(true);
    app.open_palette();
    app.on_ime(Ime::Commit("follow-up".into()));
    shoot(&mut app, "interview-palette-dark");
    assert!(
        matches!(app.palette_command(0), Some(PaletteCommand::Template(t))
        if t.id == "followup" && t.title == "Insert follow-up question")
    );
    app.toggle_extension(0);
    assert!(app.plugin_templates().is_empty());
    app.picker_accept();
    assert_eq!(text(&app), inserted);
    assert!(!folder.path().join("templates").exists());
}

#[test]
fn template_invocation_rechecks_the_package_and_other_windows_before_editing() {
    let (mut app, root) = manager("interview-race");
    app.apply_plugin_change(plinth_plugin::Change::stage(&root, &sample(), None).unwrap());
    app.close_settings();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("draft.md");
    fs::write(&path, "original").unwrap();
    app.open_path(&path);
    assert!(app.can_insert_plugin_template());
    let command = app.plugin_templates()[0].clone();
    let state_path = plinth_config::files::extensions_state_path().unwrap();
    let state = plinth_plugin::state::read_state(&state_path).unwrap();
    let mut disabled = state.clone();
    disabled.set_enabled(&command.plugin_id, false);
    assert!(plinth_plugin::state::save_state(&state_path, &state, &disabled).unwrap());
    app.run_plugin_template(&command);
    assert_eq!(text(&app), "original");
    assert!(plinth_plugin::state::save_state(&state_path, &disabled, &state).unwrap());
    let manifest = root.join(&command.plugin_id).join("plugin.json");
    let original = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, original.replace("record.md", "followup.md")).unwrap();
    app.run_plugin_template(&command);
    assert_eq!(text(&app), "original");
    fs::write(&manifest, original).unwrap();
    let body = root.join(&command.plugin_id).join("templates/record.md");
    fs::write(&body, "按需读取").unwrap();
    app.run_plugin_template(&command);
    assert!(text(&app).contains("按需读取"));
    app.set_experimental_extensions(false);
    assert!(app.plugin_templates().is_empty());
    let saved = text(&app);
    app.run_plugin_template(&command);
    assert_eq!(text(&app), saved);
}

mod panels;

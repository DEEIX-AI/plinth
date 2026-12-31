//! Exercise the actual package install and event dispatcher in a controlled order.
use super::{App, UserEvent};
use crate::app::snapshot::blank_app;
use plinth_config::files::{extensions_dir, extensions_state_path};
use plinth_i18n::{Locale, LocaleChoice, t};

const JA_ID: &str = "plinth.locale-ja-jp";
const EN: LocaleChoice = LocaleChoice::Fixed(Locale::EnUs);
const ZH: LocaleChoice = LocaleChoice::Fixed(Locale::ZhCn);

pub(super) const FIXTURES: &[(&str, &str, &str, &str)] = &[
    (
        "ja-JP",
        "plinth.locale-ja-jp",
        "日本語",
        "settings-title = 設定\ncommon-save = 保存\ncommon-save-as-label = 別名で保存：\nworkspace-find-count = { $count } 件一致{ $more }\ncommon-cancel = キャンセル\nplugin-install = インストール\ncmd-show-commands = すべてのコマンドを表示\ncommon-trash-moved-items = { $count } 項目を移動しました\n",
    ),
    (
        "ko-KR",
        "plinth.locale-ko-kr",
        "한국어",
        "settings-title = 설정\ncommon-save = 저장\ncommon-save-as-label = 다른 이름으로 저장:\nworkspace-find-count = { $count }개 일치{ $more }\ncommon-cancel = 취소\nplugin-install = 설치\ncmd-show-commands = 모든 명령 보기\ncommon-trash-moved-items = { $count }개 항목을 이동했습니다\n",
    ),
    (
        "fr-FR",
        "plinth.locale-fr-fr",
        "Français",
        "settings-title = Réglages\ncommon-save = Enregistrer\ncommon-save-as-label = Enregistrer sous\u{202f}:\nworkspace-find-count = { $count } occurrences{ $more }\ncommon-cancel = Annuler\nplugin-install = Installer\ncmd-show-commands = Afficher toutes les commandes\ncommon-trash-moved-items = { $count } éléments déplacés\n",
    ),
];

pub(super) fn fixture_manifest(id: &str, tag: &str, name: &str) -> String {
    format!(
        r#"{{"id":"{id}","name":"{name}","version":"1.0.0","winc":">=0.3.0","contributes":{{"localizations":[{{"locale":"{tag}","name":"{name}","dir":"ui"}}]}}}}"#
    )
}

pub(super) fn install_fixture(app: &mut App, index: usize) {
    if app.plugin_transfer_active() {
        return;
    }
    let Some(root) = app.extensions.effective_dir() else {
        return;
    };
    let (tag, id, name, messages) = FIXTURES[index];
    let manifest = fixture_manifest(id, tag, name);
    let install = app.begin_catalog_language_install();
    app.plugin_worker(move || {
        let result = plinth_plugin::install_language(&root, id, tag, &manifest, messages)
            .map(|copy| (install, copy));
        crate::app::SettingsEvent::LanguageInstalled(result).into()
    });
}

// Locale is process-wide. Run just this test in a child with isolated storage.
pub(super) fn isolated() -> bool {
    if std::env::var_os("PLINTH_ISOLATED_LANGUAGE_TEST").is_some() {
        return true;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--nocapture",
        ])
        .env("PLINTH_ISOLATED_LANGUAGE_TEST", "1")
        .status()
        .unwrap();
    assert!(status.success());
    false
}

fn run(test: impl FnOnce(&mut App)) {
    if !isolated() {
        return;
    }
    let mut app = blank_app(false);
    app.store.config_path = plinth_config::config_path();
    app.set_experimental_extensions(true);
    app.set_settings_language(EN);
    assert_eq!(t!("settings-title"), "Settings");
    test(&mut app);
    assert!(!app.plugin_transfer_active());
}

fn pending(app: &mut App, index: usize) -> UserEvent {
    let (tx, rx) = std::sync::mpsc::channel();
    app.plugin_runs.defer_completion = Some(tx);
    install_fixture(app, index);
    assert!(app.plugin_transfer_active());
    rx.try_recv().unwrap()
}

fn another_window(app: &App) -> App {
    let mut other = blank_app(false);
    other.link.shared = app.link.shared.clone();
    other.adopt_config(app.config.clone());
    other
}

fn saved_state() -> plinth_ext::ExtensionsState {
    plinth_plugin::state::read_state(&extensions_state_path().unwrap()).unwrap()
}

fn check_japanese_install(app: &App, choice: LocaleChoice, active: Option<&str>, title: &str) {
    assert_eq!(t!("settings-title"), title);
    assert_eq!(app.extensions.state.active_locale.as_deref(), active);
    assert!(
        extensions_dir()
            .unwrap()
            .join(JA_ID)
            .join("ui/main.ftl")
            .is_file()
    );
    assert!(
        app.extensions
            .localizations
            .iter()
            .any(|l| l.locale == "ja-JP")
    );
    let state = saved_state();
    assert_eq!(state.enabled.get(JA_ID), Some(&true));
    assert_eq!(state.active_locale.as_deref(), active);
    let (config, errors) = plinth_config::Config::load();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(config.language, Some(choice));
    plinth_i18n::clear_external_locale();
    let mut reopened = blank_app(false);
    reopened.adopt_config(config);
    assert_eq!(t!("settings-title"), title);
}

#[test]
fn external_language_in_settings_refreshes_live_markdown_in_another_window() {
    use crate::app::snapshot::settle_markdown;

    run(|editor| {
        editor.set_settings_language(ZH);
        let mut settings = another_window(editor);
        settings.settings.standalone = true;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.md");
        std::fs::write(&path, "直骨令。Markdown").unwrap();
        editor.open_path(&path);
        editor.set_preview_mode(plinth_editor::PreviewMode::Preview);
        editor.start_live_editing();
        settle_markdown(editor, 4);
        let point = editor.markdown_point().unwrap();
        let initial = editor.font_rev;
        assert!(editor.theme.active.fonts.assets.is_empty());

        // Each window receives its own delayed file notification after settings has
        // already published the new process-wide locale.
        let refresh = |editor: &mut App| {
            editor.handle_event(super::PluginEvent::FilesChanged.into());
            settle_markdown(editor, 4);
            let laid = editor.preview.markdown.session.layout.as_ref().unwrap();
            assert_eq!(laid.key.fonts, editor.font_rev);
            assert_eq!(editor.markdown_point(), Some(point));
            assert!(
                laid.caret_point(editor.live_caret_source().unwrap())
                    .is_some()
            );
            laid.key.fonts
        };
        install_fixture(&mut settings, 0);
        assert_eq!(plinth_i18n::external_locale().as_deref(), Some("ja-JP"));
        assert_eq!(refresh(editor), initial + 1);
        assert_eq!(refresh(editor), initial + 1);

        let local = settings.font_rev;
        settings.set_settings_language(ZH);
        assert_eq!(settings.font_rev, local + 1);
        assert_eq!(refresh(editor), initial + 2);
        settings.set_external_locale(0);
        assert_eq!(refresh(editor), initial + 3);
        settings.toggle_extension(0);
        assert!(plinth_i18n::external_locale().is_none());
        assert_eq!(refresh(editor), initial + 4);
        assert_eq!(refresh(editor), initial + 4);
    });
}

#[test]
fn reopening_with_an_older_pack_preserves_the_saved_language() {
    run(|app| {
        install_fixture(app, 0);
        let file = extensions_dir().unwrap().join(JA_ID).join("ui/main.ftl");
        std::fs::write(
            file,
            "settings-title = 設定\nsettings-theme-removed = テーマを削除しました\n",
        )
        .unwrap();
        check_japanese_install(app, EN, Some("plinth.locale-ja-jp:ja-JP"), "設定");
        assert_eq!(
            t!("settings-theme-removed", id = "Paper"),
            plinth_i18n::trusted!("settings-theme-removed", id = "Paper")
        );
    });
}

#[test]
fn language_update_cannot_undo_a_disable_in_another_window() {
    run(|app| {
        install_fixture(app, 0);
        let (tag, id, name, messages) = FIXTURES[0];
        let root = app.extensions.effective_dir().unwrap();
        let incoming = tempfile::tempdir().unwrap();
        let source = incoming.path();
        std::fs::create_dir(source.join("ui")).unwrap();
        std::fs::write(
            source.join("plugin.json"),
            fixture_manifest(id, tag, name).replace("1.0.0", "1.0.1"),
        )
        .unwrap();
        std::fs::write(source.join("ui/main.ftl"), messages).unwrap();
        let choice = app.begin_catalog_language_install();
        let change = plinth_plugin::Change::stage(&root, source, Some(id)).unwrap();
        let receipt = change.installation().unwrap();
        assert!(receipt.is_update());
        let mut other = another_window(app);
        other.sync_extensions();
        assert!(other.extensions.entries[0].enabled);
        other.toggle_extension(0);
        let disabled = saved_state();
        assert!(!disabled.is_enabled(id));
        change.apply().unwrap();
        app.finish_language_install(Ok((choice, receipt)));
        assert_eq!(saved_state(), disabled);
        assert_eq!(app.extensions.entries[0].version, "1.0.1");
        assert!(app.extensions.localizations.is_empty());
    });
}

#[test]
fn later_disable_in_another_window_wins_over_language_completion() {
    run(|app| {
        let done = pending(app, 0);
        let mut other = another_window(app);
        other.sync_extensions();
        other.toggle_extension(0);
        other.toggle_extension(0);
        let before = saved_state();
        assert_eq!(before.enabled.get(FIXTURES[0].1), Some(&false));
        app.handle_event(done);
        assert_eq!(saved_state(), before);
        assert_eq!(t!("settings-title"), "Settings");
    });
}

#[test]
fn removed_language_does_not_get_a_saved_preference() {
    run(|app| {
        let done = pending(app, 0);
        let root = app.extensions.effective_dir().unwrap();
        plinth_plugin::remove(FIXTURES[0].1, &root).unwrap();
        let before = saved_state();
        app.handle_event(done);
        assert_eq!(saved_state(), before);
        assert!(app.extensions.entries.is_empty());
    });
}

#[test]
fn install_still_activates_after_an_unrelated_refresh() {
    run(|app| {
        let done = pending(app, 0);
        install_fixture(app, 1); // Busy transfers reject a second request.
        app.sync_extensions();
        app.handle_event(done);
        check_japanese_install(app, EN, Some("plinth.locale-ja-jp:ja-JP"), "設定");
    });
}

#[test]
fn later_builtin_choice_survives_install_and_reopen() {
    run(|app| {
        let done = pending(app, 0);
        app.set_settings_language(ZH);
        assert_eq!(t!("settings-title"), "设置");
        app.handle_event(done);
        check_japanese_install(app, ZH, None, "设置");
    });
}

#[test]
fn reselecting_the_current_language_cancels_auto_activation() {
    run(|app| {
        let done = pending(app, 0);
        app.set_settings_language(EN);
        app.handle_event(done);
        check_japanese_install(app, EN, None, "Settings");
    });
}

#[test]
fn switching_away_and_back_cancels_auto_activation() {
    run(|app| {
        let done = pending(app, 0);
        app.set_settings_language(ZH);
        app.set_settings_language(EN);
        app.handle_event(done);
        check_japanese_install(app, EN, None, "Settings");
    });
}

#[test]
fn later_installed_language_choice_survives_install_and_reopen() {
    run(|app| {
        install_fixture(app, 1);
        app.set_settings_language(EN);
        let done = pending(app, 0);
        app.set_external_locale(0);
        assert_eq!(t!("settings-title"), "설정");
        app.handle_event(done);
        check_japanese_install(app, EN, Some("plinth.locale-ko-kr:ko-KR"), "설정");
    });
}

#[test]
fn newer_install_in_another_window_wins_even_if_it_finishes_first() {
    run(|app| {
        let mut other = another_window(app);
        let done = pending(app, 0);
        install_fixture(&mut other, 1);
        assert_eq!(t!("settings-title"), "설정");
        app.handle_event(done);
        check_japanese_install(app, EN, Some("plinth.locale-ko-kr:ko-KR"), "설정");
    });
}

#[test]
fn earlier_install_cannot_interrupt_a_pending_choice_in_another_window() {
    run(|app| {
        let mut other = another_window(app);
        let first = pending(app, 0);
        let newer = pending(&mut other, 1);
        app.handle_event(first);
        assert_eq!(t!("settings-title"), "Settings");
        assert!(saved_state().active_locale.is_none());
        other.handle_event(newer);
        assert!(!other.plugin_transfer_active());
        check_japanese_install(&other, EN, Some("plinth.locale-ko-kr:ko-KR"), "설정");
    });
}

#[test]
fn install_after_another_window_switched_does_not_require_a_watcher_refresh() {
    run(|app| {
        let mut other = another_window(app);
        install_fixture(&mut other, 1);
        assert_eq!(t!("settings-title"), "설정");
        let done = pending(app, 0);
        app.handle_event(done);
        check_japanese_install(app, EN, Some("plinth.locale-ja-jp:ja-JP"), "設定");
    });
}

#[test]
fn externally_changed_preferences_survive_completion_before_the_watcher_runs() {
    run(|app| {
        install_fixture(app, 1);
        app.set_settings_language(EN);
        let done = pending(app, 0);
        let before = saved_state();
        let mut after = before.clone();
        after.active_locale = Some("plinth.locale-ko-kr:ko-KR".into());
        assert!(
            plinth_plugin::state::save_state(&extensions_state_path().unwrap(), &before, &after)
                .unwrap()
        );
        app.handle_event(done);
        check_japanese_install(app, EN, after.active_locale.as_deref(), "설정");
    });
}

#[test]
fn reloading_the_builtin_language_cancels_auto_activation() {
    run(|app| {
        let done = pending(app, 0);
        let mut updated = app.config.clone();
        updated.language = Some(ZH);
        updated
            .save_to(app.store.config_path.as_ref().unwrap(), &app.config)
            .unwrap();
        app.reload_external_config();
        app.handle_event(done);
        check_japanese_install(app, ZH, None, "设置");
    });
}

#[test]
fn choosing_auto_keeps_the_language_unpinned() {
    run(|app| {
        let done = pending(app, 0);
        app.set_settings_language(LocaleChoice::Auto);
        app.handle_event(done);
        assert!(saved_state().active_locale.is_none());
        assert_eq!(
            plinth_config::Config::load().0.language.unwrap_or_default(),
            LocaleChoice::Auto
        );
        let expected = Locale::system_pack(&["ja-JP"]).map(|_| "ja-JP");
        assert_eq!(plinth_i18n::external_locale().as_deref(), expected);
    });
}

#[test]
fn re_enabling_extensions_does_not_restore_a_pending_switch() {
    run(|app| {
        let done = pending(app, 0);
        app.set_experimental_extensions(false);
        app.set_experimental_extensions(true);
        app.handle_event(done);
        check_japanese_install(app, EN, None, "Settings");
    });
}

#[test]
fn disabled_extensions_leave_the_installed_pack_inactive() {
    run(|app| {
        let done = pending(app, 0);
        app.set_experimental_extensions(false);
        app.handle_event(done);
        assert!(extensions_dir().unwrap().join(JA_ID).is_dir());
        assert!(app.extensions.localizations.is_empty());
        let state = saved_state();
        assert!(!state.enabled.contains_key(JA_ID));
        assert!(state.active_locale.is_none());
        assert_eq!(t!("settings-title"), "Settings");
    });
}

#[test]
fn failed_install_reports_the_error_and_preserves_the_new_choice() {
    run(|app| {
        // Simulate a destination created after the menu was populated.
        std::fs::create_dir_all(extensions_dir().unwrap().join(JA_ID)).unwrap();
        let done = pending(app, 0);
        app.set_settings_language(ZH);
        app.handle_event(done);
        assert!(app.overlays.alert.is_some());
        assert!(saved_state().active_locale.is_none());
        assert_eq!(t!("settings-title"), "设置");
    });
}

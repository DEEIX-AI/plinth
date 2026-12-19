//! Exercise the actual package install and event dispatcher in a controlled order.
use super::{App, UserEvent};
use crate::app::snapshot::blank_app;
use plinth_config::files::{extensions_dir, extensions_state_path};
use plinth_i18n::{Locale, LocaleChoice, t};

const JA_ID: &str = "plinth.locale-ja-jp";
const EN: LocaleChoice = LocaleChoice::Fixed(Locale::EnUs);
const ZH: LocaleChoice = LocaleChoice::Fixed(Locale::ZhCn);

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
    app.install_language(index);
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
    plinth_plugin::commands::read_state(&extensions_state_path().unwrap()).unwrap()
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
fn install_still_activates_after_an_unrelated_refresh() {
    run(|app| {
        let done = pending(app, 0);
        app.install_language(1); // Busy transfers reject a second request.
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
        app.install_language(1);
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
        other.install_language(1);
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
        other.install_language(1);
        assert_eq!(t!("settings-title"), "설정");
        let done = pending(app, 0);
        app.handle_event(done);
        check_japanese_install(app, EN, Some("plinth.locale-ja-jp:ja-JP"), "設定");
    });
}

#[test]
fn externally_changed_preferences_survive_completion_before_the_watcher_runs() {
    run(|app| {
        app.install_language(1);
        app.set_settings_language(EN);
        let done = pending(app, 0);
        let before = saved_state();
        let mut after = before.clone();
        after.active_locale = Some("plinth.locale-ko-kr:ko-KR".into());
        assert!(
            plinth_plugin::commands::save_state(&extensions_state_path().unwrap(), &before, &after)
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

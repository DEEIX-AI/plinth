use super::*;
use crate::plinth::UpdateState;

fn update_app() -> App {
    let app = App::new(
        plinth_editor::Editor::default(),
        None,
        crate::bench::Bench::off(),
        plinth_config::Config::default(),
    );
    *app.link.shared.update.borrow_mut() = Some("0.1.0".into());
    app
}

#[test]
fn update_progress_is_not_permission_to_restart() {
    let app = update_app();
    let set = |state| *app.link.shared.update_state.borrow_mut() = state;
    set(UpdateState::Downloading("0.1.0".into(), 100));
    let (progress, _) = update_status(&app);
    assert!(progress.contains("100%"));
    assert_eq!(update_tooltip(&app), Some(progress));
    assert_eq!(update_button(&app).unwrap().label, "100%");
    assert_eq!(app.settings_update_action(), None);
    assert!(!app.can_check_updates());

    set(UpdateState::Verifying("0.1.0".into()));
    let verifying = t!("settings-updates-verifying", version = "0.1.0");
    assert_eq!(update_status(&app).0, verifying);
    assert_eq!(update_tooltip(&app), Some(verifying));
    assert_eq!(
        update_button(&app).unwrap().label,
        t!("workspace-status-update-verifying")
    );
    assert_eq!(app.settings_update_action(), None);
    assert!(!app.can_check_updates());

    set(UpdateState::Ready("0.1.0".into()));
    let (ready, _) = update_status(&app);
    assert_eq!(ready, t!("settings-updates-ready", version = "0.1.0"));
    let tip = update_tooltip(&app).unwrap();
    assert_eq!(tip, t!("workspace-update-restart-tip", version = "0.1.0"));
    let restart = t!("workspace-status-update-restart");
    assert_eq!(
        update_button(&app).unwrap().label,
        t!("workspace-status-update")
    );
    assert_eq!(app.settings_update_action(), Some(restart));
    assert!(!app.can_check_updates());
    app.link.shared.restart_after_update.set(true);
    assert_eq!(app.settings_update_action(), None);
    assert!(!app.window_update().unwrap().enabled());
    assert_eq!(
        update_tooltip(&app).unwrap(),
        t!("workspace-update-restarting")
    );
    app.link.shared.restart_after_update.set(false);
    set(UpdateState::Ready("0.1.1".into()));
    assert!(app.window_update().is_none());
    assert!(update_tooltip(&app).is_none());
}

#[test]
fn update_package_failures_explain_what_failed_and_offer_retry() {
    use crate::plinth::PackageError;
    use crate::web::Failure;
    let app = update_app();
    for (error, expected) in [
        (
            PackageError::Signature,
            t!("settings-updates-package-signature").to_owned(),
        ),
        (
            PackageError::Size,
            t!("settings-updates-package-size").to_owned(),
        ),
        (
            PackageError::Installation,
            t!("settings-updates-package-installation").to_owned(),
        ),
        (
            PackageError::Storage,
            t!("settings-updates-package-storage").to_owned(),
        ),
        (
            PackageError::Download(Some(Failure::Timeout)),
            t!(
                "settings-updates-download-because",
                reason = t!("net-timeout")
            ),
        ),
        (
            PackageError::Download(
                Failure::Other("https://private.invalid/?token=test".into()).public_reason(),
            ),
            t!("settings-updates-download-failed").to_owned(),
        ),
    ] {
        *app.link.shared.update_state.borrow_mut() = UpdateState::PrepareFailed(error);
        assert_eq!(update_status(&app).0, expected);
        assert_eq!(update_tooltip(&app), Some(expected));
        let retry = t!("workspace-status-update-retry");
        assert_eq!(update_button(&app).unwrap().label, retry);
        #[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
        assert_eq!(app.settings_update_action(), Some(retry));
    }
}

//! S4 同步引擎、防双重同步与编辑器三方自动合并端到端测试。

use std::path::{Path, PathBuf};

use plinth_config::SyncConflictPolicy;
use plinth_editor::{Changes, Command};
use web_time::{Duration, SystemTime};

use super::*;
#[cfg(feature = "experimental-modules")]
use crate::app::NoticeKind;
#[cfg(feature = "experimental-modules")]
use crate::app::sync::validate_sync_binding;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-s4-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    plinth_config::files::canonicalize(&dir).unwrap_or(dir)
}

fn touch_later(path: &Path) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(2))
        .unwrap();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn workspace_sync_entries_require_an_experimental_build() {
    use crate::keymap::Action;
    use crate::layout::{DesktopSetting, Setting};

    let enabled = cfg!(feature = "experimental-modules");
    // 旧快捷键使用命令 ID，还原动作时也必须遵守构建边界。
    assert_eq!(Action::from_id("syncWorkspace").is_some(), enabled);
    let app = blank_app(false);
    for setting in [
        Setting::Desktop(DesktopSetting::SyncNow),
        Setting::Desktop(DesktopSetting::SyncProfilesFile),
        Setting::SyncProfileForm,
        Setting::SyncFormSave,
        Setting::SyncFormRemove,
    ] {
        assert_eq!(
            app.settings_button_spec(setting).is_some(),
            enabled,
            "{setting:?}"
        );
    }
    // 常用目录、系统云盘与本地文件冲突处理独立于远端同步。
    assert!(
        app.settings_button_spec(Setting::Desktop(DesktopSetting::SyncAddFolder))
            .is_some()
    );
    assert!(
        app.settings_copy_text(Setting::SyncStatusOverview)
            .is_some()
    );
}

#[cfg(feature = "experimental-modules")]
#[test]
fn double_sync_guard_blocks_system_cloud_folders() {
    let dir = temp_dir("guard");
    let onedrive = dir.join("OneDrive/Notes");
    std::fs::create_dir_all(&onedrive).unwrap();
    let err = validate_sync_binding(&onedrive).expect_err("OneDrive must be rejected");
    assert!(
        err.contains("OneDrive"),
        "error should name system provider: {err}"
    );

    #[cfg(target_os = "macos")]
    {
        let icloud =
            PathBuf::from("/Users/test/Library/Mobile Documents/com~apple~CloudDocs/Notes");
        let err = validate_sync_binding(&icloud).expect_err("iCloud Drive must be rejected");
        assert!(err.contains("iCloud"), "unexpected iCloud message: {err}");
    }

    let local = dir.join("LocalNotes");
    std::fs::create_dir_all(&local).unwrap();
    validate_sync_binding(&local).expect("plain local folder must be allowed");

    let mut app = app_with(&onedrive, false);
    app.sync_active_workspace();
    assert_eq!(app.notice.kind, NoticeKind::Warning);
    let notice = app.notice.text.as_deref().unwrap_or("");
    assert!(notice.contains("OneDrive"), "unexpected notice: {notice}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editor_three_way_auto_merge_disjoint_edits_and_supports_undo() {
    let dir = temp_dir("automerge");
    let note = dir.join("note.md");
    std::fs::write(&note, "line 1\nline 2\nline 3\nline 4\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_path(&note);
    let doc_idx = app.editor.active.unwrap();
    // 默认策略就是 AutoMerge。
    assert_eq!(
        app.config.sync_conflict_policy.unwrap_or_default(),
        SyncConflictPolicy::AutoMerge
    );

    // 本地修改第 1 行；外部修改第 4 行（互不重叠）。
    app.run(Command::Insert("local ".into()));
    assert_eq!(
        app.editor.documents[doc_idx]
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "local line 1\nline 2\nline 3\nline 4\n"
    );

    std::fs::write(&note, "line 1\nline 2\nline 3\ndisk line 4\n").unwrap();
    touch_later(&note);
    app.apply_changes(Changes {
        paths: vec![note.clone()],
        rescan: false,
    });

    assert!(
        app.active_conflict().is_none(),
        "disjoint edits should auto-merge without prompting conflict"
    );
    assert_eq!(
        app.editor.documents[doc_idx]
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "local line 1\nline 2\nline 3\ndisk line 4\n"
    );

    // 单步 Undo 可完整回到三方合并前的本地状态。
    app.run(Command::Undo);
    assert_eq!(
        app.editor.documents[doc_idx]
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "local line 1\nline 2\nline 3\nline 4\n"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn editor_overlapping_edits_and_always_ask_keep_conflict_card() {
    let dir = temp_dir("conflict");
    let overlap = dir.join("overlap.md");
    std::fs::write(&overlap, "alpha\nbeta\n").unwrap();

    let mut app = app_with(&dir, false);
    app.open_path(&overlap);
    let idx = app.editor.active.unwrap();
    app.run(Command::Insert("mine ".into()));
    std::fs::write(&overlap, "theirs\nbeta\n").unwrap();
    touch_later(&overlap);
    app.apply_changes(Changes {
        paths: vec![overlap.clone()],
        rescan: false,
    });

    assert_eq!(app.active_conflict().as_deref(), Some("overlap.md"));
    assert_eq!(
        app.editor.documents[idx].text().rope().unwrap().to_string(),
        "mine alpha\nbeta\n"
    );

    // 切到 AlwaysAsk 后，即使是不重叠改行也保留冲突卡片。
    let disjoint = dir.join("disjoint.md");
    std::fs::write(&disjoint, "top\nmid\nbot\n").unwrap();
    app.config.sync_conflict_policy = Some(SyncConflictPolicy::AlwaysAsk);
    app.open_path(&disjoint);
    let didx = app.editor.active.unwrap();
    app.run(Command::Insert("local ".into()));
    std::fs::write(&disjoint, "top\nmid\ndisk bot\n").unwrap();
    touch_later(&disjoint);
    app.apply_changes(Changes {
        paths: vec![disjoint.clone()],
        rescan: false,
    });

    assert_eq!(app.active_conflict().as_deref(), Some("disjoint.md"));
    assert_eq!(
        app.editor.documents[didx]
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "local top\nmid\nbot\n"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inflight_sync_import_and_delete_guards_skip_duplicate_triggers() {
    use crate::app::import::ImportFormat;

    let dir = temp_dir("inflight-guards");
    let target = dir.join("keep.md");
    std::fs::write(&target, "# Keep\n").unwrap();
    let mut app = app_with(&dir, false);

    #[cfg(feature = "experimental-modules")]
    {
        app.tasks.syncing = true;
        app.sync_active_workspace();
        assert_eq!(
            app.status.message.as_deref(),
            Some(plinth_i18n::t!("sync-in-progress"))
        );
    }

    app.tasks.import_cancel = Some(Default::default());
    app.finish_import(ImportFormat::Auto, dir.clone());
    assert_eq!(
        app.status.message.as_deref(),
        Some(plinth_i18n::t!("import-in-progress"))
    );

    app.tasks.deleting = true;
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.ask_delete_all(vec![root.join(target.file_name().unwrap())], true);
    assert!(app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
        false
    ));
    assert!(target.exists());
    assert_eq!(
        app.status.message.as_deref(),
        Some(plinth_i18n::t!("common-trash-in-progress"))
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "experimental-modules")]
#[test]
fn io_policy_private_state_is_refused_before_binding_even_before_first_copy() {
    let state = plinth_config::files::state_dir().unwrap();
    for name in [
        "file-recovery",
        "sync-recovery",
        "sync-state",
        "backups",
        "discarded-drafts",
        "local-history",
    ] {
        let root = state.join(name);
        assert!(validate_sync_binding(&root).is_err(), "accepted {name}");
        assert!(validate_sync_binding(&root.join("sub")).is_err());
    }
    assert!(validate_sync_binding(&state).is_err());
    assert!(validate_sync_binding(&temp_dir("ordinary").join("file-recovery")).is_ok());
}

//! [`WorkspaceLayout`] 与 [`WorkspaceLock`] 的单元测试。

use std::path::{Path, PathBuf};

use super::*;

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-ws-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn normalize_relative_accepts_clean_paths_and_blocks_escapes() {
    let dir = temp_dir("paths");
    std::fs::create_dir_all(dir.join("notes")).unwrap();
    let layout = WorkspaceLayout::new(&dir);

    assert_eq!(
        layout
            .normalize_relative(Path::new("notes/draft.md"))
            .as_deref(),
        Some("notes/draft.md")
    );
    assert_eq!(
        layout
            .normalize_relative(Path::new("./notes/./draft.md"))
            .as_deref(),
        Some("notes/draft.md")
    );
    #[cfg(windows)]
    assert_eq!(
        layout
            .normalize_relative(Path::new(r"notes\sub\a.md"))
            .as_deref(),
        Some("notes/sub/a.md")
    );
    #[cfg(not(windows))]
    assert_eq!(
        layout
            .normalize_relative(Path::new(r"notes\sub\a.md"))
            .as_deref(),
        Some(r"notes\sub\a.md")
    );

    // 工作区内的绝对路径（即使文件尚未创建）也能正确归一化。
    let inside_new = dir.join("notes/new-note.md");
    assert_eq!(
        layout.normalize_relative(&inside_new).as_deref(),
        Some("notes/new-note.md")
    );

    // 越界、空路径、指向 `.plinth/` 内部都应拒绝。
    for bad in [
        Path::new(""),
        Path::new("."),
        Path::new("../outside.md"),
        Path::new("notes/../../outside.md"),
        Path::new(".plinth/config.json"),
        Path::new(".plinth/attribution/abc.json"),
    ] {
        assert_eq!(layout.normalize_relative(bad), None, "{bad:?} 应被拒绝");
    }
    #[cfg(windows)]
    assert_eq!(layout.normalize_relative(Path::new(r"..\outside.md")), None);
    #[cfg(not(windows))]
    assert_eq!(
        layout
            .normalize_relative(Path::new(r"..\outside.md"))
            .as_deref(),
        Some(r"..\outside.md")
    );

    let outside = std::env::temp_dir().join("outside-workspace-note.md");
    assert_eq!(layout.normalize_relative(&outside), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lock_path_stays_outside_workspace_and_mutex_works() {
    let dir = temp_dir("lock");
    let layout = WorkspaceLayout::new(&dir);

    if let Some(lock_path) = layout.lock_path() {
        assert!(!lock_path.starts_with(layout.root()));
        assert!(!lock_path.starts_with(layout.plinth_dir()));
    }

    let isolated_lock = dir.join("local-state/locks/test.lock");
    let first = WorkspaceLayout::try_acquire_lock_at(&isolated_lock)
        .unwrap()
        .expect("首次应成功获取锁");
    assert_eq!(first.path(), isolated_lock);

    // 同一进程或另一把句柄在持有期间尝试非阻塞加锁应返回 None。
    assert!(
        WorkspaceLayout::try_acquire_lock_at(&isolated_lock)
            .unwrap()
            .is_none()
    );

    drop(first);
    let second = WorkspaceLayout::try_acquire_lock_at(&isolated_lock)
        .unwrap()
        .expect("释放后应可重新获取锁");
    drop(second);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn initialize_repairs_a_missing_ignore_and_preserves_custom_rules() {
    let root = tempfile::tempdir().unwrap();
    let layout = WorkspaceLayout::new(root.path());
    std::fs::create_dir_all(layout.plinth_dir()).unwrap();
    std::fs::write(layout.config_path(), "{}").unwrap();
    layout.ensure_initialized().unwrap();
    let path = layout.gitignore_path();
    let ignore = std::fs::read_to_string(&path).unwrap();
    for rule in [
        "cache/",
        "history/",
        "attribution/",
        "*.tmp",
        "*.bak",
        ".DS_Store",
    ] {
        assert!(ignore.lines().any(|line| line == rule), "{rule}");
    }
    std::fs::write(&path, "custom\n").unwrap();
    layout.ensure_initialized().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "custom\n");
    std::fs::remove_file(&path).unwrap();
    layout.ensure_initialized().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), DEFAULT_GITIGNORE);
    assert_eq!(std::fs::read_to_string(layout.config_path()).unwrap(), "{}");
}

#[test]
fn startup_reaps_only_recognized_idle_empty_locks() {
    let root = tempfile::tempdir().unwrap();
    let layout = WorkspaceLayout::new(root.path());
    let active = layout.acquire_lock().unwrap();
    let path = layout.lock_path().unwrap();
    assert!(path.starts_with(files::runtime_dir().unwrap().join("locks")));
    let backup = files::backups_dir().unwrap();
    let slot = backup.join("empty-2.lock");
    let held = WorkspaceLayout::acquire_lock_at(&slot).unwrap();
    for dir in [files::locks_dir().unwrap(), backup] {
        let orphan = dir.join("1234567890abcdef.lock");
        let empty = dir.join("empty-10.lock");
        let unrelated = dir.join("user.lock");
        let populated = dir.join("empty-3.lock");
        std::fs::write(&orphan, []).unwrap();
        std::fs::write(&empty, []).unwrap();
        std::fs::write(&unrelated, []).unwrap();
        std::fs::write(&populated, "123").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&unrelated, dir.join("empty-9.lock")).unwrap();
        files::maintain_storage();
        assert!(!orphan.exists() && !empty.exists());
        assert!(unrelated.exists());
        assert_eq!(std::fs::read_to_string(&populated).unwrap(), "123");
        #[cfg(unix)]
        assert!(dir.join("empty-9.lock").is_symlink());
        assert!(path.exists() && slot.exists());
        assert!(layout.try_acquire_lock().unwrap().is_none());
    }
    drop((active, held));
    files::maintain_storage();
    assert!(!path.exists() && !slot.exists());
}

#[cfg(unix)]
#[test]
fn ignore_repair_does_not_follow_a_workspace_metadata_symlink() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let layout = WorkspaceLayout::new(root.path());
    std::os::unix::fs::symlink(outside.path(), layout.plinth_dir()).unwrap();
    assert!(layout.ensure_initialized().is_err());
    assert!(!outside.path().join(".gitignore").exists());
}

#[test]
fn configuration_is_opt_in_and_only_writes_repair_ignore_rules() {
    let root = temp_dir("metadata-v2");
    let layout = WorkspaceLayout::new(&root);
    let dir = layout.plinth_dir();
    assert!(crate::Config::load_project(&root).is_none());
    assert!(!dir.exists());
    crate::Config::save_project_image_folder(&root, Some("images")).unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    std::fs::remove_file(layout.gitignore_path()).unwrap();
    let (config, errors) = crate::Config::load_project(&root).unwrap();
    assert!(errors.is_empty());
    assert_eq!(config.markdown_image_folder.as_deref(), Some("images"));
    assert!(!layout.gitignore_path().exists());
    crate::Config::save_project_image_folder(&root, Some("updated")).unwrap();
    let rules = std::fs::read_to_string(layout.gitignore_path()).unwrap();
    for rule in [
        "cache/",
        "history/",
        "attribution/",
        "*.tmp",
        "*.bak",
        ".DS_Store",
    ] {
        assert!(rules.lines().any(|s| s == rule));
    }
    std::fs::write(layout.gitignore_path(), "personal\n").unwrap();
    layout.ensure_initialized().unwrap();
    assert_eq!(
        std::fs::read_to_string(layout.gitignore_path()).unwrap(),
        "personal\n"
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[cfg(unix)]
#[test]
fn workspace_metadata_cannot_redirect_writes_through_links() {
    use std::os::unix::fs::symlink;
    let root = temp_dir("ws-symlinks");
    let layout = WorkspaceLayout::new(&root);
    let outside = root.join("other");
    std::fs::create_dir(&outside).unwrap();
    symlink(&outside, layout.plinth_dir()).unwrap();
    assert!(crate::Config::load_project(&root).is_none());
    assert!(crate::Config::save_project_image_folder(&root, Some("images")).is_err());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    std::fs::remove_file(layout.plinth_dir()).unwrap();
    std::fs::create_dir(layout.plinth_dir()).unwrap();
    symlink(outside.join("new"), layout.gitignore_path()).unwrap();
    layout.ensure_initialized().unwrap();
    assert!(!outside.join("new").exists());
    assert!(layout.gitignore_path().is_symlink());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_history_is_read_only_and_bad_records_are_skipped() {
    let root = temp_dir("ws-legacy");
    let layout = WorkspaceLayout::new(&root);
    let text = "a saved version";
    let hash = crate::sha256_hex(text.as_bytes());
    let blob = layout
        .history_objects_dir()
        .join(&hash[..2])
        .join(format!("{}.txt", &hash[2..]));
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, text).unwrap();
    std::fs::create_dir_all(layout.history_events_dir()).unwrap();
    let event = format!(
        r#"{{"v":1,"id":"1","ts":1,"at":"date","device":"d","file":"note.md","op":"edit","afterBlob":"{hash}","author":"ai","agent":"legacy"}}"#
    );
    let log = layout.history_events_dir().join("device.jsonl");
    let content = format!("{event}\ninvalid\n");
    std::fs::write(&log, &content).unwrap();
    let events = crate::WorkspaceHistory::file_events(&layout, "note.md");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].display_author("", ""), "legacy");
    assert_eq!(
        crate::WorkspaceHistory::read_blob(&layout, &hash).as_deref(),
        Some(text)
    );
    assert!(crate::WorkspaceHistory::read_blob(&layout, "../bad").is_none());
    assert_eq!(std::fs::read_to_string(log).unwrap(), content);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn upgrade_only_stock_ignore_rules_on_explicit_save() {
    let root = tempfile::tempdir().unwrap();
    let layout = WorkspaceLayout::new(root.path());
    std::fs::create_dir(layout.plinth_dir()).unwrap();
    let path = layout.gitignore_path();
    // Actual bytes from v0.0.8 and the later workspace history implementation.
    for old in [
        "# Plinth: 本机缓存与临时文件，不进 git\ncache/\n*.tmp\n*.bak\n.DS_Store\n",
        "# Plinth: 本机缓存、历史对象与临时文件，不进 git\ncache/\nhistory/\n*.tmp\n*.bak\n.DS_Store\n",
    ] {
        std::fs::write(&path, old).unwrap();
        let _ = crate::Config::load_project(root.path());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        crate::Config::save_project_image_folder(root.path(), Some("assets")).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), DEFAULT_GITIGNORE);
        let custom = format!("{old}!cache/\n");
        std::fs::write(&path, &custom).unwrap();
        layout.ensure_initialized().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), custom);
    }
}

#[test]
fn loading_a_legacy_directory_never_creates_an_ignore_file() {
    let root = tempfile::tempdir().unwrap();
    let layout = WorkspaceLayout::new(root.path());
    std::fs::create_dir_all(layout.history_events_dir()).unwrap();
    assert!(crate::Config::load_project(root.path()).is_none());
    assert!(!layout.gitignore_path().exists());
}

#[test]
fn resetting_absent_settings_and_contended_writes_leave_no_metadata() {
    let root = tempfile::tempdir().unwrap();
    let layout = WorkspaceLayout::new(root.path());
    crate::Config::save_project_image_folder(root.path(), None).unwrap();
    assert!(!layout.plinth_dir().exists());
    let lock = layout.try_write_lock().unwrap();
    let result = crate::Config::save_project_image_folder(root.path(), Some("assets"));
    assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    assert!(!layout.plinth_dir().exists());
    drop(lock);
    crate::Config::save_project_image_folder(root.path(), Some("assets")).unwrap();
    let _held = layout.try_write_lock().unwrap();
    let bytes = std::fs::read(layout.config_path()).unwrap();
    assert!(crate::Config::save_project_image_name(root.path(), Some("photo")).is_err());
    assert_eq!(std::fs::read(layout.config_path()).unwrap(), bytes);
}

#[test]
fn oversized_project_update_is_rejected_before_any_workspace_write() {
    let root = tempfile::tempdir().unwrap();
    let layout = WorkspaceLayout::new(root.path());
    std::fs::create_dir(layout.plinth_dir()).unwrap();
    let original = format!(r#"{{"other":"{}"}}"#, "x".repeat((4 << 20) - 32));
    std::fs::write(layout.config_path(), &original).unwrap();
    assert!(crate::Config::save_project_image_folder(root.path(), Some("assets")).is_err());
    assert_eq!(
        std::fs::read_to_string(layout.config_path()).unwrap(),
        original
    );
    assert!(!layout.gitignore_path().exists());
    std::fs::write(layout.config_path(), " ".repeat((4 << 20) + 1)).unwrap();
    let (_, issues) = crate::Config::load_project(root.path()).unwrap();
    assert!(!issues.is_empty());
    assert!(crate::Config::save_project_image_name(root.path(), Some("photo")).is_err());
}

#[cfg(unix)]
#[test]
fn rejected_project_updates_never_create_or_upgrade_ignore_rules() {
    let root = tempfile::tempdir().unwrap();
    let layout = WorkspaceLayout::new(root.path());
    std::fs::create_dir(layout.plinth_dir()).unwrap();
    std::fs::write(layout.config_path(), "{}").unwrap();
    std::fs::hard_link(layout.config_path(), root.path().join("peer")).unwrap();
    for rules in [None, Some(V1_GITIGNORE)] {
        if let Some(text) = rules {
            std::fs::write(layout.gitignore_path(), text).unwrap();
        }
        assert!(crate::Config::save_project_image_folder(root.path(), Some("media")).is_err());
        assert_eq!(
            std::fs::read_to_string(layout.gitignore_path())
                .ok()
                .as_deref(),
            rules
        );
        assert_eq!(std::fs::read(root.path().join("peer")).unwrap(), b"{}");
    }
}

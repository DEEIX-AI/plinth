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
fn ensure_initialized_writes_gitignore_once_and_preserves_user_edits() {
    let dir = temp_dir("init");
    let layout = WorkspaceLayout::new(&dir);

    layout.ensure_initialized().unwrap();
    let ignore = layout.gitignore_path();
    assert_eq!(std::fs::read_to_string(&ignore).unwrap(), DEFAULT_GITIGNORE);
    assert!(DEFAULT_GITIGNORE.lines().any(|line| line == "cache/"));

    // 用户修改规则后再次初始化，原有内容必须保留。
    std::fs::write(&ignore, "cache/\nattribution/\n").unwrap();
    layout.ensure_initialized().unwrap();
    assert_eq!(
        std::fs::read_to_string(&ignore).unwrap(),
        "cache/\nattribution/\n"
    );

    // 用户显式删除后也不自动重建。
    std::fs::remove_file(&ignore).unwrap();
    layout.ensure_initialized().unwrap();
    assert!(!ignore.exists());

    let _ = std::fs::remove_dir_all(&dir);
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
fn shard_paths_are_deterministic_and_scoped() {
    let dir = temp_dir("shards");
    let layout = WorkspaceLayout::new(&dir);

    let attr_a = layout.attribution_path("./notes/draft.md").unwrap();
    #[cfg(windows)]
    {
        let attr_b = layout.attribution_path(r"notes\draft.md").unwrap();
        assert_eq!(attr_a, attr_b);
    }
    #[cfg(not(windows))]
    {
        let attr_b = layout.attribution_path(r"notes\draft.md").unwrap();
        assert_ne!(attr_a, attr_b);
    }
    assert_eq!(attr_a.parent().unwrap(), layout.attribution_dir());
    let stem = attr_a.file_stem().unwrap().to_str().unwrap();
    assert_eq!(stem.len(), 16);
    assert!(stem.chars().all(|c| c.is_ascii_hexdigit()));

    let base = layout.baseline_path("notes/draft.md").unwrap();
    assert_eq!(base.parent().unwrap(), layout.baselines_dir());
    assert_eq!(base.extension().and_then(|e| e.to_str()), Some("txt"));

    assert!(layout.attribution_path("../escape.md").is_none());
    assert!(layout.baseline_path(".plinth/config.json").is_none());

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

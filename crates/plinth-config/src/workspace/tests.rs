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

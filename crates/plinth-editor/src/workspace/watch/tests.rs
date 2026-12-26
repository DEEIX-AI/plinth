//! 目录监视的测试：只上报仓库状态文件之外的变化、变化过多时改为重扫、隐藏目录的变化被丢弃、附属
//! 工作树能看到主仓库 `.git` 的变化。

use std::fs;
use std::sync::mpsc;
use web_time::{Duration, Instant};

use super::*;
use crate::test_util::scratch;

/// 等待通知送达 `want` 中的全部路径（系统发送通知有延迟，最长等 10 秒），返回累积的所有路径。
fn wait_for(watcher: &Watcher, woken: &mpsc::Receiver<()>, want: &[&Path]) -> Vec<PathBuf> {
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !want.iter().all(|w| seen.iter().any(|p: &PathBuf| p == w)) {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(
            woken.recv_timeout(left).is_ok(),
            "没等到 {want:?}，只有 {seen:?}"
        );
        seen.extend(watcher.take().paths);
    }
    seen
}

#[test]
fn single_file_watch_tracks_replacements_and_ignores_neighbors() {
    let dir = scratch("one-file");
    let file = dir.join("note.md");
    fs::write(&file, "base").unwrap();
    let (sender, woken) = mpsc::channel();
    let watcher = Watcher::start_file(&file, move || {
        let _ = sender.send(());
    })
    .unwrap();
    let neighbor = dir.join("other.md");
    fs::write(&neighbor, "other").unwrap();
    fs::write(&file, "first").unwrap();
    let expected = std::slice::from_ref(&file);
    assert_eq!(wait_for(&watcher, &woken, &[&file]), expected);
    fs::rename(&neighbor, &file).unwrap();
    assert_eq!(wait_for(&watcher, &woken, &[&file]), expected);
    fs::write(&file, "last").unwrap();
    assert_eq!(wait_for(&watcher, &woken, &[&file]), expected);
}

#[test]
fn changes_inside_the_folder_are_reported() {
    let dir = scratch("events");
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::write(dir.join("old.txt"), "x").unwrap();

    let (sender, woken) = mpsc::channel();
    let watcher = Watcher::start(&dir, move || {
        let _ = sender.send(());
    })
    .unwrap();
    // 监视器开始送通知之前的改动可能收不到：先改一个文件并等它送达，确认通知已就绪后再开始。
    fs::write(dir.join("ready.txt"), "x").unwrap();
    wait_for(&watcher, &woken, &[&dir.join("ready.txt")]);

    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/new.rs"), "fn main() {}").unwrap();
    fs::write(dir.join("src/new.rs"), "fn main() { }").unwrap();
    fs::rename(dir.join("old.txt"), dir.join("renamed.txt")).unwrap();
    fs::write(dir.join(".git/index"), "x").unwrap();

    let want = [dir.join("old.txt"), dir.join("renamed.txt")];
    let want: Vec<&Path> = want.iter().map(PathBuf::as_path).collect();
    let seen = wait_for(&watcher, &woken, &want);
    // 新目录中的文件：报文件本身，或者报新建的目录（Linux 的 inotify 要等目录建好以后才开始
    // 监视它，随即写入的文件只体现为该目录的新建；刷新该目录时文件一并出现）。
    let mut seen = seen;
    let (file, folder) = (dir.join("src/new.rs"), dir.join("src"));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !seen.iter().any(|p| *p == file || *p == folder) {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(
            woken.recv_timeout(left).is_ok(),
            "没等到 {file:?}，只有 {seen:?}"
        );
        seen.extend(watcher.take().paths);
    }
    // `.git` 内的变化不应上报。
    assert!(
        !seen.iter().any(|p| p.starts_with(dir.join(".git"))),
        "{seen:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn too_many_changes_become_a_rescan() {
    let dir = scratch("overflow");
    let (sender, woken) = mpsc::channel();
    let watcher = Watcher::start(&dir, move || {
        let _ = sender.send(());
    })
    .unwrap();
    fs::write(dir.join("ready.txt"), "x").unwrap();
    wait_for(&watcher, &woken, &[&dir.join("ready.txt")]);
    // 写一个文件可能先后报几次（Windows 上新建、修改各一次）：等晚到的都收完，下面收到的唤醒才是
    // `one.txt` 引起的。
    while woken.recv_timeout(Duration::from_millis(300)).is_ok() {
        watcher.take();
    }

    // 直接向累积的集合写入超过 `MAX_PATHS` 个路径，不必真的改动数千个文件。
    {
        let mut pending = watcher.pending.lock().unwrap();
        pending
            .paths
            .extend((0..=MAX_PATHS).map(|i| dir.join(i.to_string())));
    }
    fs::write(dir.join("one.txt"), "x").unwrap();
    woken.recv_timeout(Duration::from_secs(10)).unwrap();
    let changes = watcher.take();
    assert!(changes.rescan);
    assert!(changes.paths.len() <= 1, "{}", changes.paths.len());

    // 取走后状态清空，下一批变化会重新唤醒界面线程。`one.txt` 的通知可能晚到一次（Windows 上新建、
    // 修改各一次），除此之外不留下任何内容。
    let rest = watcher.take();
    assert!(!rest.rescan);
    assert!(
        rest.paths.iter().all(|p| p.ends_with("one.txt")),
        "{:?}",
        rest.paths
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn only_head_changes_request_a_git_rescan() {
    let root = scratch("head-rescan");
    let mut batch = Pending::default();
    batch.add_paths(
        &root,
        [root.join(".git/index"), root.join(".git/objects/aa/x")],
    );
    assert!(!batch.rescan && batch.paths.is_empty());
    batch.add_paths(&root, [root.join(".git/HEAD")]);
    assert!(!batch.rescan && batch.paths.is_empty());
    batch.review = true;
    batch.add_paths(&root, [root.join(".git/HEAD")]);
    assert!(batch.rescan && batch.paths.is_empty());
}

#[test]
fn linked_head_replacement_wakes_review_without_reporting_git_files() {
    let parent = scratch("linked-head");
    let dir = parent.join("notes");
    let git = parent.join("gitdir");
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&git).unwrap();
    fs::write(dir.join(".git"), "gitdir: ../gitdir\n").unwrap();
    fs::write(git.join("HEAD"), "ref: refs/heads/first\n").unwrap();
    let before = crate::git::revisions::head_fingerprint(&dir).unwrap();
    let (sender, woken) = mpsc::channel();
    let watcher = Watcher::start_with_review(&dir, true, move || {
        let _ = sender.send(());
    })
    .unwrap();
    fs::write(dir.join("ready.txt"), "ok").unwrap();
    wait_for(&watcher, &woken, &[&dir.join("ready.txt")]);
    fs::write(git.join("index"), "x").unwrap();
    fs::write(git.join("HEAD.lock"), "ref: refs/heads/second\n").unwrap();
    fs::rename(git.join("HEAD.lock"), git.join("HEAD")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        woken
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        let batch = watcher.take();
        assert!(batch.paths.iter().all(|p| p.starts_with(&dir)));
        if batch.rescan {
            break;
        }
    }
    assert_ne!(
        crate::git::revisions::head_fingerprint(&dir).unwrap(),
        before
    );
    drop(watcher);
    let _ = fs::remove_dir_all(parent);
}

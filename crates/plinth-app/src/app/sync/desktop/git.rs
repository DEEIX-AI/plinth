//! 本机已有 `.git` 仓库的低打扰同步封装（直接调用 `git -C`，不经过 Shell）。

use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

use plinth_i18n::t;

const GIT_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) fn is_git_repo(root: &Path) -> bool {
    !plinth_backend::is_remote(root) && plinth_backend::fs::exists(root.join(".git"))
}

const METADATA_PATHS: [&str; 2] = [":(glob,icase)**/.plinth", ":(glob,icase)**/.plinth/**"];

fn check_outgoing_metadata(
    git: &impl Fn(&[&str]) -> Result<String, String>,
    base: &str,
    head: &str,
) -> Result<(), String> {
    // Inspect every outgoing tree change, including merge resolutions and files
    // deleted again before HEAD. A deletion by itself transfers no new contents.
    let files = git(&[
        "log",
        "--full-history",
        "-m",
        "--no-renames",
        "--diff-filter=d",
        "--format=",
        "--name-only",
        "-z",
        &format!("{base}..{head}"),
        "--",
        METADATA_PATHS[0],
        METADATA_PATHS[1],
    ])?;
    if files
        .split('\0')
        .any(plinth_config::sync::engine::private_metadata_file)
    {
        return Err(t!("sync-git-history-blocked").to_owned());
    }
    Ok(())
}

pub(crate) fn sync_git_repo(root: &Path) -> Result<String, String> {
    let root = plinth_config::files::canonicalize(root).map_err(|e| e.to_string())?;
    let root = root.as_path();
    super::validate_git_binding(root)?;
    let _lock = crate::app::workspace::note_io::acquire_workspace_write_lock(Some(root))?;
    // 即使存在 .git，core.worktree 也可能指向另一个目录。提交和拉取作用于整个仓库。
    let top = run_git(root, &["rev-parse", "--show-toplevel"])?;
    let actual = plinth_config::files::canonicalize(top.trim_end_matches(['\r', '\n']))
        .map_err(|e| e.to_string())?;
    if actual != root {
        return Err(t!("sync-git-root-required").to_owned());
    }

    // 复核后固定工作树与仓库入口。即使 .git 消失，后续命令也不能向父目录寻找仓库。
    let run = |args: &[&str]| {
        git_output(
            root,
            &[&["--git-dir=.git", "--work-tree=."][..], args].concat(),
        )
    };
    let git_dir = run_git(root, &["rev-parse", "--absolute-git-dir"])?;
    let dir = Path::new(git_dir.trim_end_matches(['\r', '\n']));
    ensure_idle(dir)?;
    sync_branch(dir, run)
}

fn ensure_idle(dir: &Path) -> Result<(), String> {
    for marker in [
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "sequencer",
    ] {
        if dir.join(marker).try_exists().map_err(|e| e.to_string())? {
            return Err(t!("sync-git-operation-active").to_owned());
        }
    }
    Ok(())
}

fn pull(dir: &Path, git: &impl Fn(&[&str]) -> Result<String, String>) -> Result<(), String> {
    let head = git(&["rev-parse", "--verify", "HEAD"])?;
    let branch = git(&["symbolic-ref", "HEAD"])?;
    ensure_idle(dir)?;
    let Err(error) = git(&["pull", "--rebase", "--autostash"]) else {
        return Ok(());
    };
    // Only unwind a conflict for the branch and commit this pull started on.
    let Some(state) = ["rebase-merge", "rebase-apply"]
        .into_iter()
        .map(|s| dir.join(s))
        .find(|p| p.is_dir())
    else {
        return Err(error);
    };
    let matches = |name: &str, value: &str| {
        std::fs::read_to_string(state.join(name)).is_ok_and(|s| s.trim_end() == value.trim_end())
    };
    if !matches("orig-head", &head)
        || !matches("head-name", &branch)
        || !git(&["ls-files", "--unmerged"]).is_ok_and(|s| !s.is_empty())
    {
        return Err(format!("{}\n{error}", t!("sync-git-operation-active")));
    }
    match git(&["rebase", "--abort"]) {
        Ok(_)
            if git(&["rev-parse", "HEAD"]).as_ref() == Ok(&head)
                && git(&["symbolic-ref", "HEAD"]).as_ref() == Ok(&branch) =>
        {
            Err(t!("sync-git-conflict-restored").to_owned())
        }
        Err(reason) => Err(format!(
            "{}\n{error}\n{reason}",
            t!("sync-git-operation-active")
        )),
        _ => Err(format!("{}\n{error}", t!("sync-git-operation-active"))),
    }
}

/// 工作树已经固定。启动命令失败和 Git 正常退出但未找到上游是两种不同结果。
fn sync_branch(
    dir: &Path,
    run: impl Fn(&[&str]) -> Result<Output, String>,
) -> Result<String, String> {
    let git = |args: &[&str]| -> Result<String, String> {
        let bytes = checked_stdout(run(args)?)?;
        // 非 UTF-8 文件名也不能让整个元数据列表失效。路径分隔符和 NUL 保持原样。
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    };
    // Git ignores do not cover tracked files or every historical template.
    // Inspect names only. Never silently unstage the user's own changes.
    let check_metadata = || -> Result<(), String> {
        let files = git(&[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            METADATA_PATHS[0],
            METADATA_PATHS[1],
        ])?;
        if files
            .split('\0')
            .any(plinth_config::sync::engine::private_metadata_file)
        {
            return Err(t!("sync-git-metadata-blocked").to_owned());
        }
        Ok(())
    };
    check_metadata()?;
    // 没有上游时 Git 以非零状态退出。启动失败、读取失败、超时或信号终止必须中止同步。
    let upstream = run(&["rev-parse", "--symbolic-full-name", "@{u}"])?;
    if upstream.status.code().is_none() {
        return Err(upstream.status.to_string());
    }
    let destination = if upstream.status.success() {
        let upstream = String::from_utf8(upstream.stdout).map_err(|error| error.to_string())?;
        // Do not check one branch and then let a default push publish others.
        let unclear = || t!("sync-git-target-unclear").to_owned();
        let branch = git(&["symbolic-ref", "HEAD"])?;
        let target = git(&[
            "for-each-ref",
            "--format=%(upstream:remotename)%00%(upstream:remoteref)",
            branch.trim(),
        ])?;
        let (remote, reference) = target.trim_end().split_once('\0').ok_or_else(unclear)?;
        if remote.is_empty()
            || remote == "."
            || remote.starts_with('-')
            || !reference.starts_with("refs/heads/")
            || git(&["rev-parse", "--symbolic-full-name", "@{push}"])? != upstream
            || git(&["remote", "get-url", "--all", remote])?
                != git(&["remote", "get-url", "--push", "--all", remote])?
        {
            return Err(unclear());
        }
        check_outgoing_metadata(&git, upstream.trim(), "HEAD")?;
        Some((remote.to_owned(), reference.to_owned()))
    } else {
        None
    };
    let status = git(&["status", "--porcelain"])?;
    let had_changes = !status.trim().is_empty();
    if had_changes {
        git(&["add", "-A"])?;
        check_metadata()?;
        git(&["commit", "-m", "chore(notes): sync workspace"])?;
    }

    if let Some((remote, reference)) = destination {
        pull(dir, &git)?;
        check_metadata()?;
        let head = git(&["rev-parse", "--verify", "HEAD"])?;
        let base = git(&["rev-parse", "--verify", "@{u}"])?;
        check_outgoing_metadata(&git, base.trim(), head.trim())?;
        git(&[
            "push",
            "--no-follow-tags",
            "--",
            &remote,
            &format!("{}:{reference}", head.trim()),
        ])?;
        Ok(t!("sync-git-pushed").to_owned())
    } else if had_changes {
        Ok(t!("sync-git-committed-local").to_owned())
    } else {
        Ok(t!("sync-git-clean").to_owned())
    }
}

fn run_git(root: &Path, args: &[&str]) -> Result<String, String> {
    String::from_utf8(checked_stdout(git_output(root, args)?)?).map_err(|error| error.to_string())
}

fn git_output(root: &Path, args: &[&str]) -> Result<Output, String> {
    let mut cmd = crate::web::command("git");
    cmd.arg("-C")
        .arg(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never");
    run_command_with_timeout(cmd, GIT_TIMEOUT, "git")
}

fn run_command_with_timeout(
    mut cmd: Command,
    timeout: Duration,
    program: &str,
) -> Result<Output, String> {
    const MAX_STDOUT: usize = 16 << 20;
    plinth_editor::shell::capture_local(&mut cmd, timeout, MAX_STDOUT).map_err(|error| {
        if error.kind() == std::io::ErrorKind::TimedOut {
            format!("{program} timed out after {timeout:?}")
        } else {
            format!("Failed to invoke {program}: {error}")
        }
    })
}

fn checked_stdout(output: Output) -> Result<Vec<u8>, String> {
    if output.status.success() {
        return Ok(output.stdout);
    }
    for bytes in [&output.stderr, &output.stdout] {
        let message = String::from_utf8_lossy(bytes);
        if !message.trim().is_empty() {
            return Err(message.trim().to_owned());
        }
    }
    Err(output.status.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    use std::time::Instant;

    #[test]
    fn io_closeout_git_sync_rejects_an_implicit_parent_repository() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run_git(root, &["init", "--quiet"]).unwrap();
        let child = root.join("notes");
        std::fs::create_dir(&child).unwrap();
        // 无上游、无文件，旧实现也不会实际提交或推送。
        assert!(sync_git_repo(root).is_ok());
        assert!(sync_git_repo(&child).is_err());
    }

    #[test]
    fn io_closeout_git_rejects_a_redirected_work_tree_even_with_a_git_directory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("notes");
        let other = dir.path().join("other");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&other).unwrap();
        run_git(&root, &["init", "--quiet"]).unwrap();
        run_git(&root, &["config", "core.worktree", other.to_str().unwrap()]).unwrap();
        assert!(is_git_repo(&root));
        assert!(sync_git_repo(&root).is_err());
    }

    #[test]
    fn io_closeout_git_sync_obeys_the_workspace_write_lock() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run_git(root, &["init", "--quiet"]).unwrap();
        let lock = plinth_config::WorkspaceLayout::new(root)
            .try_write_lock()
            .unwrap();
        assert!(sync_git_repo(root).is_err());
        drop(lock);
        assert!(sync_git_repo(root).is_ok());
    }

    #[test]
    fn io_closeout_git_rejects_subfolder_binding_with_a_staged_sibling() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let child = root.join("notes");
        std::fs::create_dir(&child).unwrap();
        run_git(root, &["init", "--quiet"]).unwrap();
        std::fs::write(root.join("sibling.md"), b"outside").unwrap();
        run_git(root, &["add", "--", "sibling.md"]).unwrap();
        let index = root.join(".git/index");
        let before = std::fs::read(&index).unwrap();
        assert!(super::super::validate_git_binding(&child).is_err());
        assert_eq!(std::fs::read(index).unwrap(), before);
    }

    #[test]
    fn git_sync_blocks_unignored_and_staged_private_metadata_before_committing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run_git(root, &["init", "--quiet"]).unwrap();
        let private = "nested/.PLINTH/attribution/a.json";
        let path = root.join(private);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "example").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let unusual = path.with_file_name(std::ffi::OsStr::from_bytes(b"file-\xff"));
            if std::fs::write(&unusual, "other").is_ok() {
                assert_eq!(
                    sync_git_repo(root),
                    Err(t!("sync-git-metadata-blocked").to_owned())
                );
                std::fs::remove_file(unusual).unwrap();
            }
        }
        let expected = t!("sync-git-metadata-blocked").to_owned();
        assert_eq!(sync_git_repo(root), Err(expected.clone()));
        assert!(run_git(root, &["ls-files"]).unwrap().is_empty());
        run_git(root, &["add", "-f", "--", private]).unwrap();
        std::fs::write(root.join("nested/.PLINTH/.gitignore"), "attribution/\n").unwrap();
        let before = std::fs::read(root.join(".git/index")).unwrap();
        assert_eq!(sync_git_repo(root), Err(expected));
        assert_eq!(std::fs::read(root.join(".git/index")).unwrap(), before);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "example");
    }

    #[test]
    fn git_sync_checks_every_outgoing_commit_even_after_private_files_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let git = |args: &[&str]| run_git(root, args).unwrap();
        git(&["init", "--quiet"]);
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "test@example.invalid"]);
        git(&["config", "commit.gpgSign", "false"]);
        git(&["commit", "--allow-empty", "-qm", "base"]);
        let base = git(&["rev-parse", "HEAD"]);
        let private = root.join("nested/.PLINTH/history/event");
        std::fs::create_dir_all(private.parent().unwrap()).unwrap();
        std::fs::write(root.join("nested/.PLINTH/config.json"), "{}").unwrap();
        git(&["add", "-f", "nested/.PLINTH/config.json"]);
        git(&["commit", "-qm", "settings"]);
        let check = || check_outgoing_metadata(&|args| run_git(root, args), base.trim(), "HEAD");
        check().unwrap();
        std::fs::write(&private, "old").unwrap();
        git(&["add", "-f", "nested/.PLINTH/history/event"]);
        git(&["commit", "-qm", "old"]);
        git(&["rm", "-q", "nested/.PLINTH/history/event"]);
        git(&["commit", "-qm", "removed"]);
        assert_eq!(check(), Err(t!("sync-git-history-blocked").to_owned()));
        assert!(git(&["status", "--porcelain"]).is_empty());
        // A nonexistent local destination also proves that rejection precedes any pull.
        git(&["branch", "-M", "main"]);
        git(&["config", "push.default", "simple"]);
        git(&["remote", "add", "origin", "./missing-local-remote"]);
        git(&["update-ref", "refs/remotes/origin/main", base.trim()]);
        git(&["branch", "--set-upstream-to=origin/main"]);
        let head = git(&["rev-parse", "HEAD"]);
        std::fs::write(root.join("pending.md"), "new").unwrap();
        assert_eq!(
            sync_git_repo(root),
            Err(t!("sync-git-history-blocked").to_owned())
        );
        assert_eq!(git(&["rev-parse", "HEAD"]), head);
        assert_eq!(git(&["status", "--porcelain"]).trim(), "?? pending.md");
    }

    #[test]
    fn git_pull_restores_own_conflict_and_preserves_existing_rebase() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let git = |args: &[&str]| run_git(root, args).unwrap();
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "test@example.invalid"]);
        git(&["config", "commit.gpgSign", "false"]);
        let note = root.join("note.md");
        for value in ["base", "remote", "local"] {
            if value == "remote" {
                git(&["checkout", "-qb", "upstream"]);
            }
            if value == "local" {
                git(&["checkout", "-q", "main"]);
            }
            std::fs::write(&note, value).unwrap();
            git(&["add", "note.md"]);
            git(&["commit", "-qm", value]);
        }
        git(&["branch", "--set-upstream-to=upstream"]);
        let dir = root.join(".git");
        let head = git(&["rev-parse", "HEAD"]);
        assert_eq!(
            pull(&dir, &|args| run_git(root, args)),
            Err(t!("sync-git-conflict-restored").to_owned())
        );
        ensure_idle(&dir).unwrap();
        assert_eq!(git(&["rev-parse", "HEAD"]), head);
        assert_eq!(std::fs::read(&note).unwrap(), b"local");
        assert!(run_git(root, &["rebase", "upstream"]).is_err());
        let before = std::fs::read(&note).unwrap();
        assert_eq!(
            sync_git_repo(root),
            Err(t!("sync-git-operation-active").to_owned())
        );
        assert_eq!(std::fs::read(&note).unwrap(), before);
        assert!(!git(&["ls-files", "--unmerged"]).is_empty());
    }

    #[test]
    fn failed_upstream_probe_does_not_report_local_success() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run_git(root, &["init", "--quiet"]).unwrap();
        let result = sync_branch(root, |args| match args {
            ["ls-files", ..] => git_output(root, args),
            ["rev-parse", ..] => Err("git timed out".into()),
            _ => panic!("unexpected git command: {args:?}"),
        });
        assert_eq!(result.unwrap_err(), "git timed out");
    }

    #[test]
    fn invalid_index_releases_the_workspace_lock_for_retry() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run_git(root, &["init", "--quiet"]).unwrap();
        let index = root.join(".git/index");
        std::fs::write(&index, b"invalid test index").unwrap();
        assert!(sync_git_repo(root).is_err());
        assert_eq!(std::fs::read(&index).unwrap(), b"invalid test index");
        let layout = plinth_config::WorkspaceLayout::new(root);
        drop(layout.try_write_lock().unwrap());
        std::fs::remove_file(index).unwrap();
        assert!(sync_git_repo(root).is_ok());
    }

    #[test]
    fn command_timeout_kills_hanging_child_without_blocking() {
        #[cfg(unix)]
        let mut cmd = {
            let mut c = Command::new("sleep");
            c.arg("5");
            c
        };
        #[cfg(windows)]
        let mut cmd = {
            let mut c = Command::new("cmd");
            c.args(["/C", "ping -n 6 127.0.0.1 >nul"]);
            c
        };
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let start = Instant::now();
        let err = run_command_with_timeout(cmd, Duration::from_millis(80), "test-cmd").unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    // 用同一个测试程序模拟 Git 和继承输出管道的钩子。钩子持有文件锁，能区分
    // “调用已返回”和“孙进程已停止”，无需依赖平台命令或等待延迟写入。
    fn check_hook_timeout(wait_for_hook: bool) {
        use std::fs::File;
        use std::thread;

        const ROLE: &str = "PLINTH_TEST_GIT_HOOK_ROLE";
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", thread::current().name().unwrap()]);
        match std::env::var(ROLE).as_deref() {
            Ok("hook") => {
                // 即使外部环境误设了角色，也只在约定的临时目录内创建文件。
                let cwd = std::env::current_dir().unwrap();
                let name = cwd.file_name().unwrap().to_str().unwrap();
                assert!(name.starts_with("plinth-hook-"));
                let dir = std::env::temp_dir().join(name);
                let lock = File::create_new(dir.join("hook.lock")).unwrap();
                lock.lock().unwrap();
                File::create_new(dir.join("ready")).unwrap();
                thread::sleep(Duration::from_secs(5));
                return;
            }
            Ok("git") => {
                let mut hook = cmd.env(ROLE, "hook").spawn().unwrap();
                let finished = thread::spawn(move || hook.wait().unwrap());
                if wait_for_hook {
                    finished.join().unwrap();
                } else {
                    while !Path::new("ready").exists() {
                        assert!(!finished.is_finished());
                        thread::sleep(Duration::from_millis(10));
                    }
                }
                return;
            }
            _ => {}
        }

        let dir = tempfile::Builder::new()
            .prefix("plinth-hook-")
            .tempdir()
            .unwrap();
        cmd.current_dir(dir.path())
            .env(ROLE, "git")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let start = Instant::now();
        let err = run_command_with_timeout(cmd, Duration::from_secs(1), "git").unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(3));
        assert!(dir.path().join("ready").exists());
        let lock = File::options()
            .write(true)
            .open(dir.path().join("hook.lock"))
            .unwrap();
        // 系统可在终止请求返回之后才释放进程持有的锁。
        while let Err(err) = lock.try_lock() {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "钩子未释放锁: {err}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn command_timeout_stops_a_running_hook() {
        check_hook_timeout(true);
    }

    #[test]
    fn command_timeout_rejects_a_pipe_held_after_git_exits() {
        check_hook_timeout(false);
    }
}

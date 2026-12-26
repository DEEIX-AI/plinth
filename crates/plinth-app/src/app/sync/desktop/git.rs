//! 本机已有 `.git` 仓库的低打扰同步封装（直接调用 `git -C`，不经过 Shell）。

use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

use plinth_i18n::t;

const GIT_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) fn is_git_repo(root: &Path) -> bool {
    !plinth_backend::is_remote(root) && plinth_backend::fs::exists(root.join(".git"))
}

pub(crate) fn sync_git_repo(root: &Path) -> Result<String, String> {
    let root = plinth_config::files::canonicalize(root).map_err(|e| e.to_string())?;
    let root = root.as_path();
    super::validate_git_binding(root)?;
    let _lock = crate::app::workspace::note_io::acquire_workspace_write_lock(Some(root))?;
    // 即使存在 .git，core.worktree 也可能指向另一个目录。提交和拉取作用于整个仓库。
    let top = String::from_utf8(run_git(root, &["rev-parse", "--show-toplevel"])?)
        .map_err(|error| error.to_string())?;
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
    sync_branch(run)
}

/// 工作树已经固定。启动命令失败和 Git 正常退出但未找到上游是两种不同结果。
fn sync_branch(run: impl Fn(&[&str]) -> Result<Output, String>) -> Result<String, String> {
    let git = |args: &[&str]| checked_stdout(run(args)?);
    let status = git(&["status", "--porcelain"])?;
    let had_changes = !status.is_empty();
    if had_changes {
        git(&["add", "-A"])?;
        git(&["commit", "-m", "chore(notes): sync workspace"])?;
    }

    // 没有上游时 Git 以非零状态退出。启动失败或超时则必须中止，不能误报已同步。
    let upstream = run(&["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])?;
    if upstream.status.code().is_none() {
        return Err(upstream.status.to_string());
    }

    if upstream.status.success() {
        git(&["pull", "--rebase", "--autostash"])?;
        git(&["push"])?;
        Ok(t!("sync-git-pushed").to_owned())
    } else if had_changes {
        Ok(t!("sync-git-committed-local").to_owned())
    } else {
        Ok(t!("sync-git-clean").to_owned())
    }
}

fn run_git(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    checked_stdout(git_output(root, args)?)
}

fn git_output(root: &Path, args: &[&str]) -> Result<Output, String> {
    let mut cmd = Command::new("git");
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
    plinth_editor::shell::capture_local(&mut cmd, timeout).map_err(|error| {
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
    fn failed_upstream_probe_does_not_report_local_success() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run_git(root, &["init", "--quiet"]).unwrap();
        let result = sync_branch(|args| match args {
            ["status", "--porcelain"] => git_output(root, args),
            ["rev-parse", ..] => Err("git timed out".into()),
            _ => panic!("unexpected git command: {args:?}"),
        });
        assert_eq!(result.unwrap_err(), "git timed out");
    }

    #[test]
    fn failed_status_releases_the_workspace_lock_for_retry() {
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

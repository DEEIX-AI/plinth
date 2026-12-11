//! 本机已有 `.git` 仓库的低打扰同步封装（直接调用 `git -C`，不经过 Shell）。

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use plinth_i18n::t;

const GIT_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) fn is_git_repo(root: &Path) -> bool {
    plinth_backend::fs::exists(root.join(".git"))
}

pub(crate) fn sync_git_repo(root: &Path) -> Result<String, String> {
    let status = run_git(root, &["status", "--porcelain"])?;
    let had_changes = !status.trim().is_empty();
    if had_changes {
        run_git(root, &["add", "-A"])?;
        run_git(root, &["commit", "-m", "chore(notes): sync workspace"])?;
    }

    let has_upstream = run_git(
        root,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
    )
    .is_ok();

    if has_upstream {
        run_git(root, &["pull", "--rebase", "--autostash"])?;
        run_git(root, &["push"])?;
        Ok(t!("sync-git-pushed").to_owned())
    } else if had_changes {
        Ok(t!("sync-git-committed-local").to_owned())
    } else {
        Ok(t!("sync-git-clean").to_owned())
    }
}

fn run_git(root: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "never")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    run_command_with_timeout(cmd, GIT_TIMEOUT, "git")
}

/// 以有界超时执行子进程，后台排空 stdout/stderr，超时时强行终止并返回明确错误。
pub(super) fn run_command_with_timeout(
    mut cmd: Command,
    timeout: Duration,
    program: &str,
) -> Result<String, String> {
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to invoke {program}: {e}"))?;
    let stdout_reader = child.stdout.take().map(|mut stdout| {
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = stdout.read_to_string(&mut buf);
            buf
        })
    });
    let stderr_reader = child.stderr.take().map(|mut stderr| {
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = stderr.read_to_string(&mut buf);
            buf
        })
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = stdout_reader
                    .and_then(|h| h.join().ok())
                    .unwrap_or_default();
                let stderr = stderr_reader
                    .and_then(|h| h.join().ok())
                    .unwrap_or_default();
                if !status.success() {
                    let detail = stderr.trim();
                    let out = stdout.trim();
                    return Err(if !detail.is_empty() {
                        detail.to_owned()
                    } else if !out.is_empty() {
                        out.to_owned()
                    } else {
                        status.to_string()
                    });
                }
                return Ok(stdout);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} timed out after {}s", timeout.as_secs()));
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Failed waiting for {program}: {e}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

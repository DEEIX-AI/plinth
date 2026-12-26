//! 本机已有 `.git` 仓库的低打扰同步封装（直接调用 `git -C`，不经过 Shell）。

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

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
    let git = |args: &[&str]| {
        run_git(
            root,
            &[&["--git-dir=.git", "--work-tree=."][..], args].concat(),
        )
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
    let upstream = git(&["rev-parse", "--symbolic-full-name", "@{u}"]).ok();
    let destination = if let Some(upstream) = &upstream {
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
            || git(&["rev-parse", "--symbolic-full-name", "@{push}"])
                .as_ref()
                .ok()
                != Some(upstream)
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
        git(&["pull", "--rebase", "--autostash"])?;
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
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_INDEX_FILE")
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
            // A single non-UTF-8 Git path must not silently discard the entire listing.
            let mut buf = Vec::new();
            const MAX_OUTPUT: u64 = 16 << 20;
            (&mut stdout).take(MAX_OUTPUT + 1).read_to_end(&mut buf)?;
            if buf.len() as u64 > MAX_OUTPUT {
                std::io::copy(&mut stdout, &mut std::io::sink())?;
                return Err(std::io::Error::from(std::io::ErrorKind::FileTooLarge));
            }
            Ok::<_, std::io::Error>(String::from_utf8_lossy(&buf).into_owned())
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
                let stdout = match stdout_reader {
                    Some(reader) => reader
                        .join()
                        .map_err(|_| format!("Failed reading {program} output"))?
                        .map_err(|e| e.to_string())?,
                    None => String::new(),
                };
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

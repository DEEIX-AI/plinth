//! 本机已有 `.git` 仓库的低打扰同步封装（直接调用 `git -C`，不经过 Shell）。

use std::path::Path;
use std::process::Command;

use plinth_i18n::t;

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

    let has_upstream = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])
        .output()
        .is_ok_and(|o| o.status.success());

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
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| format!("Failed to invoke git: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        return Err(if !stderr.is_empty() { stderr } else { stdout });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

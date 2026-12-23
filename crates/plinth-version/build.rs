//! Embed a source identifier in development binaries only. Never change the release version.
use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let result = Command::new("git")
        .current_dir("../..")
        .args(args)
        .output()
        .ok()?;
    let text = String::from_utf8(result.stdout).ok()?;
    let value = text.trim();
    (result.status.success() && !value.is_empty() && !value.contains(['\r', '\n']))
        .then(|| value.to_owned())
}

fn watch(name: &str) {
    let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", name]) else {
        return;
    };
    let path = Path::new(&path);
    if path.exists() {
        println!("cargo:rerun-if-changed={}", path.display());
    } else if name.starts_with("refs/heads/") {
        // Committing on a packed branch creates a loose ref without touching packed-refs.
        if let Some(dir) = path.ancestors().find(|dir| dir.is_dir()) {
            println!("cargo:rerun-if-changed={}", dir.display());
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-env=PLINTH_DEV_COMMIT=");
    println!("cargo:rustc-env=PLINTH_DEV_BUILD=");
    if std::env::var("PROFILE").as_deref() != Ok("debug") || !Path::new("../../.git").exists() {
        return;
    }

    // A linked worktree has a private HEAD and shares its branch ref with the main tree.
    watch("HEAD");
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watch(&branch);
        watch("packed-refs");
    }
    let Some(sha) = git(&["rev-parse", "--verify", "HEAD"]) else {
        return;
    };
    if !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return;
    }
    println!("cargo:rustc-env=PLINTH_DEV_COMMIT={sha}");
    // A shallow checkout cannot establish the first-parent count. Keep just its SHA.
    if git(&["rev-parse", "--is-shallow-repository"]).as_deref() != Some("false") {
        watch("shallow");
        return;
    }
    if let Some(number) =
        git(&["rev-list", "--first-parent", "--count", &sha]).and_then(|s| s.parse::<u64>().ok())
    {
        println!("cargo:rustc-env=PLINTH_DEV_BUILD={number}");
    }
}

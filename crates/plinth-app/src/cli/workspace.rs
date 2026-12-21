//! Local desktop commands. Window targets follow the normal launch and IPC path.

use super::{Args, LAUNCHER_FLAG, Target, parse, target, usage};
use crate::app::workspace::relocate::{disk_note, plan_links};
use plinth_backend::fs;
use plinth_config::files::canonicalize;
use plinth_config::{WorkspaceLayout, WorkspaceRegistry};
use plinth_i18n::t;
use std::ffi::OsString;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

/// Only the first word can be a command. `--` escapes names such as `mv`.
pub(crate) fn dispatch(args: impl IntoIterator<Item = OsString>) -> Result<Option<Args>, String> {
    let args: Vec<_> = args.into_iter().collect();
    let launcher = args.first().is_some_and(|s| s == LAUNCHER_FLAG);
    let words = &args[usize::from(launcher)..];
    let Some((cmd, rest)) = words.split_first() else {
        return parse(args).map(Some);
    };
    let open = |target| {
        Some(Args {
            launcher,
            targets: vec![target],
            ..Args::default()
        })
    };
    match cmd.to_str() {
        Some("help") if rest.is_empty() => parse(["--help".into()]).map(Some),
        Some("version") if rest.is_empty() => parse(["--version".into()]).map(Some),
        Some("config") if rest == ["path"] => {
            let path =
                plinth_config::config_path().ok_or_else(|| t!("cmd-cli-no-config").to_owned())?;
            println!("{}", path.display());
            Ok(None)
        }
        Some("open") => {
            let [path] = rest else { return Err(usage()) };
            let item = target(path.clone());
            if !fs::is_file(&item.path) && !fs::is_dir(&item.path) {
                return Err(t!(
                    "cmd-cli-missing-path",
                    path = item.path.display().to_string()
                ));
            }
            Ok(open(item))
        }
        Some("workspaces") => {
            let registry = WorkspaceRegistry::load();
            match rest {
                [] => {
                    for entry in registry.workspaces {
                        let mark = if registry.active.as_ref() == Some(&entry.id) {
                            "*"
                        } else {
                            " "
                        };
                        println!(
                            "{mark}\t{}\t{}\t{}",
                            entry.id,
                            entry.name,
                            entry.path.display()
                        );
                    }
                    Ok(None)
                }
                [key] => {
                    let key = key.to_str().ok_or_else(usage)?;
                    let mut named = registry.workspaces.iter().filter(|e| e.name == key);
                    let entry = registry
                        .workspaces
                        .iter()
                        .find(|e| e.id == key)
                        .or_else(|| {
                            let found = named.next()?;
                            named.next().is_none().then_some(found)
                        })
                        .ok_or_else(|| t!("cmd-cli-workspace-unknown", key = key))?;
                    if !fs::is_dir(&entry.path) {
                        return Err(t!(
                            "cmd-cli-missing-path",
                            path = entry.path.display().to_string()
                        ));
                    }
                    Ok(open(Target {
                        path: entry.path.clone(),
                        line: None,
                        col: None,
                    }))
                }
                _ => Err(usage()),
            }
        }
        Some("mv") => {
            let (dry_run, from, to) = match rest {
                [src, dst] => (false, src, dst),
                [flag, src, dst] if flag == "--dry-run" => (true, src, dst),
                [src, dst, flag] if flag == "--dry-run" => (true, src, dst),
                _ => return Err(usage()),
            };
            if [from, to]
                .iter()
                .any(|v| v.as_encoded_bytes().starts_with(b"-"))
            {
                return Err(usage());
            }
            move_note(Path::new(from), Path::new(to), dry_run)
                .map_err(|e| format!("plinth mv: {e}"))?;
            Ok(None)
        }
        Some("config") if !rest.is_empty() => Err(usage()),
        _ => parse(args).map(Some),
    }
}

// Do not follow even a dangling symlink or a symlinked directory. Recheck after scanning.
fn checked_path(layout: &WorkspaceLayout, input: &Path) -> io::Result<PathBuf> {
    let invalid = || {
        io::Error::new(
            ErrorKind::InvalidInput,
            t!("cmd-cli-invalid-path", path = input.display().to_string()),
        )
    };
    // 只解析根目录的别名（如 macOS 的 /tmp）。不能先 canonicalize 整条输入，
    // 否则工作区内部的符号链接会在逐层检查前被替换成真实目标。
    if input
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(invalid());
    }
    let relative = if !input.is_absolute() {
        input
    } else if let Ok(rel) = input.strip_prefix(layout.root()) {
        rel
    } else {
        let prefixes: Vec<_> = input.ancestors().skip(1).collect();
        let boundary = prefixes
            .into_iter()
            .rev()
            .find(|dir| canonicalize(dir).is_ok_and(|p| p == layout.root()))
            .ok_or_else(invalid)?;
        input.strip_prefix(boundary).map_err(|_| invalid())?
    };
    let rel = layout.normalize_relative(relative).ok_or_else(invalid)?;
    let mut path = layout.root().to_owned();
    for part in rel.split('/') {
        if part.eq_ignore_ascii_case(".git") {
            return Err(invalid());
        }
        #[cfg(windows)]
        if part.contains(':') || part.ends_with(['.', ' ']) {
            return Err(invalid());
        }
        let candidate = path.join(part);
        match fs::symlink_metadata(&candidate) {
            Ok(meta) if meta.is_symlink() => return Err(invalid()),
            Ok(_) => {
                // 链接匹配、移动和本机历史都必须使用磁盘上的实际大小写。
                let actual = canonicalize(&candidate)?;
                if actual.parent() != Some(path.as_path()) {
                    return Err(invalid());
                }
                path = actual;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => path = candidate,
            Err(e) => return Err(e),
        }
    }
    Ok(path)
}

fn move_note(src: &Path, dst: &Path, dry_run: bool) -> io::Result<()> {
    let layout = WorkspaceLayout::new(std::env::current_dir()?);
    let _lock =
        if dry_run {
            None
        } else {
            Some(layout.try_acquire_lock()?.ok_or_else(|| {
                io::Error::new(ErrorKind::WouldBlock, t!("workspace-save-locked"))
            })?)
        };
    let from = checked_path(&layout, src)?;
    if !fs::symlink_metadata(&from)?.is_file() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            t!("cmd-cli-invalid-path", path = src.display().to_string()),
        ));
    }
    let mut to = checked_path(&layout, dst)?;
    if fs::is_dir(&to) {
        to.push(from.file_name().ok_or(ErrorKind::InvalidInput)?);
    }
    if fs::symlink_metadata(&to).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    // 忽略文件的名称仍参与双链消歧，但不读取或改写这些文件的正文。
    let mut include = plinth_editor::search_filter(layout.root(), &[]);
    let (edits, report) = plan_links(
        layout.root(),
        &from,
        &to,
        false,
        |path| {
            path.strip_prefix(layout.root())
                .is_ok_and(|rel| include(rel, false))
        },
        disk_note,
    );
    if let Some(message) = report.warning(t!("workspace-links-incomplete")) {
        eprintln!("{message}");
    }
    for edit in &edits {
        let path = if edit.path == to { &from } else { &edit.path };
        if fs::symlink_metadata(checked_path(&layout, path)?)?.readonly {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                path.display().to_string(),
            ));
        }
    }
    let links: usize = edits.iter().map(|edit| edit.replacements).sum();
    if dry_run {
        println!("--dry-run {} -> {}\t{links}", from.display(), to.display());
        return Ok(());
    }

    let recheck = |path: &Path| {
        if checked_path(&layout, path)? != path {
            return Err(io::Error::from(ErrorKind::InvalidInput));
        }
        Ok(())
    };
    recheck(&to)?;
    fs::create_dir_all(to.parent().ok_or(ErrorKind::InvalidInput)?)?;
    recheck(&from)?;
    recheck(&to)?;
    fs::rename_no_replace(&from, &to)?;

    let history_root = plinth_config::files::local_history_dir();
    if let Some(root) = history_root.as_deref()
        && let Err(error) = plinth_config::local_history::relocate(root, &from, &to)
    {
        eprintln!(
            "{}",
            t!(
                "workspace-local-history-move-failed",
                error = error.to_string()
            )
        );
    }
    // A plain move in an untracked folder must not initialize history or
    // take its lock. Existing bindings still follow the move without backlinks.
    let needs_history = !edits.is_empty()
        || plinth_config::files::history_dir()
            .is_some_and(|dir| fs::is_dir(dir.join("workspaces").join(layout.workspace_id())));
    let history = crate::app::workspace::note_io::BatchHistory::open(
        needs_history.then_some(layout.root()),
        None,
    );
    if let Err(error) = history.relocated(&from, &to) {
        eprintln!(
            "{}",
            t!(
                "workspace-local-history-move-failed",
                error = error.to_string()
            )
        );
    }
    let mut failed = false;
    for edit in edits {
        if let Err(error) = edit.write_if_unchanged(&history, recheck) {
            eprintln!("{}: {error}", edit.path.display());
            failed = true;
        }
    }
    if failed {
        return Err(io::Error::other(t!("cmd-cli-moved-partial")));
    }
    println!("{} -> {}\t{links}", from.display(), to.display());
    Ok(())
}

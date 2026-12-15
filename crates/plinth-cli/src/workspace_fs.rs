//! Workspace path confinement and regular-file I/O guards for `plinth-cli`.
//!
//! Resolves symlinks across both existing and nonexistent path components so relative symlinks,
//! symlinked parent directories, dangling symlinks, and symlink loops cannot escape the canonical
//! workspace root or touch `.plinth/`. Also rejects non-regular files (such as FIFOs, sockets,
//! devices, and directories) before opening them so CLI commands never block indefinitely.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use plinth_config::WorkspaceLayout;
use plinth_config::files::canonicalize;

use crate::commands::{CliError, Result};
use crate::disk::write_document_atomic;

/// Maximum number of symbolic link expansions allowed while resolving a single path.
const MAX_SYMLINK_HOPS: usize = 40;

#[derive(Debug)]
enum PathStep {
    Prefix(OsString),
    RootDir,
    ParentDir,
    Normal(OsString),
}

fn push_components_front(queue: &mut VecDeque<PathStep>, path: &Path) {
    let steps: Vec<PathStep> = path
        .components()
        .filter_map(|component| match component {
            Component::Prefix(prefix) => Some(PathStep::Prefix(prefix.as_os_str().to_os_string())),
            Component::RootDir => Some(PathStep::RootDir),
            Component::CurDir => None,
            Component::ParentDir => Some(PathStep::ParentDir),
            Component::Normal(part) => Some(PathStep::Normal(part.to_os_string())),
        })
        .collect();
    for step in steps.into_iter().rev() {
        queue.push_front(step);
    }
}

/// Keep only the drive or UNC prefix of `path` (used on Windows when a symlink target starts with
/// `RootDir` without a prefix).
fn prefix_only(path: &Path) -> PathBuf {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => PathBuf::from(prefix.as_os_str()),
        _ => PathBuf::new(),
    }
}

/// Canonicalize the deepest existing directory ancestor of `path` and reattach the remaining
/// suffix.
///
/// Because every symlink component has already been expanded, canonicalizing only an existing
/// directory ancestor normalizes OS-specific differences (Windows 8.3 short names, drive-letter
/// casing, `\\?\` prefixes, or macOS `/var` -> `/private/var`) without touching non-regular files.
fn canonicalize_existing_dir_ancestor(path: &Path) -> PathBuf {
    let mut current = path;
    let mut tail: Vec<OsString> = Vec::new();

    loop {
        if let Ok(meta) = std::fs::symlink_metadata(current)
            && meta.file_type().is_dir()
            && let Ok(canon) = canonicalize(current)
        {
            let mut out = canon;
            for part in tail.into_iter().rev() {
                out.push(part);
            }
            return out;
        }
        let Some(name) = current.file_name() else {
            return path.to_path_buf();
        };
        tail.push(name.to_os_string());
        let Some(parent) = current.parent() else {
            return path.to_path_buf();
        };
        current = parent;
    }
}

/// Expand all symbolic links along `path`, including dangling symlinks and paths with nonexistent
/// trailing components.
pub fn resolve_real_path(path: &Path) -> io::Result<PathBuf> {
    let mut queue = VecDeque::new();
    push_components_front(&mut queue, path);
    let mut resolved = PathBuf::new();
    let mut hops = 0usize;

    while let Some(step) = queue.pop_front() {
        match step {
            PathStep::Prefix(prefix) => {
                resolved.clear();
                resolved.push(prefix);
            }
            PathStep::RootDir => {
                resolved.push(std::path::MAIN_SEPARATOR_STR);
            }
            PathStep::ParentDir => {
                resolved.pop();
            }
            PathStep::Normal(seg) => {
                let candidate = resolved.join(&seg);
                match std::fs::symlink_metadata(&candidate) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        hops += 1;
                        if hops > MAX_SYMLINK_HOPS {
                            return Err(io::Error::new(
                                ErrorKind::InvalidInput,
                                "too many levels of symbolic links",
                            ));
                        }
                        let target = std::fs::read_link(&candidate)?;
                        let has_prefix =
                            matches!(target.components().next(), Some(Component::Prefix(_)));
                        if has_prefix {
                            resolved.clear();
                        } else if target.has_root() {
                            resolved = prefix_only(&resolved);
                        }
                        push_components_front(&mut queue, &target);
                    }
                    Ok(_) => resolved = candidate,
                    Err(err)
                        if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
                    {
                        resolved = candidate;
                    }
                    Err(err) => return Err(err),
                }
            }
        }
    }

    Ok(canonicalize_existing_dir_ancestor(&resolved))
}

/// Join a normalized slash-separated relative path onto `root`.
pub fn join_normalized(root: &Path, norm: &str) -> PathBuf {
    norm.split('/')
        .fold(root.to_path_buf(), |acc, seg| acc.join(seg))
}

/// Resolve a user-supplied workspace file path and enforce workspace confinement against the real
/// filesystem path.
pub fn resolve_workspace_file(layout: &WorkspaceLayout, raw: &str) -> Result<(String, PathBuf)> {
    if raw.is_empty() || raw.contains('\0') {
        return Err(CliError::usage(format!(
            "路径不在工作区内或不受支持：{raw}"
        )));
    }
    let input = Path::new(raw);
    let candidate = if input.is_absolute() {
        input.to_path_buf()
    } else {
        let lexical = layout
            .normalize_relative(input)
            .ok_or_else(|| CliError::usage(format!("路径不在工作区内或不受支持：{raw}")))?;
        join_normalized(layout.root(), &lexical)
    };

    let real_path = resolve_real_path(&candidate).map_err(|err| {
        if err.kind() == ErrorKind::InvalidInput {
            CliError::usage(format!("路径不在工作区内或不受支持：{raw}"))
        } else {
            CliError::io(err)
        }
    })?;
    let norm = layout
        .normalize_relative(&real_path)
        .ok_or_else(|| CliError::usage(format!("路径不在工作区内或不受支持：{raw}")))?;
    Ok((norm, real_path))
}

/// Resolve a workspace subdirectory for `plinth-cli ls [SUBDIR]` while preventing symlink escapes.
pub fn resolve_workspace_dir(layout: &WorkspaceLayout, raw: &str) -> Result<(String, PathBuf)> {
    let (norm, real_path) = resolve_workspace_file(layout, raw)?;
    match std::fs::metadata(&real_path) {
        Ok(meta) if meta.file_type().is_dir() => Ok((norm, real_path)),
        Ok(_) => Err(CliError::not_found(format!("目录不存在：{norm}"))),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            Err(CliError::not_found(format!("目录不存在：{norm}")))
        }
        Err(err) => Err(CliError::io(err)),
    }
}

fn unsupported_file_type(display_name: &str) -> CliError {
    CliError::io(io::Error::new(
        ErrorKind::InvalidInput,
        format!("unsupported file type: {display_name}"),
    ))
}

/// Read an existing regular UTF-8 file, rejecting non-regular files (such as FIFOs, sockets,
/// devices, and directories) before opening them.
pub fn read_regular_utf8(path: &Path, display_name: &str) -> Result<String> {
    match read_optional_regular_utf8(path, display_name)? {
        Some(text) => Ok(text),
        None => Err(CliError::not_found(format!("文件不存在：{display_name}"))),
    }
}

/// Read an optional regular UTF-8 file, returning `Ok(None)` when absent and rejecting non-regular
/// files before opening them.
pub fn read_optional_regular_utf8(path: &Path, display_name: &str) -> Result<Option<String>> {
    match std::fs::metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => return Err(unsupported_file_type(display_name)),
        Ok(_) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(CliError::io(err)),
    }

    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(CliError::io(err)),
    };
    let meta = file.metadata().map_err(CliError::io)?;
    if !meta.file_type().is_file() {
        return Err(unsupported_file_type(display_name));
    }

    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(CliError::io)?;
    let text = String::from_utf8(bytes)
        .map_err(|err| CliError::io(io::Error::new(ErrorKind::InvalidData, err)))?;
    Ok(Some(text))
}

/// Create any missing parent directories beneath `layout.root()` one segment at a time without
/// traversing newly introduced symlinks.
fn ensure_confined_parents(layout: &WorkspaceLayout, target: &Path, raw: &str) -> Result<()> {
    let Some(parent) = target.parent() else {
        return Err(CliError::usage(format!(
            "路径不在工作区内或不受支持：{raw}"
        )));
    };
    let rel = parent
        .strip_prefix(layout.root())
        .map_err(|_| CliError::usage(format!("路径不在工作区内或不受支持：{raw}")))?;

    let mut current = layout.root().to_path_buf();
    for component in rel.components() {
        let Component::Normal(seg) = component else {
            return Err(CliError::usage(format!(
                "路径不在工作区内或不受支持：{raw}"
            )));
        };
        current.push(seg);
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(CliError::usage(format!(
                    "路径不在工作区内或不受支持：{raw}"
                )));
            }
            Ok(meta) if meta.file_type().is_dir() => {}
            Ok(_) => {
                return Err(CliError::io(io::Error::new(
                    ErrorKind::AlreadyExists,
                    format!("parent path is not a directory: {}", current.display()),
                )));
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {
                std::fs::create_dir(&current).map_err(CliError::io)?;
            }
            Err(err) => return Err(CliError::io(err)),
        }
    }
    Ok(())
}

/// A move can scan many notes while a different editor writes to the same workspace.
/// Only replace the regular file we scanned, never recreate a missing reference.
pub fn rewrite_confined_note(
    layout: &WorkspaceLayout,
    name: &str,
    path: &Path,
    original: &str,
    replacement: &str,
) -> Result<bool> {
    let unchanged = || {
        resolve_workspace_file(layout, name).is_ok_and(|(_, verified)| verified == path)
            && std::fs::symlink_metadata(path)
                .is_ok_and(|m| m.is_file() && m.len() == original.len() as u64)
            && read_regular_utf8(path, name).is_ok_and(|current| current == original)
    };
    if !unchanged() {
        return Ok(false);
    }
    ensure_confined_parents(layout, path, name)?;
    crate::disk::ensure_writable(path, name).map_err(CliError::io)?;
    plinth_config::files::write_atomic_bytes_if(path, replacement.as_bytes(), unchanged)
        .map_err(CliError::io)
}

/// Re-verify workspace confinement and file type immediately before writing `bytes` atomically.
pub fn write_confined_bytes(
    layout: &WorkspaceLayout,
    raw: &str,
    expected_disk_path: &Path,
    display_name: &str,
    bytes: &[u8],
) -> Result<()> {
    let (_, verified_path) = resolve_workspace_file(layout, raw)?;
    if verified_path != expected_disk_path {
        return Err(CliError::usage(format!(
            "路径不在工作区内或不受支持：{raw}"
        )));
    }
    match std::fs::symlink_metadata(&verified_path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(CliError::usage(format!(
                "路径不在工作区内或不受支持：{raw}"
            )));
        }
        Ok(meta) if !meta.file_type().is_file() => {
            return Err(unsupported_file_type(display_name));
        }
        Ok(_) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(CliError::io(err)),
    }

    ensure_confined_parents(layout, &verified_path, raw)?;
    write_document_atomic(&verified_path, display_name, bytes).map_err(CliError::io)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("plinth-cli-wsfs-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_move_skips_stale_or_deleted_references() {
        let dir = temp_workspace("stale-links");
        let layout = WorkspaceLayout::new(&dir);
        let path = layout.root().join("ref.md");
        let apply =
            || rewrite_confined_note(&layout, "ref.md", &path, "A [[old]]", "A [[new]]").unwrap();
        std::fs::write(&path, "B [[old]]").unwrap();
        assert!(!apply());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "B [[old]]");
        std::fs::remove_file(&path).unwrap();
        assert!(!apply());
        assert!(!path.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resolves_confined_paths_and_rejects_escapes() {
        let ws = temp_workspace("resolve");
        std::fs::create_dir_all(ws.join("notes")).unwrap();
        let layout = WorkspaceLayout::new(&ws);

        let (norm, disk) = resolve_workspace_file(&layout, "notes/new/doc.md").unwrap();
        assert_eq!(norm, "notes/new/doc.md");
        assert_eq!(disk, layout.root().join("notes").join("new").join("doc.md"));

        let abs = ws.join("notes").join("abs.md");
        let (abs_norm, abs_disk) = resolve_workspace_file(&layout, abs.to_str().unwrap()).unwrap();
        assert_eq!(abs_norm, "notes/abs.md");
        assert_eq!(abs_disk, layout.root().join("notes").join("abs.md"));

        for bad in [
            "",
            ".",
            "../outside.md",
            "notes/../../out.md",
            ".plinth/a.md",
        ] {
            assert!(resolve_workspace_file(&layout, bad).is_err(), "{bad}");
        }

        let _ = std::fs::remove_dir_all(&ws);
    }
}

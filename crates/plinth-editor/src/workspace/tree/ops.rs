//! 文件树在磁盘上的创建、改名、移动、复制与目录枚举操作。

use std::io;
use std::path::{Path, PathBuf};

use plinth_i18n::t;

use super::{DirEntry, EntryKind, HIDDEN, natural_cmp};
use crate::tools::copying::{self, Copying};

/// 在工作区 `root` 的 `dir` 目录中新建文件或目录 `name`，返回新建后的完整路径。
///
/// 只访问磁盘、不改文件树，可以在后台线程上调用；完成后把路径交给 [`super::Workspace::created`]。
///
/// # Errors
///
/// 同 [`super::Workspace::create`]。
pub fn create_at(
    root: &Path,
    dir: &Path,
    name: &str,
    kind: EntryKind,
    contents: &[u8],
) -> io::Result<PathBuf> {
    let name = name.trim().trim_matches('/');
    let invalid = name.is_empty()
        || name.contains(['\\', '\0'])
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || Path::new(name)
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)));

    if invalid || !dir.starts_with(root) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            t!("workspace-tree-invalid-name"),
        ));
    }

    let path = dir.join(name);

    if plinth_backend::fs::exists(&path) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            t!("workspace-tree-name-taken"),
        ));
    }

    match kind {
        EntryKind::Dir => plinth_backend::fs::create_dir_all(&path)?,
        EntryKind::File => {
            if let Some(parent) = path.parent() {
                plinth_backend::fs::create_dir_all(parent)?;
            }
            plinth_backend::fs::create_new(&path, contents)?;
        }
    }
    Ok(path)
}

/// 把工作区 `root` 中的 `path` 改名为同一目录下的 `name`，返回新路径；规则见
/// [`super::Workspace::rename`]。名字没有变化时不访问磁盘，返回原路径。
///
/// 只访问磁盘、不改文件树，可以在后台线程上调用；完成后把两个路径交给
/// [`super::Workspace::relocated`]。
///
/// # Errors
///
/// 同 [`super::Workspace::rename`]。
pub fn rename_at(root: &Path, path: &Path, name: &str) -> io::Result<PathBuf> {
    let name = name.trim();
    let mut comps = Path::new(name).components();
    let single_normal =
        matches!(comps.next(), Some(std::path::Component::Normal(_))) && comps.next().is_none();
    let invalid = name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', '\0'])
        || !single_normal;

    if invalid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            t!("workspace-tree-invalid-name"),
        ));
    }
    if path == root || !path.starts_with(root) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            t!("workspace-tree-cannot-rename"),
        ));
    }

    let target = path.parent().unwrap_or(root).join(name);
    if target == path {
        return Ok(target);
    }

    let case_only = occupied(&target) && same_entry(path, &target);
    if occupied(&target) && !case_only {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            t!("workspace-tree-name-taken"),
        ));
    }

    if case_only {
        rename_case(path, &target)?;
    } else {
        plinth_backend::fs::rename_no_replace(path, &target)?;
    }
    Ok(target)
}

/// 把 `path` 移动到工作区 `root` 里的目录 `dir` 中，名字不变，返回新路径；规则见
/// [`super::Workspace::move_into`]。已在该目录中时不访问磁盘，返回原路径。
///
/// 只访问磁盘、不改文件树，可以在后台线程上调用；完成后把两个路径交给
/// [`super::Workspace::relocated`]。
///
/// # Errors
///
/// 同 [`super::Workspace::move_into`]。
pub fn move_at(root: &Path, path: &Path, dir: &Path) -> io::Result<PathBuf> {
    let invalid = |reason| Err(io::Error::new(io::ErrorKind::InvalidInput, reason));
    if path == root || !dir.starts_with(root) {
        return invalid(t!("workspace-tree-cannot-move"));
    }
    if dir.starts_with(path) {
        return invalid(t!("workspace-tree-move-into-itself"));
    }
    let Some(name) = path.file_name() else {
        return invalid(t!("workspace-tree-cannot-move"));
    };

    let target = dir.join(name);
    if target == path {
        return Ok(target);
    }
    if occupied(&target) {
        let dir_name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
        let message = t!("workspace-tree-name-taken-in", folder = dir_name);
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, message));
    }

    plinth_backend::fs::rename_no_replace(path, &target)?;
    Ok(target)
}

/// 只改大小写的改名：先改成同一目录下的临时名字，再改成 `target`。
///
/// 不区分大小写的文件系统上，有的环境（部分网络位置、Wine）把只改大小写的改名当作改成自己，
/// 名字不变也不报错。临时名字换不成 `target` 时改回原来的名字。
fn rename_case(path: &Path, target: &Path) -> io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    let temp = path.with_file_name(format!(".{name}.{}.rename", crate::process_id()));
    plinth_backend::fs::rename_no_replace(path, &temp)?;
    if let Err(e) = plinth_backend::fs::rename_no_replace(&temp, target) {
        if let Err(rollback) = plinth_backend::fs::rename_no_replace(&temp, path) {
            return Err(io::Error::new(
                e.kind(),
                format!("{e} ({rollback}, {})", temp.display()),
            ));
        }
        return Err(e);
    }
    Ok(())
}

/// 是否 `path` 上已有任何条目。
///
/// 失效的符号链接也算：`fs::rename` 会覆盖它。
fn occupied(path: &Path) -> bool {
    plinth_backend::fs::symlink_metadata(path).is_ok()
}

/// 把工作区 `root` 外（或内）的文件或目录 `source` 复制进 `root` 里的目录 `dir`，返回副本的路径。
///
/// 目录连同其中的内容一起复制，符号链接复制为链接本身；`dir` 中已有同名项时不覆盖，副本改名为
/// 「名字 2.扩展名」「名字 3.扩展名」等。进度记入 `copying`，经它可以取消。只访问磁盘、不改
/// 文件树，可以在后台线程上调用。
///
/// # Errors
///
/// `dir` 不在工作区内或复制进 `source` 内时返回 `InvalidInput`，被取消时返回 `Interrupted`
/// （已复制出的部分随之删除），其余返回 `std::io::Error`。
pub fn copy_entry(
    root: &Path,
    source: &Path,
    dir: &Path,
    copying: &Copying,
) -> io::Result<PathBuf> {
    let invalid = |reason| Err(io::Error::new(io::ErrorKind::InvalidInput, reason));
    if !dir.starts_with(root) {
        return invalid(t!("workspace-tree-target-outside"));
    }
    if dir.starts_with(source) {
        return invalid(t!("workspace-tree-copy-into-itself"));
    }
    let Some(name) = source.file_name() else {
        return invalid(t!("workspace-tree-cannot-copy"));
    };
    let target = free_name(dir, Path::new(name));
    let links: copying::Links = |from, to| plinth_backend::fs::copy_symlink(from, to);
    copying::copy_item(source, &target, links, copying)?;
    Ok(target)
}

/// 返回目录 `dir` 中名为 `name` 的一项的路径；已被占用时依次改为「名字 2.扩展名」「名字 3.扩展
/// 名」……，直到找到未被占用的名字。
///
/// 以 `.` 开头、没有扩展名的名字（`.env`）整个当作名字。
fn free_name(dir: &Path, name: &Path) -> PathBuf {
    let first = dir.join(name);
    if !occupied(&first) {
        return first;
    }
    let stem = name
        .file_stem()
        .unwrap_or(name.as_os_str())
        .to_string_lossy();
    let ext = name
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()));
    (2..)
        .map(|n| dir.join(format!("{stem} {n}{}", ext.as_deref().unwrap_or(""))))
        .find(|p| !occupied(p))
        .expect("总能找到没被占用的名字")
}

/// 是否两个路径指向磁盘上的同一项：不区分大小写的文件系统上，`a` 和 `A` 就是同一项。
///
/// 区分大小写的文件系统上它们是两个文件，把其中一个改成另一个的名字会覆盖对方。
#[cfg(unix)]
fn same_entry(a: &Path, b: &Path) -> bool {
    let identity = |path: &Path| {
        let unix = plinth_backend::fs::symlink_metadata(path).ok()?.unix?;
        Some((unix.dev, unix.ino))
    };
    identity(a).is_some_and(|a| Some(a) == identity(b))
}

/// 是否两个路径指向同一项：非 Unix 平台（即 Windows）按文件系统不区分大小写处理，
/// 名字只有大小写不同的两个路径视为同一项。
#[cfg(not(unix))]
fn same_entry(a: &Path, b: &Path) -> bool {
    let lower = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    a.parent() == b.parent() && lower(a) == lower(b)
}

/// 读取目录的直接子项：跳过 `HIDDEN` 中的名字，目录在前，同类按名字自然排序（见
/// [`natural_cmp`]）。
///
/// # Errors
///
/// 目录不存在或没有读权限时返回对应的 `std::io::Error`。
pub fn list_dir(dir: &Path) -> io::Result<Vec<DirEntry>> {
    read_entries(dir, false)
}

/// 文件树缓存完整的直接子项，显示策略在拍平时应用；其他目录列表仍略过系统项。
pub(super) fn read_entries(dir: &Path, include_system: bool) -> io::Result<Vec<DirEntry>> {
    let mut children: Vec<DirEntry> = plinth_backend::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.name.to_string_lossy().into_owned();

            if !include_system && HIDDEN.contains(&name.as_str()) {
                return None;
            }

            let path = entry.path();
            // 只有符号链接需要再调用一次 `stat`，判断它指向的是否为目录。
            let symlink = entry.kind.is_symlink();
            let is_dir = if symlink {
                plinth_backend::fs::is_dir(&path)
            } else {
                entry.kind.is_dir()
            };
            let kind = if is_dir {
                EntryKind::Dir
            } else {
                EntryKind::File
            };
            Some(DirEntry {
                path,
                name,
                kind,
                symlink,
                metadata: Default::default(),
            })
        })
        .collect();

    children.sort_by(|a, b| {
        (a.kind != EntryKind::Dir)
            .cmp(&(b.kind != EntryKind::Dir))
            .then_with(|| natural_cmp(&a.name, &b.name))
    });
    Ok(children)
}

#[test]
fn case_rename_never_overwrites_a_late_destination() {
    let dir = crate::test_util::scratch("case-rename");
    let source = dir.join("old");
    let target = dir.join("late");
    std::fs::write(&source, "source").unwrap();
    let temp = dir.join(format!(".old.{}.rename", crate::process_id()));
    std::fs::write(&temp, "unrelated").unwrap();
    assert!(rename_case(&source, &target).is_err());
    assert_eq!(std::fs::read(&temp).unwrap(), b"unrelated");
    assert!(source.exists());
    std::fs::remove_file(&temp).unwrap();
    std::fs::write(&target, "other").unwrap();
    assert_eq!(
        rename_case(&source, &target).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read_to_string(source).unwrap(), "source");
    assert_eq!(std::fs::read_to_string(target).unwrap(), "other");
    std::fs::remove_dir_all(dir).unwrap();
}

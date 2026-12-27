//! 将本地主题包安装或移除出本机主题目录。

#![allow(
    clippy::disallowed_methods,
    reason = "theme installation only operates on local packages"
)]

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use plinth_i18n::t;

/// 安装、替换或移除本地主题包时的结构化错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InstallError {
    /// 选择的路径既不是目录也不是 `theme.toml`。
    SelectPackage,
    /// `theme.toml` 缺少父目录。
    MissingPackageDir,
    /// 非法或保留的主题 ID。
    InvalidId(String),
    /// 不允许移除内置或非法的主题 ID。
    CannotRemove(String),
    /// 目标路径存在但不是常规主题包目录（例如文件或符号链接）。
    NotPackageDir(String),
    /// 目标主题目录已存在。
    AlreadyExists(String),
    /// 未找到应用主题目录。
    ThemeDirNotFound,
    /// 主题清单或包校验失败。
    Validation(String),
    /// 文件系统 I/O 错误。
    Io(String),
}

impl InstallError {
    /// 返回面向界面展示的本地化错误文案。
    pub(crate) fn message(&self) -> String {
        match self {
            Self::SelectPackage => t!("settings-theme-error-select-package").to_owned(),
            Self::MissingPackageDir => t!("settings-theme-error-missing-dir").to_owned(),
            Self::InvalidId(id) => t!("settings-theme-error-invalid-id", id = id.as_str()),
            Self::CannotRemove(id) => t!("settings-theme-error-cannot-remove", id = id.as_str()),
            Self::NotPackageDir(id) => t!("settings-theme-error-not-package-dir", id = id.as_str()),
            Self::AlreadyExists(id) => t!("settings-theme-error-already-exists", id = id.as_str()),
            Self::ThemeDirNotFound => t!("settings-theme-error-dir-not-found").to_owned(),
            Self::Validation(msg) | Self::Io(msg) => msg.clone(),
        }
    }
}

pub(crate) fn local(path: &Path, root: &Path) -> Result<String, InstallError> {
    local_with_mode(path, root, None)
}

pub(crate) fn local_replace(
    path: &Path,
    root: &Path,
    expected: &str,
) -> Result<String, InstallError> {
    local_with_mode(path, root, Some(expected))
}

fn local_with_mode(
    path: &Path,
    root: &Path,
    replace: Option<&str>,
) -> Result<String, InstallError> {
    let metadata = fs::symlink_metadata(path).map_err(|e| InstallError::Io(e.to_string()))?;
    let source = if metadata.is_dir() {
        path
    } else if metadata.is_file()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
    {
        const LIMIT: u64 = 20 * 1024 * 1024;
        let mut text = String::new();
        fs::File::open(path)
            .and_then(|file| file.take(LIMIT + 1).read_to_string(&mut text))
            .map_err(|e| InstallError::Io(e.to_string()))?;
        if text.len() as u64 > LIMIT {
            return Err(InstallError::Validation(
                "theme.toml exceeds 20 MiB".to_owned(),
            ));
        }
        let id = plinth_theme::parse_manifest(&text)
            .and_then(plinth_theme::resolve_theme)
            .map_err(|e| InstallError::Validation(e.to_string()))?
            .meta
            .id;
        if !plinth_theme::installable_id(&id) || !plinth_theme::valid_id(&id) {
            return Err(InstallError::InvalidId(id));
        }
        let parent = path.parent().ok_or(InstallError::MissingPackageDir)?;
        // A download is a single manifest. Only an ID-named package owns its siblings.
        if path.file_name().is_none_or(|name| name != "theme.toml")
            || parent.file_name().and_then(|s| s.to_str()) != Some(&id)
        {
            install(root, &id, replace, |staged| {
                fs::write(staged.join("theme.toml"), text)
            })?;
            return Ok(id);
        }
        parent
    } else {
        return Err(InstallError::SelectPackage);
    };
    let (theme, report) = plinth_theme::load_dir(source);
    let id = theme
        .ok_or_else(|| InstallError::Validation(report.errors.join("\n")))?
        .meta
        .id;
    let mut budget = 20 * 1024 * 1024;
    let mut entries = 0;
    install(root, &id, replace, |destination| {
        copy_package(source, destination, &mut budget, 0, &mut entries)
    })?;
    Ok(id)
}

/// 将内存生成的主题清单 TOML 安装到本地主题目录 `themes/<id>/theme.toml`。
pub(crate) fn from_toml(id: &str, source: &str, root: &Path) -> Result<String, InstallError> {
    if !plinth_theme::valid_id(id) || !plinth_theme::installable_id(id) {
        return Err(InstallError::InvalidId(id.to_owned()));
    }
    install(root, id, None, |staged| {
        fs::write(staged.join("theme.toml"), source)
    })?;
    Ok(id.to_owned())
}

/// 写入或原子更新本地自定义主题目录 `themes/<id>/theme.toml`。
pub(crate) fn upsert_toml(id: &str, source: &str, root: &Path) -> Result<String, String> {
    use std::io::ErrorKind;

    if !plinth_theme::valid_id(id) || !plinth_theme::installable_id(id) {
        return Err(format!("Invalid custom theme id {id}."));
    }
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let destination = root.join(id);
    if !destination.exists() {
        return from_toml(id, source, root).map_err(|e| e.message());
    }
    let meta = fs::symlink_metadata(&destination).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!("{id} is not a theme package directory."));
    }
    let staged_root = root.join(format!(".upsert-{}-{}", std::process::id(), id));
    let _ = fs::remove_dir_all(&staged_root);
    let staged = staged_root.join(id);
    let result = (|| {
        fs::create_dir_all(&staged).map_err(|e| e.to_string())?;
        fs::write(staged.join("theme.toml"), source).map_err(|e| e.to_string())?;
        let (_, diagnostics) = plinth_theme::load_dir(&staged);
        if !diagnostics.passed() {
            return Err(diagnostics.errors.join("\n"));
        }
        // 保留既有附带字体或封面文件，仅替换经过校验的 `theme.toml`。
        let target_toml = destination.join("theme.toml");
        match fs::symlink_metadata(&target_toml) {
            Ok(info) if info.file_type().is_symlink() => {
                return Err("theme.toml must not be a symbolic link".to_owned());
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        fs::write(&target_toml, source).map_err(|e| e.to_string())
    })();
    let _ = fs::remove_dir_all(&staged_root);
    result.map(|()| id.to_owned())
}

pub(crate) fn remove(id: &str, root: &Path) -> Result<(), InstallError> {
    if !plinth_theme::valid_id(id) || !plinth_theme::installable_id(id) {
        return Err(InstallError::CannotRemove(id.to_owned()));
    }
    let target = root.join(id);
    let metadata = fs::symlink_metadata(&target).map_err(|e| InstallError::Io(e.to_string()))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(InstallError::NotPackageDir(id.to_owned()));
    }
    fs::remove_dir_all(&target).map_err(|e| InstallError::Io(e.to_string()))
}

fn check_existing_destination(
    destination: &Path,
    id: &str,
    replace: bool,
) -> Result<bool, InstallError> {
    use std::io::ErrorKind;

    match fs::symlink_metadata(destination) {
        Ok(meta) => {
            if !replace {
                return Err(InstallError::AlreadyExists(id.to_owned()));
            }
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(InstallError::NotPackageDir(id.to_owned()));
            }
            Ok(true)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(InstallError::Io(e.to_string())),
    }
}

fn install(
    root: &Path,
    id: &str,
    replace: Option<&str>,
    write: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), InstallError> {
    use std::io::ErrorKind;

    if replace.is_some_and(|expected| expected != id) {
        return Err(InstallError::Validation(
            t!("settings-theme-import-changed").to_owned(),
        ));
    }
    let replace = replace.is_some();
    fs::create_dir_all(root).map_err(|e| InstallError::Io(e.to_string()))?;
    let destination = root.join(id);
    check_existing_destination(&destination, id, replace)?;

    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temporary = loop {
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        let candidate = root.join(format!(".install-{}-{index}", std::process::id()));
        match fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(InstallError::Io(e.to_string())),
        }
    };
    let staged = temporary.join(id);
    let mut keep_backup = false;
    let result = (|| {
        fs::create_dir(&staged).map_err(|e| InstallError::Io(e.to_string()))?;
        write(&staged).map_err(|e| InstallError::Io(e.to_string()))?;
        let (_, diagnostics) = plinth_theme::load_dir(&staged);
        if !diagnostics.passed() {
            return Err(InstallError::Validation(diagnostics.errors.join("\n")));
        }
        if check_existing_destination(&destination, id, replace)? {
            let backup = temporary.join(".backup");
            plinth_backend::fs::rename_no_replace(&destination, &backup)
                .map_err(|e| InstallError::Io(e.to_string()))?;
            if let Err(err) = plinth_backend::fs::rename_no_replace(&staged, &destination) {
                if let Err(rollback) = plinth_backend::fs::rename_no_replace(&backup, &destination)
                {
                    keep_backup = true;
                    return Err(InstallError::Io(format!(
                        "{err} ({rollback}, {})",
                        backup.display()
                    )));
                }
                return Err(InstallError::Io(err.to_string()));
            }
            Ok(())
        } else {
            plinth_backend::fs::rename_no_replace(&staged, &destination)
                .map_err(|e| InstallError::Io(e.to_string()))
        }
    })();
    if !keep_backup {
        let _ = fs::remove_dir_all(temporary);
    }
    result
}

fn copy_package(
    source: &Path,
    destination: &Path,
    remaining: &mut u64,
    depth: usize,
    entries: &mut usize,
) -> std::io::Result<()> {
    const MAX_COPY_DEPTH: usize = 8;
    const MAX_COPY_ENTRIES: usize = 256;
    let invalid = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid theme package entry",
        )
    };
    if depth > MAX_COPY_DEPTH || !fs::symlink_metadata(source)?.is_dir() {
        return Err(invalid());
    }
    for entry in fs::read_dir(source)? {
        *entries += 1;
        if *entries > MAX_COPY_ENTRIES {
            return Err(invalid());
        }
        let entry = entry?;
        let kind = entry.file_type()?;
        let to = destination.join(entry.file_name());
        if kind.is_dir() {
            fs::create_dir(&to)?;
            copy_package(&entry.path(), &to, remaining, depth + 1, entries)?;
        } else if kind.is_file() {
            let file = fs::File::open(entry.path())?;
            let mut output = fs::File::create(to)?;
            let copied = std::io::copy(&mut file.take(*remaining + 1), &mut output)?;
            *remaining = remaining.checked_sub(copied).ok_or_else(invalid)?;
            output.flush()?;
        } else {
            return Err(invalid());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("plinth-theme-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn standalone_theme_import_only_copies_the_download() {
        let root = temp_root("download");
        let downloads = root.join("Downloads");
        let target = root.join("target");
        fs::create_dir_all(&downloads).unwrap();
        let manifest = downloads.join("theme (1).toml");
        let toml = include_str!("../../../plinth-theme/testdata/plinth.han/theme.toml");
        fs::write(&manifest, toml).unwrap();
        fs::write(downloads.join("unrelated.txt"), "unrelated").unwrap();
        let id = local(&manifest, &target).unwrap();
        let package = target.join(&id);
        assert_eq!(
            fs::read_to_string(package.join("theme.toml")).unwrap(),
            toml
        );
        assert_eq!(fs::read_dir(&package).unwrap().count(), 1);
        assert_eq!(
            local(&manifest, &target),
            Err(InstallError::AlreadyExists(id))
        );
        assert!(local_replace(&manifest, &target, "another.theme").is_err());
        fs::write(&manifest, "invalid!").unwrap();
        assert!(local_replace(&manifest, &target, "plinth.han").is_err());
        assert_eq!(
            fs::read_to_string(package.join("theme.toml")).unwrap(),
            toml
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_install_and_remove_validate_and_refuse_existing_ids() {
        let root = temp_root("install");
        let source = root.join("source/plinth.han");
        let target = root.join("target");
        fs::create_dir_all(&source).unwrap();
        let manifest = source.join("theme.toml");
        fs::write(
            &manifest,
            include_str!("../../../plinth-theme/testdata/plinth.han/theme.toml"),
        )
        .unwrap();
        let id = local(&manifest, &target).unwrap();
        assert_eq!(id, "plinth.han");
        assert!(plinth_theme::load_dir(&target.join(&id)).1.passed());
        assert_eq!(
            local(&manifest, &target),
            Err(InstallError::AlreadyExists("plinth.han".to_owned()))
        );
        assert!(
            fs::read_dir(&target)
                .unwrap()
                .all(|entry| entry.unwrap().file_name() == id.as_str())
        );
        remove(&id, &target).unwrap();
        assert!(!target.join(&id).exists());
        assert_eq!(
            remove("plinth.day", &target),
            Err(InstallError::CannotRemove("plinth.day".to_owned()))
        );

        let generated =
            plinth_theme::generator::randomize(7, false, &Default::default(), None, &[])
                .to_toml("custom.mix-0007", "Day Pine");
        let installed_id = from_toml("custom.mix-0007", &generated, &target).unwrap();
        assert_eq!(installed_id, "custom.mix-0007");
        assert!(
            plinth_theme::load_dir(&target.join(&installed_id))
                .1
                .passed()
        );
        assert_eq!(
            from_toml("plinth.reserved", &generated, &target),
            Err(InstallError::InvalidId("plinth.reserved".to_owned()))
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_replace_swaps_valid_packages_and_preserves_existing_on_errors() {
        let root = temp_root("replace");
        let source = root.join("source/plinth.han");
        let target = root.join("target");
        fs::create_dir_all(&source).unwrap();
        let original = include_str!("../../../plinth-theme/testdata/plinth.han/theme.toml");
        fs::write(source.join("theme.toml"), original).unwrap();
        fs::write(source.join("stale.txt"), "old-extra").unwrap();

        let id = local(&source, &target).unwrap();
        assert!(target.join(&id).join("stale.txt").is_file());

        // Self-import from the already-installed manifest path succeeds cleanly.
        assert_eq!(
            local_replace(&target.join(&id).join("theme.toml"), &target, "plinth.han"),
            Ok(id.clone())
        );
        assert!(target.join(&id).join("stale.txt").is_file());

        // Invalid replacement leaves the existing package intact.
        let invalid = root.join("invalid/plinth.han");
        fs::create_dir_all(&invalid).unwrap();
        fs::write(invalid.join("theme.toml"), "color_scheme = oops").unwrap();
        assert!(matches!(
            local_replace(&invalid, &target, "plinth.han"),
            Err(InstallError::Validation(_))
        ));
        assert_eq!(
            fs::read_to_string(target.join(&id).join("theme.toml")).unwrap(),
            original
        );

        // Valid replacement updates files and removes stale ones from the old package.
        let updated_src = root.join("updated/plinth.han");
        fs::create_dir_all(&updated_src).unwrap();
        let updated = original.replace("1.0.0", "1.1.0");
        fs::write(updated_src.join("theme.toml"), &updated).unwrap();
        assert_eq!(
            local_replace(&updated_src, &target, "plinth.han"),
            Ok(id.clone())
        );
        assert_eq!(
            fs::read_to_string(target.join(&id).join("theme.toml")).unwrap(),
            updated
        );
        assert!(!target.join(&id).join("stale.txt").exists());

        // Non-directory destination is rejected without removing it.
        let file_pkg = root.join("file_pkg/plinth.han");
        fs::create_dir_all(&file_pkg).unwrap();
        fs::write(file_pkg.join("theme.toml"), original).unwrap();
        let file_target = root.join("file_target");
        fs::create_dir_all(&file_target).unwrap();
        fs::write(file_target.join("plinth.han"), "keep-me").unwrap();
        assert_eq!(
            local_replace(&file_pkg, &file_target, "plinth.han"),
            Err(InstallError::NotPackageDir("plinth.han".to_owned()))
        );
        assert_eq!(
            fs::read_to_string(file_target.join("plinth.han")).unwrap(),
            "keep-me"
        );

        #[cfg(unix)]
        {
            let link_target = root.join("link_target");
            fs::create_dir_all(&link_target).unwrap();
            std::os::unix::fs::symlink(&updated_src, link_target.join("plinth.han")).unwrap();
            assert_eq!(
                local_replace(&file_pkg, &link_target, "plinth.han"),
                Err(InstallError::NotPackageDir("plinth.han".to_owned()))
            );
        }

        fs::remove_dir_all(root).unwrap();
    }
}

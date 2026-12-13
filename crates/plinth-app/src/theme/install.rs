//! 将本地主题包安装或移除出本机主题目录。

#![allow(
    clippy::disallowed_methods,
    reason = "theme installation only operates on local packages"
)]

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) fn local(path: &Path, root: &Path) -> Result<String, String> {
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    let source = if metadata.is_dir() {
        path
    } else if metadata.is_file() && path.file_name().is_some_and(|name| name == "theme.toml") {
        path.parent()
            .ok_or_else(|| "theme.toml has no package directory".to_owned())?
    } else {
        return Err("Select a theme.toml file or its package folder.".to_owned());
    };
    let (theme, report) = plinth_theme::load_dir(source);
    let id = theme.ok_or_else(|| report.errors.join("\n"))?.meta.id;
    let mut budget = 20 * 1024 * 1024;
    let mut entries = 0;
    install(root, &id, |destination| {
        copy_package(source, destination, &mut budget, 0, &mut entries)
    })?;
    Ok(id)
}

/// 将内存生成的主题清单 TOML 安装到本地主题目录 `themes/<id>/theme.toml`。
pub(crate) fn from_toml(id: &str, source: &str, root: &Path) -> Result<String, String> {
    if !plinth_theme::valid_id(id) || !plinth_theme::installable_id(id) {
        return Err(format!("Invalid custom theme id {id}."));
    }
    install(root, id, |staged| {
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
        return from_toml(id, source, root);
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

pub(crate) fn remove(id: &str, root: &Path) -> Result<(), String> {
    if !plinth_theme::valid_id(id) || !plinth_theme::installable_id(id) {
        return Err(format!("Cannot remove built-in or invalid theme {id}."));
    }
    let target = root.join(id);
    let metadata = fs::symlink_metadata(&target).map_err(|e| e.to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!("{id} is not a theme package directory."));
    }
    fs::remove_dir_all(&target).map_err(|e| e.to_string())
}

fn install(
    root: &Path,
    id: &str,
    write: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    use std::io::ErrorKind;

    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let destination = root.join(id);
    match fs::symlink_metadata(&destination) {
        Ok(_) => return Err(format!("{id} already exists.")),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temporary = loop {
        let index = NEXT.fetch_add(1, Ordering::Relaxed);
        let candidate = root.join(format!(".install-{}-{index}", std::process::id()));
        match fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    };
    let staged = temporary.join(id);
    let result = (|| {
        fs::create_dir(&staged).map_err(|e| e.to_string())?;
        write(&staged).map_err(|e| e.to_string())?;
        let (_, diagnostics) = plinth_theme::load_dir(&staged);
        if !diagnostics.passed() {
            return Err(diagnostics.errors.join("\n"));
        }
        match fs::symlink_metadata(&destination) {
            Ok(_) => return Err(format!("{id} already exists.")),
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        fs::rename(staged, destination).map_err(|e| e.to_string())
    })();
    let _ = fs::remove_dir_all(temporary);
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
#[test]
fn local_install_and_remove_validate_and_refuse_existing_ids() {
    let root = std::env::temp_dir().join(format!("plinth-theme-install-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let source = root.join("source/plinth.han");
    let target = root.join("target");
    fs::create_dir_all(&source).unwrap();
    let manifest = source.join("theme.toml");
    fs::write(
        &manifest,
        include_str!("../../../../examples/themes/plinth.han/theme.toml"),
    )
    .unwrap();
    let id = local(&manifest, &target).unwrap();
    assert_eq!(id, "plinth.han");
    assert!(plinth_theme::load_dir(&target.join(&id)).1.passed());
    assert!(local(&manifest, &target).is_err());
    assert!(
        fs::read_dir(&target)
            .unwrap()
            .all(|entry| entry.unwrap().file_name() == id.as_str())
    );
    remove(&id, &target).unwrap();
    assert!(!target.join(&id).exists());
    assert!(remove("plinth.day", &target).is_err());

    let generated = plinth_theme::generator::randomize(7, false, &Default::default(), None, &[])
        .to_toml("custom.mix-0007", "Day Pine");
    let installed_id = from_toml("custom.mix-0007", &generated, &target).unwrap();
    assert_eq!(installed_id, "custom.mix-0007");
    assert!(
        plinth_theme::load_dir(&target.join(&installed_id))
            .1
            .passed()
    );
    assert!(from_toml("plinth.reserved", &generated, &target).is_err());

    fs::remove_dir_all(root).unwrap();
}

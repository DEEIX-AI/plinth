//! 扩展包目录与路径的纯数据校验（零 `unsafe`，不调用 `canonicalize`）。

#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::{Component, PathBuf};

use serde::Serialize;

/// 单个扩展包的体积上限（20 MiB）。
pub const PACKAGE_MAX_BYTES: u64 = 20 * 1024 * 1024;
/// 单个扩展包中的文件和目录数量上限。
pub const PACKAGE_MAX_ENTRIES: usize = 4096;
/// 清单文件最大字节数（1 MiB）。
pub const MANIFEST_MAX_BYTES: u64 = 1024 * 1024;

/// 扩展包校验诊断报告。
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostics {
    /// 阻止加载或安装的错误列表。
    pub errors: Vec<String>,
    /// 不影响加载的改进建议列表。
    pub warnings: Vec<String>,
}

impl Diagnostics {
    /// 是否无阻止加载的错误。
    pub fn passed(&self) -> bool {
        self.errors.is_empty()
    }
}

/// 已加载的界面语言包资源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedLocalization {
    /// BCP 47 语言标签。
    pub locale: String,
    /// 显示名称。
    pub name: String,
    /// 目录内按文件名排序的 `.ftl` 文件 `(文件名, 内容)`。
    pub sources: Vec<(String, String)>,
}

/// 校验扩展包内相对路径是否安全（禁止空串、`..`、盘符、绝对路径、反斜杠与空字符）。
///
/// # Errors
///
/// 路径不符合安全相对路径规范时返回错误说明。
pub fn relative_path(src: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(src);
    if src.is_empty()
        || src.contains(['\\', ':', '\0'])
        || src.split('/').any(|s| matches!(s, "" | "." | ".."))
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(format!("{src}: expected a safe package-relative path"));
    }
    Ok(path)
}

#[cfg(not(target_arch = "wasm32"))]
/// 检查包内资源、文件数量和总大小，错误追加到诊断中。
pub fn check_package_tree(root: &Path, diag: &mut Diagnostics) -> bool {
    let mut pending = vec![root.to_path_buf()];
    let mut total = 0u64;
    let mut count = 0;
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            diag.errors
                .push(format!("{}: failed to read directory", dir.display()));
            return false;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                diag.errors
                    .push(format!("{}: failed to read directory entry", dir.display()));
                return false;
            };
            count += 1;
            if count > PACKAGE_MAX_ENTRIES {
                diag.errors.push("too many package entries".into());
                return false;
            }
            let target = entry.path();
            let Ok(info) = fs::symlink_metadata(&target) else {
                diag.errors.push(format!(
                    "{}: cannot inspect file metadata",
                    target.display()
                ));
                return false;
            };
            if info.file_type().is_symlink() {
                diag.errors.push(format!(
                    "{}: symbolic links are prohibited",
                    target.display()
                ));
                return false;
            }
            if info.is_dir() {
                pending.push(target);
            } else if info.is_file() {
                total = total.saturating_add(info.len());
                if total > PACKAGE_MAX_BYTES {
                    diag.errors
                        .push("extension package exceeds 20 MiB".to_owned());
                    return false;
                }
            } else {
                diag.errors.push(format!(
                    "{}: special files are prohibited",
                    target.display()
                ));
                return false;
            }
        }
    }
    true
}

#[cfg(not(target_arch = "wasm32"))]
fn ensure_no_symlink_components(root: &Path, rel: &Path) -> Result<PathBuf, String> {
    let mut cur = root.to_path_buf();
    for component in rel.components() {
        let Component::Normal(part) = component else {
            return Err("invalid path component".to_owned());
        };
        cur.push(part);
        let meta = fs::symlink_metadata(&cur).map_err(|e| format!("{}: {e}", cur.display()))?;
        if meta.file_type().is_symlink() {
            return Err(format!("{}: symbolic links are prohibited", cur.display()));
        }
    }
    Ok(cur)
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_safe_dir(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel_path = relative_path(rel)?;
    let full = ensure_no_symlink_components(root, &rel_path)?;
    let meta = fs::symlink_metadata(&full).map_err(|e| format!("{rel}: {e}"))?;
    if !meta.is_dir() {
        return Err(format!("{rel}: expected a directory"));
    }
    Ok(full)
}

#[cfg(not(target_arch = "wasm32"))]
/// 解析包根目录下的普通文件，拒绝途中任一符号链接。
///
/// # Errors
///
/// 非法相对路径、文件不可读或类型不符时返回诊断。
pub fn resolve_safe_file(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel_path = relative_path(rel)?;
    let full = ensure_no_symlink_components(root, &rel_path)?;
    let meta = fs::symlink_metadata(&full).map_err(|e| format!("{rel}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{rel}: expected a regular file"));
    }
    Ok(full)
}

#[cfg(not(target_arch = "wasm32"))]
/// 读取包内受大小限制的 UTF-8 文本。
///
/// # Errors
///
/// 文件越界、超过字节上限或编码错误时返回诊断。
pub fn read_package_text(root: &Path, name: &str, limit: u64) -> Result<String, String> {
    read_limited_string(&resolve_safe_file(root, name)?, limit)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_limited_string(path: &Path, limit: u64) -> Result<String, String> {
    use std::io::Read;

    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut text = String::new();
    file.take(limit.saturating_add(1))
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() as u64 > limit {
        return Err(format!("file exceeds {limit} bytes"));
    }
    Ok(text)
}

#[cfg(not(target_arch = "wasm32"))]
/// 读取目录内的 Fluent 资源。
///
/// # Errors
/// 路径越界、包含链接、缺少资源或资源超过限制时返回错误。
pub fn load_localization(
    root: &Path,
    locale: &str,
    name: &str,
    dir: &str,
) -> Result<LoadedLocalization, String> {
    let folder = resolve_safe_dir(root, dir)?;
    let sources = read_ftl_dir(&folder).map_err(|e| format!("{dir}: {e}"))?;
    if sources.is_empty() {
        return Err(format!(
            "{dir}: localization directory contains no .ftl files"
        ));
    }
    Ok(LoadedLocalization {
        locale: locale.to_owned(),
        name: name.to_owned(),
        sources,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn read_ftl_dir(dir: &Path) -> Result<Vec<(String, String)>, String> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err(format!("{}: symbolic links are prohibited", path.display()));
        }
        if meta.is_file() && path.extension().and_then(|e| e.to_str()) == Some("ftl") {
            paths.push(path);
        }
    }
    paths.sort();
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let content = read_limited_string(&path, MANIFEST_MAX_BYTES)?;
        out.push((name, content));
    }
    Ok(out)
}

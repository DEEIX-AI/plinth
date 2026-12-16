//! 扩展包目录与清单的纯数据校验（零 `unsafe`，不调用 `canonicalize`）。

use std::collections::BTreeSet;
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::{Component, PathBuf};

use serde::Serialize;

use crate::manifest::{
    KeymapFile, Manifest, RunnerKind, RunnerSpec, SCHEMA_VERSION, SnippetsFile, Tier,
};
use crate::permissions::{RiskLevel, validate_permissions};
#[cfg(not(target_arch = "wasm32"))]
use crate::permissions::{permissions_hash, risk_level};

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

/// 轻量级清单扫描摘要（用于未启用的扩展列表展示，不读取 L0 资源文件正文）。
#[derive(Debug, Clone, PartialEq)]
pub struct ManifestSummary {
    /// 解析后的扩展清单。
    pub manifest: Manifest,
    /// 能力层级（`L0` 或 `L1`）。
    pub tier: Tier,
    /// 风险评级。
    pub risk: RiskLevel,
    /// 权限声明的 SHA-256 指纹。
    pub permissions_hash: String,
    /// 扩展根目录路径。
    pub dir: PathBuf,
}

/// 完整加载并校验后的扩展包及其 L0 资源。
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedExtension {
    /// 解析后的扩展清单。
    pub manifest: Manifest,
    /// 能力层级（`L0` 或 `L1`）。
    pub tier: Tier,
    /// 风险评级。
    pub risk: RiskLevel,
    /// 权限声明的 SHA-256 指纹。
    pub permissions_hash: String,
    /// 扩展根目录路径。
    pub dir: PathBuf,
    /// L0 子主题目录列表（绝对路径，可直接交给 `plinth-theme` 加载）。
    pub theme_dirs: Vec<PathBuf>,
    /// L0 语言包集合，每项含语言标签、展示名及 `.ftl` 源码列表 `(文件名, 源码)`。
    pub localizations: Vec<LoadedLocalization>,
    /// L0 文档模板列表 `(模板名, Markdown 正文)`。
    pub templates: Vec<LoadedTemplate>,
    /// L0 `/` 斜杠片段列表。
    pub snippets: Vec<crate::manifest::SnippetEntry>,
    /// L0 自定义键位方案列表。
    pub keymaps: Vec<LoadedKeymap>,
}

/// 已加载的 L0 语言包资源。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedLocalization {
    /// BCP 47 语言标签。
    pub locale: String,
    /// 显示名称。
    pub name: String,
    /// 目录内按文件名排序的 `.ftl` 文件 `(文件名, 内容)`。
    pub sources: Vec<(String, String)>,
}

/// 已加载的 L0 Markdown 模板。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedTemplate {
    /// 展示标题（取自文件名去掉 `.md` 后缀）。
    pub title: String,
    /// 纯 Markdown 正文内容。
    pub content: String,
}

/// 已加载的 L0 自定义键位方案。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedKeymap {
    /// 方案 ID。
    pub id: String,
    /// 展示名称。
    pub title: String,
    /// 键位映射定义。
    pub file: KeymapFile,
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

/// 对纯清单结构体执行静态语义与权限校验（不涉及文件系统）。
pub fn validate_manifest(manifest: &Manifest) -> Diagnostics {
    let mut diag = Diagnostics::default();

    if manifest.schema_version != SCHEMA_VERSION {
        diag.errors.push(format!(
            "schema_version: expected {SCHEMA_VERSION}, got {}",
            manifest.schema_version
        ));
    }
    if !crate::valid_id(&manifest.id) {
        diag.errors.push(format!(
            "id: `{}` must match author.name (lowercase alphanumeric/hyphen segments, <= 64 chars)",
            manifest.id
        ));
    }
    if manifest.name.trim().is_empty() {
        diag.errors.push("name: must not be empty".to_owned());
    }
    if manifest.author.trim().is_empty() {
        diag.errors.push("author: must not be empty".to_owned());
    }
    if manifest.description.trim().is_empty() {
        diag.warnings
            .push("description: add a concise extension description".to_owned());
    }
    if semver::Version::parse(&manifest.version).is_err() {
        diag.errors.push(format!(
            "version: `{}` must be valid SemVer (e.g. 1.0.0)",
            manifest.version
        ));
    }
    if let Some(min_ver) = &manifest.min_plinth_version
        && semver::Version::parse(min_ver).is_err()
    {
        diag.errors.push(format!(
            "min_plinth_version: `{min_ver}` must be valid SemVer"
        ));
    }

    diag.errors.extend(validate_permissions(
        manifest,
        manifest.contributes.configuration.as_ref(),
    ));

    validate_contributes_static(manifest, &mut diag);
    diag
}

fn validate_contributes_static(manifest: &Manifest, diag: &mut Diagnostics) {
    let c = &manifest.contributes;
    for theme in &c.themes {
        if let Err(err) = relative_path(theme) {
            diag.errors.push(format!("contributes.themes: {err}"));
        }
    }
    let mut locales = BTreeSet::new();
    for loc in &c.localizations {
        if loc.locale.trim().is_empty() || loc.name.trim().is_empty() {
            diag.errors
                .push("contributes.localizations: locale and name must not be empty".to_owned());
        }
        if !locales.insert(loc.locale.as_str()) {
            diag.errors.push(format!(
                "contributes.localizations: duplicate locale `{}`",
                loc.locale
            ));
        }
        if let Err(err) = relative_path(&loc.dir) {
            diag.errors
                .push(format!("contributes.localizations: {err}"));
        }
    }
    if let Some(tpl) = &c.templates
        && let Err(err) = relative_path(tpl)
    {
        diag.errors.push(format!("contributes.templates: {err}"));
    }
    if let Some(snip) = &c.snippets
        && let Err(err) = relative_path(snip)
    {
        diag.errors.push(format!("contributes.snippets: {err}"));
    }
    let mut keymap_ids = BTreeSet::new();
    for km in &c.keymaps {
        if km.id.trim().is_empty() || km.title.trim().is_empty() {
            diag.errors
                .push("contributes.keymaps: id and title must not be empty".to_owned());
        }
        if !keymap_ids.insert(km.id.as_str()) {
            diag.errors
                .push(format!("contributes.keymaps: duplicate id `{}`", km.id));
        }
        if let Err(err) = relative_path(&km.path) {
            diag.errors.push(format!("contributes.keymaps: {err}"));
        }
    }
    for (macro_name, expansion) in &c.tex_macros {
        if macro_name.is_empty()
            || macro_name.len() > 64
            || !macro_name.bytes().all(|b| b.is_ascii_alphabetic())
        {
            diag.errors.push(format!(
                "contributes.tex_macros: key `{macro_name}` must be ASCII letters without leading backslash"
            ));
        }
        if expansion.is_empty() || expansion.len() > 512 {
            diag.errors.push(format!(
                "contributes.tex_macros: expansion for `{macro_name}` must be 1..=512 bytes"
            ));
        }
    }

    let process_allow = manifest
        .permissions
        .as_ref()
        .map(|p| p.process.as_slice())
        .unwrap_or(&[]);
    let has_network = manifest
        .permissions
        .as_ref()
        .is_some_and(|p| !p.network.is_empty());

    let validate_runner = |field, runner: &RunnerSpec, diag: &mut Diagnostics| match runner.kind {
        RunnerKind::Command => match runner.program.as_deref() {
            Some(prog) if prog.contains('/') => {
                if let Err(err) = relative_path(prog) {
                    diag.errors.push(format!("{field}.runner.program: {err}"));
                } else if !prog.starts_with("scripts/") {
                    diag.errors.push(format!(
                        "{field}.runner.program: relative scripts must live under `scripts/`"
                    ));
                }
            }
            Some(prog) if !prog.is_empty() => {
                if !process_allow.iter().any(|allowed| allowed == prog) {
                    diag.errors.push(format!(
                        "{field}.runner.program: `{prog}` must be listed in permissions.process"
                    ));
                }
            }
            _ => diag.errors.push(format!(
                "{field}.runner.program: required for command runner"
            )),
        },
        RunnerKind::Kroki => {
            if !has_network {
                diag.errors.push(format!(
                    "{field}.runner: kroki runner requires permissions.network"
                ));
            }
        }
    };

    for item in &c.fence_renderers {
        if item.id.trim().is_empty() || item.langs.is_empty() {
            diag.errors
                .push("contributes.fence_renderers: id and langs must not be empty".to_owned());
        }
        validate_runner("contributes.fence_renderers", &item.runner, diag);
    }
    for item in &c.image_uploaders {
        if item.id.trim().is_empty() {
            diag.errors
                .push("contributes.image_uploaders: id must not be empty".to_owned());
        }
        validate_runner("contributes.image_uploaders", &item.runner, diag);
    }
    for item in &c.commands {
        if item.id.trim().is_empty() || item.title.trim().is_empty() {
            diag.errors
                .push("contributes.commands: id and title must not be empty".to_owned());
        }
        validate_runner("contributes.commands", &item.runner, diag);
    }
    for item in &c.publish_adapters {
        if item.id.trim().is_empty() || item.title.trim().is_empty() {
            diag.errors
                .push("contributes.publish_adapters: id and title must not be empty".to_owned());
        }
        validate_runner("contributes.publish_adapters", &item.runner, diag);
    }
}

/// 解析 `SnippetsFile`（支持 `.toml` 与 `.json`）。
///
/// # Errors
///
/// 内容语法或结构非法时返回错误。
pub fn parse_snippets(ext: &str, text: &str) -> Result<SnippetsFile, String> {
    if ext.eq_ignore_ascii_case("json") {
        serde_json::from_str(text).map_err(|e| e.to_string())
    } else {
        toml::from_str(text).map_err(|e| e.to_string())
    }
}

/// 解析 `KeymapFile`（支持 `.toml` 与 `.json`）。
///
/// # Errors
///
/// 内容语法或结构非法时返回错误。
pub fn parse_keymap_file(ext: &str, text: &str) -> Result<KeymapFile, String> {
    if ext.eq_ignore_ascii_case("json") {
        serde_json::from_str(text).map_err(|e| e.to_string())
    } else {
        toml::from_str(text).map_err(|e| e.to_string())
    }
}

/// 轻量级扫描扩展目录：仅校验目录名、防符号链接、`plinth-extension.toml` 与脚本标记。
///
/// 适用于启动时批量扫描大量未启用扩展，避免读取模板/语言包等具体资源内容。
#[cfg(not(target_arch = "wasm32"))]
pub fn scan_manifest_only(dir: &Path) -> (Option<ManifestSummary>, Diagnostics) {
    let mut diag = Diagnostics::default();
    let Some((manifest, has_scripts)) = read_and_validate_manifest_header(dir, &mut diag) else {
        return (None, diag);
    };
    if !diag.passed() {
        return (None, diag);
    }
    let tier = manifest.tier();
    let risk = risk_level(&manifest, has_scripts);
    let perm_hash = permissions_hash(manifest.permissions.as_ref());
    (
        Some(ManifestSummary {
            manifest,
            tier,
            risk,
            permissions_hash: perm_hash,
            dir: dir.to_path_buf(),
        }),
        diag,
    )
}

/// 完整加载并校验扩展目录及其全部 L0 声明式资产（禁止符号链接与目录逃逸）。
#[cfg(not(target_arch = "wasm32"))]
pub fn load_dir(dir: &Path) -> (Option<LoadedExtension>, Diagnostics) {
    let mut diag = Diagnostics::default();
    let Some((manifest, has_scripts)) = read_and_validate_manifest_header(dir, &mut diag) else {
        return (None, diag);
    };
    if !check_package_tree(dir, &mut diag) || !diag.passed() {
        return (None, diag);
    }

    let c = &manifest.contributes;

    let mut theme_dirs = Vec::with_capacity(c.themes.len());
    for rel in &c.themes {
        match resolve_safe_dir(dir, rel) {
            Ok(path) => {
                if !path.join("theme.toml").is_file() {
                    diag.errors
                        .push(format!("{rel}: missing theme.toml inside theme directory"));
                } else {
                    theme_dirs.push(path);
                }
            }
            Err(err) => diag.errors.push(format!("contributes.themes: {err}")),
        }
    }

    let mut localizations = Vec::with_capacity(c.localizations.len());
    for loc in &c.localizations {
        match load_localization(dir, &loc.locale, &loc.name, &loc.dir) {
            Ok(language) => localizations.push(language),
            Err(err) => diag
                .errors
                .push(format!("contributes.localizations: {err}")),
        }
    }

    let mut templates = Vec::new();
    if let Some(tpl_rel) = &c.templates {
        match resolve_safe_dir(dir, tpl_rel) {
            Ok(tpl_dir) => match read_templates_dir(&tpl_dir) {
                Ok(items) => templates = items,
                Err(err) => diag.errors.push(format!("{tpl_rel}: {err}")),
            },
            Err(err) => diag.errors.push(format!("contributes.templates: {err}")),
        }
    }

    let mut snippets = Vec::new();
    if let Some(snip_rel) = &c.snippets {
        match resolve_safe_file(dir, snip_rel) {
            Ok(snip_file) => match read_limited_string(&snip_file, MANIFEST_MAX_BYTES) {
                Ok(text) => {
                    let ext = snip_file.extension().and_then(|e| e.to_str()).unwrap_or("");
                    match parse_snippets(ext, &text) {
                        Ok(parsed) => {
                            for entry in &parsed.snippets {
                                if entry.id.trim().is_empty() || entry.title.trim().is_empty() {
                                    diag.errors.push(format!(
                                        "{snip_rel}: snippet id and title must not be empty"
                                    ));
                                }
                            }
                            snippets = parsed.snippets;
                        }
                        Err(err) => diag.errors.push(format!("{snip_rel}: {err}")),
                    }
                }
                Err(err) => diag.errors.push(format!("{snip_rel}: {err}")),
            },
            Err(err) => diag.errors.push(format!("contributes.snippets: {err}")),
        }
    }

    let mut keymaps = Vec::with_capacity(c.keymaps.len());
    for km in &c.keymaps {
        match resolve_safe_file(dir, &km.path) {
            Ok(km_file) => match read_limited_string(&km_file, MANIFEST_MAX_BYTES) {
                Ok(text) => {
                    let ext = km_file.extension().and_then(|e| e.to_str()).unwrap_or("");
                    match parse_keymap_file(ext, &text) {
                        Ok(file) => keymaps.push(LoadedKeymap {
                            id: km.id.clone(),
                            title: km.title.clone(),
                            file,
                        }),
                        Err(err) => diag.errors.push(format!("{}: {err}", km.path)),
                    }
                }
                Err(err) => diag.errors.push(format!("{}: {err}", km.path)),
            },
            Err(err) => diag.errors.push(format!("contributes.keymaps: {err}")),
        }
    }

    for rel_script in runner_script_paths(&manifest) {
        if let Err(err) = resolve_safe_file(dir, rel_script) {
            diag.errors
                .push(format!("runner script `{rel_script}`: {err}"));
        }
    }

    if !diag.passed() {
        return (None, diag);
    }

    let tier = manifest.tier();
    let risk = risk_level(&manifest, has_scripts);
    let perm_hash = permissions_hash(manifest.permissions.as_ref());
    (
        Some(LoadedExtension {
            manifest,
            tier,
            risk,
            permissions_hash: perm_hash,
            dir: dir.to_path_buf(),
            theme_dirs,
            localizations,
            templates,
            snippets,
            keymaps,
        }),
        diag,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn runner_script_paths(manifest: &Manifest) -> Vec<&str> {
    let c = &manifest.contributes;
    c.fence_renderers
        .iter()
        .map(|r| &r.runner)
        .chain(c.image_uploaders.iter().map(|r| &r.runner))
        .chain(c.commands.iter().map(|r| &r.runner))
        .chain(c.publish_adapters.iter().map(|r| &r.runner))
        .filter(|r| r.kind == RunnerKind::Command)
        .filter_map(|r| r.program.as_deref())
        .filter(|p| p.contains('/'))
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn read_and_validate_manifest_header(
    dir: &Path,
    diag: &mut Diagnostics,
) -> Option<(Manifest, bool)> {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        diag.errors.push(format!(
            "{}: cannot inspect extension directory",
            dir.display()
        ));
        return None;
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        diag.errors.push(format!(
            "{}: expected a directory without symbolic links",
            dir.display()
        ));
        return None;
    }

    let manifest_path = dir.join("plinth-extension.toml");
    let Ok(manifest_meta) = fs::symlink_metadata(&manifest_path) else {
        diag.errors
            .push("plinth-extension.toml: file is missing".to_owned());
        return None;
    };
    if !manifest_meta.is_file() || manifest_meta.file_type().is_symlink() {
        diag.errors
            .push("plinth-extension.toml: expected a regular file".to_owned());
        return None;
    }
    let source = match read_limited_string(&manifest_path, MANIFEST_MAX_BYTES) {
        Ok(s) => s,
        Err(err) => {
            diag.errors.push(format!("plinth-extension.toml: {err}"));
            return None;
        }
    };
    let manifest = match crate::parse_manifest(&source) {
        Ok(m) => m,
        Err(err) => {
            diag.errors.push(err);
            return None;
        }
    };
    if dir.file_name().and_then(|s| s.to_str()) != Some(manifest.id.as_str()) {
        diag.errors
            .push("id: must match the extension directory name".to_owned());
    }
    let static_diag = validate_manifest(&manifest);
    diag.errors.extend(static_diag.errors);
    diag.warnings.extend(static_diag.warnings);

    let scripts_dir = dir.join("scripts");
    let has_scripts =
        fs::symlink_metadata(&scripts_dir).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
    Some((manifest, has_scripts))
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
/// 读取目录内的 Fluent 资源，适用于 TOML 和 JSON 两种清单。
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

#[cfg(not(target_arch = "wasm32"))]
fn read_templates_dir(dir: &Path) -> Result<Vec<LoadedTemplate>, String> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err(format!("{}: symbolic links are prohibited", path.display()));
        }
        if meta.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            paths.push(path);
        }
    }
    paths.sort();
    let mut out = Vec::with_capacity(paths.len());
    for path in paths {
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let content = read_limited_string(&path, MANIFEST_MAX_BYTES)?;
        out.push(LoadedTemplate { title, content });
    }
    Ok(out)
}

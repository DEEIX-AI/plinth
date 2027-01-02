//! Plinth 声明式扩展包（配色主题、样式覆盖层、文件图标主题、Markdown 模板与界面语言包）。
//! 检查、扫描与安装仅读取声明式资源，绝不执行任何程序。
#![cfg(not(target_arch = "wasm32"))]

use std::{fs, path::Path};

use plinth_config::plugin::{self, LocaleTables, Platform, Plugin, authoring};
use plinth_ext::{
    Diagnostics, MANIFEST_MAX_BYTES,
    validate::{check_package_tree, read_package_text, resolve_safe_file},
};

/// Verified release catalog for the desktop extension browser.
pub mod catalog;
mod icons;
mod install;
mod resources;
mod scaffold;
pub use scaffold::Starter;
/// 资源扩展状态文件（`extensions-state.json`）读写。
pub mod state;
mod themes;
pub use icons::{IconPack, UiIcons, read_icon};
pub use install::{
    Backup, Change, Installation, Preview, backups, inspect_archive, install, install_language,
    installed_language_version, pack, remove, update,
};

use plinth_ext::PACKAGE_MAX_ENTRIES as MAX_ENTRIES;

const MAX_TEMPLATE_BYTES: u64 = 1024 * 1024;

#[cfg(test)]
mod tests;

/// 校验完成的声明式资源扩展包。
#[derive(Debug)]
pub struct Package {
    resource_issue: Option<String>,
    /// Installed with a pre-alignment `WinC` language manifest.
    pub legacy_language: bool,
    /// 经过本地化的清单。
    pub manifest: Plugin,
    /// 可由宿主加载的配色主题。
    pub themes: Vec<plinth_theme::Theme>,
    /// 插件内 TOML 主题 ID 到规范源文件路径的映射（不含 JSONC 主题）。
    pub theme_sources: std::collections::BTreeMap<String, std::path::PathBuf>,
    /// 可叠加在任意主题之上的声明式样式覆盖层。
    pub style_overlays: Vec<plinth_theme::StyleOverlay>,
    /// 经过路径和解码检查的图标资源。
    pub icons: Vec<IconPack>,
    /// 宿主界面语言和相对内置英文目录的覆盖情况。
    pub localizations: Vec<(
        plinth_ext::LoadedLocalization,
        plinth_i18n::LanguageCoverage,
    )>,
    /// 不影响资源加载的提示。
    pub warnings: Vec<String>,
}

fn legacy_version(id: &str, version: &str) -> bool {
    matches!(
        id,
        "plinth.locale-de-de"
            | "plinth.locale-fr-fr"
            | "plinth.locale-ja-jp"
            | "plinth.locale-ko-kr"
    ) && matches!(version, "0.3.0" | "0.3.1" | "0.3.2")
}

fn legacy_language(id: &str, version: &str, document: &plinth_config::Json) -> bool {
    legacy_version(id, version)
        && document.get("winc").and_then(plinth_config::Json::as_str) == Some(">=0.3.0")
}

impl Package {
    /// 系统兼容性基线。
    pub fn supported(&self) -> bool {
        self.manifest.platforms.contains(Platform::LOCAL)
    }

    /// 宿主具备该资源包所需的运行环境且整包符合资源准入规则。
    pub fn can_activate(&self) -> bool {
        self.check_resources().is_ok()
    }

    /// 本版本可激活的声明式资源贡献。
    pub fn has_assets(&self) -> bool {
        !self.localizations.is_empty()
            || !self.icons.is_empty()
            || !self.themes.is_empty()
            || !self.style_overlays.is_empty()
            || !self.manifest.templates.is_empty()
    }
}

/// Read a Markdown template at invocation time, rechecking the package and every path component.
///
/// # Errors
/// Rejects invalid paths, links, oversized files, invalid UTF-8 and empty templates.
pub fn read_template(root: &Path, relative: &Path) -> Result<String, String> {
    let name = relative
        .to_str()
        .filter(|name| plugin::template_path(name).is_some())
        .ok_or_else(|| plinth_i18n::t!("config-plugin-template-path").to_owned())?;
    if !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err(plinth_i18n::t!("workspace-template-read-invalid").to_owned());
    }
    let body = read_package_text(root, name, MAX_TEMPLATE_BYTES)?;
    if body.contains('\0') {
        return Err(plinth_i18n::t!("workspace-template-read-invalid").to_owned());
    }
    if empty_template(&body) {
        return Err(plinth_i18n::t!("plugin-template-empty", file = name));
    }
    Ok(body)
}

// Cursor markers expand to no text. Only the editor can resolve contextual variables
// and decide whether front matter changes the document.
fn empty_template(body: &str) -> bool {
    let mut rest = body.trim_start_matches('\u{feff}').trim_start();
    while let Some(marker) = rest.strip_prefix("{{")
        && let Some((expression, tail)) = marker.split_once("}}")
        && expression.trim() == "cursor"
    {
        rest = tail.trim_start();
    }
    rest.is_empty()
}

fn text(root: &Path, name: &str, limit: u64) -> Result<String, String> {
    read_package_text(root, name, limit)
}

fn locales(root: &Path) -> Result<LocaleTables, String> {
    let mut tables = LocaleTables::default();
    let dir = root.join("locales");
    if !dir.exists() {
        return Ok(tables);
    }
    let mut names = fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| plugin::locale_tag_from_file_name(&name).map(|tag| (name, tag)))
        .collect::<Vec<_>>();
    names.sort();
    if names.len() > plugin::MAX_LOCALE_FILES {
        return Err("too many locales".into());
    }
    for (name, tag) in names {
        let data = text(
            root,
            &format!("locales/{name}"),
            plugin::MAX_LOCALE_BYTES as u64,
        )?;
        let table =
            plugin::parse_locale_table(&data).ok_or_else(|| format!("invalid locale {name}"))?;
        if !tables.insert(&tag, table) {
            return Err(format!("duplicate locale {tag}"));
        }
    }
    Ok(tables)
}

/// 目录名称可以不同于清单 ID，安装时统一使用通过校验的 ID。
///
/// # Errors
///
/// 包含链接、超出体积上限、清单错误或资源无效时返回诊断。
pub fn inspect(root: &Path) -> Result<Package, String> {
    let scanned = scan(root)?;
    // Explicit checks, packing and installation validate the body. Registry scans only need metadata.
    let mut checked = std::collections::BTreeSet::new();
    for template in &scanned.package.manifest.templates {
        if checked.insert(&template.path) {
            read_template(root, &template.path)?;
        }
    }
    Ok(scanned.resolve_current())
}

/// A validated package before choosing a display language. No filesystem reads are
/// needed to localize it after the host has selected an installed language pack.
#[derive(Debug)]
pub struct ScannedPackage {
    package: Package,
    tables: LocaleTables,
}

impl ScannedPackage {
    /// Check resource admission without exposing a partially localized package.
    ///
    /// # Errors
    /// Returns the same diagnosis as [`Package::check_resources`].
    pub fn check_resources(&self) -> Result<(), String> {
        self.package.check_resources()
    }

    /// Only a supported package installed under its own ID can supply UI translations.
    pub fn localizations_for(
        &self,
        installed_id: &str,
    ) -> &[(
        plinth_ext::LoadedLocalization,
        plinth_i18n::LanguageCoverage,
    )] {
        if self.package.manifest.id == installed_id && self.package.supported() {
            &self.package.localizations
        } else {
            &[]
        }
    }

    /// Resolve localized manifest text using the host's effective UI language.
    pub fn resolve_current(self) -> Package {
        let tag = plinth_i18n::external_locale();
        self.resolve(
            tag.as_deref()
                .unwrap_or_else(|| plinth_i18n::locale().tag()),
        )
    }

    /// Resolve a manifest and its icon labels together.
    pub fn resolve(self, tag: &str) -> Package {
        let mut package = self.package;
        let manifest = &mut package.manifest;
        let initial = manifest.problems.len();
        manifest.apply_locale_tag(&self.tables, tag);
        package
            .warnings
            .extend(manifest.problems.iter().skip(initial).cloned());
        for (icon, theme) in package.icons.iter_mut().zip(&manifest.icon_themes) {
            icon.label.clone_from(&theme.label);
        }
        package
    }
}

/// Read and validate assets before the registry selects a language.
///
/// # Errors
/// Returns the same file and manifest diagnostics as [`inspect`].
pub fn scan(root: &Path) -> Result<ScannedPackage, String> {
    if !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err(format!("{}: expected directory", root.display()));
    }
    let mut diagnostics = Diagnostics::default();
    if !check_package_tree(root, &mut diagnostics) {
        return Err(diagnostics.errors.join("\n"));
    }
    let source = text(root, authoring::MANIFEST_FILE, MANIFEST_MAX_BYTES)?;
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let (parsed, problems) =
        authoring::analyze_with_files(&source, &|p| resolve_safe_file(root, p).is_err());
    for problem in problems {
        let out = if problem.error {
            &mut errors
        } else {
            &mut warnings
        };
        out.push(format!(
            "plugin.json:{}:{} {}",
            problem.start.line + 1,
            problem.start.column + 1,
            problem.message
        ));
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }
    let (manifest, document) = parsed.ok_or("missing plugin manifest")?;
    let resource_issue = resources::unsupported(&document, &manifest);
    if manifest.id.starts_with('.') || manifest.id.len() > 128 {
        return Err(format!("invalid package id {}", manifest.id));
    }
    let tables = locales(root)?;
    for template in &manifest.templates {
        // The authoring pass has already checked the path. Do not load template bodies at startup.
        let info = fs::symlink_metadata(root.join(&template.path)).map_err(|e| e.to_string())?;
        if !info.is_file() || info.len() > MAX_TEMPLATE_BYTES {
            return Err(plinth_i18n::t!("workspace-template-too-large").to_owned());
        }
    }
    let mut localizations = Vec::new();
    let mut dirs = std::collections::BTreeSet::new();
    for loc in &manifest.localizations {
        if !dirs.insert(&loc.dir) {
            return Err(format!("duplicate language directory {}", loc.dir));
        }
        let lang = plinth_ext::load_localization(root, &loc.locale, &loc.name, &loc.dir)?;
        let sources = lang
            .sources
            .iter()
            .map(|(file, text)| (file.as_str(), text.as_str()))
            .collect::<Vec<_>>();
        let coverage = plinth_i18n::check_language_pack(&lang.locale, &sources)?;
        if !coverage.unknown.is_empty() {
            warnings.push(format!(
                "{}: {} unknown messages",
                lang.locale,
                coverage.unknown.len()
            ));
        }
        localizations.push((lang, coverage));
    }
    let icons = icons::load(root, &manifest)?;
    let (themes, theme_sources) = themes::load(root, &manifest, &mut warnings)?;
    let style_overlays = themes::load_overlays(root, &manifest)?;
    let package = Package {
        resource_issue,
        legacy_language: legacy_language(&manifest.id, &manifest.version, &document),
        manifest,
        localizations,
        themes,
        theme_sources,
        style_overlays,
        icons,
        warnings,
    };
    Ok(ScannedPackage { package, tables })
}

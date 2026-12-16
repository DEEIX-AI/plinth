//! Winc 兼容的本地插件。检查和安装只读取资源，绝不启动清单中的程序。
#![cfg(not(target_arch = "wasm32"))]

use std::{fs, path::Path};

use plinth_config::plugin::{
    self, COMPAT_VERSION, LocaleTables, Platform, Plugin, SnippetSpec, authoring,
};
use plinth_ext::{
    Diagnostics, MANIFEST_MAX_BYTES, Tier,
    validate::{check_package_tree, read_package_text, resolve_safe_file},
};

/// Verified release catalog for the desktop extension browser.
pub mod catalog;
/// 可手动调用的本机进程命令。
pub mod commands;
pub mod fields;
mod icons;
mod install;
pub mod interface;
pub mod snippet;
mod themes;
pub mod tools;
pub use icons::{IconPack, read_icon};
pub use install::{
    Backup, Change, Preview, backups, from_git, install, install_language, pack, remove, update,
};

use plinth_ext::PACKAGE_MAX_ENTRIES as MAX_ENTRIES;

#[cfg(test)]
mod tests;

/// 校验完成的插件。清单中未接入宿主的贡献仍可由开发工具检查。
#[derive(Debug)]
pub struct Package {
    tools: Vec<(tools::Operation, plugin::Command)>,
    /// 经过本地化的清单。
    pub manifest: Plugin,
    /// 可由宿主加载的配色主题。
    pub themes: Vec<plinth_theme::Theme>,
    /// 按文件语言和单项 scope 合并适用范围的片段。空范围表示任意语言。
    pub snippets: Vec<SnippetSpec>,
    /// 经过路径和解码检查的图标资源。
    pub icons: Vec<IconPack>,
    /// 宿主界面语言和相对内置英文目录的覆盖情况。
    pub localizations: Vec<(
        plinth_ext::LoadedLocalization,
        plinth_i18n::LanguageCoverage,
    )>,
    /// 不影响资源加载的提示。
    pub warnings: Vec<String>,
    /// 本机命令授权的指纹。绑定安装位置、包内容和执行环境。
    pub grant: Option<String>,
}

impl Package {
    /// 带进程权限的插件使用 L1 授权，不能经由普通资源开关启动程序。
    pub fn tier(&self) -> Tier {
        if self.manifest.permissions.is_empty() {
            Tier::L0
        } else {
            Tier::L1
        }
    }

    /// 系统和 Winc API 基线必须同时满足。
    pub fn supported(&self) -> bool {
        self.manifest.compatible && self.manifest.platforms.contains(Platform::LOCAL)
    }

    /// 宿主具备该插件所需的运行环境，并且当前阶段允许激活。
    pub fn can_activate(&self) -> bool {
        self.supported()
            && match self.tier() {
                Tier::L0 => self.has_assets(),
                Tier::L1 => self.actions().next().is_some(),
            }
    }

    /// 本版本可激活的声明式贡献。
    pub fn has_assets(&self) -> bool {
        !self.localizations.is_empty()
            || !self.icons.is_empty()
            || !self.snippets.is_empty()
            || !self.themes.is_empty()
    }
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
/// 包含链接、超出体积上限、混用两种清单或资源无效时返回诊断。
pub fn inspect(root: &Path) -> Result<Package, String> {
    if !fs::symlink_metadata(root).is_ok_and(|m| m.is_dir()) {
        return Err(format!("{}: expected directory", root.display()));
    }
    let mut diagnostics = Diagnostics::default();
    if !check_package_tree(root, &mut diagnostics) {
        return Err(diagnostics.errors.join("\n"));
    }
    if root.join("plinth-extension.toml").exists() {
        return Err("ambiguous plugin.json and plinth-extension.toml".into());
    }
    let source = text(root, authoring::MANIFEST_FILE, MANIFEST_MAX_BYTES)?;
    let mut warnings = Vec::new();
    let mut errors = Vec::new();
    let missing = authoring::missing_files(&source, &|p| resolve_safe_file(root, p).is_err());
    for problem in
        authoring::check(&source, COMPAT_VERSION)
            .into_iter()
            .chain(missing.into_iter().map(|(_, mut p)| {
                p.error = true;
                p
            }))
    {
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
    let mut manifest = Plugin::parse(&source, COMPAT_VERSION)?;
    if manifest.id.starts_with('.') || manifest.id.len() > 128 {
        return Err(format!("invalid package id {}", manifest.id));
    }
    let initial = manifest.problems.len();
    let language = plinth_i18n::external_locale();
    manifest.apply_locale_tag(
        &locales(root)?,
        language
            .as_deref()
            .unwrap_or_else(|| plinth_i18n::locale().tag()),
    );
    let mut localizations = Vec::new();
    if !manifest.localizations.is_empty() && !manifest.permissions.is_empty() {
        return Err("UI language packs cannot request process permissions".into());
    }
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
    warnings.extend(manifest.problems.iter().skip(initial).cloned());
    let icons = icons::load(root, &manifest)?;
    let themes = themes::load(root, &manifest, &mut warnings)?;
    let mut snippets = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for file in &manifest.snippets {
        let name = file.path.to_str().ok_or("invalid snippet path")?;
        if !seen.insert((name, file.language.as_str())) {
            continue;
        }
        let data = text(root, name, MANIFEST_MAX_BYTES)?;
        let items = plugin::parse_snippets(&data).map_err(|line| format!("{name}:{line}"))?;
        for item in items {
            let mut spec = item.map_err(|msg| format!("{name}: {msg}"))?;
            for lang in &mut spec.scope {
                if lang == "md" {
                    *lang = "markdown".to_owned();
                }
            }
            if spec.scope.iter().any(|lang| lang == "*") {
                spec.scope.clear();
            }
            let lang = match file.language.as_str() {
                "md" => "markdown",
                id => id,
            };
            if lang != "*" {
                if !spec.scope.is_empty() && !spec.scope.iter().any(|id| id == lang) {
                    continue;
                }
                spec.scope = vec![lang.to_owned()];
            }
            if snippet::Snippet::parse_checked(&spec.body).is_none() {
                warnings.push(format!("{name}: invalid snippet {}", spec.name));
                continue;
            }
            snippets.push(spec);
        }
    }
    Ok(Package {
        tools: tools::collect(&manifest),
        grant: (!manifest.permissions.is_empty())
            .then(|| install::fingerprint(root, &source, &manifest.id))
            .transpose()?,
        manifest,
        localizations,
        themes,
        snippets,
        icons,
        warnings,
    })
}

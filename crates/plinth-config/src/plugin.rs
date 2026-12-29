//! 读取和校验 Plinth 资源扩展清单（`plugin.json`）。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::Json;

use issue::{Expected, Found, Issue, Reason, Report, optional_string, text_field, unknown_keys};

pub mod authoring;
pub(crate) mod issue;
pub mod keys;
mod locales;
mod platforms;

#[cfg(test)]
mod tests;

pub use locales::{
    LocaleTable, LocaleTables, MAX_LOCALE_BYTES, MAX_LOCALE_FILES, fallback_tags, locale_reference,
    locale_tag_from_file_name, parse_locale_table, parse_locale_tag,
};
pub use platforms::{Platform, Platforms};

const MAX_TEMPLATES: usize = 256;
/// Maximum number of action groups a panel may declare.
pub const MAX_PANEL_GROUPS: usize = 32;
const MAX_TITLE: usize = 80;
const MAX_PANEL_DESCRIPTION: usize = 240;

/// An insertion command backed by one Markdown file in the extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    /// Stable ID scoped to this extension.
    pub id: String,
    /// Localizable label shown in the command palette.
    pub title: String,
    /// Markdown file relative to the package root.
    pub path: PathBuf,
}

/// A named group of template actions inside a native sidebar panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelGroup {
    /// Localizable group header.
    pub title: String,
    /// Optional whitelisted built-in Plinth UI icon slug.
    pub icon: Option<String>,
    /// Local template IDs in display order.
    pub actions: Vec<String>,
}

/// A native sidebar panel backed by this extension's insertion commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    /// Stable panel ID scoped to this extension.
    pub id: String,
    /// Localizable header.
    pub title: String,
    /// Optional, localizable plain text.
    pub description: String,
    /// Local template IDs in display order.
    pub actions: Vec<String>,
    /// Optional named groups organizing this panel's template actions.
    pub groups: Vec<PanelGroup>,
}

impl Panel {
    /// 返回未归入任何分组的顶层模板 ID，保持声明顺序。
    pub fn ungrouped_actions(&self) -> Vec<&str> {
        if self.groups.is_empty() {
            return self.actions.iter().map(String::as_str).collect();
        }
        let grouped: BTreeSet<&str> = self
            .groups
            .iter()
            .flat_map(|g| g.actions.iter().map(String::as_str))
            .collect();
        self.actions
            .iter()
            .map(String::as_str)
            .filter(|id| !grouped.contains(id))
            .collect()
    }

    /// 返回面板实际渲染与磁盘复核共用的有序模板 ID（先未分组，后各分组）。
    pub fn effective_actions(&self) -> Vec<&str> {
        let mut out = self.ungrouped_actions();
        for group in &self.groups {
            out.extend(group.actions.iter().map(String::as_str));
        }
        out
    }
}

/// 文件图标主题。资源清单相对于包根目录，标识仅在当前包内唯一。
#[derive(Debug, Clone)]
pub struct IconTheme {
    /// 主题的局部标识。
    pub id: String,
    /// 外观设置中的显示名。
    pub label: String,
    /// 图标映射 JSON 文件。
    pub path: PathBuf,
}

/// 用于翻译 Plinth 界面的 Fluent 语言包。独立于插件自身的 JSON 译文。
#[derive(Debug, Clone)]
pub struct Localization {
    /// 规范化的语言标签。
    pub locale: String,
    /// 语言菜单中的自称。
    pub name: String,
    /// 存放 Fluent 资源的包内相对目录。
    pub dir: String,
}

/// Plinth 资源扩展清单及其中可以使用的贡献。
#[derive(Debug, Clone)]
pub struct Plugin {
    /// 扩展标识。
    pub id: String,
    /// 显示名称。
    pub name: String,
    /// 扩展版本。
    pub version: String,
    /// 扩展说明。
    pub description: String,
    /// 支持的操作系统。
    pub platforms: Platforms,
    /// 相对于扩展目录的主题文件。
    pub themes: Vec<PathBuf>,
    /// 相对于扩展目录的样式覆盖层 TOML 文件。
    pub style_overlays: Vec<PathBuf>,
    /// Plinth 文件图标主题。
    pub icon_themes: Vec<IconTheme>,
    /// Markdown 模板及对应的插入命令。
    pub templates: Vec<Template>,
    /// 原生右侧栏面板及其引用的包内模板。
    pub panels: Vec<Panel>,
    /// Plinth 界面语言包。
    pub localizations: Vec<Localization>,
    /// 被忽略的清单项及其原因。
    pub problems: Vec<String>,
}

impl Plugin {
    /// 解析 JSONC 资源扩展清单。逐项报告无效贡献。
    ///
    /// # Errors
    ///
    /// 清单不是有效的 JSONC 对象，或标识、名称、版本、`platforms`、`permissions` 等字段不合法时返回原因。
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::parse_document(text)
            .and_then(|root| Self::parse_located(&root, authoring::tree::parse(text).as_ref()))
            .map(|(plugin, _)| plugin)
            .map_err(|found| found.message)
    }

    fn parse_document(text: &str) -> Result<Json, Found> {
        Json::parse_jsonc_detailed(text)
            .map(|(root, _)| root)
            .map_err(|error| {
                let reason = Reason::Syntax(error.kind.text().to_owned(), error.line, error.column);
                Found::at_offset(reason, error.offset)
            })
    }

    /// 按 JSONC 语义读取清单，使用保留位置的语法树识别被覆盖的键。
    fn parse_located(
        root: &Json,
        tree: Option<&authoring::tree::Node>,
    ) -> Result<(Self, Report), Found> {
        let mut report = Report::default();
        let mut plugin = Self::from_json(root, &mut report)?;
        for (steps, offset) in authoring::duplicate_keys(tree) {
            report.duplicate_key(root, steps, offset);
        }
        plugin.problems = report
            .found
            .iter()
            .map(|found| match found.spot.steps.as_slice() {
                [
                    issue::Step::Key(top),
                    issue::Step::Key(_),
                    issue::Step::Index(_),
                    ..,
                ] if top == "contributes" => found.message.clone(),
                _ => plinth_i18n::t!(
                    "config-plugin-in-file",
                    file = authoring::MANIFEST_FILE,
                    reason = found.message.as_str()
                ),
            })
            .collect();
        Ok((plugin, report))
    }

    fn from_json(root: &Json, report: &mut Report) -> Result<Self, Found> {
        let fatal = Found::top;
        if root.as_object().is_none() {
            return Err(fatal(Reason::RootNotObject.into()));
        }
        for issue in unknown_keys(root, keys::ROOT_FIELDS) {
            report.top(issue, false);
        }
        let id = text_field(root, "id").map_err(fatal)?;
        if !valid_id(&id) {
            return Err(fatal(Issue::from(Reason::BadPluginId(id)).at("id")));
        }
        let name = text_field(root, "name").map_err(fatal)?;
        let version = text_field(root, "version").map_err(fatal)?;
        if !valid_version(&version) {
            return Err(fatal(
                Issue::from(Reason::BadVersion(version)).at("version"),
            ));
        }
        // 兼容已发布的官方语言包：接受可选字符串 "winc" 并静默忽略。
        if let Some(value) = root.get("winc")
            && crate::run::text(value).is_none()
        {
            return Err(fatal(
                Issue::from(Reason::Type(Expected::String)).at("winc"),
            ));
        }
        // 兼容已发布的官方语言包：允许空的 "permissions": []，拒绝任何非空权限声明。
        if let Some(value) = root.get("permissions") {
            let items = value.as_array().ok_or_else(|| {
                fatal(Issue::from(Reason::Type(Expected::Array)).at("permissions"))
            })?;
            if !items.is_empty() {
                return Err(fatal(
                    Issue::from(Reason::PermissionsUnsupported).at("permissions"),
                ));
            }
        }
        let platforms = Platforms::read(root, Platforms::ALL).map_err(fatal)?;
        let description = optional_string(root, "description").map_err(fatal)?;
        let mut plugin = Self {
            id,
            name,
            version,
            description,
            platforms,
            themes: Vec::new(),
            style_overlays: Vec::new(),
            icon_themes: Vec::new(),
            templates: Vec::new(),
            panels: Vec::new(),
            localizations: Vec::new(),
            problems: Vec::new(),
        };
        if let Some(contributes) = root.get("contributes") {
            if contributes.as_object().is_some() {
                plugin.contributions(contributes, report);
            } else {
                let issue = Issue::from(Reason::Type(Expected::Object)).at("contributes");
                report.top(issue, true);
            }
        }
        Ok(plugin)
    }

    fn contributions(&mut self, contributes: &Json, report: &mut Report) {
        for issue in unknown_keys(contributes, keys::CONTRIBUTION_FIELDS) {
            report.top(issue.at("contributes"), false);
        }
        let path = |item: &Json, _: &mut Vec<Issue>| plugin_path(item);
        self.themes = items(contributes, "themes", report, path);
        self.style_overlays = items(contributes, "styleOverlays", report, path);
        let mut ids = BTreeSet::new();
        self.icon_themes = items(contributes, "iconThemes", report, |item, notes| {
            notes.extend(unknown_keys(item, &["id", "label", "path"]));
            let id = local_id(item)?;
            let label = text_field(item, "label")?;
            let path = text_field(item, "path")?;
            let path = relative_path(path.strip_prefix("./").unwrap_or(&path))
                .map(Path::to_path_buf)
                .ok_or_else(|| Issue::from(Reason::BadPath(path)).at("path"))?;
            if !ids.insert(id.clone()) {
                return Err(Issue::from(Reason::KeyTaken(id)).at("id"));
            }
            Ok(IconTheme { id, label, path })
        });
        self.templates = templates(contributes, report);
        self.panels = panels(contributes, &self.templates, report);
        let mut locales_seen = BTreeSet::new();
        self.localizations = items(contributes, "localizations", report, |item, notes| {
            notes.extend(unknown_keys(item, &["locale", "name", "dir"]));
            let tag = text_field(item, "locale")?;
            let locale = parse_locale_tag(&tag)
                .ok_or_else(|| Issue::from(Reason::BadLanguage(tag)).at("locale"))?;
            let name = text_field(item, "name")?;
            if name.chars().any(char::is_control) || name.chars().count() > 64 {
                return Err(Issue::from(Reason::BadKey(name)).at("name"));
            }
            let dir = text_field(item, "dir")?;
            if relative_path(&dir).is_none() {
                return Err(Issue::from(Reason::BadPath(dir)).at("dir"));
            }
            if !locales_seen.insert(locale.clone()) {
                return Err(Issue::from(Reason::Duplicate(locale)).at("locale"));
            }
            Ok(Localization { locale, name, dir })
        });
    }

    /// 按界面语言 `locale` 和翻译表集合解析清单中的全部可本地化字段。
    pub fn apply_locales(&mut self, locales: &LocaleTables, locale: plinth_i18n::Locale) {
        self.apply_locale_tag(locales, locale.tag());
    }

    /// 按外部界面语言选择插件自身的 JSON 译文。
    pub fn apply_locale_tag(&mut self, locales: &LocaleTables, tag: &str) {
        locales::apply(self, locales, tag);
    }
}

fn templates(contributes: &Json, report: &mut Report) -> Vec<Template> {
    if let Some(entries) = contributes.get("templates").and_then(Json::as_array)
        && !(1..=MAX_TEMPLATES).contains(&entries.len())
    {
        let issue = Issue::from(Reason::TemplateCount).at("templates");
        report.top(issue.at("contributes"), true);
        return Vec::new();
    }
    let mut ids = BTreeSet::new();
    items(contributes, "templates", report, |item, _| {
        if let Some(issue) = unknown_keys(item, &["id", "title", "path"])
            .into_iter()
            .next()
        {
            return Err(issue);
        }
        let id = local_id(item)?;
        let title = text_field(item, "title")?;
        if !valid_label(&title, MAX_TITLE) {
            return Err(Issue::from(Reason::TemplateTitle).at("title"));
        }
        let raw = text_field(item, "path")?;
        let path = template_path(&raw)
            .ok_or_else(|| Issue::from(Reason::TemplatePath).at("path"))?
            .to_owned();
        if !ids.insert(id.clone()) {
            return Err(Issue::from(Reason::Duplicate(id)).at("id"));
        }
        Ok(Template { id, title, path })
    })
}

fn panels(contributes: &Json, templates: &[Template], report: &mut Report) -> Vec<Panel> {
    if let Some(entries) = contributes.get("panels").and_then(Json::as_array)
        && entries.len() != 1
    {
        let issue = Issue::from(Reason::PanelCount).at("panels");
        report.top(issue.at("contributes"), true);
        return Vec::new();
    }
    items(contributes, "panels", report, |item, _| {
        if let Some(issue) =
            unknown_keys(item, &["id", "title", "description", "actions", "groups"])
                .into_iter()
                .next()
        {
            return Err(issue);
        }
        let id = local_id(item)?;
        let title = text_field(item, "title")?;
        if !valid_label(&title, MAX_TITLE) {
            return Err(Issue::from(Reason::PanelTitle).at("title"));
        }
        let description = optional_string(item, "description")?;
        if !valid_label(&description, MAX_PANEL_DESCRIPTION) {
            return Err(Issue::from(Reason::PanelDescription).at("description"));
        }
        let has_actions = item.get("actions").is_some();
        let has_groups = item.get("groups").is_some();
        if !has_actions && !has_groups {
            return Err(Issue::from(Reason::PanelActions).at("actions"));
        }
        let groups = if has_groups {
            panel_groups(item, templates).map_err(|issue| issue.at("groups"))?
        } else {
            Vec::new()
        };
        let actions = if has_actions {
            panel_actions(item, templates).map_err(|issue| issue.at("actions"))?
        } else {
            groups
                .iter()
                .flat_map(|g| g.actions.iter().cloned())
                .collect()
        };
        let panel = Panel {
            id,
            title,
            description,
            actions,
            groups,
        };
        if panel.effective_actions().len() > MAX_TEMPLATES {
            return Err(Issue::from(Reason::PanelActions).at("actions"));
        }
        Ok(panel)
    })
}

fn panel_groups(item: &Json, templates: &[Template]) -> Result<Vec<PanelGroup>, Issue> {
    let entries = item
        .get("groups")
        .and_then(Json::as_array)
        .filter(|items| (1..=MAX_PANEL_GROUPS).contains(&items.len()))
        .ok_or(Reason::PanelGroupCount)?;
    let mut seen_across = BTreeSet::new();
    let mut groups = Vec::with_capacity(entries.len());
    for (g_idx, entry) in entries.iter().enumerate() {
        if entry.as_object().is_none() {
            return Err(Issue::from(Reason::Type(Expected::Object)).index(g_idx));
        }
        if let Some(issue) = unknown_keys(entry, &["title", "icon", "actions"])
            .into_iter()
            .next()
        {
            return Err(issue.index(g_idx));
        }
        let title = text_field(entry, "title").map_err(|issue| issue.index(g_idx))?;
        if !valid_label(&title, MAX_TITLE) {
            return Err(Issue::from(Reason::PanelGroupTitle)
                .at("title")
                .index(g_idx));
        }
        let icon = match entry.get("icon") {
            None => None,
            Some(value) => {
                let raw = issue::string(value).map_err(|issue| issue.at("icon").index(g_idx))?;
                if !keys::PANEL_GROUP_ICONS.contains(&raw.as_str()) {
                    return Err(Issue::from(Reason::NotOneOf(raw, keys::PANEL_GROUP_ICONS))
                        .at("icon")
                        .index(g_idx));
                }
                Some(raw)
            }
        };
        let actions =
            panel_actions(entry, templates).map_err(|issue| issue.at("actions").index(g_idx))?;
        for (a_idx, id) in actions.iter().enumerate() {
            if !seen_across.insert(id.clone()) {
                return Err(Issue::from(Reason::Duplicate(id.clone()))
                    .index(a_idx)
                    .at("actions")
                    .index(g_idx));
            }
        }
        groups.push(PanelGroup {
            title,
            icon,
            actions,
        });
    }
    Ok(groups)
}

fn panel_actions(item: &Json, templates: &[Template]) -> Result<Vec<String>, Issue> {
    let values = item
        .get("actions")
        .and_then(Json::as_array)
        .filter(|items| (1..=MAX_TEMPLATES).contains(&items.len()))
        .ok_or(Reason::PanelActions)?;
    let mut seen = BTreeSet::new();
    let mut actions = Vec::with_capacity(values.len());
    for (index, value) in values.iter().enumerate() {
        let Some(id) = value.as_str() else {
            return Err(Issue::from(Reason::Type(Expected::Text)).index(index));
        };
        // Only template IDs already validated in this package can become actions.
        if !templates.iter().any(|template| template.id == id) {
            return Err(Issue::from(Reason::PanelTemplate(id.to_owned())).index(index));
        }
        if !seen.insert(id) {
            return Err(Issue::from(Reason::Duplicate(id.to_owned())).index(index));
        }
        actions.push(id.to_owned());
    }
    Ok(actions)
}

fn valid_label(text: &str, limit: usize) -> bool {
    text.chars().count() <= limit
        && !text.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

/// A packable Markdown path, checked both at registration and at command invocation.
pub fn template_path(text: &str) -> Option<&Path> {
    let path = relative_path(text)?;
    let extension = path.extension()?.to_str()?;
    (!text.split('/').any(|part| part.starts_with('.'))
        && (extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown")))
    .then_some(path)
}

/// 返回清单文字顶层 `version` 字段中的有效版本，清单无效或没有有效版本时为 `None`。
pub fn manifest_version(text: &str) -> Option<String> {
    let (root, _) = Json::parse_jsonc_detailed(text).ok()?;
    let version = root.get("version")?.as_str()?;
    valid_version(version).then(|| version.to_owned())
}

/// 校验扩展标识：小写字母、数字、`.`、`-` 与 `_`，不以点号结尾，也不是 Windows 保留名。
pub fn valid_id(id: &str) -> bool {
    valid_dotted_id(id) && relative_path(id).is_some()
}

/// 校验局部标识：非空，只含小写字母、数字、`-` 与 `_`。
pub fn valid_local_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b))
}

fn valid_dotted_id(id: &str) -> bool {
    !id.is_empty()
        && !id.ends_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-_".contains(&b))
}

fn local_id(item: &Json) -> Result<String, Issue> {
    let id = text_field(item, "id")?;
    if valid_local_id(&id) {
        Ok(id)
    } else if valid_dotted_id(&id) {
        Err(Issue::from(Reason::DottedId(id)).at("id"))
    } else {
        Err(Issue::from(Reason::BadId(id)).at("id"))
    }
}

fn plugin_path(value: &Json) -> Result<PathBuf, Issue> {
    let text = issue::string(value)?;
    relative_path(&text)
        .map(Path::to_path_buf)
        .ok_or_else(|| Reason::BadPath(text).into())
}

/// 校验可在各平台使用的相对路径。
pub fn relative_path(text: &str) -> Option<&Path> {
    let valid = text.split('/').all(|part| {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part
                .chars()
                .any(|c| c.is_control() || r#"\:<>"|?*"#.contains(c))
            && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            && !["COM", "LPT"].iter().any(|prefix| {
                stem.strip_prefix(prefix).is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            })
    });
    valid.then(|| Path::new(text))
}

/// 校验扩展版本：语义化版本 `主.次.修订`，可带预发布与构建标识。
pub(crate) fn valid_version(version: &str) -> bool {
    let identifier = |part: &str| {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let number = |part: &str| {
        !part.is_empty()
            && (part.len() == 1 || !part.starts_with('0'))
            && part.bytes().all(|b| b.is_ascii_digit())
            && part.parse::<u64>().is_ok()
    };
    let (value, build) = version
        .split_once('+')
        .map_or((version, None), |(a, b)| (a, Some(b)));
    let (core, pre) = value
        .split_once('-')
        .map_or((value, None), |(a, b)| (a, Some(b)));
    core.split('.').count() == 3
        && core.split('.').all(number)
        && build.is_none_or(|build| build.split('.').all(identifier))
        && pre.is_none_or(|pre| {
            pre.split('.').all(|part| {
                identifier(part)
                    && (!part.bytes().all(|b| b.is_ascii_digit())
                        || part.len() == 1
                        || !part.starts_with('0'))
            })
        })
}

fn items<T>(
    contributes: &Json,
    field: &'static str,
    report: &mut Report,
    mut parse: impl FnMut(&Json, &mut Vec<Issue>) -> Result<T, Issue>,
) -> Vec<T> {
    let Some(value) = contributes.get(field) else {
        return Vec::new();
    };
    let Some(entries) = value.as_array() else {
        let issue = Issue::from(Reason::Type(Expected::Array)).at(field);
        report.top(issue.at("contributes"), true);
        return Vec::new();
    };
    let mut out = Vec::with_capacity(entries.len());
    for (index, item) in entries.iter().enumerate() {
        let mut notes = Vec::new();
        let parsed = parse(item, &mut notes);
        for note in notes {
            report.entry(field, index, item, note, false);
        }
        match parsed {
            Ok(value) => out.push(value),
            Err(issue) => report.entry(field, index, item, issue, true),
        }
    }
    out
}

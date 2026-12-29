//! 插件多语言翻译表的解析与清单引用替换。

use std::collections::{BTreeMap, BTreeSet};

use plinth_i18n::{Locale, t};

use crate::Json;

use super::{Issue, MAX_PANEL_DESCRIPTION, MAX_TITLE, Plugin, Reason, relative_path, valid_label};

/// 单个语言文件的字节上限（64 KiB）。
pub const MAX_LOCALE_BYTES: usize = 64 * 1024;

/// 单个插件最多读取的语言文件数。
pub const MAX_LOCALE_FILES: usize = 32;

/// 单个语言文件中的键值映射。
pub type LocaleTable = BTreeMap<String, String>;

/// 插件全部有效语言文件的翻译表集合，按规范化后的语言标签索引。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LocaleTables {
    tables: BTreeMap<String, LocaleTable>,
}

impl LocaleTables {
    /// 写入一份已解析的语言表。标签无效或已存在时忽略并返回 `false`。
    pub fn insert(&mut self, tag: &str, table: LocaleTable) -> bool {
        let Some(tag) = parse_locale_tag(tag) else {
            return false;
        };
        if self.tables.contains_key(&tag) {
            return false;
        }
        self.tables.insert(tag, table);
        true
    }

    /// 集合中是否没有任何语言表。
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }

    /// 按界面语言 `locale` 的回退顺序查找 `key` 对应的翻译文字。
    pub fn lookup(&self, locale: Locale, key: &str) -> Option<&str> {
        self.chain(locale.tag())
            .into_iter()
            .find_map(|table| table.get(key))
            .map(String::as_str)
    }

    fn chain(&self, locale: &str) -> Vec<&LocaleTable> {
        let mut order = fallback_for_tag(self.tables.keys().map(String::as_str), locale);
        // Manifest labels can ship in just one language. Keep the normal UI and English
        // preferences, then try the remaining tables per key in the catalog's stable order.
        let mut rest: Vec<_> = self
            .tables
            .keys()
            .map(String::as_str)
            .filter(|tag| !order.contains(tag))
            .collect();
        rest.sort_by_key(|tag| tag.to_ascii_lowercase());
        order.extend(rest);
        order.into_iter().map(|tag| &self.tables[tag]).collect()
    }
}

/// 按界面语言 `locale` 的回退顺序排列规范化后的语言标签 `tags`。
pub fn fallback_tags<'a>(tags: impl IntoIterator<Item = &'a str>, locale: Locale) -> Vec<&'a str> {
    fallback_for_tag(tags, locale.tag())
}

fn fallback_for_tag<'a>(tags: impl IntoIterator<Item = &'a str>, exact: &str) -> Vec<&'a str> {
    let tags: BTreeSet<&str> = tags.into_iter().collect();
    let language = exact.split('-').next().unwrap_or(exact);
    let mut seen = BTreeSet::new();
    let mut order = Vec::new();
    for tag in [exact, language] {
        if let Some(stored) = tags.get(tag)
            && seen.insert(*stored)
        {
            order.push(*stored);
        }
    }
    let mut related: Vec<&str> = (tags.iter().copied())
        .filter(|tag| tag.split('-').next() == Some(language))
        .collect();
    related.sort_by_key(|tag| {
        (
            script_of(tag) != script_of(exact),
            region_of(tag) != region_of(exact),
        )
    });
    for tag in related {
        if seen.insert(tag) {
            order.push(tag);
        }
    }
    for tag in ["en-US", "en"] {
        if let Some(stored) = tags.get(tag)
            && seen.insert(*stored)
        {
            order.push(*stored);
        }
    }
    order
}

fn script_of(tag: &str) -> Option<&str> {
    let mut parts = tag.split('-');
    let language = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    if let Some(script) = rest
        .first()
        .filter(|part| part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic()))
    {
        return Some(script);
    }
    (language == "zh").then(|| match region_of(tag) {
        Some("TW" | "HK" | "MO") => "Hant",
        _ => "Hans",
    })
}

fn region_of(tag: &str) -> Option<&str> {
    tag.split('-').skip(1).take(2).find(|part| {
        (part.len() == 2 && part.bytes().all(|b| b.is_ascii_uppercase()))
            || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// 从 `locales/` 下的文件名提取并规范化语言标签，例如 `zh-CN.json` 返回 `zh-CN`。
pub fn locale_tag_from_file_name(name: &str) -> Option<String> {
    if name.contains('/') || relative_path(name).is_none() {
        return None;
    }
    let stem = name.strip_suffix(".json")?;
    parse_locale_tag(stem)
}

/// 校验并规范化 BCP 47 语言标签（主语言、可选文字、可选地区与可选变体）。
pub fn parse_locale_tag(tag: &str) -> Option<String> {
    #[derive(Clone, Copy)]
    enum Stage {
        Language,
        Script,
        Region,
        Variant,
    }

    let mut parts = tag.split('-');
    let language = parts.next()?;
    if !(2..=3).contains(&language.len()) || !language.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut normalized = language.to_ascii_lowercase();
    let mut stage = Stage::Language;
    let mut variants = BTreeSet::new();

    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        let is_script = part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic());
        let is_region = (part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
            || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit()));
        let is_variant = (5..=8).contains(&part.len())
            || (part.len() == 4 && part.as_bytes()[0].is_ascii_digit());

        match stage {
            Stage::Language if is_script => {
                normalized.push('-');
                let mut bytes = part.bytes();
                if let Some(first) = bytes.next() {
                    normalized.push(first.to_ascii_uppercase() as char);
                }
                for byte in bytes {
                    normalized.push(byte.to_ascii_lowercase() as char);
                }
                stage = Stage::Script;
            }
            Stage::Language | Stage::Script if is_region => {
                normalized.push('-');
                normalized.push_str(&part.to_ascii_uppercase());
                stage = Stage::Region;
            }
            Stage::Language | Stage::Script | Stage::Region | Stage::Variant if is_variant => {
                let lower = part.to_ascii_lowercase();
                if !variants.insert(lower.clone()) {
                    return None;
                }
                normalized.push('-');
                normalized.push_str(&lower);
                stage = Stage::Variant;
            }
            _ => return None,
        }
    }
    Some(normalized)
}

/// 校验翻译键：以 ASCII 字母开头，只含字母、数字、`.`、`-` 与 `_`。
pub(crate) fn valid_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// 解析单个语言文件（JSONC 扁平字符串映射）。
pub fn parse_locale_table(text: &str) -> Option<LocaleTable> {
    let (root, _) = Json::parse_jsonc(text)?;
    let object = root.as_object()?;
    let mut table = LocaleTable::new();
    for (key, value) in object {
        if !valid_key(key) {
            return None;
        }
        let value = crate::run::text(value)?;
        table.insert(key.clone(), value);
    }
    Some(table)
}

/// 若整段文字恰为 `%<key>%` 引用则返回其中的键。
pub fn locale_reference(text: &str) -> Option<&str> {
    let key = text.strip_prefix('%')?.strip_suffix('%')?;
    valid_key(key).then_some(key)
}

pub(super) fn apply(plugin: &mut Plugin, locales: &LocaleTables, locale: &str) {
    let chain = locales.chain(locale);
    let mut reported = BTreeSet::new();
    let mut resolve = |text: &mut String, required: bool, problems: &mut Vec<String>| {
        let Some(key) = locale_reference(text) else {
            return;
        };
        let problem = match chain.iter().find_map(|table| table.get(key)) {
            None => t!("config-plugin-locale-missing-key", key = key),
            Some(value) if required && value.trim().is_empty() => {
                t!("config-plugin-locale-blank", key = key)
            }
            Some(value) => {
                value.clone_into(text);
                return;
            }
        };
        if reported.insert(key.to_owned()) {
            problems.push(problem);
        }
    };

    let problems = &mut plugin.problems;
    resolve(&mut plugin.name, true, problems);
    resolve(&mut plugin.description, false, problems);
    for theme in &mut plugin.icon_themes {
        resolve(&mut theme.label, true, problems);
    }
    // Keep the original key as a safe fallback for malformed translated labels.
    let mut label = |target: &mut String, required, limit, reason: Reason| {
        let mut translated = target.clone();
        resolve(&mut translated, required, problems);
        if valid_label(&translated, limit) {
            *target = translated;
        } else {
            problems.push(Issue::from(reason).text());
        }
    };
    for template in &mut plugin.templates {
        label(&mut template.title, true, MAX_TITLE, Reason::TemplateTitle);
    }
    for panel in &mut plugin.panels {
        label(&mut panel.title, true, MAX_TITLE, Reason::PanelTitle);
        label(
            &mut panel.description,
            false,
            MAX_PANEL_DESCRIPTION,
            Reason::PanelDescription,
        );
        for group in &mut panel.groups {
            label(&mut group.title, true, MAX_TITLE, Reason::PanelGroupTitle);
        }
    }
}

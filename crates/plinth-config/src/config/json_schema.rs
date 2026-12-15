//! 配置文件的 JSON Schema（Draft 2020-12）生成、关键词检索与点路径读写校验。

use std::collections::BTreeMap;
use std::path::Path;

use plinth_i18n::LocaleChoice;

use super::schema::Field;
use super::*;
use crate::files::write_atomic;
mod specs;
use specs::{Spec, section_specs, top_level_specs};

/// 配置项在 JSON Schema 中的基础值类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigValueKind {
    /// 布尔值。
    Boolean,
    /// 整数。
    Integer,
    /// 浮点数。
    Number,
    /// 字符串或枚举字符串。
    String,
    /// 字符串数组。
    StringArray,
    /// 字符串键值映射对象。
    StringMap,
    /// 快捷键映射对象（命令名 -> 按键序列数组）。
    ShortcutsMap,
}

impl ConfigValueKind {
    /// 返回对应的 JSON Schema `type` 名称。
    pub const fn schema_type(self) -> &'static str {
        match self {
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::String => "string",
            Self::StringArray => "array",
            Self::StringMap | Self::ShortcutsMap => "object",
        }
    }
}

/// 单项配置的机器可读元信息，供 JSON Schema 生成与 CLI 查询复用。
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigFieldMeta {
    /// 完整点分键名（如 `markdown.firstLineIndent` 或 `theme`）。
    pub path: String,
    /// 所属节名（顶层键为 `None`）。
    pub section: Option<&'static str>,
    /// 节内或顶层键名。
    pub key: &'static str,
    /// 值类型。
    pub kind: ConfigValueKind,
    /// 中英双语说明与检索关键词。
    pub description: &'static str,
    /// 默认值（用于文档与 Schema 提示）。
    pub default_value: Option<Json>,
    /// 可选枚举值（精确写入配置文件的字符串）。
    pub enum_values: Vec<&'static str>,
    /// 数值最小值限制。
    pub minimum: Option<f64>,
    /// 数值最大值限制。
    pub maximum: Option<f64>,
    /// 是否为仅保留兼容性的已废弃字段。
    pub deprecated: bool,
}

impl ConfigFieldMeta {
    fn to_schema_json(&self) -> Json {
        let mut pairs: Vec<(&str, Json)> = Vec::new();
        pairs.push(("type", Json::String(self.kind.schema_type().to_owned())));
        pairs.push(("description", Json::String(self.description.to_owned())));
        if let Some(default) = &self.default_value {
            pairs.push(("default", default.clone()));
        }
        if !self.enum_values.is_empty() {
            pairs.push((
                "enum",
                Json::Array(
                    self.enum_values
                        .iter()
                        .map(|v| Json::String((*v).to_owned()))
                        .collect(),
                ),
            ));
        }
        if let Some(min) = self.minimum {
            pairs.push(("minimum", Json::Number(min)));
        }
        if let Some(max) = self.maximum {
            pairs.push(("maximum", Json::Number(max)));
        }
        match self.kind {
            ConfigValueKind::StringArray => {
                pairs.push((
                    "items",
                    Json::object([("type", Json::String("string".into()))]),
                ));
            }
            ConfigValueKind::StringMap => {
                pairs.push((
                    "additionalProperties",
                    Json::object([("type", Json::String("string".into()))]),
                ));
            }
            ConfigValueKind::ShortcutsMap => {
                pairs.push((
                    "additionalProperties",
                    Json::object([
                        ("type", Json::String("array".into())),
                        (
                            "items",
                            Json::object([("type", Json::String("string".into()))]),
                        ),
                    ]),
                ));
            }
            _ => {}
        }
        if self.deprecated {
            pairs.push(("deprecated", Json::Bool(true)));
        }
        Json::object(pairs)
    }

    /// 转为供 CLI 输出的紧凑 JSON 描述对象。
    pub fn to_summary_json(&self) -> Json {
        let mut obj = self.to_schema_json();
        if let Json::Object(ref mut map) = obj {
            map.insert("path".to_owned(), Json::String(self.path.clone()));
            if let Some(sec) = self.section {
                map.insert("section".to_owned(), Json::String(sec.to_owned()));
            }
            map.insert("key".to_owned(), Json::String(self.key.to_owned()));
        }
        obj
    }
}

/// 修改配置文件单个键的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigEditResult {
    /// 规范点路径（如 `markdown.firstLineIndent`）。
    pub path: String,
    /// 修改前文件中的原始值（未设置时为 `None`）。
    pub old_value: Option<Json>,
    /// 修改后的值（`unset` 时为 `None`）。
    pub new_value: Option<Json>,
    /// 是否仅预览未落盘。
    pub dry_run: bool,
    /// 如触发备份，记录备份路径。
    pub backup: Option<PathBuf>,
}

/// 读写或校验配置键时的错误类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigEditError {
    /// 键名不存在。
    UnknownKey(String),
    /// 值不符合配置项类型、枚举或范围约束。
    InvalidValue(String),
    /// 文件系统读写失败。
    Io(String),
}

impl std::fmt::Display for ConfigEditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownKey(k) => write!(f, "unknown config key: {k}"),
            Self::InvalidValue(msg) | Self::Io(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ConfigEditError {}

fn spec_to_meta(section: Option<&'static str>, spec: Spec) -> ConfigFieldMeta {
    let path = match section {
        Some(sec) => format!("{sec}.{}", spec.key),
        None => spec.key.to_owned(),
    };
    ConfigFieldMeta {
        path,
        section,
        key: spec.key,
        kind: spec.kind,
        description: spec.description,
        default_value: spec.default_value,
        enum_values: spec.enum_values,
        minimum: spec.range.map(|(min, _)| min),
        maximum: spec.range.map(|(_, max)| max),
        deprecated: spec.deprecated,
    }
}

/// 返回全量配置项的平坦元信息列表（顺序与 `Config::SECTIONS` / `TOP_LEVEL` 一致）。
pub fn config_schema_entries() -> Vec<ConfigFieldMeta> {
    let mut out = Vec::new();
    for (sec, _, specs) in section_specs() {
        for spec in specs {
            out.push(spec_to_meta(Some(sec), spec));
        }
    }
    for spec in top_level_specs() {
        out.push(spec_to_meta(None, spec));
    }
    out
}

/// 生成 Plinth 配置文件 `config.json` 的 JSON Schema（Draft 2020-12）。
pub fn config_json_schema() -> Json {
    let mut top_props = BTreeMap::new();
    for (sec, sec_desc, specs) in section_specs() {
        let mut sec_props = BTreeMap::new();
        for spec in specs {
            let meta = spec_to_meta(Some(sec), spec);
            sec_props.insert(meta.key.to_owned(), meta.to_schema_json());
        }
        let sec_schema = Json::object([
            ("type", Json::String("object".into())),
            ("description", Json::String(sec_desc.to_owned())),
            ("additionalProperties", Json::Bool(false)),
            ("properties", Json::Object(sec_props)),
        ]);
        top_props.insert(sec.to_owned(), sec_schema);
    }
    for spec in top_level_specs() {
        let meta = spec_to_meta(None, spec);
        top_props.insert(meta.key.to_owned(), meta.to_schema_json());
    }
    Json::object([
        (
            "$schema",
            Json::String("https://json-schema.org/draft/2020-12/schema".into()),
        ),
        ("title", Json::String("Plinth config.json v1".into())),
        (
            "description",
            Json::String(
                "User configuration file schema for Plinth (JSON / JSONC). 用户级配置文件 Schema。"
                    .into(),
            ),
        ),
        ("type", Json::String("object".into())),
        ("additionalProperties", Json::Bool(true)),
        ("properties", Json::Object(top_props)),
    ])
}

fn find_field(dot_path: &str) -> Option<(Option<&'static str>, &'static Field<Config>)> {
    if let Some((sec, key)) = dot_path.split_once('.') {
        let &(sec_name, fields) = Config::SECTIONS.iter().find(|&&(s, _)| s == sec)?;
        let field = Config::find(fields, key)?;
        return Some((Some(sec_name), field));
    }
    let field = Config::find(Config::TOP_LEVEL, dot_path)?;
    Some((None, field))
}

impl Config {
    /// 按点分路径读取当前已配置的值（未设置时返回 `Ok(None)`）。
    ///
    /// # Errors
    ///
    /// `dot_path` 不对应任何已知配置项时返回错误说明。
    pub fn get_value_at(&self, dot_path: &str) -> Result<Option<Json>, String> {
        let Some((_, field)) = find_field(dot_path) else {
            return Err(format!("unknown config key: {dot_path}"));
        };
        Ok((field.write)(self))
    }

    /// 校验并更新配置文件中的单个配置项（或移除为默认值），支持 `dry_run` 预览与 JSONC 备份。
    ///
    /// # Errors
    ///
    /// 键名不存在、值不合法或磁盘读写失败时返回 [`ConfigEditError`]。
    pub fn set_value_in_file(
        path: &Path,
        dot_path: &str,
        value: Option<Json>,
        dry_run: bool,
    ) -> Result<ConfigEditResult, ConfigEditError> {
        if dot_path == "$schema" {
            return set_schema_field_in_file(path, value, dry_run);
        }
        let Some((section, field)) = find_field(dot_path) else {
            return Err(ConfigEditError::UnknownKey(dot_path.to_owned()));
        };

        if let Some(ref val) = value {
            let probe = match section {
                Some(sec) => Json::object([(sec, Json::object([(field.key, val.clone())]))]),
                None => Json::object([(field.key, val.clone())]),
            };
            let (_, problems) = Config::parse(&probe.write(0));
            if !problems.is_empty() {
                return Err(ConfigEditError::InvalidValue(problems.join("; ")));
            }
        }

        let old_bytes = match plinth_backend::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(ConfigEditError::Io(e.to_string())),
        };
        let parsed = if old_bytes.trim_ascii().is_empty() {
            Some((Json::Object(BTreeMap::new()), false))
        } else {
            std::str::from_utf8(&old_bytes)
                .ok()
                .and_then(Json::parse_jsonc)
        };
        let comments = parsed.as_ref().is_some_and(|&(_, c)| c);
        let mut root_map = parsed
            .as_ref()
            .and_then(|(root, _)| root.as_object())
            .cloned()
            .unwrap_or_default();

        let old_value = match section {
            Some(sec) => root_map
                .get(sec)
                .and_then(Json::as_object)
                .and_then(|m| m.get(field.key))
                .cloned(),
            None => root_map.get(field.key).cloned(),
        };

        let new_value = match &value {
            Some(val) => {
                // 使用校验并规范化后的写回值（例如 `ui.accentColor` 大写归一化）。
                let probe = match section {
                    Some(sec) => Json::object([(sec, Json::object([(field.key, val.clone())]))]),
                    None => Json::object([(field.key, val.clone())]),
                };
                let (cfg, _) = Config::parse(&probe.write(0));
                (field.write)(&cfg).or_else(|| Some(val.clone()))
            }
            None => None,
        };

        let mut backup = None;
        if !dry_run {
            if (parsed.is_none() || comments) && !old_bytes.trim_ascii().is_empty() {
                let bak_path = path.with_extension("json.bak");
                if let Some(parent) = bak_path.parent() {
                    plinth_backend::fs::create_dir_all(parent)
                        .map_err(|e| ConfigEditError::Io(e.to_string()))?;
                }
                plinth_backend::fs::write(&bak_path, &old_bytes)
                    .map_err(|e| ConfigEditError::Io(e.to_string()))?;
                backup = Some(bak_path);
            }

            match (section, &new_value) {
                (Some(sec), Some(val)) => {
                    let mut sec_map = root_map
                        .get(sec)
                        .and_then(Json::as_object)
                        .cloned()
                        .unwrap_or_default();
                    sec_map.insert(field.key.to_owned(), val.clone());
                    root_map.insert(sec.to_owned(), Json::Object(sec_map));
                }
                (Some(sec), None) => {
                    if let Some(mut sec_map) = root_map.get(sec).and_then(Json::as_object).cloned()
                    {
                        sec_map.remove(field.key);
                        if sec_map.is_empty() {
                            root_map.remove(sec);
                        } else {
                            root_map.insert(sec.to_owned(), Json::Object(sec_map));
                        }
                    }
                }
                (None, Some(val)) => {
                    root_map.insert(field.key.to_owned(), val.clone());
                }
                (None, None) => {
                    root_map.remove(field.key);
                }
            }

            let mut text = Json::Object(root_map).write(0);
            text.push('\n');
            write_atomic(path, &text).map_err(|e| ConfigEditError::Io(e.to_string()))?;
        }

        Ok(ConfigEditResult {
            path: dot_path.to_owned(),
            old_value,
            new_value,
            dry_run,
            backup,
        })
    }
}

fn set_schema_field_in_file(
    path: &Path,
    value: Option<Json>,
    dry_run: bool,
) -> Result<ConfigEditResult, ConfigEditError> {
    let normalized = match value {
        Some(Json::String(s)) if !s.trim().is_empty() => Some(Json::String(s.trim().to_owned())),
        Some(_) => {
            return Err(ConfigEditError::InvalidValue(
                "$schema must be a non-empty string".into(),
            ));
        }
        None => None,
    };
    let old_bytes = match plinth_backend::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(ConfigEditError::Io(e.to_string())),
    };
    let parsed = if old_bytes.trim_ascii().is_empty() {
        Some((Json::Object(BTreeMap::new()), false))
    } else {
        std::str::from_utf8(&old_bytes)
            .ok()
            .and_then(Json::parse_jsonc)
    };
    let comments = parsed.as_ref().is_some_and(|&(_, c)| c);
    let mut root_map = parsed
        .as_ref()
        .and_then(|(root, _)| root.as_object())
        .cloned()
        .unwrap_or_default();
    let old_value = root_map.get("$schema").cloned();
    let mut backup = None;
    if !dry_run {
        if (parsed.is_none() || comments) && !old_bytes.trim_ascii().is_empty() {
            let bak_path = path.with_extension("json.bak");
            if let Some(parent) = bak_path.parent() {
                plinth_backend::fs::create_dir_all(parent)
                    .map_err(|e| ConfigEditError::Io(e.to_string()))?;
            }
            plinth_backend::fs::write(&bak_path, &old_bytes)
                .map_err(|e| ConfigEditError::Io(e.to_string()))?;
            backup = Some(bak_path);
        }
        match &normalized {
            Some(val) => {
                root_map.insert("$schema".to_owned(), val.clone());
            }
            None => {
                root_map.remove("$schema");
            }
        }
        let mut text = Json::Object(root_map).write(0);
        text.push('\n');
        write_atomic(path, &text).map_err(|e| ConfigEditError::Io(e.to_string()))?;
    }
    Ok(ConfigEditResult {
        path: "$schema".to_owned(),
        old_value,
        new_value: normalized,
        dry_run,
        backup,
    })
}

#[allow(dead_code)]
fn _locale_check() {
    let _ = LocaleChoice::Auto;
}

//! 配置文件的 JSON Schema（Draft 2020-12）生成。

use std::collections::BTreeMap;

use super::*;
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
    /// 枚举写出字符串，读取时兼容旧版布尔值。
    StringWithBooleanAlias,
    /// 导出倍率写出字符串，读取时也接受对应的数值。
    StringWithScaleAlias,
    /// 字符串数组。
    StringArray,
    /// 字符串键值映射对象。
    StringMap,
    /// 快捷键映射对象（命令名 -> 按键序列数组）。
    ShortcutsMap,
}

impl ConfigValueKind {
    /// 返回规范写出值对应的 JSON Schema `type` 名称。
    pub const fn schema_type(self) -> &'static str {
        match self {
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::String | Self::StringWithBooleanAlias | Self::StringWithScaleAlias => "string",
            Self::StringArray => "array",
            Self::StringMap | Self::ShortcutsMap => "object",
        }
    }
}

/// 单项配置的机器可读元信息，用于生成 JSON Schema。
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
        let mut constraints = vec![("type", Json::String(self.kind.schema_type().to_owned()))];
        pairs.push(("description", Json::String(self.description.to_owned())));
        if let Some(default) = &self.default_value {
            pairs.push(("default", default.clone()));
        }
        if !self.enum_values.is_empty() {
            let numeric = matches!(
                self.kind,
                ConfigValueKind::Integer | ConfigValueKind::Number
            );
            constraints.push((
                "enum",
                Json::Array(
                    self.enum_values
                        .iter()
                        .map(|v| {
                            if numeric {
                                Json::Number(v.parse().expect("valid numeric enum"))
                            } else {
                                Json::String((*v).to_owned())
                            }
                        })
                        .collect(),
                ),
            ));
        }
        let alias = match self.kind {
            ConfigValueKind::StringWithBooleanAlias => {
                Some(Json::object([("type", Json::String("boolean".into()))]))
            }
            ConfigValueKind::StringWithScaleAlias => {
                let scales = ExportImageScale::ALL
                    .into_iter()
                    .map(|scale| Json::Number(f64::from(scale.as_f32())))
                    .collect();
                Some(Json::object([("enum", Json::Array(scales))]))
            }
            _ => None,
        };
        if let Some(alias) = alias {
            pairs.push(("oneOf", Json::Array(vec![Json::object(constraints), alias])));
        } else {
            pairs.extend(constraints);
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
}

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

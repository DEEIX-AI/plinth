//! 可在本机表单中编辑的插件字段和参数值。密钥、路径选择和外部发现留给专用交互。
use plinth_config::{
    Json,
    plugin::{
        Command, Dialog, DialogField, Input, InputType, Plugin, Reference, Setting, SettingType,
        references, setting_text,
    },
};
use plinth_ext::ExtensionsState;
use std::{collections::BTreeMap, path::Path};

/// 一次交互中经校验的字段。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Values {
    /// 已持久化的设置或正在编辑的草稿。
    pub settings: BTreeMap<String, Json>,
    /// 此次执行的输入。仅显式启用记忆的非敏感输入可以持久化。
    pub inputs: BTreeMap<String, Json>,
}

/// 当前支持的字段定义。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Schema {
    /// 有效的持久设置。
    pub settings: Vec<Setting>,
    /// 可在执行前询问的输入。
    pub inputs: Vec<Input>,
    /// 声明式表单。
    pub dialogs: Vec<Dialog>,
}

/// 当前表单的一个字段。两种命名空间分开保存。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    /// 插件设置。
    Setting(String),
    /// 命令输入。
    Input(String),
}
impl Field {
    /// 字段的插件内标识。
    pub fn key(&self) -> &str {
        match self {
            Self::Setting(k) | Self::Input(k) => k,
        }
    }
    // 设置全局共享，运行输入按工作区根目录隔离。无项目时只保留当次草稿。
    fn storage_key(&self, project: Option<&Path>) -> Option<String> {
        match self {
            Self::Setting(k) => Some(k.clone()),
            Self::Input(k) => Some(format!("@input:{k}:{}", project?.to_str()?)),
        }
    }
    /// 读取当前值。
    pub fn get<'a>(&self, values: &'a Values) -> Option<&'a Json> {
        match self {
            Self::Setting(k) => values.settings.get(k),
            Self::Input(k) => values.inputs.get(k),
        }
    }
    /// 设置草稿值。
    pub fn put(&self, values: &mut Values, value: Json) {
        match self {
            Self::Setting(k) => values.settings.insert(k.clone(), value),
            Self::Input(k) => values.inputs.insert(k.clone(), value),
        };
    }
}

/// 宿主可编辑的普通设置。
pub fn supports_setting(s: &Setting) -> bool {
    !s.multiline
        && s.discover.is_none()
        && matches!(
            s.kind,
            SettingType::String
                | SettingType::Boolean
                | SettingType::Choice
                | SettingType::Number
                | SettingType::Flags
        )
}
/// 宿主可询问的普通输入。
pub fn supports_input(i: &Input) -> bool {
    i.discover.is_none()
        && matches!(
            i.kind,
            InputType::Text
                | InputType::Boolean
                | InputType::Choice
                | InputType::Number
                | InputType::Flags
        )
}

impl Schema {
    /// 提取与本机表单兼容的字段。
    pub fn new(plugin: &Plugin) -> Self {
        let mut result = Self {
            settings: plugin
                .settings
                .iter()
                .filter(|s| supports_setting(s))
                .cloned()
                .collect(),
            inputs: plugin
                .inputs
                .iter()
                .filter(|s| supports_input(s))
                .cloned()
                .collect(),
            dialogs: Vec::new(),
        };
        result.dialogs = plugin
            .dialogs
            .iter()
            .filter(|d| {
                d.platforms.contains(plinth_config::plugin::Platform::LOCAL)
                    && d.fields.iter().all(|f| match f {
                        DialogField::Setting(k, _) => result.setting(k).is_some(),
                        DialogField::Input(k, _) => result.input(k).is_some(),
                        DialogField::Button(_) => false,
                    })
            })
            .cloned()
            .collect();
        result
    }
    /// 按标识查找设置。
    pub fn setting(&self, k: &str) -> Option<&Setting> {
        self.settings.iter().find(|s| s.key == k)
    }
    /// 按标识查找输入。
    pub fn input(&self, k: &str) -> Option<&Input> {
        self.inputs.iter().find(|s| s.key == k)
    }
    /// 从当前状态恢复合法字段值。已改变约束的旧值不会传给命令。
    pub fn values(&self, state: &ExtensionsState, id: &str, project: Option<&Path>) -> Values {
        let mut v = Values::default();
        let stored = |field: Field| {
            Json::parse(
                &state
                    .config
                    .get(id)?
                    .get(&field.storage_key(project)?)?
                    .to_string(),
            )
        };
        for s in &self.settings {
            let saved = stored(Field::Setting(s.key.clone())).filter(|value| s.accepts(value));
            v.settings
                .insert(s.key.clone(), saved.unwrap_or_else(|| s.default.clone()));
        }
        for i in self.inputs.iter().filter(|i| i.remember) {
            if let Some(value) = stored(Field::Input(i.key.clone())).filter(|v| i.accepts_value(v))
            {
                v.inputs.insert(i.key.clone(), value);
            }
        }
        v
    }
    /// 只保存已提交且通过声明校验的字段。
    pub fn store(
        &self,
        state: &mut ExtensionsState,
        id: &str,
        project: Option<&Path>,
        values: &Values,
        fields: &[Field],
    ) {
        for field in fields {
            let Some(value) = field.get(values) else {
                continue;
            };
            let save = match field {
                Field::Setting(k) => self.setting(k).is_some_and(|s| s.accepts(value)),
                Field::Input(k) => self
                    .input(k)
                    .is_some_and(|i| i.remember && i.accepts_value(value)),
            };
            if save
                && let Some(key) = field.storage_key(project)
                && let Ok(v) = serde_json::from_str(&value.compact())
            {
                state.config.entry(id.into()).or_default().insert(key, v);
            }
        }
    }
    /// 校验文本输入、布尔值、数值或选项。多选使用 JSON 字符串数组。
    pub fn parse(&self, field: &Field, raw: &str) -> Option<Json> {
        match field {
            Field::Setting(k) => {
                let s = self.setting(k)?;
                let v = match s.kind {
                    SettingType::Boolean | SettingType::Flags => Json::parse(raw)?,
                    SettingType::Choice => Json::String(raw.into()),
                    _ => s.from_input(raw)?,
                };
                s.accepts(&v).then_some(v)
            }
            Field::Input(k) => {
                let i = self.input(k)?;
                if i.required && raw.trim().is_empty() {
                    return None;
                }
                let v = match i.kind {
                    InputType::Boolean | InputType::Flags => Json::parse(raw)?,
                    InputType::Number => Json::Number(raw.trim().parse().ok()?),
                    _ => Json::String(raw.into()),
                };
                i.accepts_value(&v).then_some(v)
            }
        }
    }
    /// 按清单顺序询问命令引用的字段，同一输入只询问一次。
    pub fn required_fields(&self, c: &Command) -> Vec<Field> {
        self.inputs
            .iter()
            .filter(|i| {
                c.fields()
                    .flat_map(references)
                    .any(|(_, r)| matches!(r,Some(Reference::Input(k)) if k==i.key))
            })
            .map(|i| Field::Input(i.key.clone()))
            .collect()
    }
}

impl Values {
    /// 将单个设置或输入作为文字参数使用。
    pub fn text(&self, r: Reference<'_>) -> Option<String> {
        match r {
            Reference::Setting(k) => self.settings.get(k),
            Reference::Input(k) => self.inputs.get(k),
            _ => None,
        }
        .map(setting_text)
    }
}

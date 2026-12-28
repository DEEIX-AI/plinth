//! 资源扩展启用状态与当前语言包状态（`extensions-state.json`）。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 持久化在配置目录 `extensions-state.json` 中的扩展状态。
///
/// 不使用 `deny_unknown_fields`，以便兼容旧版状态文件中残留的 `grants`、`config`、`active_keymap` 等字段。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionsState {
    /// 状态文件模式版本（当前为 `1`）。
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// 各扩展的显式启停状态。
    #[serde(default)]
    pub enabled: BTreeMap<String, bool>,
    /// 当前启用的外部语言包标识（`"<ext_id>:<locale>"`）。
    #[serde(default)]
    pub active_locale: Option<String>,
}

const fn default_schema_version() -> u32 {
    1
}

impl Default for ExtensionsState {
    fn default() -> Self {
        Self {
            schema_version: 1,
            enabled: BTreeMap::new(),
            active_locale: None,
        }
    }
}

impl ExtensionsState {
    /// 从 JSON 文本解析状态文件；格式损坏时回退为默认空状态，不阻塞启动。
    pub fn parse(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// 序列化为带缩进的 JSON 文本。
    ///
    /// # Errors
    ///
    /// 序列化失败时返回 `serde_json::Error`。
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// 只有已明确启用的资源扩展才可加载。仅扫描到文件不算用户已确认安装。
    pub fn is_enabled(&self, id: &str) -> bool {
        self.enabled.get(id) == Some(&true)
    }

    /// 确认安装资源包后，首次记录为启用。重装保留原选择，返回是否需要保存。
    pub fn enable_on_install(&mut self, id: &str) -> bool {
        if self.enabled.contains_key(id) {
            return false;
        }
        self.set_enabled(id, true);
        true
    }

    /// 设置扩展启停状态。
    pub fn set_enabled(&mut self, id: &str, enabled: bool) {
        self.enabled.insert(id.to_owned(), enabled);
    }
}

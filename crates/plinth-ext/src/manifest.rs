//! 扩展清单 `plinth-extension.toml` v1 与 L0 资源清单的数据模型。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::permissions::Permissions;

/// `plinth-extension.toml` 当前支持的模式版本号。
pub const SCHEMA_VERSION: u32 = 1;

/// 扩展包 ID 的最大长度（字节）。
pub const MAX_ID_LEN: usize = 64;

/// 扩展能力层级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Tier {
    /// 纯声明式扩展：零代码、零进程启动、零网络请求。
    L0,
    /// 外部命令或宿主代理 HTTP 协议插件。
    L1,
}

/// 扩展适用的操作系统平台。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetOs {
    /// macOS 平台。
    Macos,
    /// Windows 平台。
    Windows,
    /// Linux 及类 Unix 平台。
    Linux,
}

impl TargetOs {
    /// 返回当前编译目标对应的平台。
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// 判断可选平台限制列表是否覆盖当前平台；为空时表示全平台可用。
    pub fn matches_current(list: Option<&[Self]>) -> bool {
        match list {
            None => true,
            Some(items) => items.contains(&Self::current()),
        }
    }
}

/// 解析后的 `plinth-extension.toml` 清单。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// 清单格式版本，目前固定为 `1`。
    pub schema_version: u32,
    /// 唯一扩展包 ID（`author.name` 格式，且必须与目录名相同）。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 语义化版本号（SemVer）。
    pub version: String,
    /// 作者名称。
    pub author: String,
    /// 简短功能描述。
    pub description: String,
    /// 商店分类标签列表。
    #[serde(default)]
    pub tags: Vec<String>,
    /// 可选平台限制；省略时全平台可用。
    #[serde(default)]
    pub os: Option<Vec<TargetOs>>,
    /// 可选最低兼容的 Plinth 版本（SemVer）。
    #[serde(default)]
    pub min_plinth_version: Option<String>,
    /// 是否从公开商店列表隐藏。
    #[serde(default)]
    pub unlisted: Option<bool>,
    /// L1 扩展的最小权限声明；L0 扩展必须省略。
    #[serde(default)]
    pub permissions: Option<Permissions>,
    /// 扩展向 Plinth 贡献的能力集合。
    #[serde(default)]
    pub contributes: Contributes,
}

impl Manifest {
    /// 根据清单声明推导扩展的能力层级（[`Tier::L0`] 或 [`Tier::L1`]）。
    pub fn tier(&self) -> Tier {
        if self.permissions.is_some() || self.contributes.has_l1() {
            Tier::L1
        } else {
            Tier::L0
        }
    }
}

/// 扩展贡献点集合（包含 L0 声明式资产与 L1 执行能力）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contributes {
    /// L0：随包提供的子主题目录列表（每个目录下含 `theme.toml`）。
    #[serde(default)]
    pub themes: Vec<String>,
    /// L0：随包提供的声明式样式覆盖层 TOML 文件列表。
    #[serde(default)]
    pub style_overlays: Vec<String>,
    /// L0：界面多语言翻译包（Fluent `.ftl` 目录）。
    #[serde(default)]
    pub localizations: Vec<LocalizationContribution>,
    /// 仅兼容旧版清单，忽略该目录，不读文件也不再写出此字段。
    #[serde(default, rename = "templates", skip_serializing)]
    pub legacy_templates: Option<String>,
    /// L0：`/` 斜杠插入片段清单路径（TOML 或 JSON）。
    #[serde(default)]
    pub snippets: Option<String>,
    /// L0：自定义键位方案列表。
    #[serde(default)]
    pub keymaps: Vec<KeymapContribution>,
    /// L0：自定义 LaTeX 数学宏映射（宏名不含前导 `\`）。
    #[serde(default)]
    pub tex_macros: BTreeMap<String, String>,

    /// L1：围栏代码块渲染器列表（源码转 SVG）。
    #[serde(default)]
    pub fence_renderers: Vec<FenceRendererContribution>,
    /// L1：图床上传器列表。
    #[serde(default)]
    pub image_uploaders: Vec<ImageUploaderContribution>,
    /// L1：命令面板文档命令列表。
    #[serde(default)]
    pub commands: Vec<CommandContribution>,
    /// L1：文档导出与发布适配器列表。
    #[serde(default)]
    pub publish_adapters: Vec<PublishAdapterContribution>,
    /// L1：自动生成原生设置表单的配置模式。
    #[serde(default)]
    pub configuration: Option<ConfigurationSchema>,
}

impl Contributes {
    /// 是否声明了任何 L1 能力或原生配置表单。
    pub fn has_l1(&self) -> bool {
        !self.fence_renderers.is_empty()
            || !self.image_uploaders.is_empty()
            || !self.commands.is_empty()
            || !self.publish_adapters.is_empty()
            || self.configuration.is_some()
    }
}

/// L0 多语言翻译包贡献项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalizationContribution {
    /// BCP 47 语言标签，例如 `ja`、`de-DE`。
    pub locale: String,
    /// 语言菜单中展示的本地化名称，例如 `日本語`。
    pub name: String,
    /// 存放 `.ftl` 文件的相对目录路径。
    pub dir: String,
}

/// L0 键位方案贡献项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapContribution {
    /// 方案在扩展内的唯一标识。
    pub id: String,
    /// 在快捷键设置中显示的名称。
    pub title: String,
    /// 键位定义文件相对路径（TOML 或 JSON）。
    pub path: String,
}

/// L1 能力执行器描述。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerSpec {
    /// 执行器类型：`command` 或 `kroki`。
    pub kind: RunnerKind,
    /// 外部命令名或包内 `scripts/` 下的相对脚本路径；`kroki` 类型可省略。
    #[serde(default)]
    pub program: Option<String>,
    /// 传给程序的固定参数列表。
    #[serde(default)]
    pub args: Vec<String>,
}

/// L1 执行器种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunnerKind {
    /// 独立子进程 `stdin`/`stdout` JSON 协议。
    Command,
    /// 宿主代发的 Kroki SVG 请求。
    Kroki,
}

/// L1 围栏代码块渲染器声明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FenceRendererContribution {
    /// 渲染器标识。
    pub id: String,
    /// 支持的代码块语言标签（如 `["d2"]`）。
    pub langs: Vec<String>,
    /// 展示标题。
    pub title: String,
    /// 执行器配置。
    pub runner: RunnerSpec,
    /// 可选超时上限（毫秒）。
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

/// L1 图床上传器声明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageUploaderContribution {
    /// 上传器标识。
    pub id: String,
    /// 展示标题。
    pub title: String,
    /// 执行器配置。
    pub runner: RunnerSpec,
    /// 可选超时上限（毫秒）。
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

/// L1 命令面板文档命令声明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandContribution {
    /// 命令标识。
    pub id: String,
    /// 命令面板展示标题。
    pub title: String,
    /// 可选分类名称。
    #[serde(default)]
    pub category: Option<String>,
    /// 执行器配置。
    pub runner: RunnerSpec,
    /// 可选超时上限（毫秒）。
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

/// 发布适配器支持的附加能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PublishCapability {
    /// 支持先推送为草稿。
    Draft,
    /// 支持附带本地媒体资源。
    Media,
}

/// L1 导出与发布适配器声明。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishAdapterContribution {
    /// 适配器标识。
    pub id: String,
    /// 展示标题。
    pub title: String,
    /// 支持的附加能力列表。
    #[serde(default)]
    pub capabilities: Vec<PublishCapability>,
    /// 执行器配置。
    pub runner: RunnerSpec,
    /// 可选超时上限（毫秒）。
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

/// L1 扩展的原生设置表单模式。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigurationSchema {
    /// 设置分组标题。
    pub title: String,
    /// 配置项字典，键为配置字段名。
    #[serde(default)]
    pub properties: BTreeMap<String, ConfigProperty>,
}

/// 单个扩展配置项的模式定义。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigProperty {
    /// 字段类型。
    #[serde(rename = "type")]
    pub kind: PropertyType,
    /// 界面显示名称。
    pub title: String,
    /// 可选说明文字。
    #[serde(default)]
    pub description: Option<String>,
    /// 可选默认值。
    #[serde(default)]
    pub default: Option<serde_json::Value>,
    /// 可选枚举候选项。
    #[serde(rename = "enum", default)]
    pub enum_values: Vec<serde_json::Value>,
    /// 与 `enum` 一一对应的展示标签。
    #[serde(default)]
    pub enum_labels: Vec<String>,
    /// 条件显隐依赖，例如 `{ backend = "kroki" }`。
    #[serde(default)]
    pub when: BTreeMap<String, serde_json::Value>,
    /// 可选字符串格式提示。
    #[serde(default)]
    pub format: Option<String>,
}

/// 配置字段类型枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PropertyType {
    /// 开关布尔值。
    Boolean,
    /// 单行文本。
    String,
    /// 数值。
    Number,
    /// 密钥输入（隔离存储，不进入明文配置）。
    Secret,
    /// 本地文件路径选择。
    File,
}

/// L0 `/` 片段文件的外层结构。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnippetsFile {
    /// 片段条目列表。
    #[serde(default)]
    pub snippets: Vec<SnippetEntry>,
}

/// 单条 `/` 斜杠插入片段定义。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnippetEntry {
    /// 片段唯一标识。
    pub id: String,
    /// 菜单展示名称。
    pub title: String,
    /// 供 `/` 筛选的别名与关键词。
    #[serde(default)]
    pub keywords: Vec<String>,
    /// 插入的 Markdown 文本，可使用 `$0` 或 `\u{0001}` 标记光标位置。
    pub body: String,
    /// 为 `true` 时作为行内文本插入光标处；否则按块级内容插入。
    #[serde(default)]
    pub inline: bool,
    /// 可选补充说明。
    #[serde(default)]
    pub description: Option<String>,
}

/// L0 自定义键位方案文件的外层结构。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapFile {
    /// 可选继承的内置方案名（`idea` 或 `vscode`）。
    #[serde(default)]
    pub base: Option<String>,
    /// 命令 ID 到按键写法列表的映射；空列表表示清除绑定。
    #[serde(default)]
    pub shortcuts: BTreeMap<String, Vec<String>>,
}

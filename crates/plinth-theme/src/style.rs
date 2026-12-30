//! 排版参数及主题的已解析变体。

use std::path::PathBuf;

use crate::{Palette, Rgba};

/// 主题面向的系统外观。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    /// 浅色。
    Light,
    /// 深色。
    Dark,
    /// 根据系统外观使用同一主题的对应变体。
    Auto,
}

/// 主题的展示与标识数据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeMeta {
    /// 稳定标识。
    pub id: String,
    /// 展示名称。
    pub name: String,
    /// 主题版本。
    pub version: String,
    /// 作者名。
    pub author: Option<String>,
    /// 已安装文件图标包的稳定标识，仅在跟随主题时使用。
    pub file_icon_theme: Option<String>,
    /// 主题简介。
    pub description: Option<String>,
    /// 支持的系统外观。
    pub scheme: Scheme,
}

/// 一份已通过路径检查的随包字体声明。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontAsset {
    /// 可在排版配置中引用的字族。
    pub family: String,
    /// 字体文件的绝对路径。
    pub path: PathBuf,
    /// 字重。
    pub weight: u16,
    /// 是否为斜体字面。
    pub italic: bool,
}

/// 各排版槽位的首选字体列表及随包字体。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeFonts {
    /// 界面字体（含西文与通用回退）。
    pub ui: Vec<String>,
    /// 界面中日韩文字优先字体。
    pub ui_cjk: Vec<String>,
    /// 正文字体（含西文与通用回退）。
    pub body: Vec<String>,
    /// 正文中日韩文字优先字体。
    pub body_cjk: Vec<String>,
    /// 标题字体（含西文与通用回退）。
    pub heading: Vec<String>,
    /// 标题中日韩文字优先字体。
    pub heading_cjk: Vec<String>,
    /// 等宽字体（含西文与通用回退）。
    pub mono: Vec<String>,
    /// 等宽中日韩文字优先字体。
    pub mono_cjk: Vec<String>,
    /// 强调字体。
    pub emphasis: Vec<String>,
    /// 数学公式字体（含西文与通用回退）。
    pub math: Vec<String>,
    /// 随包提供的字体。
    pub assets: Vec<FontAsset>,
}

/// 标题使用的字体槽位。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeadingFont {
    /// 标题专用字体（默认）。
    #[default]
    Heading,
    /// 正文字体。
    Body,
    /// 等宽字体。
    Mono,
}

/// 标题级别标签徽章的位置。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeadingBadge {
    /// 不显示徽章（默认）。
    #[default]
    None,
    /// 行首内联前置胶囊（如 `H1`）。
    Prefix,
    /// 左侧留白区标牌。
    Gutter,
}

/// 有序列表序号字体槽位。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListNumberFont {
    /// 正文字体（默认）。
    #[default]
    Body,
    /// 等宽字体。
    Mono,
    /// 标题字体。
    Heading,
}

/// 有序列表序号格式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListNumberFormat {
    /// 点号后缀，如 `1.`（默认）。
    #[default]
    Dot,
    /// 右括号后缀，如 `1)`。
    Paren,
    /// 两位补零加点号，如 `01.`。
    ZeroPad,
}

/// 表格单元格字体槽位。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableFont {
    /// 正文字体（默认）。
    #[default]
    Body,
    /// 等宽字体。
    Mono,
}

/// 代码块头部样式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CodeHeaderStyle {
    /// 保留内置默认行为（右上角浮动语言标签）。
    #[default]
    Default,
    /// 不显示语言标签。
    None,
    /// 右上角语言标签。
    Label,
    /// 顶部浅底标题条。
    Bar,
    /// 顶部标题条并在左侧绘制三色圆点。
    MacDots,
}

/// Mermaid 图表预设风格。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MermaidPreset {
    /// 柔底细边（默认）。
    #[default]
    Clean,
    /// 纯描边极简。
    Outline,
    /// 高对比实底。
    Filled,
}

/// 块级数学公式对齐方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathAlign {
    /// 居中对齐。
    Center,
    /// 左对齐。
    Left,
}

/// 单个语法 token 的样式覆盖（颜色 + 粗体/斜体）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SyntaxStyle {
    /// 显式覆盖的前景色；为空时回退到基础语法色板。
    pub color: Option<Rgba>,
    /// 是否加粗。
    pub bold: bool,
    /// 是否斜体。
    pub italic: bool,
}

/// 全部 21 个语法词法类的样式覆盖，顺序与 `plinth_syntax::TokenKind` 一致。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SyntaxOverrides {
    /// 21 个词法类的样式数组，下标见 [`SyntaxOverrides::TOKEN_NAMES`]。
    pub entries: [SyntaxStyle; crate::SYNTAX_KEYS.len()],
}

impl SyntaxOverrides {
    /// 21 个词法类在 `theme.toml` 中的键名，顺序与 `entries` 一一对应。
    pub const TOKEN_NAMES: [&'static str; crate::SYNTAX_KEYS.len()] = crate::SYNTAX_KEYS;

    /// 按键名返回对应下标。
    pub fn index_of(name: &str) -> Option<usize> {
        Self::TOKEN_NAMES.iter().position(|k| *k == name)
    }

    /// 返回指定下标的样式覆盖；越界时返回空样式。
    pub fn style(&self, index: usize) -> SyntaxStyle {
        self.entries.get(index).copied().unwrap_or_default()
    }

    /// 是否不包含任何显式覆盖。
    pub fn is_empty(&self) -> bool {
        self.entries.iter().all(|s| *s == SyntaxStyle::default())
    }
}

/// 标题对齐方式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HeadingAlign {
    /// 左对齐。
    #[default]
    Left,
    /// 居中对齐。
    Center,
}

/// 标题横线或装饰。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadingRule {
    /// 无横线。
    None,
    /// 标题下方画一条线。
    Below,
    /// 标题下方画两条线。
    Double,
    /// 左对齐时在标题左侧画竖色条；居中时在下方画短装饰条。
    LeftBar,
}

/// 引用块的样式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuoteStyle {
    /// 仅使用侧边线。
    #[default]
    Bar,
    /// 仅缩进内容。
    Plain,
    /// 添加底色和侧边线。
    Tinted,
}

/// 代码块的样式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CodeStyle {
    /// 使用填充背景。
    #[default]
    Flat,
    /// 给背景增加边框。
    Outline,
}

/// 表格的样式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableStyle {
    /// 横竖线与圆角外框。
    #[default]
    Grid,
    /// 仅使用横线。
    Horizontal,
    /// 交替行底色。
    Striped,
    /// 网格线框同时保留交替行底色。
    GridStriped,
}

/// 无序列表项目符号样式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListBullet {
    /// 实心圆点。
    #[default]
    Disc,
    /// 短横线。
    Dash,
    /// 实心方块。
    Square,
    /// 双圆点。
    Twin,
    /// 空心圆环。
    Ring,
    /// 实心菱形。
    Diamond,
    /// 不绘制符号。
    None,
}

/// 链接下划线的显示时机。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkUnderline {
    /// 保留内置链接的默认绘制方式（默认显示下划线，悬停加深）。
    #[default]
    Default,
    /// 始终绘制。
    Always,
    /// 悬停时绘制。
    Hover,
    /// 隐藏下划线。
    None,
}

/// Wiki 双链与本地路径笔记链接的展示样式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WikilinkStyle {
    /// 带浅底与描边的内联按钮胶囊。
    Button,
    /// 仅带浅底的无边框柔和胶囊。
    Pill,
    /// 按普通行内链接显示（无按钮胶囊，遵循链接下划线策略）。
    #[default]
    Text,
}

/// 提示块（Callout / Alert）的视觉风格。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CalloutStyle {
    /// 淡底色块（默认，复现内置行为）。
    #[default]
    Tinted,
    /// 描边方框。
    Outline,
    /// 左侧强调竖条加淡底。
    Bar,
    /// 上下细线出版注记风格。
    Rule,
    /// 3D 斜面框（适合复古 OS / 像素风）。
    Bevel,
}

/// Frontmatter 属性栏的展示风格。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrontmatterStyle {
    /// 现代圆角卡片与胶囊标签（默认，复现内置行为）。
    #[default]
    Pill,
    /// 极简出版刊头：无外框胶囊，仅上下细线与平铺键值。
    Minimal,
    /// 紧凑结构化键值表（带直角或主题圆角边框）。
    Table,
    /// 等宽终端风格（`[KEY: VAL]`）。
    Raw,
    /// 隐藏默认属性卡片（写作/纯阅读流派）。
    Hidden,
}

/// Frontmatter 布尔属性的展示形态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrontmatterBoolStyle {
    /// 现代滑动开关（默认）。
    #[default]
    Switch,
    /// 方形复选框（适合 Win97 / 像素 / 粗野主义）。
    Checkbox,
    /// 纯文本 `true` / `false`（适合出版 / 终端）。
    Text,
}

/// 提示块（`[elements.callout]`）的几何参数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalloutBoxStyle {
    /// 提示块视觉形态。
    pub style: CalloutStyle,
    /// 提示块圆角；`None` 保留内置 `quote_radius.max(8.0)` 兼容行为，`Some(0.0)` 可做到彻底直角。
    pub radius: Option<f32>,
    /// 提示块外框线宽（逻辑像素）。
    pub border_width: f32,
    /// 左侧强调竖条宽度（逻辑像素）；空值按正文比例。
    pub bar_width: Option<f32>,
    /// 外框线型（实线 / 双线 / 虚线 / 3D 斜面）。
    pub border_style: crate::BorderStyle,
    /// 可选块级投影（支持硬偏移阴影）。
    pub shadow: Option<crate::BoxShadow>,
}

impl Default for CalloutBoxStyle {
    fn default() -> Self {
        Self::BUILTIN
    }
}

impl CalloutBoxStyle {
    /// 内置默认提示块几何。
    pub const BUILTIN: Self = Self {
        style: CalloutStyle::Tinted,
        radius: None,
        border_width: 0.0,
        bar_width: None,
        border_style: crate::BorderStyle::Solid,
        shadow: None,
    };
}

/// Frontmatter 属性栏（`[elements.frontmatter]`）的几何与展示参数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrontmatterBoxStyle {
    /// 属性栏展示风格。
    pub style: FrontmatterStyle,
    /// 属性栏卡片与标签圆角；`None` 保留默认 `10.0` 圆角。
    pub radius: Option<f32>,
    /// 外框或细线宽度（逻辑像素）。
    pub border_width: f32,
    /// 布尔属性渲染方式。
    pub bool_style: FrontmatterBoolStyle,
    /// 外框线型。
    pub border_style: crate::BorderStyle,
}

impl Default for FrontmatterBoxStyle {
    fn default() -> Self {
        Self::BUILTIN
    }
}

impl FrontmatterBoxStyle {
    /// 内置默认属性栏几何。
    pub const BUILTIN: Self = Self {
        style: FrontmatterStyle::Pill,
        radius: None,
        border_width: 1.0,
        bool_style: FrontmatterBoolStyle::Switch,
        border_style: crate::BorderStyle::Solid,
    };
}

/// 单个标题级别的几何参数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadingStyle {
    /// 字号相对正文的比例。
    pub scale: f32,
    /// 字重；空值使用引擎的粗体。
    pub weight: Option<u16>,
    /// 行高倍数。
    pub line_height: f32,
    /// 上外边距（em）；空值取引擎的默认值。
    pub margin_top: Option<f32>,
    /// 下外边距（em）；空值取引擎的默认值。
    pub margin_bottom: Option<f32>,
    /// 标题下方横线。
    pub rule: HeadingRule,
    /// 标题对齐方式。
    pub align: HeadingAlign,
    /// 仅在排版时将标题内的 ASCII 字母显示为大写。
    pub uppercase: bool,
    /// 标题使用的字体槽位。
    pub font: HeadingFont,
    /// 标题独立字间距（em）；空值继承全局字间距。
    pub letter_spacing: Option<f32>,
    /// 装饰线或左竖条粗细（逻辑像素）；空值使用引擎默认值。
    pub rule_width: Option<f32>,
    /// 标题盒边框宽度（逻辑像素）。
    pub border_width: f32,
    /// 标题盒圆角（逻辑像素）。
    pub radius: f32,
    /// 标题盒左右内边距（em）。
    pub padding_x: f32,
    /// 标题盒上下内边距（em）。
    pub padding_y: f32,
    /// 标题等级徽章位置。
    pub badge: HeadingBadge,
    /// 标题徽章高度（em，相对正文字号）；空值使用引擎默认值 `1.1`。
    pub badge_height: Option<f32>,
    /// 标题徽章圆角（逻辑像素）。
    pub badge_radius: f32,
    /// 标题盒边框线型。
    pub border_style: crate::BorderStyle,
    /// 标题盒阴影（支持硬偏移投影）。
    pub shadow: Option<crate::BoxShadow>,
}

/// 任务列表复选框的几何参数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckboxStyle {
    /// 边长相对正文字号的比例。
    pub size: f32,
    /// 圆角（逻辑像素）。
    pub radius: f32,
    /// 已勾选任务项是否默认加删除线；空值跟随用户设置。
    pub done_strike: Option<bool>,
}

/// Mermaid 图表的几何与预设风格参数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MermaidStyle {
    /// 预设视觉风格。
    pub preset: MermaidPreset,
    /// 图中文字字号相对正文的比例。
    pub font_scale: f32,
    /// 矩形节点圆角（逻辑像素）。
    pub node_radius: f32,
    /// 圆角节点圆角（逻辑像素）。
    pub round_radius: f32,
    /// 子图框圆角（逻辑像素）。
    pub group_radius: f32,
    /// 普通连线线宽（逻辑像素）。
    pub edge_width: f32,
    /// 粗连线线宽（逻辑像素）。
    pub edge_thick: f32,
    /// 上外边距（em）；空值取引擎默认值。
    pub margin_top: Option<f32>,
    /// 下外边距（em）；空值取引擎默认值。
    pub margin_bottom: Option<f32>,
    /// Mermaid 外框（含悬浮外框）圆角；空值由宿主按 `control_radius` 或默认 `8.0` 决定。
    pub frame_radius: Option<f32>,
    /// Mermaid 外框线宽（逻辑像素）。
    pub frame_border_width: f32,
}

/// 数学公式的几何参数。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MathStyle {
    /// 数学字体相对正文的放大系数。
    pub scale: f32,
    /// 分数线和根号相对字号的粗细比例。
    pub rule_thickness: f32,
    /// 块级公式默认对齐方式；空值跟随用户设置。
    pub align: Option<MathAlign>,
    /// 块级公式框线宽度（逻辑像素）。
    pub border_width: f32,
    /// 块级公式背景圆角（逻辑像素）。
    pub radius: f32,
    /// 块级公式背景左右内边距（em）。
    pub padding_x: f32,
    /// 块级公式上下内边距（em）。
    pub padding_y: f32,
    /// 块级公式上外边距（em）；空值取引擎默认值。
    pub margin_top: Option<f32>,
    /// 块级公式下外边距（em）；空值取引擎默认值。
    pub margin_bottom: Option<f32>,
    /// 块级公式边框线型。
    pub border_style: crate::BorderStyle,
    /// 块级公式阴影。
    pub shadow: Option<crate::BoxShadow>,
}

/// Mermaid 图表的颜色覆盖。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MermaidColors {
    /// 节点填充色。
    pub node_fill: Option<Rgba>,
    /// 节点边框色。
    pub node_border: Option<Rgba>,
    /// 节点文字色。
    pub node_text: Option<Rgba>,
    /// 类图/ER 图标题栏填充色。
    pub head_fill: Option<Rgba>,
    /// 连线和箭头色。
    pub edge_color: Option<Rgba>,
    /// 连线标签文字色。
    pub edge_label_color: Option<Rgba>,
    /// 子图框填充色。
    pub group_fill: Option<Rgba>,
    /// 子图框边框色。
    pub group_border: Option<Rgba>,
    /// 子图标题色。
    pub group_title: Option<Rgba>,
    /// 时序图注释框填充色。
    pub note_fill: Option<Rgba>,
    /// 时序图注释框边框色。
    pub note_border: Option<Rgba>,
    /// 自定义多系列调色板（最多 12 色）。
    pub palette: [Rgba; 12],
    /// `palette` 中有效颜色的数量；为 `0` 时使用内置 10 色板。
    pub palette_len: u8,
}

impl Default for MermaidColors {
    fn default() -> Self {
        Self {
            node_fill: None,
            node_border: None,
            node_text: None,
            head_fill: None,
            edge_color: None,
            edge_label_color: None,
            group_fill: None,
            group_border: None,
            group_title: None,
            note_fill: None,
            note_border: None,
            palette: [crate::BLACK; 12],
            palette_len: 0,
        }
    }
}

impl MermaidColors {
    /// 返回自定义多系列调色板切片（空表示使用内置色板）。
    pub fn custom_palette(&self) -> &[Rgba] {
        &self.palette[..usize::from(self.palette_len).min(12)]
    }
}

/// 数学公式的颜色覆盖。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MathColors {
    /// 公式前景色。
    pub color: Option<Rgba>,
    /// 块级公式背景色。
    pub bg: Option<Rgba>,
    /// 块级公式边框色。
    pub border: Option<Rgba>,
}

/// Markdown 元素的配色覆盖。空值使用解析后配色的派生色。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DocColors {
    /// H1–H6 前景色。
    pub headings: [Option<Rgba>; 6],
    /// H1–H6 横线色。
    pub heading_rules: [Option<Rgba>; 6],
    /// H1–H6 标题盒背景色。
    pub heading_bgs: [Option<Rgba>; 6],
    /// H1–H6 标题盒边框色。
    pub heading_borders: [Option<Rgba>; 6],
    /// H1–H6 徽章文字色。
    pub heading_badge_colors: [Option<Rgba>; 6],
    /// H1–H6 徽章背景色。
    pub heading_badge_bgs: [Option<Rgba>; 6],
    /// 引用边线色。
    pub quote_bar: Option<Rgba>,
    /// 引用背景。
    pub quote_bg: Option<Rgba>,
    /// 引用文字。
    pub quote_text: Option<Rgba>,
    /// 引用外框色。
    pub quote_border: Option<Rgba>,
    /// 提示块（Callout）覆盖底色。
    pub callout_bg: Option<Rgba>,
    /// 提示块（Callout）覆盖外框色。
    pub callout_border: Option<Rgba>,
    /// Frontmatter 属性栏底色。
    pub frontmatter_bg: Option<Rgba>,
    /// Frontmatter 属性栏边框/细线色。
    pub frontmatter_border: Option<Rgba>,
    /// 行内代码文字。
    pub inline_code_text: Option<Rgba>,
    /// 行内代码背景。
    pub inline_code_bg: Option<Rgba>,
    /// 行内代码边框。
    pub inline_code_border: Option<Rgba>,
    /// 代码块背景。
    pub code_bg: Option<Rgba>,
    /// 代码块边框。
    pub code_border: Option<Rgba>,
    /// 代码块行号颜色。
    pub code_gutter: Option<Rgba>,
    /// 代码块行号竖线颜色。
    pub code_gutter_divider: Option<Rgba>,
    /// 代码块语言标签颜色。
    pub code_lang: Option<Rgba>,
    /// 代码块顶部标题条背景色。
    pub code_header_bg: Option<Rgba>,
    /// 表头背景。
    pub table_head: Option<Rgba>,
    /// 表头文字。
    pub table_head_text: Option<Rgba>,
    /// 斑马纹交替行底色。
    pub table_stripe: Option<Rgba>,
    /// 表格外框。
    pub table_border: Option<Rgba>,
    /// 表格内部分隔线。
    pub table_line: Option<Rgba>,
    /// 列表项目符号与序号色。
    pub list_marker: Option<Rgba>,
    /// 有序列表序号专属颜色；空值回退到 `list_marker`。
    pub list_ordered_marker: Option<Rgba>,
    /// 任务复选框未勾选边框色。
    pub checkbox_border: Option<Rgba>,
    /// 任务复选框勾选填充色。
    pub checkbox_fill: Option<Rgba>,
    /// 任务复选框对勾颜色。
    pub checkbox_check: Option<Rgba>,
    /// 已完成任务项文本颜色。
    pub checkbox_done_text: Option<Rgba>,
    /// 分割线。
    pub hr: Option<Rgba>,
    /// 链接文字。
    pub link: Option<Rgba>,
    /// Wiki 双链/本地路径链接文字；按钮/胶囊模式下留空使用中性正文色，纯文本模式下回退到 `link`。
    pub wikilink: Option<Rgba>,
    /// Wiki 双链按钮/胶囊背景填充色。
    pub wikilink_bg: Option<Rgba>,
    /// Wiki 双链按钮描边色。
    pub wikilink_border: Option<Rgba>,
    /// Wiki 双链按钮悬停叠加底色。
    pub wikilink_hover_bg: Option<Rgba>,
    /// 实时编辑显露的 Markdown 原始标记符号色。
    pub syntax_marker: Option<Rgba>,
    /// 加粗文字。
    pub strong: Option<Rgba>,
    /// 强调文字。
    pub em: Option<Rgba>,
    /// 高亮背景。
    pub mark_bg: Option<Rgba>,
    /// 高亮文字。
    pub mark_text: Option<Rgba>,
    /// Note、Tip、Important、Warning、Caution。
    pub alerts: [Option<Rgba>; 5],
    /// Mermaid 图表配色覆盖。
    pub mermaid: MermaidColors,
    /// 数学公式配色覆盖。
    pub math: MathColors,
}

/// Markdown 排版参数。默认值复现内置主题。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypesetStyle {
    /// 正文字号（逻辑像素）；空值保留跟随应用字号的行为。
    pub font_size: Option<f32>,
    /// 正文行高倍数。
    pub line_height: f32,
    /// 字间距（em）。
    pub letter_spacing: f32,
    /// 段落间距（em）。
    pub paragraph_gap: f32,
    /// 顶层段落默认首行缩进（字符 / `em`）；空值跟随用户设置。
    pub first_line_indent: Option<u8>,
    /// 专注模式下非当前段的不透明度；空值使用引擎默认值 `0.35`。
    pub focus_dim: Option<f32>,
    /// 正文最大宽度（逻辑像素）。
    pub content_width: Option<u16>,
    /// H1 到 H6 的排版样式。
    pub headings: [HeadingStyle; 6],
    /// 引用块样式。
    pub quote: QuoteStyle,
    /// 引用边线宽（逻辑像素）；空值按正文比例。
    pub quote_bar_width: Option<f32>,
    /// 引用全文缩进（逻辑像素）；空值按正文比例。
    pub quote_indent: Option<f32>,
    /// 引用背景圆角。
    pub quote_radius: f32,
    /// 普通引用块左右内边距（em）。
    pub quote_padding_x: Option<f32>,
    /// 普通引用块上下内边距（em）。
    pub quote_padding_y: Option<f32>,
    /// 引用块上外边距（em）。
    pub quote_margin_top: Option<f32>,
    /// 引用块下外边距（em）。
    pub quote_margin_bottom: Option<f32>,
    /// 引用块外框线宽（逻辑像素）。
    pub quote_border_width: f32,
    /// 引用块外框线型。
    pub quote_border_style: crate::BorderStyle,
    /// 引用块阴影。
    pub quote_shadow: Option<crate::BoxShadow>,
    /// 提示块（Callout）几何参数。
    pub callout: CalloutBoxStyle,
    /// Frontmatter 属性栏几何参数。
    pub frontmatter: FrontmatterBoxStyle,
    /// 行内代码字号比例。
    pub inline_code_scale: f32,
    /// 行内代码圆角。
    pub inline_code_radius: f32,
    /// 行内代码边框线宽（逻辑像素）。
    pub inline_code_border_width: f32,
    /// 行内代码左右内边距（em，相对行内代码字号）。
    pub inline_code_padding_x: Option<f32>,
    /// 行内代码上下内边距（em，相对行内代码字号）。
    pub inline_code_padding_y: Option<f32>,
    /// 代码块种类。
    pub code: CodeStyle,
    /// 代码块字号比例。
    pub code_scale: f32,
    /// 代码块行高倍数。
    pub code_line_height: f32,
    /// 代码块圆角。
    pub code_radius: f32,
    /// 代码块边框线宽（逻辑像素）。
    pub code_border_width: f32,
    /// 代码块独立字间距（em）。
    pub code_letter_spacing: f32,
    /// 代码块左右内边距（em）。
    pub code_padding_x: Option<f32>,
    /// 代码块上下内边距（em）。
    pub code_padding_y: Option<f32>,
    /// 代码块上外边距（em）。
    pub code_margin_top: Option<f32>,
    /// 代码块下外边距（em）。
    pub code_margin_bottom: Option<f32>,
    /// 代码块头部样式。
    pub code_header_style: CodeHeaderStyle,
    /// 代码块边框线型。
    pub code_border_style: crate::BorderStyle,
    /// 代码块阴影。
    pub code_shadow: Option<crate::BoxShadow>,
    /// 表格种类。
    pub table: TableStyle,
    /// 表格字体槽位。
    pub table_font: TableFont,
    /// 表格字号比例。
    pub table_scale: f32,
    /// 表格单元格行高倍数。
    pub table_line_height: f32,
    /// 表格圆角。
    pub table_radius: f32,
    /// 仅横线表格是否也绘制圆角外框。
    pub table_frame: bool,
    /// 表格单元格的上下内边距（em）。
    pub table_padding_y: Option<f32>,
    /// 表格单元格的左右内边距（em）。
    pub table_padding_x: Option<f32>,
    /// 表头字重。
    pub table_header_weight: Option<u16>,
    /// 表格外框及顶底线宽度（逻辑像素）。
    pub table_outer_border_width: f32,
    /// 表头下分隔线宽度（逻辑像素）。
    pub table_header_border_width: f32,
    /// 表格内部行列分隔线宽度（逻辑像素）。
    pub table_inner_border_width: f32,
    /// 表格上外边距（em）。
    pub table_margin_top: Option<f32>,
    /// 表格下外边距（em）。
    pub table_margin_bottom: Option<f32>,
    /// 表头 ASCII 字母显示为大写。
    pub table_header_uppercase: bool,
    /// 表格外框线型。
    pub table_border_style: crate::BorderStyle,
    /// 表格块级阴影。
    pub table_shadow: Option<crate::BoxShadow>,
    /// 是否在网页链接文字末尾显示外跳图标。
    pub external_icon: bool,
    /// 列表首层项目符号样式。
    pub list_bullet: ListBullet,
    /// 多级无序列表项目符号覆盖（1、2、3+ 层）。
    pub list_bullets: Option<[ListBullet; 3]>,
    /// 无序列表项目符号缩放系数。
    pub list_bullet_size: f32,
    /// 列表缩进倍数（em）；空值使用引擎默认值 1.5。
    pub list_indent: Option<f32>,
    /// 列表项间距（em）；空值使用引擎默认值。
    pub list_gap: Option<f32>,
    /// 列表正文行高倍数；空值继承正文。
    pub list_line_height: Option<f32>,
    /// 列表正文独立字间距（em）；空值继承正文。
    pub list_letter_spacing: Option<f32>,
    /// 非紧凑列表上外边距（em）。
    pub list_margin_top: Option<f32>,
    /// 非紧凑列表下外边距（em）。
    pub list_margin_bottom: Option<f32>,
    /// 有序列表序号字体槽位。
    pub list_ordered_font: ListNumberFont,
    /// 有序列表序号字重。
    pub list_ordered_weight: Option<u16>,
    /// 有序列表序号字号比例。
    pub list_ordered_scale: f32,
    /// 有序列表序号格式。
    pub list_ordered_format: ListNumberFormat,
    /// 分割线厚度。
    pub hr_height: f32,
    /// 分割线上下空白（em）；空值使用引擎默认值。
    pub hr_margin: Option<f32>,
    /// 链接下划线显示时机。
    pub link_underline: LinkUnderline,
    /// Wiki 双链与本地路径笔记链接的展示样式。
    pub wikilink_style: WikilinkStyle,
    /// Wiki 双链按钮圆角（逻辑像素）。
    pub wikilink_radius: f32,
    /// Wiki 双链按钮边框线宽（逻辑像素）。
    pub wikilink_border_width: f32,
    /// Wiki 双链按钮左右内边距（em，相对字号）。
    pub wikilink_padding_x: Option<f32>,
    /// Wiki 双链按钮上下内边距（em，相对字号）。
    pub wikilink_padding_y: Option<f32>,
    /// 加粗文字的字重。
    pub strong_weight: Option<u16>,
    /// 使用专用字体表现强调。
    pub em_font: bool,
    /// 高亮标记圆角（逻辑像素）。
    pub mark_radius: f32,
    /// 高亮标记左右内边距（em）。
    pub mark_padding_x: Option<f32>,
    /// 高亮标记上下内边距（em）。
    pub mark_padding_y: Option<f32>,
    /// 任务列表复选框参数。
    pub checkbox: CheckboxStyle,
    /// Mermaid 图表参数。
    pub mermaid: MermaidStyle,
    /// 数学公式参数。
    pub math: MathStyle,
}

impl TypesetStyle {
    /// 内置主题的排版参数。
    pub const BUILTIN: Self = Self {
        font_size: None,
        line_height: 1.65,
        letter_spacing: 0.0,
        paragraph_gap: 0.70,
        first_line_indent: None,
        focus_dim: None,
        content_width: None,
        headings: [
            heading_tuned(2.0, 1.15, Some(-0.025), Some(650), HeadingRule::None),
            heading_tuned(1.5, 1.20, Some(-0.018), Some(620), HeadingRule::None),
            heading_tuned(1.25, 1.25, Some(-0.010), Some(600), HeadingRule::None),
            heading_tuned(1.05, 1.32, Some(-0.004), Some(600), HeadingRule::None),
            heading_tuned(1.0, 1.38, None, Some(600), HeadingRule::None),
            heading_tuned(0.85, 1.42, Some(0.02), Some(600), HeadingRule::None),
        ],
        quote: QuoteStyle::Bar,
        quote_bar_width: None,
        quote_indent: None,
        quote_radius: 4.0,
        quote_padding_x: None,
        quote_padding_y: None,
        quote_margin_top: None,
        quote_margin_bottom: None,
        quote_border_width: 0.0,
        quote_border_style: crate::BorderStyle::Solid,
        quote_shadow: None,
        callout: CalloutBoxStyle::BUILTIN,
        frontmatter: FrontmatterBoxStyle::BUILTIN,
        inline_code_scale: 0.85,
        inline_code_radius: 4.0,
        inline_code_border_width: 1.0,
        inline_code_padding_x: None,
        inline_code_padding_y: None,
        code: CodeStyle::Flat,
        code_scale: 0.85,
        code_line_height: 1.45,
        code_radius: 6.0,
        code_border_width: 1.0,
        code_letter_spacing: 0.0,
        code_padding_x: None,
        code_padding_y: None,
        code_margin_top: None,
        code_margin_bottom: None,
        code_header_style: CodeHeaderStyle::Default,
        code_border_style: crate::BorderStyle::Solid,
        code_shadow: None,
        table: TableStyle::Horizontal,
        table_font: TableFont::Body,
        table_scale: 0.875,
        table_line_height: 1.55,
        table_radius: 6.0,
        table_frame: false,
        table_padding_y: None,
        table_padding_x: None,
        table_header_weight: None,
        table_outer_border_width: 1.0,
        table_header_border_width: 1.0,
        table_inner_border_width: 1.0,
        table_margin_top: None,
        table_margin_bottom: None,
        table_header_uppercase: false,
        table_border_style: crate::BorderStyle::Solid,
        table_shadow: None,
        external_icon: true,
        list_bullet: ListBullet::Disc,
        list_bullets: None,
        list_bullet_size: 1.0,
        list_indent: None,
        list_gap: None,
        list_line_height: None,
        list_letter_spacing: None,
        list_margin_top: None,
        list_margin_bottom: None,
        list_ordered_font: ListNumberFont::Body,
        list_ordered_weight: None,
        list_ordered_scale: 1.0,
        list_ordered_format: ListNumberFormat::Dot,
        hr_height: 2.0,
        hr_margin: None,
        link_underline: LinkUnderline::Default,
        wikilink_style: WikilinkStyle::Text,
        wikilink_radius: 5.0,
        wikilink_border_width: 1.0,
        wikilink_padding_x: None,
        wikilink_padding_y: None,
        strong_weight: Some(600),
        em_font: false,
        mark_radius: 2.0,
        mark_padding_x: None,
        mark_padding_y: None,
        checkbox: CheckboxStyle {
            size: 0.85,
            radius: 3.0,
            done_strike: None,
        },
        mermaid: MermaidStyle {
            preset: MermaidPreset::Clean,
            font_scale: 0.875,
            node_radius: 4.0,
            round_radius: 10.0,
            group_radius: 8.0,
            edge_width: 1.25,
            edge_thick: 2.5,
            margin_top: None,
            margin_bottom: None,
            frame_radius: None,
            frame_border_width: 1.0,
        },
        math: MathStyle {
            scale: 1.1,
            rule_thickness: 0.045,
            align: None,
            border_width: 1.0,
            radius: 8.0,
            padding_x: 1.0,
            padding_y: 0.5,
            margin_top: None,
            margin_bottom: None,
            border_style: crate::BorderStyle::Solid,
            shadow: None,
        },
    };
}

const fn heading_tuned(
    scale: f32,
    line_height: f32,
    letter_spacing: Option<f32>,
    weight: Option<u16>,
    rule: HeadingRule,
) -> HeadingStyle {
    HeadingStyle {
        scale,
        weight,
        line_height,
        margin_top: None,
        margin_bottom: None,
        rule,
        align: HeadingAlign::Left,
        uppercase: false,
        font: HeadingFont::Heading,
        letter_spacing,
        rule_width: None,
        border_width: 1.0,
        radius: 0.0,
        padding_x: 0.0,
        padding_y: 0.0,
        badge: HeadingBadge::None,
        badge_height: None,
        badge_radius: 4.0,
        border_style: crate::BorderStyle::Solid,
        shadow: None,
    }
}

impl Default for TypesetStyle {
    fn default() -> Self {
        Self::BUILTIN
    }
}

/// 单个明暗变体解析后的颜色与排版参数。
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeVariant {
    /// 原清单的组件样式与继承来源。用户覆盖与工作区实际布局可在应用时进一步调整。
    pub declared_styles: Option<std::sync::Arc<crate::cascade::ResolvedStyles>>,
    pub(crate) has_inks: bool,
    // 工作室新建色盘只继承显式覆盖，派生的悬停和对比色仍随用户编辑更新。
    pub(crate) overrides: Option<std::sync::Arc<crate::manifest::PaletteOverrides>>,
    /// 侧栏和卡片外缘共享的窗口背景。
    pub backdrop: Option<crate::Backdrop>,
    /// 可选的随包背景图片或纹理。
    pub backdrop_image: Option<crate::BackdropImage>,
    /// 写作侧栏是否使用主题显式指定的侧栏底色。
    pub use_sidebar_bg: bool,
    pub(crate) settings_sidebar: crate::cascade::SettingsSidebar<Option<Rgba>>,
    /// 当前文件行专用底色，独立于文本选区和通用控件选中色。
    pub tree_selected_bg: Option<Rgba>,
    /// 文件树当前文档的文字颜色，可搭配深色选中底色使用。
    pub tree_selected_text: Option<Rgba>,
    /// 选区工具栏背景色。
    pub selection_toolbar_bg: Option<Rgba>,
    /// 选区工具栏边框色。
    pub selection_toolbar_border: Option<Rgba>,
    /// 选区工具栏图标色。
    pub selection_toolbar_icon: Option<Rgba>,
    /// 选区工具栏悬停图标色。
    pub selection_toolbar_icon_hover: Option<Rgba>,
    /// 选区工具栏选中图标色。
    pub selection_toolbar_icon_active: Option<Rgba>,
    /// 主编辑卡片与侧栏卡片显式外框色（未设置时回退到 `[chrome].border` 或默认柔边）。
    pub card_border: Option<Rgba>,
    /// 3D 斜面高光边色（未设置时自动从底色提亮推导）。
    pub bevel_light: Option<Rgba>,
    /// 3D 斜面暗部边色（未设置时自动从底色压暗推导）。
    pub bevel_dark: Option<Rgba>,
    /// 表面程序化底纹（点阵/方格/扫描线等）显式颜色。
    pub surface_pattern_color: Option<Rgba>,
    /// 窗口配色。
    pub palette: Palette,
    /// 全语义 21 词法类语法样式覆盖（颜色 + 粗斜体）。
    pub syntax_overrides: SyntaxOverrides,
    /// Markdown 配色覆盖。
    pub colors: DocColors,
    /// Markdown 几何参数。
    pub style: TypesetStyle,
}

impl ThemeVariant {
    /// 返回该明暗变体的 `[chrome]` 表是否显式声明了键 `key`。
    pub fn has_chrome_override(&self, key: &str) -> bool {
        self.overrides
            .as_ref()
            .is_some_and(|o| o.chrome.contains_key(key))
    }
}

/// 可供多种渲染器消费的已解析主题。
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// 外观明暗切换时保持不变的窗口几何。
    pub layout: crate::ThemeLayout,
    /// 主题元信息。
    pub meta: ThemeMeta,
    /// 浅色变体。
    pub light: Option<ThemeVariant>,
    /// 深色变体。
    pub dark: Option<ThemeVariant>,
    /// 变体共用的字体。
    pub fonts: ThemeFonts,
    /// 明暗变体共用的可选配色和阅读节奏。
    pub options: std::sync::Arc<crate::ThemeOptions>,
}

impl Default for Theme {
    fn default() -> Self {
        let variant = |palette, inline_code_text| ThemeVariant {
            declared_styles: None,
            has_inks: false,
            overrides: None,
            backdrop: None,
            backdrop_image: None,
            use_sidebar_bg: false,
            settings_sidebar: Default::default(),
            tree_selected_bg: None,
            tree_selected_text: None,
            selection_toolbar_bg: None,
            selection_toolbar_border: None,
            selection_toolbar_icon: None,
            selection_toolbar_icon_hover: None,
            selection_toolbar_icon_active: None,
            card_border: None,
            bevel_light: None,
            bevel_dark: None,
            surface_pattern_color: None,
            palette,
            syntax_overrides: SyntaxOverrides::default(),
            colors: DocColors {
                inline_code_text: Some(inline_code_text),
                ..DocColors::default()
            },
            style: TypesetStyle::BUILTIN,
        };
        Self {
            meta: ThemeMeta {
                id: crate::DEFAULT_THEME_ID.to_owned(),
                name: "Default".to_owned(),
                version: "1.0.0".to_owned(),
                author: Some("Plinth".to_owned()),
                file_icon_theme: None,
                description: None,
                scheme: Scheme::Auto,
            },
            light: Some(variant(crate::PLINTH_DAY, Rgba::hex(0x6C6C6C))),
            dark: Some(variant(crate::PLINTH_NIGHT, Rgba::hex(0xB8B8B8))),
            layout: crate::ThemeLayout {
                // 默认贴边，手动内嵌时沿用宿主的卡片圆角。
                window_frame: Some(crate::WindowFrame::Docked),
                ..Default::default()
            },
            fonts: ThemeFonts::default(),
            options: Default::default(),
        }
    }
}

impl Theme {
    /// 返回与外观对应的变体。
    pub fn variant(&self, dark: bool) -> Option<&ThemeVariant> {
        if dark {
            self.dark.as_ref()
        } else {
            self.light.as_ref()
        }
    }
}

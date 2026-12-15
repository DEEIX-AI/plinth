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
    /// 随包提供的字体。
    pub assets: Vec<FontAsset>,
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

/// 无序列表首层项目符号样式。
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
}

/// 链接下划线的显示时机。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkUnderline {
    /// 保留内置链接的默认绘制方式。
    #[default]
    Default,
    /// 始终绘制。
    Always,
    /// 悬停时绘制。
    Hover,
    /// 隐藏下划线。
    None,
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
}

/// Markdown 元素的配色覆盖。空值使用解析后配色的派生色。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DocColors {
    /// H1–H6 前景色。
    pub headings: [Option<Rgba>; 6],
    /// H1–H6 横线色。
    pub heading_rules: [Option<Rgba>; 6],
    /// 引用边线色。
    pub quote_bar: Option<Rgba>,
    /// 引用背景。
    pub quote_bg: Option<Rgba>,
    /// 引用文字。
    pub quote_text: Option<Rgba>,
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
    /// 分割线。
    pub hr: Option<Rgba>,
    /// 链接文字。
    pub link: Option<Rgba>,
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
    /// 行内代码字号比例。
    pub inline_code_scale: f32,
    /// 行内代码圆角。
    pub inline_code_radius: f32,
    /// 代码块种类。
    pub code: CodeStyle,
    /// 代码块字号比例。
    pub code_scale: f32,
    /// 代码块行高倍数。
    pub code_line_height: f32,
    /// 代码块圆角。
    pub code_radius: f32,
    /// 表格种类。
    pub table: TableStyle,
    /// 表格字号比例。
    pub table_scale: f32,
    /// 表格圆角。
    pub table_radius: f32,
    /// 仅横线表格是否也绘制圆角外框。
    pub table_frame: bool,
    /// 表格单元格的上下内边距（em）。
    pub table_padding_y: Option<f32>,
    /// 网页链接是否在末尾显示外链图标。
    pub external_icon: bool,
    /// 列表首层项目符号样式。
    pub list_bullet: ListBullet,
    /// 列表缩进倍数（em）；空值使用引擎默认值 2.0。
    pub list_indent: Option<f32>,
    /// 列表项间距（em）；空值使用引擎默认值。
    pub list_gap: Option<f32>,
    /// 分割线厚度。
    pub hr_height: f32,
    /// 分割线上下空白（em）；空值使用引擎默认值。
    pub hr_margin: Option<f32>,
    /// 链接下划线显示时机。
    pub link_underline: LinkUnderline,
    /// 加粗文字的字重。
    pub strong_weight: Option<u16>,
    /// 使用专用字体表现强调。
    pub em_font: bool,
}

impl TypesetStyle {
    /// 内置主题的排版参数。
    pub const BUILTIN: Self = Self {
        font_size: None,
        line_height: 1.5,
        letter_spacing: 0.0,
        paragraph_gap: 0.5,
        content_width: None,
        headings: [
            heading(2.0, HeadingRule::None),
            heading(1.5, HeadingRule::None),
            heading(1.25, HeadingRule::None),
            heading(1.0, HeadingRule::None),
            heading(0.875, HeadingRule::None),
            heading(0.85, HeadingRule::None),
        ],
        quote: QuoteStyle::Bar,
        quote_bar_width: None,
        quote_indent: None,
        quote_radius: 4.0,
        inline_code_scale: 0.85,
        inline_code_radius: 4.0,
        code: CodeStyle::Flat,
        code_scale: 0.85,
        code_line_height: 1.45,
        code_radius: 6.0,
        table: TableStyle::Grid,
        table_scale: 0.875,
        table_radius: 6.0,
        table_frame: false,
        table_padding_y: None,
        external_icon: true,
        list_bullet: ListBullet::Disc,
        list_indent: None,
        list_gap: None,
        hr_height: 2.0,
        hr_margin: None,
        link_underline: LinkUnderline::Default,
        strong_weight: None,
        em_font: false,
    };
}

const fn heading(scale: f32, rule: HeadingRule) -> HeadingStyle {
    HeadingStyle {
        scale,
        weight: None,
        line_height: 1.25,
        margin_top: None,
        margin_bottom: None,
        rule,
        align: HeadingAlign::Left,
        uppercase: false,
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
    pub(crate) has_inks: bool,
    // 工作室新建色盘只继承显式覆盖，派生的悬停和对比色仍随用户编辑更新。
    pub(crate) overrides: Option<std::sync::Arc<crate::manifest::PaletteOverrides>>,
    /// 侧栏和卡片外缘共享的窗口背景。
    pub backdrop: Option<crate::Backdrop>,
    /// 写作侧栏是否使用主题显式指定的侧栏底色。
    pub use_sidebar_bg: bool,
    /// 当前文件行专用底色，独立于文本选区和通用控件选中色。
    pub tree_selected_bg: Option<Rgba>,
    /// 文件树当前文档的文字颜色，可搭配深色选中底色使用。
    pub tree_selected_text: Option<Rgba>,
    /// 窗口配色。
    pub palette: Palette,
    /// Markdown 配色覆盖。
    pub colors: DocColors,
    /// Markdown 几何参数。
    pub style: TypesetStyle,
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
        let variant = |palette| ThemeVariant {
            has_inks: false,
            overrides: None,
            backdrop: None,
            use_sidebar_bg: false,
            tree_selected_bg: None,
            tree_selected_text: None,
            palette,
            colors: DocColors::default(),
            style: TypesetStyle::BUILTIN,
        };
        Self {
            meta: ThemeMeta {
                id: crate::DEFAULT_THEME_ID.to_owned(),
                name: "Default".to_owned(),
                version: "1.0.0".to_owned(),
                author: Some("Plinth".to_owned()),
                description: None,
                scheme: Scheme::Auto,
            },
            light: Some(variant(crate::PLINTH_DAY)),
            dark: Some(variant(crate::PLINTH_NIGHT)),
            layout: Default::default(),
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

//! 可双向序列化为 `theme.toml` 的完整主题编辑草稿模型（供主题工作室与随机生成器共用）。

use std::collections::BTreeMap;

use toml::Table;

mod serialize;

use crate::manifest::{Manifest, RawPalette, Variant};
use crate::{
    CodeStyle, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, ManifestError, Palette,
    QuoteStyle, Rgba, Scheme, StylePresetId, TableStyle, Theme, TypesetStyle, WikilinkStyle,
    parse_manifest, resolve_theme, style_preset, valid_id,
};

/// `[chrome]` 可在工作室单独调节的界面颜色字段名。
pub const CHROME_KEYS: [&str; 41] = [
    "top_bar_bg",
    "sidebar_bg",
    "editor_bg",
    "status_bar_bg",
    "tab_fill",
    "tab_divider",
    "group_bg",
    "group_border",
    "separator",
    "control_bg",
    "control_border",
    "border",
    "card_border",
    "bevel_light",
    "bevel_dark",
    "surface_pattern_color",
    "popup_border",
    "shadow",
    "scrim",
    "hover",
    "selected",
    "selected_inactive",
    "selected_unfocused",
    "switch_off",
    "switch_knob",
    "folder",
    "current_line",
    "indent_guide",
    "indent_guide_active",
    "match_brace",
    "search_match",
    "search_current",
    "caret",
    "scrollbar",
    "scrollbar_active",
    "text_on_accent",
    "primary_hover",
    "primary_pressed",
    "hover_text",
    "tab_hover",
    "sidebar_hover",
];

/// `[syntax]` 支持的全部 9 个语法高亮颜色字段名。
pub const SYNTAX_KEYS: [&str; 9] = [
    "text",
    "keyword",
    "builtin",
    "string",
    "number",
    "comment",
    "function",
    "decorator",
    "property",
];

/// `[elements.alerts]` 支持的 5 级提示框字段名。
pub const ALERT_KEYS: [&str; 5] = ["note", "tip", "important", "warning", "caution"];

/// 单个标题级别的可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadingDraft {
    /// 字号相对正文的缩放比例。
    pub scale: Option<f32>,
    /// 字重（100–900）。
    pub weight: Option<u16>,
    /// 标题行高倍数。
    pub line_height: Option<f32>,
    /// 上外边距（em）。
    pub margin_top: Option<f32>,
    /// 下外边距（em）。
    pub margin_bottom: Option<f32>,
    /// 对齐方式。
    pub align: Option<HeadingAlign>,
    /// 将标题内的 ASCII 字母显示为大写。
    pub uppercase: bool,
    /// 装饰线样式。
    pub rule: Option<HeadingRule>,
    /// 标题前景色。
    pub color: Option<String>,
    /// 装饰线颜色。
    pub rule_color: Option<String>,
}

/// `[elements.blockquote]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockquoteDraft {
    /// 引用块视觉样式。
    pub style: Option<QuoteStyle>,
    /// 左侧竖线宽度。
    pub bar_width: Option<f32>,
    /// 整体缩进量。
    pub indent: Option<f32>,
    /// 背景圆角。
    pub radius: Option<f32>,
    /// 引用文字颜色。
    pub color: Option<String>,
    /// 左侧竖线颜色。
    pub bar_color: Option<String>,
    /// 引用块底色。
    pub bg: Option<String>,
}

/// `[elements.inline_code]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InlineCodeDraft {
    /// 相对正文的字号比例。
    pub scale: Option<f32>,
    /// 背景圆角。
    pub radius: Option<f32>,
    /// 文字颜色。
    pub color: Option<String>,
    /// 背景颜色。
    pub bg: Option<String>,
    /// 边框颜色。
    pub border: Option<String>,
}

/// `[elements.code_block]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodeBlockDraft {
    /// 代码块样式。
    pub style: Option<CodeStyle>,
    /// 相对正文的字号比例。
    pub scale: Option<f32>,
    /// 代码行高倍数。
    pub line_height: Option<f32>,
    /// 容器圆角。
    pub radius: Option<f32>,
    /// 容器背景色。
    pub bg: Option<String>,
    /// 容器边框色。
    pub border: Option<String>,
}

/// `[elements.table]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableDraft {
    /// 横线表格外框。
    pub frame: Option<bool>,
    /// 单元格垂直留白（em）。
    pub padding_y: Option<f32>,
    /// 表格框线与斑马纹样式。
    pub style: Option<TableStyle>,
    /// 相对正文的字号比例。
    pub scale: Option<f32>,
    /// 外框圆角。
    pub radius: Option<f32>,
    /// 表头背景色。
    pub header_bg: Option<String>,
    /// 表头文字色。
    pub header_color: Option<String>,
    /// 斑马纹交替行背景色。
    pub stripe_bg: Option<String>,
    /// 表格外框颜色。
    pub border: Option<String>,
    /// 内部分隔线颜色。
    pub line: Option<String>,
}

/// `[elements.list]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListDraft {
    /// 无序列表项目符号样式。
    pub bullet: Option<ListBullet>,
    /// 列表缩进倍数（em）。
    pub indent: Option<f32>,
    /// 列表项间距（em）。
    pub gap: Option<f32>,
    /// 项目符号与序号颜色。
    pub color: Option<String>,
}

/// `[elements.hr]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HrDraft {
    /// 分割线厚度。
    pub height: Option<f32>,
    /// 上下留白（em）。
    pub margin: Option<f32>,
    /// 分割线颜色。
    pub color: Option<String>,
}

/// `[elements.link]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkDraft {
    /// 是否显示外链图标。
    pub external_icon: Option<bool>,
    /// 下划线显示策略。
    pub underline: Option<LinkUnderline>,
    /// 链接文字颜色。
    pub color: Option<String>,
}

/// `[elements.wikilink]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WikilinkDraft {
    /// 双链按钮展示样式。
    pub style: Option<WikilinkStyle>,
    /// 按钮圆角（逻辑像素）。
    pub radius: Option<f32>,
    /// 按钮边框线宽（逻辑像素）。
    pub border_width: Option<f32>,
    /// 双链文字颜色。
    pub color: Option<String>,
    /// 按钮背景填充色。
    pub bg: Option<String>,
    /// 按钮边框颜色。
    pub border: Option<String>,
    /// 按钮悬停叠加底色。
    pub hover_bg: Option<String>,
}

/// `[elements.strong]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrongDraft {
    /// 加粗字重。
    pub weight: Option<u16>,
    /// 加粗文字颜色。
    pub color: Option<String>,
}

/// `[elements.em]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmDraft {
    /// 是否启用专用强调字体。
    pub em_font: Option<bool>,
    /// 强调文字颜色。
    pub color: Option<String>,
}

/// `[elements.mark]` 可编辑草稿。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkDraft {
    /// 高亮底色。
    pub bg: Option<String>,
    /// 高亮文字颜色。
    pub color: Option<String>,
}

/// `[[fonts]]` 随包字体条目草稿（透传保留）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundledFontDraft {
    /// 字体族名称。
    pub family: String,
    /// 包内相对路径。
    pub src: String,
    /// 字重。
    pub weight: Option<u16>,
    /// 是否为斜体。
    pub italic: Option<bool>,
    /// 许可证说明或路径。
    pub license: Option<String>,
}

/// 与 `theme.toml` 规范严格对齐的完整可编辑主题草稿。
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeDraft {
    /// 主题稳定标识（`namespace.slug`）。
    pub id: String,
    /// 主题展示名称。
    pub name: String,
    /// `SemVer` 版本号。
    pub version: String,
    /// 作者名称。
    pub author: Option<String>,
    /// 主题描述。
    pub description: Option<String>,
    /// 是否为深色变体。
    pub dark: bool,
    /// 明暗共享的窗口几何。
    pub layout: crate::ThemeLayout,
    /// 当前外观的渐变底板。
    pub backdrop: Option<crate::Backdrop>,
    /// 当前外观的背景图片或纹理。
    pub backdrop_image: Option<crate::BackdropImage>,
    // 最多一层。只交换两套色值，排版、布局和元数据始终取当前草稿。
    alternate: Option<Box<Self>>,

    /// 窗口外框底色。
    pub frame: String,
    /// 编辑区卡片底色。
    pub card: String,
    /// 正文前景色。
    pub text: String,
    /// 次要说明文字色。
    pub text_muted: String,
    /// 主强调色。
    pub accent: String,
    /// 浮层背景色。
    pub popup: Option<String>,
    /// 极淡占位与提示文字色。
    pub text_dim: Option<String>,
    /// 实心强调按钮填充色。
    pub accent_fill: Option<String>,
    /// 选区高亮底色。
    pub selection: Option<String>,
    /// 错误提示色。
    pub error: Option<String>,
    /// 警告提示色。
    pub warning: Option<String>,
    /// 激活标签是否叠加强调色。
    pub tinted_tab: Option<bool>,
    /// 行号栏常规/当前行颜色。
    pub gutter: Option<[String; 2]>,
    /// Git 修改/新增/删除/冲突颜色。
    pub git: Option<[String; 4]>,

    /// `[chrome]` 界面骨骼覆写表。
    pub chrome: BTreeMap<String, String>,
    /// `[syntax]` 语法高亮覆写表。
    pub syntax: BTreeMap<String, String>,
    /// 终端 16 色 ANSI 调色板覆写。
    pub ansi: Option<[String; 16]>,

    /// 界面西文与通用字体链。
    pub ui_font: Vec<String>,
    /// 界面中文字体链。
    pub ui_cjk_font: Vec<String>,
    /// 正文西文与通用字体链。
    pub body_font: Vec<String>,
    /// 正文中文字体链。
    pub body_cjk_font: Vec<String>,
    /// 标题西文与通用字体链。
    pub heading_font: Vec<String>,
    /// 标题中文字体链。
    pub heading_cjk_font: Vec<String>,
    /// 等宽代码西文与通用字体链。
    pub mono_font: Vec<String>,
    /// 等宽代码中文字体链。
    pub mono_cjk_font: Vec<String>,
    /// 强调字体链。
    pub emphasis_font: Vec<String>,
    /// 数学公式字体链。
    pub math_font: Vec<String>,
    /// 正文基准字号（逻辑像素）。
    pub font_size: Option<f32>,
    /// 正文行高倍数。
    pub line_height: Option<f32>,
    /// 字间距（em）。
    pub letter_spacing: Option<f32>,
    /// 段落间距（em）。
    pub paragraph_gap: Option<f32>,
    /// 正文最大宽度（逻辑像素）。
    pub content_width: Option<u16>,

    /// 所有标题共享的字重。
    pub headings_weight: Option<u16>,
    /// 所有标题共享的行高倍数。
    pub headings_line_height: Option<f32>,
    /// 所有标题共享的对齐方式。
    pub headings_align: Option<HeadingAlign>,
    /// 所有标题共享的上边距（em）。
    pub headings_margin_top: Option<f32>,
    /// 所有标题共享的下边距（em）。
    pub headings_margin_bottom: Option<f32>,
    /// 所有标题共享的前景色。
    pub headings_color: Option<String>,
    /// H1 到 H6 各自覆盖项。
    pub headings: [HeadingDraft; 6],

    /// 引用块样式覆盖。
    pub blockquote: BlockquoteDraft,
    /// 行内代码样式覆盖。
    pub inline_code: InlineCodeDraft,
    /// 代码块样式覆盖。
    pub code_block: CodeBlockDraft,
    /// 表格样式覆盖。
    pub table: TableDraft,
    /// 列表样式覆盖。
    pub list: ListDraft,
    /// 分割线样式覆盖。
    pub hr: HrDraft,
    /// 链接样式覆盖。
    pub link: LinkDraft,
    /// Wiki 双链与本地路径笔记链接样式覆盖。
    pub wikilink: WikilinkDraft,
    /// 加粗文本样式覆盖。
    pub strong: StrongDraft,
    /// 强调文本样式覆盖。
    pub em: EmDraft,
    /// 高亮文本样式覆盖。
    pub mark: MarkDraft,
    /// 5 级 Alert 提示框颜色覆盖。
    pub alerts: [Option<String>; 5],
    /// 随包分发的字体文件声明。
    pub bundled_fonts: Vec<BundledFontDraft>,
    /// 扩展语法条目（粗体、斜体及额外 12 个词法类），不干扰工作室基础 9 色表。
    syntax_styles: crate::SyntaxOverrides,
    /// M1 新增排版几何参数的无损透传。
    extra_style: TypesetStyle,
    /// M1 新增元素颜色的无损透传。
    extra_colors: crate::DocColors,
}

/// 将颜色格式化为 `#RRGGBB`（不透明）或 `#RRGGBBAA`（半透明）。
pub fn format_color(color: Rgba) -> String {
    let ch = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = ch(color.a);
    if a == 255 {
        format!("#{:02X}{:02X}{:02X}", ch(color.r), ch(color.g), ch(color.b))
    } else {
        format!(
            "#{:02X}{:02X}{:02X}{:02X}",
            ch(color.r),
            ch(color.g),
            ch(color.b),
            a
        )
    }
}

/// 解析 `#RRGGBB`、`#RRGGBBAA` 或 `rgba(r, g, b, a)` 颜色字面量。
pub fn parse_color_literal(value: &str) -> Option<Rgba> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let number = u32::from_str_radix(hex, 16).ok()?;
        return Some(if hex.len() == 6 {
            Rgba::hex(number)
        } else {
            Rgba::hex(number >> 8).alpha((number & 255) as f32 / 255.0)
        });
    }
    let mut fields = value
        .strip_prefix("rgba(")?
        .strip_suffix(')')?
        .split(',')
        .map(str::trim);
    let mut rgb = 0u32;
    for _ in 0..3 {
        let channel = fields.next()?;
        if channel.len() > 3 || !channel.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        rgb = (rgb << 8) | u32::from(channel.parse::<u8>().ok()?);
    }
    let alpha = fields.next()?.parse::<f32>().ok()?;
    if fields.next().is_some() || !(0.0..=1.0).contains(&alpha) {
        return None;
    }
    Some(Rgba::hex(rgb).alpha(alpha))
}

/// 将任意名称规范化为合法且可安装的自定义主题 ID（`custom.<slug>`）。
pub fn custom_theme_id(raw: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        let low = ch.to_ascii_lowercase();
        if low.is_ascii_lowercase() || low.is_ascii_digit() {
            slug.push(low);
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        slug.push_str("studio");
    }
    let id = format!("custom.{slug}");
    if valid_id(&id) {
        id
    } else {
        "custom.studio".to_owned()
    }
}

fn opt_color(color: Option<Rgba>) -> Option<String> {
    color.map(format_color)
}

impl ThemeDraft {
    /// 从已解析主题的指定明暗变体抽取完整可编辑草稿。
    ///
    /// # Panics
    ///
    /// 当 `theme` 同时不包含浅色与深色任一变体时触发 panic（正常构造的 [`Theme`] 总包含至少一个变体）。
    pub fn from_theme(theme: &Theme, dark: bool) -> Self {
        let variant = theme
            .variant(dark)
            .or_else(|| theme.variant(!dark))
            .expect("theme has at least one variant");
        let p = &variant.palette;
        let c = &variant.colors;
        let s = &variant.style;
        let actual_dark = p.dark;
        // 工作室只编辑当前外观的快照，不能将其直接覆盖到带备选项的源包。
        let editable = !theme.requires_snapshot() && crate::installable_id(&theme.meta.id);
        let editable_id = if editable {
            theme.meta.id.clone()
        } else if theme.requires_snapshot() && crate::installable_id(&theme.meta.id) {
            let id = custom_theme_id(&format!("{}-copy", theme.meta.id));
            if id == theme.meta.id {
                "custom.snapshot".into()
            } else {
                id
            }
        } else {
            custom_theme_id(
                theme
                    .meta
                    .id
                    .strip_prefix("plinth.")
                    .unwrap_or(&theme.meta.name),
            )
        };
        let editable_name = if editable {
            theme.meta.name.clone()
        } else {
            format!("{} Custom", theme.meta.name)
        };

        let mut syntax = BTreeMap::new();
        for (key, color) in [
            ("text", p.syntax_text),
            ("keyword", p.syntax_keyword),
            ("builtin", p.syntax_builtin),
            ("string", p.syntax_string),
            ("number", p.syntax_number),
            ("comment", p.syntax_comment),
            ("function", p.syntax_function),
            ("decorator", p.syntax_decorator),
            ("property", p.syntax_property),
        ] {
            syntax.insert(key.to_owned(), format_color(color));
        }

        let mut headings = std::array::from_fn(|_| HeadingDraft::default());
        for (i, hs) in s.headings.iter().enumerate() {
            headings[i] = HeadingDraft {
                scale: Some(hs.scale),
                weight: hs.weight,
                line_height: Some(hs.line_height),
                margin_top: hs.margin_top,
                margin_bottom: hs.margin_bottom,
                align: Some(hs.align),
                uppercase: hs.uppercase,
                rule: Some(hs.rule),
                color: opt_color(c.headings[i]),
                rule_color: opt_color(c.heading_rules[i]),
            };
        }

        // 保留语义颜色引用，避免编辑强调色后仍使用原配色派生的固定色值。
        let overrides = variant.overrides.as_deref();
        let chrome = overrides.map_or_else(
            || {
                let mut chrome = BTreeMap::new();
                if let Some(c) = variant.card_border {
                    chrome.insert("card_border".to_owned(), format_color(c));
                }
                if let Some(c) = variant.bevel_light {
                    chrome.insert("bevel_light".to_owned(), format_color(c));
                }
                if let Some(c) = variant.bevel_dark {
                    chrome.insert("bevel_dark".to_owned(), format_color(c));
                }
                if let Some(c) = variant.surface_pattern_color {
                    chrome.insert("surface_pattern_color".to_owned(), format_color(c));
                }

                chrome
            },
            |source| source.chrome.clone(),
        );

        Self {
            id: editable_id,
            name: editable_name,
            version: theme.meta.version.clone(),
            author: theme.meta.author.clone(),
            description: theme.meta.description.clone(),
            dark: actual_dark,
            layout: theme.layout,
            backdrop: variant.backdrop,
            backdrop_image: variant.backdrop_image.clone(),
            alternate: None,
            frame: format_color(p.frame_bg),
            card: overrides.map_or_else(|| format_color(p.editor_bg), |source| source.card.clone()),
            text: format_color(p.text),
            text_muted: format_color(p.text_muted),
            accent: format_color(p.accent),
            popup: Some(format_color(p.popup_bg)),
            text_dim: Some(format_color(p.text_dim)),
            accent_fill: overrides.map_or_else(
                || Some(format_color(p.accent_fill)),
                |source| source.accent_fill.clone(),
            ),
            selection: overrides.map_or_else(
                || Some(format_color(p.selection)),
                |source| source.selection.clone(),
            ),
            error: Some(format_color(p.error)),
            warning: Some(format_color(p.warning)),
            tinted_tab: overrides.and_then(|source| source.tinted_tab),
            gutter: Some([
                format_color(p.gutter_text),
                format_color(p.gutter_text_current),
            ]),
            git: Some([
                format_color(p.diff_modified.mark),
                format_color(p.git_added),
                format_color(p.git_deleted),
                format_color(p.git_conflict),
            ]),
            chrome,
            syntax,
            ansi: Some(p.ansi.map(format_color)),
            ui_font: theme.fonts.ui.clone(),
            ui_cjk_font: theme.fonts.ui_cjk.clone(),
            body_font: theme.fonts.body.clone(),
            body_cjk_font: theme.fonts.body_cjk.clone(),
            heading_font: theme.fonts.heading.clone(),
            heading_cjk_font: theme.fonts.heading_cjk.clone(),
            mono_font: theme.fonts.mono.clone(),
            mono_cjk_font: theme.fonts.mono_cjk.clone(),
            emphasis_font: theme.fonts.emphasis.clone(),
            math_font: theme.fonts.math.clone(),
            font_size: s.font_size,
            line_height: Some(s.line_height),
            letter_spacing: Some(s.letter_spacing),
            paragraph_gap: Some(s.paragraph_gap),
            content_width: s.content_width,
            headings_weight: None,
            headings_line_height: None,
            headings_align: None,
            headings_margin_top: None,
            headings_margin_bottom: None,
            headings_color: None,
            headings,
            blockquote: BlockquoteDraft {
                style: Some(s.quote),
                bar_width: s.quote_bar_width,
                indent: s.quote_indent,
                radius: Some(s.quote_radius),
                color: opt_color(c.quote_text),
                bar_color: opt_color(c.quote_bar),
                bg: opt_color(c.quote_bg),
            },
            inline_code: InlineCodeDraft {
                scale: Some(s.inline_code_scale),
                radius: Some(s.inline_code_radius),
                color: opt_color(c.inline_code_text),
                bg: opt_color(c.inline_code_bg),
                border: opt_color(c.inline_code_border),
            },
            code_block: CodeBlockDraft {
                style: Some(s.code),
                scale: Some(s.code_scale),
                line_height: Some(s.code_line_height),
                radius: Some(s.code_radius),
                bg: opt_color(c.code_bg),
                border: opt_color(c.code_border),
            },
            table: TableDraft {
                style: Some(s.table),
                frame: s.table_frame.then_some(true),
                padding_y: s.table_padding_y,
                scale: Some(s.table_scale),
                radius: Some(s.table_radius),
                header_bg: opt_color(c.table_head),
                header_color: opt_color(c.table_head_text),
                stripe_bg: opt_color(c.table_stripe),
                border: opt_color(c.table_border),
                line: opt_color(c.table_line),
            },
            list: ListDraft {
                bullet: Some(s.list_bullet),
                indent: s.list_indent,
                gap: s.list_gap,
                color: opt_color(c.list_marker),
            },
            hr: HrDraft {
                height: Some(s.hr_height),
                margin: s.hr_margin,
                color: opt_color(c.hr),
            },
            link: LinkDraft {
                external_icon: (!s.external_icon).then_some(false),
                underline: (s.link_underline != LinkUnderline::Default).then_some(s.link_underline),
                color: opt_color(c.link),
            },
            wikilink: WikilinkDraft {
                style: Some(s.wikilink_style),
                radius: Some(s.wikilink_radius),
                border_width: (s.wikilink_border_width
                    != TypesetStyle::BUILTIN.wikilink_border_width)
                    .then_some(s.wikilink_border_width),
                color: opt_color(c.wikilink),
                bg: opt_color(c.wikilink_bg),
                border: opt_color(c.wikilink_border),
                hover_bg: opt_color(c.wikilink_hover_bg),
            },
            strong: StrongDraft {
                weight: s.strong_weight,
                color: opt_color(c.strong),
            },
            em: EmDraft {
                em_font: Some(s.em_font),
                color: opt_color(c.em),
            },
            mark: MarkDraft {
                bg: opt_color(c.mark_bg),
                color: opt_color(c.mark_text),
            },
            alerts: c.alerts.map(opt_color),
            bundled_fonts: Vec::new(),
            syntax_styles: variant.syntax_overrides,
            extra_style: *s,
            extra_colors: *c,
        }
    }

    /// 基于当前配色创建独立草稿，保留明暗变体和窗口布局，不带原包的其他预设。
    ///
    /// # Panics
    ///
    /// 主题必须至少有一个变体。
    pub fn palette_copy(theme: &Theme, dark: bool, id: String, name: String) -> Self {
        let mut draft = Self::from_variants(theme, dark);
        draft.id = id;
        draft.name = name;
        draft
    }

    /// 为源码编辑、导出和网页预设保留同一主题的全部明暗变体。
    ///
    /// # Panics
    ///
    /// 主题必须至少有一个变体。
    pub fn from_variants(theme: &Theme, dark: bool) -> Self {
        let mut draft = Self::from_theme(theme, dark);
        if theme.light.is_some() && theme.dark.is_some() {
            draft.alternate = Some(Box::new(Self::from_theme(theme, !dark)));
        }
        draft
    }

    /// 从不带备选项的 `theme.toml` 解析单模式或 `auto` 草稿。
    ///
    /// # Errors
    ///
    /// 当清单无效或包含工作室无法保留的配色、节奏选项时返回 [`ManifestError`]。
    pub fn from_toml(source: &str, dark: bool) -> Result<Self, ManifestError> {
        let resolved = resolve_theme(parse_manifest(source)?)?;
        if !resolved.options.is_empty()
            || resolved
                .light
                .iter()
                .chain(&resolved.dark)
                .any(|v| v.has_inks)
        {
            return Err(ManifestError::from_msg(
                "Install the manifest to preserve named colors, colorways and rhythms.",
            ));
        }
        let read = |dark| -> Result<Self, ManifestError> {
            let mut draft = Self::from_manifest(parse_manifest(source)?, dark)?;
            draft.layout = resolved.layout;
            if let Some(v) = resolved.variant(draft.dark) {
                draft.backdrop = v.backdrop;
                draft.backdrop_image.clone_from(&v.backdrop_image);
                draft.syntax_styles = v.syntax_overrides;
                draft.extra_style = v.style;
                draft.extra_colors = v.colors;
            }
            Ok(draft)
        };
        let mut draft = read(dark)?;
        if resolved.meta.scheme == Scheme::Auto {
            draft.alternate = Some(Box::new(read(!dark)?));
        }
        Ok(draft)
    }

    /// 是否在同一个主题包内保留两套明暗色板。
    pub fn is_adaptive(&self) -> bool {
        self.alternate.is_some()
    }

    /// 编辑另一套颜色，共用的字号、字体、版式及元信息不变。
    pub fn select_variant(&mut self, dark: bool) {
        if dark == self.dark {
            return;
        }
        let Some(other) = &mut self.alternate else {
            return;
        };
        macro_rules! swap_colors {
            ($($field:ident $(.$part:ident)?),+ $(,)?) => {
                $(std::mem::swap(&mut self.$field $(.$part)?, &mut other.$field $(.$part)?);)+
            };
        }
        swap_colors!(
            dark,
            backdrop,
            backdrop_image,
            frame,
            card,
            text,
            text_muted,
            accent,
            popup,
            text_dim,
            accent_fill,
            selection,
            error,
            warning,
            tinted_tab,
            gutter,
            git,
            chrome,
            syntax,
            ansi,
            headings_color,
            blockquote.color,
            blockquote.bg,
            blockquote.bar_color,
            inline_code.color,
            inline_code.bg,
            inline_code.border,
            code_block.bg,
            code_block.border,
            table.header_bg,
            table.header_color,
            table.stripe_bg,
            table.border,
            table.line,
            list.color,
            hr.color,
            link.color,
            wikilink.color,
            wikilink.bg,
            wikilink.border,
            wikilink.hover_bg,
            strong.color,
            em.color,
            mark,
            alerts,
            syntax_styles,
            extra_colors,
        );
        for (active, inactive) in self.headings.iter_mut().zip(&mut other.headings) {
            std::mem::swap(&mut active.color, &mut inactive.color);
            std::mem::swap(&mut active.rule_color, &mut inactive.rule_color);
        }
    }

    pub(crate) fn ensure_pair(&mut self) {
        if self.alternate.is_none() {
            self.alternate = Some(Box::new(Self::from_theme(&Theme::default(), !self.dark)));
        }
    }

    fn from_manifest(m: Manifest, dark: bool) -> Result<Self, ManifestError> {
        type VariantParts = (
            bool,
            RawPalette,
            Option<BTreeMap<String, String>>,
            Option<BTreeMap<String, crate::manifest::RawSyntaxEntry>>,
            Option<[String; 16]>,
            BTreeMap<String, Table>,
        );
        let (actual_dark, palette, chrome, syntax, ansi, variant_elements): VariantParts =
            match (m.color_scheme, m.palette, m.light, m.dark) {
                (Scheme::Auto, None, Some(light), Some(dark_var)) => {
                    let v: Variant = if dark { dark_var } else { light };
                    (dark, v.palette, v.chrome, v.syntax, v.ansi, v.elements)
                }
                (Scheme::Dark, Some(p), None, None) => {
                    (true, p, m.chrome, m.syntax, m.ansi, BTreeMap::new())
                }
                (Scheme::Light, Some(p), None, None) => {
                    (false, p, m.chrome, m.syntax, m.ansi, BTreeMap::new())
                }
                _ => {
                    return Err(ManifestError::from_msg(
                        "invalid color_scheme/palette combination",
                    ));
                }
            };
        let raw_syntax = syntax.unwrap_or_default();
        let mut syntax_plain = BTreeMap::new();
        for (k, entry) in &raw_syntax {
            if let crate::manifest::RawSyntaxEntry::Color(c) = entry {
                syntax_plain.insert(k.clone(), c.clone());
            } else if let crate::manifest::RawSyntaxEntry::Styled { color: Some(c), .. } = entry {
                syntax_plain.insert(k.clone(), c.clone());
            }
        }

        let mut merged_elements = m.elements;
        for (section, table) in variant_elements {
            let entry = merged_elements.entry(section).or_default();
            for (k, v) in table {
                entry.insert(k, v);
            }
        }

        let t = m.typography;
        let merge_list = |a, b, fa, fb| -> Result<Vec<String>, ManifestError> {
            let mut out = crate::manifest::Families::names(a, fa)?;
            out.extend(crate::manifest::Families::names(b, fb)?);
            Ok(out)
        };

        let mut draft = Self {
            id: m.id,
            name: m.name,
            version: m.version,
            author: m.author,
            description: m.description,
            dark: actual_dark,
            layout: Default::default(),
            backdrop: None,
            backdrop_image: None,
            alternate: None,
            frame: palette.frame,
            card: palette.card,
            text: palette.text,
            text_muted: palette.text_muted,
            accent: palette.accent,
            popup: palette.popup,
            text_dim: palette.text_dim,
            accent_fill: palette.accent_fill,
            selection: palette.selection,
            error: palette.error,
            warning: palette.warning,
            tinted_tab: palette.tinted_tab,
            gutter: palette.gutter,
            git: palette.git,
            chrome: chrome.unwrap_or_default(),
            syntax: syntax_plain,
            ansi,
            ui_font: merge_list(
                t.ui_latin_font,
                t.ui_font,
                "typography.ui_latin_font",
                "typography.ui_font",
            )?,
            ui_cjk_font: crate::manifest::Families::names(t.ui_cjk_font, "typography.ui_cjk_font")?,
            body_font: merge_list(
                t.body_latin_font,
                t.body_font,
                "typography.body_latin_font",
                "typography.body_font",
            )?,
            body_cjk_font: crate::manifest::Families::names(
                t.body_cjk_font,
                "typography.body_cjk_font",
            )?,
            heading_font: merge_list(
                t.heading_latin_font,
                t.heading_font,
                "typography.heading_latin_font",
                "typography.heading_font",
            )?,
            heading_cjk_font: crate::manifest::Families::names(
                t.heading_cjk_font,
                "typography.heading_cjk_font",
            )?,
            mono_font: merge_list(
                t.mono_latin_font,
                t.mono_font,
                "typography.mono_latin_font",
                "typography.mono_font",
            )?,
            mono_cjk_font: crate::manifest::Families::names(
                t.mono_cjk_font,
                "typography.mono_cjk_font",
            )?,
            emphasis_font: crate::manifest::Families::names(
                t.emphasis_font,
                "typography.emphasis_font",
            )?,
            math_font: merge_list(
                t.math_latin_font,
                t.math_font,
                "typography.math_latin_font",
                "typography.math_font",
            )?,
            font_size: t.font_size,
            line_height: t.line_height,
            letter_spacing: t.letter_spacing,
            paragraph_gap: t.paragraph_gap,
            content_width: t.content_width,
            headings_weight: None,
            headings_line_height: None,
            headings_align: None,
            headings_margin_top: None,
            headings_margin_bottom: None,
            headings_color: None,
            headings: std::array::from_fn(|_| HeadingDraft::default()),
            blockquote: BlockquoteDraft::default(),
            inline_code: InlineCodeDraft::default(),
            code_block: CodeBlockDraft::default(),
            table: TableDraft::default(),
            list: ListDraft::default(),
            hr: HrDraft::default(),
            link: LinkDraft::default(),
            wikilink: WikilinkDraft::default(),
            strong: StrongDraft::default(),
            em: EmDraft::default(),
            mark: MarkDraft::default(),
            alerts: std::array::from_fn(|_| None),
            bundled_fonts: m
                .fonts
                .into_iter()
                .map(|f| BundledFontDraft {
                    family: f.family,
                    src: f.src,
                    weight: f.weight,
                    italic: f
                        .style
                        .map(|s| matches!(s, crate::manifest::FontStyle::Italic)),
                    license: f.license,
                })
                .collect(),
            syntax_styles: crate::SyntaxOverrides::default(),
            extra_style: TypesetStyle::BUILTIN,
            extra_colors: crate::DocColors::default(),
        };

        draft.read_elements(&merged_elements);
        Ok(draft)
    }

    fn read_elements(&mut self, elements: &BTreeMap<String, Table>) {
        let num = |v: &toml::Value| match v {
            toml::Value::Float(n) => Some(*n as f32),
            toml::Value::Integer(n) => Some(*n as f32),
            _ => None,
        };
        let uint = |v: &toml::Value| v.as_integer().map(|n| n as u16);
        let text = |v: &toml::Value| v.as_str().map(str::to_owned);
        let align_val = |v: &toml::Value| match v.as_str() {
            Some("center") => Some(HeadingAlign::Center),
            Some("left") => Some(HeadingAlign::Left),
            _ => None,
        };
        let rule_val = |v: &toml::Value| match v.as_str() {
            Some("none") => Some(HeadingRule::None),
            Some("below") => Some(HeadingRule::Below),
            Some("double") => Some(HeadingRule::Double),
            Some("left_bar") => Some(HeadingRule::LeftBar),
            _ => None,
        };

        for (section, table) in elements {
            if let Some(i) = ["h1", "h2", "h3", "h4", "h5", "h6"]
                .iter()
                .position(|h| h == section)
            {
                let h = &mut self.headings[i];
                for (k, v) in table {
                    match k.as_str() {
                        "scale" => h.scale = num(v),
                        "weight" => h.weight = uint(v),
                        "line_height" => h.line_height = num(v),
                        "margin_top" => h.margin_top = num(v),
                        "margin_bottom" => h.margin_bottom = num(v),
                        "align" => h.align = align_val(v),
                        "uppercase" => h.uppercase = v.as_bool().unwrap_or(false),
                        "rule" => h.rule = rule_val(v),
                        "color" => h.color = text(v),
                        "rule_color" => h.rule_color = text(v),
                        _ => {}
                    }
                }
                continue;
            }
            match section.as_str() {
                "headings" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "weight" => self.headings_weight = uint(v),
                            "line_height" => self.headings_line_height = num(v),
                            "align" => self.headings_align = align_val(v),
                            "margin_top" => self.headings_margin_top = num(v),
                            "margin_bottom" => self.headings_margin_bottom = num(v),
                            "color" => self.headings_color = text(v),
                            _ => {}
                        }
                    }
                }
                "blockquote" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "style" => {
                                self.blockquote.style = match v.as_str() {
                                    Some("bar") => Some(QuoteStyle::Bar),
                                    Some("plain") => Some(QuoteStyle::Plain),
                                    Some("tinted") => Some(QuoteStyle::Tinted),
                                    _ => None,
                                }
                            }
                            "bar_width" => self.blockquote.bar_width = num(v),
                            "indent" => self.blockquote.indent = num(v),
                            "radius" => self.blockquote.radius = num(v),
                            "color" => self.blockquote.color = text(v),
                            "bar_color" => self.blockquote.bar_color = text(v),
                            "bg" => self.blockquote.bg = text(v),
                            _ => {}
                        }
                    }
                }
                "inline_code" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "scale" => self.inline_code.scale = num(v),
                            "radius" => self.inline_code.radius = num(v),
                            "color" => self.inline_code.color = text(v),
                            "bg" => self.inline_code.bg = text(v),
                            "border" => self.inline_code.border = text(v),
                            _ => {}
                        }
                    }
                }
                "code_block" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "style" => {
                                self.code_block.style = match v.as_str() {
                                    Some("flat") => Some(CodeStyle::Flat),
                                    Some("outline") => Some(CodeStyle::Outline),
                                    _ => None,
                                }
                            }
                            "scale" => self.code_block.scale = num(v),
                            "line_height" => self.code_block.line_height = num(v),
                            "radius" => self.code_block.radius = num(v),
                            "bg" => self.code_block.bg = text(v),
                            "border" => self.code_block.border = text(v),
                            _ => {}
                        }
                    }
                }
                "table" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "style" => {
                                self.table.style = match v.as_str() {
                                    Some("grid") => Some(TableStyle::Grid),
                                    Some("horizontal") => Some(TableStyle::Horizontal),
                                    Some("striped") => Some(TableStyle::Striped),
                                    Some("grid_striped") => Some(TableStyle::GridStriped),
                                    _ => None,
                                }
                            }
                            "scale" => self.table.scale = num(v),
                            "frame" => self.table.frame = v.as_bool(),
                            "padding_y" => self.table.padding_y = num(v),
                            "radius" => self.table.radius = num(v),
                            "header_bg" => self.table.header_bg = text(v),
                            "header_color" => self.table.header_color = text(v),
                            "stripe_bg" => self.table.stripe_bg = text(v),
                            "border" => self.table.border = text(v),
                            "line" => self.table.line = text(v),
                            _ => {}
                        }
                    }
                }
                "list" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "bullet" => {
                                self.list.bullet = match v.as_str() {
                                    Some("disc") => Some(ListBullet::Disc),
                                    Some("dash") => Some(ListBullet::Dash),
                                    Some("square") => Some(ListBullet::Square),
                                    Some("twin") => Some(ListBullet::Twin),
                                    _ => None,
                                }
                            }
                            "indent" => self.list.indent = num(v),
                            "gap" => self.list.gap = num(v),
                            "color" => self.list.color = text(v),
                            _ => {}
                        }
                    }
                }
                "hr" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "height" => self.hr.height = num(v),
                            "margin" => self.hr.margin = num(v),
                            "color" => self.hr.color = text(v),
                            _ => {}
                        }
                    }
                }
                "link" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "underline" => {
                                self.link.underline = match v.as_str() {
                                    Some("always") => Some(LinkUnderline::Always),
                                    Some("hover") => Some(LinkUnderline::Hover),
                                    Some("none") => Some(LinkUnderline::None),
                                    _ => None,
                                }
                            }
                            "external_icon" => self.link.external_icon = v.as_bool(),
                            "color" => self.link.color = text(v),
                            _ => {}
                        }
                    }
                }
                "wikilink" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "style" => {
                                self.wikilink.style = match v.as_str() {
                                    Some("button") => Some(WikilinkStyle::Button),
                                    Some("pill") => Some(WikilinkStyle::Pill),
                                    Some("text") => Some(WikilinkStyle::Text),
                                    _ => None,
                                }
                            }
                            "radius" => self.wikilink.radius = num(v),
                            "border_width" => self.wikilink.border_width = num(v),
                            "color" => self.wikilink.color = text(v),
                            "bg" => self.wikilink.bg = text(v),
                            "border" => self.wikilink.border = text(v),
                            "hover_bg" => self.wikilink.hover_bg = text(v),
                            _ => {}
                        }
                    }
                }
                "strong" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "weight" => self.strong.weight = uint(v),
                            "color" => self.strong.color = text(v),
                            _ => {}
                        }
                    }
                }
                "em" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "style" => {
                                self.em.em_font = match v.as_str() {
                                    Some("font") => Some(true),
                                    Some("italic") => Some(false),
                                    _ => None,
                                }
                            }
                            "color" => self.em.color = text(v),
                            _ => {}
                        }
                    }
                }
                "mark" => {
                    for (k, v) in table {
                        match k.as_str() {
                            "bg" => self.mark.bg = text(v),
                            "color" => self.mark.color = text(v),
                            _ => {}
                        }
                    }
                }
                "alerts" => {
                    for (k, v) in table {
                        if let Some(i) = ALERT_KEYS.iter().position(|n| n == k) {
                            self.alerts[i] = text(v);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// 切换草稿明暗极性并同步应用对应极性的基础调色板，保持排版与文档元素不变。
    pub fn apply_palette(&mut self, palette: &Palette) {
        self.select_variant(palette.dark);
        self.dark = palette.dark;
        self.frame = format_color(palette.frame_bg);
        self.card = format_color(palette.editor_bg);
        self.text = format_color(palette.text);
        self.text_muted = format_color(palette.text_muted);
        self.accent = format_color(palette.accent);
        self.popup = Some(format_color(palette.popup_bg));
        self.text_dim = Some(format_color(palette.text_dim));
        self.accent_fill = Some(format_color(palette.accent_fill));
        self.selection = Some(format_color(palette.selection));
        self.error = Some(format_color(palette.error));
        self.warning = Some(format_color(palette.warning));
        self.gutter = Some([
            format_color(palette.gutter_text),
            format_color(palette.gutter_text_current),
        ]);
        self.git = Some([
            format_color(palette.diff_modified.mark),
            format_color(palette.git_added),
            format_color(palette.git_deleted),
            format_color(palette.git_conflict),
        ]);
        self.syntax.clear();
        for (key, color) in [
            ("text", palette.syntax_text),
            ("keyword", palette.syntax_keyword),
            ("builtin", palette.syntax_builtin),
            ("string", palette.syntax_string),
            ("number", palette.syntax_number),
            ("comment", palette.syntax_comment),
            ("function", palette.syntax_function),
            ("decorator", palette.syntax_decorator),
            ("property", palette.syntax_property),
        ] {
            self.syntax.insert(key.to_owned(), format_color(color));
        }
        self.ansi = Some(palette.ansi.map(format_color));
    }

    /// 仅套用排版与文档元素风格预设，保留现有色彩、字体与元信息不变。
    pub fn apply_style_preset(&mut self, preset_id: StylePresetId) {
        let preset = style_preset(preset_id);
        let s: TypesetStyle = preset.style;
        self.font_size = s.font_size;
        self.line_height = Some(s.line_height);
        self.letter_spacing = Some(s.letter_spacing);
        self.paragraph_gap = Some(s.paragraph_gap);
        self.content_width = s.content_width;

        self.headings_weight = None;
        self.headings_line_height = None;
        self.headings_align = None;
        self.headings_margin_top = None;
        self.headings_margin_bottom = None;
        self.headings_color = None;

        for (i, hs) in s.headings.iter().enumerate() {
            self.headings[i] = HeadingDraft {
                scale: Some(hs.scale),
                weight: hs.weight,
                line_height: Some(hs.line_height),
                margin_top: hs.margin_top,
                margin_bottom: hs.margin_bottom,
                align: Some(hs.align),
                uppercase: hs.uppercase,
                rule: Some(hs.rule),
                color: if preset.accent_headings && i < 2 {
                    Some("$accent".to_owned())
                } else {
                    None
                },
                rule_color: if preset.accent_heading_rules && i < 2 {
                    Some("$accent".to_owned())
                } else {
                    None
                },
            };
        }

        self.blockquote = BlockquoteDraft {
            style: Some(s.quote),
            bar_width: s.quote_bar_width,
            indent: s.quote_indent,
            radius: Some(s.quote_radius),
            color: Some("$text_muted".to_owned()),
            bar_color: Some(if preset.accent_quote_bar {
                "$accent".to_owned()
            } else {
                "$border".to_owned()
            }),
            bg: None,
        };
        self.inline_code = InlineCodeDraft {
            scale: Some(s.inline_code_scale),
            radius: Some(s.inline_code_radius),
            color: None,
            bg: None,
            border: preset.inline_code_border.then(|| "$border".to_owned()),
        };
        self.code_block = CodeBlockDraft {
            style: Some(s.code),
            scale: Some(s.code_scale),
            line_height: Some(s.code_line_height),
            radius: Some(s.code_radius),
            bg: None,
            border: preset.code_block_border.then(|| "$border".to_owned()),
        };
        self.table = TableDraft {
            style: Some(s.table),
            frame: s.table_frame.then_some(true),
            padding_y: s.table_padding_y,
            scale: Some(s.table_scale),
            radius: Some(s.table_radius),
            header_bg: None,
            header_color: None,
            stripe_bg: None,
            border: None,
            line: None,
        };
        self.list = ListDraft {
            bullet: Some(s.list_bullet),
            indent: s.list_indent,
            gap: s.list_gap,
            color: preset.accent_list_marker.then(|| "$accent".to_owned()),
        };
        self.hr = HrDraft {
            height: Some(s.hr_height),
            margin: s.hr_margin,
            color: None,
        };
        self.link = LinkDraft {
            external_icon: (!s.external_icon).then_some(false),
            underline: (s.link_underline != LinkUnderline::Default).then_some(s.link_underline),
            color: None,
        };
        self.strong = StrongDraft {
            weight: s.strong_weight,
            color: None,
        };
        self.em = EmDraft {
            em_font: Some(s.em_font),
            color: None,
        };
    }
}

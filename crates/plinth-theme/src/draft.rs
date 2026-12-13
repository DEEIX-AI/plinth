//! 可双向序列化为 `theme.toml` 的完整主题编辑草稿模型（供主题工作室与随机生成器共用）。

use std::collections::BTreeMap;
use std::fmt::Write as _;

use toml::Table;

use crate::manifest::{Manifest, RawPalette, Variant};
use crate::{
    CodeStyle, Diagnostics, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, ManifestError,
    Palette, QuoteStyle, Rgba, Scheme, StylePresetId, TableStyle, Theme, TypesetStyle,
    parse_manifest, resolve_theme, style_preset, valid_id, validate,
};

/// `[chrome]` 支持的全部 31 个界面骨骼颜色字段名。
pub const CHROME_KEYS: [&str; 31] = [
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
    /// 下划线显示策略。
    pub underline: Option<LinkUnderline>,
    /// 链接文字颜色。
    pub color: Option<String>,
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

fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\u{0008}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{000C}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c <= '\u{001F}' || c == '\u{007F}' => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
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
        let editable_id = if crate::installable_id(&theme.meta.id) {
            theme.meta.id.clone()
        } else {
            custom_theme_id(
                theme
                    .meta
                    .id
                    .strip_prefix("plinth.")
                    .unwrap_or(&theme.meta.name),
            )
        };
        let editable_name = if crate::installable_id(&theme.meta.id) {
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
                rule: Some(hs.rule),
                color: opt_color(c.headings[i]),
                rule_color: opt_color(c.heading_rules[i]),
            };
        }

        Self {
            id: editable_id,
            name: editable_name,
            version: theme.meta.version.clone(),
            author: theme.meta.author.clone(),
            description: theme.meta.description.clone(),
            dark: actual_dark,
            frame: format_color(p.frame_bg),
            card: format_color(p.editor_bg),
            text: format_color(p.text),
            text_muted: format_color(p.text_muted),
            accent: format_color(p.accent),
            popup: Some(format_color(p.popup_bg)),
            text_dim: Some(format_color(p.text_dim)),
            accent_fill: Some(format_color(p.accent_fill)),
            selection: Some(format_color(p.selection)),
            error: Some(format_color(p.error)),
            warning: Some(format_color(p.warning)),
            tinted_tab: None,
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
            chrome: BTreeMap::new(),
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
                underline: (s.link_underline != LinkUnderline::Default).then_some(s.link_underline),
                color: opt_color(c.link),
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
        }
    }

    /// 从任意合法的 `theme.toml` 源文本解析草稿（支持单极性与 `auto` 清单）。
    ///
    /// # Errors
    ///
    /// 当 `source` 不是合法的 `theme.toml` 清单或包含非法字段值时返回 [`ManifestError`]。
    pub fn from_toml(source: &str, dark: bool) -> Result<Self, ManifestError> {
        let manifest = parse_manifest(source)?;
        // 先经由标准解析器校验全部字段范围与语法合法性。
        let _ = parse_manifest(source).and_then(resolve_theme)?;
        Self::from_manifest(manifest, dark)
    }

    fn from_manifest(m: Manifest, dark: bool) -> Result<Self, ManifestError> {
        type VariantParts = (
            bool,
            RawPalette,
            Option<BTreeMap<String, String>>,
            Option<BTreeMap<String, String>>,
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
            syntax: syntax.unwrap_or_default(),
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
                            "color" => self.link.color = text(v),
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

    /// 导出严格符合 theme-v1 规范的 `theme.toml` 文本。
    pub fn to_toml(&self) -> String {
        let scheme = if self.dark { "dark" } else { "light" };
        let mut out = String::new();
        let _ = writeln!(out, "schema_version = 1");
        let _ = writeln!(out, "id = {}", toml_string(&self.id));
        let _ = writeln!(out, "name = {}", toml_string(&self.name));
        let _ = writeln!(out, "version = {}", toml_string(&self.version));
        if let Some(author) = self.author.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = writeln!(out, "author = {}", toml_string(author));
        }
        if let Some(desc) = self.description.as_deref().filter(|s| !s.trim().is_empty()) {
            let _ = writeln!(out, "description = {}", toml_string(desc));
        }
        let _ = writeln!(out, "color_scheme = {scheme:?}");
        if let Some(ansi) = &self.ansi {
            let _ = write!(out, "ansi = [");
            for (i, v) in ansi.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&toml_string(v));
            }
            out.push_str("]\n");
        }
        out.push('\n');

        let _ = writeln!(out, "[palette]");
        let _ = writeln!(out, "frame = {}", toml_string(&self.frame));
        let _ = writeln!(out, "card = {}", toml_string(&self.card));
        if let Some(v) = &self.popup {
            let _ = writeln!(out, "popup = {}", toml_string(v));
        }
        let _ = writeln!(out, "text = {}", toml_string(&self.text));
        let _ = writeln!(out, "text_muted = {}", toml_string(&self.text_muted));
        if let Some(v) = &self.text_dim {
            let _ = writeln!(out, "text_dim = {}", toml_string(v));
        }
        let _ = writeln!(out, "accent = {}", toml_string(&self.accent));
        if let Some(v) = &self.accent_fill {
            let _ = writeln!(out, "accent_fill = {}", toml_string(v));
        }
        if let Some(v) = &self.selection {
            let _ = writeln!(out, "selection = {}", toml_string(v));
        }
        if let Some(v) = &self.error {
            let _ = writeln!(out, "error = {}", toml_string(v));
        }
        if let Some(v) = &self.warning {
            let _ = writeln!(out, "warning = {}", toml_string(v));
        }
        if let Some(v) = self.tinted_tab {
            let _ = writeln!(out, "tinted_tab = {v}");
        }
        if let Some([a, b]) = &self.gutter {
            let _ = writeln!(out, "gutter = [{}, {}]", toml_string(a), toml_string(b));
        }
        if let Some([a, b, c, d]) = &self.git {
            let _ = writeln!(
                out,
                "git = [{}, {}, {}, {}]",
                toml_string(a),
                toml_string(b),
                toml_string(c),
                toml_string(d)
            );
        }

        if !self.chrome.is_empty() {
            let _ = writeln!(out, "\n[chrome]");
            for (k, v) in &self.chrome {
                let _ = writeln!(out, "{k} = {}", toml_string(v));
            }
        }

        if !self.syntax.is_empty() {
            let _ = writeln!(out, "\n[syntax]");
            for (k, v) in &self.syntax {
                let _ = writeln!(out, "{k} = {}", toml_string(v));
            }
        }

        let has_typo = [
            &self.ui_font,
            &self.ui_cjk_font,
            &self.body_font,
            &self.body_cjk_font,
            &self.heading_font,
            &self.heading_cjk_font,
            &self.mono_font,
            &self.mono_cjk_font,
            &self.emphasis_font,
        ]
        .iter()
        .any(|l| !l.is_empty())
            || self.font_size.is_some()
            || self.line_height.is_some()
            || self.letter_spacing.is_some()
            || self.paragraph_gap.is_some()
            || self.content_width.is_some();

        if has_typo {
            let _ = writeln!(out, "\n[typography]");
            for (key, list) in [
                ("ui_font", &self.ui_font),
                ("ui_cjk_font", &self.ui_cjk_font),
                ("body_font", &self.body_font),
                ("body_cjk_font", &self.body_cjk_font),
                ("heading_font", &self.heading_font),
                ("heading_cjk_font", &self.heading_cjk_font),
                ("mono_font", &self.mono_font),
                ("mono_cjk_font", &self.mono_cjk_font),
                ("emphasis_font", &self.emphasis_font),
            ] {
                if list.len() == 1 {
                    let _ = writeln!(out, "{key} = {}", toml_string(&list[0]));
                } else if !list.is_empty() {
                    let items: Vec<String> = list.iter().map(|s| toml_string(s)).collect();
                    let _ = writeln!(out, "{key} = [{}]", items.join(", "));
                }
            }
            if let Some(v) = self.font_size {
                let _ = writeln!(out, "font_size = {v:.1}");
            }
            if let Some(v) = self.line_height {
                let _ = writeln!(out, "line_height = {v:.3}");
            }
            if let Some(v) = self.letter_spacing {
                let _ = writeln!(out, "letter_spacing = {v:.3}");
            }
            if let Some(v) = self.paragraph_gap {
                let _ = writeln!(out, "paragraph_gap = {v:.2}");
            }
            if let Some(v) = self.content_width {
                let _ = writeln!(out, "content_width = {v}");
            }
        }

        self.write_elements(&mut out);

        for font in &self.bundled_fonts {
            let _ = writeln!(out, "\n[[fonts]]");
            let _ = writeln!(out, "family = {}", toml_string(&font.family));
            let _ = writeln!(out, "src = {}", toml_string(&font.src));
            if let Some(w) = font.weight {
                let _ = writeln!(out, "weight = {w}");
            }
            if let Some(italic) = font.italic {
                let _ = writeln!(
                    out,
                    "style = {:?}",
                    if italic { "italic" } else { "normal" }
                );
            }
            if let Some(license) = &font.license {
                let _ = writeln!(out, "license = {}", toml_string(license));
            }
        }

        out
    }

    fn write_elements(&self, out: &mut String) {
        if self.headings_weight.is_some()
            || self.headings_line_height.is_some()
            || self.headings_align.is_some()
            || self.headings_margin_top.is_some()
            || self.headings_margin_bottom.is_some()
            || self.headings_color.is_some()
        {
            let _ = writeln!(out, "\n[elements.headings]");
            if let Some(v) = self.headings_weight {
                let _ = writeln!(out, "weight = {v}");
            }
            if let Some(v) = self.headings_line_height {
                let _ = writeln!(out, "line_height = {v:.2}");
            }
            if let Some(a) = self.headings_align {
                let _ = writeln!(out, "align = {:?}", align_str(a));
            }
            if let Some(v) = self.headings_margin_top {
                let _ = writeln!(out, "margin_top = {v:.2}");
            }
            if let Some(v) = self.headings_margin_bottom {
                let _ = writeln!(out, "margin_bottom = {v:.2}");
            }
            if let Some(v) = &self.headings_color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        for (i, h) in self.headings.iter().enumerate() {
            if h == &HeadingDraft::default() {
                continue;
            }
            let _ = writeln!(out, "\n[elements.h{}]", i + 1);
            if let Some(v) = h.scale {
                let _ = writeln!(out, "scale = {v:.3}");
            }
            if let Some(v) = h.weight {
                let _ = writeln!(out, "weight = {v}");
            }
            if let Some(v) = h.line_height {
                let _ = writeln!(out, "line_height = {v:.2}");
            }
            if let Some(v) = h.margin_top {
                let _ = writeln!(out, "margin_top = {v:.2}");
            }
            if let Some(v) = h.margin_bottom {
                let _ = writeln!(out, "margin_bottom = {v:.2}");
            }
            if let Some(a) = h.align {
                let _ = writeln!(out, "align = {:?}", align_str(a));
            }
            if let Some(r) = h.rule {
                let _ = writeln!(out, "rule = {:?}", rule_str(r));
            }
            if let Some(v) = &h.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
            if let Some(v) = &h.rule_color {
                let _ = writeln!(out, "rule_color = {}", toml_string(v));
            }
        }

        if self.blockquote != BlockquoteDraft::default() {
            let _ = writeln!(out, "\n[elements.blockquote]");
            if let Some(v) = self.blockquote.style {
                let _ = writeln!(out, "style = {:?}", quote_str(v));
            }
            if let Some(v) = self.blockquote.bar_width {
                let _ = writeln!(out, "bar_width = {v:.1}");
            }
            if let Some(v) = self.blockquote.indent {
                let _ = writeln!(out, "indent = {v:.1}");
            }
            if let Some(v) = self.blockquote.radius {
                let _ = writeln!(out, "radius = {v:.1}");
            }
            if let Some(v) = &self.blockquote.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
            if let Some(v) = &self.blockquote.bar_color {
                let _ = writeln!(out, "bar_color = {}", toml_string(v));
            }
            if let Some(v) = &self.blockquote.bg {
                let _ = writeln!(out, "bg = {}", toml_string(v));
            }
        }

        if self.inline_code != InlineCodeDraft::default() {
            let _ = writeln!(out, "\n[elements.inline_code]");
            if let Some(v) = self.inline_code.scale {
                let _ = writeln!(out, "scale = {v:.2}");
            }
            if let Some(v) = self.inline_code.radius {
                let _ = writeln!(out, "radius = {v:.1}");
            }
            if let Some(v) = &self.inline_code.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
            if let Some(v) = &self.inline_code.bg {
                let _ = writeln!(out, "bg = {}", toml_string(v));
            }
            if let Some(v) = &self.inline_code.border {
                let _ = writeln!(out, "border = {}", toml_string(v));
            }
        }

        if self.code_block != CodeBlockDraft::default() {
            let _ = writeln!(out, "\n[elements.code_block]");
            if let Some(v) = self.code_block.style {
                let _ = writeln!(out, "style = {:?}", code_str(v));
            }
            if let Some(v) = self.code_block.scale {
                let _ = writeln!(out, "scale = {v:.2}");
            }
            if let Some(v) = self.code_block.line_height {
                let _ = writeln!(out, "line_height = {v:.2}");
            }
            if let Some(v) = self.code_block.radius {
                let _ = writeln!(out, "radius = {v:.1}");
            }
            if let Some(v) = &self.code_block.bg {
                let _ = writeln!(out, "bg = {}", toml_string(v));
            }
            if let Some(v) = &self.code_block.border {
                let _ = writeln!(out, "border = {}", toml_string(v));
            }
        }

        if self.table != TableDraft::default() {
            let _ = writeln!(out, "\n[elements.table]");
            if let Some(v) = self.table.style {
                let _ = writeln!(out, "style = {:?}", table_str(v));
            }
            if let Some(v) = self.table.scale {
                let _ = writeln!(out, "scale = {v:.2}");
            }
            if let Some(v) = self.table.radius {
                let _ = writeln!(out, "radius = {v:.1}");
            }
            if let Some(v) = &self.table.header_bg {
                let _ = writeln!(out, "header_bg = {}", toml_string(v));
            }
            if let Some(v) = &self.table.header_color {
                let _ = writeln!(out, "header_color = {}", toml_string(v));
            }
            if let Some(v) = &self.table.stripe_bg {
                let _ = writeln!(out, "stripe_bg = {}", toml_string(v));
            }
            if let Some(v) = &self.table.border {
                let _ = writeln!(out, "border = {}", toml_string(v));
            }
            if let Some(v) = &self.table.line {
                let _ = writeln!(out, "line = {}", toml_string(v));
            }
        }

        if self.list != ListDraft::default() {
            let _ = writeln!(out, "\n[elements.list]");
            if let Some(v) = self.list.bullet {
                let _ = writeln!(out, "bullet = {:?}", bullet_str(v));
            }
            if let Some(v) = self.list.indent {
                let _ = writeln!(out, "indent = {v:.2}");
            }
            if let Some(v) = self.list.gap {
                let _ = writeln!(out, "gap = {v:.2}");
            }
            if let Some(v) = &self.list.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.hr != HrDraft::default() {
            let _ = writeln!(out, "\n[elements.hr]");
            if let Some(v) = self.hr.height {
                let _ = writeln!(out, "height = {v:.1}");
            }
            if let Some(v) = self.hr.margin {
                let _ = writeln!(out, "margin = {v:.2}");
            }
            if let Some(v) = &self.hr.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.link != LinkDraft::default() {
            let _ = writeln!(out, "\n[elements.link]");
            if let Some(v) = self.link.underline {
                let label = match v {
                    LinkUnderline::Always => "always",
                    LinkUnderline::Hover => "hover",
                    LinkUnderline::None => "none",
                    LinkUnderline::Default => "hover",
                };
                let _ = writeln!(out, "underline = {label:?}");
            }
            if let Some(v) = &self.link.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.strong != StrongDraft::default() {
            let _ = writeln!(out, "\n[elements.strong]");
            if let Some(v) = self.strong.weight {
                let _ = writeln!(out, "weight = {v}");
            }
            if let Some(v) = &self.strong.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.em != EmDraft::default() {
            let _ = writeln!(out, "\n[elements.em]");
            if let Some(em_font) = self.em.em_font {
                let _ = writeln!(out, "style = {:?}", if em_font { "font" } else { "italic" });
            }
            if let Some(v) = &self.em.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.mark != MarkDraft::default() {
            let _ = writeln!(out, "\n[elements.mark]");
            if let Some(v) = &self.mark.bg {
                let _ = writeln!(out, "bg = {}", toml_string(v));
            }
            if let Some(v) = &self.mark.color {
                let _ = writeln!(out, "color = {}", toml_string(v));
            }
        }

        if self.alerts.iter().any(Option::is_some) {
            let _ = writeln!(out, "\n[elements.alerts]");
            for (key, value) in ALERT_KEYS.iter().zip(&self.alerts) {
                if let Some(v) = value {
                    let _ = writeln!(out, "{key} = {}", toml_string(v));
                }
            }
        }
    }

    /// 经由标准 `theme.toml` 解析器与对比度诊断验证器生成所见即所得的预览主题与报告。
    ///
    /// # Errors
    ///
    /// 当当前草稿生成的 `theme.toml` 未通过结构校验或主题解析时返回 [`ManifestError`]。
    pub fn resolve(&self) -> Result<(Theme, Diagnostics), ManifestError> {
        let source = self.to_toml();
        let manifest = parse_manifest(&source)?;
        let theme = resolve_theme(manifest)?;
        let diagnostics = validate(&theme);
        Ok((theme, diagnostics))
    }
}

fn align_str(a: HeadingAlign) -> &'static str {
    match a {
        HeadingAlign::Left => "left",
        HeadingAlign::Center => "center",
    }
}

fn rule_str(r: HeadingRule) -> &'static str {
    match r {
        HeadingRule::None => "none",
        HeadingRule::Below => "below",
        HeadingRule::Double => "double",
        HeadingRule::LeftBar => "left_bar",
    }
}

fn quote_str(q: QuoteStyle) -> &'static str {
    match q {
        QuoteStyle::Bar => "bar",
        QuoteStyle::Plain => "plain",
        QuoteStyle::Tinted => "tinted",
    }
}

fn code_str(c: CodeStyle) -> &'static str {
    match c {
        CodeStyle::Flat => "flat",
        CodeStyle::Outline => "outline",
    }
}

fn table_str(t: TableStyle) -> &'static str {
    match t {
        TableStyle::Grid => "grid",
        TableStyle::Horizontal => "horizontal",
        TableStyle::Striped => "striped",
        TableStyle::GridStriped => "grid_striped",
    }
}

fn bullet_str(b: ListBullet) -> &'static str {
    match b {
        ListBullet::Disc => "disc",
        ListBullet::Dash => "dash",
        ListBullet::Square => "square",
    }
}

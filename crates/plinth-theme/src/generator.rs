//! 基于审美维度备选池的随机主题生成器，输出严格符合 theme-v1 规范的主题与清单。

use std::collections::HashSet;
use std::fmt::Write as _;

use crate::{Rgba, Theme, parse_manifest, resolve_theme};

/// 可独立锁定的主题维度。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeDimension {
    /// 基底纸面与强调色。
    Color,
    /// 中西文与等宽字体搭配。
    Fonts,
    /// 标题比例、粗细与装饰线。
    Headings,
    /// 引用、代码块、表格与列表块件质感。
    Blocks,
    /// 行高、字距、段距、内容宽度与行内细节。
    Rhythm,
}

impl ThemeDimension {
    /// 与外观页锁定按钮顺序一致的五个维度。
    pub const ALL: [Self; 5] = [
        Self::Color,
        Self::Fonts,
        Self::Headings,
        Self::Blocks,
        Self::Rhythm,
    ];
}

/// 各个维度的锁定状态；锁定的维度在再次随机时保持不变。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThemeLocks {
    /// 锁定纸面与强调色。
    pub color: bool,
    /// 锁定字体搭配。
    pub fonts: bool,
    /// 锁定标题样式。
    pub headings: bool,
    /// 锁定块件样式。
    pub blocks: bool,
    /// 锁定排版节奏。
    pub rhythm: bool,
}

impl ThemeLocks {
    /// 返回指定维度当前是否已锁定。
    pub const fn is_locked(&self, dim: ThemeDimension) -> bool {
        match dim {
            ThemeDimension::Color => self.color,
            ThemeDimension::Fonts => self.fonts,
            ThemeDimension::Headings => self.headings,
            ThemeDimension::Blocks => self.blocks,
            ThemeDimension::Rhythm => self.rhythm,
        }
    }

    /// 切换指定维度的锁定状态。
    pub const fn toggle(&mut self, dim: ThemeDimension) {
        match dim {
            ThemeDimension::Color => self.color = !self.color,
            ThemeDimension::Fonts => self.fonts = !self.fonts,
            ThemeDimension::Headings => self.headings = !self.headings,
            ThemeDimension::Blocks => self.blocks = !self.blocks,
            ThemeDimension::Rhythm => self.rhythm = !self.rhythm,
        }
    }
}

/// 字体备选搭配（拆开西文、中文与强调字族）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontPairing {
    /// 面向 UI 摘要的中文短名称。
    pub label_zh: String,
    /// 面向 UI 摘要的英文短名称。
    pub label_en: String,
    /// 正文西文优先字体。
    pub body_latin: Option<String>,
    /// 正文中文字体。
    pub body_cjk: Option<String>,
    /// 标题西文优先字体。
    pub heading_latin: Option<String>,
    /// 标题中文字体。
    pub heading_cjk: Option<String>,
    /// 代码与行内代码西文等宽字体。
    pub mono_latin: Option<String>,
    /// 强调字体（优先楷体）。
    pub emphasis: Option<String>,
    /// 是否包含专用强调字体（供 `em.style = "font"` 使用）。
    pub has_kai_emphasis: bool,
}

/// 一套可复现、可导出的主题组合配方。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeRecipe {
    /// 是否为深色模式。
    pub dark: bool,
    /// 纸面基底序号。
    pub surface: usize,
    /// 强调色序号。
    pub accent: usize,
    /// 选用的字体搭配。
    pub fonts: FontPairing,
    /// 标题气格预设序号。
    pub heading: usize,
    /// 块件质感预设序号。
    pub blocks: usize,
    /// 阅读节奏预设序号。
    pub rhythm: usize,
    /// 生成本次配方的随机种子。
    pub seed: u64,
}

/// 用于界面展示的本地化摘要与预览色块。
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeRecipeSummary {
    /// 组合标题。
    pub title: String,
    /// 五个维度的短标签。
    pub dimensions: [String; 5],
    /// 纸面预览色。
    pub surface: Rgba,
    /// 强调预览色。
    pub accent: Rgba,
}

#[derive(Clone, Copy)]
struct SurfacePreset {
    name_zh: &'static str,
    name_en: &'static str,
    frame: &'static str,
    card: &'static str,
    popup: &'static str,
    #[allow(dead_code)]
    sidebar: &'static str,
    text: &'static str,
    text_muted: &'static str,
    table_head: &'static str,
    table_stripe: &'static str,
    mark_bg: &'static str,
}

#[derive(Clone, Copy)]
struct AccentPreset {
    name_zh: &'static str,
    name_en: &'static str,
    accent: &'static str,
    accent_fill: &'static str,
}

const LIGHT_SURFACES: [SurfacePreset; 8] = [
    SurfacePreset {
        name_zh: "晴白",
        name_en: "Day",
        frame: "#eff1f5",
        card: "#ffffff",
        popup: "#ffffff",
        sidebar: "#f5f7fa",
        text: "#1f2328",
        text_muted: "#57606a",
        table_head: "#f3f5f8",
        table_stripe: "#fafbfc",
        mark_bg: "#fff3b8",
    },
    SurfacePreset {
        name_zh: "宣纸",
        name_en: "Paper",
        frame: "#eeeae0",
        card: "#faf7f0",
        popup: "#fdfbf7",
        sidebar: "#f4f0e6",
        text: "#26231e",
        text_muted: "#5c554b",
        table_head: "#f1ece0",
        table_stripe: "#f6f2e8",
        mark_bg: "#f7e6ad",
    },
    SurfacePreset {
        name_zh: "素麻",
        name_en: "Linen",
        frame: "#e9e5dc",
        card: "#f5f1e8",
        popup: "#faf8f2",
        sidebar: "#eee9df",
        text: "#24211b",
        text_muted: "#595348",
        table_head: "#ebe5d9",
        table_stripe: "#f1ece1",
        mark_bg: "#f2df9e",
    },
    SurfacePreset {
        name_zh: "晨雾",
        name_en: "Mist",
        frame: "#e6ebf0",
        card: "#f6f8fb",
        popup: "#fbfcfe",
        sidebar: "#edf1f6",
        text: "#1e242c",
        text_muted: "#535d6b",
        table_head: "#ebf0f5",
        table_stripe: "#f2f5f9",
        mark_bg: "#fceeb5",
    },
    SurfacePreset {
        name_zh: "薄荷",
        name_en: "Sage",
        frame: "#e6ede9",
        card: "#f6faf7",
        popup: "#fbfdfb",
        sidebar: "#edf4f0",
        text: "#1c2621",
        text_muted: "#4f5f57",
        table_head: "#eaf2ed",
        table_stripe: "#f1f7f3",
        mark_bg: "#f8ebb3",
    },
    SurfacePreset {
        name_zh: "樱云",
        name_en: "Petal",
        frame: "#f0e8eb",
        card: "#fcf7f8",
        popup: "#fefbfc",
        sidebar: "#f6eef0",
        text: "#271f23",
        text_muted: "#615158",
        table_head: "#f3e9ec",
        table_stripe: "#f9f2f4",
        mark_bg: "#fbeab6",
    },
    SurfacePreset {
        name_zh: "海盐",
        name_en: "Salt",
        frame: "#e5ecf0",
        card: "#f5f9fc",
        popup: "#fafdff",
        sidebar: "#ecf3f7",
        text: "#1d252b",
        text_muted: "#525e68",
        table_head: "#e9f0f5",
        table_stripe: "#f1f6fa",
        mark_bg: "#faebb4",
    },
    SurfacePreset {
        name_zh: "麦秋",
        name_en: "Oat",
        frame: "#ede7db",
        card: "#f9f5ec",
        popup: "#fdfaf3",
        sidebar: "#f2ede1",
        text: "#25211a",
        text_muted: "#5d5548",
        table_head: "#efe9dc",
        table_stripe: "#f5f0e4",
        mark_bg: "#f5e3a4",
    },
];

const LIGHT_ACCENTS: [AccentPreset; 8] = [
    AccentPreset {
        name_zh: "钴蓝",
        name_en: "Cobalt",
        accent: "#2557a7",
        accent_fill: "#2557a7",
    },
    AccentPreset {
        name_zh: "松绿",
        name_en: "Pine",
        accent: "#1f6150",
        accent_fill: "#1f6150",
    },
    AccentPreset {
        name_zh: "朱砂",
        name_en: "Vermilion",
        accent: "#ad3427",
        accent_fill: "#ad3427",
    },
    AccentPreset {
        name_zh: "紫檀",
        name_en: "Plum",
        accent: "#6b3fa0",
        accent_fill: "#6b3fa0",
    },
    AccentPreset {
        name_zh: "靛青",
        name_en: "Indigo",
        accent: "#364fc7",
        accent_fill: "#364fc7",
    },
    AccentPreset {
        name_zh: "琥珀",
        name_en: "Amber",
        accent: "#8f4e08",
        accent_fill: "#8f4e08",
    },
    AccentPreset {
        name_zh: "青瓷",
        name_en: "Teal",
        accent: "#15636b",
        accent_fill: "#15636b",
    },
    AccentPreset {
        name_zh: "黛墨",
        name_en: "Slate",
        accent: "#3b495e",
        accent_fill: "#3b495e",
    },
];

const DARK_SURFACES: [SurfacePreset; 8] = [
    SurfacePreset {
        name_zh: "夜航",
        name_en: "Night",
        frame: "#14171d",
        card: "#1b1f27",
        popup: "#222732",
        sidebar: "#171b22",
        text: "#e6e9ef",
        text_muted: "#9ca4b3",
        table_head: "#232833",
        table_stripe: "#1f242d",
        mark_bg: "#57431d",
    },
    SurfacePreset {
        name_zh: "墨砚",
        name_en: "Ink",
        frame: "#111214",
        card: "#18191c",
        popup: "#202226",
        sidebar: "#151619",
        text: "#e8e8ea",
        text_muted: "#a0a2a8",
        table_head: "#222428",
        table_stripe: "#1d1f23",
        mark_bg: "#55421c",
    },
    SurfacePreset {
        name_zh: "炭褐",
        name_en: "Espresso",
        frame: "#171412",
        card: "#201c19",
        popup: "#292420",
        sidebar: "#1b1715",
        text: "#ebe6df",
        text_muted: "#aba296",
        table_head: "#2a2520",
        table_stripe: "#25201c",
        mark_bg: "#5e461d",
    },
    SurfacePreset {
        name_zh: "深海",
        name_en: "Abyss",
        frame: "#101720",
        card: "#16202b",
        popup: "#1d2937",
        sidebar: "#131c26",
        text: "#e3ebf4",
        text_muted: "#98a9bc",
        table_head: "#1e2b39",
        table_stripe: "#1a2531",
        mark_bg: "#56451e",
    },
    SurfacePreset {
        name_zh: "苔夜",
        name_en: "Moss",
        frame: "#111815",
        card: "#17201c",
        popup: "#1e2924",
        sidebar: "#141c18",
        text: "#e4ebe7",
        text_muted: "#97a89f",
        table_head: "#1f2a25",
        table_stripe: "#1b2520",
        mark_bg: "#54451d",
    },
    SurfacePreset {
        name_zh: "暗紫",
        name_en: "Dusk",
        frame: "#17141d",
        card: "#1f1b27",
        popup: "#272231",
        sidebar: "#1b1722",
        text: "#eae6f2",
        text_muted: "#a59db5",
        table_head: "#282332",
        table_stripe: "#231f2c",
        mark_bg: "#5a441e",
    },
    SurfacePreset {
        name_zh: "远山",
        name_en: "Slate",
        frame: "#191c22",
        card: "#21252d",
        popup: "#292e38",
        sidebar: "#1d2128",
        text: "#e6e9f0",
        text_muted: "#a1a8b5",
        table_head: "#2a2f39",
        table_stripe: "#252932",
        mark_bg: "#5c4820",
    },
    SurfacePreset {
        name_zh: "玄铁",
        name_en: "Graphite",
        frame: "#16181a",
        card: "#1e2023",
        popup: "#26292d",
        sidebar: "#1a1c1f",
        text: "#e8eaed",
        text_muted: "#a2a7af",
        table_head: "#272a2e",
        table_stripe: "#222529",
        mark_bg: "#59461f",
    },
];

const DARK_ACCENTS: [AccentPreset; 8] = [
    AccentPreset {
        name_zh: "天青",
        name_en: "Sky",
        accent: "#7eb6ff",
        accent_fill: "#2f64ad",
    },
    AccentPreset {
        name_zh: "竹青",
        name_en: "Jade",
        accent: "#6bd1b2",
        accent_fill: "#206e58",
    },
    AccentPreset {
        name_zh: "珊瑚",
        name_en: "Coral",
        accent: "#f28f82",
        accent_fill: "#a83e32",
    },
    AccentPreset {
        name_zh: "藤紫",
        name_en: "Lavender",
        accent: "#bfa3f7",
        accent_fill: "#5b4199",
    },
    AccentPreset {
        name_zh: "金珀",
        name_en: "Gold",
        accent: "#e3b764",
        accent_fill: "#7d5514",
    },
    AccentPreset {
        name_zh: "碧蓝",
        name_en: "Cyan",
        accent: "#6ecbd6",
        accent_fill: "#1d6973",
    },
    AccentPreset {
        name_zh: "桃绯",
        name_en: "Rose",
        accent: "#ee91b5",
        accent_fill: "#9c3b64",
    },
    AccentPreset {
        name_zh: "月银",
        name_en: "Silver",
        accent: "#b7c4d6",
        accent_fill: "#4b5a6e",
    },
];

#[derive(Clone, Copy)]
struct HeadingPreset {
    name_zh: &'static str,
    name_en: &'static str,
    weight: u16,
    h1_scale: f32,
    h2_scale: f32,
    h1_rule: &'static str,
    h2_rule: &'static str,
    h1_align: &'static str,
    accent_title: bool,
    accent_rule: bool,
}

const HEADING_PRESETS: [HeadingPreset; 7] = [
    HeadingPreset {
        name_zh: "刊物白描",
        name_en: "Editorial",
        weight: 600,
        h1_scale: 1.9,
        h2_scale: 1.45,
        h1_rule: "none",
        h2_rule: "none",
        h1_align: "left",
        accent_title: false,
        accent_rule: false,
    },
    HeadingPreset {
        name_zh: "经典底线",
        name_en: "Classic",
        weight: 700,
        h1_scale: 2.0,
        h2_scale: 1.5,
        h1_rule: "below",
        h2_rule: "below",
        h1_align: "left",
        accent_title: false,
        accent_rule: false,
    },
    HeadingPreset {
        name_zh: "居中题头",
        name_en: "Centered",
        weight: 600,
        h1_scale: 1.95,
        h2_scale: 1.42,
        h1_rule: "left_bar",
        h2_rule: "none",
        h1_align: "center",
        accent_title: false,
        accent_rule: true,
    },
    HeadingPreset {
        name_zh: "左侧色条",
        name_en: "Ribbon",
        weight: 600,
        h1_scale: 1.85,
        h2_scale: 1.42,
        h1_rule: "left_bar",
        h2_rule: "left_bar",
        h1_align: "left",
        accent_title: false,
        accent_rule: true,
    },
    HeadingPreset {
        name_zh: "学术双线",
        name_en: "Academic",
        weight: 700,
        h1_scale: 1.9,
        h2_scale: 1.45,
        h1_rule: "double",
        h2_rule: "below",
        h1_align: "left",
        accent_title: false,
        accent_rule: false,
    },
    HeadingPreset {
        name_zh: "点睛强调",
        name_en: "Accent",
        weight: 600,
        h1_scale: 1.85,
        h2_scale: 1.45,
        h1_rule: "none",
        h2_rule: "below",
        h1_align: "left",
        accent_title: true,
        accent_rule: true,
    },
    HeadingPreset {
        name_zh: "紧凑技术",
        name_en: "Tech",
        weight: 600,
        h1_scale: 1.72,
        h2_scale: 1.35,
        h1_rule: "below",
        h2_rule: "none",
        h1_align: "left",
        accent_title: false,
        accent_rule: false,
    },
];

#[derive(Clone, Copy)]
struct BlockPreset {
    name_zh: &'static str,
    name_en: &'static str,
    quote_style: &'static str,
    quote_bar_width: f32,
    quote_radius: f32,
    quote_accent: bool,
    code_style: &'static str,
    code_radius: f32,
    inline_code_scale: f32,
    inline_code_radius: f32,
    inline_code_border: bool,
    table_style: &'static str,
    table_radius: f32,
    list_bullet: &'static str,
    list_accent: bool,
}

const BLOCK_PRESETS: [BlockPreset; 8] = [
    BlockPreset {
        name_zh: "GitHub 质感",
        name_en: "GitHub",
        quote_style: "bar",
        quote_bar_width: 4.0,
        quote_radius: 2.0,
        quote_accent: false,
        code_style: "outline",
        code_radius: 6.0,
        inline_code_scale: 0.88,
        inline_code_radius: 4.0,
        inline_code_border: true,
        table_style: "grid_striped",
        table_radius: 4.0,
        list_bullet: "disc",
        list_accent: false,
    },
    BlockPreset {
        name_zh: "书卷清雅",
        name_en: "Bookish",
        quote_style: "bar",
        quote_bar_width: 2.0,
        quote_radius: 2.0,
        quote_accent: true,
        code_style: "flat",
        code_radius: 4.0,
        inline_code_scale: 0.85,
        inline_code_radius: 3.0,
        inline_code_border: false,
        table_style: "horizontal",
        table_radius: 2.0,
        list_bullet: "dash",
        list_accent: true,
    },
    BlockPreset {
        name_zh: "柔润卡片",
        name_en: "Soft",
        quote_style: "tinted",
        quote_bar_width: 3.0,
        quote_radius: 8.0,
        quote_accent: true,
        code_style: "flat",
        code_radius: 10.0,
        inline_code_scale: 0.86,
        inline_code_radius: 5.0,
        inline_code_border: false,
        table_style: "striped",
        table_radius: 8.0,
        list_bullet: "disc",
        list_accent: true,
    },
    BlockPreset {
        name_zh: "极简留白",
        name_en: "Minimal",
        quote_style: "plain",
        quote_bar_width: 2.0,
        quote_radius: 0.0,
        quote_accent: false,
        code_style: "outline",
        code_radius: 3.0,
        inline_code_scale: 0.86,
        inline_code_radius: 2.0,
        inline_code_border: false,
        table_style: "horizontal",
        table_radius: 0.0,
        list_bullet: "dash",
        list_accent: false,
    },
    BlockPreset {
        name_zh: "工整网格",
        name_en: "Grid",
        quote_style: "tinted",
        quote_bar_width: 2.5,
        quote_radius: 4.0,
        quote_accent: false,
        code_style: "outline",
        code_radius: 4.0,
        inline_code_scale: 0.85,
        inline_code_radius: 3.0,
        inline_code_border: true,
        table_style: "grid",
        table_radius: 4.0,
        list_bullet: "square",
        list_accent: true,
    },
    BlockPreset {
        name_zh: "期刊版式",
        name_en: "Journal",
        quote_style: "bar",
        quote_bar_width: 3.0,
        quote_radius: 4.0,
        quote_accent: true,
        code_style: "flat",
        code_radius: 6.0,
        inline_code_scale: 0.88,
        inline_code_radius: 4.0,
        inline_code_border: false,
        table_style: "grid_striped",
        table_radius: 6.0,
        list_bullet: "disc",
        list_accent: false,
    },
    BlockPreset {
        name_zh: "现代方格",
        name_en: "Modern",
        quote_style: "tinted",
        quote_bar_width: 3.0,
        quote_radius: 6.0,
        quote_accent: true,
        code_style: "flat",
        code_radius: 8.0,
        inline_code_scale: 0.86,
        inline_code_radius: 4.0,
        inline_code_border: false,
        table_style: "grid_striped",
        table_radius: 8.0,
        list_bullet: "square",
        list_accent: true,
    },
    BlockPreset {
        name_zh: "锐利工程",
        name_en: "Sharp",
        quote_style: "bar",
        quote_bar_width: 3.0,
        quote_radius: 2.0,
        quote_accent: true,
        code_style: "outline",
        code_radius: 2.0,
        inline_code_scale: 0.87,
        inline_code_radius: 2.0,
        inline_code_border: true,
        table_style: "grid",
        table_radius: 2.0,
        list_bullet: "square",
        list_accent: false,
    },
];

#[derive(Clone, Copy)]
struct RhythmPreset {
    name_zh: &'static str,
    name_en: &'static str,
    line_height: f32,
    paragraph_gap: f32,
    content_width: u16,
    letter_spacing: f32,
    link_underline: &'static str,
    prefer_em_font: bool,
}

const RHYTHM_PRESETS: [RhythmPreset; 6] = [
    RhythmPreset {
        name_zh: "舒朗长文",
        name_en: "Airy",
        line_height: 1.625,
        paragraph_gap: 1.25,
        content_width: 640,
        letter_spacing: 0.025,
        link_underline: "hover",
        prefer_em_font: true,
    },
    RhythmPreset {
        name_zh: "均衡日常",
        name_en: "Balanced",
        line_height: 1.5,
        paragraph_gap: 1.0,
        content_width: 768,
        letter_spacing: 0.0,
        link_underline: "hover",
        prefer_em_font: false,
    },
    RhythmPreset {
        name_zh: "宽幅工作",
        name_en: "Wide",
        line_height: 1.5,
        paragraph_gap: 1.0,
        content_width: 1024,
        letter_spacing: 0.0,
        link_underline: "always",
        prefer_em_font: false,
    },
    RhythmPreset {
        name_zh: "紧凑速记",
        name_en: "Compact",
        line_height: 1.375,
        paragraph_gap: 0.75,
        content_width: 768,
        letter_spacing: 0.0,
        link_underline: "hover",
        prefer_em_font: false,
    },
    RhythmPreset {
        name_zh: "文雅书稿",
        name_en: "Literary",
        line_height: 1.625,
        paragraph_gap: 1.25,
        content_width: 640,
        letter_spacing: 0.025,
        link_underline: "none",
        prefer_em_font: true,
    },
    RhythmPreset {
        name_zh: "明晰文档",
        name_en: "Crisp",
        line_height: 1.5,
        paragraph_gap: 0.75,
        content_width: 1024,
        letter_spacing: 0.0,
        link_underline: "always",
        prefer_em_font: false,
    },
];

fn normalize_font_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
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

fn pick_installed(candidates: &[&str], installed: &[&str]) -> Vec<String> {
    let available: HashSet<String> = installed.iter().map(|s| normalize_font_key(s)).collect();
    let mut out = Vec::new();
    for &candidate in candidates {
        let key = normalize_font_key(candidate);
        if let Some(exact) = installed
            .iter()
            .find(|f| normalize_font_key(f) == key && crate::manifest::is_safe_font_family(f))
        {
            if !out.iter().any(|existing: &String| existing == exact) {
                out.push((*exact).to_owned());
            }
        } else if available.contains(&key)
            && !out.iter().any(|existing: &String| existing == candidate)
        {
            out.push(candidate.to_owned());
        }
    }
    out
}

/// 根据本机已安装字体构建去重后的高质感字体组合池。
pub fn font_pool(installed_fonts: &[&str]) -> Vec<FontPairing> {
    if installed_fonts.is_empty() {
        return vec![FontPairing {
            label_zh: "系统默认".to_owned(),
            label_en: "System".to_owned(),
            body_latin: None,
            body_cjk: None,
            heading_latin: None,
            heading_cjk: None,
            mono_latin: None,
            emphasis: None,
            has_kai_emphasis: false,
        }];
    }

    let latin_sans = pick_installed(
        &[
            "Inter",
            "Helvetica Neue",
            "Avenir Next",
            "Segoe UI",
            "IBM Plex Sans",
            "Optima",
            "Gill Sans",
            "Noto Sans",
            "SF Pro Text",
        ],
        installed_fonts,
    );
    let latin_serif = pick_installed(
        &[
            "Georgia",
            "New York",
            "Palatino",
            "Iowan Old Style",
            "Charter",
            "Baskerville",
            "Cambria",
            "Times New Roman",
            "Noto Serif",
        ],
        installed_fonts,
    );
    let cjk_hei = pick_installed(
        &[
            "PingFang SC",
            "Hiragino Sans GB",
            "Microsoft YaHei",
            "Noto Sans CJK SC",
            "Source Han Sans SC",
            "WenQuanYi Micro Hei",
        ],
        installed_fonts,
    );
    let cjk_song = pick_installed(
        &[
            "Songti SC",
            "STSong",
            "SimSun",
            "Noto Serif CJK SC",
            "Source Han Serif SC",
            "FangSong",
        ],
        installed_fonts,
    );
    let cjk_kai = pick_installed(
        &["LXGW WenKai", "Kaiti SC", "STKaiti", "KaiTi"],
        installed_fonts,
    );
    let mono_fonts = pick_installed(
        &[
            "JetBrains Mono",
            "SF Mono",
            "Menlo",
            "Fira Code",
            "Cascadia Code",
            "Consolas",
            "Monaco",
            "DejaVu Sans Mono",
        ],
        installed_fonts,
    );

    let default_mono = mono_fonts.first().cloned();
    let default_kai = cjk_kai.first().cloned();
    let mut pool = Vec::new();
    fn push_unique(pool: &mut Vec<FontPairing>, pairing: FontPairing) {
        if !pool.contains(&pairing) {
            pool.push(pairing);
        }
    }

    // 现代无衬线中西混排：西文无衬线 × 中文黑体
    for (idx, latin) in latin_sans.iter().take(4).enumerate() {
        for cjk in cjk_hei.iter().take(2) {
            let mono = mono_fonts
                .get(idx % mono_fonts.len().max(1))
                .cloned()
                .or_else(|| default_mono.clone());
            push_unique(
                &mut pool,
                FontPairing {
                    label_zh: format!("{latin} · {cjk}"),
                    label_en: format!("{latin} / {cjk}"),
                    body_latin: Some(latin.clone()),
                    body_cjk: Some(cjk.clone()),
                    heading_latin: Some(latin.clone()),
                    heading_cjk: Some(cjk.clone()),
                    mono_latin: mono,
                    emphasis: default_kai.clone(),
                    has_kai_emphasis: default_kai.is_some(),
                },
            );
        }
    }

    // 刊物衬线混排：西文衬线 × 中文宋体 + 楷体强调
    for (idx, latin) in latin_serif.iter().take(4).enumerate() {
        for cjk in cjk_song.iter().take(2) {
            let mono = mono_fonts
                .get((idx + 1) % mono_fonts.len().max(1))
                .cloned()
                .or_else(|| default_mono.clone());
            push_unique(
                &mut pool,
                FontPairing {
                    label_zh: format!("{latin} · {cjk}"),
                    label_en: format!("{latin} / {cjk}"),
                    body_latin: Some(latin.clone()),
                    body_cjk: Some(cjk.clone()),
                    heading_latin: Some(latin.clone()),
                    heading_cjk: Some(cjk.clone()),
                    mono_latin: mono,
                    emphasis: default_kai.clone(),
                    has_kai_emphasis: default_kai.is_some(),
                },
            );
        }
    }

    // 标题衬线 × 正文无衬线碰撞搭配
    if let (Some(h_lat), Some(b_lat), Some(b_cjk)) =
        (latin_serif.first(), latin_sans.first(), cjk_hei.first())
    {
        let h_cjk = cjk_song.first().cloned().or_else(|| Some(b_cjk.clone()));
        push_unique(
            &mut pool,
            FontPairing {
                label_zh: format!("{h_lat} / {b_lat}"),
                label_en: format!("{h_lat} + {b_lat}"),
                body_latin: Some(b_lat.clone()),
                body_cjk: Some(b_cjk.clone()),
                heading_latin: Some(h_lat.clone()),
                heading_cjk: h_cjk,
                mono_latin: default_mono.clone(),
                emphasis: default_kai.clone(),
                has_kai_emphasis: default_kai.is_some(),
            },
        );
    }

    // 楷体长文（安装有霞鹜文楷或楷体时提供独立组合）
    for kai in cjk_kai.iter().take(2) {
        let body_lat = latin_serif.first().or_else(|| latin_sans.first()).cloned();
        let head_lat = latin_sans.first().or_else(|| latin_serif.first()).cloned();
        let head_cjk = cjk_hei.first().cloned().or_else(|| Some(kai.clone()));
        push_unique(
            &mut pool,
            FontPairing {
                label_zh: format!("{} · {kai}", body_lat.as_deref().unwrap_or("默认")),
                label_en: format!("{} / {kai}", body_lat.as_deref().unwrap_or("System")),
                body_latin: body_lat,
                body_cjk: Some(kai.clone()),
                heading_latin: head_lat,
                heading_cjk: head_cjk,
                mono_latin: default_mono.clone(),
                emphasis: Some(kai.clone()),
                has_kai_emphasis: true,
            },
        );
    }

    if pool.is_empty() {
        // 西文单语环境兜底
        for latin in latin_sans.iter().chain(latin_serif.iter()).take(4) {
            push_unique(
                &mut pool,
                FontPairing {
                    label_zh: latin.clone(),
                    label_en: latin.clone(),
                    body_latin: Some(latin.clone()),
                    body_cjk: cjk_hei.first().or(cjk_song.first()).cloned(),
                    heading_latin: Some(latin.clone()),
                    heading_cjk: cjk_hei.first().or(cjk_song.first()).cloned(),
                    mono_latin: default_mono.clone(),
                    emphasis: default_kai.clone(),
                    has_kai_emphasis: default_kai.is_some(),
                },
            );
        }
    }

    if pool.is_empty() {
        push_unique(
            &mut pool,
            FontPairing {
                label_zh: "系统默认".to_owned(),
                label_en: "System".to_owned(),
                body_latin: None,
                body_cjk: None,
                heading_latin: None,
                heading_cjk: None,
                mono_latin: default_mono,
                emphasis: default_kai.clone(),
                has_kai_emphasis: default_kai.is_some(),
            },
        );
    }

    pool
}

struct SplitMix(u64);

impl SplitMix {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn pick(&mut self, len: usize, avoid: Option<usize>) -> usize {
        if len <= 1 {
            return 0;
        }
        let raw = (self.next_u64() as usize) % len;
        match avoid {
            Some(prev) if raw == prev => (raw + 1 + ((self.next_u64() as usize) % (len - 1))) % len,
            _ => raw,
        }
    }
}

/// 按给定种子、明暗极性与锁定状态生成一套新的主题配方。
pub fn randomize(
    seed: u64,
    dark: bool,
    locks: &ThemeLocks,
    previous: Option<&ThemeRecipe>,
    installed_fonts: &[&str],
) -> ThemeRecipe {
    let mut rng = SplitMix(seed ^ if dark { 0xD4B0_55AA } else { 0x1A7B_3311 });
    let fonts_pool = font_pool(installed_fonts);
    let surface_len = if dark {
        DARK_SURFACES.len()
    } else {
        LIGHT_SURFACES.len()
    };
    let accent_len = if dark {
        DARK_ACCENTS.len()
    } else {
        LIGHT_ACCENTS.len()
    };

    let (surface, accent) = match previous {
        Some(prev) if locks.color && prev.dark == dark => {
            (prev.surface % surface_len, prev.accent % accent_len)
        }
        Some(prev) if prev.dark == dark => {
            let prev_pair = prev.surface * accent_len + prev.accent;
            let total = surface_len * accent_len;
            let chosen = rng.pick(total, Some(prev_pair));
            (chosen / accent_len, chosen % accent_len)
        }
        _ => (rng.pick(surface_len, None), rng.pick(accent_len, None)),
    };

    let fonts = match previous {
        Some(prev) if locks.fonts => prev.fonts.clone(),
        Some(prev) => {
            let prev_idx = fonts_pool.iter().position(|f| f == &prev.fonts);
            fonts_pool[rng.pick(fonts_pool.len(), prev_idx)].clone()
        }
        None => fonts_pool[rng.pick(fonts_pool.len(), None)].clone(),
    };

    let heading = match previous {
        Some(prev) if locks.headings => prev.heading % HEADING_PRESETS.len(),
        Some(prev) => rng.pick(HEADING_PRESETS.len(), Some(prev.heading)),
        None => rng.pick(HEADING_PRESETS.len(), None),
    };

    let blocks = match previous {
        Some(prev) if locks.blocks => prev.blocks % BLOCK_PRESETS.len(),
        Some(prev) => rng.pick(BLOCK_PRESETS.len(), Some(prev.blocks)),
        None => rng.pick(BLOCK_PRESETS.len(), None),
    };

    let rhythm = match previous {
        Some(prev) if locks.rhythm => prev.rhythm % RHYTHM_PRESETS.len(),
        Some(prev) => rng.pick(RHYTHM_PRESETS.len(), Some(prev.rhythm)),
        None => rng.pick(RHYTHM_PRESETS.len(), None),
    };

    ThemeRecipe {
        dark,
        surface,
        accent,
        fonts,
        heading,
        blocks,
        rhythm,
        seed,
    }
}

fn parse_hex(hex: &str) -> Rgba {
    let raw = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    Rgba::hex(raw)
}

impl ThemeRecipe {
    fn surface(&self) -> &SurfacePreset {
        if self.dark {
            &DARK_SURFACES[self.surface % DARK_SURFACES.len()]
        } else {
            &LIGHT_SURFACES[self.surface % LIGHT_SURFACES.len()]
        }
    }

    fn accent(&self) -> &AccentPreset {
        if self.dark {
            &DARK_ACCENTS[self.accent % DARK_ACCENTS.len()]
        } else {
            &LIGHT_ACCENTS[self.accent % LIGHT_ACCENTS.len()]
        }
    }

    fn heading_preset(&self) -> &HeadingPreset {
        &HEADING_PRESETS[self.heading % HEADING_PRESETS.len()]
    }

    fn block_preset(&self) -> &BlockPreset {
        &BLOCK_PRESETS[self.blocks % BLOCK_PRESETS.len()]
    }

    fn rhythm_preset(&self) -> &RhythmPreset {
        &RHYTHM_PRESETS[self.rhythm % RHYTHM_PRESETS.len()]
    }

    /// 返回当前配方的本地化维度标签与代表色块。
    pub fn summary(&self, zh: bool) -> ThemeRecipeSummary {
        let s = self.surface();
        let a = self.accent();
        let h = self.heading_preset();
        let b = self.block_preset();
        let r = self.rhythm_preset();
        let title = if zh {
            format!("{} · {}", s.name_zh, a.name_zh)
        } else {
            format!("{} {}", s.name_en, a.name_en)
        };
        let color_label = if zh {
            format!("{} · {}", s.name_zh, a.name_zh)
        } else {
            format!("{} / {}", s.name_en, a.name_en)
        };
        let fonts_label = if zh {
            self.fonts.label_zh.clone()
        } else {
            self.fonts.label_en.clone()
        };
        let heading_label = if zh { h.name_zh } else { h.name_en }.to_owned();
        let block_label = if zh { b.name_zh } else { b.name_en }.to_owned();
        let rhythm_label = if zh { r.name_zh } else { r.name_en }.to_owned();
        ThemeRecipeSummary {
            title,
            dimensions: [
                color_label,
                fonts_label,
                heading_label,
                block_label,
                rhythm_label,
            ],
            surface: parse_hex(s.card),
            accent: parse_hex(a.accent),
        }
    }

    /// 将配方渲染为严格符合 theme-v1 规范的 `theme.toml` 文本。
    pub fn to_toml(&self, id: &str, name: &str) -> String {
        let s = self.surface();
        let a = self.accent();
        let h = self.heading_preset();
        let b = self.block_preset();
        let r = self.rhythm_preset();
        let scheme = if self.dark { "dark" } else { "light" };
        let mark_color = s.text;
        let em_style = if r.prefer_em_font && self.fonts.has_kai_emphasis {
            "font"
        } else {
            "italic"
        };

        let mut out = String::new();
        let _ = writeln!(out, "schema_version = 1");
        let _ = writeln!(out, "id = {}", toml_string(id));
        let _ = writeln!(out, "name = {}", toml_string(name));
        let _ = writeln!(out, "version = \"0.1.0\"");
        let _ = writeln!(
            out,
            "description = \"Generated in Plinth Theme Mixer (seed {:08x}).\"",
            self.seed & 0xFFFF_FFFF
        );
        let _ = writeln!(out, "color_scheme = {scheme:?}\n");

        let _ = writeln!(out, "[palette]");
        let _ = writeln!(out, "frame = {:?}", s.frame);
        let _ = writeln!(out, "card = {:?}", s.card);
        let _ = writeln!(out, "popup = {:?}", s.popup);
        let _ = writeln!(out, "text = {:?}", s.text);
        let _ = writeln!(out, "text_muted = {:?}", s.text_muted);
        let _ = writeln!(out, "accent = {:?}", a.accent);
        let _ = writeln!(out, "accent_fill = {:?}\n", a.accent_fill);

        let _ = writeln!(out, "[chrome]");
        let _ = writeln!(out, "sidebar_bg = {:?}\n", s.frame);

        let _ = writeln!(out, "[typography]");
        if let Some(f) = &self.fonts.body_latin {
            let _ = writeln!(out, "body_latin_font = {}", toml_string(f));
        }
        if let Some(f) = &self.fonts.body_cjk {
            let _ = writeln!(out, "body_cjk_font = {}", toml_string(f));
        }
        if let Some(f) = &self.fonts.heading_latin {
            let _ = writeln!(out, "heading_latin_font = {}", toml_string(f));
        }
        if let Some(f) = &self.fonts.heading_cjk {
            let _ = writeln!(out, "heading_cjk_font = {}", toml_string(f));
        }
        if let Some(f) = &self.fonts.mono_latin {
            let _ = writeln!(out, "mono_latin_font = {}", toml_string(f));
        }
        if let Some(f) = &self.fonts.emphasis {
            let _ = writeln!(out, "emphasis_font = {}", toml_string(f));
        }
        let _ = writeln!(out, "font_size = 16");
        let _ = writeln!(out, "line_height = {:.3}", r.line_height);
        let _ = writeln!(out, "letter_spacing = {:.3}", r.letter_spacing);
        let _ = writeln!(out, "paragraph_gap = {:.2}", r.paragraph_gap);
        let _ = writeln!(out, "content_width = {}\n", r.content_width);

        let _ = writeln!(out, "[elements.headings]");
        let _ = writeln!(out, "weight = {}", h.weight);
        let _ = writeln!(out, "line_height = 1.3");
        if h.accent_rule {
            let _ = writeln!(out, "color = \"$text\"");
        }
        let _ = writeln!(out);

        let _ = writeln!(out, "[elements.h1]");
        let _ = writeln!(out, "scale = {:.2}", h.h1_scale);
        let _ = writeln!(out, "rule = {:?}", h.h1_rule);
        let _ = writeln!(out, "align = {:?}", h.h1_align);
        if h.accent_title {
            let _ = writeln!(out, "color = \"$accent\"");
        }
        if h.accent_rule {
            let _ = writeln!(out, "rule_color = \"$accent\"");
        }
        let _ = writeln!(out);

        let _ = writeln!(out, "[elements.h2]");
        let _ = writeln!(out, "scale = {:.2}", h.h2_scale);
        let _ = writeln!(out, "rule = {:?}", h.h2_rule);
        if h.accent_title {
            let _ = writeln!(out, "color = \"$accent\"");
        }
        if h.accent_rule {
            let _ = writeln!(out, "rule_color = \"$accent\"");
        }
        let _ = writeln!(out);

        let _ = writeln!(out, "[elements.blockquote]");
        let _ = writeln!(out, "style = {:?}", b.quote_style);
        let _ = writeln!(out, "bar_width = {:.1}", b.quote_bar_width);
        let _ = writeln!(out, "radius = {:.1}", b.quote_radius);
        let _ = writeln!(
            out,
            "bar_color = {:?}",
            if b.quote_accent { "$accent" } else { "$border" }
        );
        let _ = writeln!(out, "color = \"$text_muted\"\n");

        let _ = writeln!(out, "[elements.inline_code]");
        let _ = writeln!(out, "scale = {:.2}", b.inline_code_scale);
        let _ = writeln!(out, "radius = {:.1}", b.inline_code_radius);
        if b.inline_code_border {
            let _ = writeln!(out, "border = \"$border\"");
        }
        let _ = writeln!(out);

        let _ = writeln!(out, "[elements.code_block]");
        let _ = writeln!(out, "style = {:?}", b.code_style);
        let _ = writeln!(out, "radius = {:.1}", b.code_radius);
        if b.code_style == "outline" {
            let _ = writeln!(out, "border = \"$border\"");
        }
        let _ = writeln!(out);

        let _ = writeln!(out, "[elements.table]");
        let _ = writeln!(out, "style = {:?}", b.table_style);
        let _ = writeln!(out, "radius = {:.1}", b.table_radius);
        let _ = writeln!(out, "header_bg = {:?}", s.table_head);
        let _ = writeln!(out, "stripe_bg = {:?}", s.table_stripe);
        let _ = writeln!(out);

        let _ = writeln!(out, "[elements.list]");
        let _ = writeln!(out, "bullet = {:?}", b.list_bullet);
        if b.list_accent {
            let _ = writeln!(out, "color = \"$accent\"");
        }
        let _ = writeln!(out);

        let _ = writeln!(out, "[elements.link]");
        let _ = writeln!(out, "underline = {:?}\n", r.link_underline);

        let _ = writeln!(out, "[elements.em]");
        let _ = writeln!(out, "style = {em_style:?}\n");

        let _ = writeln!(out, "[elements.mark]");
        let _ = writeln!(out, "bg = {:?}", s.mark_bg);
        let _ = writeln!(out, "color = {mark_color:?}");

        out
    }

    /// 构造内存中的可预览主题（经由同一份清单解析器，确保所见即所得）。
    ///
    /// # Panics
    ///
    /// 当内置预设生成的清单无法解析时 panic（由单元测试保证不会发生）。
    pub fn build_theme(&self) -> Theme {
        let name = self.summary(false).title;
        let source = self.to_toml("custom.preview", &name);
        let manifest = parse_manifest(&source).expect("generated theme TOML is valid");
        resolve_theme(manifest).expect("generated theme resolves cleanly")
    }
}

#[cfg(test)]
mod tests;

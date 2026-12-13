//! 基于多层规范约束与 OKLCH 色彩空间的和谐随机主题生成器。
//!
//! 将主题拆解为 8 个相互协调的维度（纸面、强调色、语法与提示、字体搭配、标题层级、块级质感、
//! 阅读节奏、界面骨骼），支持分层锁定、单层重摇以及基于全量本地字库的动态搭配，并严格保证
//! 所有生成结果通过 `theme-v1` 解析与 WCAG 对比度校验。

use std::collections::HashSet;

use crate::draft::{ThemeDraft, format_color, parse_color_literal};
use crate::{
    BLACK, CodeStyle, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, QuoteStyle, Rgba,
    TableStyle, Theme, WHITE, contrast, parse_manifest, readable, resolve_theme,
};

/// 传入随机生成器的本地已安装字体特征描述。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontCandidate<'a> {
    /// 可写入 `theme.toml` 的字族名称。
    pub name: &'a str,
    /// 可选本地化显示名。
    pub localized_name: Option<&'a str>,
    /// 是否包含中文常用汉字。
    pub cjk: bool,
    /// 是否为等宽字体。
    pub monospace: bool,
    /// 是否包含基本拉丁字形。
    pub latin: bool,
}

/// 可独立锁定与单层重摇的 8 个和谐主题维度。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThemeDimension {
    /// 基底纸面、窗框与主次正文对比度。
    Surface,
    /// 强调色、填充色与选区高亮。
    Accent,
    /// 9 色代码块语法高亮与 5 级 Alert 提示色。
    Syntax,
    /// 界面、正文、标题、等宽与强调字体搭配。
    Fonts,
    /// H1–H6 标题阶梯比例、字重、间距与装饰线。
    Headings,
    /// 引用、代码块、行内代码、表格、列表与分割线质感。
    Blocks,
    /// 字号、行高、段距、字距、栏宽与行内细节。
    Rhythm,
    /// 侧栏、顶栏、标签着色与光标界面骨骼。
    Chrome,
}

impl ThemeDimension {
    /// 全部 8 个和谐主题维度。
    pub const ALL: [Self; 8] = [
        Self::Surface,
        Self::Accent,
        Self::Syntax,
        Self::Fonts,
        Self::Headings,
        Self::Blocks,
        Self::Rhythm,
        Self::Chrome,
    ];

    /// 返回维度在界面上的本地化名称。
    pub const fn label(self, zh: bool) -> &'static str {
        match (self, zh) {
            (Self::Surface, true) => "纸面氛围",
            (Self::Surface, false) => "Surface",
            (Self::Accent, true) => "强调配色",
            (Self::Accent, false) => "Accent",
            (Self::Syntax, true) => "语法与提示",
            (Self::Syntax, false) => "Syntax",
            (Self::Fonts, true) => "字体搭配",
            (Self::Fonts, false) => "Fonts",
            (Self::Headings, true) => "标题层级",
            (Self::Headings, false) => "Headings",
            (Self::Blocks, true) => "块级质感",
            (Self::Blocks, false) => "Blocks",
            (Self::Rhythm, true) => "阅读节奏",
            (Self::Rhythm, false) => "Rhythm",
            (Self::Chrome, true) => "界面骨骼",
            (Self::Chrome, false) => "Chrome",
        }
    }
}

/// 各维度的锁定状态；锁定的维度在整套随机时保持不变。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThemeLocks {
    /// 锁定纸面氛围。
    pub surface: bool,
    /// 锁定强调配色。
    pub accent: bool,
    /// 锁定语法与提示色。
    pub syntax: bool,
    /// 锁定字体搭配。
    pub fonts: bool,
    /// 锁定标题层级。
    pub headings: bool,
    /// 锁定块级质感。
    pub blocks: bool,
    /// 锁定阅读节奏。
    pub rhythm: bool,
    /// 锁定界面骨骼。
    pub chrome: bool,
}

impl ThemeLocks {
    /// 返回指定维度当前是否已锁定。
    pub const fn is_locked(&self, dim: ThemeDimension) -> bool {
        match dim {
            ThemeDimension::Surface => self.surface,
            ThemeDimension::Accent => self.accent,
            ThemeDimension::Syntax => self.syntax,
            ThemeDimension::Fonts => self.fonts,
            ThemeDimension::Headings => self.headings,
            ThemeDimension::Blocks => self.blocks,
            ThemeDimension::Rhythm => self.rhythm,
            ThemeDimension::Chrome => self.chrome,
        }
    }

    /// 切换指定维度的锁定状态。
    pub const fn toggle(&mut self, dim: ThemeDimension) {
        match dim {
            ThemeDimension::Surface => self.surface = !self.surface,
            ThemeDimension::Accent => self.accent = !self.accent,
            ThemeDimension::Syntax => self.syntax = !self.syntax,
            ThemeDimension::Fonts => self.fonts = !self.fonts,
            ThemeDimension::Headings => self.headings = !self.headings,
            ThemeDimension::Blocks => self.blocks = !self.blocks,
            ThemeDimension::Rhythm => self.rhythm = !self.rhythm,
            ThemeDimension::Chrome => self.chrome = !self.chrome,
        }
    }

    /// 是否有任一维度被锁定。
    pub const fn any_locked(&self) -> bool {
        self.surface
            || self.accent
            || self.syntax
            || self.fonts
            || self.headings
            || self.blocks
            || self.rhythm
            || self.chrome
    }

    /// 解除全部锁定。
    pub const fn clear(&mut self) {
        *self = Self {
            surface: false,
            accent: false,
            syntax: false,
            fonts: false,
            headings: false,
            blocks: false,
            rhythm: false,
            chrome: false,
        };
    }
}

/// 字体备选搭配（拆开西文、中文、等宽与强调字族）。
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
    /// 强调字体（优先楷体或仿宋）。
    pub emphasis: Option<String>,
    /// 是否包含专用强调字体（供 `em.style = "font"` 使用）。
    pub has_kai_emphasis: bool,
}

/// 一套可复现、可导出的主题组合配方。
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeRecipe {
    /// 是否为深色模式。
    pub dark: bool,
    /// 生成本次配方的随机种子。
    pub seed: u64,
    /// 底层完整草稿。
    pub draft: ThemeDraft,
    /// 中文标题。
    title_zh: String,
    /// 英文标题。
    title_en: String,
    /// 8 维标签（中文）。
    dimensions_zh: [String; 8],
    /// 8 维标签（英文）。
    dimensions_en: [String; 8],
    /// 纸面预览色。
    surface: Rgba,
    /// 强调预览色。
    accent: Rgba,
}

/// 用于界面展示的本地化摘要与预览色块。
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeRecipeSummary {
    /// 组合标题。
    pub title: String,
    /// 五个核心维度的短标签。
    pub dimensions: [String; 5],
    /// 纸面预览色。
    pub surface: Rgba,
    /// 强调预览色。
    pub accent: Rgba,
}

#[derive(Clone, Copy)]
struct SurfaceFamily {
    name_zh: &'static str,
    name_en: &'static str,
    hue: f32,
    light_l: f32,
    light_c: f32,
    dark_l: f32,
    dark_c: f32,
}

const SURFACE_FAMILIES: [SurfaceFamily; 8] = [
    SurfaceFamily {
        name_zh: "素白",
        name_en: "Neutral",
        hue: 245.0,
        light_l: 0.985,
        light_c: 0.004,
        dark_l: 0.205,
        dark_c: 0.009,
    },
    SurfaceFamily {
        name_zh: "宣纸",
        name_en: "Paper",
        hue: 84.0,
        light_l: 0.968,
        light_c: 0.013,
        dark_l: 0.215,
        dark_c: 0.011,
    },
    SurfaceFamily {
        name_zh: "青岚",
        name_en: "Mist",
        hue: 235.0,
        light_l: 0.968,
        light_c: 0.012,
        dark_l: 0.205,
        dark_c: 0.018,
    },
    SurfaceFamily {
        name_zh: "竹影",
        name_en: "Sage",
        hue: 158.0,
        light_l: 0.972,
        light_c: 0.011,
        dark_l: 0.205,
        dark_c: 0.016,
    },
    SurfaceFamily {
        name_zh: "海盐",
        name_en: "Salt",
        hue: 210.0,
        light_l: 0.972,
        light_c: 0.011,
        dark_l: 0.20,
        dark_c: 0.02,
    },
    SurfaceFamily {
        name_zh: "樱云",
        name_en: "Petal",
        hue: 12.0,
        light_l: 0.972,
        light_c: 0.011,
        dark_l: 0.21,
        dark_c: 0.014,
    },
    SurfaceFamily {
        name_zh: "麦秋",
        name_en: "Oat",
        hue: 72.0,
        light_l: 0.964,
        light_c: 0.016,
        dark_l: 0.21,
        dark_c: 0.013,
    },
    SurfaceFamily {
        name_zh: "烟紫",
        name_en: "Dusk",
        hue: 292.0,
        light_l: 0.972,
        light_c: 0.01,
        dark_l: 0.21,
        dark_c: 0.02,
    },
];

#[derive(Clone, Copy)]
struct AccentFamily {
    name_zh: &'static str,
    name_en: &'static str,
    hue: f32,
    light_l: f32,
    light_c: f32,
    dark_l: f32,
    dark_c: f32,
}

const ACCENT_FAMILIES: [AccentFamily; 10] = [
    AccentFamily {
        name_zh: "钴蓝",
        name_en: "Cobalt",
        hue: 256.0,
        light_l: 0.45,
        light_c: 0.14,
        dark_l: 0.77,
        dark_c: 0.12,
    },
    AccentFamily {
        name_zh: "松绿",
        name_en: "Pine",
        hue: 162.0,
        light_l: 0.44,
        light_c: 0.095,
        dark_l: 0.78,
        dark_c: 0.11,
    },
    AccentFamily {
        name_zh: "朱砂",
        name_en: "Vermilion",
        hue: 27.0,
        light_l: 0.48,
        light_c: 0.15,
        dark_l: 0.76,
        dark_c: 0.13,
    },
    AccentFamily {
        name_zh: "紫檀",
        name_en: "Plum",
        hue: 298.0,
        light_l: 0.45,
        light_c: 0.14,
        dark_l: 0.77,
        dark_c: 0.13,
    },
    AccentFamily {
        name_zh: "靛青",
        name_en: "Indigo",
        hue: 268.0,
        light_l: 0.44,
        light_c: 0.16,
        dark_l: 0.76,
        dark_c: 0.13,
    },
    AccentFamily {
        name_zh: "琥珀",
        name_en: "Amber",
        hue: 58.0,
        light_l: 0.49,
        light_c: 0.125,
        dark_l: 0.79,
        dark_c: 0.11,
    },
    AccentFamily {
        name_zh: "青瓷",
        name_en: "Teal",
        hue: 196.0,
        light_l: 0.45,
        light_c: 0.095,
        dark_l: 0.79,
        dark_c: 0.10,
    },
    AccentFamily {
        name_zh: "桃绯",
        name_en: "Rose",
        hue: 350.0,
        light_l: 0.48,
        light_c: 0.13,
        dark_l: 0.77,
        dark_c: 0.12,
    },
    AccentFamily {
        name_zh: "黛墨",
        name_en: "Slate",
        hue: 245.0,
        light_l: 0.42,
        light_c: 0.045,
        dark_l: 0.80,
        dark_c: 0.04,
    },
    AccentFamily {
        name_zh: "苍苔",
        name_en: "Moss",
        hue: 132.0,
        light_l: 0.45,
        light_c: 0.105,
        dark_l: 0.78,
        dark_c: 0.11,
    },
];

struct SplitMix(u64);

impl SplitMix {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u64 << 24) as f32)
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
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

    fn choose<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        &slice[self.pick(slice.len(), None)]
    }
}

/// 将 OKLCH 颜色映射到 sRGB 色域内，保持目标色相并按需微调彩度以避免溢出。
fn oklch(l: f32, c: f32, h_deg: f32) -> Rgba {
    let l = l.clamp(0.0, 1.0);
    let h_rad = h_deg.to_radians();
    let (sin_h, cos_h) = (h_rad.sin(), h_rad.cos());

    let to_linear = |chroma: f32| -> (f32, f32, f32) {
        let a = chroma * cos_h;
        let b = chroma * sin_h;
        let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
        let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
        let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
        let l3 = l_ * l_ * l_;
        let m3 = m_ * m_ * m_;
        let s3 = s_ * s_ * s_;
        (
            4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3,
            -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3,
            -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3,
        )
    };

    let in_gamut = |(r, g, b): (f32, f32, f32)| {
        (0.0..=1.0).contains(&r) && (0.0..=1.0).contains(&g) && (0.0..=1.0).contains(&b)
    };

    let mut chosen = to_linear(c);
    if !in_gamut(chosen) {
        let (mut lo, mut hi) = (0.0f32, c);
        for _ in 0..14 {
            let mid = (lo + hi) * 0.5;
            let rgb = to_linear(mid);
            if in_gamut(rgb) {
                lo = mid;
                chosen = rgb;
            } else {
                hi = mid;
            }
        }
    }

    let gamma = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    Rgba {
        r: gamma(chosen.0),
        g: gamma(chosen.1),
        b: gamma(chosen.2),
        a: 1.0,
    }
}

fn normalize_font_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn pick_installed(candidates: &[&str], installed: &[FontCandidate<'_>]) -> Vec<String> {
    let available: HashSet<String> = installed
        .iter()
        .map(|f| normalize_font_key(f.name))
        .collect();
    let mut out = Vec::new();
    for &candidate in candidates {
        let key = normalize_font_key(candidate);
        if let Some(exact) = installed.iter().find(|f| {
            normalize_font_key(f.name) == key && crate::manifest::is_safe_font_family(f.name)
        }) {
            if !out.iter().any(|existing: &String| existing == exact.name) {
                out.push(exact.name.to_owned());
            }
        } else if available.contains(&key)
            && crate::manifest::is_safe_font_family(candidate)
            && !out.iter().any(|existing: &String| existing == candidate)
        {
            out.push(candidate.to_owned());
        }
    }
    out
}

/// 从纯字体名切片构造兼容 [`FontCandidate`] 列表。
fn candidates_from_names<'a>(names: &[&'a str]) -> Vec<FontCandidate<'a>> {
    names
        .iter()
        .map(|&name| {
            let lower = name.to_ascii_lowercase();
            let monospace = lower.contains("mono")
                || lower.contains("code")
                || lower.contains("menlo")
                || lower.contains("consolas")
                || lower.contains("courier")
                || lower.contains("monaco");
            let cjk = lower.contains("pingfang")
                || lower.contains("hiragino")
                || lower.contains("yahei")
                || lower.contains("han")
                || lower.contains("noto")
                || lower.contains("song")
                || lower.contains("kai")
                || lower.contains("hei")
                || lower.contains("wenkai")
                || lower.contains("simsun")
                || lower.contains("fangsong");
            FontCandidate {
                name,
                localized_name: None,
                cjk,
                monospace,
                latin: true,
            }
        })
        .collect()
}

/// 根据本机全量已安装字体构建去重后的高质感字体组合池。
pub fn font_pool(installed_fonts: &[&str]) -> Vec<FontPairing> {
    let candidates = candidates_from_names(installed_fonts);
    font_pool_from_candidates(&candidates)
}

/// 基于带字符集与等宽特征的完整字库候选构建去重后的字体搭配池（优先收录精选组合，同时纳入用户自行安装字库）。
pub fn font_pool_from_candidates(installed: &[FontCandidate<'_>]) -> Vec<FontPairing> {
    if installed.is_empty() {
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

    let safe_installed: Vec<FontCandidate<'_>> = installed
        .iter()
        .copied()
        .filter(|f| crate::manifest::is_safe_font_family(f.name))
        .collect();

    let mut latin_sans = pick_installed(
        &[
            "Inter",
            "SF Pro",
            "SF Pro Text",
            "Helvetica Neue",
            "Avenir Next",
            "Segoe UI",
            "IBM Plex Sans",
            "Optima",
            "Gill Sans",
            "Noto Sans",
        ],
        &safe_installed,
    );
    let latin_serif = pick_installed(
        &[
            "New York",
            "Georgia",
            "Iowan Old Style",
            "Palatino",
            "Charter",
            "Baskerville",
            "Athelas",
            "Cambria",
            "Times New Roman",
            "Noto Serif",
        ],
        &safe_installed,
    );
    let mut cjk_hei = pick_installed(
        &[
            "PingFang SC",
            "Hiragino Sans GB",
            "Source Han Sans SC",
            "Noto Sans SC",
            "Noto Sans CJK SC",
            "ChillDuanSans",
            "Microsoft YaHei",
            "WenQuanYi Micro Hei",
        ],
        &safe_installed,
    );
    let mut cjk_song = pick_installed(
        &[
            "Songti SC",
            "Source Han Serif CN",
            "Source Han Serif SC",
            "Noto Serif CJK SC",
            "Noto Serif SC",
            "STSong",
            "SimSun",
            "FangSong",
        ],
        &safe_installed,
    );
    let cjk_kai = pick_installed(
        &["LXGW WenKai", "Kaiti SC", "STKaiti", "KaiTi", "Xingkai SC"],
        &safe_installed,
    );
    let mut mono_fonts = pick_installed(
        &[
            "Maple Mono",
            "MonoLisa",
            "JetBrains Mono",
            "SF Mono",
            "Menlo",
            "Fira Code",
            "Cascadia Code",
            "Departure Mono",
            "Consolas",
            "Monaco",
            "DejaVu Sans Mono",
        ],
        &safe_installed,
    );

    // 补充纳入用户自行安装的任意等宽与中文/西文字体，避免窄白名单漏掉本地字体。
    for cand in &safe_installed {
        if cand.monospace && !mono_fonts.iter().any(|f| f == cand.name) && mono_fonts.len() < 12 {
            mono_fonts.push(cand.name.to_owned());
        }
        if cand.cjk && cand.latin && !cand.monospace {
            let lower = cand.name.to_ascii_lowercase();
            let looks_serif =
                lower.contains("song") || lower.contains("serif") || lower.contains("ming");
            let looks_kai = lower.contains("kai");
            if !looks_kai {
                if looks_serif {
                    if !cjk_song.iter().any(|f| f == cand.name) && cjk_song.len() < 10 {
                        cjk_song.push(cand.name.to_owned());
                    }
                } else if !cjk_hei.iter().any(|f| f == cand.name) && cjk_hei.len() < 10 {
                    cjk_hei.push(cand.name.to_owned());
                }
            }
        } else if cand.latin
            && !cand.cjk
            && !cand.monospace
            && !latin_sans.iter().any(|f| f == cand.name)
            && !latin_serif.iter().any(|f| f == cand.name)
            && latin_sans.len() < 12
        {
            latin_sans.push(cand.name.to_owned());
        }
    }

    let default_mono = mono_fonts.first().cloned();
    let default_kai = cjk_kai.first().cloned();
    let mut pool = Vec::new();
    fn push_unique(pool: &mut Vec<FontPairing>, pairing: FontPairing) {
        if !pool.contains(&pairing) {
            pool.push(pairing);
        }
    }

    // 1. 现代无衬线中西混排
    for (idx, latin) in latin_sans.iter().take(6).enumerate() {
        for cjk in cjk_hei.iter().take(4) {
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

    // 2. 刊物衬线混排
    for (idx, latin) in latin_serif.iter().take(6).enumerate() {
        for cjk in cjk_song.iter().take(4) {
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

    // 3. 标题衬线 × 正文无衬线碰撞搭配
    for (idx, h_lat) in latin_serif.iter().take(3).enumerate() {
        if let (Some(b_lat), Some(b_cjk)) = (
            latin_sans.get(idx % latin_sans.len().max(1)),
            cjk_hei.get(idx % cjk_hei.len().max(1)),
        ) {
            let h_cjk = cjk_song
                .get(idx % cjk_song.len().max(1))
                .cloned()
                .or_else(|| Some(b_cjk.clone()));
            let mono = mono_fonts
                .get(idx % mono_fonts.len().max(1))
                .cloned()
                .or_else(|| default_mono.clone());
            push_unique(
                &mut pool,
                FontPairing {
                    label_zh: format!("{h_lat} / {b_lat}"),
                    label_en: format!("{h_lat} + {b_lat}"),
                    body_latin: Some(b_lat.clone()),
                    body_cjk: Some(b_cjk.clone()),
                    heading_latin: Some(h_lat.clone()),
                    heading_cjk: h_cjk,
                    mono_latin: mono,
                    emphasis: default_kai.clone(),
                    has_kai_emphasis: default_kai.is_some(),
                },
            );
        }
    }

    // 4. 楷体长文
    for kai in cjk_kai.iter().take(3) {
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
        for latin in latin_sans.iter().chain(latin_serif.iter()).take(6) {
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

fn current_card_rgb(draft: &ThemeDraft) -> Rgba {
    parse_color_literal(&draft.card).unwrap_or_else(|| {
        if draft.dark {
            Rgba::hex(0x1B1F27)
        } else {
            Rgba::hex(0xFAF8F5)
        }
    })
}

fn current_accent_rgb(draft: &ThemeDraft) -> Rgba {
    parse_color_literal(&draft.accent).unwrap_or_else(|| {
        if draft.dark {
            Rgba::hex(0x78AEF2)
        } else {
            Rgba::hex(0x2557A7)
        }
    })
}

fn roll_surface_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    let family = rng.choose(&SURFACE_FAMILIES);
    let hue = (family.hue + rng.range(-10.0, 10.0)).rem_euclid(360.0);
    let (card_l, card_c, frame, card, popup, text, text_muted, text_dim) = if draft.dark {
        let cl = (family.dark_l + rng.range(-0.025, 0.025)).clamp(0.15, 0.24);
        let cc = (family.dark_c + rng.range(-0.004, 0.005)).clamp(0.003, 0.024);
        let card = oklch(cl, cc, hue);
        let frame = oklch((cl - 0.042).max(0.11), (cc * 0.9).clamp(0.002, 0.02), hue);
        let popup = oklch((cl + 0.042).min(0.29), (cc * 1.05).clamp(0.003, 0.026), hue);
        let raw_text = oklch(0.915, (cc * 0.55).clamp(0.002, 0.012), hue);
        let text = readable(readable(raw_text, card, 7.6), frame, 5.2);
        let raw_muted = oklch(0.72, (cc * 0.8).clamp(0.003, 0.018), hue);
        let text_muted = readable(raw_muted, card, 4.9);
        let text_dim = oklch(0.54, (cc * 0.7).clamp(0.002, 0.015), hue);
        (cl, cc, frame, card, popup, text, text_muted, text_dim)
    } else {
        let cl = (family.light_l + rng.range(-0.018, 0.01)).clamp(0.945, 0.99);
        let cc = (family.light_c + rng.range(-0.003, 0.004)).clamp(0.002, 0.02);
        let card = oklch(cl, cc, hue);
        let frame = oklch((cl - 0.048).max(0.89), (cc * 1.15).clamp(0.003, 0.024), hue);
        let popup = oklch((cl + 0.018).min(0.996), (cc * 0.7).clamp(0.001, 0.012), hue);
        let raw_text = oklch(0.25, (cc * 0.75).clamp(0.002, 0.014), hue);
        let text = readable(readable(raw_text, card, 8.0), frame, 5.5);
        let raw_muted = oklch(0.46, (cc * 0.9).clamp(0.003, 0.016), hue);
        let text_muted = readable(raw_muted, card, 4.9);
        let text_dim = oklch(0.66, (cc * 0.8).clamp(0.002, 0.014), hue);
        (cl, cc, frame, card, popup, text, text_muted, text_dim)
    };
    let _ = (card_l, card_c);

    draft.frame = format_color(frame);
    draft.card = format_color(card);
    draft.popup = Some(format_color(popup));
    draft.text = format_color(text);
    draft.text_muted = format_color(text_muted);
    draft.text_dim = Some(format_color(text_dim));

    // 表格与高亮浅底与纸面协调
    let head_bg = if draft.dark {
        WHITE.mix(card, 0.07)
    } else {
        BLACK.mix(card, 0.045)
    };
    let stripe_bg = if draft.dark {
        WHITE.mix(card, 0.03)
    } else {
        BLACK.mix(card, 0.02)
    };
    let mark_bg = if draft.dark {
        oklch(0.36, 0.07, 78.0)
    } else {
        oklch(0.93, 0.09, 92.0)
    };
    draft.table.header_bg = Some(format_color(head_bg));
    draft.table.stripe_bg = Some(format_color(stripe_bg));
    draft.mark.bg = Some(format_color(mark_bg));
    draft.mark.color = Some("$text".to_owned());

    // 若之前已固定了高亮或强调色，根据新纸面保证 contrast >= 4.5
    let old_accent = current_accent_rgb(draft);
    let safe_accent = readable(old_accent, card, 4.7);
    draft.accent = format_color(safe_accent);
    if let Some(sel) = parse_color_literal(draft.selection.as_deref().unwrap_or("")) {
        let adjusted = ensure_selection_contrast(sel, card, text);
        draft.selection = Some(format_color(adjusted));
    }

    (family.name_zh.to_owned(), family.name_en.to_owned())
}

fn ensure_selection_contrast(selection: Rgba, card: Rgba, text: Rgba) -> Rgba {
    for alpha in [0.24_f32, 0.20, 0.16, 0.12] {
        let cand = selection.alpha(alpha);
        if contrast(text, cand.over(card)) >= 3.5 {
            return cand;
        }
    }
    selection.alpha(0.14)
}

fn roll_accent_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    let card = current_card_rgb(draft);
    let text = parse_color_literal(&draft.text).unwrap_or(if draft.dark { WHITE } else { BLACK });
    let family = rng.choose(&ACCENT_FAMILIES);
    let hue = (family.hue + rng.range(-12.0, 12.0)).rem_euclid(360.0);
    let raw = if draft.dark {
        oklch(
            (family.dark_l + rng.range(-0.03, 0.03)).clamp(0.70, 0.84),
            (family.dark_c + rng.range(-0.015, 0.015)).clamp(0.04, 0.16),
            hue,
        )
    } else {
        oklch(
            (family.light_l + rng.range(-0.03, 0.03)).clamp(0.38, 0.54),
            (family.light_c + rng.range(-0.015, 0.015)).clamp(0.04, 0.17),
            hue,
        )
    };
    let accent = readable(raw, card, 4.7);
    let fill_base = if draft.dark {
        oklch(0.46, (family.dark_c * 0.95).clamp(0.04, 0.15), hue)
    } else {
        accent
    };
    let accent_fill = if contrast(fill_base, WHITE) >= 4.6 {
        fill_base
    } else {
        readable(fill_base, WHITE, 4.6)
    };
    let selection = ensure_selection_contrast(accent, card, text);
    draft.accent = format_color(accent);
    draft.accent_fill = Some(format_color(accent_fill));
    draft.selection = Some(format_color(selection));

    (family.name_zh.to_owned(), family.name_en.to_owned())
}

fn roll_syntax_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    let card = current_card_rgb(draft);
    let shift = rng.range(-18.0, 18.0);
    let (base_l, base_c, comment_l) = if draft.dark {
        (rng.range(0.76, 0.82), rng.range(0.10, 0.135), 0.62)
    } else {
        (rng.range(0.42, 0.48), rng.range(0.11, 0.145), 0.50)
    };

    let hues = [
        ("keyword", 26.0),
        ("builtin", 195.0),
        ("string", 142.0),
        ("number", 302.0),
        ("function", 248.0),
        ("decorator", 78.0),
        ("property", 342.0),
    ];
    draft.syntax.clear();
    draft.syntax.insert("text".to_owned(), "$text".to_owned());
    for (key, h) in hues {
        let color = readable(
            oklch(base_l, base_c, (h + shift).rem_euclid(360.0)),
            card,
            4.8,
        );
        draft.syntax.insert(key.to_owned(), format_color(color));
    }
    let comment = readable(
        oklch(comment_l, 0.02, (230.0 + shift).rem_euclid(360.0)),
        card,
        3.8,
    );
    draft
        .syntax
        .insert("comment".to_owned(), format_color(comment));

    // 5 级 Alert 语义色与错误/警告色
    let alert_hues = [250.0, 155.0, 295.0, 68.0, 22.0];
    for (i, h) in alert_hues.iter().enumerate() {
        let color = readable(
            oklch(base_l, base_c, (h + shift * 0.4).rem_euclid(360.0)),
            card,
            4.6,
        );
        draft.alerts[i] = Some(format_color(color));
    }
    let err = readable(oklch(base_l, base_c + 0.02, 24.0), card, 4.6);
    let warn = readable(oklch(base_l, base_c, 68.0), card, 4.6);
    draft.error = Some(format_color(err));
    draft.warning = Some(format_color(warn));

    if shift < -6.0 {
        ("冷萃光谱".to_owned(), "Cool Prism".to_owned())
    } else if shift > 6.0 {
        ("暖阳光谱".to_owned(), "Warm Prism".to_owned())
    } else {
        ("均衡光谱".to_owned(), "Balanced Prism".to_owned())
    }
}

fn roll_fonts_layer(
    draft: &mut ThemeDraft,
    rng: &mut SplitMix,
    fonts: &[FontCandidate<'_>],
) -> (String, String) {
    let pool = font_pool_from_candidates(fonts);
    let pairing = rng.choose(&pool);
    draft.body_font = pairing.body_latin.iter().cloned().collect();
    draft.body_cjk_font = pairing.body_cjk.iter().cloned().collect();
    draft.heading_font = pairing.heading_latin.iter().cloned().collect();
    draft.heading_cjk_font = pairing.heading_cjk.iter().cloned().collect();
    draft.mono_font = pairing.mono_latin.iter().cloned().collect();
    draft.emphasis_font = pairing.emphasis.iter().cloned().collect();
    if let Some(em_font) = draft.em.em_font {
        draft.em.em_font = Some(em_font && pairing.has_kai_emphasis);
    }
    (pairing.label_zh.clone(), pairing.label_en.clone())
}

fn roll_headings_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    #[derive(Clone, Copy)]
    struct HeadingArchetype {
        name_zh: &'static str,
        name_en: &'static str,
        weight: u16,
        scales: [f32; 6],
        h1_rule: HeadingRule,
        h2_rule: HeadingRule,
        h1_align: HeadingAlign,
        accent_title: bool,
        accent_rule: bool,
        top_margin_base: f32,
    }
    const ARCHETYPES: [HeadingArchetype; 7] = [
        HeadingArchetype {
            name_zh: "刊物白描",
            name_en: "Editorial",
            weight: 600,
            scales: [1.9, 1.45, 1.22, 1.05, 0.94, 0.88],
            h1_rule: HeadingRule::None,
            h2_rule: HeadingRule::None,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: false,
            top_margin_base: 1.5,
        },
        HeadingArchetype {
            name_zh: "经典底线",
            name_en: "Classic",
            weight: 700,
            scales: [2.0, 1.5, 1.25, 1.06, 0.95, 0.88],
            h1_rule: HeadingRule::Below,
            h2_rule: HeadingRule::Below,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: false,
            top_margin_base: 1.45,
        },
        HeadingArchetype {
            name_zh: "居中题头",
            name_en: "Centered",
            weight: 600,
            scales: [1.95, 1.42, 1.2, 1.04, 0.94, 0.88],
            h1_rule: HeadingRule::LeftBar,
            h2_rule: HeadingRule::None,
            h1_align: HeadingAlign::Center,
            accent_title: false,
            accent_rule: true,
            top_margin_base: 1.55,
        },
        HeadingArchetype {
            name_zh: "左侧色条",
            name_en: "Ribbon",
            weight: 600,
            scales: [1.86, 1.42, 1.2, 1.04, 0.94, 0.88],
            h1_rule: HeadingRule::LeftBar,
            h2_rule: HeadingRule::LeftBar,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: true,
            top_margin_base: 1.4,
        },
        HeadingArchetype {
            name_zh: "学术双线",
            name_en: "Academic",
            weight: 700,
            scales: [1.92, 1.46, 1.22, 1.05, 0.94, 0.88],
            h1_rule: HeadingRule::Double,
            h2_rule: HeadingRule::Below,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: false,
            top_margin_base: 1.5,
        },
        HeadingArchetype {
            name_zh: "点睛强调",
            name_en: "Accent",
            weight: 600,
            scales: [1.86, 1.44, 1.2, 1.04, 0.94, 0.88],
            h1_rule: HeadingRule::None,
            h2_rule: HeadingRule::Below,
            h1_align: HeadingAlign::Left,
            accent_title: true,
            accent_rule: true,
            top_margin_base: 1.45,
        },
        HeadingArchetype {
            name_zh: "紧凑技术",
            name_en: "Tech",
            weight: 600,
            scales: [1.74, 1.36, 1.18, 1.04, 0.93, 0.86],
            h1_rule: HeadingRule::Below,
            h2_rule: HeadingRule::None,
            h1_align: HeadingAlign::Left,
            accent_title: false,
            accent_rule: false,
            top_margin_base: 1.25,
        },
    ];

    let arch = rng.choose(&ARCHETYPES);
    let scale_jitter = rng.range(-0.04, 0.05);
    draft.headings_weight = Some(arch.weight);
    draft.headings_line_height = Some(1.28);
    draft.headings_color = Some("$text".to_owned());

    for i in 0..6 {
        let factor = (1.0 - (i as f32) * 0.14).max(0.25);
        let h = &mut draft.headings[i];
        h.scale = Some((arch.scales[i] + scale_jitter * factor).clamp(0.8, 2.4));
        h.weight = Some(arch.weight);
        h.line_height = Some(if i < 2 { 1.24 } else { 1.3 });
        h.margin_top = Some((arch.top_margin_base - (i as f32) * 0.13).max(0.75));
        h.margin_bottom = Some((0.55 - (i as f32) * 0.06).max(0.2));
        h.align = Some(if i == 0 {
            arch.h1_align
        } else {
            HeadingAlign::Left
        });
        h.rule = Some(match i {
            0 => arch.h1_rule,
            1 => arch.h2_rule,
            _ => HeadingRule::None,
        });
        h.color = if i < 2 && arch.accent_title {
            Some("$accent".to_owned())
        } else {
            None
        };
        h.rule_color = if i < 2 && arch.accent_rule {
            Some("$accent".to_owned())
        } else {
            None
        };
    }

    (arch.name_zh.to_owned(), arch.name_en.to_owned())
}

fn roll_blocks_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    #[derive(Clone, Copy)]
    struct BlockMood {
        name_zh: &'static str,
        name_en: &'static str,
        quote: QuoteStyle,
        quote_bar_w: f32,
        quote_radius: f32,
        quote_accent: bool,
        code: CodeStyle,
        code_radius: f32,
        inline_scale: f32,
        inline_radius: f32,
        inline_border: bool,
        table: TableStyle,
        table_radius: f32,
        bullet: ListBullet,
        list_accent: bool,
    }
    const MOODS: [BlockMood; 6] = [
        BlockMood {
            name_zh: "GitHub 质感",
            name_en: "GitHub",
            quote: QuoteStyle::Bar,
            quote_bar_w: 4.0,
            quote_radius: 2.0,
            quote_accent: false,
            code: CodeStyle::Outline,
            code_radius: 6.0,
            inline_scale: 0.88,
            inline_radius: 4.0,
            inline_border: true,
            table: TableStyle::GridStriped,
            table_radius: 4.0,
            bullet: ListBullet::Disc,
            list_accent: false,
        },
        BlockMood {
            name_zh: "书卷清雅",
            name_en: "Bookish",
            quote: QuoteStyle::Bar,
            quote_bar_w: 2.0,
            quote_radius: 2.0,
            quote_accent: true,
            code: CodeStyle::Flat,
            code_radius: 4.0,
            inline_scale: 0.85,
            inline_radius: 3.0,
            inline_border: false,
            table: TableStyle::Horizontal,
            table_radius: 2.0,
            bullet: ListBullet::Dash,
            list_accent: true,
        },
        BlockMood {
            name_zh: "柔润卡片",
            name_en: "Soft",
            quote: QuoteStyle::Tinted,
            quote_bar_w: 3.0,
            quote_radius: 8.0,
            quote_accent: true,
            code: CodeStyle::Flat,
            code_radius: 10.0,
            inline_scale: 0.86,
            inline_radius: 5.0,
            inline_border: false,
            table: TableStyle::Striped,
            table_radius: 8.0,
            bullet: ListBullet::Disc,
            list_accent: true,
        },
        BlockMood {
            name_zh: "极简留白",
            name_en: "Minimal",
            quote: QuoteStyle::Plain,
            quote_bar_w: 2.0,
            quote_radius: 0.0,
            quote_accent: false,
            code: CodeStyle::Outline,
            code_radius: 3.0,
            inline_scale: 0.86,
            inline_radius: 2.0,
            inline_border: false,
            table: TableStyle::Horizontal,
            table_radius: 0.0,
            bullet: ListBullet::Dash,
            list_accent: false,
        },
        BlockMood {
            name_zh: "现代方格",
            name_en: "Modern",
            quote: QuoteStyle::Tinted,
            quote_bar_w: 3.0,
            quote_radius: 6.0,
            quote_accent: true,
            code: CodeStyle::Flat,
            code_radius: 8.0,
            inline_scale: 0.86,
            inline_radius: 4.0,
            inline_border: false,
            table: TableStyle::GridStriped,
            table_radius: 8.0,
            bullet: ListBullet::Square,
            list_accent: true,
        },
        BlockMood {
            name_zh: "锐利工程",
            name_en: "Sharp",
            quote: QuoteStyle::Bar,
            quote_bar_w: 3.0,
            quote_radius: 2.0,
            quote_accent: true,
            code: CodeStyle::Outline,
            code_radius: 2.0,
            inline_scale: 0.87,
            inline_radius: 2.0,
            inline_border: true,
            table: TableStyle::Grid,
            table_radius: 2.0,
            bullet: ListBullet::Square,
            list_accent: false,
        },
    ];
    let m = rng.choose(&MOODS);
    draft.blockquote.style = Some(m.quote);
    draft.blockquote.bar_width = Some(m.quote_bar_w);
    draft.blockquote.indent = Some(rng.range(18.0, 26.0).round());
    draft.blockquote.radius = Some(m.quote_radius);
    draft.blockquote.bar_color = Some(if m.quote_accent {
        "$accent".to_owned()
    } else {
        "$border".to_owned()
    });
    draft.blockquote.color = Some("$text_muted".to_owned());

    draft.inline_code.scale = Some(m.inline_scale);
    draft.inline_code.radius = Some(m.inline_radius);
    draft.inline_code.border = m.inline_border.then(|| "$border".to_owned());

    draft.code_block.style = Some(m.code);
    draft.code_block.scale = Some(0.86);
    draft.code_block.line_height = Some(1.48);
    draft.code_block.radius = Some(m.code_radius);
    draft.code_block.border = (m.code == CodeStyle::Outline).then(|| "$border".to_owned());

    draft.table.style = Some(m.table);
    draft.table.scale = Some(0.88);
    draft.table.radius = Some(m.table_radius);

    draft.list.bullet = Some(m.bullet);
    draft.list.indent = Some(1.85);
    draft.list.gap = Some(0.25);
    draft.list.color = m.list_accent.then(|| "$accent".to_owned());

    draft.hr.height = Some(if m.quote_radius > 4.0 { 1.5 } else { 1.0 });
    draft.hr.margin = Some(1.3);

    (m.name_zh.to_owned(), m.name_en.to_owned())
}

fn roll_rhythm_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    #[derive(Clone, Copy)]
    struct RhythmMood {
        name_zh: &'static str,
        name_en: &'static str,
        font_size: f32,
        line_height: f32,
        paragraph_gap: f32,
        content_width: u16,
        letter_spacing: f32,
        link_underline: LinkUnderline,
        prefer_em_font: bool,
    }
    const RHYTHMS: [RhythmMood; 6] = [
        RhythmMood {
            name_zh: "舒朗长文",
            name_en: "Airy",
            font_size: 16.5,
            line_height: 1.68,
            paragraph_gap: 1.2,
            content_width: 680,
            letter_spacing: 0.02,
            link_underline: LinkUnderline::Hover,
            prefer_em_font: true,
        },
        RhythmMood {
            name_zh: "均衡日常",
            name_en: "Balanced",
            font_size: 16.0,
            line_height: 1.55,
            paragraph_gap: 0.95,
            content_width: 760,
            letter_spacing: 0.0,
            link_underline: LinkUnderline::Hover,
            prefer_em_font: false,
        },
        RhythmMood {
            name_zh: "宽幅工作",
            name_en: "Wide",
            font_size: 15.5,
            line_height: 1.52,
            paragraph_gap: 0.9,
            content_width: 960,
            letter_spacing: 0.0,
            link_underline: LinkUnderline::Always,
            prefer_em_font: false,
        },
        RhythmMood {
            name_zh: "紧凑速记",
            name_en: "Compact",
            font_size: 15.0,
            line_height: 1.42,
            paragraph_gap: 0.7,
            content_width: 820,
            letter_spacing: 0.0,
            link_underline: LinkUnderline::Hover,
            prefer_em_font: false,
        },
        RhythmMood {
            name_zh: "文雅书稿",
            name_en: "Literary",
            font_size: 16.5,
            line_height: 1.72,
            paragraph_gap: 1.25,
            content_width: 660,
            letter_spacing: 0.02,
            link_underline: LinkUnderline::None,
            prefer_em_font: true,
        },
        RhythmMood {
            name_zh: "明晰文档",
            name_en: "Crisp",
            font_size: 15.5,
            line_height: 1.55,
            paragraph_gap: 0.85,
            content_width: 860,
            letter_spacing: 0.0,
            link_underline: LinkUnderline::Always,
            prefer_em_font: false,
        },
    ];
    let r = rng.choose(&RHYTHMS);
    draft.font_size = Some(r.font_size);
    draft.line_height = Some((r.line_height + rng.range(-0.04, 0.04)).clamp(1.35, 1.9));
    draft.paragraph_gap = Some((r.paragraph_gap + rng.range(-0.08, 0.08)).clamp(0.55, 1.5));
    draft.letter_spacing = Some(r.letter_spacing);
    draft.content_width = Some(r.content_width);
    draft.link.underline = Some(r.link_underline);
    draft.strong.weight = Some(700);
    draft.em.em_font = Some(r.prefer_em_font && !draft.emphasis_font.is_empty());

    (r.name_zh.to_owned(), r.name_en.to_owned())
}

fn roll_chrome_layer(draft: &mut ThemeDraft, rng: &mut SplitMix) -> (String, String) {
    let mode = rng.pick(3, None);
    let tinted_tab = rng.pick(4, None) != 0;
    let accent_caret = rng.pick(2, None) == 0;
    draft.chrome.clear();
    draft.tinted_tab = Some(tinted_tab);
    if accent_caret {
        draft
            .chrome
            .insert("caret".to_owned(), "$accent".to_owned());
    }
    match mode {
        0 => {
            // 统一纸面侧栏
            draft
                .chrome
                .insert("sidebar_bg".to_owned(), "$card".to_owned());
            draft
                .chrome
                .insert("top_bar_bg".to_owned(), "$frame".to_owned());
            ("通透一体化".to_owned(), "Unified".to_owned())
        }
        1 => {
            // 经典窗框分栏
            draft
                .chrome
                .insert("sidebar_bg".to_owned(), "$frame".to_owned());
            draft
                .chrome
                .insert("status_bar_bg".to_owned(), "$frame".to_owned());
            ("分栏窗框".to_owned(), "Framed".to_owned())
        }
        _ => {
            // 柔润微层叠
            draft
                .chrome
                .insert("sidebar_bg".to_owned(), "$frame".to_owned());
            draft
                .chrome
                .insert("top_bar_bg".to_owned(), "$card".to_owned());
            ("轻对比层次".to_owned(), "Layered".to_owned())
        }
    }
}

impl ThemeDraft {
    /// 按给定种子、锁定状态和全量字库对草稿执行多层和谐随机（仅变更未锁定的维度）。
    pub fn randomize_layers(&mut self, seed: u64, locks: &ThemeLocks, fonts: &[FontCandidate<'_>]) {
        let base_seed = seed ^ if self.dark { 0xD4B0_55AA } else { 0x1A7B_3311 };
        if !locks.surface {
            let mut rng = SplitMix(base_seed ^ 0x1111_2222);
            let _ = roll_surface_layer(self, &mut rng);
        }
        if !locks.accent {
            let mut rng = SplitMix(base_seed ^ 0x3333_4444);
            let _ = roll_accent_layer(self, &mut rng);
        } else {
            // 即便强调色被锁定，新纸面变化时仍保证至少 4.5:1 可读性。
            let card = current_card_rgb(self);
            let acc = readable(current_accent_rgb(self), card, 4.6);
            self.accent = format_color(acc);
        }
        if !locks.syntax {
            let mut rng = SplitMix(base_seed ^ 0x5555_6666);
            let _ = roll_syntax_layer(self, &mut rng);
        }
        if !locks.fonts {
            let mut rng = SplitMix(base_seed ^ 0x7777_8888);
            let _ = roll_fonts_layer(self, &mut rng, fonts);
        }
        if !locks.headings {
            let mut rng = SplitMix(base_seed ^ 0x9999_AAAA);
            let _ = roll_headings_layer(self, &mut rng);
        }
        if !locks.blocks {
            let mut rng = SplitMix(base_seed ^ 0xBBBB_CCCC);
            let _ = roll_blocks_layer(self, &mut rng);
        }
        if !locks.rhythm {
            let mut rng = SplitMix(base_seed ^ 0xDDDD_EEEE);
            let _ = roll_rhythm_layer(self, &mut rng);
        }
        if !locks.chrome {
            let mut rng = SplitMix(base_seed ^ 0xFFFF_1234);
            let _ = roll_chrome_layer(self, &mut rng);
        }
        self.description = Some(format!(
            "Generated in Plinth Theme Studio (seed {:08x}).",
            seed & 0xFFFF_FFFF
        ));
    }

    /// 仅重摇单个指定的和谐维度，保持其余 7 个维度不变。
    pub fn reroll_layer(&mut self, dim: ThemeDimension, seed: u64, fonts: &[FontCandidate<'_>]) {
        let mut locks = ThemeLocks {
            surface: true,
            accent: true,
            syntax: true,
            fonts: true,
            headings: true,
            blocks: true,
            rhythm: true,
            chrome: true,
        };
        locks.toggle(dim);
        self.randomize_layers(seed, &locks, fonts);
    }

    /// 返回当前草稿在指定维度上的本地化摘要文本。
    pub fn layer_summary(&self, dim: ThemeDimension, zh: bool) -> String {
        match dim {
            ThemeDimension::Surface => format!("{} / {}", self.card, self.frame),
            ThemeDimension::Accent => self.accent.clone(),
            ThemeDimension::Syntax => {
                let kw = self.syntax.get("keyword").map_or("auto", String::as_str);
                let st = self.syntax.get("string").map_or("auto", String::as_str);
                format!("{kw} · {st}")
            }
            ThemeDimension::Fonts => {
                let body = self
                    .body_font
                    .first()
                    .or_else(|| self.body_cjk_font.first())
                    .map_or_else(
                        || if zh { "系统默认" } else { "System" }.to_owned(),
                        Clone::clone,
                    );
                let mono = self.mono_font.first().map_or("", String::as_str);
                if mono.is_empty() {
                    body
                } else {
                    format!("{body} · {mono}")
                }
            }
            ThemeDimension::Headings => {
                let h1 = self.headings[0].scale.unwrap_or(2.0);
                let rule = match self.headings[0].rule.unwrap_or(HeadingRule::None) {
                    HeadingRule::None => {
                        if zh {
                            "无装饰线"
                        } else {
                            "Clean"
                        }
                    }
                    HeadingRule::Below => {
                        if zh {
                            "底线"
                        } else {
                            "Underline"
                        }
                    }
                    HeadingRule::Double => {
                        if zh {
                            "双线"
                        } else {
                            "Double"
                        }
                    }
                    HeadingRule::LeftBar => {
                        if zh {
                            "色条"
                        } else {
                            "Ribbon"
                        }
                    }
                };
                format!("H1 {h1:.2}× · {rule}")
            }
            ThemeDimension::Blocks => {
                let q = match self.blockquote.style.unwrap_or(QuoteStyle::Bar) {
                    QuoteStyle::Bar => {
                        if zh {
                            "竖线引用"
                        } else {
                            "Bar"
                        }
                    }
                    QuoteStyle::Plain => {
                        if zh {
                            "纯缩进"
                        } else {
                            "Plain"
                        }
                    }
                    QuoteStyle::Tinted => {
                        if zh {
                            "卡片引用"
                        } else {
                            "Tinted"
                        }
                    }
                };
                let c = match self.code_block.style.unwrap_or(CodeStyle::Flat) {
                    CodeStyle::Flat => {
                        if zh {
                            "平铺代码"
                        } else {
                            "Flat"
                        }
                    }
                    CodeStyle::Outline => {
                        if zh {
                            "描边代码"
                        } else {
                            "Outline"
                        }
                    }
                };
                format!("{q} · {c}")
            }
            ThemeDimension::Rhythm => {
                let lh = self.line_height.unwrap_or(1.5);
                let cw = self.content_width.unwrap_or(720);
                format!("{lh:.2} · {cw}px")
            }
            ThemeDimension::Chrome => {
                let sb = self.chrome.get("sidebar_bg").map_or("auto", String::as_str);
                let custom = self.chrome.len();
                if zh {
                    format!("{sb} ({custom} 项)")
                } else {
                    format!("{sb} ({custom})")
                }
            }
        }
    }
}

/// 按给定种子、明暗极性与锁定状态生成一套新的和谐主题配方（使用全量字库名切片）。
pub fn randomize(
    seed: u64,
    dark: bool,
    locks: &ThemeLocks,
    previous: Option<&ThemeRecipe>,
    installed_fonts: &[&str],
) -> ThemeRecipe {
    let candidates = candidates_from_names(installed_fonts);
    randomize_with_candidates(seed, dark, locks, previous, &candidates)
}

/// 按给定种子、明暗极性、锁定状态与完整字体候选列表生成一套新的和谐主题配方。
pub fn randomize_with_candidates(
    seed: u64,
    dark: bool,
    locks: &ThemeLocks,
    previous: Option<&ThemeRecipe>,
    candidates: &[FontCandidate<'_>],
) -> ThemeRecipe {
    let mut draft = match previous {
        Some(prev) if prev.dark == dark => prev.draft.clone(),
        _ => {
            let base_entry = if dark {
                &crate::DARK_THEMES[0]
            } else {
                &crate::LIGHT_THEMES[0]
            };
            ThemeDraft::from_theme(&Theme::builtin(base_entry), dark)
        }
    };
    draft.id = "custom.preview".to_owned();
    draft.dark = dark;

    let mut dim_zh = std::array::from_fn(|i| {
        previous
            .filter(|p| p.dark == dark)
            .map_or_else(String::new, |p| p.dimensions_zh[i].clone())
    });
    let mut dim_en = std::array::from_fn(|i| {
        previous
            .filter(|p| p.dark == dark)
            .map_or_else(String::new, |p| p.dimensions_en[i].clone())
    });

    let base_seed = seed ^ if dark { 0xD4B0_55AA } else { 0x1A7B_3311 };
    let same_dark = previous.is_some_and(|p| p.dark == dark);

    if !locks.surface || !same_dark {
        let mut rng = SplitMix(base_seed ^ 0x1111_2222);
        let (zh, en) = roll_surface_layer(&mut draft, &mut rng);
        dim_zh[0] = zh;
        dim_en[0] = en;
    }
    if !locks.accent || !same_dark {
        let mut rng = SplitMix(base_seed ^ 0x3333_4444);
        let (zh, en) = roll_accent_layer(&mut draft, &mut rng);
        dim_zh[1] = zh;
        dim_en[1] = en;
    } else {
        let card = current_card_rgb(&draft);
        let acc = readable(current_accent_rgb(&draft), card, 4.6);
        draft.accent = format_color(acc);
    }
    if !locks.syntax || !same_dark {
        let mut rng = SplitMix(base_seed ^ 0x5555_6666);
        let (zh, en) = roll_syntax_layer(&mut draft, &mut rng);
        dim_zh[2] = zh;
        dim_en[2] = en;
    }
    if !locks.fonts || previous.is_none() {
        let mut rng = SplitMix(base_seed ^ 0x7777_8888);
        let (zh, en) = roll_fonts_layer(&mut draft, &mut rng, candidates);
        dim_zh[3] = zh;
        dim_en[3] = en;
    }
    if !locks.headings || previous.is_none() {
        let mut rng = SplitMix(base_seed ^ 0x9999_AAAA);
        let (zh, en) = roll_headings_layer(&mut draft, &mut rng);
        dim_zh[4] = zh;
        dim_en[4] = en;
    }
    if !locks.blocks || previous.is_none() {
        let mut rng = SplitMix(base_seed ^ 0xBBBB_CCCC);
        let (zh, en) = roll_blocks_layer(&mut draft, &mut rng);
        dim_zh[5] = zh;
        dim_en[5] = en;
    }
    if !locks.rhythm || previous.is_none() {
        let mut rng = SplitMix(base_seed ^ 0xDDDD_EEEE);
        let (zh, en) = roll_rhythm_layer(&mut draft, &mut rng);
        dim_zh[6] = zh;
        dim_en[6] = en;
    }
    if !locks.chrome || !same_dark {
        let mut rng = SplitMix(base_seed ^ 0xFFFF_1234);
        let (zh, en) = roll_chrome_layer(&mut draft, &mut rng);
        dim_zh[7] = zh;
        dim_en[7] = en;
    }

    let title_zh = format!("{} · {}", dim_zh[0], dim_zh[1]);
    let title_en = format!("{} {}", dim_en[0], dim_en[1]);
    draft.name = title_en.clone();
    draft.description = Some(format!(
        "Generated in Plinth Theme Mixer (seed {:08x}).",
        seed & 0xFFFF_FFFF
    ));
    let surface = current_card_rgb(&draft);
    let accent = current_accent_rgb(&draft);

    ThemeRecipe {
        dark,
        seed,
        draft,
        title_zh,
        title_en,
        dimensions_zh: dim_zh,
        dimensions_en: dim_en,
        surface,
        accent,
    }
}

impl ThemeRecipe {
    /// 返回当前配方的本地化维度标签与代表色块。
    pub fn summary(&self, zh: bool) -> ThemeRecipeSummary {
        let title = if zh {
            self.title_zh.clone()
        } else {
            self.title_en.clone()
        };
        let dims = if zh {
            [
                format!("{} · {}", self.dimensions_zh[0], self.dimensions_zh[1]),
                self.dimensions_zh[3].clone(),
                self.dimensions_zh[4].clone(),
                self.dimensions_zh[5].clone(),
                self.dimensions_zh[6].clone(),
            ]
        } else {
            [
                format!("{} / {}", self.dimensions_en[0], self.dimensions_en[1]),
                self.dimensions_en[3].clone(),
                self.dimensions_en[4].clone(),
                self.dimensions_en[5].clone(),
                self.dimensions_en[6].clone(),
            ]
        };
        ThemeRecipeSummary {
            title,
            dimensions: dims,
            surface: self.surface,
            accent: self.accent,
        }
    }

    /// 将配方渲染为严格符合 theme-v1 规范的 `theme.toml` 文本。
    pub fn to_toml(&self, id: &str, name: &str) -> String {
        let mut draft = self.draft.clone();
        draft.id = id.to_owned();
        draft.name = name.to_owned();
        draft.to_toml()
    }

    /// 构造内存中的可预览主题（经由同一份清单解析器，确保所见即所得）。
    ///
    /// # Panics
    ///
    /// 当内置预设生成的清单无法解析时 panic（由单元测试保证不会发生）。
    pub fn build_theme(&self) -> Theme {
        let source = self.draft.to_toml();
        let manifest = parse_manifest(&source).expect("generated theme TOML is valid");
        resolve_theme(manifest).expect("generated theme resolves cleanly")
    }
}

#[cfg(test)]
mod tests;

//! 基于多层规范约束与 OKLCH 色彩空间的和谐随机主题生成器。
//!
//! 将主题拆解为 8 个相互协调的维度（纸面、强调色、语法与提示、字体搭配、标题层级、块级质感、
//! 阅读节奏、界面骨骼），支持分层锁定、单层重摇以及基于本地字库的动态搭配。

mod composition;
mod fonts;
mod layers;

pub use fonts::{FontCandidate, FontPairing, font_pool, font_pool_from_candidates};

use fonts::candidates_from_names;
use layers::{current_accent_rgb, current_card_rgb};

use crate::draft::ThemeDraft;
use crate::{Rgba, Theme, parse_manifest, resolve_theme};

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

/// 一套可复现、可导出的主题组合配方。
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeRecipe {
    /// 是否为深色模式。
    pub dark: bool,
    /// 生成本次配方的随机种子。
    pub seed: u64,
    /// 底层完整草稿。
    pub draft: ThemeDraft,
    labels: composition::Labels,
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
pub(super) struct SurfaceFamily {
    pub(super) name_zh: &'static str,
    pub(super) name_en: &'static str,
    pub(super) hue: f32,
    pub(super) light_l: f32,
    pub(super) light_c: f32,
    pub(super) dark_l: f32,
    pub(super) dark_c: f32,
}

const NEUTRAL: SurfaceFamily = SurfaceFamily {
    name_zh: "素白",
    name_en: "Neutral",
    hue: 245.0,
    light_l: 0.985,
    light_c: 0.004,
    dark_l: 0.205,
    dark_c: 0.009,
};
const PAPER: SurfaceFamily = SurfaceFamily {
    name_zh: "宣纸",
    name_en: "Paper",
    hue: 84.0,
    light_l: 0.968,
    light_c: 0.013,
    dark_l: 0.215,
    dark_c: 0.011,
};
const MIST: SurfaceFamily = SurfaceFamily {
    name_zh: "青岚",
    name_en: "Mist",
    hue: 235.0,
    light_l: 0.968,
    light_c: 0.012,
    dark_l: 0.205,
    dark_c: 0.018,
};
const SAGE: SurfaceFamily = SurfaceFamily {
    name_zh: "竹影",
    name_en: "Sage",
    hue: 158.0,
    light_l: 0.972,
    light_c: 0.011,
    dark_l: 0.205,
    dark_c: 0.016,
};
const SALT: SurfaceFamily = SurfaceFamily {
    name_zh: "海盐",
    name_en: "Salt",
    hue: 210.0,
    light_l: 0.972,
    light_c: 0.011,
    dark_l: 0.20,
    dark_c: 0.02,
};
const PETAL: SurfaceFamily = SurfaceFamily {
    name_zh: "樱云",
    name_en: "Petal",
    hue: 12.0,
    light_l: 0.972,
    light_c: 0.011,
    dark_l: 0.21,
    dark_c: 0.014,
};
const OAT: SurfaceFamily = SurfaceFamily {
    name_zh: "麦秋",
    name_en: "Oat",
    hue: 72.0,
    light_l: 0.964,
    light_c: 0.016,
    dark_l: 0.21,
    dark_c: 0.013,
};
const DUSK: SurfaceFamily = SurfaceFamily {
    name_zh: "烟紫",
    name_en: "Dusk",
    hue: 292.0,
    light_l: 0.972,
    light_c: 0.01,
    dark_l: 0.21,
    dark_c: 0.02,
};

#[derive(Clone, Copy)]
pub(super) struct AccentFamily {
    pub(super) name_zh: &'static str,
    pub(super) name_en: &'static str,
    pub(super) hue: f32,
    pub(super) light_l: f32,
    pub(super) light_c: f32,
    pub(super) dark_l: f32,
    pub(super) dark_c: f32,
}

const COBALT: AccentFamily = AccentFamily {
    name_zh: "钴蓝",
    name_en: "Cobalt",
    hue: 256.0,
    light_l: 0.45,
    light_c: 0.14,
    dark_l: 0.77,
    dark_c: 0.12,
};
const PINE: AccentFamily = AccentFamily {
    name_zh: "松绿",
    name_en: "Pine",
    hue: 162.0,
    light_l: 0.44,
    light_c: 0.095,
    dark_l: 0.78,
    dark_c: 0.11,
};
const VERMILION: AccentFamily = AccentFamily {
    name_zh: "朱砂",
    name_en: "Vermilion",
    hue: 27.0,
    light_l: 0.48,
    light_c: 0.15,
    dark_l: 0.76,
    dark_c: 0.13,
};
const PLUM: AccentFamily = AccentFamily {
    name_zh: "紫檀",
    name_en: "Plum",
    hue: 298.0,
    light_l: 0.45,
    light_c: 0.14,
    dark_l: 0.77,
    dark_c: 0.13,
};
const INDIGO: AccentFamily = AccentFamily {
    name_zh: "靛青",
    name_en: "Indigo",
    hue: 268.0,
    light_l: 0.44,
    light_c: 0.16,
    dark_l: 0.76,
    dark_c: 0.13,
};
const AMBER: AccentFamily = AccentFamily {
    name_zh: "琥珀",
    name_en: "Amber",
    hue: 58.0,
    light_l: 0.49,
    light_c: 0.125,
    dark_l: 0.79,
    dark_c: 0.11,
};
const TEAL: AccentFamily = AccentFamily {
    name_zh: "青瓷",
    name_en: "Teal",
    hue: 196.0,
    light_l: 0.45,
    light_c: 0.095,
    dark_l: 0.79,
    dark_c: 0.10,
};
const ROSE: AccentFamily = AccentFamily {
    name_zh: "桃绯",
    name_en: "Rose",
    hue: 350.0,
    light_l: 0.48,
    light_c: 0.13,
    dark_l: 0.77,
    dark_c: 0.12,
};
const SLATE: AccentFamily = AccentFamily {
    name_zh: "黛墨",
    name_en: "Slate",
    hue: 245.0,
    light_l: 0.42,
    light_c: 0.045,
    dark_l: 0.80,
    dark_c: 0.04,
};
const MOSS: AccentFamily = AccentFamily {
    name_zh: "苍苔",
    name_en: "Moss",
    hue: 132.0,
    light_l: 0.45,
    light_c: 0.105,
    dark_l: 0.78,
    dark_c: 0.11,
};

pub(super) struct SplitMix(pub(super) u64);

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

    pub(super) fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }

    fn pick(&mut self, len: usize) -> usize {
        // 先取余，避免 wasm32 截掉种子高位，导致同一个种子抽到不同的场景。
        (self.next_u64() % len as u64) as usize
    }

    pub(super) fn choose<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        &slice[self.pick(slice.len())]
    }
}

/// 将 OKLCH 颜色映射到 sRGB 色域内，保持目标色相并按需微调彩度以避免溢出。
pub(super) fn oklch(l: f32, c: f32, h_deg: f32) -> Rgba {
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
    let mut draft = previous.map_or_else(
        || ThemeDraft::from_theme(&Theme::default(), dark),
        |prev| prev.draft.clone(),
    );
    draft.id = "custom.preview".to_owned();
    draft.select_variant(dark);
    let locks = if previous.is_some() {
        *locks
    } else {
        ThemeLocks::default()
    };
    let mut labels = composition::compose(&mut draft, seed, &locks, candidates, true);
    if let Some(prev) = previous {
        for dim in ThemeDimension::ALL {
            if locks.is_locked(dim) {
                labels[dim as usize].clone_from(&prev.labels[dim as usize]);
            }
        }
    }
    let mut recipe = ThemeRecipe {
        dark,
        seed,
        draft,
        labels,
    };
    recipe.draft.name = recipe.title(false);
    recipe
}

impl ThemeRecipe {
    /// Wrap an existing [`ThemeDraft`] as a recipe seed for locked partial randomization.
    pub fn from_draft(draft: ThemeDraft, seed: u64) -> Self {
        let dark = draft.dark;
        let labels = std::array::from_fn(|i| {
            let dim = ThemeDimension::ALL[i];
            (dim.label(true).to_owned(), dim.label(false).to_owned())
        });
        Self {
            dark,
            seed,
            draft,
            labels,
        }
    }

    fn label(&self, dim: ThemeDimension, zh: bool) -> &str {
        let (cn, en) = &self.labels[dim as usize];
        if zh { cn } else { en }
    }

    fn title(&self, zh: bool) -> String {
        let paper = self.label(ThemeDimension::Surface, zh);
        let accent = self.label(ThemeDimension::Accent, zh);
        if zh {
            format!("{paper} · {accent}")
        } else {
            format!("{paper} {accent}")
        }
    }

    /// 返回当前配方的本地化维度标签与代表色块。
    pub fn summary(&self, zh: bool) -> ThemeRecipeSummary {
        use ThemeDimension::{Blocks, Chrome, Fonts, Headings, Rhythm};
        ThemeRecipeSummary {
            title: self.title(zh),
            dimensions: [Chrome, Fonts, Headings, Blocks, Rhythm]
                .map(|dim| self.label(dim, zh).to_owned()),
            surface: current_card_rgb(&self.draft),
            accent: current_accent_rgb(&self.draft),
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

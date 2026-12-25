//! 字形整形（harfrust）：将文本整形为带位置的字形序列，并按（字体与特性）缓存 `ShapePlan`。

use std::ops::Range;

use harfrust::{
    Buffer, BufferFlags, Direction, Feature, Language, Script, ShapeOptions, ShapePlan, ShaperFont,
    Tag,
};
use skrifa::Font;
use skrifa::raw::TableProvider as _;

use crate::cache::FastMap;

/// 整形后的单个字形：（字形 id，向右偏移，向上偏移，前进宽度）。
pub(crate) type ShapedGlyph = (u16, f32, f32, f32);

/// 轻量级 OpenType `locl` 语言枚举（零分配、`Copy`，可直接存入缓存键与原子变量）。
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub(crate) enum ShapeLang {
    /// 未指定语言（使用字体默认字形）。
    #[default]
    Default = 1,
    /// 简体中文（`zh-cn`）。
    ZhHans = 2,
    /// 繁体中文（`zh-tw`）。
    ZhHant = 3,
    /// 日文（`ja`）。
    Ja = 4,
    /// 韩文（`ko`）。
    Ko = 5,
}

impl ShapeLang {
    pub(crate) fn from_raw(raw: u8) -> Self {
        match raw {
            2 => Self::ZhHans,
            3 => Self::ZhHant,
            4 => Self::Ja,
            5 => Self::Ko,
            _ => Self::Default,
        }
    }

    pub(crate) fn from_tag(tag: &str) -> Self {
        let lower = tag.to_ascii_lowercase().replace('_', "-");
        if lower.starts_with("ja") {
            Self::Ja
        } else if lower.starts_with("ko") {
            Self::Ko
        } else if lower.starts_with("zh-tw")
            || lower.starts_with("zh-hk")
            || lower.starts_with("zh-mo")
            || lower.starts_with("zh-hant")
        {
            Self::ZhHant
        } else if lower.starts_with("zh") {
            Self::ZhHans
        } else {
            Self::Default
        }
    }

    pub(crate) fn to_harfrust(self) -> Option<Language> {
        let tag = match self {
            Self::Default => return None,
            Self::ZhHans => "zh-cn",
            Self::ZhHant => "zh-tw",
            Self::Ja => "ja",
            Self::Ko => "ko",
        };
        tag.parse::<Language>().ok()
    }
}

/// 除文本内容外，影响 `ShapePlan` 缓存键的全部整形参数。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Settings {
    /// 字体槽位。
    pub(crate) slot: u16,
    /// 可变光学字号坐标（来自逻辑字号，不含 `opsz` 轴时为 `0`）。
    pub(crate) optical: i16,
    /// 文本脚本。
    pub(crate) script: Script,
    /// OpenType `locl` 语言标记。
    pub(crate) lang: ShapeLang,
    /// 是否从右到左排版。
    pub(crate) rtl: bool,
    /// 是否启用 `liga` / `clig` / `calt` 连写特性。
    pub(crate) ligatures: bool,
    /// 是否启用 `kern` 字距调整特性。
    pub(crate) kerning: bool,
    /// 是否启用 `chws` 相邻全角标点上下文挤压（不启用全局 `palt`/`halt`）。
    pub(crate) cjk_spacing: bool,
    /// 是否启用 `tnum` 等宽数字特性。
    pub(crate) tabular_nums: bool,
}

/// 最多保留的整形计划数；满时整体清空。
const PLANS: usize = 256;

#[derive(Default)]
pub(crate) struct Shaper {
    /// 调用间复用的整形缓冲与结果切片，避免反复分配。
    buffer: Buffer,
    /// 每个设置对应的 `ShapePlan` 与需扣除的 `trak` 字距补偿（见 [`tracking`]）。
    plans: FastMap<Settings, (ShapePlan, i32)>,
    /// 最近一次整形输出的全部字形。
    glyphs: Vec<ShapedGlyph>,
    /// 各簇在 `glyphs` 中的切片区间：`(起始字节偏移, 字形范围)`。
    clusters: Vec<(u32, Range<usize>)>,
}

impl Shaper {
    /// 用 `font` 对 `text` 整形，并按从左到右的顺序把每个簇传给 `each`：
    /// 簇在 `text` 中的字节区间，以及各字形按 `scale` 缩放后的位移与前进宽度。
    pub(crate) fn shape(
        &mut self,
        font: &Font,
        settings: Settings,
        text: &str,
        scale: f32,
        mut each: impl FnMut(Range<u32>, &[ShapedGlyph]),
    ) {
        let direction = if settings.rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        };
        let lig = u32::from(settings.ligatures);
        let mut features_buf = [
            Feature::new(Tag::new(b"liga"), lig, ..),
            Feature::new(Tag::new(b"clig"), lig, ..),
            Feature::new(Tag::new(b"calt"), lig, ..),
            Feature::new(Tag::new(b"kern"), u32::from(settings.kerning), ..),
            Feature::new(Tag::new(b"chws"), 1, ..),
            Feature::new(Tag::new(b"tnum"), 1, ..),
        ];
        let mut feat_len = 4;
        if settings.cjk_spacing {
            features_buf[feat_len] = Feature::new(Tag::new(b"chws"), 1, ..);
            feat_len += 1;
        }
        if settings.tabular_nums {
            features_buf[feat_len] = Feature::new(Tag::new(b"tnum"), 1, ..);
            feat_len += 1;
        }
        let features = &features_buf[..feat_len];
        let language = settings.lang.to_harfrust();
        if self.plans.len() >= PLANS && !self.plans.contains_key(&settings) {
            self.plans.clear();
        }
        // 使用 1/64 字体单位缩放整形结果，保留可变字体坐标的小数精度。
        let shaper = ShaperFont::new(font).with_scale(i32::from(font.units_per_em()) * 64);
        let buffer = &mut self.buffer;
        let (plan, tracked) = self.plans.entry(settings).or_insert_with(|| {
            let plan = ShapePlan::new(
                font,
                direction,
                Some(settings.script),
                language.as_ref(),
                features,
            );
            let tracked = tracking(
                font,
                &shaper,
                buffer,
                (&plan, direction, settings.script, language.clone()),
            );
            (plan, tracked)
        });
        buffer.clear();
        buffer.set_flags(BufferFlags::REMOVE_DEFAULT_IGNORABLES);
        buffer.push_str(text);
        buffer.set_direction(direction);
        buffer.set_script(Some(settings.script));
        buffer.set_language(language);
        let options = ShapeOptions::new().plan(Some(plan)).features(features);
        self.glyphs.clear();
        self.clusters.clear();
        if harfrust::shape(&shaper, buffer, options).is_err() {
            return;
        }
        let scale = scale / 64.0;
        let infos = buffer.glyph_infos();
        for (at, (info, position)) in infos.iter().zip(buffer.glyph_positions()).enumerate() {
            // `trak` 字距补偿只加在簇的第一个字形上。
            let first = self
                .clusters
                .last()
                .is_none_or(|(cluster, _)| *cluster != info.cluster);
            let advance = position.x_advance - if first { *tracked } else { 0 };
            self.glyphs.push((
                info.glyph_id as u16,
                position.x_offset as f32 * scale,
                position.y_offset as f32 * scale,
                advance as f32 * scale,
            ));
            match self.clusters.last_mut() {
                Some((cluster, glyphs)) if *cluster == info.cluster => glyphs.end = at + 1,
                _ => self.clusters.push((info.cluster, at..at + 1)),
            }
        }
        // 右到左排版的下一簇在字符串中的位置是前一簇，从源文本末尾向回确定结束字节偏移。
        let clusters = &self.clusters;
        for (at, (start, glyphs)) in clusters.iter().enumerate() {
            let next = if settings.rtl {
                at.checked_sub(1).map(|prev| &clusters[prev])
            } else {
                clusters.get(at + 1)
            };
            let end = next.map_or(text.len() as u32, |next| next.0);
            each(*start..end, &self.glyphs[glyphs.clone()]);
        }
    }
}

/// 计算含有 `trak` 表的字体在整形时默认附加的 12pt 字距，以便从每个簇中扣除，
/// 使整形文本与不走整形路径的常规文字字宽保持一致。
fn tracking(
    font: &Font,
    shaper: &ShaperFont<'_, '_>,
    buffer: &mut Buffer,
    (plan, direction, script, language): (&ShapePlan, Direction, Script, Option<Language>),
) -> i32 {
    if font.tables().trak().is_err() {
        return 0;
    }
    buffer.clear();
    buffer.push_str(" ");
    buffer.set_direction(direction);
    buffer.set_script(Some(script));
    buffer.set_language(language);
    let options = ShapeOptions::new().plan(Some(plan));
    if harfrust::shape(shaper, buffer, options).is_err() {
        return 0;
    }
    let shaped = buffer
        .glyph_infos()
        .first()
        .zip(buffer.glyph_positions().first());
    shaped.map_or(0, |(info, position)| {
        let own = font.glyph_metrics().h_advance(info.glyph_id.into());
        position.x_advance - (own * 64.0).round() as i32
    })
}

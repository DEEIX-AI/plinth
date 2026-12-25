//! 字库筛选的维度与本机字族索引。只有字形覆盖来自字符映射，场景与风格是选字建议。
use crate::font_library::advice::{Advice, TagEdits};
use crate::layout::Setting;
use plinth_i18n::t;
use plinth_render::FontFamily;
use plinth_theme::font_catalog::FontTag::{self, *};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontFacet {
    Language,
    Shape,
    Width,
    Usage,
    Style,
    Source,
}

impl FontFacet {
    pub const ALL: [Self; 6] = [
        Self::Language,
        Self::Shape,
        Self::Width,
        Self::Usage,
        Self::Style,
        Self::Source,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Language => t!("settings-font-filter-language"),
            Self::Shape => t!("settings-font-filter-shape"),
            Self::Width => t!("settings-font-filter-width"),
            Self::Usage => t!("settings-font-filter-usage"),
            Self::Style => t!("settings-font-filter-style"),
            Self::Source => t!("settings-font-filter-source"),
        }
    }

    pub fn options(self) -> &'static [FontFilter] {
        use FontFilter::*;
        match self {
            Self::Language => &[
                Latin,
                French,
                Simplified,
                Traditional,
                HongKong,
                Japanese,
                Korean,
                Greek,
                Cyrillic,
            ],
            Self::Shape => &[Sans, Serif],
            Self::Width => &[Monospace, Proportional],
            Self::Usage => &[
                Tag(Interface),
                Tag(Reading),
                Tag(Heading),
                Tag(Code),
                Tag(Terminal),
            ],
            Self::Style => &[
                Tag(Pixel),
                Tag(Hand),
                Tag(Round),
                Tag(Book),
                Tag(Geometric),
                Tag(Legible),
            ],
            Self::Source => &[System, Other],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontFilter {
    Latin,
    French,
    Simplified,
    Traditional,
    HongKong,
    Japanese,
    Korean,
    Greek,
    Cyrillic,
    Sans,
    Serif,
    Monospace,
    Proportional,
    Tag(FontTag),
    System,
    Other,
    Recommended,
    Complete,
    All,
}

impl FontFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Latin => t!("settings-font-filter-latin"),
            Self::French => t!("settings-font-filter-french"),
            Self::Simplified => t!("settings-font-filter-sc"),
            Self::Traditional => t!("settings-font-filter-tc"),
            Self::HongKong => t!("settings-font-hk"),
            Self::Japanese => t!("settings-font-filter-ja"),
            Self::Korean => t!("settings-font-filter-ko"),
            Self::Greek => t!("settings-font-filter-greek"),
            Self::Cyrillic => t!("settings-font-filter-cyrillic"),
            Self::Sans => t!("settings-font-filter-sans"),
            Self::Serif => t!("settings-font-filter-serif"),
            Self::Monospace => t!("settings-font-filter-monospace"),
            Self::Proportional => t!("settings-font-filter-proportional"),
            Self::Tag(Interface) => t!("settings-font-filter-ui"),
            Self::Tag(Reading) => t!("settings-font-filter-reading"),
            Self::Tag(Heading) => t!("settings-font-filter-heading"),
            Self::Tag(Code) => t!("settings-font-filter-code"),
            Self::Tag(Terminal) => t!("settings-font-filter-terminal"),
            Self::Tag(Pixel) => t!("settings-font-filter-pixel"),
            Self::Tag(Hand) => t!("settings-font-filter-hand"),
            Self::Tag(Round) => t!("settings-font-filter-round"),
            Self::Tag(Book) => t!("settings-font-filter-book"),
            Self::Tag(Geometric) => t!("settings-font-filter-geo"),
            Self::Tag(Legible) => t!("settings-font-filter-legible"),
            Self::System => t!("settings-font-filter-system"),
            Self::Other => t!("settings-font-filter-other"),
            Self::Recommended => t!("settings-font-filter-recommended"),
            Self::Complete => t!("settings-font-filter-complete"),
            Self::All => t!("settings-font-filter-all"),
        }
    }

    fn facet(self) -> Option<FontFacet> {
        FontFacet::ALL
            .into_iter()
            .find(|facet| facet.options().contains(&self))
    }
}

/// 每个维度选一个值，跨维度取交集。推荐和样文覆盖可独立开关。
#[derive(Debug, Default)]
pub struct FontFilters {
    selected: Vec<FontFilter>,
}

impl FontFilters {
    pub(super) fn selected_slice(&self) -> &[FontFilter] {
        &self.selected
    }

    pub fn selected(&self, facet: FontFacet) -> Option<FontFilter> {
        self.selected
            .iter()
            .copied()
            .find(|f| facet.options().contains(f))
    }

    pub fn active(&self, filter: FontFilter) -> bool {
        self.selected.contains(&filter)
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    pub fn toggle(&mut self, filter: FontFilter) {
        if filter == FontFilter::All {
            self.selected.clear();
        } else if self.active(filter) {
            self.selected.retain(|&f| f != filter);
        } else {
            if let Some(facet) = filter.facet() {
                self.selected.retain(|f| !facet.options().contains(f));
            }
            self.selected.push(filter);
        }
    }

    pub(super) fn matches_tags(&self, profile: &Profile) -> bool {
        self.selected.iter().all(|f| profile.tags.contains(f))
    }

    pub fn matches(&self, profile: &Profile, font: &FontFamily, sample: &str) -> bool {
        self.selected.iter().all(|&filter| match filter {
            FontFilter::Complete => specimen_chars(sample).all(|c| font.covers(c)),
            _ => profile.tags.contains(&filter),
        })
    }
}

// 有意测试具体字串，避免由单个共享汉字推断语言。不会据此切换区域字形。
const PROBES: &[(FontFilter, &str)] = &[
    (
        FontFilter::Latin,
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
    ),
    (
        FontFilter::French,
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzÀÂÆÇÉÈÊËÎÏÔŒÙÛÜŸàâæçéèêëîïôœùûüÿ",
    ),
    (FontFilter::Simplified, "简体设置编辑器汉语国门书，。"),
    (FontFilter::Traditional, "繁體設定編輯器漢語國門書，。"),
    (FontFilter::Japanese, "日本語ひらがなカタカナ編集、。"),
    (FontFilter::Korean, "한글글꼴설정편집기"),
    (
        FontFilter::Greek,
        "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩαβγδεζηθικλμνξοπρστυφχψωςάέήίόύώϊϋΆΈΉΊΌΎΏΪΫΐΰ",
    ),
    (
        FontFilter::Cyrillic,
        "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдеёжзийклмнопрстуфхцчшщъыьэюя",
    ),
];

fn specimen_chars(sample: &str) -> impl Iterator<Item = char> + '_ {
    sample.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}'))
}

pub fn missing_count(font: &FontFamily, sample: &str) -> usize {
    let mut missing = Vec::new();
    for c in specimen_chars(sample) {
        if !font.covers(c) && !missing.contains(&c) {
            missing.push(c);
        }
    }
    missing.len()
}

#[derive(Debug)]
pub struct Profile {
    pub(super) tags: Vec<FontFilter>,
    #[cfg(any(not(target_arch = "wasm32"), test))]
    pub(super) family: String,
    pub rank: Option<usize>,
}

fn role(setting: Setting) -> FontTag {
    match setting {
        Setting::UiFont => Interface,
        Setting::HeadingFont => Heading,
        Setting::TerminalFont => Terminal,
        Setting::CodeFont | Setting::EditorFont => Code,
        _ => Reading,
    }
}

/// 优先展示当前用途的推荐字族。简体中文界面先显示覆盖中文的候选，其余字族保留原顺序。
pub(super) fn suggestion_order(tags: &[FontFilter], rank: Option<usize>) -> (bool, bool, usize) {
    let local = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn
        && tags.contains(&FontFilter::Simplified);
    (
        rank.is_none(),
        rank.is_some() && !local,
        rank.unwrap_or_default(),
    )
}

impl Profile {
    pub(super) fn order(&self) -> (bool, bool, usize) {
        suggestion_order(&self.tags, self.rank)
    }

    pub fn style(&self) -> Option<FontFilter> {
        FontFacet::Style
            .options()
            .iter()
            .copied()
            .find(|f| self.tags.contains(f))
    }

    pub(super) fn new(font: &FontFamily, setting: Setting, edits: &TagEdits) -> Self {
        use FontFilter::*;
        let mut tags = vec![
            if font.system { System } else { Other },
            if font.monospace {
                Monospace
            } else {
                Proportional
            },
            if font.serif { Serif } else { Sans },
        ];
        tags.extend(
            PROBES
                .iter()
                .filter(|(_, probe)| probe.chars().all(|c| font.covers(c)))
                .map(|&(f, _)| f),
        );
        // 共享汉字的覆盖率无法说明采用哪套地域字形，只登记已知港版字族。
        if [
            "PingFang HK",
            "Source Han Sans HC",
            "Source Han Serif HC",
            "Sarasa Gothic HC",
            "Sarasa Mono HC",
            "Sarasa Term HC",
            "Noto Sans HK",
            "Noto Serif HK",
        ]
        .iter()
        .any(|name| font.matches_name(name))
        {
            tags.push(HongKong);
        }
        Self::from_advice(tags, Advice::installed(font, edits), setting)
    }

    pub(super) fn from_advice(mut tags: Vec<FontFilter>, advice: Advice, setting: Setting) -> Self {
        let rank = advice.rank.filter(|_| advice.tags.contains(&role(setting)));
        tags.extend(advice.tags.into_iter().map(FontFilter::Tag));
        if rank.is_some() {
            tags.push(FontFilter::Recommended);
        }
        Self {
            tags,
            rank,
            #[cfg(any(not(target_arch = "wasm32"), test))]
            family: advice.family,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_library_facets_replace_in_group_and_compose_across_groups() {
        use FontFilter::*;
        let mut filters = FontFilters::default();
        for f in [
            Recommended,
            Serif,
            Monospace,
            Tag(Pixel),
            Tag(Code),
            Simplified,
            Complete,
        ] {
            filters.toggle(f);
            assert!(filters.active(f));
        }
        filters.toggle(Sans);
        assert_eq!(filters.selected(FontFacet::Shape), Some(Sans));
        assert!(!filters.active(Serif));
        assert!(filters.active(Monospace));
        filters.toggle(Tag(Pixel));
        assert!(filters.selected(FontFacet::Style).is_none());
        filters.toggle(All);
        assert!(filters.is_empty());
    }

    #[test]
    fn font_library_recommendations_match_installed_names_and_sample_is_bounded() {
        use super::super::{FontSubpageState, SAMPLE_LIMIT};
        let mut state = FontSubpageState::new(Setting::BodyFont, 0.0, None, &TagEdits::new());
        state.sample.set_text(&"永".repeat(128));
        state.limit_sample();
        assert_eq!(state.specimen(), "永".repeat(SAMPLE_LIMIT));
        for font in plinth_render::installed_fonts()
            .iter()
            .filter(|f| f.matches_name("Menlo") || f.matches_name("JetBrains Mono"))
        {
            assert!(
                Profile::new(font, Setting::CodeFont, &TagEdits::new())
                    .rank
                    .is_some()
            );
            assert!(
                Profile::new(font, Setting::BodyFont, &TagEdits::new())
                    .rank
                    .is_none()
            );
            assert_eq!(missing_count(font, "漢漢字 A "), 2);
        }
    }

    #[test]
    fn local_pixel_filters_combine_with_measured_coverage_and_user_edits() {
        let fonts = plinth_render::installed_fonts();
        let Some(mut font) = fonts
            .iter()
            .find(|f| PROBES[0].1.chars().all(|c| f.covers(c)))
            .cloned()
        else {
            return;
        };
        font.name = "Departure Mono".into();
        font.localized_name = None;
        font.aliases.clear();
        font.monospace = true;
        let mut filters = FontFilters::default();
        for f in [
            FontFilter::Latin,
            FontFilter::Monospace,
            FontFilter::Tag(Pixel),
            FontFilter::Tag(Code),
        ] {
            filters.toggle(f);
        }
        let profile = Profile::new(&font, Setting::CodeFont, &TagEdits::new());
        assert!(filters.matches(&profile, &font, ""));
        let edits = TagEdits::from([(profile.family, [(Pixel, false)].into())]);
        let profile = Profile::new(&font, Setting::CodeFont, &edits);
        assert!(!filters.matches(&profile, &font, ""));
        filters.toggle(FontFilter::Tag(Pixel));
        assert!(filters.matches(&profile, &font, ""));
    }
}

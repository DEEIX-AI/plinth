//! 主题清单与颜色变量解析。

use std::{collections::BTreeMap, fmt, ops::RangeInclusive};

use serde::Deserialize;
use toml::{Table, Value};

use crate::{
    CodeHeaderStyle, CodeStyle, DocColors, HeadingAlign, HeadingBadge, HeadingFont, HeadingRule,
    LinkUnderline, ListBullet, ListNumberFont, ListNumberFormat, MathAlign, MermaidPreset, Palette,
    QuoteStyle, Rgba, Scheme, SyntaxOverrides, SyntaxStyle, TableFont, TableStyle, Theme,
    ThemeFonts, ThemeMeta, ThemeVariant, Tokens, TypesetStyle, contrast, mix, readable,
};

/// 主题清单错误。
#[derive(Debug)]
pub struct ManifestError(pub(crate) String);

impl ManifestError {
    pub(crate) fn from_msg(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ManifestError {}

type Result<T> = std::result::Result<T, ManifestError>;

/// `[syntax]` 的单条声明：颜色字面量/引用，或带粗斜体的样式对象。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub(crate) enum RawSyntaxEntry {
    Color(String),
    Styled {
        color: Option<String>,
        bold: Option<bool>,
        italic: Option<bool>,
    },
}

/// 已解码的 TOML 清单。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub(crate) schema_version: u32,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) author: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) color_scheme: Scheme,
    #[serde(default)]
    pub(crate) style_preset: Option<crate::StylePresetId>,
    pub(crate) palette: Option<RawPalette>,
    pub(crate) chrome: Option<BTreeMap<String, String>>,
    pub(crate) syntax: Option<BTreeMap<String, RawSyntaxEntry>>,
    pub(crate) ansi: Option<[String; 16]>,
    pub(crate) light: Option<Variant>,
    pub(crate) dark: Option<Variant>,
    #[serde(default)]
    pub(crate) typography: Typography,
    #[serde(default)]
    pub(crate) elements: BTreeMap<String, Table>,
    #[serde(default)]
    pub(crate) fonts: Vec<Font>,
    #[serde(default, deserialize_with = "read_layout")]
    pub(crate) layout: crate::ThemeLayout,
    default_colorway_name: Option<String>,
    default_colorway_name_zh: Option<String>,
    #[serde(default)]
    colorways: Vec<RawColorway>,
    #[serde(default)]
    rhythms: Vec<RawRhythm>,
    #[serde(default)]
    option_groups: Vec<RawOptionGroup>,
}

// 旧版随机主题和色盘副本保存过这个开关。只在导入时丢弃，其他字段仍严格校验。
fn read_layout<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<crate::ThemeLayout, D::Error> {
    let mut layout = Table::deserialize(input)?;
    if layout.get("compact_search").is_some_and(Value::is_bool) {
        layout.remove("compact_search");
    }
    Value::Table(layout)
        .try_into()
        .map_err(serde::de::Error::custom)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawColorway {
    id: String,
    name: String,
    name_zh: Option<String>,
    light: Option<RawPalette>,
    dark: Option<RawPalette>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRhythm {
    id: String,
    name: String,
    name_zh: Option<String>,
    line_height: f32,
    paragraph_gap: f32,
    content_width: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOptionChoice {
    id: String,
    name: String,
    name_zh: Option<String>,
    style_preset: Option<crate::StylePresetId>,
    #[serde(default)]
    layout: crate::ThemeLayout,
    #[serde(default)]
    typography: Typography,
    #[serde(default)]
    elements: BTreeMap<String, Table>,
    #[serde(default)]
    syntax: BTreeMap<String, RawSyntaxEntry>,
    #[serde(default)]
    light: crate::overlay::RawOverlayVariant,
    #[serde(default)]
    dark: crate::overlay::RawOverlayVariant,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOptionGroup {
    id: String,
    name: String,
    name_zh: Option<String>,
    default: Option<String>,
    default_enabled: Option<bool>,
    #[serde(default)]
    choices: Vec<RawOptionChoice>,
    style_preset: Option<crate::StylePresetId>,
    layout: Option<crate::ThemeLayout>,
    typography: Option<Typography>,
    #[serde(default)]
    elements: BTreeMap<String, Table>,
    #[serde(default)]
    syntax: BTreeMap<String, RawSyntaxEntry>,
    light: Option<crate::overlay::RawOverlayVariant>,
    dark: Option<crate::overlay::RawOverlayVariant>,
}

fn option_label(
    field: &str,
    id: String,
    name: String,
    name_zh: Option<String>,
    seen: &mut std::collections::BTreeSet<String>,
) -> Result<crate::OptionLabel> {
    let alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if id.len() > 32
        || !id.bytes().next().is_some_and(alnum)
        || !id.bytes().all(|b| alnum(b) || b == b'-')
        || !seen.insert(id.clone())
    {
        return Err(invalid(
            field,
            "expected a unique lowercase option ID of 1–32 characters",
        ));
    }
    validate_text(&name, field, 48, true)?;
    if let Some(zh) = &name_zh {
        validate_text(zh, field, 48, true)?;
    }
    Ok(crate::OptionLabel { id, name, name_zh })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Variant {
    pub(crate) palette: RawPalette,
    pub(crate) chrome: Option<BTreeMap<String, String>>,
    pub(crate) syntax: Option<BTreeMap<String, RawSyntaxEntry>>,
    pub(crate) ansi: Option<[String; 16]>,
    #[serde(default)]
    pub(crate) elements: BTreeMap<String, Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawPalette {
    backdrop: Option<RawBackdrop>,
    #[serde(default)]
    inks: BTreeMap<String, String>,
    pub(crate) frame: String,
    pub(crate) card: String,
    pub(crate) text: String,
    pub(crate) text_muted: String,
    pub(crate) accent: String,
    pub(crate) popup: Option<String>,
    pub(crate) text_dim: Option<String>,
    pub(crate) accent_fill: Option<String>,
    pub(crate) selection: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) warning: Option<String>,
    pub(crate) tinted_tab: Option<bool>,
    pub(crate) gutter: Option<[String; 2]>,
    pub(crate) git: Option<[String; 4]>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Typography {
    pub(crate) ui_font: Option<Families>,
    pub(crate) ui_latin_font: Option<Families>,
    pub(crate) ui_cjk_font: Option<Families>,
    pub(crate) body_font: Option<Families>,
    pub(crate) body_latin_font: Option<Families>,
    pub(crate) body_cjk_font: Option<Families>,
    pub(crate) heading_font: Option<Families>,
    pub(crate) heading_latin_font: Option<Families>,
    pub(crate) heading_cjk_font: Option<Families>,
    pub(crate) mono_font: Option<Families>,
    pub(crate) mono_latin_font: Option<Families>,
    pub(crate) mono_cjk_font: Option<Families>,
    pub(crate) emphasis_font: Option<Families>,
    pub(crate) math_font: Option<Families>,
    pub(crate) math_latin_font: Option<Families>,
    pub(crate) font_size: Option<f32>,
    pub(crate) line_height: Option<f32>,
    pub(crate) letter_spacing: Option<f32>,
    pub(crate) paragraph_gap: Option<f32>,
    pub(crate) content_width: Option<u16>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Families {
    Single(String),
    List(Vec<String>),
}

pub(crate) const MAX_NAME_CHARS: usize = 128;
const MAX_AUTHOR_CHARS: usize = 128;
const MAX_DESCRIPTION_CHARS: usize = 512;
const MAX_FONT_NAME_CHARS: usize = 128;
const MAX_FONT_LIST_ITEMS: usize = 16;
const MAX_FONT_ASSETS: usize = 32;

fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn is_unsafe_text_char(c: char) -> bool {
    c.is_control() || is_bidi_control(c)
}

pub(crate) fn validate_text(
    value: &str,
    field: &str,
    max_chars: usize,
    required: bool,
) -> Result<()> {
    if required && value.trim().is_empty() {
        return Err(invalid(field, "expected a display name"));
    }
    if value.chars().count() > max_chars {
        return Err(invalid(field, &format!("exceeds {max_chars} characters")));
    }
    if value.chars().any(is_unsafe_text_char) {
        return Err(invalid(field, "control and bidi characters are prohibited"));
    }
    Ok(())
}

/// 校验字符串是否为可安全嵌入清单与 HTML 的字体名。
pub fn is_safe_font_family(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= MAX_FONT_NAME_CHARS
        && !value.chars().any(|c| {
            is_unsafe_text_char(c) || matches!(c, '<' | '>' | '"' | '\\' | ';' | '{' | '}')
        })
}

fn validate_font_family(value: &str, field: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(invalid(field, "font family must have a name"));
    }
    if value.chars().count() > MAX_FONT_NAME_CHARS {
        return Err(invalid(
            field,
            &format!("exceeds {MAX_FONT_NAME_CHARS} characters"),
        ));
    }
    if !is_safe_font_family(value) {
        return Err(invalid(field, "font family contains prohibited characters"));
    }
    Ok(())
}

impl Families {
    pub(crate) fn names(value: Option<Self>, field: &str) -> Result<Vec<String>> {
        let names = match value {
            Some(Self::Single(name)) => vec![name],
            Some(Self::List(names)) if !names.is_empty() => names,
            Some(Self::List(_)) => return Err(invalid(field, "expected a list of font names")),
            None => Vec::new(),
        };
        if names.len() > MAX_FONT_LIST_ITEMS {
            return Err(invalid(
                field,
                &format!("exceeds {MAX_FONT_LIST_ITEMS} font entries"),
            ));
        }
        for name in &names {
            validate_font_family(name, field)?;
        }
        Ok(names)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Font {
    pub family: String,
    pub src: String,
    pub weight: Option<u16>,
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "native package loading uses font assets")
    )]
    pub style: Option<FontStyle>,
    #[cfg_attr(
        target_arch = "wasm32",
        allow(dead_code, reason = "native package loading uses fonts' licenses")
    )]
    pub license: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum FontStyle {
    Normal,
    Italic,
}

pub(crate) fn invalid(field: &str, reason: &str) -> ManifestError {
    ManifestError(format!("{field}: {reason}"))
}

/// 检查 ID 是否为最多 64 字符的小写点分命名空间。
pub fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && id.contains('.')
        && id.split('.').all(|part| {
            let alnum = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
            part.bytes().next().is_some_and(alnum) && part.bytes().all(|b| alnum(b) || b == b'-')
        })
}

/// 解码 TOML 主题清单。
///
/// # Errors
///
/// TOML 有语法或类型错误时返回错误。
pub fn parse_manifest(source: &str) -> Result<Manifest> {
    toml::from_str(source).map_err(|err| ManifestError(err.to_string()))
}

/// 解析清单的颜色和排版；实际字体文件由目录加载器检查。
///
/// # Errors
///
/// 元信息、颜色、字体声明或排版配置不合法时返回错误。
pub fn resolve_theme(manifest: Manifest) -> Result<Theme> {
    resolve(manifest).map(|(theme, _)| theme)
}

pub(crate) fn apply_preset_colors(
    preset: &crate::StylePreset,
    palette: &Palette,
    colors: &mut DocColors,
) {
    colors.quote_text = Some(palette.text_muted);
    colors.quote_bar = Some(if preset.accent_quote_bar {
        palette.accent
    } else {
        palette.border
    });
    if preset.accent_headings {
        colors.headings[0] = Some(palette.accent);
        colors.headings[1] = Some(palette.accent);
    }
    if preset.accent_heading_rules {
        colors.heading_rules[0] = Some(palette.accent);
        colors.heading_rules[1] = Some(palette.accent);
    }
    if preset.inline_code_border {
        colors.inline_code_border = Some(palette.border);
    }
    if preset.code_block_border {
        colors.code_border = Some(palette.border);
    }
    if preset.accent_list_marker {
        colors.list_marker = Some(palette.accent);
    }
}

pub(crate) fn resolve_typography_style(
    t: &Typography,
    defaults: TypesetStyle,
) -> Result<TypesetStyle> {
    Ok(TypesetStyle {
        font_size: bounded(t.font_size, "typography.font_size", 12.0..=28.0)?
            .or(defaults.font_size)
            .or(Some(16.0)),
        line_height: bounded(t.line_height, "typography.line_height", 1.1..=2.4)?
            .unwrap_or(defaults.line_height),
        letter_spacing: bounded(t.letter_spacing, "typography.letter_spacing", -0.05..=0.25)?
            .unwrap_or(defaults.letter_spacing),
        paragraph_gap: bounded(t.paragraph_gap, "typography.paragraph_gap", 0.3..=2.5)?
            .unwrap_or(defaults.paragraph_gap),
        content_width: bounded(t.content_width, "typography.content_width", 480..=1600)?
            .or(defaults.content_width)
            .or(Some(720)),
        ..defaults
    })
}

pub(crate) fn resolve_typography_fonts(t: Typography) -> Result<ThemeFonts> {
    let merge_latin = |latin, generic, field_latin, field_generic| -> Result<Vec<String>> {
        let mut names = Families::names(latin, field_latin)?;
        names.extend(Families::names(generic, field_generic)?);
        Ok(names)
    };
    Ok(ThemeFonts {
        ui: merge_latin(
            t.ui_latin_font,
            t.ui_font,
            "typography.ui_latin_font",
            "typography.ui_font",
        )?,
        ui_cjk: Families::names(t.ui_cjk_font, "typography.ui_cjk_font")?,
        body: merge_latin(
            t.body_latin_font,
            t.body_font,
            "typography.body_latin_font",
            "typography.body_font",
        )?,
        body_cjk: Families::names(t.body_cjk_font, "typography.body_cjk_font")?,
        heading: merge_latin(
            t.heading_latin_font,
            t.heading_font,
            "typography.heading_latin_font",
            "typography.heading_font",
        )?,
        heading_cjk: Families::names(t.heading_cjk_font, "typography.heading_cjk_font")?,
        mono: merge_latin(
            t.mono_latin_font,
            t.mono_font,
            "typography.mono_latin_font",
            "typography.mono_font",
        )?,
        mono_cjk: Families::names(t.mono_cjk_font, "typography.mono_cjk_font")?,
        emphasis: Families::names(t.emphasis_font, "typography.emphasis_font")?,
        math: merge_latin(
            t.math_latin_font,
            t.math_font,
            "typography.math_latin_font",
            "typography.math_font",
        )?,
        assets: Vec::new(),
    })
}

pub(crate) fn resolve(m: Manifest) -> Result<(Theme, Vec<Font>)> {
    if m.schema_version != 1 {
        return Err(invalid("schema_version", "expected 1"));
    }
    if !valid_id(&m.id) {
        return Err(invalid("id", "expected a lowercase namespaced ID"));
    }
    validate_text(&m.name, "name", MAX_NAME_CHARS, true)?;
    if let Some(author) = &m.author {
        validate_text(author, "author", MAX_AUTHOR_CHARS, false)?;
    }
    if let Some(description) = &m.description {
        validate_text(description, "description", MAX_DESCRIPTION_CHARS, false)?;
    }
    semver::Version::parse(&m.version).map_err(|e| invalid("version", &e.to_string()))?;
    let preset = m.style_preset.map(crate::style_preset);
    let defaults = preset.map_or(TypesetStyle::BUILTIN, |p| p.style);
    let style = resolve_typography_style(&m.typography, defaults)?;
    let fonts = resolve_typography_fonts(m.typography)?;
    if m.fonts.len() > MAX_FONT_ASSETS {
        return Err(invalid(
            "fonts",
            &format!("exceeds {MAX_FONT_ASSETS} font declarations"),
        ));
    }
    for font in &m.fonts {
        validate_font_family(&font.family, "fonts.family")?;
        if let Some(license) = &font.license {
            validate_text(license, "fonts.license", MAX_DESCRIPTION_CHARS, false)?;
        }
        bounded(font.weight, "fonts.weight", 100..=900)?;
        crate::validate::font_relative(&font.src)
            .map_err(|reason| invalid("fonts.src", &reason))?;
        if ![
            &fonts.ui,
            &fonts.ui_cjk,
            &fonts.body,
            &fonts.body_cjk,
            &fonts.heading,
            &fonts.heading_cjk,
            &fonts.mono,
            &fonts.mono_cjk,
            &fonts.emphasis,
            &fonts.math,
        ]
        .iter()
        .any(|names| names.contains(&font.family))
        {
            return Err(invalid(
                "fonts.family",
                "family must appear in a typography font list",
            ));
        }
    }
    let (light, dark) = match (m.color_scheme, m.palette, m.light, m.dark) {
        (Scheme::Auto, None, Some(light), Some(dark))
            if m.chrome.is_none() && m.syntax.is_none() && m.ansi.is_none() =>
        {
            (Some(light), Some(dark))
        }
        (Scheme::Auto, ..) => {
            return Err(invalid(
                "color_scheme",
                "auto requires light and dark palettes",
            ));
        }
        (mode, Some(palette), None, None) => {
            let variant = Variant {
                palette,
                chrome: m.chrome,
                syntax: m.syntax,
                ansi: m.ansi,
                elements: BTreeMap::new(),
            };
            if mode == Scheme::Dark {
                (None, Some(variant))
            } else {
                (Some(variant), None)
            }
        }
        _ => {
            return Err(invalid(
                "palette",
                "single-mode themes require a top-level palette",
            ));
        }
    };
    let build = |base: &Option<Variant>, palette: Option<&RawPalette>, dark, field: &str| {
        base.as_ref()
            .map(|v| {
                v.resolve(
                    palette.unwrap_or(&v.palette),
                    dark,
                    preset,
                    style,
                    &m.elements,
                )
                .map_err(|e| invalid(field, &e.0))
            })
            .transpose()
    };
    if m.colorways.len() > 8 || m.rhythms.len() > 8 {
        return Err(invalid("options", "at most 8 choices per group"));
    }
    validate_layout(&m.layout)?;
    let mut options = crate::ThemeOptions::default();
    if let Some(name) = m.default_colorway_name {
        if m.colorways.is_empty() {
            return Err(invalid("default_colorway_name", "requires colorways"));
        }
        options.base_colorway = Some(option_label(
            "default_colorway_name",
            "base".into(),
            name,
            m.default_colorway_name_zh,
            &mut Default::default(),
        )?);
    } else if m.default_colorway_name_zh.is_some() {
        return Err(invalid(
            "default_colorway_name_zh",
            "requires default_colorway_name",
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for c in m.colorways {
        let label = option_label("colorways", c.id, c.name, c.name_zh, &mut seen)?;
        if (c.light.is_some(), c.dark.is_some()) != (light.is_some(), dark.is_some()) {
            return Err(invalid(
                "colorways",
                "provide exactly the light/dark palettes supported by the theme",
            ));
        }
        options.colorways.push(crate::options::Colorway {
            light: build(
                &light,
                c.light.as_ref(),
                false,
                &format!("colorways.{}.light", label.id),
            )?,
            dark: build(
                &dark,
                c.dark.as_ref(),
                true,
                &format!("colorways.{}.dark", label.id),
            )?,
            label,
        });
    }
    seen.clear();
    for r in m.rhythms {
        let label = option_label("rhythms", r.id, r.name, r.name_zh, &mut seen)?;
        bounded(Some(r.line_height), "rhythms.line_height", 1.1..=2.4)?;
        bounded(Some(r.paragraph_gap), "rhythms.paragraph_gap", 0.3..=2.5)?;
        options.rhythms.push(crate::options::Rhythm {
            label,
            line_height: r.line_height,
            paragraph_gap: r.paragraph_gap,
            content_width: bounded(r.content_width, "rhythms.content_width", 480..=1600)?,
        });
    }
    if m.option_groups.len() > 8 {
        return Err(invalid("option_groups", "at most 8 option groups"));
    }
    seen.clear();
    for g in m.option_groups {
        let label = option_label("option_groups", g.id, g.name, g.name_zh, &mut seen)?;
        let is_select = !g.choices.is_empty() || g.default.is_some();
        let has_toggle_fields = g.default_enabled.is_some()
            || g.style_preset.is_some()
            || g.layout.is_some()
            || g.typography.is_some()
            || !g.elements.is_empty()
            || !g.syntax.is_empty()
            || g.light.is_some()
            || g.dark.is_some();
        if is_select && has_toggle_fields {
            return Err(invalid(
                "option_groups",
                "cannot mix select choices/default with toggle overlay fields",
            ));
        }
        let kind = if is_select {
            if g.choices.is_empty() || g.choices.len() > 8 {
                return Err(invalid("option_groups.choices", "expected 1..=8 choices"));
            }
            let mut choice_seen = std::collections::BTreeSet::new();
            let mut choices = Vec::with_capacity(g.choices.len());
            for c in g.choices {
                let c_label = option_label(
                    "option_groups.choices",
                    c.id,
                    c.name,
                    c.name_zh,
                    &mut choice_seen,
                )?;
                let overlay =
                    crate::overlay::build_style_overlay(crate::overlay::RawStyleOverlay {
                        style_preset: c.style_preset,
                        layout: c.layout,
                        typography: c.typography,
                        elements: c.elements,
                        syntax: c.syntax,
                        light: c.light,
                        dark: c.dark,
                        ..Default::default()
                    })
                    .map_err(|e| {
                        invalid(&format!("option_groups.{}.{}", label.id, c_label.id), &e.0)
                    })?;
                choices.push(crate::options::ThemeOptionChoice {
                    label: c_label,
                    overlay,
                });
            }
            if let Some(def) = &g.default
                && !choices.iter().any(|c| &c.label.id == def)
            {
                return Err(invalid(
                    "option_groups.default",
                    "default choice ID not found in choices",
                ));
            }
            crate::options::ThemeOptionGroupKind::Select {
                default_id: g.default,
                choices,
            }
        } else {
            if !has_toggle_fields {
                return Err(invalid(
                    "option_groups",
                    "expected choices or toggle overlay fields",
                ));
            }
            let overlay = crate::overlay::build_style_overlay(crate::overlay::RawStyleOverlay {
                style_preset: g.style_preset,
                layout: g.layout.unwrap_or_default(),
                typography: g.typography.unwrap_or_default(),
                elements: g.elements,
                syntax: g.syntax,
                light: g.light.unwrap_or_default(),
                dark: g.dark.unwrap_or_default(),
                ..Default::default()
            })
            .map_err(|e| invalid(&format!("option_groups.{}", label.id), &e.0))?;
            crate::options::ThemeOptionGroupKind::Toggle {
                default: g.default_enabled.unwrap_or(false),
                overlay: Box::new(overlay),
            }
        };
        options
            .groups
            .push(crate::options::ThemeOptionGroup { label, kind });
    }
    Ok((
        Theme {
            layout: m.layout,
            meta: ThemeMeta {
                id: m.id,
                name: m.name,
                version: m.version,
                author: m.author,
                description: m.description,
                scheme: m.color_scheme,
            },
            light: build(&light, None, false, "light")?,
            dark: build(&dark, None, true, "dark")?,
            fonts,
            options: options.into(),
        },
        m.fonts,
    ))
}

pub(crate) fn bounded<T: PartialOrd + fmt::Display>(
    value: Option<T>,
    field: &str,
    range: RangeInclusive<T>,
) -> Result<Option<T>> {
    if value.as_ref().is_some_and(|v| !range.contains(v)) {
        return Err(invalid(
            field,
            &format!("expected {}..={}", range.start(), range.end()),
        ));
    }
    Ok(value)
}

pub(crate) fn literal(value: &str, field: &str) -> Result<Rgba> {
    let parse = || {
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
        let raw_alpha = fields.next()?;
        if fields.next().is_some() {
            return None;
        }
        let (whole, fraction) = raw_alpha.split_once('.').unwrap_or((raw_alpha, ""));
        let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
        match whole {
            "" if !fraction.is_empty() && digits(fraction) => {}
            "0" if digits(fraction) => {}
            "1" if fraction.bytes().all(|b| b == b'0') => {}
            _ => return None,
        }
        let alpha = raw_alpha.parse::<f32>().ok()?;
        Some(Rgba::hex(rgb).alpha(alpha))
    };
    parse().ok_or_else(|| invalid(field, "expected #RRGGBB, #RRGGBBAA or rgba(r, g, b, a)"))
}

fn semantic(value: &str, field: &str, base: &Tokens, border: Rgba) -> Result<Rgba> {
    Ok(match value {
        "$frame" => base.frame,
        "$card" => base.card,
        "$popup" => base.popup,
        "$text" => base.text,
        "$text_muted" => base.text_muted,
        "$text_dim" => base.text_dim,
        "$accent" => base.accent,
        "$accent_fill" => base.accent_fill,
        "$border" => border,
        unknown if unknown.starts_with('$') => return Err(invalid(field, "unknown color token")),
        _ => literal(value, field)?,
    })
}

fn list<const N: usize>(raw: &[String; N], field: &str) -> Result<[Rgba; N]> {
    let mut result = [crate::BLACK; N];
    for (i, item) in raw.iter().enumerate() {
        result[i] = literal(item, &format!("{field}[{i}]"))?;
    }
    Ok(result)
}

pub(crate) fn validate_layout(layout: &crate::ThemeLayout) -> Result<()> {
    for (field, value, max) in [
        ("surface_inset", layout.surface_inset, 32),
        ("surface_radius", layout.surface_radius, 32),
        ("surface_gap", layout.surface_gap, 32),
        ("sidebar_inset", layout.sidebar_inset, 32),
        ("sidebar_radius", layout.sidebar_radius, 32),
        ("tree_radius", layout.tree_radius, 20),
        ("tree_selection_inset", layout.tree_selection_inset, 32),
        ("page_padding", layout.page_padding, 100),
        ("control_radius", layout.control_radius, 16),
        ("tab_radius", layout.tab_radius, 16),
        ("popup_radius", layout.popup_radius, 24),
        ("selection_radius", layout.selection_radius, 10),
    ] {
        bounded(value, &format!("layout.{field}"), 0..=max)?;
    }
    bounded(layout.tree_row_height, "layout.tree_row_height", 24..=48)?;
    bounded(layout.status_height, "layout.status_height", 20..=40)?;
    bounded(layout.scrollbar_radius, "layout.scrollbar_radius", 0..=12)?;
    bounded(layout.scrollbar_width, "layout.scrollbar_width", 4..=16)?;
    if let Some(insets) = layout.surface_insets {
        for (i, v) in insets.into_iter().enumerate() {
            bounded(Some(v), &format!("layout.surface_insets[{i}]"), 0..=32)?;
        }
    }
    for (field, val) in [
        ("layout.card_border_width", layout.card_border_width),
        ("layout.sidebar_border_width", layout.sidebar_border_width),
        ("layout.pane_divider_width", layout.pane_divider_width),
    ] {
        if let Some(w) = val
            && (!w.is_finite() || !(0.0..=6.0).contains(&w))
        {
            return Err(invalid(field, "expected 0.0..=6.0"));
        }
    }
    if let Some(op) = layout.surface_pattern_opacity
        && (!op.is_finite() || !(0.0..=1.0).contains(&op))
    {
        return Err(invalid(
            "layout.surface_pattern_opacity",
            "expected 0.0..=1.0",
        ));
    }
    if let Some(sc) = layout.surface_pattern_scale
        && (!sc.is_finite() || !(2.0..=64.0).contains(&sc))
    {
        return Err(invalid(
            "layout.surface_pattern_scale",
            "expected 2.0..=64.0",
        ));
    }
    for (field, shadow) in [
        ("layout.card_shadow", layout.card_shadow),
        ("layout.sidebar_shadow", layout.sidebar_shadow),
    ] {
        if let Some(crate::CardShadow::Custom(s)) = shadow {
            if !s.x.is_finite() || !(-32.0..=32.0).contains(&s.x) {
                return Err(invalid(&format!("{field}.x"), "expected -32.0..=32.0"));
            }
            if !s.y.is_finite() || !(-32.0..=32.0).contains(&s.y) {
                return Err(invalid(&format!("{field}.y"), "expected -32.0..=32.0"));
            }
            if !s.blur.is_finite() || !(0.0..=48.0).contains(&s.blur) {
                return Err(invalid(&format!("{field}.blur"), "expected 0.0..=48.0"));
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBackdrop {
    stops: Option<[String; 3]>,
    angle: Option<f32>,
    middle: Option<f32>,
    glow: Option<String>,
    reach: Option<f32>,
    image: Option<String>,
    image_opacity: Option<f32>,
    image_fit: Option<crate::BackdropFit>,
}

impl RawBackdrop {
    fn resolve(&self) -> Result<(Option<crate::Backdrop>, Option<crate::BackdropImage>)> {
        if self.stops.is_none() && self.image.is_none() {
            return Err(invalid("backdrop", "expected stops or image"));
        }
        let gradient = if let Some(raw_stops) = &self.stops {
            let stops = list(raw_stops, "backdrop.stops")?;
            if stops.iter().any(|c| c.a < 1.0) {
                return Err(invalid("backdrop.stops", "expected opaque colors"));
            }
            Some(crate::Backdrop {
                stops,
                angle: bounded(self.angle, "backdrop.angle", 0.0..=360.0)?.unwrap_or(180.0),
                middle: bounded(self.middle, "backdrop.middle", 0.01..=0.99)?.unwrap_or(0.5),
                glow: self
                    .glow
                    .as_deref()
                    .map(|s| literal(s, "backdrop.glow"))
                    .transpose()?,
                reach: bounded(self.reach, "backdrop.reach", 0.01..=1.0)?.unwrap_or(1.0),
            })
        } else {
            None
        };
        let image = if let Some(src) = &self.image {
            crate::validate::image_relative(src)
                .map_err(|reason| invalid("backdrop.image", &reason))?;
            let opacity =
                bounded(self.image_opacity, "backdrop.image_opacity", 0.0..=1.0)?.unwrap_or(0.25);
            Some(crate::BackdropImage {
                src: src.clone(),
                path: None,
                opacity,
                fit: self.image_fit.unwrap_or_default(),
            })
        } else {
            None
        };
        Ok((gradient, image))
    }
}

impl RawPalette {
    fn resolve(&self, dark: bool) -> Result<Tokens> {
        let base = if dark {
            &crate::PLINTH_NIGHT
        } else {
            &crate::PLINTH_DAY
        };
        let field = |name: &str, value: &str| literal(value, &format!("palette.{name}"));
        let optional = |name: &str, value: &Option<String>, default: Rgba| {
            value
                .as_deref()
                .map_or(Ok(default), |value| field(name, value))
        };
        let card = field("card", &self.card)?;
        let text = field("text", &self.text)?;
        let accent = field("accent", &self.accent)?;
        let text_muted = field("text_muted", &self.text_muted)?;
        let dim = optional("text_dim", &self.text_dim, mix(text, card, 0.52))?;
        let ink = crate::WHITE;
        let accent_fill = if contrast(accent, ink) >= 4.5 {
            accent
        } else if accent.alpha(1.0) == ink {
            crate::BLACK
        } else {
            readable(accent, ink, 4.5)
        };
        Ok(Tokens {
            dark,
            frame: field("frame", &self.frame)?,
            card,
            popup: optional("popup", &self.popup, card)?,
            text,
            text_muted,
            text_dim: dim,
            accent,
            accent_fill: optional("accent_fill", &self.accent_fill, accent_fill.alpha(1.0))?,
            selection: optional("selection", &self.selection, accent.alpha(0.24))?,
            gutter: self
                .gutter
                .as_ref()
                .map(|v| list(v, "palette.gutter"))
                .transpose()?
                .unwrap_or([dim, text_muted]),
            error: optional("error", &self.error, base.error)?,
            warning: optional("warning", &self.warning, base.warning)?,
            git: self
                .git
                .as_ref()
                .map(|v| list(v, "palette.git"))
                .transpose()?
                .unwrap_or([
                    base.diff_modified.mark,
                    base.git_added,
                    base.git_deleted,
                    base.git_conflict,
                ]),
            tinted_tab: self.tinted_tab.unwrap_or(true),
            syntax: [
                text,
                base.syntax_keyword,
                base.syntax_builtin,
                base.syntax_string,
                base.syntax_number,
                base.syntax_comment,
                base.syntax_function,
                base.syntax_decorator,
                base.syntax_property,
            ],
            ansi: base.ansi,
        })
    }
}

/// 保留可编辑的语义引用，命名油墨在解析时转换为当前配色的色值。
#[derive(Debug, PartialEq)]
pub(crate) struct PaletteOverrides {
    pub(crate) chrome: BTreeMap<String, String>,
    pub(crate) tinted_tab: Option<bool>,
    pub(crate) accent_fill: Option<String>,
    pub(crate) selection: Option<String>,
    pub(crate) card: String,
}

pub(crate) fn semantic_from_palette(value: &str, field: &str, palette: &Palette) -> Result<Rgba> {
    Ok(match value {
        "$frame" => palette.frame_bg,
        "$card" => palette.editor_bg,
        "$popup" => palette.popup_bg,
        "$text" => palette.text,
        "$text_muted" => palette.text_muted,
        "$text_dim" => palette.text_dim,
        "$accent" => palette.accent,
        "$accent_fill" => palette.accent_fill,
        "$border" => palette.border,
        unknown if unknown.starts_with('$') => return Err(invalid(field, "unknown color token")),
        _ => literal(value, field)?,
    })
}

pub(crate) fn apply_syntax_entries(
    syntax: &BTreeMap<String, RawSyntaxEntry>,
    palette: &mut Palette,
    syntax_overrides: &mut SyntaxOverrides,
    resolve: impl Fn(&str, &str, Rgba) -> Result<Rgba>,
) -> Result<()> {
    for (key, entry) in syntax {
        let field = format!("syntax.{key}");
        let Some(idx) = SyntaxOverrides::index_of(key) else {
            return Err(invalid(&field, "unknown field"));
        };
        let (raw_color, bold, italic) = match entry {
            RawSyntaxEntry::Color(c) => (Some(c.as_str()), false, false),
            RawSyntaxEntry::Styled {
                color,
                bold,
                italic,
            } => {
                if color.is_none() && bold.is_none() && italic.is_none() {
                    return Err(invalid(&field, "expected color, bold, or italic"));
                }
                (
                    color.as_deref(),
                    bold.unwrap_or(false),
                    italic.unwrap_or(false),
                )
            }
        };
        let resolved_color = raw_color
            .map(|v| resolve(v, &field, palette.border))
            .transpose()?;
        syntax_overrides.entries[idx] = SyntaxStyle {
            color: resolved_color,
            bold,
            italic,
        };
        if let Some(c) = resolved_color {
            match key.as_str() {
                "text" => palette.syntax_text = c,
                "keyword" => palette.syntax_keyword = c,
                "builtin" => palette.syntax_builtin = c,
                "string" => palette.syntax_string = c,
                "number" => palette.syntax_number = c,
                "comment" => palette.syntax_comment = c,
                "function" => palette.syntax_function = c,
                "decorator" => palette.syntax_decorator = c,
                "property" => palette.syntax_property = c,
                _ => {}
            }
        }
    }
    Ok(())
}

impl Variant {
    fn resolve(
        &self,
        palette: &RawPalette,
        dark: bool,
        preset: Option<&crate::StylePreset>,
        mut style: TypesetStyle,
        shared: &BTreeMap<String, Table>,
    ) -> Result<ThemeVariant> {
        let tokens = palette.resolve(dark)?;
        let (backdrop, backdrop_image) = palette
            .backdrop
            .as_ref()
            .map(RawBackdrop::resolve)
            .transpose()?
            .unwrap_or((None, None));
        if palette.inks.len() > 64 {
            return Err(invalid("palette.inks", "at most 64 named colors"));
        }
        let mut inks = BTreeMap::new();
        for (key, val) in &palette.inks {
            if key.is_empty()
                || key.len() > 32
                || !key
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            {
                return Err(invalid(
                    "palette.inks",
                    "expected a name of 1–32 lowercase letters, digits or underscores",
                ));
            }
            inks.insert(key.as_str(), literal(val, &format!("palette.inks.{key}"))?);
        }
        let resolve = |value: &str, field: &str, border| {
            if let Some(name) = value.strip_prefix("$ink.") {
                return inks
                    .get(name)
                    .copied()
                    .ok_or_else(|| invalid(field, "unknown palette ink"));
            }
            semantic(value, field, &tokens, border)
        };
        let mut overrides = PaletteOverrides {
            chrome: BTreeMap::new(),
            tinted_tab: palette.tinted_tab,
            accent_fill: palette.accent_fill.clone(),
            selection: palette.selection.clone(),
            card: palette.card.clone(),
        };
        let mut palette = Palette::build(tokens);
        let derived_border = palette.border;
        let mut use_sidebar_bg = false;
        let mut tree_selected_bg = None;
        let mut tree_selected_text = None;
        let mut card_border = None;
        let mut bevel_light = None;
        let mut bevel_dark = None;
        let mut surface_pattern_color = None;
        for (key, value) in self.chrome.iter().flatten() {
            let field = format!("chrome.{key}");
            let color = if value.starts_with("$ink.") {
                crate::format_color(resolve(value, &field, derived_border)?)
            } else {
                value.clone()
            };
            overrides.chrome.insert(key.clone(), color);
            let colors = &mut palette.interaction;
            let override_slot = match key.as_str() {
                "primary_hover" => Some(&mut colors.primary_hover),
                "primary_pressed" => Some(&mut colors.primary_pressed),
                "hover_text" => Some(&mut colors.hover_text),
                "tab_hover" => Some(&mut colors.tab_hover),
                "sidebar_hover" => Some(&mut colors.sidebar_hover),
                _ => None,
            };
            if let Some(slot) = override_slot {
                *slot = Some(resolve(value, &field, derived_border)?);
                continue;
            }
            let target = match key.as_str() {
                "top_bar_bg" => &mut palette.top_bar_bg,
                "sidebar_bg" => {
                    use_sidebar_bg = true;
                    &mut palette.sidebar_bg
                }
                "editor_bg" => &mut palette.editor_bg,
                "status_bar_bg" => &mut palette.status_bar_bg,
                "tab_fill" => &mut palette.tab_fill,
                "tab_divider" => &mut palette.tab_divider,
                "group_bg" => &mut palette.group_bg,
                "group_border" => &mut palette.group_border,
                "separator" => &mut palette.separator,
                "control_bg" => &mut palette.control_bg,
                "control_border" => &mut palette.control_border,
                "border" => &mut palette.border,
                "popup_border" => &mut palette.popup_border,
                "shadow" => &mut palette.shadow,
                "scrim" => &mut palette.scrim,
                "hover" => &mut palette.hover,
                "text_on_accent" => &mut palette.text_on_accent,
                "selected" => &mut palette.selected,
                "tree_selected_bg" => {
                    tree_selected_bg = Some(resolve(value, &field, derived_border)?);
                    continue;
                }
                "tree_selected_text" => {
                    tree_selected_text = Some(resolve(value, &field, derived_border)?);
                    continue;
                }
                "card_border" => {
                    card_border = Some(resolve(value, &field, derived_border)?);
                    continue;
                }
                "bevel_light" => {
                    bevel_light = Some(resolve(value, &field, derived_border)?);
                    continue;
                }
                "bevel_dark" => {
                    bevel_dark = Some(resolve(value, &field, derived_border)?);
                    continue;
                }
                "surface_pattern_color" => {
                    surface_pattern_color = Some(resolve(value, &field, derived_border)?);
                    continue;
                }
                "selected_inactive" => &mut palette.selected_inactive,
                "selected_unfocused" => &mut palette.selected_unfocused,
                "switch_off" => &mut palette.switch_off,
                "switch_knob" => &mut palette.switch_knob,
                "folder" => &mut palette.folder,
                "current_line" => &mut palette.current_line,
                "indent_guide" => &mut palette.indent_guide,
                "indent_guide_active" => &mut palette.indent_guide_active,
                "match_brace" => &mut palette.match_brace,
                "search_match" => &mut palette.search_match,
                "search_current" => &mut palette.search_current,
                "caret" => &mut palette.caret,
                "scrollbar" => &mut palette.scrollbar,
                "scrollbar_active" => &mut palette.scrollbar_active,
                _ => return Err(invalid(&field, "unknown field")),
            };
            *target = resolve(value, &field, derived_border)?;
        }
        let mut syntax_overrides = SyntaxOverrides::default();
        if let Some(syntax) = &self.syntax {
            apply_syntax_entries(syntax, &mut palette, &mut syntax_overrides, resolve)?;
        }
        if let Some(ansi) = &self.ansi {
            palette.ansi = list(ansi, "ansi")?;
        }
        let mut colors = DocColors::default();
        if let Some(preset) = preset {
            apply_preset_colors(preset, &palette, &mut colors);
        }
        let parse = |value: &str, field: &str| resolve(value, field, palette.border);
        apply_elements(shared, false, &mut style, &mut colors, parse)?;
        apply_elements(&self.elements, true, &mut style, &mut colors, parse)?;
        Ok(ThemeVariant {
            has_inks: !inks.is_empty(),
            overrides: Some(std::sync::Arc::new(overrides)),
            use_sidebar_bg,
            tree_selected_bg,
            tree_selected_text,
            card_border,
            bevel_light,
            bevel_dark,
            surface_pattern_color,
            backdrop,
            backdrop_image,
            palette,
            syntax_overrides,
            colors,
            style,
        })
    }
}

pub(crate) fn apply_elements(
    elements: &BTreeMap<String, Table>,
    colors_only: bool,
    style: &mut TypesetStyle,
    colors: &mut DocColors,
    parse: impl Fn(&str, &str) -> Result<Rgba>,
) -> Result<()> {
    let heading_idx = |name: &str| {
        ["h1", "h2", "h3", "h4", "h5", "h6"]
            .iter()
            .position(|h| *h == name)
    };
    for (section, table) in elements
        .iter()
        .filter(|(name, _)| *name == "headings")
        .chain(elements.iter().filter(|(name, _)| *name != "headings"))
    {
        let heading = heading_idx(section);
        if heading.is_none()
            && !matches!(
                section.as_str(),
                "headings"
                    | "paragraph"
                    | "blockquote"
                    | "callout"
                    | "frontmatter"
                    | "inline_code"
                    | "code_block"
                    | "table"
                    | "list"
                    | "checkbox"
                    | "hr"
                    | "link"
                    | "wikilink"
                    | "syntax_marker"
                    | "strong"
                    | "em"
                    | "mark"
                    | "alerts"
                    | "mermaid"
                    | "math"
            )
        {
            return Err(invalid(&format!("elements.{section}"), "unknown section"));
        }
        if section == "list" && table.contains_key("bullet") && table.contains_key("bullets") {
            return Err(invalid(
                "elements.list.bullets",
                "cannot be used together with bullet",
            ));
        }
        let parse_bullet = |s: &str, f: &str| match s {
            "disc" => Ok(ListBullet::Disc),
            "dash" => Ok(ListBullet::Dash),
            "square" => Ok(ListBullet::Square),
            "twin" => Ok(ListBullet::Twin),
            "ring" => Ok(ListBullet::Ring),
            "diamond" => Ok(ListBullet::Diamond),
            "none" => Ok(ListBullet::None),
            _ => Err(invalid(f, "invalid value")),
        };
        let parse_heading_font = |s: &str, f: &str| match s {
            "heading" => Ok(HeadingFont::Heading),
            "body" => Ok(HeadingFont::Body),
            "mono" => Ok(HeadingFont::Mono),
            _ => Err(invalid(f, "invalid value")),
        };
        let parse_heading_badge = |s: &str, f: &str| match s {
            "none" => Ok(HeadingBadge::None),
            "prefix" => Ok(HeadingBadge::Prefix),
            "gutter" => Ok(HeadingBadge::Gutter),
            _ => Err(invalid(f, "invalid value")),
        };
        let parse_border_style = |s: &str, f: &str| match s {
            "solid" => Ok(crate::BorderStyle::Solid),
            "double" => Ok(crate::BorderStyle::Double),
            "dashed" => Ok(crate::BorderStyle::Dashed),
            "bevel_raised" => Ok(crate::BorderStyle::BevelRaised),
            "bevel_sunken" => Ok(crate::BorderStyle::BevelSunken),
            _ => Err(invalid(f, "invalid value")),
        };
        let parse_shadow = |v: &Value, f: &str| -> Result<Option<crate::BoxShadow>> {
            let tbl = v
                .as_table()
                .ok_or_else(|| invalid(f, "expected inline table"))?;
            for k in tbl.keys() {
                if !matches!(k.as_str(), "x" | "y" | "blur" | "color") {
                    return Err(invalid(&format!("{f}.{k}"), "unknown field"));
                }
            }
            let num = |k: &str, default: Option<f32>, range: RangeInclusive<f32>| -> Result<f32> {
                match tbl.get(k) {
                    Some(Value::Float(n)) => {
                        let n = *n as f32;
                        bounded(Some(n), &format!("{f}.{k}"), range)?;
                        Ok(n)
                    }
                    Some(Value::Integer(n)) => {
                        let n = *n as f32;
                        bounded(Some(n), &format!("{f}.{k}"), range)?;
                        Ok(n)
                    }
                    None => default
                        .ok_or_else(|| invalid(&format!("{f}.{k}"), "missing required field")),
                    _ => Err(invalid(&format!("{f}.{k}"), "invalid value")),
                }
            };
            let x = num("x", None, -32.0..=32.0)?;
            let y = num("y", None, -32.0..=32.0)?;
            let blur = num("blur", Some(0.0), 0.0..=48.0)?;
            let color = tbl
                .get("color")
                .map(|cv| {
                    let s = cv
                        .as_str()
                        .ok_or_else(|| invalid(&format!("{f}.color"), "invalid value"))?;
                    parse(s, &format!("{f}.color"))
                })
                .transpose()?;
            Ok(Some(crate::BoxShadow { x, y, blur, color }))
        };
        for (key, v) in table {
            let field = format!("elements.{section}.{key}");
            let bad = || invalid(&field, "invalid value");
            let string = || v.as_str().ok_or_else(bad);
            let color = || parse(string()?, &field).map(Some);
            let geom = || {
                if colors_only {
                    Err(invalid(&field, "variant overrides may only set colors"))
                } else {
                    Ok(())
                }
            };
            let number = |range| {
                geom()?;
                let n = match v {
                    Value::Float(n) => *n as f32,
                    Value::Integer(n) => *n as f32,
                    _ => return Err(bad()),
                };
                bounded(Some(n), &field, range)?;
                Ok(n)
            };
            let weight = || {
                geom()?;
                let n = v.as_integer().ok_or_else(bad)?;
                Ok(bounded(Some(n), &field, 100..=900)?.map(|n| n as u16))
            };
            let dim = || number(0.0..=128.0);
            let margin = || number(0.0..=8.0).map(Some);
            let mode = || {
                geom()?;
                string()
            };
            match (section.as_str(), key.as_str()) {
                ("headings", "color") => colors.headings.fill(color()?),
                ("headings", "bg") => colors.heading_bgs.fill(color()?),
                ("headings", "border") => colors.heading_borders.fill(color()?),
                ("headings", "badge_color") => colors.heading_badge_colors.fill(color()?),
                ("headings", "badge_bg") => colors.heading_badge_bgs.fill(color()?),
                ("headings", "font") => {
                    let f = parse_heading_font(mode()?, &field)?;
                    for h in &mut style.headings {
                        h.font = f;
                    }
                }
                ("headings", "letter_spacing") => {
                    let n = number(-0.08..=0.30)?;
                    for h in &mut style.headings {
                        h.letter_spacing = Some(n);
                    }
                }
                ("headings", "rule_width") => {
                    let n = number(0.5..=8.0)?;
                    for h in &mut style.headings {
                        h.rule_width = Some(n);
                    }
                }
                ("headings", "border_width") => {
                    let n = number(0.0..=6.0)?;
                    for h in &mut style.headings {
                        h.border_width = n;
                    }
                }
                ("headings", "border_style") => {
                    let bs = parse_border_style(mode()?, &field)?;
                    for h in &mut style.headings {
                        h.border_style = bs;
                    }
                }
                ("headings", "shadow") => {
                    geom()?;
                    let sh = parse_shadow(v, &field)?;
                    for h in &mut style.headings {
                        h.shadow = sh;
                    }
                }
                ("headings", "uppercase") => {
                    geom()?;
                    let up = v.as_bool().ok_or_else(bad)?;
                    for h in &mut style.headings {
                        h.uppercase = up;
                    }
                }
                ("headings", "radius") => {
                    let n = number(0.0..=32.0)?;
                    for h in &mut style.headings {
                        h.radius = n;
                    }
                }
                ("headings", "padding_x") => {
                    let n = number(0.0..=3.0)?;
                    for h in &mut style.headings {
                        h.padding_x = n;
                    }
                }
                ("headings", "padding_y") => {
                    let n = number(0.0..=3.0)?;
                    for h in &mut style.headings {
                        h.padding_y = n;
                    }
                }
                ("headings", "badge") => {
                    let b = parse_heading_badge(mode()?, &field)?;
                    for h in &mut style.headings {
                        h.badge = b;
                    }
                }
                ("headings", "badge_height") => {
                    let n = number(0.7..=2.0)?;
                    for h in &mut style.headings {
                        h.badge_height = Some(n);
                    }
                }
                ("headings", "badge_radius") => {
                    let n = number(0.0..=16.0)?;
                    for h in &mut style.headings {
                        h.badge_radius = n;
                    }
                }
                ("headings", "line_height") => {
                    let n = number(1.0..=2.0)?;
                    for h in &mut style.headings {
                        h.line_height = n;
                    }
                }
                ("headings", "weight") => {
                    let n = weight()?;
                    for h in &mut style.headings {
                        h.weight = n;
                    }
                }
                ("headings", "align") => {
                    let align = match mode()? {
                        "left" => HeadingAlign::Left,
                        "center" => HeadingAlign::Center,
                        _ => return Err(bad()),
                    };
                    for h in &mut style.headings {
                        h.align = align;
                    }
                }
                ("headings", "margin_top" | "margin_bottom") => {
                    let n = margin()?;
                    for h in &mut style.headings {
                        if key == "margin_top" {
                            h.margin_top = n;
                        } else {
                            h.margin_bottom = n;
                        }
                    }
                }
                ("paragraph", "first_line_indent") => {
                    geom()?;
                    let n = v.as_integer().ok_or_else(bad)?;
                    style.first_line_indent = bounded(Some(n), &field, 0..=8)?.map(|n| n as u8);
                }
                ("paragraph", "focus_dim") => style.focus_dim = Some(number(0.1..=0.9)?),
                ("blockquote", "style") => {
                    style.quote = match mode()? {
                        "bar" => QuoteStyle::Bar,
                        "plain" => QuoteStyle::Plain,
                        "tinted" => QuoteStyle::Tinted,
                        _ => return Err(bad()),
                    }
                }
                ("blockquote", "bar_width") => style.quote_bar_width = Some(dim()?),
                ("blockquote", "indent") => style.quote_indent = Some(dim()?),
                ("blockquote", "radius") => style.quote_radius = dim()?,
                ("blockquote", "padding_x") => style.quote_padding_x = Some(number(0.0..=3.0)?),
                ("blockquote", "padding_y") => style.quote_padding_y = Some(number(0.0..=3.0)?),
                ("blockquote", "margin_top") => style.quote_margin_top = margin()?,
                ("blockquote", "margin_bottom") => style.quote_margin_bottom = margin()?,
                ("blockquote", "color") => colors.quote_text = color()?,
                ("blockquote", "bar_color") => colors.quote_bar = color()?,
                ("blockquote", "bg") => colors.quote_bg = color()?,
                ("blockquote", "border") => colors.quote_border = color()?,
                ("blockquote", "border_width") => style.quote_border_width = number(0.0..=6.0)?,
                ("blockquote", "border_style") => {
                    style.quote_border_style = parse_border_style(mode()?, &field)?;
                }
                ("blockquote", "shadow") => {
                    geom()?;
                    style.quote_shadow = parse_shadow(v, &field)?;
                }
                ("callout", "style") => {
                    style.callout.style = match mode()? {
                        "tinted" => crate::CalloutStyle::Tinted,
                        "outline" => crate::CalloutStyle::Outline,
                        "bar" => crate::CalloutStyle::Bar,
                        "rule" => crate::CalloutStyle::Rule,
                        "bevel" => crate::CalloutStyle::Bevel,
                        _ => return Err(bad()),
                    }
                }
                ("callout", "radius") => style.callout.radius = Some(number(0.0..=32.0)?),
                ("callout", "border_width") => style.callout.border_width = number(0.0..=6.0)?,
                ("callout", "bar_width") => style.callout.bar_width = Some(number(0.0..=16.0)?),
                ("callout", "border_style") => {
                    style.callout.border_style = parse_border_style(mode()?, &field)?;
                }
                ("callout", "shadow") => {
                    geom()?;
                    style.callout.shadow = parse_shadow(v, &field)?;
                }
                ("callout", "bg") => colors.callout_bg = color()?,
                ("callout", "border") => colors.callout_border = color()?,
                ("frontmatter", "style") => {
                    style.frontmatter.style = match mode()? {
                        "pill" => crate::FrontmatterStyle::Pill,
                        "minimal" => crate::FrontmatterStyle::Minimal,
                        "table" => crate::FrontmatterStyle::Table,
                        "raw" => crate::FrontmatterStyle::Raw,
                        "hidden" => crate::FrontmatterStyle::Hidden,
                        _ => return Err(bad()),
                    }
                }
                ("frontmatter", "radius") => style.frontmatter.radius = Some(number(0.0..=24.0)?),
                ("frontmatter", "border_width") => {
                    style.frontmatter.border_width = number(0.0..=6.0)?;
                }
                ("frontmatter", "bool_style") => {
                    style.frontmatter.bool_style = match mode()? {
                        "switch" => crate::FrontmatterBoolStyle::Switch,
                        "checkbox" => crate::FrontmatterBoolStyle::Checkbox,
                        "text" => crate::FrontmatterBoolStyle::Text,
                        _ => return Err(bad()),
                    }
                }
                ("frontmatter", "border_style") => {
                    style.frontmatter.border_style = parse_border_style(mode()?, &field)?;
                }
                ("frontmatter", "bg") => colors.frontmatter_bg = color()?,
                ("frontmatter", "border") => colors.frontmatter_border = color()?,
                ("inline_code", "color") => colors.inline_code_text = color()?,
                ("inline_code", "bg") => colors.inline_code_bg = color()?,
                ("inline_code", "border") => colors.inline_code_border = color()?,
                ("inline_code", "scale") => style.inline_code_scale = number(0.6..=1.2)?,
                ("inline_code", "radius") => style.inline_code_radius = dim()?,
                ("inline_code", "border_width") => {
                    style.inline_code_border_width = number(0.0..=2.0)?;
                }
                ("inline_code", "padding_x") => {
                    style.inline_code_padding_x = Some(number(0.0..=1.5)?);
                }
                ("inline_code", "padding_y") => {
                    style.inline_code_padding_y = Some(number(0.0..=1.0)?);
                }
                ("code_block", "style") => {
                    style.code = match mode()? {
                        "flat" => CodeStyle::Flat,
                        "outline" => CodeStyle::Outline,
                        _ => return Err(bad()),
                    }
                }
                ("code_block", "scale") => style.code_scale = number(0.6..=1.2)?,
                ("code_block", "line_height") => style.code_line_height = number(1.0..=2.2)?,
                ("code_block", "radius") => style.code_radius = dim()?,
                ("code_block", "border_width") => style.code_border_width = number(0.0..=6.0)?,
                ("code_block", "border_style") => {
                    style.code_border_style = parse_border_style(mode()?, &field)?;
                }
                ("code_block", "shadow") => {
                    geom()?;
                    style.code_shadow = parse_shadow(v, &field)?;
                }
                ("code_block", "letter_spacing") => {
                    style.code_letter_spacing = number(-0.05..=0.25)?;
                }
                ("code_block", "padding_x") => style.code_padding_x = Some(number(0.2..=3.0)?),
                ("code_block", "padding_y") => style.code_padding_y = Some(number(0.2..=3.0)?),
                ("code_block", "margin_top") => style.code_margin_top = margin()?,
                ("code_block", "margin_bottom") => style.code_margin_bottom = margin()?,
                ("code_block", "header_style") => {
                    style.code_header_style = match mode()? {
                        "default" => CodeHeaderStyle::Default,
                        "none" => CodeHeaderStyle::None,
                        "label" => CodeHeaderStyle::Label,
                        "bar" => CodeHeaderStyle::Bar,
                        "mac_dots" => CodeHeaderStyle::MacDots,
                        _ => return Err(bad()),
                    }
                }
                ("code_block", "bg") => colors.code_bg = color()?,
                ("code_block", "border") => colors.code_border = color()?,
                ("code_block", "gutter_color") => colors.code_gutter = color()?,
                ("code_block", "gutter_divider") => colors.code_gutter_divider = color()?,
                ("code_block", "lang_color") => colors.code_lang = color()?,
                ("code_block", "header_bg") => colors.code_header_bg = color()?,
                ("table", "style") => {
                    style.table = match mode()? {
                        "grid" => TableStyle::Grid,
                        "horizontal" => TableStyle::Horizontal,
                        "striped" => TableStyle::Striped,
                        "grid_striped" => TableStyle::GridStriped,
                        _ => return Err(bad()),
                    }
                }
                ("table", "font") => {
                    style.table_font = match mode()? {
                        "body" => TableFont::Body,
                        "mono" => TableFont::Mono,
                        _ => return Err(bad()),
                    }
                }
                ("table", "scale") => style.table_scale = number(0.6..=1.2)?,
                ("table", "line_height") => style.table_line_height = number(1.0..=2.4)?,
                ("table", "frame") => {
                    geom()?;
                    style.table_frame = v.as_bool().ok_or_else(bad)?;
                }
                ("table", "padding_y") => style.table_padding_y = Some(number(0.0..=2.0)?),
                ("table", "padding_x") => style.table_padding_x = Some(number(0.0..=3.0)?),
                ("table", "header_weight") => style.table_header_weight = weight()?,
                ("table", "outer_border_width") => {
                    style.table_outer_border_width = number(0.0..=4.0)?;
                }
                ("table", "header_border_width") => {
                    style.table_header_border_width = number(0.0..=4.0)?;
                }
                ("table", "inner_border_width") => {
                    style.table_inner_border_width = number(0.0..=4.0)?;
                }
                ("table", "margin_top") => style.table_margin_top = margin()?,
                ("table", "margin_bottom") => style.table_margin_bottom = margin()?,
                ("table", "header_uppercase") => {
                    geom()?;
                    style.table_header_uppercase = v.as_bool().ok_or_else(bad)?;
                }
                ("table", "border_style") => {
                    style.table_border_style = parse_border_style(mode()?, &field)?;
                }
                ("table", "shadow") => {
                    geom()?;
                    style.table_shadow = parse_shadow(v, &field)?;
                }
                ("link", "external_icon") => {
                    geom()?;
                    style.external_icon = v.as_bool().ok_or_else(bad)?;
                }
                ("table", "radius") => style.table_radius = dim()?,
                ("table", "header_bg") => colors.table_head = color()?,
                ("table", "header_color") => colors.table_head_text = color()?,
                ("table", "stripe_bg") => colors.table_stripe = color()?,
                ("table", "border") => colors.table_border = color()?,
                ("table", "line") => colors.table_line = color()?,
                ("list", "bullet") => {
                    style.list_bullet = parse_bullet(mode()?, &field)?;
                }
                ("list", "bullets") => {
                    geom()?;
                    let arr = v.as_array().ok_or_else(bad)?;
                    if arr.is_empty() || arr.len() > 3 {
                        return Err(invalid(&field, "expected 1..=3 bullet entries"));
                    }
                    let mut parsed = Vec::with_capacity(arr.len());
                    for item in arr {
                        let s = item.as_str().ok_or_else(bad)?;
                        parsed.push(parse_bullet(s, &field)?);
                    }
                    let last = *parsed.last().unwrap_or(&ListBullet::Disc);
                    style.list_bullets = Some([
                        parsed.first().copied().unwrap_or(last),
                        parsed.get(1).copied().unwrap_or(last),
                        parsed.get(2).copied().unwrap_or(last),
                    ]);
                }
                ("list", "bullet_size") => style.list_bullet_size = number(0.5..=2.0)?,
                ("list", "line_height") => style.list_line_height = Some(number(1.0..=2.4)?),
                ("list", "letter_spacing") => {
                    style.list_letter_spacing = Some(number(-0.05..=0.25)?);
                }
                ("list", "margin_top") => style.list_margin_top = margin()?,
                ("list", "margin_bottom") => style.list_margin_bottom = margin()?,
                ("list", "ordered_font") => {
                    style.list_ordered_font = match mode()? {
                        "body" => ListNumberFont::Body,
                        "mono" => ListNumberFont::Mono,
                        "heading" => ListNumberFont::Heading,
                        _ => return Err(bad()),
                    }
                }
                ("list", "ordered_weight") => style.list_ordered_weight = weight()?,
                ("list", "ordered_scale") => style.list_ordered_scale = number(0.7..=1.2)?,
                ("list", "ordered_format") => {
                    style.list_ordered_format = match mode()? {
                        "dot" => ListNumberFormat::Dot,
                        "paren" => ListNumberFormat::Paren,
                        "zero_pad" => ListNumberFormat::ZeroPad,
                        _ => return Err(bad()),
                    }
                }
                ("list", "ordered_color") => colors.list_ordered_marker = color()?,
                ("list", "color") => colors.list_marker = color()?,
                ("list", "indent") => style.list_indent = Some(number(1.0..=4.0)?),
                ("list", "gap") => style.list_gap = Some(number(0.0..=1.5)?),
                ("checkbox", "size") => style.checkbox.size = number(0.6..=1.2)?,
                ("checkbox", "radius") => style.checkbox.radius = number(0.0..=12.0)?,
                ("checkbox", "done_strike") => {
                    geom()?;
                    style.checkbox.done_strike = Some(v.as_bool().ok_or_else(bad)?);
                }
                ("checkbox", "border") => colors.checkbox_border = color()?,
                ("checkbox", "fill") => colors.checkbox_fill = color()?,
                ("checkbox", "check_color") => colors.checkbox_check = color()?,
                ("checkbox", "done_color") => colors.checkbox_done_text = color()?,
                ("hr", "height") => style.hr_height = dim()?,
                ("hr", "margin") => style.hr_margin = margin()?,
                ("hr", "color") => colors.hr = color()?,
                ("link", "color") => colors.link = color()?,
                ("link", "underline") => {
                    style.link_underline = match mode()? {
                        "always" => LinkUnderline::Always,
                        "hover" => LinkUnderline::Hover,
                        "none" => LinkUnderline::None,
                        _ => return Err(bad()),
                    }
                }
                ("wikilink", "style") => {
                    style.wikilink_style = match mode()? {
                        "button" => crate::WikilinkStyle::Button,
                        "pill" => crate::WikilinkStyle::Pill,
                        "text" => crate::WikilinkStyle::Text,
                        _ => return Err(bad()),
                    }
                }
                ("wikilink", "radius") => style.wikilink_radius = dim()?,
                ("wikilink", "border_width") => {
                    style.wikilink_border_width = number(0.0..=2.0)?;
                }
                ("wikilink", "padding_x") => {
                    style.wikilink_padding_x = Some(number(0.0..=1.5)?);
                }
                ("wikilink", "padding_y") => {
                    style.wikilink_padding_y = Some(number(0.0..=1.0)?);
                }
                ("wikilink", "color") => colors.wikilink = color()?,
                ("wikilink", "bg") => colors.wikilink_bg = color()?,
                ("wikilink", "border") => colors.wikilink_border = color()?,
                ("wikilink", "hover_bg") => colors.wikilink_hover_bg = color()?,
                ("syntax_marker", "color") => colors.syntax_marker = color()?,
                ("strong", "color") => colors.strong = color()?,
                ("strong", "weight") => style.strong_weight = weight()?,
                ("em", "style") => {
                    style.em_font = match mode()? {
                        "italic" => false,
                        "font" => true,
                        _ => return Err(bad()),
                    }
                }
                ("em", "color") => colors.em = color()?,
                ("mark", "bg") => colors.mark_bg = color()?,
                ("mark", "color") => colors.mark_text = color()?,
                ("mark", "radius") => style.mark_radius = number(0.0..=12.0)?,
                ("mark", "padding_x") => style.mark_padding_x = Some(number(0.0..=1.5)?),
                ("mark", "padding_y") => style.mark_padding_y = Some(number(0.0..=1.0)?),
                ("alerts", name) => {
                    let i = ["note", "tip", "important", "warning", "caution"]
                        .iter()
                        .position(|n| *n == name)
                        .ok_or_else(|| invalid(&field, "unknown field"))?;
                    colors.alerts[i] = color()?;
                }
                ("mermaid", "style") => {
                    style.mermaid.preset = match mode()? {
                        "clean" => MermaidPreset::Clean,
                        "outline" => MermaidPreset::Outline,
                        "filled" => MermaidPreset::Filled,
                        _ => return Err(bad()),
                    }
                }
                ("mermaid", "font_scale") => style.mermaid.font_scale = number(0.6..=1.2)?,
                ("mermaid", "node_radius") => style.mermaid.node_radius = number(0.0..=20.0)?,
                ("mermaid", "round_radius") => style.mermaid.round_radius = number(0.0..=24.0)?,
                ("mermaid", "group_radius") => style.mermaid.group_radius = number(0.0..=24.0)?,
                ("mermaid", "edge_width") => style.mermaid.edge_width = number(0.5..=3.0)?,
                ("mermaid", "edge_thick") => style.mermaid.edge_thick = number(1.0..=5.0)?,
                ("mermaid", "margin_top") => style.mermaid.margin_top = margin()?,
                ("mermaid", "margin_bottom") => style.mermaid.margin_bottom = margin()?,
                ("mermaid", "frame_radius") => {
                    style.mermaid.frame_radius = Some(number(0.0..=24.0)?);
                }
                ("mermaid", "frame_border_width") => {
                    style.mermaid.frame_border_width = number(0.0..=6.0)?;
                }
                ("mermaid", "node_fill") => colors.mermaid.node_fill = color()?,
                ("mermaid", "node_border") => colors.mermaid.node_border = color()?,
                ("mermaid", "node_text") => colors.mermaid.node_text = color()?,
                ("mermaid", "head_fill") => colors.mermaid.head_fill = color()?,
                ("mermaid", "edge_color") => colors.mermaid.edge_color = color()?,
                ("mermaid", "edge_label_color") => colors.mermaid.edge_label_color = color()?,
                ("mermaid", "group_fill") => colors.mermaid.group_fill = color()?,
                ("mermaid", "group_border") => colors.mermaid.group_border = color()?,
                ("mermaid", "group_title") => colors.mermaid.group_title = color()?,
                ("mermaid", "note_fill") => colors.mermaid.note_fill = color()?,
                ("mermaid", "note_border") => colors.mermaid.note_border = color()?,
                ("mermaid", "palette") => {
                    let arr = v.as_array().ok_or_else(bad)?;
                    if arr.len() < 4 || arr.len() > 12 {
                        return Err(invalid(&field, "expected 4..=12 color entries"));
                    }
                    let mut pal = [crate::BLACK; 12];
                    for (idx, item) in arr.iter().enumerate() {
                        let s = item.as_str().ok_or_else(bad)?;
                        pal[idx] = parse(s, &format!("{field}[{idx}]"))?;
                    }
                    colors.mermaid.palette = pal;
                    colors.mermaid.palette_len = arr.len() as u8;
                }
                ("math", "color") => colors.math.color = color()?,
                ("math", "bg") => colors.math.bg = color()?,
                ("math", "border") => colors.math.border = color()?,
                ("math", "scale") => style.math.scale = number(0.8..=1.5)?,
                ("math", "rule_thickness") => style.math.rule_thickness = number(0.02..=0.10)?,
                ("math", "align") => {
                    style.math.align = Some(match mode()? {
                        "center" => MathAlign::Center,
                        "left" => MathAlign::Left,
                        _ => return Err(bad()),
                    })
                }
                ("math", "border_width") => style.math.border_width = number(0.0..=6.0)?,
                ("math", "border_style") => {
                    style.math.border_style = parse_border_style(mode()?, &field)?;
                }
                ("math", "shadow") => {
                    geom()?;
                    style.math.shadow = parse_shadow(v, &field)?;
                }
                ("math", "radius") => style.math.radius = number(0.0..=32.0)?,
                ("math", "padding_x") => style.math.padding_x = number(0.0..=3.0)?,
                ("math", "padding_y") => style.math.padding_y = number(0.0..=3.0)?,
                ("math", "margin_top") => style.math.margin_top = margin()?,
                ("math", "margin_bottom") => style.math.margin_bottom = margin()?,
                (_, name) if let Some(i) = heading => match name {
                    "scale" => style.headings[i].scale = number(0.7..=4.0)?,
                    "weight" => style.headings[i].weight = weight()?,
                    "line_height" => style.headings[i].line_height = number(1.0..=2.0)?,
                    "color" => colors.headings[i] = color()?,
                    "rule_color" => colors.heading_rules[i] = color()?,
                    "bg" => colors.heading_bgs[i] = color()?,
                    "border" => colors.heading_borders[i] = color()?,
                    "badge_color" => colors.heading_badge_colors[i] = color()?,
                    "badge_bg" => colors.heading_badge_bgs[i] = color()?,
                    "font" => style.headings[i].font = parse_heading_font(mode()?, &field)?,
                    "letter_spacing" => {
                        style.headings[i].letter_spacing = Some(number(-0.08..=0.30)?)
                    }
                    "rule_width" => style.headings[i].rule_width = Some(number(0.5..=8.0)?),
                    "border_width" => style.headings[i].border_width = number(0.0..=6.0)?,
                    "border_style" => {
                        style.headings[i].border_style = parse_border_style(mode()?, &field)?;
                    }
                    "shadow" => {
                        geom()?;
                        style.headings[i].shadow = parse_shadow(v, &field)?;
                    }
                    "radius" => style.headings[i].radius = number(0.0..=32.0)?,
                    "padding_x" => style.headings[i].padding_x = number(0.0..=3.0)?,
                    "padding_y" => style.headings[i].padding_y = number(0.0..=3.0)?,
                    "badge" => style.headings[i].badge = parse_heading_badge(mode()?, &field)?,
                    "badge_height" => style.headings[i].badge_height = Some(number(0.7..=2.0)?),
                    "badge_radius" => style.headings[i].badge_radius = number(0.0..=16.0)?,
                    "margin_top" => style.headings[i].margin_top = margin()?,
                    "margin_bottom" => style.headings[i].margin_bottom = margin()?,
                    "uppercase" => {
                        geom()?;
                        style.headings[i].uppercase = v.as_bool().ok_or_else(bad)?;
                    }
                    "align" => {
                        style.headings[i].align = match mode()? {
                            "left" => HeadingAlign::Left,
                            "center" => HeadingAlign::Center,
                            _ => return Err(bad()),
                        }
                    }
                    "rule" => {
                        style.headings[i].rule = match mode()? {
                            "none" => HeadingRule::None,
                            "below" => HeadingRule::Below,
                            "double" => HeadingRule::Double,
                            "left_bar" => HeadingRule::LeftBar,
                            _ => return Err(bad()),
                        }
                    }
                    _ => return Err(invalid(&field, "unknown field")),
                },
                _ => return Err(invalid(&field, "unknown field")),
            }
        }
    }
    Ok(())
}

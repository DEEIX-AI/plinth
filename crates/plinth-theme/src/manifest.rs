//! 主题清单与颜色变量解析。

use std::{collections::BTreeMap, fmt, ops::RangeInclusive};

use serde::Deserialize;
use toml::{Table, Value};

use crate::{
    CodeStyle, DocColors, HeadingAlign, HeadingRule, LinkUnderline, ListBullet, Palette,
    QuoteStyle, Rgba, Scheme, TableStyle, Theme, ThemeFonts, ThemeMeta, ThemeVariant, Tokens,
    TypesetStyle, contrast, mix, readable,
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
    pub(crate) palette: Option<RawPalette>,
    pub(crate) chrome: Option<BTreeMap<String, String>>,
    pub(crate) syntax: Option<BTreeMap<String, String>>,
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
    pub(crate) syntax: Option<BTreeMap<String, String>>,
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

#[derive(Default, Deserialize)]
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
    pub(crate) font_size: Option<f32>,
    pub(crate) line_height: Option<f32>,
    pub(crate) letter_spacing: Option<f32>,
    pub(crate) paragraph_gap: Option<f32>,
    pub(crate) content_width: Option<u16>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum Families {
    Single(String),
    List(Vec<String>),
}

const MAX_NAME_CHARS: usize = 128;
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

fn validate_text(value: &str, field: &str, max_chars: usize, required: bool) -> Result<()> {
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

fn invalid(field: &str, reason: &str) -> ManifestError {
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
    let t = m.typography;
    let defaults = TypesetStyle::BUILTIN;
    let style = TypesetStyle {
        font_size: bounded(t.font_size, "typography.font_size", 12.0..=28.0)?.or(Some(16.0)),
        line_height: bounded(t.line_height, "typography.line_height", 1.1..=2.4)?
            .unwrap_or(defaults.line_height),
        letter_spacing: bounded(t.letter_spacing, "typography.letter_spacing", -0.05..=0.25)?
            .unwrap_or(defaults.letter_spacing),
        paragraph_gap: bounded(t.paragraph_gap, "typography.paragraph_gap", 0.3..=2.5)?
            .unwrap_or(defaults.paragraph_gap),
        content_width: bounded(t.content_width, "typography.content_width", 480..=1600)?
            .or(Some(720)),
        ..defaults
    };
    let merge_latin = |latin, generic, field_latin, field_generic| -> Result<Vec<String>> {
        let mut names = Families::names(latin, field_latin)?;
        names.extend(Families::names(generic, field_generic)?);
        Ok(names)
    };
    let fonts = ThemeFonts {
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
        assets: Vec::new(),
    };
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
                v.resolve(palette.unwrap_or(&v.palette), dark, style, &m.elements)
                    .map_err(|e| invalid(field, &e.0))
            })
            .transpose()
    };
    if m.colorways.len() > 8 || m.rhythms.len() > 8 {
        return Err(invalid("options", "at most 8 choices per group"));
    }
    for (field, value, max) in [
        ("surface_inset", m.layout.surface_inset, 32),
        ("surface_radius", m.layout.surface_radius, 32),
        ("surface_gap", m.layout.surface_gap, 32),
        ("sidebar_inset", m.layout.sidebar_inset, 32),
        ("sidebar_radius", m.layout.sidebar_radius, 32),
        ("tree_radius", m.layout.tree_radius, 20),
        ("tree_selection_inset", m.layout.tree_selection_inset, 32),
        ("page_padding", m.layout.page_padding, 100),
    ] {
        bounded(value, &format!("layout.{field}"), 0..=max)?;
    }
    bounded(m.layout.tree_row_height, "layout.tree_row_height", 24..=48)?;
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

fn bounded<T: PartialOrd + fmt::Display>(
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

fn literal(value: &str, field: &str) -> Result<Rgba> {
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBackdrop {
    stops: [String; 3],
    angle: Option<f32>,
    middle: Option<f32>,
    glow: Option<String>,
    reach: Option<f32>,
}

impl RawBackdrop {
    fn resolve(&self) -> Result<crate::Backdrop> {
        let stops = list(&self.stops, "backdrop.stops")?;
        if stops.iter().any(|c| c.a < 1.0) {
            return Err(invalid("backdrop.stops", "expected opaque colors"));
        }
        Ok(crate::Backdrop {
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

impl Variant {
    fn resolve(
        &self,
        palette: &RawPalette,
        dark: bool,
        mut style: TypesetStyle,
        shared: &BTreeMap<String, Table>,
    ) -> Result<ThemeVariant> {
        let tokens = palette.resolve(dark)?;
        let backdrop = palette
            .backdrop
            .as_ref()
            .map(RawBackdrop::resolve)
            .transpose()?;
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
        for (key, value) in self.syntax.iter().flatten() {
            let field = format!("syntax.{key}");
            let target = match key.as_str() {
                "text" => &mut palette.syntax_text,
                "keyword" => &mut palette.syntax_keyword,
                "builtin" => &mut palette.syntax_builtin,
                "string" => &mut palette.syntax_string,
                "number" => &mut palette.syntax_number,
                "comment" => &mut palette.syntax_comment,
                "function" => &mut palette.syntax_function,
                "decorator" => &mut palette.syntax_decorator,
                "property" => &mut palette.syntax_property,
                _ => return Err(invalid(&field, "unknown field")),
            };
            *target = resolve(value, &field, palette.border)?;
        }
        if let Some(ansi) = &self.ansi {
            palette.ansi = list(ansi, "ansi")?;
        }
        let mut colors = DocColors::default();
        let parse = |value: &str, field: &str| resolve(value, field, palette.border);
        apply_elements(shared, false, &mut style, &mut colors, parse)?;
        apply_elements(&self.elements, true, &mut style, &mut colors, parse)?;
        Ok(ThemeVariant {
            has_inks: !inks.is_empty(),
            overrides: Some(std::sync::Arc::new(overrides)),
            use_sidebar_bg,
            tree_selected_bg,
            tree_selected_text,
            backdrop,
            palette,
            colors,
            style,
        })
    }
}

fn apply_elements(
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
                    | "blockquote"
                    | "inline_code"
                    | "code_block"
                    | "table"
                    | "list"
                    | "hr"
                    | "link"
                    | "strong"
                    | "em"
                    | "mark"
                    | "alerts"
            )
        {
            return Err(invalid(&format!("elements.{section}"), "unknown section"));
        }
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
                ("blockquote", "color") => colors.quote_text = color()?,
                ("blockquote", "bar_color") => colors.quote_bar = color()?,
                ("blockquote", "bg") => colors.quote_bg = color()?,
                ("inline_code", "color") => colors.inline_code_text = color()?,
                ("inline_code", "bg") => colors.inline_code_bg = color()?,
                ("inline_code", "border") => colors.inline_code_border = color()?,
                ("inline_code", "scale") => style.inline_code_scale = number(0.6..=1.2)?,
                ("inline_code", "radius") => style.inline_code_radius = dim()?,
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
                ("code_block", "bg") => colors.code_bg = color()?,
                ("code_block", "border") => colors.code_border = color()?,
                ("table", "style") => {
                    style.table = match mode()? {
                        "grid" => TableStyle::Grid,
                        "horizontal" => TableStyle::Horizontal,
                        "striped" => TableStyle::Striped,
                        "grid_striped" => TableStyle::GridStriped,
                        _ => return Err(bad()),
                    }
                }
                ("table", "scale") => style.table_scale = number(0.6..=1.2)?,
                ("table", "frame") => {
                    geom()?;
                    style.table_frame = v.as_bool().ok_or_else(bad)?;
                }
                ("table", "padding_y") => style.table_padding_y = Some(number(0.0..=2.0)?),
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
                    style.list_bullet = match mode()? {
                        "disc" => ListBullet::Disc,
                        "dash" => ListBullet::Dash,
                        "square" => ListBullet::Square,
                        "twin" => ListBullet::Twin,
                        _ => return Err(bad()),
                    }
                }
                ("list", "color") => colors.list_marker = color()?,
                ("list", "indent") => style.list_indent = Some(number(1.0..=4.0)?),
                ("list", "gap") => style.list_gap = Some(number(0.0..=1.5)?),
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
                ("alerts", name) => {
                    let i = ["note", "tip", "important", "warning", "caution"]
                        .iter()
                        .position(|n| *n == name)
                        .ok_or_else(|| invalid(&field, "unknown field"))?;
                    colors.alerts[i] = color()?;
                }
                (_, name) if let Some(i) = heading => match name {
                    "scale" => style.headings[i].scale = number(0.7..=4.0)?,
                    "weight" => style.headings[i].weight = weight()?,
                    "line_height" => style.headings[i].line_height = number(1.0..=2.0)?,
                    "color" => colors.headings[i] = color()?,
                    "rule_color" => colors.heading_rules[i] = color()?,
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

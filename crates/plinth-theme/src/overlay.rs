//! 声明式样式覆盖层（L0 `styleOverlays`）：在不替换主题色盘的前提下叠加排版与元素样式。

use std::collections::BTreeMap;

use serde::Deserialize;
use toml::Table;

use crate::{
    ManifestError, PLINTH_DAY, PLINTH_NIGHT, StylePresetId, Theme, ThemeFonts, ThemeVariant,
    TypesetStyle,
    manifest::{
        MAX_NAME_CHARS, RawSyntaxEntry, Typography, apply_elements, apply_preset_colors,
        apply_syntax_entries, bounded, invalid, resolve_typography_fonts, semantic_from_palette,
        validate_layout, validate_text,
    },
    style_preset, valid_id,
};

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawOverlayVariant {
    #[serde(default)]
    pub(crate) elements: BTreeMap<String, Table>,
    #[serde(default)]
    pub(crate) syntax: BTreeMap<String, RawSyntaxEntry>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawStyleOverlay {
    pub(crate) schema_version: Option<u32>,
    pub(crate) id: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) style_preset: Option<StylePresetId>,
    #[serde(default)]
    pub(crate) layout: crate::ThemeLayout,
    #[serde(default)]
    pub(crate) typography: Typography,
    #[serde(default)]
    pub(crate) elements: BTreeMap<String, Table>,
    #[serde(default)]
    pub(crate) syntax: BTreeMap<String, RawSyntaxEntry>,
    #[serde(default)]
    pub(crate) light: RawOverlayVariant,
    #[serde(default)]
    pub(crate) dark: RawOverlayVariant,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct OverlayMetrics {
    font_size: Option<f32>,
    line_height: Option<f32>,
    letter_spacing: Option<f32>,
    paragraph_gap: Option<f32>,
    content_width: Option<u16>,
}

impl OverlayMetrics {
    fn from_typography(t: &Typography) -> Result<Self, ManifestError> {
        Ok(Self {
            font_size: bounded(t.font_size, "typography.font_size", 12.0..=28.0)?,
            line_height: bounded(t.line_height, "typography.line_height", 1.1..=2.4)?,
            letter_spacing: bounded(t.letter_spacing, "typography.letter_spacing", -0.05..=0.25)?,
            paragraph_gap: bounded(t.paragraph_gap, "typography.paragraph_gap", 0.3..=2.5)?,
            content_width: bounded(t.content_width, "typography.content_width", 480..=1600)?,
        })
    }

    fn apply(&self, style: &mut TypesetStyle) {
        if let Some(v) = self.font_size {
            style.font_size = Some(v);
        }
        if let Some(v) = self.line_height {
            style.line_height = v;
        }
        if let Some(v) = self.letter_spacing {
            style.letter_spacing = v;
        }
        if let Some(v) = self.paragraph_gap {
            style.paragraph_gap = v;
        }
        if let Some(v) = self.content_width {
            style.content_width = Some(v);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct OverlayVariant {
    elements: BTreeMap<String, Table>,
    syntax: BTreeMap<String, RawSyntaxEntry>,
}

/// 经过校验的声明式样式覆盖层，可叠加在任意亮色或暗色主题之上。
#[derive(Clone, Debug, PartialEq)]
pub struct StyleOverlay {
    /// 可选标识（`author.name` 小写命名空间格式）。
    pub id: Option<String>,
    /// 可选展示名称。
    pub name: Option<String>,
    style_preset: Option<StylePresetId>,
    layout: crate::ThemeLayout,
    metrics: OverlayMetrics,
    fonts: ThemeFonts,
    elements: BTreeMap<String, Table>,
    syntax: BTreeMap<String, RawSyntaxEntry>,
    light: OverlayVariant,
    dark: OverlayVariant,
}

impl StyleOverlay {
    /// 将本覆盖层就地叠加到目标主题（保留原主题色盘与字体文件资产）。
    pub fn apply_to_theme(&self, theme: &mut Theme) {
        merge_layout(&mut theme.layout, &self.layout);
        merge_fonts(&mut theme.fonts, &self.fonts);
        // `StyleOverlay` 已在 `build_style_overlay` 中完成明暗变体预演校验，此处不应失败。
        if let Some(light) = &mut theme.light
            && let Err(err) = self.apply_to_variant(light, &self.light)
        {
            debug_assert!(
                false,
                "validated style overlay failed on light variant: {err}"
            );
        }
        if let Some(dark) = &mut theme.dark
            && let Err(err) = self.apply_to_variant(dark, &self.dark)
        {
            debug_assert!(
                false,
                "validated style overlay failed on dark variant: {err}"
            );
        }
    }

    fn apply_to_variant(
        &self,
        variant: &mut ThemeVariant,
        scheme: &OverlayVariant,
    ) -> Result<(), ManifestError> {
        if let Some(preset_id) = self.style_preset {
            let preset = style_preset(preset_id);
            variant.style = preset.style;
            apply_preset_colors(preset, &variant.palette, &mut variant.colors);
        }
        self.metrics.apply(&mut variant.style);

        let palette_snapshot = variant.palette;
        let resolve =
            |value: &str, field: &str| semantic_from_palette(value, field, &palette_snapshot);
        apply_elements(
            &self.elements,
            false,
            &mut variant.style,
            &mut variant.colors,
            resolve,
        )?;
        apply_syntax_entries(
            &self.syntax,
            &mut variant.palette,
            &mut variant.syntax_overrides,
            |v, field, _| semantic_from_palette(v, field, &palette_snapshot),
        )?;

        let scheme_palette = variant.palette;
        let scheme_resolve =
            |value: &str, field: &str| semantic_from_palette(value, field, &scheme_palette);
        apply_elements(
            &scheme.elements,
            true,
            &mut variant.style,
            &mut variant.colors,
            scheme_resolve,
        )?;
        apply_syntax_entries(
            &scheme.syntax,
            &mut variant.palette,
            &mut variant.syntax_overrides,
            |v, field, _| semantic_from_palette(v, field, &scheme_palette),
        )?;
        Ok(())
    }
}

fn merge_layout(target: &mut crate::ThemeLayout, overlay: &crate::ThemeLayout) {
    macro_rules! override_opt {
        ($field:ident) => {
            if overlay.$field.is_some() {
                target.$field = overlay.$field;
            }
        };
    }
    override_opt!(surface_inset);
    override_opt!(surface_radius);
    override_opt!(surface_gap);
    override_opt!(sidebar_inset);
    override_opt!(sidebar_radius);
    override_opt!(tree_radius);
    override_opt!(tree_selection_inset);
    override_opt!(tree_selection_shadow);
    override_opt!(tree_icons);
    override_opt!(tree_row_height);
    override_opt!(tabs_inside);
    override_opt!(page_padding);
    override_opt!(control_radius);
    override_opt!(tab_radius);
    override_opt!(popup_radius);
    override_opt!(selection_radius);
    override_opt!(selection_toolbar_radius);
    override_opt!(selection_toolbar_padding);
    override_opt!(selection_toolbar_gap);
    override_opt!(selection_toolbar_button_size);
    override_opt!(selection_toolbar_icon_size);
    override_opt!(selection_toolbar_shadow);
    override_opt!(density);
    override_opt!(status_height);
    override_opt!(card_shadow);
    override_opt!(card_border_width);
    override_opt!(tab_style);
    override_opt!(window_frame);
    override_opt!(surface_insets);
    override_opt!(sidebar_border_width);
    override_opt!(pane_divider_width);
    override_opt!(surface_border_style);
    override_opt!(sidebar_shadow);
    override_opt!(scrollbar_radius);
    override_opt!(scrollbar_width);
    override_opt!(outline_minimap);
    override_opt!(surface_pattern);
    override_opt!(surface_pattern_opacity);
    override_opt!(surface_pattern_scale);
    override_opt!(window_controls);
}

fn merge_fonts(target: &mut ThemeFonts, overlay: &ThemeFonts) {
    macro_rules! override_slot {
        ($slot:ident) => {
            if !overlay.$slot.is_empty() {
                target.$slot.clone_from(&overlay.$slot);
            }
        };
    }
    override_slot!(ui);
    override_slot!(ui_cjk);
    override_slot!(body);
    override_slot!(body_cjk);
    override_slot!(heading);
    override_slot!(heading_cjk);
    override_slot!(mono);
    override_slot!(mono_cjk);
    override_slot!(emphasis);
    override_slot!(math);
}

/// 解析并提前校验 TOML 格式的样式覆盖层（同时在默认明暗色盘上试运行以捕获非法键与令牌）。
///
/// # Errors
///
/// 当 TOML 语法、字段范围、颜色令牌、`elements` 约束或字体名称不合法时返回错误。
pub fn parse_style_overlay(source: &str) -> Result<StyleOverlay, ManifestError> {
    let raw: RawStyleOverlay =
        toml::from_str(source).map_err(|e| ManifestError::from_msg(e.to_string()))?;
    build_style_overlay(raw)
}

pub(crate) fn build_style_overlay(raw: RawStyleOverlay) -> Result<StyleOverlay, ManifestError> {
    if raw.schema_version.is_some_and(|v| v != 1) {
        return Err(invalid("schema_version", "expected 1"));
    }
    if let Some(id) = &raw.id
        && !valid_id(id)
    {
        return Err(invalid("id", "expected a lowercase namespaced ID"));
    }
    if let Some(name) = &raw.name {
        validate_text(name, "name", MAX_NAME_CHARS, true)?;
    }
    validate_layout(&raw.layout)?;
    let metrics = OverlayMetrics::from_typography(&raw.typography)?;
    let fonts = resolve_typography_fonts(raw.typography)?;
    let overlay = StyleOverlay {
        id: raw.id,
        name: raw.name,
        style_preset: raw.style_preset,
        layout: raw.layout,
        metrics,
        fonts,
        elements: raw.elements,
        syntax: raw.syntax,
        light: OverlayVariant {
            elements: raw.light.elements,
            syntax: raw.light.syntax,
        },
        dark: OverlayVariant {
            elements: raw.dark.elements,
            syntax: raw.dark.syntax,
        },
    };
    // 在默认浅色与深色变体上预演一次，尽早拦截未知字段、非法色值、变体几何字段或空语法项。
    for (palette, scheme, field) in [
        (&PLINTH_DAY, &overlay.light, "light"),
        (&PLINTH_NIGHT, &overlay.dark, "dark"),
    ] {
        let mut dry = ThemeVariant {
            declared_styles: None,
            has_inks: false,
            overrides: None,
            backdrop: None,
            backdrop_image: None,
            use_sidebar_bg: false,
            settings_sidebar: Default::default(),
            tree_selected_bg: None,
            tree_selected_text: None,
            selection_toolbar_bg: None,
            selection_toolbar_border: None,
            selection_toolbar_icon: None,
            selection_toolbar_icon_hover: None,
            selection_toolbar_icon_active: None,
            card_border: None,
            bevel_light: None,
            bevel_dark: None,
            surface_pattern_color: None,
            palette: *palette,
            syntax_overrides: crate::SyntaxOverrides::default(),
            colors: crate::DocColors::default(),
            style: TypesetStyle::BUILTIN,
        };
        overlay
            .apply_to_variant(&mut dry, scheme)
            .map_err(|e| invalid(field, &e.0))?;
    }
    Ok(overlay)
}

/// 将一组样式覆盖层按顺序叠加到基础主题上，返回新主题。
pub fn apply_style_overlays(base: &Theme, overlays: &[StyleOverlay]) -> Theme {
    let mut theme = base.clone();
    for overlay in overlays {
        overlay.apply_to_theme(&mut theme);
    }
    theme
}

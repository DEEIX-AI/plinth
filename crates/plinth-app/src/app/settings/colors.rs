//! Per-preset appearance overrides. Keep the installed theme and the other mode intact.
use super::*;
use crate::layout::settings::themes::ColorRole;
use plinth_theme::{Palette, Rgba, format_hex_rgb, parse_hex_rgb};

fn key(id: &str, dark: bool, role: ColorRole) -> String {
    let mode = if dark { "dark" } else { "light" };
    let field = match role {
        ColorRole::Background => "background",
        ColorRole::Foreground => "foreground",
        ColorRole::Accent => "accent",
    };
    format!("{id}.{mode}.{field}")
}

impl App {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn forget_theme_colors(&mut self, id: &str) {
        for dark in [false, true] {
            for role in [
                ColorRole::Background,
                ColorRole::Foreground,
                ColorRole::Accent,
            ] {
                self.config.theme_colors.remove(&key(id, dark, role));
            }
        }
    }

    /// Resolve against the original preset every time. Editing a second color must
    /// never bake the first edit into the preset or compound derived tints.
    pub(in crate::app) fn preset_theme(&self, dark: bool) -> std::sync::Arc<plinth_theme::Theme> {
        let base = self.themes.select(self.configured_theme(dark), dark);
        let colorway = self.config.theme_colorways.get(&base.meta.id);
        let rhythm = self.config.theme_rhythms.get(&base.meta.id);
        if colorway.is_none() && rhythm.is_none() {
            base
        } else {
            std::sync::Arc::new(
                base.customized(colorway.map(String::as_str), rhythm.map(String::as_str)),
            )
        }
    }

    pub(in crate::app) fn palette_for_preset(&self, id: &str, mut p: Palette) -> Palette {
        if self.theme_preview.is_some() {
            return p;
        }
        let dark = p.dark;
        let read = |role| {
            if self.config.theme_colors.is_empty() {
                return None;
            }
            self.config
                .theme_colors
                .get(&key(id, dark, role))
                .and_then(|hex| parse_hex_rgb(hex))
        };
        let background = read(ColorRole::Background);
        let foreground = read(ColorRole::Foreground);
        let accent = read(ColorRole::Accent).or_else(|| self.configured_accent_color());
        if let Some(bg) = background {
            let ink = Rgba::hex(if dark { 0xffffff } else { 0 });
            p.editor_bg = bg;
            p.status_bar_bg = bg;
            p.frame_bg = ink.mix(bg, if dark { 0.045 } else { 0.03 });
            p.sidebar_bg = p.frame_bg;
            p.top_bar_bg = p.frame_bg;
            p.group_bg = ink.mix(bg, 0.04);
            p.popup_bg = bg;
            p.control_bg = ink.mix(bg, if dark { 0.09 } else { 0.045 });
            p.border = ink.mix(bg, 0.14);
            p.control_border = p.border;
        }
        if background.is_some() || foreground.is_some() {
            p.text = foreground.unwrap_or(p.text).readable(p.editor_bg, 4.5);
            p.text_muted = p.text.mix(p.editor_bg, 0.67).readable(p.editor_bg, 3.5);
            p.text_dim = p.text.mix(p.editor_bg, 0.50);
            p.gutter_text_current = p.text;
            p.gutter_text = p.text_dim;
            p.caret = p.text;
        }
        if accent.is_some() || background.is_some() {
            let color = accent.unwrap_or(p.accent);
            p = p.with_accent(if background.is_some() {
                color.readable(p.editor_bg, 2.5)
            } else {
                color
            });
        }
        p
    }

    fn scheme_palette(&self, dark: bool) -> Palette {
        if self.palette.dark == dark {
            return self.palette.base;
        }
        let theme = self.preset_theme(dark);
        let variant = theme
            .variant(dark)
            .expect("preset has the selected appearance");
        self.palette_for_preset(&theme.meta.id, variant.palette)
    }

    pub(crate) fn theme_ink(&self, dark: bool, role: ColorRole) -> Rgba {
        let p = self.scheme_palette(dark);
        match role {
            ColorRole::Background => p.editor_bg,
            ColorRole::Foreground => p.text,
            ColorRole::Accent => p.accent,
        }
    }

    pub(in crate::app) fn commit_theme_color(
        &mut self,
        dark: bool,
        role: ColorRole,
        value: Option<&str>,
    ) {
        let setting = Setting::ThemeColor { dark, role };
        let preset = self.themes.select(self.configured_theme(dark), dark);
        let name = key(&preset.meta.id, dark, role);
        if let Some(raw) = value {
            let Some(color) = parse_hex_rgb(raw) else {
                self.settings.error = Some((setting, t!("settings-color-invalid").to_owned()));
                self.request_redraw();
                return;
            };
            let p = self.scheme_palette(dark);
            let valid = match role {
                ColorRole::Background => {
                    color.contrast(p.text) >= 4.5
                        && (color.luminance() < p.text.luminance()) == dark
                }
                ColorRole::Foreground => color.contrast(p.editor_bg) >= 4.5,
                ColorRole::Accent => color.contrast(p.editor_bg) >= 2.5,
            };
            if !valid {
                self.settings.error = Some((setting, t!("settings-color-contrast").to_owned()));
                self.request_redraw();
                return;
            }
            self.config.theme_colors.insert(name, format_hex_rgb(color));
        } else {
            self.config.theme_colors.remove(&name);
        }
        self.finish_setting_edit();
        if self.palette.dark == dark {
            self.apply_theme(self.theme_choice);
        }
        self.save_config();
    }
}

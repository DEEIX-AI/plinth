//! Per-preset appearance overrides. Keep the installed theme and the other mode intact.
use super::theme_studio::meta::{hsv_to_rgba, rgba_to_hsv};
use super::*;
use crate::layout::settings::themes::{ColorRole, PaletteSample, PickerPart};
use plinth_render::Rect;
use plinth_theme::{Palette, Rgba, format_hex_rgb, parse_hex_rgb};

// None inherits this channel from the theme. All three channels commit or cancel together.
type Inks = [Option<Rgba>; 3];

fn sample_inks(sample: PaletteSample, dark: bool) -> Inks {
    sample
        .colors(dark)
        .map_or([None; 3], |colors| colors.map(|rgb| Some(Rgba::hex(rgb))))
}

/// Keep HSV independently of the rounded HEX value. White, gray and black must
/// preserve the selected hue until saturation or brightness is raised again.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Picker {
    pub h: f32,
    pub s: f32,
    pub v: f32,
    pub role: ColorRole,
    inks: Inks,
}

impl Picker {
    fn new(color: Rgba, role: ColorRole, inks: Inks) -> Self {
        let (h, s, v, _) = rgba_to_hsv(color);
        Self {
            h,
            s,
            v,
            role,
            inks,
        }
    }

    pub(crate) fn color(self) -> Rgba {
        hsv_to_rgba(self.h, self.s, self.v, 1.0)
    }
}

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
            for role in ColorRole::ALL {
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

    fn saved_inks(&self, id: &str, dark: bool) -> Inks {
        if self.config.theme_colors.is_empty() {
            return [None; 3];
        }
        ColorRole::ALL.map(|role| {
            self.config
                .theme_colors
                .get(&key(id, dark, role))
                .and_then(|hex| parse_hex_rgb(hex))
        })
    }

    fn scheme_inks(&self, id: &str, dark: bool) -> Inks {
        if let Some((Setting::ThemePalette { dark: editing }, _)) = &self.settings.editing
            && *editing == dark
            && let Some(picker) = self.settings.color_picker
        {
            return picker.inks;
        }
        self.saved_inks(id, dark)
    }

    pub(in crate::app) fn palette_for_preset(&self, id: &str, mut p: Palette) -> Palette {
        if self.theme_preview.is_some() {
            return p;
        }
        let dark = p.dark;
        let [background, foreground, accent] = self.scheme_inks(id, dark);
        let accent = accent.or_else(|| self.configured_accent_color());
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

    pub(crate) fn scheme_palette(&self, dark: bool) -> Palette {
        if self.palette.dark == dark {
            return self.palette.base;
        }
        let theme = self.preset_theme(dark);
        let variant = theme
            .variant(dark)
            .expect("preset has the selected appearance");
        self.palette_for_preset(&theme.meta.id, variant.palette)
    }

    pub(crate) fn theme_swatches(&self, dark: bool) -> ([Rgba; 3], Option<PaletteSample>) {
        let theme = self.preset_theme(dark);
        let p = theme.variant(dark).expect("selected appearance").palette;
        let inks = self.scheme_inks(&theme.meta.id, dark);
        let selected = PaletteSample::ALL
            .into_iter()
            .find(|&sample| sample_inks(sample, dark) == inks);
        (
            [
                p.editor_bg,
                p.text,
                self.configured_accent_color().unwrap_or(p.accent),
            ],
            selected,
        )
    }

    pub(super) fn start_theme_palette(&mut self, dark: bool) -> String {
        let theme = self.themes.select(self.configured_theme(dark), dark);
        let inks = self.saved_inks(&theme.meta.id, dark);
        let accent = self.scheme_palette(dark).accent;
        self.settings.color_picker = Some(Picker::new(accent, ColorRole::Accent, inks));
        format_hex_rgb(accent)
    }

    pub(in crate::app) fn edit_theme_role(&mut self, role: ColorRole) {
        let Some((Setting::ThemePalette { dark }, _)) = self.settings.editing else {
            return;
        };
        let Some(picker) = self.settings.color_picker else {
            return;
        };
        let p = self.scheme_palette(dark);
        let color = match role {
            ColorRole::Background => p.editor_bg,
            ColorRole::Foreground => p.text,
            ColorRole::Accent => p.accent,
        };
        self.settings.color_picker = Some(Picker::new(color, role, picker.inks));
        if let Some((_, field)) = &mut self.settings.editing {
            field.set_text(&format_hex_rgb(color));
            field.select_all();
        }
        self.settings.error = None;
        self.focus = Focus::Setting;
        self.reset_blink();
        self.request_redraw();
    }

    fn checked_ink(&self, dark: bool, role: ColorRole, raw: &str) -> Result<Rgba, &'static str> {
        let color = parse_hex_rgb(raw).ok_or_else(|| t!("settings-color-invalid"))?;
        let p = self.scheme_palette(dark);
        let valid = match role {
            ColorRole::Background => {
                color.contrast(p.text) >= 4.5 && (color.luminance() < p.text.luminance()) == dark
            }
            ColorRole::Foreground => color.contrast(p.editor_bg) >= 4.5,
            ColorRole::Accent => color.contrast(p.editor_bg) >= 2.5,
        };
        valid
            .then_some(color)
            .ok_or_else(|| t!("settings-color-contrast"))
    }

    pub(in crate::app) fn drag_theme_ink(&mut self, part: PickerPart, rect: Rect, x: f32, y: f32) {
        let (Some(picker), Some((_, field))) =
            (&mut self.settings.color_picker, &mut self.settings.editing)
        else {
            return;
        };
        let u = ((x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
        match part {
            PickerPart::Plane => {
                picker.s = u;
                picker.v = 1.0 - ((y - rect.y) / rect.h.max(1.0)).clamp(0.0, 1.0);
            }
            PickerPart::Hue => picker.h = u * 360.0,
            _ => return,
        }
        field.set_text(&format_hex_rgb(picker.color()));
        self.preview_theme_ink(false);
    }

    /// Only update this window while dragging. The usual field commit publishes the final value.
    pub(in crate::app) fn preview_theme_ink(&mut self, typed: bool) {
        let Some((setting @ Setting::ThemePalette { dark }, field)) =
            self.settings.editing.as_ref()
        else {
            return;
        };
        let (setting, dark) = (*setting, *dark);
        let Some(role) = self.settings.color_picker.map(|p| p.role) else {
            return;
        };
        let checked = self.checked_ink(dark, role, field.text().trim());
        let Some(picker) = self.settings.color_picker.as_mut() else {
            return;
        };
        if typed && let Some(color) = parse_hex_rgb(field.text().trim()) {
            let (h, s, v, _) = rgba_to_hsv(color);
            if s > 0.0 {
                picker.h = h;
            }
            if v > 0.0 {
                picker.s = s;
            }
            picker.v = v;
        }
        self.settings.error = checked
            .as_ref()
            .err()
            .map(|message| (setting, (*message).to_owned()));
        if let Ok(color) = checked
            && picker.inks[role as usize] != Some(color)
        {
            picker.inks[role as usize] = Some(color);
            if self.palette.dark == dark {
                self.select_theme(dark);
            }
        }
        self.request_redraw();
    }

    pub(super) fn end_theme_picker(&mut self) {
        if self.settings.color_picker.take().is_some() {
            self.select_theme(self.palette.dark);
        }
    }

    /// A preset is a starting point. Leave the panel open for fine-tuning and Esc.
    pub(in crate::app) fn pick_theme_sample(&mut self, index: usize) {
        let Some(role) = self.settings.color_picker.map(|p| p.role) else {
            return;
        };
        let Some((Setting::ThemePalette { dark }, field)) = self.settings.editing.as_mut() else {
            return;
        };
        let Some(&rgb) = role.samples(*dark).get(index) else {
            return;
        };
        field.set_text(&format_hex_rgb(Rgba::hex(rgb)));
        self.focus = Focus::Setting;
        self.preview_theme_ink(true);
    }

    pub(in crate::app) fn reset_theme_ink(&mut self) {
        if let Some(picker) = self.settings.color_picker.as_mut() {
            let role = picker.role;
            picker.inks[role as usize] = None;
            self.select_theme(self.palette.dark);
            self.edit_theme_role(role);
        }
    }

    pub(in crate::app) fn select_palette_sample(&mut self, dark: bool, sample: PaletteSample) {
        self.settings.selected = Setting::ThemePalette { dark };
        self.store_theme_palette(dark, sample_inks(sample, dark));
    }

    pub(super) fn commit_theme_palette(&mut self, dark: bool) {
        if let Some(picker) = self.settings.color_picker
            && self.settings.error.is_none()
        {
            self.store_theme_palette(dark, picker.inks);
        }
    }

    fn store_theme_palette(&mut self, dark: bool, inks: Inks) {
        let preset = self.themes.select(self.configured_theme(dark), dark);
        let id = &preset.meta.id;
        let changed = self.saved_inks(id, dark) != inks;
        if changed {
            for (role, ink) in ColorRole::ALL.into_iter().zip(inks) {
                let name = key(id, dark, role);
                if let Some(color) = ink {
                    self.config.theme_colors.insert(name, format_hex_rgb(color));
                } else {
                    self.config.theme_colors.remove(&name);
                }
            }
        }
        self.finish_setting_edit();
        if changed {
            if self.palette.dark == dark {
                self.apply_theme(self.theme_choice);
            }
            self.save_config();
        }
    }
}

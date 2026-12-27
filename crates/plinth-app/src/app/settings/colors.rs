//! Theme-owned colorways. Older, manually edited colors remain selectable without
//! overwriting the colors supplied by a theme package.
use super::*;
use crate::layout::settings::themes::{ColorwayAction, ColorwayStrip};
use plinth_theme::{Palette, Rgba, ThemeOption, parse_hex_rgb};

const ROLES: [&str; 3] = ["background", "foreground", "accent"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum InkSlot {
    Active,
    Saved,
}

impl InkSlot {
    const fn from_saved(saved: bool) -> Self {
        if saved { Self::Saved } else { Self::Active }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum ColorwayStep {
    Previous,
    Next,
}

fn keys(id: &str, dark: bool, slot: InkSlot) -> [String; 3] {
    let mode = if dark { "dark" } else { "light" };
    let prefix = match slot {
        InkSlot::Saved => "saved.",
        InkSlot::Active => "",
    };
    ROLES.map(|role| format!("{id}.{mode}.{prefix}{role}"))
}

impl App {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn forget_theme_colors(&mut self, id: &str) {
        self.config
            .theme_colors
            .remove(&format!("{id}.saved.colorway"));
        for dark in [false, true] {
            for slot in [InkSlot::Active, InkSlot::Saved] {
                for key in keys(id, dark, slot) {
                    self.config.theme_colors.remove(&key);
                }
            }
        }
    }

    pub(super) fn has_theme_inks(&self, id: &str, saved: bool) -> bool {
        !self.config.theme_colors.is_empty()
            && [false, true].into_iter().any(|dark| {
                keys(id, dark, InkSlot::from_saved(saved))
                    .iter()
                    .any(|key| self.config.theme_colors.contains_key(key))
            })
    }

    // Archive overrides only on explicit selection, never on upgrade or hover.
    pub(super) fn set_saved_inks(&mut self, id: &str, restore: bool) {
        if !self.has_theme_inks(id, restore) {
            return;
        }
        // Manual colors can be partial. Preserve the underlying theme variant too,
        // including its gradient, so restoring a swatch restores the entire design.
        let key = format!("{id}.saved.colorway");
        if restore {
            if let Some(base) = self.config.theme_colors.remove(&key) {
                self.config.theme_colorways.insert(id.to_owned(), base);
            } else {
                self.config.theme_colorways.remove(id);
            }
        } else if let Some(base) = self.config.theme_colorways.get(id) {
            self.config.theme_colors.insert(key, base.clone());
        }
        for dark in [false, true] {
            for (from, to) in keys(id, dark, InkSlot::from_saved(restore))
                .into_iter()
                .zip(keys(id, dark, InkSlot::from_saved(!restore)))
            {
                if let Some(value) = self.config.theme_colors.remove(&from) {
                    self.config.theme_colors.insert(to, value);
                }
            }
        }
    }

    pub(super) fn colorway_strips(&self) -> [Option<ColorwayStrip>; 2] {
        if self.theme.preview.is_some() {
            return [None; 2];
        }
        let themes = [false, true].map(|dark| {
            self.theme
                .registry
                .select(self.configured_theme(dark), dark)
        });
        let shared = themes[0].meta.id == themes[1].meta.id;
        [false, true].map(|dark| {
            if shared && dark {
                return None;
            }
            let theme = &themes[dark as usize];
            let count = theme.options.labels(ThemeOption::Colorway).len();
            let customize = self.theme_tools_enabled() && (shared || self.palette.dark == dark);
            if count == 0 && !customize {
                return None;
            }
            let id = &theme.meta.id;
            Some(ColorwayStrip {
                presets: count + 1,
                saved: self.has_theme_inks(id, false) || self.has_theme_inks(id, true),
                customize,
                reset_accent: customize && self.configured_accent_color().is_some(),
            })
        })
    }

    pub(crate) fn selected_colorway(&self, theme: &plinth_theme::Theme) -> ColorwayAction {
        if self.has_theme_inks(&theme.meta.id, false) {
            return ColorwayAction::Saved;
        }
        ColorwayAction::Select(self.colorway_index(theme, false))
    }

    fn saved_base(&self, id: &str) -> Option<&String> {
        self.config
            .theme_colors
            .get(&format!("{id}.saved.colorway"))
    }

    pub(crate) fn colorway_index(&self, theme: &plinth_theme::Theme, saved: bool) -> usize {
        let id = &theme.meta.id;
        let selected = if saved && self.has_theme_inks(id, true) {
            self.saved_base(id)
        } else {
            self.config.theme_colorways.get(id)
        };
        theme
            .options
            .labels(ThemeOption::Colorway)
            .position(|label| Some(&label.id) == selected)
            .map_or(0, |i| i + 1)
    }

    // A shared theme owns one row (under Light) but previews the current appearance.
    pub(crate) fn colorway_scheme(
        &self,
        dark: bool,
    ) -> (std::sync::Arc<plinth_theme::Theme>, bool) {
        let theme = self
            .theme
            .registry
            .select(self.configured_theme(dark), dark);
        let scheme = if theme.meta.id == self.theme.active.meta.id {
            self.palette.dark
        } else {
            dark
        };
        (theme, scheme)
    }

    fn previewed_colorway(&self, id: &str) -> Option<ColorwayAction> {
        self.settings
            .colorway_preview
            .as_ref()
            .filter(|(theme, _)| theme == id)
            .map(|(_, action)| *action)
    }

    // Never change the user's light/dark choice just to preview the inactive theme.
    pub(in crate::app) fn preview_colorway(&mut self, part: Option<SettingsPart>) {
        let preview = match part {
            Some(SettingsPart::Colorway(
                dark,
                action @ (ColorwayAction::Select(_) | ColorwayAction::Saved),
            )) => {
                let (theme, _) = self.colorway_scheme(dark);
                (theme.meta.id == self.theme.active.meta.id
                    && self.selected_colorway(&theme) != action)
                    .then(|| (theme.meta.id.clone(), action))
            }
            _ => None,
        };
        if self.settings.colorway_preview != preview {
            self.settings.colorway_preview = preview;
            self.theme.preview_rev = self.theme.preview_rev.wrapping_add(1);
            self.select_theme(self.palette.dark);
            self.request_redraw();
        }
    }

    pub(in crate::app) fn step_colorway(&mut self, dark: bool, step: ColorwayStep) {
        let Some(strip) = self.colorway_strips()[dark as usize] else {
            return;
        };
        let theme = self
            .theme
            .registry
            .select(self.configured_theme(dark), dark);
        let current = match self.selected_colorway(&theme) {
            ColorwayAction::Select(i) => i,
            _ => strip.presets,
        };
        let next = match step {
            ColorwayStep::Next => (current + 1).min(strip.choices() - 1),
            ColorwayStep::Previous => current.saturating_sub(1),
        };
        if current != next {
            let action = if next == strip.presets {
                ColorwayAction::Saved
            } else {
                ColorwayAction::Select(next)
            };
            self.choose_colorway(dark, action);
        }
    }

    pub(in crate::app) fn choose_colorway(&mut self, dark: bool, action: ColorwayAction) {
        let Some(strip) = self.colorway_strips()[dark as usize] else {
            return;
        };
        self.settings.selected = Setting::ThemePalette { dark };
        let theme = self
            .theme
            .registry
            .select(self.configured_theme(dark), dark);
        let id = &theme.meta.id;
        match action {
            ColorwayAction::Select(i) if i < strip.presets => {
                return self.apply_theme_option(&theme, ThemeOption::Colorway, i);
            }
            ColorwayAction::Saved if strip.saved => self.set_saved_inks(id, true),
            ColorwayAction::Customize if strip.customize => return self.open_theme_palette(),
            ColorwayAction::ResetAccent if strip.reset_accent => {
                return self.set_accent_color(None);
            }
            _ => return,
        }
        self.apply_theme(self.theme.choice);
        self.save_config();
        self.request_redraw();
    }

    pub(in crate::app) fn preset_theme(&self, dark: bool) -> std::sync::Arc<plinth_theme::Theme> {
        let base = self
            .theme
            .registry
            .select(self.configured_theme(dark), dark);
        let colorway = match self.previewed_colorway(&base.meta.id) {
            Some(ColorwayAction::Select(0)) => None,
            Some(ColorwayAction::Select(i)) => base
                .options
                .labels(ThemeOption::Colorway)
                .nth(i - 1)
                .map(|label| &label.id),
            Some(ColorwayAction::Saved) => self.saved_base(&base.meta.id),
            _ => self.config.theme_colorways.get(&base.meta.id),
        };
        let rhythm = self.config.theme_rhythms.get(&base.meta.id);
        let group_values = self.theme_group_values(&base.meta.id);
        if colorway.is_none() && rhythm.is_none() && base.options.groups().is_empty() {
            base
        } else {
            std::sync::Arc::new(base.customized_with_groups(
                colorway.map(String::as_str),
                rhythm.map(String::as_str),
                (!group_values.is_empty()).then_some(&group_values),
            ))
        }
    }

    pub(crate) fn theme_group_values(
        &self,
        theme_id: &str,
    ) -> std::collections::BTreeMap<String, String> {
        let prefix = format!("{theme_id}.");
        self.config
            .theme_options
            .iter()
            .filter_map(|(k, v)| {
                let group_id = k.strip_prefix(&prefix)?;
                Some((group_id.to_owned(), v.clone()))
            })
            .collect()
    }

    pub(crate) fn saved_swatch(&self, id: &str, p: Palette) -> [Rgba; 3] {
        let names = keys(
            id,
            p.dark,
            InkSlot::from_saved(self.has_theme_inks(id, true)),
        );
        let defaults = [p.editor_bg, p.text, p.accent];
        std::array::from_fn(|i| {
            self.config
                .theme_colors
                .get(&names[i])
                .and_then(|s| parse_hex_rgb(s))
                .unwrap_or(defaults[i])
        })
    }

    pub(in crate::app) fn palette_for_preset(&self, id: &str, mut p: Palette) -> Palette {
        if self.theme.preview.is_some() {
            return p;
        }
        let dark = p.dark;
        let preview = self.previewed_colorway(id);
        let [background, foreground, accent] = if self.config.theme_colors.is_empty()
            || matches!(preview, Some(ColorwayAction::Select(_)))
        {
            [None; 3]
        } else {
            let archived = preview == Some(ColorwayAction::Saved) && self.has_theme_inks(id, true);
            keys(id, dark, InkSlot::from_saved(archived)).map(|key| {
                self.config
                    .theme_colors
                    .get(&key)
                    .and_then(|hex| parse_hex_rgb(hex))
            })
        };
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
}

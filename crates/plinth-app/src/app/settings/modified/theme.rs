//! Resolve dynamic rows once. Undo must address the original theme, even if
//! the user has selected a different theme in the meantime.
use super::*;

#[derive(Debug, Clone)]
pub(super) enum ThemeKey {
    Colorway(String),
    Rhythm(String),
    Group(String),
}

impl App {
    pub(super) fn modified_theme_key(&self, s: Setting) -> Option<ThemeKey> {
        match s {
            Setting::ThemePalette { dark } if !self.config.theme_colorways.is_empty() => {
                let theme = self
                    .theme
                    .registry
                    .select(self.configured_theme(dark), dark);
                Some(ThemeKey::Colorway(theme.meta.id.clone()))
            }
            Setting::ThemeOption(plinth_theme::ThemeOption::Rhythm) => {
                Some(ThemeKey::Rhythm(self.theme.active.meta.id.clone()))
            }
            Setting::ThemeGroup { index, .. } => {
                let theme = &self.theme.active;
                let group = theme.options.group(usize::from(index))?;
                Some(ThemeKey::Group(format!(
                    "{}.{}",
                    theme.meta.id, group.label.id
                )))
            }
            _ => None,
        }
    }
}

impl ThemeKey {
    pub(super) fn get<'a>(&self, c: &'a Config) -> Option<&'a String> {
        match self {
            Self::Colorway(id) => c.theme_colorways.get(id),
            Self::Rhythm(id) => c.theme_rhythms.get(id),
            Self::Group(id) => c.theme_options.get(id),
        }
    }
    pub(super) fn copy(&self, c: &Config, out: &mut Config) {
        let (id, map) = match self {
            Self::Colorway(id) => (id, &mut out.theme_colorways),
            Self::Rhythm(id) => (id, &mut out.theme_rhythms),
            Self::Group(id) => (id, &mut out.theme_options),
        };
        if let Some(value) = self.get(c) {
            map.insert(id.clone(), value.clone());
        } else {
            map.remove(id);
        }
    }
}

//! 外观页主题卡片画廊、插槽切换与自定义主题管理。

use std::sync::Arc;

use plinth_i18n::t;
use plinth_theme::{Scheme, Theme};

use super::*;
use crate::theme::registry::ThemeRegistry;

/// 外观设置页中展示的一张主题卡片。
#[derive(Debug, Clone)]
pub(crate) struct ThemeCardItem {
    pub id: String,
    pub name: String,
    pub theme: Arc<Theme>,
    pub dark: bool,
    pub custom: bool,
    pub custom_index: Option<usize>,
    pub selected: bool,
}

impl App {
    /// 当前主题画廊编辑的是深色槽位还是浅色槽位。
    pub(crate) fn theme_gallery_dark(&self) -> bool {
        match self.theme_choice {
            ThemeChoice::Light => false,
            ThemeChoice::Dark => true,
            ThemeChoice::Auto => self.settings.theme_slot_dark,
        }
    }

    /// 切换「跟随系统」模式下正在编辑的主题槽位（浅色或深色）。
    pub(crate) fn set_theme_gallery_slot(&mut self, dark: bool) {
        self.settings.theme_slot_dark = dark;
        self.request_redraw();
    }

    /// 返回当前槽位下可供选择的全部主题卡片（3 个内置主题 + 已安装的匹配主题）。
    pub(crate) fn theme_gallery_items(&self) -> Vec<ThemeCardItem> {
        let dark = self.theme_gallery_dark();
        let active_id = self
            .themes
            .select(self.configured_theme(dark), dark)
            .meta
            .id
            .clone();
        let builtins = ThemeRegistry::builtins(dark)
            .iter()
            .map(|theme| ThemeCardItem {
                id: theme.meta.id.clone(),
                name: theme.meta.name.clone(),
                theme: Arc::clone(theme),
                dark,
                custom: false,
                custom_index: None,
                selected: theme.meta.id == active_id,
            });
        let custom = self
            .themes
            .custom_entries(dark)
            .map(|(index, theme)| ThemeCardItem {
                id: theme.meta.id.clone(),
                name: theme.meta.name.clone(),
                theme: Arc::clone(theme),
                dark,
                custom: true,
                custom_index: Some(index),
                selected: theme.meta.id == active_id,
            });
        builtins.chain(custom).collect()
    }

    /// 选中画廊里的第 `index` 张主题卡片，仅写入当前编辑槽位而不篡改外观模式。
    pub(crate) fn select_theme_card(&mut self, index: usize) {
        let Some(item) = self.theme_gallery_items().into_iter().nth(index) else {
            return;
        };
        if item.dark {
            self.config.dark_theme = Some(item.id);
        } else {
            self.config.light_theme = Some(item.id);
        }
        self.apply_theme(self.theme_choice);
        self.save_config();
        if self.theme_choice == ThemeChoice::Auto && self.palette.dark != item.dark {
            self.flash(if item.dark {
                t!("settings-theme-used-when-dark", name = item.name)
            } else {
                t!("settings-theme-used-when-light", name = item.name)
            });
        }
        self.request_redraw();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn install_theme_file(&mut self, path: &std::path::Path) {
        self.finish_theme_install(
            crate::theme::registry::ensure_directory()
                .map_err(|e| e.to_string())
                .and_then(|root| crate::theme::install::local(path, &root)),
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn finish_theme_install(&mut self, result: Result<String, String>) {
        match result {
            Ok(id) => {
                self.reload_themes();
                if let Some(theme) = self.themes.find_custom(&id).cloned() {
                    match theme.meta.scheme {
                        Scheme::Auto => {
                            self.config.light_theme = Some(id.clone());
                            self.config.dark_theme = Some(id.clone());
                        }
                        Scheme::Light => {
                            self.config.light_theme = Some(id.clone());
                            if self.theme_choice == ThemeChoice::Auto {
                                self.settings.theme_slot_dark = false;
                            }
                        }
                        Scheme::Dark => {
                            self.config.dark_theme = Some(id.clone());
                            if self.theme_choice == ThemeChoice::Auto {
                                self.settings.theme_slot_dark = true;
                            }
                        }
                    }
                    self.apply_theme(self.theme_choice);
                    self.save_config();
                }
                self.notify(NoticeKind::Done, t!("settings-theme-installed", id = id));
            }
            Err(error) => self.notify(
                NoticeKind::Error,
                t!("settings-theme-install-failed", error = error),
            ),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn reveal_custom_theme(&mut self, custom_index: usize) {
        let Some(theme) = self.themes.custom_by_index(custom_index) else {
            return;
        };
        let result = plinth_config::files::themes_dir()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .map(|root| root.join(&theme.meta.id))
            .and_then(|path| crate::system::open_with_default_app(&path));
        if let Err(error) = result {
            self.flash(t!("settings-link-open-failed", error = error.to_string()));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn remove_custom_theme(&mut self, custom_index: usize) {
        let Some(id) = self
            .themes
            .custom_by_index(custom_index)
            .map(|theme| theme.meta.id.clone())
        else {
            return;
        };
        let result = plinth_config::files::themes_dir()
            .ok_or_else(|| "Theme directory not found.".to_owned())
            .and_then(|root| crate::theme::install::remove(&id, &root));
        match result {
            Ok(()) => {
                if self.config.light_theme.as_deref() == Some(id.as_str()) {
                    self.config.light_theme = None;
                }
                if self.config.dark_theme.as_deref() == Some(id.as_str()) {
                    self.config.dark_theme = None;
                }
                self.reload_themes();
                self.apply_theme(self.theme_choice);
                self.save_config();
                self.notify(NoticeKind::Done, t!("settings-theme-removed", id = id));
            }
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-theme-remove-failed", error = error),
                );
            }
        }
    }
}

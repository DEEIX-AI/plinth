//! 桌面端主题安装、替换、删除、定位与随机主题保存。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use plinth_i18n::t;
use plinth_theme::Scheme;

use crate::app::{AlertButton, App, MenuCommand, NoticeKind, Pick, UserEvent};

/// 主题文件与安装相关的领域事件。
#[derive(Debug)]
pub enum ThemeEvent {
    /// 用户主题目录有变化。
    FilesChanged,
    /// 确认框中确认用选中的本地主题包替换同 ID 的已安装主题。
    Replace(PathBuf, String),
    /// 校验确认时的主题仍对应同一个用户包，防止误删后来替换的主题。
    Remove(usize, Arc<plinth_theme::Theme>),
}

impl From<ThemeEvent> for UserEvent {
    fn from(event: ThemeEvent) -> Self {
        Self::Theme(event)
    }
}

impl App {
    pub(in crate::app) fn handle_theme_event(&mut self, event: ThemeEvent) {
        match event {
            ThemeEvent::FilesChanged => self.reload_themes(),
            ThemeEvent::Replace(path, id) => self.replace_theme_file(&path, &id),
            ThemeEvent::Remove(index, expected) => self.remove_custom_theme(index, &expected),
        }
    }

    /// 只导出当前主题的配色和样式。两个外观槽位可能指向不同主题，不能拼接它们。
    pub(in crate::app) fn active_theme_draft(&self) -> plinth_theme::ThemeDraft {
        let theme = &self.theme.active;
        // 保留本机工作室保存的 V2 声明。外部包仍按独立快照导出。
        let mut draft = theme
            .variant(self.palette.dark)
            .filter(|v| v.declared_styles.is_some())
            .and_then(|_| {
                self.theme
                    .registry
                    .saved_draft(&theme.meta.id, self.palette.dark)
            })
            .unwrap_or_else(|| plinth_theme::ThemeDraft::from_variants(theme, self.palette.dark));
        for variant in theme.light.iter().chain(&theme.dark) {
            let palette = self.palette_for_preset(&theme.meta.id, variant.palette);
            // 本地调色后，填充色和选区等派生值也要与正在显示的界面一致。
            if palette != variant.palette {
                draft.apply_palette(&palette);
                // 本地强调色可跨明暗模式使用。链接继承它时可能无法通过主题安装检查，
                // 仅为该变体补上可读的链接色，保留用户选择的强调色。
                if draft.link.color.is_none() && palette.accent.contrast(palette.editor_bg) < 4.5 {
                    let link = if palette.accent == palette.editor_bg {
                        palette.text
                    } else {
                        palette.accent.readable(palette.editor_bg, 4.6)
                    };
                    draft.link.color = Some(plinth_theme::format_color(link));
                }
            }
        }
        draft.select_variant(self.palette.dark);
        if self.active_theme_is_builtin() {
            let id = draft.id.clone();
            let name = t!(
                "settings-theme-palette-copy",
                name = theme.meta.name.as_str()
            );
            draft.name = name.clone();
            let mut n = 1;
            while self.theme.registry.find_custom(&draft.id).is_some() {
                n += 1;
                draft.id = format!("{id}-{n}");
                draft.name = format!("{name} {n}");
            }
        }
        draft
    }

    /// 与官网 share.ts 共用分享格式。主题只放在片段里，HTTP 请求只包含语言。
    pub(in crate::app) fn theme_builder_url(&self) -> Option<String> {
        use base64ct::{Base64UrlUnpadded, Encoding};

        let mut draft = self.active_theme_draft();
        // 旧版官网不识别双链按钮的样式和圆角。省略与内置值相同的字段，
        // 新版仍会解析出相同的外观，用户自定义的值也会保留。
        let defaults = plinth_theme::TypesetStyle::BUILTIN;
        if draft.wikilink.style == Some(defaults.wikilink_style) {
            draft.wikilink.style = None;
        }
        if draft.wikilink.radius == Some(defaults.wikilink_radius) {
            draft.wikilink.radius = None;
        }
        let payload =
            serde_json::json!({"d": u8::from(draft.dark), "t": draft.try_to_toml().ok()?});
        let bytes = payload.to_string();
        // 避免超过浏览器解码限制或系统启动命令的长度上限。
        if bytes.len() > 1024 * 1024 {
            return None;
        }
        let compressed = miniz_oxide::deflate::compress_to_vec(bytes.as_bytes(), 6);
        let locale = plinth_i18n::external_locale()
            .filter(|tag| tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            .unwrap_or_else(|| plinth_i18n::locale().tag().to_owned());
        let url = format!(
            "{}/theme-builder?lang={locale}#from=plinth&t=z.{}",
            env!("CARGO_PKG_HOMEPAGE"),
            Base64UrlUnpadded::encode_string(&compressed)
        );
        (url.len() <= 24 * 1024).then_some(url)
    }

    pub(in crate::app) fn export_active_theme(&mut self) {
        let draft = self.active_theme_draft();
        let source = match draft.try_to_toml() {
            Ok(source) => source,
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-theme-export-failed", error = error.to_string()),
                );
                return;
            }
        };
        self.pick(Pick::Desktop(crate::app::DesktopPick::ExportTheme(
            source.into(),
        )));
    }

    pub(in crate::app) fn finish_theme_export(&mut self, path: &Path, source: &str) {
        use plinth_backend::fs::{SaveOptions, save};
        let options = SaveOptions {
            create_new: true,
            ..Default::default()
        };
        match save(path, &options, |file| file.write_all(source.as_bytes())) {
            Ok(_) => self.notify(NoticeKind::Done, t!("settings-theme-exported").to_owned()),
            Err(error) => self.notify(
                NoticeKind::Error,
                t!("settings-theme-export-failed", error = error.to_string()),
            ),
        }
    }

    pub(in crate::app) fn can_reset_theme(&self) -> bool {
        let default = plinth_theme::DEFAULT_THEME_ID;
        self.theme.preview.is_some()
            || [false, true]
                .into_iter()
                .any(|dark| self.configured_theme(dark).is_some_and(|id| id != default))
            || self.config.ui_accent_color.is_some()
            || self.has_theme_inks(default, false)
            || self.has_theme_inks(default, true)
            || self.config.theme_colorways.contains_key(default)
            || self.config.theme_rhythms.contains_key(default)
    }

    pub(in crate::app) fn reset_default_theme(&mut self) {
        if !self.can_reset_theme() {
            return;
        }
        let default = plinth_theme::DEFAULT_THEME_ID;
        self.clear_theme_preview();
        self.config.light_theme = None;
        self.config.dark_theme = None;
        self.config.ui_accent_color = None;
        self.forget_theme_colors(default);
        self.config.theme_colorways.remove(default);
        self.config.theme_rhythms.remove(default);
        self.apply_theme(self.theme.choice);
        self.save_config();
        self.flash_done(t!("settings-theme-defaults-done"));
        self.request_redraw();
    }

    /// 从本机已安装字体构建随机主题生成器所需的候选列表。
    pub(crate) fn installed_font_candidates<'a>(
        &self,
        fonts: &'a [plinth_render::FontFamily],
    ) -> Vec<plinth_theme::FontCandidate<'a>> {
        use crate::font_library::advice::Advice;
        let library = self.link.shared.font_library.borrow();
        fonts
            .iter()
            .filter_map(|f| {
                Advice::installed(f, &library.tag_edits).candidate(f, &library.tag_edits)
            })
            .collect()
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "themes live in the local application configuration directory"
    )]
    /// 将当前随机主题草稿导出为 `theme.toml` 并安装到本地主题目录。
    pub(crate) fn save_theme_mix(&mut self) {
        use crate::theme::install::InstallError;

        let Some(recipe) = self.settings.theme_mixer.recipe.clone() else {
            return;
        };
        let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;
        let summary = recipe.summary(zh);
        let result = self
            .theme
            .registry
            .ensure_directory()
            .map_err(|e| InstallError::Io(e.to_string()))
            .and_then(|root| {
                let mut salt = (recipe.seed & 0xFFFF) as u32;
                let id = loop {
                    let candidate = format!("custom.mix-{salt:04x}");
                    if !root.join(&candidate).exists() {
                        break candidate;
                    }
                    salt = (salt + 1) & 0xFFFF;
                };
                let source = recipe.to_toml(&id, &summary.title);
                crate::theme::install::from_toml(&id, &source, &root)
            });
        match result {
            Ok(id) => {
                self.settings.theme_mixer.recipe = None;
                self.theme.preview = None;
                self.theme.preview_rev = self.theme.preview_rev.wrapping_add(1);
                self.reload_themes();
                self.activate_saved_draft(&id, &recipe.draft);
                self.notify(
                    NoticeKind::Done,
                    t!("settings-theme-mix-saved", name = summary.title),
                );
            }
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-theme-install-failed", error = error.message()),
                );
            }
        }
        self.request_redraw();
    }

    /// 自适应草稿同时绑定两种外观。手工创建的单色草稿只改变对应的槽位。
    pub(in crate::app) fn activate_saved_draft(
        &mut self,
        id: &str,
        draft: &plinth_theme::ThemeDraft,
    ) {
        if draft.is_adaptive() || draft.dark {
            self.config.dark_theme = Some(id.to_owned());
        }
        if draft.is_adaptive() || !draft.dark {
            self.config.light_theme = Some(id.to_owned());
        }
        self.apply_theme(self.theme.choice);
        self.save_config();
    }

    pub(in crate::app) fn install_theme_file(&mut self, path: &Path) {
        use crate::theme::install::InstallError;

        let result = self
            .theme
            .registry
            .ensure_directory()
            .map_err(|e| InstallError::Io(e.to_string()))
            .and_then(|root| crate::theme::install::local(path, &root));
        match result {
            Err(InstallError::AlreadyExists(id)) if self.window.handle.is_some() => {
                self.confirm_replace_theme(path, &id);
            }
            other => self.finish_theme_install(other, false),
        }
    }

    fn confirm_replace_theme(&mut self, path: &Path, id: &str) {
        let message = t!("settings-theme-replace-confirm", id = id);
        let detail = t!("settings-theme-replace-detail");
        let buttons = vec![
            AlertButton::destructive(t!("settings-theme-replace-button")),
            AlertButton::cancel(t!("common-cancel")),
        ];
        let path = path.to_path_buf();
        let id = id.to_owned();
        self.show_alert(&message, detail, buttons, None, move |index, _| {
            (index == 0).then(|| ThemeEvent::Replace(path.clone(), id.clone()).into())
        });
    }

    pub(in crate::app) fn replace_theme_file(&mut self, path: &Path, id: &str) {
        use crate::theme::install::InstallError;

        let result = self
            .theme
            .registry
            .ensure_directory()
            .map_err(|e| InstallError::Io(e.to_string()))
            .and_then(|root| crate::theme::install::local_replace(path, &root, id));
        self.finish_theme_install(result, true);
    }

    fn finish_theme_install(
        &mut self,
        result: Result<String, crate::theme::install::InstallError>,
        replaced: bool,
    ) {
        match result {
            Ok(id) => {
                self.reload_themes();
                if let Some(theme) = self.theme.registry.find_custom(&id).cloned() {
                    match theme.meta.scheme {
                        Scheme::Auto => {
                            self.config.light_theme = Some(id.clone());
                            self.config.dark_theme = Some(id.clone());
                        }
                        Scheme::Light => {
                            self.config.light_theme = Some(id.clone());
                        }
                        Scheme::Dark => {
                            self.config.dark_theme = Some(id.clone());
                        }
                    }
                    self.apply_theme(self.theme.choice);
                    self.save_config();
                }
                let notice = if replaced {
                    t!("settings-theme-replaced", id = id)
                } else {
                    t!("settings-theme-installed", id = id)
                };
                self.notify(NoticeKind::Done, notice);
                self.request_redraw();
            }
            Err(error) => self.notify(
                NoticeKind::Error,
                t!("settings-theme-install-failed", error = error.message()),
            ),
        }
    }

    pub(in crate::app) fn reveal_custom_theme(&mut self, custom_index: usize) {
        let Some(theme) = self.theme.registry.custom_by_index(custom_index) else {
            return;
        };
        let path = if self.theme.registry.is_user_theme_index(custom_index) {
            self.theme
                .registry
                .ensure_directory()
                .ok()
                .map(|root| root.join(&theme.meta.id))
        } else {
            self.extensions.effective_dir()
        };
        let result = path
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .and_then(|path| crate::system::open_with_default_app(&path));
        if let Err(error) = result {
            self.flash(t!("settings-link-open-failed", error = error.to_string()));
        }
    }

    pub(in crate::app) fn confirm_remove_theme(&mut self, index: usize) {
        if !self.theme.registry.is_user_theme_index(index) {
            return;
        }
        let Some(theme) = self.theme.registry.custom_by_index(index).cloned() else {
            return;
        };
        let name = self.menu_label(MenuCommand::ThemeCustom(index)).title;
        let message = t!("settings-theme-delete-confirm", name = name);
        let detail = t!("settings-theme-delete-detail", id = theme.meta.id.as_str());
        let buttons = vec![
            AlertButton::destructive(t!("settings-theme-remove")),
            AlertButton::cancel(t!("common-cancel")),
        ];
        self.show_alert(&message, &detail, buttons, None, move |button, _| {
            (button == 0).then(|| ThemeEvent::Remove(index, Arc::clone(&theme)).into())
        });
    }

    pub(in crate::app) fn remove_custom_theme(
        &mut self,
        index: usize,
        expected: &Arc<plinth_theme::Theme>,
    ) {
        let id = &expected.meta.id;
        match self.theme.registry.remove_user_theme(index, expected) {
            Ok(()) => {
                if self.config.light_theme.as_deref() == Some(id.as_str()) {
                    self.config.light_theme = None;
                }
                if self.config.dark_theme.as_deref() == Some(id.as_str()) {
                    self.config.dark_theme = None;
                }
                self.forget_theme_colors(id);
                self.config.theme_colorways.remove(id);
                self.config.theme_rhythms.remove(id);
                let prefix = format!("{id}.");
                self.config
                    .theme_options
                    .retain(|key, _| !key.starts_with(&prefix));
                self.apply_theme(self.theme.choice);
                self.save_config();
                self.notify(NoticeKind::Done, t!("settings-theme-removed", id = id));
            }
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-theme-remove-failed", error = error.message()),
                );
            }
        }
    }
}

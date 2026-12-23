//! 外观页主题选择、随机主题预览与自定义主题管理。

use std::sync::Arc;

use plinth_i18n::t;
#[cfg(not(target_arch = "wasm32"))]
use plinth_theme::Scheme;
use plinth_theme::{ThemeLocks, ThemeOption, ThemeRecipe};

use super::*;
use crate::theme::registry::ThemeRegistry;

/// 主题安装来源选择。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeInstallSource {
    /// 打开主题目录浏览更多主题。
    Catalog,
    /// 选择本机主题文件安装。
    LocalFile,
}

/// 主题文件与安装相关的领域事件。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub enum ThemeEvent {
    /// 用户主题目录有变化。
    FilesChanged,
    /// 选择安装主题的来源。
    Source(ThemeInstallSource),
    /// 确认框中确认用选中的本地主题包替换同 ID 的已安装主题。
    Replace(PathBuf),
    /// 校验确认时的主题仍对应同一个用户包，防止误删后来替换的主题。
    Remove(usize, Arc<plinth_theme::Theme>),
}

#[cfg(not(target_arch = "wasm32"))]
impl From<ThemeEvent> for UserEvent {
    fn from(event: ThemeEvent) -> Self {
        Self::Theme(event)
    }
}

/// 旧中文名仅供搜索。所有语言统一显示主题清单中的名称。
fn builtin_search_alias(id: &str) -> Option<&'static str> {
    match id {
        plinth_theme::DEFAULT_THEME_ID => Some("默认"),
        "plinth.github" => Some("尺规"),
        "plinth.newsprint" => Some("活字"),
        "plinth.pastel" => Some("云笺"),
        "plinth.ignorance" => Some("书斋"),
        _ => None,
    }
}

/// 外观设置页「随机主题」的临时预览状态。
#[derive(Debug, Default)]
pub(crate) struct ThemeMixerState {
    pub recipe: Option<ThemeRecipe>,
    pub seed: u64,
}

impl App {
    /// 返回用户显式覆盖的强调色；临时随机主题预览期间不覆盖主题自身的配色。
    pub(crate) fn configured_accent_color(&self) -> Option<plinth_theme::Rgba> {
        if self.theme_preview.is_some() {
            return None;
        }
        self.config
            .ui_accent_color
            .as_deref()
            .and_then(plinth_theme::parse_hex_rgb)
    }

    /// 设置自定义强调色（`None` 表示自动跟随当前主题）并写回配置。
    pub(in crate::app) fn set_accent_color(&mut self, hex: Option<String>) {
        self.config.ui_accent_color = hex
            .as_deref()
            .and_then(plinth_theme::parse_hex_rgb)
            .map(plinth_theme::format_hex_rgb);
        self.select_theme(self.palette.dark);
        self.save_config();
        self.request_redraw();
    }

    /// 当前生效主题的选项。菜单索引 0 保留给主题默认值。
    pub(crate) fn theme_option_index(&self, kind: ThemeOption) -> usize {
        let options = match kind {
            ThemeOption::Colorway => &self.config.theme_colorways,
            ThemeOption::Rhythm => &self.config.theme_rhythms,
        };
        let theme = &self.active_theme;
        options
            .get(&theme.meta.id)
            .and_then(|id| theme.options.labels(kind).position(|label| &label.id == id))
            .map_or(0, |i| i + 1)
    }

    pub(crate) fn theme_option_name(&self, kind: ThemeOption, index: usize) -> &str {
        let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;
        let options = &self.active_theme.options;
        let choice = match (index, kind) {
            (0, ThemeOption::Colorway) => options.base_colorway.as_ref(),
            (0, ThemeOption::Rhythm) => None,
            (i, _) => options.labels(kind).nth(i - 1),
        };
        choice.map_or(t!("settings-theme-option-default"), |label| {
            label.display_name(zh)
        })
    }

    /// 重载清单或切换外观后，旧菜单中的下标可能已经指向另一项。
    pub(in crate::app) fn select_theme_option(
        &mut self,
        kind: ThemeOption,
        index: usize,
        rev: u64,
    ) {
        if self.theme_rev != rev || self.theme_preview.is_some() {
            return;
        }
        self.apply_theme_option(&self.active_theme.clone(), kind, index);
    }

    pub(super) fn apply_theme_option(
        &mut self,
        theme: &plinth_theme::Theme,
        kind: ThemeOption,
        index: usize,
    ) {
        let id = &theme.meta.id;
        let choice = if index == 0 {
            None
        } else if let Some(label) = theme.options.labels(kind).nth(index - 1) {
            Some(label.id.clone())
        } else {
            return;
        };
        let options = match kind {
            ThemeOption::Colorway => {
                self.set_saved_inks(id, false);
                &mut self.config.theme_colorways
            }
            ThemeOption::Rhythm => &mut self.config.theme_rhythms,
        };
        if let Some(choice) = choice {
            options.insert(id.clone(), choice);
        } else {
            options.remove(id);
        }
        self.apply_theme(self.theme_choice);
        self.save_config();
        self.request_redraw();
    }

    pub(crate) fn theme_group_title(&self, index: u8) -> &str {
        let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;
        self.active_theme
            .options
            .group(usize::from(index))
            .map_or(t!("settings-theme-option"), |g| g.label.display_name(zh))
    }

    pub(crate) fn theme_group_bool(&self, index: u8) -> bool {
        let Some(group) = self.active_theme.options.group(usize::from(index)) else {
            return false;
        };
        let plinth_theme::ThemeOptionGroupKind::Toggle { default, .. } = &group.kind else {
            return false;
        };
        let key = format!("{}.{}", self.active_theme.meta.id, group.label.id);
        match self.config.theme_options.get(&key).map(String::as_str) {
            Some("true") => true,
            Some("false") => false,
            _ => *default,
        }
    }

    pub(in crate::app) fn toggle_theme_group(&mut self, index: u8) {
        if self.theme_preview.is_some() {
            return;
        }
        let Some(group) = self.active_theme.options.group(usize::from(index)) else {
            return;
        };
        let plinth_theme::ThemeOptionGroupKind::Toggle { default, .. } = &group.kind else {
            return;
        };
        let next = !self.theme_group_bool(index);
        let key = format!("{}.{}", self.active_theme.meta.id, group.label.id);
        if next == *default {
            self.config.theme_options.remove(&key);
        } else {
            self.config
                .theme_options
                .insert(key, if next { "true" } else { "false" }.to_owned());
        }
        self.apply_theme(self.theme_choice);
        self.save_config();
        self.request_redraw();
    }

    pub(crate) fn theme_group_choice_count(&self, index: u8) -> usize {
        let Some(group) = self.active_theme.options.group(usize::from(index)) else {
            return 0;
        };
        match &group.kind {
            plinth_theme::ThemeOptionGroupKind::Select {
                default_id,
                choices,
            } => usize::from(default_id.is_none()) + choices.len(),
            plinth_theme::ThemeOptionGroupKind::Toggle { .. } => 0,
        }
    }

    pub(crate) fn theme_group_choice_index(&self, index: u8) -> usize {
        let Some(group) = self.active_theme.options.group(usize::from(index)) else {
            return 0;
        };
        let plinth_theme::ThemeOptionGroupKind::Select {
            default_id,
            choices,
        } = &group.kind
        else {
            return 0;
        };
        let key = format!("{}.{}", self.active_theme.meta.id, group.label.id);
        let current = match self.config.theme_options.get(&key).map(String::as_str) {
            Some("") => None,
            Some(id) => Some(id),
            None => default_id.as_deref(),
        };
        let offset = usize::from(default_id.is_none());
        match current.and_then(|id| choices.iter().position(|c| c.label.id == id)) {
            Some(i) => offset + i,
            None => 0,
        }
    }

    pub(crate) fn theme_group_choice_name(&self, index: u8, choice_index: usize) -> &str {
        let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;
        let Some(group) = self.active_theme.options.group(usize::from(index)) else {
            return "";
        };
        let plinth_theme::ThemeOptionGroupKind::Select {
            default_id,
            choices,
        } = &group.kind
        else {
            return "";
        };
        if default_id.is_none() {
            if choice_index == 0 {
                return t!("settings-theme-option-default");
            }
            choices
                .get(choice_index - 1)
                .map_or("", |c| c.label.display_name(zh))
        } else {
            choices
                .get(choice_index)
                .map_or("", |c| c.label.display_name(zh))
        }
    }

    pub(in crate::app) fn select_theme_group_choice(
        &mut self,
        index: u8,
        choice_index: usize,
        rev: u64,
    ) {
        if self.theme_rev != rev || self.theme_preview.is_some() {
            return;
        }
        let Some(group) = self.active_theme.options.group(usize::from(index)) else {
            return;
        };
        let plinth_theme::ThemeOptionGroupKind::Select {
            default_id,
            choices,
        } = &group.kind
        else {
            return;
        };
        let key = format!("{}.{}", self.active_theme.meta.id, group.label.id);
        let selected = if default_id.is_none() {
            if choice_index == 0 {
                None
            } else if let Some(c) = choices.get(choice_index - 1) {
                Some(c.label.id.clone())
            } else {
                return;
            }
        } else if let Some(c) = choices.get(choice_index) {
            if Some(c.label.id.as_str()) == default_id.as_deref() {
                None
            } else {
                Some(c.label.id.clone())
            }
        } else {
            return;
        };
        if let Some(value) = selected {
            self.config.theme_options.insert(key, value);
        } else {
            self.config.theme_options.remove(&key);
        }
        self.apply_theme(self.theme_choice);
        self.save_config();
        self.request_redraw();
    }

    /// 若当前激活主题存在可编辑的 `theme.toml`（用户主题目录或已启用扩展主题），返回其安全路径。
    pub(crate) fn active_theme_source_path(&self) -> Option<std::path::PathBuf> {
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.theme_preview.is_some() {
                return None;
            }
            let id = &self.active_theme.meta.id;
            self.themes
                .user_theme_toml_path(id)
                .or_else(|| self.extensions.theme_sources.get(id).cloned())
        }
    }

    /// 在 Plinth 编辑器中直接打开当前激活主题的 `theme.toml`。
    pub(in crate::app) fn edit_active_theme_file(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = self.active_theme_source_path() {
            self.open_file_from_settings(path);
        }
    }

    /// 返回「浅色主题 / 深色主题」下拉框当前展示的名称。
    pub(crate) fn theme_dropdown_label(&self, dark: bool) -> String {
        if let Some(recipe) = &self.settings.theme_mixer.recipe
            && (recipe.draft.is_adaptive() || recipe.dark == dark)
        {
            let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;
            let title = recipe.summary(zh).title;
            return format!("{title} · {}", t!("settings-theme-mix-previewing"));
        }
        self.themes
            .select(self.configured_theme(dark), dark)
            .meta
            .name
            .clone()
    }

    /// 若当前槽位选用的是已安装的自定义主题，返回它在 `ThemeRegistry::custom` 中的索引。
    pub(crate) fn active_custom_theme_index(&self, dark: bool) -> Option<usize> {
        let active_id = self
            .themes
            .select(self.configured_theme(dark), dark)
            .meta
            .id
            .clone();
        self.themes
            .custom_entries(dark)
            .find(|(_, theme)| theme.meta.id == active_id)
            .map(|(index, _)| index)
    }

    /// 选择内建主题（`dark` 为槽位极性，`index` 为内置列表下标）。
    pub(crate) fn select_builtin_theme(&mut self, dark: bool, index: usize) {
        let Some(theme) = ThemeRegistry::builtins().get(index) else {
            return;
        };
        self.apply_selected_theme_id(dark, theme.meta.id.clone(), theme.meta.name.clone());
    }

    /// 选择自定义主题（`dark` 为槽位极性，`custom_index` 指向 `ThemeRegistry::custom`）。
    pub(crate) fn select_custom_theme(&mut self, dark: bool, custom_index: usize) {
        let Some(theme) = self.themes.custom_by_index(custom_index) else {
            return;
        };
        self.apply_selected_theme_id(dark, theme.meta.id.clone(), theme.meta.name.clone());
    }

    fn apply_selected_theme_id(&mut self, dark: bool, id: String, name: String) {
        self.clear_theme_preview();
        if dark {
            self.config.dark_theme = Some(id);
        } else {
            self.config.light_theme = Some(id);
        }
        self.apply_theme(self.theme_choice);
        self.save_config();
        if self.theme_choice == ThemeChoice::Auto && self.palette.dark != dark {
            self.flash(if dark {
                t!("settings-theme-used-when-dark", name = name)
            } else {
                t!("settings-theme-used-when-light", name = name)
            });
        }
        self.request_redraw();
    }

    /// 从本机已安装字体构建随机主题生成器所需的候选列表。
    #[cfg(not(target_arch = "wasm32"))]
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

    /// 生成一套明暗自适应主题并实时预览，允许连续重复点击直接切换到下一套。
    pub(crate) fn shuffle_theme_mix(&mut self) {
        let dark = self.palette.dark;
        let next_seed = self.next_theme_mix_seed();
        #[cfg(not(target_arch = "wasm32"))]
        let installed_owned = plinth_render::installed_fonts();
        let candidates: Vec<plinth_theme::FontCandidate<'_>> = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.installed_font_candidates(&installed_owned)
            }
            #[cfg(target_arch = "wasm32")]
            {
                Vec::new()
            }
        };
        let recipe = plinth_theme::generator::randomize_with_candidates(
            next_seed,
            dark,
            &ThemeLocks::default(),
            self.settings.theme_mixer.recipe.as_ref(),
            &candidates,
        );
        let theme = Arc::new(recipe.build_theme());
        self.settings.theme_mixer.recipe = Some(recipe);
        self.theme_preview = Some(theme);
        self.theme_preview_rev = self.theme_preview_rev.wrapping_add(1);
        self.set_theme(if self.palette.dark {
            winit::window::Theme::Dark
        } else {
            winit::window::Theme::Light
        });
        self.request_redraw();
    }

    /// 放弃随机主题草稿并还原到当前已保存的主题。
    pub(crate) fn reset_theme_mix(&mut self) {
        self.clear_theme_preview();
        self.request_redraw();
    }

    /// 清除任何临时随机预览主题；若原本处于预览状态则恢复对应已选主题。
    pub(crate) fn clear_theme_preview(&mut self) {
        self.settings.theme_mixer.recipe = None;
        if self.theme_preview.take().is_some() {
            self.theme_preview_rev = self.theme_preview_rev.wrapping_add(1);
            self.apply_theme(self.theme_choice);
        }
    }

    pub(super) fn next_theme_mix_seed(&mut self) -> u64 {
        let state = &mut self.settings.theme_mixer.seed;
        if *state == 0 {
            #[cfg(not(target_arch = "wasm32"))]
            let entropy = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x517C_C1B7_2722_0A95, |d| d.as_nanos() as u64);
            #[cfg(target_arch = "wasm32")]
            let entropy = 0x517C_C1B7_2722_0A95_u64;
            *state = entropy ^ 0x9E37_79B9_7F4A_7C15;
        } else {
            *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        }
        *state
    }

    #[cfg(not(target_arch = "wasm32"))]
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
            .themes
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
                self.theme_preview = None;
                self.theme_preview_rev = self.theme_preview_rev.wrapping_add(1);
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
    #[cfg(not(target_arch = "wasm32"))]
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
        self.apply_theme(self.theme_choice);
        self.save_config();
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn save_theme_mix(&mut self) {}

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn install_theme_file(&mut self, path: &std::path::Path) {
        use crate::theme::install::InstallError;

        let result = self
            .themes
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

    #[cfg(not(target_arch = "wasm32"))]
    fn confirm_replace_theme(&mut self, path: &std::path::Path, id: &str) {
        use crate::app::AlertButton;

        let message = t!("settings-theme-replace-confirm", id = id);
        let detail = t!("settings-theme-replace-detail");
        let buttons = vec![
            AlertButton::destructive(t!("settings-theme-replace-button")),
            AlertButton::cancel(t!("common-cancel")),
        ];
        let path = path.to_path_buf();
        self.show_alert(&message, detail, buttons, None, move |index, _| {
            (index == 0).then(|| ThemeEvent::Replace(path.clone()).into())
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn replace_theme_file(&mut self, path: &std::path::Path) {
        use crate::theme::install::InstallError;

        let result = self
            .themes
            .ensure_directory()
            .map_err(|e| InstallError::Io(e.to_string()))
            .and_then(|root| crate::theme::install::local_replace(path, &root));
        self.finish_theme_install(result, true);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn finish_theme_install(
        &mut self,
        result: Result<String, crate::theme::install::InstallError>,
        replaced: bool,
    ) {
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
                        }
                        Scheme::Dark => {
                            self.config.dark_theme = Some(id.clone());
                        }
                    }
                    self.apply_theme(self.theme_choice);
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

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn reveal_custom_theme(&mut self, custom_index: usize) {
        let Some(theme) = self.themes.custom_by_index(custom_index) else {
            return;
        };
        let path = if self.themes.is_user_theme_index(custom_index) {
            self.themes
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

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn confirm_remove_theme(&mut self, index: usize) {
        use crate::app::{AlertButton, MenuCommand};
        if !self.themes.is_user_theme_index(index) {
            return;
        }
        let Some(theme) = self.themes.custom_by_index(index).cloned() else {
            return;
        };
        let name = self.menu_label(MenuCommand::ThemeCustom(index)).title;
        let message = t!("settings-theme-delete-confirm", name = name);
        let detail = t!("settings-theme-delete-detail", id = theme.meta.id.as_str());
        let buttons = vec![
            AlertButton::cancel(t!("common-cancel")),
            AlertButton::destructive(t!("settings-theme-remove")),
        ];
        self.show_alert(&message, &detail, buttons, None, move |button, _| {
            (button == 1).then(|| ThemeEvent::Remove(index, Arc::clone(&theme)).into())
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn remove_custom_theme(
        &mut self,
        index: usize,
        expected: &Arc<plinth_theme::Theme>,
    ) {
        let id = &expected.meta.id;
        match self.themes.remove_user_theme(index, expected) {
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
                self.apply_theme(self.theme_choice);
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

    /// Opens the quick-picker listing all installed built-in and custom themes.
    pub(in crate::app) fn open_theme_picker(&mut self) {
        use crate::app::workspace::picker::ThemePickerRow;

        let mut rows = Vec::new();
        let dark = self.palette.dark;
        for (index, theme) in ThemeRegistry::builtins().iter().enumerate() {
            rows.push(ThemePickerRow {
                dark,
                custom_index: None,
                builtin_index: Some(index),
                id: theme.meta.id.clone(),
                name: theme.meta.name.clone(),
            });
        }
        for dark in [self.palette.dark, !self.palette.dark] {
            let mut customs: Vec<(usize, String, String)> = self
                .themes
                .custom_entries(dark)
                .map(|(index, theme)| (index, theme.meta.id.clone(), theme.meta.name.clone()))
                .collect();
            customs.sort_by_key(|a| a.2.to_lowercase());
            for (index, id, name) in customs {
                rows.push(ThemePickerRow {
                    dark,
                    custom_index: Some(index),
                    builtin_index: None,
                    id,
                    name,
                });
            }
        }
        self.enter_picker(crate::app::workspace::picker::PickerMode::Themes(rows));
        self.picker_refresh();
        if let Some(at) = self.overlays.picker.hits.iter().position(|&hit| {
            self.overlays
                .picker
                .theme_rows()
                .get(hit)
                .is_some_and(|row| {
                    row.dark == self.palette.dark && self.theme_picker_is_active(row)
                })
        }) {
            self.overlays.picker.selected = at;
        }
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    /// Re-filters the installed theme picker rows against the current search query.
    pub(in crate::app) fn theme_picker_refresh(&mut self) {
        use crate::app::input::palette::{needle, rate};

        let query = needle(self.overlays.picker.input.text());
        if query.is_empty() {
            self.overlays.picker.hits = (0..self.overlays.picker.theme_rows().len()).collect();
        } else {
            let mut ranked: Vec<_> = self
                .overlays
                .picker
                .theme_rows()
                .iter()
                .enumerate()
                .filter_map(|(index, row)| {
                    let alias = row
                        .builtin_index
                        .and_then(|_| builtin_search_alias(&row.id));
                    let best = [row.name.as_str(), row.id.as_str()]
                        .into_iter()
                        .chain(alias)
                        .filter_map(|text| rate(&query, text))
                        .min()?;
                    Some((best, index))
                })
                .collect();
            ranked.sort_by_key(|&(score, index)| (score, index));
            self.overlays.picker.hits = ranked.into_iter().map(|(_, index)| index).collect();
        }
        if self.overlays.picker.hits.is_empty() {
            self.overlays.picker.selected = 0;
        } else {
            self.overlays.picker.selected = self
                .overlays
                .picker
                .selected
                .min(self.overlays.picker.hits.len() - 1);
        }
        self.overlays.picker.scroll = 0.0;
    }

    /// Character indices in the visible theme row's name matched by the picker query.
    pub(crate) fn theme_matched(&self, visible_index: usize) -> Vec<usize> {
        use crate::app::input::palette::{matched, needle};

        let Some(&hit) = self.overlays.picker.hits.get(visible_index) else {
            return Vec::new();
        };
        let Some(row) = self.overlays.picker.theme_rows().get(hit) else {
            return Vec::new();
        };
        matched(&needle(self.overlays.picker.input.text()), &row.name)
    }

    /// Returns whether `row` is currently selected for its light/dark polarity.
    pub(crate) fn theme_picker_is_active(
        &self,
        row: &crate::app::workspace::picker::ThemePickerRow,
    ) -> bool {
        if row.custom_index.is_some() {
            return self.active_custom_theme_index(row.dark) == row.custom_index;
        }
        if self.active_custom_theme_index(row.dark).is_some() {
            return false;
        }
        row.id
            == self
                .themes
                .select(self.configured_theme(row.dark), row.dark)
                .meta
                .id
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn handle_theme_event(&mut self, event: ThemeEvent) {
        match event {
            ThemeEvent::FilesChanged => self.reload_themes(),
            ThemeEvent::Source(ThemeInstallSource::Catalog) => {
                self.open_catalog_category(crate::app::CatalogView::Themes);
            }
            ThemeEvent::Source(ThemeInstallSource::LocalFile) => {
                self.pick(crate::app::Pick::InstallTheme);
            }
            ThemeEvent::Replace(path) => self.replace_theme_file(&path),
            ThemeEvent::Remove(index, expected) => self.remove_custom_theme(index, &expected),
        }
    }

    /// Applies the selected theme row and closes the quick-picker.
    pub(in crate::app) fn theme_picker_accept(&mut self) {
        let row = self
            .overlays
            .picker
            .hits
            .get(self.overlays.picker.selected)
            .copied()
            .and_then(|hit| self.overlays.picker.theme_rows().get(hit))
            .cloned();
        self.close_picker();
        let Some(row) = row else {
            return;
        };
        if let Some(index) = row.custom_index {
            self.select_custom_theme(row.dark, index);
        } else if let Some(index) = row.builtin_index {
            self.select_builtin_theme(row.dark, index);
        }
    }
}

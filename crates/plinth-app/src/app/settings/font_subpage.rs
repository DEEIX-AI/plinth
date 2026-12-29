//! 外观页「字体」二级页面（主字体与有序降级链、自定义入口、已安装字库筛选与搜索）。

use plinth_i18n::t;
use plinth_render::{FontFamily, find_installed_family, installed_fonts};
use std::sync::Arc;

use super::fields::font_error;
use crate::app::{App, Focus};
use crate::field::TextField;
use crate::layout::Setting;

/// 单条字体链最多允许的配置项数（与用户心智一致且防止配置无限增长）。
pub const MAX_FONT_CHAIN: usize = 16;

mod catalog;
mod online;
use crate::app::SettingsDrag;
use crate::font_library::{
    PACKAGES,
    advice::{Advice, TagEdits},
};
pub use catalog::{FontFacet, FontFilter, missing_count};
use catalog::{FontFilters, Profile};
pub use online::FontTab;
#[cfg(not(target_arch = "wasm32"))]
use plinth_theme::font_catalog::FontTag;

/// 限制每行并排比较的样本，避免粘贴全文时对整个字库重复排版。
pub const SAMPLE_LIMIT: usize = 64;

#[derive(Debug, PartialEq, Eq)]
struct FilteredCatalogKey {
    tab: FontTab,
    query: String,
    sample: String,
    show_charset: bool,
    filters: Vec<FontFilter>,
}

#[derive(Debug)]
struct FilteredCatalogCache {
    key: FilteredCatalogKey,
    indices: Vec<usize>,
}

/// 字体二级页面状态（位于 `02 · 外观` 或「主题工作室」内下钻，按 `Esc` 或点击 `<` 返回按钮恢复）。
#[derive(Debug)]
pub struct FontSubpageState {
    pub setting: Setting,
    /// 若从「主题工作室」进入，则为 9 个字体槽位下标 (`0..9`)。
    pub studio_slot: Option<usize>,
    /// 从主题工作室进入时暂存的工作室完整状态，返回时无损恢复。
    pub return_studio: Option<Box<super::theme_studio::ThemeStudioState>>,
    pub return_scroll: f32,
    pub return_selected: Option<Setting>,
    pub search: TextField,
    pub sample: TextField,
    /// 字体链、筛选面板和字库各自保持滚动位置。
    pub chain_scroll: f32,
    pub tab: FontTab,
    pub filters: FontFilters,
    pub show_filters: bool,
    pub panel_scroll: f32,
    pub import_note: Option<String>,
    pub profiles: Vec<Profile>,
    online_profiles: Vec<Profile>,
    /// 行、标签和筛选结果都引用同一份字库。后台扫描会在通知界面前更新全局字库。
    pub(crate) installed: Arc<[FontFamily]>,
    pub(crate) refresh_request: Option<u64>,
    downloaded_drawn: bool,
    filtered_cache: std::cell::RefCell<Option<FilteredCatalogCache>>,
    pub custom_error: Option<String>,
}

impl FontSubpageState {
    pub fn new(
        setting: Setting,
        return_scroll: f32,
        return_selected: Option<Setting>,
        edits: &TagEdits,
    ) -> Self {
        let mut filters = FontFilters::default();
        if matches!(setting, Setting::CodeFont | Setting::TerminalFont) {
            filters.toggle(FontFilter::Monospace);
        }
        let installed = installed_fonts();
        Self {
            setting,
            studio_slot: None,
            return_studio: None,
            return_scroll,
            return_selected,
            search: TextField::with_text("", false),
            tab: FontTab::Local,
            filters,
            show_filters: false,
            panel_scroll: 0.,
            chain_scroll: 0.,
            import_note: None,
            sample: TextField::with_text("", false),
            profiles: Self::profiles(&installed, setting, edits),
            online_profiles: Self::package_profiles(setting, edits),
            installed,
            refresh_request: None,
            downloaded_drawn: false,
            filtered_cache: std::cell::RefCell::new(None),
            custom_error: None,
        }
    }

    /// 从主题工作室的某一个字体槽位（`0..9`）打开复用的字体选择二级页面。
    pub fn new_for_studio(
        slot: usize,
        studio: Box<super::theme_studio::ThemeStudioState>,
        return_scroll: f32,
        edits: &TagEdits,
    ) -> Self {
        let setting = studio_slot_setting(slot);
        let mut sub = Self::new(setting, return_scroll, Some(Setting::ThemeStudio), edits);
        sub.studio_slot = Some(slot);
        sub.return_studio = Some(studio);
        if slot == 7 {
            sub.filters = FontFilters::default();
        }
        sub
    }

    fn profiles(installed: &[FontFamily], setting: Setting, edits: &TagEdits) -> Vec<Profile> {
        installed
            .iter()
            .map(|font| Profile::new(font, setting, edits))
            .collect()
    }

    fn package_profiles(setting: Setting, edits: &TagEdits) -> Vec<Profile> {
        PACKAGES
            .iter()
            .map(|p| Profile::from_advice(p.tags.to_vec(), Advice::package(p, edits), setting))
            .collect()
    }

    fn rebuild_profiles(&mut self, edits: &TagEdits) {
        self.replace_catalog(installed_fonts(), edits);
    }

    fn replace_catalog(&mut self, installed: Arc<[FontFamily]>, edits: &TagEdits) {
        self.profiles = Self::profiles(&installed, self.setting, edits);
        self.installed = installed;
        self.online_profiles = Self::package_profiles(self.setting, edits);
        self.downloaded_drawn = false;
        *self.filtered_cache.get_mut() = None;
    }

    pub(crate) fn mark_catalog_drawn(&mut self) {
        self.downloaded_drawn = self.tab == FontTab::Downloaded && self.refresh_request.is_none();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn removal_target(&self, index: usize) -> Option<&FontFamily> {
        // 刷新已结束但新一帧还没画出时，命中区仍可能指向上一份字库的行号。
        if self.tab != FontTab::Downloaded
            || self.refresh_request.is_some()
            || !self.downloaded_drawn
        {
            return None;
        }
        self.installed.get(index)
    }

    fn installed_index(&self, name: &str) -> Option<usize> {
        if name.trim().starts_with('.') {
            return None;
        }
        self.installed
            .iter()
            .position(|font| font.matches_name(name))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn editable_tags(&self, index: usize) -> Option<(String, Vec<FontTag>)> {
        let profile = self.profile(index)?;
        let tags = profile
            .tags
            .iter()
            .filter_map(|filter| match filter {
                FontFilter::Tag(tag) => Some(*tag),
                _ => None,
            })
            .collect();
        Some((profile.family.clone(), tags))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn profile(&self, index: usize) -> Option<&Profile> {
        if self.tab == FontTab::Online {
            self.online_profiles.get(index)
        } else {
            self.profiles.get(index)
        }
    }

    pub fn online_tags(&self, index: usize) -> impl Iterator<Item = FontFilter> + '_ {
        self.online_profiles
            .get(index)
            .into_iter()
            .flat_map(|p| p.tags.iter().copied())
            .filter(|t| matches!(t, FontFilter::Tag(_)))
    }

    pub fn default_sample(&self) -> &'static str {
        use FontFilter::*;
        match self.filters.selected(FontFacet::Language) {
            Some(Latin) => "Plinth. A place for your thoughts.",
            Some(Simplified) => "Plinth · 简简单单，写下今天。",
            Some(Traditional) => "Plinth · 隨手記下，留給明天的自己。",
            Some(Japanese) => "Plinth · 今日のひらめきを、明日の自分へ。",
            Some(Korean) => "Plinth · 오늘의 생각을 내일의 나에게.",
            Some(Greek) => "Plinth · Γράψε ό,τι σκέφτεσαι.",
            Some(Cyrillic) => "Plinth · Запиши свои мысли.",
            _ => t!("settings-font-sample-default"),
        }
    }

    pub fn show_charset(&self) -> bool {
        self.tab != FontTab::Online && self.sample.text().trim().is_empty()
    }

    /// 默认样文的两个附行覆盖可打印 ASCII。输入自定义样文后只试排输入的文字。
    pub const CHARSET: [&'static str; 2] = [
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ  abcdefghijklmnopqrstuvwxyz",
        r##"0123456789   !?.,:; '" ~` +-=*/% <> ()[]{} _\| @#$^&"##,
    ];

    pub fn specimen(&self) -> &str {
        let value = self.sample.text();
        if value.trim().is_empty() {
            self.default_sample()
        } else {
            value
        }
    }

    pub fn limit_sample(&mut self) {
        if let Some((end, _)) = self.sample.text().char_indices().nth(SAMPLE_LIMIT) {
            let text = self.sample.text()[..end].to_owned();
            self.sample.set_text(&text);
            self.sample.set_caret(end, false);
        }
    }
}

/// 将主题工作室的字体槽位下标（0..9）映射到字体二级页所需的预览类别。
pub(crate) fn studio_slot_setting(slot: usize) -> Setting {
    match slot {
        0 | 1 => Setting::UiFont,
        2 | 3 | 8 => Setting::BodyFont,
        4 | 5 => Setting::HeadingFont,
        _ => Setting::CodeFont,
    }
}

/// 判断链条目 `entry` 是否与已安装字族名 `family_name` 指代同一字体。
pub(crate) fn font_entry_matches(entry: &str, family_name: &str) -> bool {
    if entry.eq_ignore_ascii_case(family_name) {
        return true;
    }
    matches!(
        (
            find_installed_family(entry),
            find_installed_family(family_name)
        ),
        (Some(a), Some(b)) if a == b
    )
}

impl App {
    /// 从 `外观 → 字体` 行下钻进入对应字体槽位的二级页面，保存原滚动位置和选中项。
    pub(crate) fn open_font_subpage(&mut self, setting: Setting) {
        if !setting.opens_font_subpage() {
            return;
        }
        self.prepare_settings_subpage(setting);
        let return_scroll = self.settings.scroll;
        let return_selected = Some(self.settings.selected);
        let subpage = super::ActiveSubpage::Font(Box::new(FontSubpageState::new(
            setting,
            return_scroll,
            return_selected,
            &self.link.shared.font_library.borrow().tag_edits,
        )));
        self.enter_settings_subpage(subpage, setting);
    }

    /// 退出字体二级页面并返回 `外观` 首页，恢复进入前的滚动位置和选中项。
    pub(crate) fn close_font_subpage(&mut self) -> bool {
        if self.settings.font_subpage().is_none() {
            return false;
        }
        self.exit_settings_subpage()
    }

    /// 返回 `setting` 当前生效的有序字体降级链（按优先级从高到低，空列表表示跟随主题）。
    pub(crate) fn font_chain_for(&self, setting: Setting) -> Vec<String> {
        plinth_config::font_list(self.font_value(setting).as_deref())
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    /// 返回当前打开字体二级页正在编辑的字体链（支持普通配置项与主题工作室槽位）。
    pub(crate) fn active_font_chain(&self) -> Vec<String> {
        let Some(sub) = self.settings.font_subpage() else {
            return Vec::new();
        };
        if let (Some(slot), Some(studio)) = (sub.studio_slot, sub.return_studio.as_ref()) {
            return super::theme_studio::font_slot_list(&studio.draft, slot)
                .cloned()
                .unwrap_or_default();
        }
        self.font_chain_for(sub.setting)
    }

    /// 返回 `family_name` 在当前打开字体二级页链中的 0-based 下标。
    pub(crate) fn active_font_chain_position(&self, family_name: &str) -> Option<usize> {
        self.active_font_chain()
            .iter()
            .position(|entry| font_entry_matches(entry, family_name))
    }

    /// 校验并将有序字体链写入当前打开的目标（普通配置或主题工作室草稿并实时刷新预览）。
    pub(crate) fn apply_active_font_chain(&mut self, chain: Vec<String>) -> Result<(), String> {
        let mut clean: Vec<String> = Vec::new();
        for entry in chain {
            let trimmed = entry.trim();
            if trimmed.is_empty() || clean.iter().any(|e| font_entry_matches(e, trimmed)) {
                continue;
            }
            clean.push(trimmed.to_owned());
            if clean.len() >= MAX_FONT_CHAIN {
                break;
            }
        }
        let value = (!clean.is_empty()).then(|| clean.join(", "));
        if let Some(message) = font_error(&value) {
            return Err(message);
        }

        let Some((studio_slot, setting)) = self
            .settings
            .font_subpage()
            .map(|sub| (sub.studio_slot, sub.setting))
        else {
            return Ok(());
        };

        if let Some(slot) = studio_slot {
            let previous_chain = self
                .settings
                .font_subpage()
                .and_then(|sub| sub.return_studio.as_ref())
                .and_then(|st| super::theme_studio::font_slot_list(&st.draft, slot).cloned())
                .unwrap_or_default();
            let previous_preview = self.theme.preview.clone();
            let Some(mut trial) = self
                .settings
                .font_subpage()
                .and_then(|sub| sub.return_studio.as_ref())
                .map(|st| st.draft.clone())
            else {
                return Ok(());
            };
            super::theme_studio::set_font_slot_list(&mut trial, slot, clean);
            let (theme, _diag) = trial.resolve().map_err(|e| e.to_string())?;
            let arc = std::sync::Arc::new(theme);
            let dark = trial.dark;
            if let Some(studio) = self
                .settings
                .font_subpage_mut()
                .and_then(|sub| sub.return_studio.as_mut())
            {
                studio.draft = trial;
                studio.preview_theme = Some(std::sync::Arc::clone(&arc));
            }
            self.theme.preview = Some(arc);
            self.theme.preview_rev = self.theme.preview_rev.wrapping_add(1);
            self.select_theme(dark);
            if let Err(message) = self.apply_fonts() {
                if let Some(studio) = self
                    .settings
                    .font_subpage_mut()
                    .and_then(|sub| sub.return_studio.as_mut())
                {
                    super::theme_studio::set_font_slot_list(
                        &mut studio.draft,
                        slot,
                        previous_chain,
                    );
                    studio.preview_theme = previous_preview.clone();
                }
                self.theme.preview = previous_preview;
                self.select_theme(dark);
                return Err(message);
            }
            self.request_redraw();
            return Ok(());
        }

        self.apply_font_chain(setting, clean)
    }

    /// 校验并应用有序字体降级链；无法通过字体检查或渲染层加载失败时自动回滚配置。
    pub(crate) fn apply_font_chain(
        &mut self,
        setting: Setting,
        chain: Vec<String>,
    ) -> Result<(), String> {
        let mut clean: Vec<String> = Vec::new();
        for entry in chain {
            let trimmed = entry.trim();
            if trimmed.is_empty() || clean.iter().any(|e| font_entry_matches(e, trimmed)) {
                continue;
            }
            clean.push(trimmed.to_owned());
            if clean.len() >= MAX_FONT_CHAIN {
                break;
            }
        }
        let value = (!clean.is_empty()).then(|| clean.join(", "));
        if let Some(message) = font_error(&value) {
            return Err(message);
        }

        let previous = self.font_setting(setting).clone();
        let cleared_overrides = match setting {
            Setting::UiFont => {
                let prev = (
                    self.config.ui_latin_font.take(),
                    self.config.ui_cjk_font.take(),
                );
                Some((Setting::UiFont, prev))
            }
            Setting::BodyFont => {
                let prev = (
                    self.config.markdown_latin_font.take(),
                    self.config.markdown_cjk_font.take(),
                );
                Some((Setting::BodyFont, prev))
            }
            Setting::CodeFont | Setting::EditorFont => {
                let prev = (
                    self.config.editor_latin_font.take(),
                    self.config.editor_cjk_font.take(),
                );
                Some((Setting::CodeFont, prev))
            }
            _ => None,
        };
        *self.font_setting(setting) = value;
        self.bump_font_probe();
        if let Err(message) = self.apply_fonts() {
            *self.font_setting(setting) = previous;
            if let Some((base, (latin, cjk))) = cleared_overrides {
                match base {
                    Setting::UiFont => {
                        self.config.ui_latin_font = latin;
                        self.config.ui_cjk_font = cjk;
                    }
                    Setting::BodyFont => {
                        self.config.markdown_latin_font = latin;
                        self.config.markdown_cjk_font = cjk;
                    }
                    Setting::CodeFont => {
                        self.config.editor_latin_font = latin;
                        self.config.editor_cjk_font = cjk;
                    }
                    _ => {}
                }
            }
            return Err(message);
        }
        if self
            .settings
            .error
            .as_ref()
            .is_some_and(|(s, _)| *s == setting)
        {
            self.settings.error = None;
        }
        self.save_config();
        self.request_redraw();
        Ok(())
    }

    /// 重置当前二级页面的字体链为「自动（跟随主题）」。
    pub(crate) fn font_subpage_reset(&mut self) {
        if self.settings.font_subpage().is_none() {
            return;
        }
        let result = self.apply_active_font_chain(Vec::new());
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.custom_error = result.err();
        }
        self.clamp_chain_scroll();
    }

    /// 从已安装字库切换某个字族：已在链中则移出，新选的字体排在最前，保留之前的字体作为后备。
    pub(crate) fn font_subpage_toggle_family(&mut self, installed_idx: usize) {
        let Some(family) = self
            .settings
            .font_subpage()
            .and_then(|sub| sub.installed.get(installed_idx))
        else {
            return;
        };
        let mut chain = self.active_font_chain();
        if let Some(pos) = chain
            .iter()
            .position(|entry| font_entry_matches(entry, &family.name))
        {
            chain.remove(pos);
        } else {
            if chain.len() >= MAX_FONT_CHAIN {
                if let Some(sub) = self.settings.font_subpage_mut() {
                    sub.custom_error = Some(t!(
                        "settings-font-chain-full",
                        max = MAX_FONT_CHAIN.to_string()
                    ));
                }
                self.request_redraw();
                return;
            }
            chain.insert(0, family.name.clone());
        }
        let outcome = self.apply_active_font_chain(chain);
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.custom_error = outcome.err();
            if sub.custom_error.is_none() {
                sub.chain_scroll = 0.;
            }
        }
        self.clamp_chain_scroll();
    }

    pub(crate) fn font_chain_drag(&self) -> Option<(usize, (f32, f32))> {
        match self.pointer.drag {
            crate::app::Drag::Settings(SettingsDrag::FontChain {
                from, active: true, ..
            }) => Some((from, self.pointer.mouse)),
            _ => None,
        }
    }

    /// 拖动期间只显示插入位置。松开后再更新一次字体配置，其他项保持相对顺序。
    pub(crate) fn font_subpage_move(&mut self, from: usize, to: usize) {
        let mut chain = self.active_font_chain();
        if from == to || from >= chain.len() || to >= chain.len() {
            return;
        }
        let item = chain.remove(from);
        chain.insert(to, item);
        let result = self.apply_active_font_chain(chain);
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.custom_error = result.err();
        }
        self.request_redraw();
    }

    fn clamp_chain_scroll(&mut self) {
        if let Some(layout) = self.settings_layout().font_subpage_layout
            && let Some(sub) = self.settings.font_subpage_mut()
        {
            sub.chain_scroll = layout.chain_offset;
            self.settings.scroll = self.settings.scroll.min(layout.max_scroll());
        }
    }

    /// 移除当前链中下标为 `index` 的字体。
    pub(crate) fn font_subpage_remove(&mut self, index: usize) {
        if self.settings.font_subpage().is_none() {
            return;
        }
        let mut chain = self.active_font_chain();
        if index >= chain.len() {
            return;
        }
        chain.remove(index);
        let outcome = self.apply_active_font_chain(chain);
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.custom_error = outcome.err();
        }
        self.clamp_chain_scroll();
    }

    /// 提交搜索/自定义输入栏中的字体名、字体路径或唯一匹配字族并追加到当前降级链末尾。
    pub(crate) fn font_subpage_submit_custom(&mut self) {
        let Some(sub) = self.settings.font_subpage() else {
            return;
        };
        if sub.tab == FontTab::Online {
            self.focus = Focus::Settings;
            self.request_redraw();
            return;
        }
        let raw = sub.search.text().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        let filtered = self.filtered_catalog_indices();
        let fonts = &sub.installed;
        let canonical = if let Some(idx) = sub.installed_index(&raw) {
            fonts
                .get(idx)
                .map_or_else(|| raw.clone(), |f| f.name.clone())
        } else if filtered.len() == 1 && !raw.contains(['/', '\\', '.']) {
            fonts
                .get(filtered[0])
                .map_or_else(|| raw.clone(), |f| f.name.clone())
        } else {
            raw
        };
        let mut chain = self.active_font_chain();
        if chain
            .iter()
            .any(|entry| font_entry_matches(entry, &canonical))
        {
            if let Some(sub) = self.settings.font_subpage_mut() {
                sub.search.set_text("");
                sub.custom_error = None;
            }
            self.settings.scroll = 0.0;
            self.request_redraw();
            return;
        }
        if chain.len() >= MAX_FONT_CHAIN {
            if let Some(sub) = self.settings.font_subpage_mut() {
                sub.custom_error = Some(t!(
                    "settings-font-chain-full",
                    max = MAX_FONT_CHAIN.to_string()
                ));
            }
            self.request_redraw();
            return;
        }
        chain.push(canonical);
        match self.apply_active_font_chain(chain) {
            Ok(()) => {
                if let Some(sub) = self.settings.font_subpage_mut() {
                    sub.search.set_text("");
                    sub.custom_error = None;
                }
                self.settings.scroll = 0.0;
            }
            Err(message) => {
                if let Some(sub) = self.settings.font_subpage_mut() {
                    sub.custom_error = Some(message);
                }
                self.request_redraw();
            }
        }
    }

    pub(crate) fn font_clear_facet(&mut self, facet: FontFacet) {
        if let Some(selected) = self
            .settings
            .font_subpage()
            .and_then(|s| s.filters.selected(facet))
        {
            self.font_subpage_set_filter(selected);
        }
    }

    pub(crate) fn font_subpage_set_filter(&mut self, filter: FontFilter) {
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.filters.toggle(filter);
            if filter == FontFilter::All {
                sub.tab = FontTab::Local;
                sub.panel_scroll = 0.;
                sub.import_note = None;
            }
            sub.custom_error = None;
            self.focus = Focus::Settings;
            self.settings.scroll = 0.0;
            self.request_redraw();
        }
    }

    pub(crate) fn font_subpage_clear_sample(&mut self) {
        self.focus = Focus::FontSample;
        self.edit_field(|field| {
            field.set_text("");
            true
        });
        self.reset_blink();
        self.request_redraw();
    }

    /// 清空字体库搜索框并将焦点保持在搜索框内。
    pub(crate) fn font_subpage_clear_search(&mut self) {
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.search.set_text("");
            sub.custom_error = None;
            self.settings.scroll = 0.0;
            self.focus = Focus::FontSearch;
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 聚焦到字体库搜索框并全选当前搜索词。
    pub(crate) fn font_subpage_focus_search(&mut self) {
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.show_filters = false;
            sub.panel_scroll = 0.;
            sub.search.select_all();
            self.focus = Focus::FontSearch;
            self.reset_blink();
            self.request_redraw();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn font_edit_tags(&mut self, family: &str, change: Option<(FontTag, bool)>) {
        if self.settings.font_subpage().is_none() {
            return;
        }
        let result = self
            .link
            .shared
            .font_library
            .borrow_mut()
            .edit_tags(family, change);
        if let Some(sub) = self.settings.font_subpage_mut() {
            if result.is_ok() {
                sub.rebuild_profiles(&self.link.shared.font_library.borrow().tag_edits);
                sub.custom_error = None;
                self.settings.scroll = self.settings.scroll.min(self.settings_scroll_area().1);
            } else {
                sub.custom_error = Some(t!("settings-font-tags-error").to_owned());
            }
        }
        self.request_redraw();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn finish_preview_faces(
        &mut self,
        generation: u64,
        faces: Vec<plinth_render::PreparedPreviewFace>,
    ) {
        let installed = self
            .frame
            .renderer
            .as_mut()
            .is_some_and(|renderer| renderer.install_preview_faces(generation, faces));
        if installed {
            if self.popup().is_some() {
                self.request_overlay_redraw();
            } else if self.settings.open {
                self.request_redraw();
            }
        }
    }

    pub(crate) fn finish_fonts_refreshed(&mut self, request: u64) {
        if request != self.settings.font_refresh_request {
            return;
        }
        if let Some(renderer) = self.frame.renderer.as_mut() {
            renderer.clear_preview_fonts();
        }
        // 搜索期间字体页暂存于 search_origin。完成通知也要解除暂存页面的刷新状态。
        let visible = self.settings.font_subpage().is_some();
        let Some(super::ActiveSubpage::Font(sub)) = self
            .settings
            .subpage
            .as_mut()
            .or_else(|| self.settings.search_origin.as_mut()?.subpage.as_mut())
        else {
            return;
        };
        sub.rebuild_profiles(&self.link.shared.font_library.borrow().tag_edits);
        if sub.refresh_request.take() == Some(request) && visible {
            self.settings.scroll = self.settings.scroll.min(self.settings_scroll_area().1);
            self.flash_done(t!("settings-font-refreshed"));
        }
        if visible {
            self.request_redraw();
        }
    }

    /// 重新扫描本机已安装字库并刷新列表。
    pub(crate) fn font_subpage_refresh_catalog(&mut self) {
        let request = self.settings.font_refresh_request.wrapping_add(1);
        let Some(sub) = self.settings.font_subpage_mut() else {
            return;
        };
        if sub.refresh_request.is_some() {
            return;
        }
        sub.refresh_request = Some(request);
        self.settings.font_refresh_request = request;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(proxy) = self.link.proxy.clone() {
            self.request_redraw();
            plinth_editor::background::spawn_blocking(move || {
                let _ = plinth_render::refresh_installed_fonts();
                let _ =
                    proxy.send_event(crate::app::SettingsEvent::FontsRefreshed { request }.into());
            });
            return;
        }
        plinth_render::refresh_installed_fonts();
        self.finish_fonts_refreshed(request);
    }

    /// 按当前筛选条件和搜索词返回下标。在线页查内置清单，其余页查已安装字族。
    pub(crate) fn filtered_catalog_indices(&self) -> Vec<usize> {
        let Some(sub) = self.settings.font_subpage() else {
            return Vec::new();
        };
        let fonts = &sub.installed;
        let query = sub.search.text();
        let mut sample = std::borrow::Cow::Borrowed(sub.specimen());
        let show_charset = sub.show_charset();
        let sample_key = if show_charset && sub.filters.active(FontFilter::Complete) {
            sample.to_mut().extend(FontSubpageState::CHARSET);
            sample.as_ref()
        } else {
            sub.specimen()
        };
        if let Some(cached) = sub.filtered_cache.borrow().as_ref()
            && cached.key.tab == sub.tab
            && cached.key.show_charset == show_charset
            && cached.key.query == query
            && cached.key.sample == sample_key
            && cached.key.filters.as_slice() == sub.filters.selected_slice()
        {
            return cached.indices.clone();
        }
        let indices = if sub.tab == FontTab::Online {
            sub.online_indices()
        } else {
            let library = self.link.shared.font_library.borrow();
            let mut indices = fonts
                .iter()
                .zip(&sub.profiles)
                .enumerate()
                .filter(|(_, (font, profile))| {
                    (sub.tab != FontTab::Downloaded || library.owns(&font.name))
                        && font.matches_query(query)
                        && sub.filters.matches(profile, font, &sample)
                })
                .map(|(idx, _)| idx)
                .collect::<Vec<_>>();
            if sub.tab == FontTab::Local && query.trim().is_empty()
                || sub.filters.active(FontFilter::Recommended)
            {
                indices.sort_by_key(|&i| sub.profiles[i].order());
            }
            indices
        };
        *sub.filtered_cache.borrow_mut() = Some(FilteredCatalogCache {
            key: FilteredCatalogKey {
                tab: sub.tab,
                query: query.to_owned(),
                sample: sample_key.to_owned(),
                show_charset,
                filters: sub.filters.selected_slice().to_vec(),
            },
            indices: indices.clone(),
        });
        indices
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod refresh_tests {
    use super::*;
    use crate::app::snapshot::blank_app;
    use crate::layout::SettingsPage;

    #[test]
    fn downloaded_font_actions_require_the_drawn_catalog_after_refresh() {
        let edits = TagEdits::new();
        let mut sub = FontSubpageState::new(Setting::BodyFont, 0., None, &edits);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../plinth-render/testdata/fonts/Inter-Regular.ttf");
        let font = plinth_render::read_application_font(&path).expect("Inter test font");
        sub.replace_catalog(vec![font.clone()].into(), &edits);
        sub.tab = FontTab::Downloaded;
        sub.mark_catalog_drawn();
        assert_eq!(sub.removal_target(0), Some(&font));
        sub.refresh_request = Some(7);
        assert!(sub.removal_target(0).is_none());
        sub.refresh_request = None;
        let mut inserted = font.clone();
        inserted.name = "Inserted font".into();
        sub.replace_catalog(vec![inserted.clone(), font].into(), &edits);
        assert!(sub.removal_target(0).is_none());
        sub.mark_catalog_drawn();
        assert_eq!(sub.removal_target(0), Some(&inserted));
        sub.tab = FontTab::Online;
        assert!(sub.removal_target(0).is_none());
    }

    #[test]
    fn settings_search_can_suspend_a_running_font_scan() {
        let mut app = blank_app(false);
        app.open_settings_page(Some(SettingsPage::Appearance));
        app.open_font_subpage(Setting::BodyFont);
        app.settings.font_refresh_request = 8;
        app.settings.font_subpage_mut().unwrap().refresh_request = Some(8);
        app.settings.search.set_text("font");
        app.settings_search_changed();
        assert!(app.settings.font_subpage().is_none());
        app.finish_fonts_refreshed(8);
        app.cancel_settings_search();
        assert_eq!(app.settings.font_subpage().unwrap().refresh_request, None);
    }

    #[test]
    fn font_scan_does_not_reset_a_later_settings_page() {
        let mut app = blank_app(false);
        app.open_settings_page(Some(SettingsPage::Appearance));
        app.open_font_subpage(Setting::BodyFont);
        app.settings.font_refresh_request = 7;
        app.settings.font_subpage_mut().unwrap().refresh_request = Some(7);
        app.finish_fonts_refreshed(6);
        assert_eq!(
            app.settings.font_subpage().unwrap().refresh_request,
            Some(7)
        );
        assert!(app.close_font_subpage());
        app.settings.scroll = 120.;
        app.finish_fonts_refreshed(7);
        assert_eq!(app.settings.scroll, 120.);
    }
}

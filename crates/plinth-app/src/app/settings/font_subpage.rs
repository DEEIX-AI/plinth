//! 外观页「字体」二级页面（主字体与有序降级链、自定义入口、已安装字库筛选与搜索）。

use plinth_i18n::t;
use plinth_render::{find_installed_family, installed_fonts};

use super::fields::font_error;
use super::{MenuTarget, menu_below};
use crate::app::{App, Focus};
use crate::field::TextField;
use crate::layout::Setting;

/// 单条字体链最多允许的配置项数（与用户心智一致且防止配置无限增长）。
pub const MAX_FONT_CHAIN: usize = 16;

mod catalog;
mod online;
mod recommendations;
pub use catalog::{FontFacet, FontFilter, missing_count};
use catalog::{FontFilters, Profile};
pub use online::FontTab;

/// 限制每行并排比较的样本，避免粘贴全文时对整个字库重复排版。
pub const SAMPLE_LIMIT: usize = 64;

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
    /// 展开已选字体时记住列表位置，收起时回到刚才比较的位置。
    pub chain_return_scroll: Option<f32>,
    pub tab: FontTab,
    pub filters: FontFilters,
    pub show_filters: bool,
    saved_tabs: [Option<(String, FontFilters, f32)>; 3],
    pub import_note: Option<String>,
    pub profiles: Vec<Profile>,
    pub custom_error: Option<String>,
}

impl FontSubpageState {
    pub fn new(setting: Setting, return_scroll: f32, return_selected: Option<Setting>) -> Self {
        let mut filters = FontFilters::default();
        if matches!(setting, Setting::CodeFont | Setting::TerminalFont) {
            filters.toggle(FontFilter::Monospace);
        }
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
            saved_tabs: Default::default(),
            import_note: None,
            sample: TextField::with_text("", false),
            chain_return_scroll: None,
            profiles: Self::profiles(setting),
            custom_error: None,
        }
    }

    /// 从主题工作室的某一个字体槽位（`0..9`）打开复用的字体选择二级页面。
    pub fn new_for_studio(
        slot: usize,
        studio: Box<super::theme_studio::ThemeStudioState>,
        return_scroll: f32,
    ) -> Self {
        let setting = studio_slot_setting(slot);
        let mut sub = Self::new(setting, return_scroll, Some(Setting::ThemeStudio));
        sub.studio_slot = Some(slot);
        sub.return_studio = Some(studio);
        if slot == 7 {
            sub.filters = FontFilters::default();
        }
        sub
    }

    fn profiles(setting: Setting) -> Vec<Profile> {
        installed_fonts()
            .iter()
            .map(|font| Profile::new(font, setting))
            .collect()
    }

    pub fn default_sample(&self) -> &'static str {
        use FontFilter::*;
        let code = matches!(
            self.setting,
            Setting::CodeFont | Setting::TerminalFont | Setting::EditorFont
        ) || self.filters.active(Code)
            || self.filters.active(Terminal);
        match self.filters.selected(FontFacet::Language) {
            Some(Latin) if code => "let x = 0x1F; // O0 l1I != {}",
            Some(Latin) => "The quick brown fox jumps 0123",
            Some(Simplified) => "简体中文，春风又绿江南岸。",
            Some(Traditional) => "繁體中文，春風又綠江南岸。",
            Some(Japanese) => "日本語のフォントを試す。あいうえお",
            Some(Korean) => "한글 글꼴을 미리 봅니다. 가나다",
            Some(Greek) => "Ελληνικά · Αθήνα 0123",
            Some(Cyrillic) => "Пример текста · Аа Бб 0123",
            _ if code => t!("settings-font-sample-code"),
            _ if self.setting == Setting::HeadingFont => t!("settings-font-sample-heading"),
            _ if self.setting == Setting::UiFont => t!("settings-font-sample-ui"),
            _ => t!("settings-font-sample-body"),
        }
    }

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
        self.overlays.context_menu = None;
        self.settings_leave_field();
        let return_scroll = self.settings.scroll;
        let return_selected = Some(self.settings.selected);
        let subpage = super::ActiveSubpage::Font(Box::new(FontSubpageState::new(
            setting,
            return_scroll,
            return_selected,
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
            let previous_preview = self.theme_preview.clone();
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
            self.theme_preview = Some(arc);
            self.theme_preview_rev = self.theme_preview_rev.wrapping_add(1);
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
                self.theme_preview = previous_preview;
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
        *self.font_setting(setting) = value;
        if let Err(message) = self.apply_fonts() {
            *self.font_setting(setting) = previous;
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
        let _ = self.apply_active_font_chain(Vec::new());
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.custom_error = None;
        }
        self.clamp_chain_scroll();
    }

    /// 从已安装字库切换某个字族：已在链中则移出，未在链中则追加到末尾作为降级。
    pub(crate) fn font_subpage_toggle_family(&mut self, installed_idx: usize) {
        if self.settings.font_subpage().is_none() {
            return;
        }
        let fonts = installed_fonts();
        let Some(family) = fonts.get(installed_idx) else {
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
            chain.push(family.name.clone());
        }
        let outcome = self.apply_active_font_chain(chain);
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.custom_error = outcome.err();
        }
        self.clamp_chain_scroll();
    }

    /// 上移（`delta = -1`）或下移（`delta = 1`）当前链中下标 `index` 的字体优先级。
    pub(crate) fn font_subpage_move(&mut self, index: usize, delta: isize) {
        if self.settings.font_subpage().is_none() {
            return;
        }
        let mut chain = self.active_font_chain();
        let Some(target) = index.checked_add_signed(delta) else {
            return;
        };
        if index >= chain.len() || target >= chain.len() {
            return;
        }
        chain.swap(index, target);
        let outcome = self.apply_active_font_chain(chain);
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.custom_error = outcome.err();
        }
    }

    /// 当移除最后一个字体或恢复默认时收起管理区；缩短长链后不保留越界滚动量。
    fn clamp_chain_scroll(&mut self) {
        if self
            .settings
            .font_subpage()
            .is_some_and(|sub| sub.chain_return_scroll.is_some())
        {
            if self.active_font_chain().is_empty() {
                self.font_subpage_toggle_chain();
            } else {
                self.settings.scroll = self.settings.scroll.min(self.settings_scroll_area().1);
            }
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
        let fonts = installed_fonts();
        let canonical = if let Some(idx) = find_installed_family(&raw) {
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

    pub(crate) fn font_subpage_open_facet(&mut self, facet: FontFacet) {
        let Some(layout) = self.settings_layout().font_subpage_layout else {
            return;
        };
        let Some(&(_, button)) = layout.facet_rects.iter().find(|(f, _)| *f == facet) else {
            return;
        };
        self.focus = Focus::Settings;
        self.open_context_menu(MenuTarget::FontFacet(facet), menu_below(button));
    }

    pub(crate) fn font_facet_open(&self, facet: FontFacet) -> bool {
        self.overlays
            .context_menu
            .as_ref()
            .is_some_and(|menu| menu.target == MenuTarget::FontFacet(facet))
    }

    pub(in crate::app) fn font_subpage_choose(
        &mut self,
        facet: FontFacet,
        value: Option<FontFilter>,
    ) {
        let Some(sub) = self.settings.font_subpage() else {
            return;
        };
        let selected = sub.filters.selected(facet);
        // 菜单是单选项。再次点击已勾选的值时保持选择和滚动位置。
        if selected != value
            && let Some(change) = value.or(selected)
        {
            self.font_subpage_set_filter(change);
        }
    }

    pub(crate) fn font_subpage_toggle_chain(&mut self) {
        let scroll = self.settings.scroll;
        if let Some(sub) = self.settings.font_subpage_mut() {
            let previous = sub.chain_return_scroll.take();
            if previous.is_none() {
                sub.chain_return_scroll = Some(scroll);
            }
            self.settings.scroll = previous.unwrap_or(0.0).min(self.settings_scroll_area().1);
            self.focus = Focus::Settings;
            self.request_redraw();
        }
    }

    pub(crate) fn font_subpage_set_filter(&mut self, filter: FontFilter) {
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.filters.toggle(filter);
            sub.chain_return_scroll = None;
            sub.custom_error = None;
            self.focus = Focus::Settings;
            self.settings.scroll = 0.0;
            self.request_redraw();
        }
    }

    pub(crate) fn font_subpage_clear_sample(&mut self) {
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.sample.set_text("");
            if sub.filters.active(FontFilter::Complete) {
                sub.chain_return_scroll = None;
                self.settings.scroll = 0.0;
            }
            self.focus = Focus::FontSample;
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 清空字体库搜索框并将焦点保持在搜索框内。
    pub(crate) fn font_subpage_clear_search(&mut self) {
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.search.set_text("");
            sub.chain_return_scroll = None;
            sub.custom_error = None;
            self.settings.scroll = 0.0;
            self.focus = Focus::FontSearch;
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 聚焦到字体库搜索框并全选当前搜索词。
    pub(crate) fn font_subpage_focus_search(&mut self) {
        if self.settings.font_subpage().is_some_and(|s| {
            s.tab == FontTab::Downloaded && s.filters.is_empty() && s.search.text().is_empty()
        }) && self.link.shared.font_library.borrow().is_empty()
        {
            return;
        }
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.search.select_all();
            self.focus = Focus::FontSearch;
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 重新扫描本机已安装字库并刷新列表。
    pub(crate) fn font_subpage_refresh_catalog(&mut self) {
        plinth_render::refresh_installed_fonts();
        if let Some(renderer) = self.frame.renderer.as_mut() {
            renderer.clear_preview_fonts();
        }
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.profiles = FontSubpageState::profiles(sub.setting);
            sub.chain_return_scroll = None;
        }
        self.settings.scroll = 0.0;
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.custom_error = None;
        }
        self.flash_done(t!("settings-font-refreshed"));
        self.request_redraw();
    }

    /// 按当前筛选条件和搜索词返回下标。在线页查内置清单，其余页查已安装字族。
    pub(crate) fn filtered_catalog_indices(&self) -> Vec<usize> {
        let Some(sub) = self.settings.font_subpage() else {
            return Vec::new();
        };
        if sub.tab == FontTab::Online {
            return sub.online_indices();
        }
        let library = self.link.shared.font_library.borrow();
        let query = sub.search.text();
        let fonts = installed_fonts();
        let sample = sub.specimen();
        let mut indices = fonts
            .iter()
            .zip(&sub.profiles)
            .enumerate()
            .filter(|(_, (font, profile))| {
                (sub.tab != FontTab::Downloaded || library.owns(&font.name))
                    && font.matches_query(query)
                    && sub.filters.matches(profile, font, sample)
            })
            .map(|(idx, _)| idx)
            .collect::<Vec<_>>();
        if sub.tab == FontTab::Local && query.trim().is_empty()
            || sub.filters.active(FontFilter::Recommended)
        {
            indices.sort_by_key(|&i| sub.profiles[i].order());
        }
        indices
    }
}

//! 外观页「字体」二级页面（主字体与有序降级链、自定义入口、已安装字库筛选与搜索）。

use plinth_i18n::t;
use plinth_render::{find_installed_family, installed_fonts};

use super::font_error;
use crate::app::{App, Focus};
use crate::field::TextField;
use crate::layout::Setting;

/// 单条字体链最多允许的配置项数（与用户心智一致且防止配置无限增长）。
pub const MAX_FONT_CHAIN: usize = 16;

/// 已安装字库的 3 路筛选条件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontFilter {
    #[default]
    All,
    Cjk,
    Monospace,
}

impl FontFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Cjk, Self::Monospace];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => t!("settings-font-filter-all"),
            Self::Cjk => t!("settings-font-filter-cjk"),
            Self::Monospace => t!("settings-font-filter-monospace"),
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Cjk => 1,
            Self::Monospace => 2,
        }
    }
}

/// 字体二级页面状态（位于 `02 · 外观` 内下钻，按 `Esc` 或点击 `<` 返回按钮恢复入口滚动与选中项）。
#[derive(Debug)]
pub struct FontSubpageState {
    pub setting: Setting,
    pub return_scroll: f32,
    pub return_selected: Option<Setting>,
    pub search: TextField,
    pub filter: FontFilter,
    pub custom_error: Option<String>,
}

impl FontSubpageState {
    pub fn new(setting: Setting, return_scroll: f32, return_selected: Option<Setting>) -> Self {
        let filter = if setting == Setting::CodeFont {
            FontFilter::Monospace
        } else {
            FontFilter::All
        };
        Self {
            setting,
            return_scroll,
            return_selected,
            search: TextField::with_text("", false),
            filter,
            custom_error: None,
        }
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
    /// 当前正在浏览的字体二级页对应的设置项；未进入二级页时为 `None`。
    pub(crate) fn font_subpage_setting(&self) -> Option<Setting> {
        self.settings.font_subpage.as_ref().map(|sub| sub.setting)
    }

    /// 从 `外观 → 字体` 行下钻进入对应字体槽位的二级页面，保存原滚动位置和选中项。
    pub(crate) fn open_font_subpage(&mut self, setting: Setting) {
        if !setting.opens_font_subpage() {
            return;
        }
        self.overlays.context_menu = None;
        self.settings_leave_field();
        let return_scroll = self.settings.scroll;
        let return_selected = Some(self.settings.selected);
        self.settings.selected = setting;
        self.settings.scroll = 0.0;
        self.settings.hover = None;
        self.settings.keyboard = false;
        self.settings.font_subpage = Some(FontSubpageState::new(
            setting,
            return_scroll,
            return_selected,
        ));
        self.focus = Focus::Settings;
        self.ime.field_preedit.clear();
        self.request_redraw();
    }

    /// 退出字体二级页面并返回 `外观` 首页，恢复进入前的滚动位置和选中项。
    pub(crate) fn close_font_subpage(&mut self) -> bool {
        let Some(state) = self.settings.font_subpage.take() else {
            return false;
        };
        self.settings.scroll = state.return_scroll;
        if let Some(selected) = state.return_selected {
            self.settings.selected = selected;
        }
        self.settings.hover = None;
        self.focus = Focus::Settings;
        self.ime.field_preedit.clear();
        self.request_redraw();
        true
    }

    /// 返回 `setting` 当前生效的有序字体降级链（按优先级从高到低，空列表表示跟随主题）。
    pub(crate) fn font_chain_for(&self, setting: Setting) -> Vec<String> {
        plinth_config::font_list(self.font_value(setting).as_deref())
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    /// 若 `family_name` 已在 `setting` 的降级链中，返回其 0-based 优先级下标。
    pub(crate) fn font_chain_position(&self, setting: Setting, family_name: &str) -> Option<usize> {
        plinth_config::font_list(self.font_value(setting).as_deref())
            .into_iter()
            .position(|entry| font_entry_matches(entry, family_name))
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
        let Some(setting) = self.font_subpage_setting() else {
            return;
        };
        let _ = self.apply_font_chain(setting, Vec::new());
        if let Some(sub) = &mut self.settings.font_subpage {
            sub.custom_error = None;
        }
    }

    /// 从已安装字库切换某个字族：已在链中则移出，未在链中则追加到末尾作为降级。
    pub(crate) fn font_subpage_toggle_family(&mut self, installed_idx: usize) {
        let Some(setting) = self.font_subpage_setting() else {
            return;
        };
        let Some(family) = installed_fonts().get(installed_idx) else {
            return;
        };
        let mut chain = self.font_chain_for(setting);
        if let Some(pos) = chain
            .iter()
            .position(|entry| font_entry_matches(entry, &family.name))
        {
            chain.remove(pos);
        } else {
            if chain.len() >= MAX_FONT_CHAIN {
                if let Some(sub) = &mut self.settings.font_subpage {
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
        let outcome = self.apply_font_chain(setting, chain);
        if let Some(sub) = &mut self.settings.font_subpage {
            sub.custom_error = outcome.err();
        }
    }

    /// 上移（`delta = -1`）或下移（`delta = 1`）当前链中下标 `index` 的字体优先级。
    pub(crate) fn font_subpage_move(&mut self, index: usize, delta: isize) {
        let Some(setting) = self.font_subpage_setting() else {
            return;
        };
        let mut chain = self.font_chain_for(setting);
        let Some(target) = index.checked_add_signed(delta) else {
            return;
        };
        if index >= chain.len() || target >= chain.len() {
            return;
        }
        chain.swap(index, target);
        let outcome = self.apply_font_chain(setting, chain);
        if let Some(sub) = &mut self.settings.font_subpage {
            sub.custom_error = outcome.err();
        }
    }

    /// 移除当前链中下标为 `index` 的字体。
    pub(crate) fn font_subpage_remove(&mut self, index: usize) {
        let Some(setting) = self.font_subpage_setting() else {
            return;
        };
        let mut chain = self.font_chain_for(setting);
        if index >= chain.len() {
            return;
        }
        chain.remove(index);
        let outcome = self.apply_font_chain(setting, chain);
        if let Some(sub) = &mut self.settings.font_subpage {
            sub.custom_error = outcome.err();
        }
    }

    /// 提交搜索/自定义输入栏中的字体名、字体路径或唯一匹配字族并追加到当前降级链末尾。
    pub(crate) fn font_subpage_submit_custom(&mut self) {
        let Some(sub) = &self.settings.font_subpage else {
            return;
        };
        let setting = sub.setting;
        let raw = sub.search.text().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        let filtered = self.filtered_catalog_indices();
        let canonical = if let Some(idx) = find_installed_family(&raw) {
            installed_fonts()
                .get(idx)
                .map_or_else(|| raw.clone(), |f| f.name.clone())
        } else if filtered.len() == 1 && !raw.contains(['/', '\\', '.']) {
            installed_fonts()
                .get(filtered[0])
                .map_or_else(|| raw.clone(), |f| f.name.clone())
        } else {
            raw
        };
        let mut chain = self.font_chain_for(setting);
        if chain
            .iter()
            .any(|entry| font_entry_matches(entry, &canonical))
        {
            if let Some(sub) = &mut self.settings.font_subpage {
                sub.search.set_text("");
                sub.custom_error = None;
            }
            self.settings.scroll = 0.0;
            self.request_redraw();
            return;
        }
        if chain.len() >= MAX_FONT_CHAIN {
            if let Some(sub) = &mut self.settings.font_subpage {
                sub.custom_error = Some(t!(
                    "settings-font-chain-full",
                    max = MAX_FONT_CHAIN.to_string()
                ));
            }
            self.request_redraw();
            return;
        }
        chain.push(canonical);
        match self.apply_font_chain(setting, chain) {
            Ok(()) => {
                if let Some(sub) = &mut self.settings.font_subpage {
                    sub.search.set_text("");
                    sub.custom_error = None;
                }
                self.settings.scroll = 0.0;
            }
            Err(message) => {
                if let Some(sub) = &mut self.settings.font_subpage {
                    sub.custom_error = Some(message);
                }
                self.request_redraw();
            }
        }
    }

    /// 切换已安装字库 3 路筛选器，并将列表滚动位置归零。
    pub(crate) fn font_subpage_set_filter(&mut self, filter: FontFilter) {
        if let Some(sub) = &mut self.settings.font_subpage
            && sub.filter != filter
        {
            sub.filter = filter;
            sub.custom_error = None;
            self.settings.scroll = 0.0;
            self.request_redraw();
        }
    }

    /// 清空字体库搜索框并将焦点保持在搜索框内。
    pub(crate) fn font_subpage_clear_search(&mut self) {
        if let Some(sub) = &mut self.settings.font_subpage {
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
        if let Some(sub) = &mut self.settings.font_subpage {
            sub.search.select_all();
            self.focus = Focus::FontSearch;
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 按当前筛选条件和搜索词返回匹配的 [`installed_fonts`] 下标列表。
    pub(crate) fn filtered_catalog_indices(&self) -> Vec<usize> {
        let Some(sub) = &self.settings.font_subpage else {
            return Vec::new();
        };
        let query = sub.search.text().trim().to_lowercase();
        installed_fonts()
            .iter()
            .enumerate()
            .filter(|(_, family)| {
                let kind_ok = match sub.filter {
                    FontFilter::All => true,
                    FontFilter::Cjk => family.cjk,
                    FontFilter::Monospace => family.monospace,
                };
                kind_ok && (query.is_empty() || family.name.to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect()
    }
}

//! 外观页「字体」二级页面（主字体与有序降级链、自定义入口、已安装字库筛选与搜索）。

use plinth_i18n::t;
use plinth_render::{find_installed_family, installed_fonts};

use super::fields::font_error;
use crate::app::{App, Focus};
use crate::field::TextField;
use crate::layout::Setting;

/// 单条字体链最多允许的配置项数（与用户心智一致且防止配置无限增长）。
pub const MAX_FONT_CHAIN: usize = 16;

/// 已安装字库的 5 路筛选条件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontFilter {
    #[default]
    All,
    Recommended,
    System,
    Serif,
    Monospace,
}

impl FontFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Recommended,
        Self::System,
        Self::Serif,
        Self::Monospace,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => t!("settings-font-filter-all"),
            Self::Recommended => t!("settings-font-filter-recommended"),
            Self::System => t!("settings-font-filter-system"),
            Self::Serif => t!("settings-font-filter-serif"),
            Self::Monospace => t!("settings-font-filter-monospace"),
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Recommended => 1,
            Self::System => 2,
            Self::Serif => 3,
            Self::Monospace => 4,
        }
    }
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
            studio_slot: None,
            return_studio: None,
            return_scroll,
            return_selected,
            search: TextField::with_text("", false),
            filter,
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
        let filter = match slot {
            6 => FontFilter::Monospace,
            _ => FontFilter::All,
        };
        Self {
            setting,
            studio_slot: Some(slot),
            return_studio: Some(studio),
            return_scroll,
            return_selected: Some(Setting::ThemeStudio),
            search: TextField::with_text("", false),
            filter,
            custom_error: None,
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
        let subpage = crate::app::settings::ActiveSubpage::Font(FontSubpageState::new(
            setting,
            return_scroll,
            return_selected,
        ));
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
    }

    /// 提交搜索/自定义输入栏中的字体名、字体路径或唯一匹配字族并追加到当前降级链末尾。
    pub(crate) fn font_subpage_submit_custom(&mut self) {
        let Some(sub) = self.settings.font_subpage() else {
            return;
        };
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

    /// 切换已安装字库 3 路筛选器，并将列表滚动位置归零。
    pub(crate) fn font_subpage_set_filter(&mut self, filter: FontFilter) {
        if let Some(sub) = self.settings.font_subpage_mut()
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
            sub.search.select_all();
            self.focus = Focus::FontSearch;
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 重新扫描本机已安装字库并刷新列表。
    pub(crate) fn font_subpage_refresh_catalog(&mut self) {
        let _ = plinth_render::refresh_installed_fonts();
        self.settings.scroll = 0.0;
        if let Some(sub) = self.settings.font_subpage_mut() {
            sub.custom_error = None;
        }
        self.flash_done(t!("settings-font-refreshed"));
        self.request_redraw();
    }

    /// 按当前筛选条件和搜索词返回匹配的 [`installed_fonts`] 下标列表。
    pub(crate) fn filtered_catalog_indices(&self) -> Vec<usize> {
        let Some(sub) = self.settings.font_subpage() else {
            return Vec::new();
        };
        let query = sub.search.text();
        let fonts = installed_fonts();
        if sub.filter == FontFilter::Recommended {
            let candidates: &[&str] = match sub.setting {
                Setting::CodeFont | Setting::EditorFont | Setting::TerminalFont => &[
                    "JetBrains Mono",
                    "SF Mono",
                    "Cascadia Code",
                    "Cascadia Mono",
                    "Fira Code",
                    "Maple Mono",
                    "IBM Plex Mono",
                    "Hack",
                    "Menlo",
                    "Consolas",
                    "Source Code Pro",
                    "Monaco",
                    "Sarasa Mono SC",
                    "Sarasa Term SC",
                ],
                Setting::HeadingFont => &[
                    "New York",
                    "SF Pro",
                    "Inter",
                    "Georgia",
                    "Baskerville",
                    "Palatino",
                    "Iowan Old Style",
                    "Playfair Display",
                    "Merriweather",
                    "Lora",
                    "PingFang SC",
                    "Source Han Serif SC",
                    "Noto Serif CJK SC",
                    "LXGW WenKai",
                    "Songti SC",
                ],
                _ => &[
                    "SF Pro",
                    "Inter",
                    "Helvetica Neue",
                    "PingFang SC",
                    "Source Han Sans SC",
                    "Noto Sans CJK SC",
                    "Hiragino Sans GB",
                    "Microsoft YaHei",
                    "Segoe UI",
                    "New York",
                    "Georgia",
                    "Iowan Old Style",
                    "Source Han Serif SC",
                    "Noto Serif CJK SC",
                    "LXGW WenKai",
                    "Menlo",
                    "JetBrains Mono",
                ],
            };
            let mut result = Vec::new();
            for &target in candidates {
                if let Some(idx) = find_installed_family(target)
                    && !result.contains(&idx)
                    && fonts[idx].matches_query(query)
                {
                    result.push(idx);
                }
            }
            return result;
        }
        fonts
            .iter()
            .enumerate()
            .filter(|(_, family)| {
                let kind_ok = match sub.filter {
                    FontFilter::All => true,
                    FontFilter::Recommended => unreachable!(),
                    FontFilter::System => family.system,
                    FontFilter::Serif => family.serif,
                    FontFilter::Monospace => family.monospace,
                };
                kind_ok && family.matches_query(query)
            })
            .map(|(i, _)| i)
            .collect()
    }
}

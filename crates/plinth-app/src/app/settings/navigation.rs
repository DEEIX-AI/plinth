//! 设置浮层的搜索跳转、分页切换、键盘移动与滚动视口控制。

use super::*;
use crate::layout::{Modules, Section};

/// 详情页随搜索起点暂存，避免隐藏的输入框继续接收按键。
#[derive(Debug)]
pub(super) struct SearchOrigin {
    selected: Setting,
    scroll: f32,
    subpage: Option<ActiveSubpage>,
}

/// 只保留当前查询的匹配顺序。布局可在自己的副本上过滤依赖控件状态的项。
#[derive(Debug)]
pub(super) struct SearchResults {
    query: String,
    modules: Modules,
    locale: u64,
    sections: Vec<(SettingsPage, Section)>,
}

impl SettingsState {
    fn show_search_results(&mut self) {
        // 连续修改查询或没有结果时，取消搜索仍要回到第一次输入前的位置。
        if self.search_origin.is_none() {
            self.search_origin = Some(Box::new(SearchOrigin {
                selected: self.selected,
                scroll: self.scroll,
                subpage: self.subpage.take(),
            }));
        }
        self.scroll = 0.0;
    }

    fn restore_search_origin(&mut self) -> bool {
        let Some(origin) = self.search_origin.take() else {
            return false;
        };
        self.selected = origin.selected;
        self.scroll = origin.scroll;
        self.subpage = origin.subpage;
        true
    }

    pub(super) fn take_subpage_for_cleanup(&mut self) -> Option<ActiveSubpage> {
        let suspended = self.search_origin.take().and_then(|origin| origin.subpage);
        self.subpage.take().or(suspended)
    }

    /// 扫描可能在搜索期间完成，暂存的字体页也要结束刷新。
    pub(super) fn font_subpage_for_refresh(&mut self) -> Option<&mut FontSubpageState> {
        let page = self
            .subpage
            .as_mut()
            .or_else(|| self.search_origin.as_mut()?.subpage.as_mut());
        match page {
            Some(ActiveSubpage::Font(sub)) => Some(sub),
            _ => None,
        }
    }

    pub(super) fn search_sections(&self, modules: Modules) -> Vec<(SettingsPage, Section)> {
        let query = self.search.text().trim();
        let locale = plinth_i18n::locale_rev();
        if let Some(hit) = self.search_cache.borrow().as_ref()
            && hit.query == query
            && hit.modules == modules
            && hit.locale == locale
        {
            return hit.sections.clone();
        }
        #[cfg(test)]
        self.searches.set(self.searches.get() + 1);
        let sections = crate::layout::search_sections(query, modules);
        self.search_cache.replace(Some(Box::new(SearchResults {
            query: query.to_owned(),
            modules,
            locale,
            sections: sections.clone(),
        })));
        sections
    }
}

impl App {
    /// 键盘顺序跟随当前搜索结果、详情页或一级设置列表。
    fn settings_items(&self) -> Vec<Setting> {
        let modules = self.settings_modules();
        if self.settings_searching() {
            self.settings
                .search_sections(modules)
                .into_iter()
                .flat_map(|(_, section)| section.items)
                .collect()
        } else if self.detail_subpage_setting().is_some() {
            self.settings_layout()
                .rows
                .into_iter()
                .map(|row| row.setting)
                .filter(|&s| {
                    !self.setting_dimmed(s)
                        && (s.control() != SettingControl::Button
                            || self
                                .settings_button_spec(s)
                                .is_some_and(|spec| spec.enabled))
                })
                .collect()
        } else {
            let mode = self.status_bar_mode();
            Setting::all(modules)
                .into_iter()
                .filter(|s| s.visible_in_status_mode(mode))
                .collect()
        }
    }

    /// 把焦点移到分类栏顶部的搜索框，全选其中的文字。
    pub(in crate::app) fn focus_settings_search(&mut self) {
        self.clear_writing_preview();
        self.settings_leave_field();
        self.set_recording(false);
        if self.settings.image_draft.is_some() {
            self.change_image_scope();
        }
        self.cancel_image_picker();
        self.settings.search.select_all();
        self.focus = Focus::SettingsSearch;
        self.reset_blink();
        self.request_redraw();
    }

    pub(in crate::app) fn settings_search_changed(&mut self) {
        self.clear_writing_preview();
        self.settings.keyboard = false;
        if self.settings_searching() {
            self.settings.show_search_results();
            if let Some(&first) = self.settings_items().first() {
                self.settings.selected = first;
            }
        } else if self.settings.restore_search_origin() {
            self.validate_restored_settings_location();
        }
        self.request_redraw();
    }

    fn validate_restored_settings_location(&mut self) {
        // 详情页的选中项不在一级列表中。一级设置在搜索期间可能已被隐藏。
        if self.settings.subpage.is_none() {
            let selected = self.settings.selected;
            let items = self.settings_items();
            if !items.contains(&selected) {
                self.settings.selected = items
                    .into_iter()
                    .find(|s| s.page() == selected.page())
                    .unwrap_or_default();
                self.settings.scroll = 0.0;
                return;
            }
        }
        self.settings.scroll = self.settings.scroll.min(self.settings_scroll_area().1);
    }

    /// Esc 和清除按钮都回到搜索起点。退格删完时仍允许接着输入。
    pub(in crate::app) fn cancel_settings_search(&mut self) {
        self.settings.search.set_text("");
        self.settings_search_changed();
        self.focus = if self.settings.subpage.is_some() {
            Focus::Settings
        } else {
            Focus::SettingsSearch
        };
        self.reset_blink();
    }

    /// 从搜索框进入结果列表：键盘焦点回到浮层，选中第一条结果；没有结果时不处理。
    pub(in crate::app) fn settings_enter_results(&mut self) {
        if !self.settings_searching() && self.settings.subpage.is_some() {
            self.focus = Focus::Settings;
            self.request_redraw();
            return;
        }
        let Some(&first) = self.settings_items().first() else {
            return;
        };
        self.settings.selected = first;
        self.settings.keyboard = true;
        self.focus = Focus::Settings;
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    pub(in crate::app) fn settings_open_result(&mut self, setting: Setting) {
        let Some(page) = setting.page() else { return };
        self.settings_show_page(page);
        #[cfg(not(target_arch = "wasm32"))]
        if page == SettingsPage::Extensions && self.extensions_enabled() {
            self.manage_plugin(crate::layout::PluginAction::Browse(
                crate::app::CatalogView::Preferences,
            ));
        }
        if let Some(entry) = setting
            .detail_parent()
            .or_else(|| setting.opens_detail_subpage().then_some(setting))
        {
            self.open_detail_subpage(entry);
            if self.settings_layout().row(setting).is_some() {
                self.settings.selected = setting;
            }
            self.settings.keyboard = true;
            self.settings_scroll_into_view();
            return;
        }
        self.settings.selected = if !setting
            .visible_in_files_visibility(self.config.files_visibility.unwrap_or_default())
        {
            Setting::FilesVisibility
        } else {
            setting
        };
        self.settings.keyboard = true;
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    /// 切换到 `page`，并选中该页的第一项。
    ///
    /// 正在编辑时先离开输入框（见 [`App::settings_leave_field`]）。进入快捷键页时，光标直接
    /// 位于搜索框中。
    pub(in crate::app) fn settings_show_page(&mut self, page: SettingsPage) {
        self.preview_colorway(None);
        self.clear_writing_preview();
        // 未列出的页（模块关闭后正在淡出的那一项）不切换过去。
        if !SettingsPage::listed(self.settings_modules()).any(|listed| listed == page) {
            return;
        }
        self.settings_leave_field();
        if page == SettingsPage::Images {
            self.reload_image_hosts();
        }
        if page != SettingsPage::Images {
            self.settings.image_draft = None;
        }
        self.clear_settings_subpages();
        // 换页即离开搜索结果；选中的结果在该页时仍选中它。
        if self.settings_searching() {
            self.settings.search.set_text("");
            self.settings.scroll = 0.0;
        }
        if let Some(entry) = self.settings.selected.detail_parent() {
            self.settings.selected = entry;
            self.settings.scroll = 0.;
        }
        if self.settings.selected.page() != Some(page) {
            self.settings.selected = page.first();
            self.settings.scroll = 0.0;
            self.settings.error = None;
            self.schedule_broken_font_check(page);
            self.ensure_settings_nav_visible(page, None);
        }
        self.set_recording(false);
        self.focus = if page == SettingsPage::Keys {
            Focus::KeySearch
        } else {
            Focus::Settings
        };
        self.reset_blink();
        self.request_redraw();
    }

    /// 上下移动选中项，`down` 为 `true` 时向下；到达首尾后停止。
    ///
    /// 正在编辑时先离开输入框（见 [`App::settings_leave_field`]）。
    pub(in crate::app) fn settings_move(&mut self, down: bool) {
        self.clear_writing_preview();
        self.settings_leave_field();

        let all = self.settings_items();
        if all.is_empty() {
            return;
        }
        let position = all
            .iter()
            .position(|s| *s == self.settings.selected)
            .unwrap_or(0);
        let next = if down {
            (position + 1).min(all.len() - 1)
        } else {
            position.saturating_sub(1)
        };

        self.settings.keyboard = true;
        // 搜索结果在同一列中，跨页移动不回到顶部。
        if all[next].page() != self.settings.selected.page() && !self.settings_searching() {
            self.settings.scroll = 0.0;
            self.settings.image_draft = None;
            self.settings.error = None;
            if let Some(page) = all[next].page() {
                self.schedule_broken_font_check(page);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !self.settings_searching()
            && self.extensions_enabled()
            && all[next].page() == Some(SettingsPage::Extensions)
        {
            self.manage_plugin(crate::layout::PluginAction::Browse(
                crate::app::CatalogView::Preferences,
            ));
        }
        self.settings.selected = all[next];
        self.set_recording(false);
        self.focus = if all[next] == Setting::KeySearch && !self.settings_searching() {
            Focus::KeySearch
        } else {
            Focus::Settings
        };
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    /// 确保左侧分类栏中的目标行（主分类或子分组）在可视范围内，并顺带收紧 `nav_scroll` 上限。
    pub(in crate::app) fn ensure_settings_nav_visible(
        &mut self,
        page: SettingsPage,
        section: Option<usize>,
    ) {
        let layout = self.settings_layout();
        let max = layout.nav_max_scroll();
        let current = self.settings.nav_scroll.clamp(0.0, max);
        let clip = layout.nav_list_clip;
        let target = section
            .and_then(|idx| {
                layout
                    .nav_sections
                    .iter()
                    .find(|(p, i, _, _)| *p == page && *i == idx)
                    .map(|(_, _, _, r)| *r)
            })
            .or_else(|| {
                layout
                    .pages
                    .iter()
                    .find(|(p, _)| *p == page)
                    .map(|(_, r)| *r)
            });
        let Some(row) = target else {
            self.settings.nav_scroll = current;
            return;
        };
        let drawn_nav = crate::layout::drawn_scroll(self.settings.nav_scroll).clamp(0.0, max);
        let top = row.y - clip.y + drawn_nav;
        let bottom = row.bottom() - clip.y + drawn_nav;
        self.settings.nav_scroll = scroll_to_show(current, top, bottom, clip.h).clamp(0.0, max);
    }

    /// 滚动设置页，使选中的设置项进入可见范围。
    pub(super) fn settings_scroll_into_view(&mut self) {
        self.settings_scroll_setting_into_view(self.settings.selected);
    }

    /// 滚动设置页，使指定设置项进入可见范围。
    pub(in crate::app) fn settings_scroll_setting_into_view(&mut self, setting: Setting) {
        let layout = self.settings_layout();
        let (rect, max_scroll) = if layout.page == SettingsPage::Extensions && !layout.searching {
            let ext = self.extensions_layout_in(&layout);
            let Some(rect) = ext.setting_rect(setting) else {
                return;
            };
            (rect, ext.max_scroll())
        } else {
            let Some(row) = layout.row(setting) else {
                return;
            };
            (row.row, layout.max_scroll())
        };

        // 行的位置已减去滚动量，先换算回内容坐标再比较；上方多露出 `SETTINGS_GROUP_GAP`，
        // 使分组的上沿可见。
        let top = rect.y - layout.body.y + self.settings.scroll - SETTINGS_GROUP_GAP;
        let bottom = rect.bottom() - layout.body.y + self.settings.scroll;

        let scroll = scroll_to_show(self.settings.scroll, top, bottom, layout.body.h);
        self.settings.scroll = scroll.clamp(0.0, max_scroll);
    }

    /// 按滚轮增量 `dy`（逻辑像素）滚动当前页，滚动位置限制在有效范围内。
    pub(in crate::app) fn settings_scroll_by(&mut self, dy: f32) {
        self.settings_scroll_by_in(&self.settings_layout(), dy);
    }

    pub(in crate::app) fn settings_scroll_by_in(&mut self, layout: &SettingsLayout, dy: f32) {
        self.preview_colorway(None);
        self.settings.hover = None;
        self.clear_writing_preview();
        if self.settings.font_subpage().is_some_and(|s| s.show_filters)
            && let Some(panel) = layout
                .font_subpage_layout
                .as_ref()
                .and_then(|s| s.panel.as_ref())
            && let Some(state) = self.settings.font_subpage_mut()
        {
            state.panel_scroll = (panel.offset - dy).clamp(0., panel.max_scroll);
            self.request_redraw();
            return;
        }
        let (_, max) = self.settings_scroll_area_in(layout);
        // 列表收短后（如快捷键页收起一行）滚动量可能超出范围，从有效范围内的位置起算。
        self.settings.scroll = (self.settings.scroll.min(max) - dy).clamp(0.0, max);
        self.settings.scrolled_at = Some(Instant::now());
        self.request_redraw();
    }

    pub(in crate::app) fn settings_scroll_by_at(
        &mut self,
        layout: &SettingsLayout,
        (x, y): (f32, f32),
        dy: f32,
    ) {
        // 主题工坊取色盘浮层打开时锁住底层设置页滚动，避免色块锚点移出视口。
        if layout
            .theme_studio_layout
            .as_ref()
            .and_then(|s| s.color_picker.as_ref())
            .is_some()
        {
            return;
        }
        if self.settings.font_subpage().is_some_and(|s| s.show_filters)
            && let Some(panel) = layout
                .font_subpage_layout
                .as_ref()
                .and_then(|s| s.panel.as_ref())
            && !panel.rect.contains(x, y)
        {
            return;
        }
        if layout.page == SettingsPage::Extensions && !layout.searching {
            let ext = self.extensions_layout_in(layout);
            if ext.detail.is_some_and(|rect| rect.contains(x, y)) {
                self.settings.extension_detail_scroll =
                    (self.settings.extension_detail_scroll.min(ext.detail_max) - dy)
                        .clamp(0., ext.detail_max);
                self.request_redraw();
                return;
            }
            if !ext.scroll_body.contains(x, y) {
                return;
            }
        }
        self.settings_scroll_by_in(layout, dy);
    }

    /// 当前设置页的滚动区域和最大滚动量：快捷键页为命令列表，其他页为正文。
    pub(in crate::app) fn settings_scroll_area(&self) -> (Rect, f32) {
        self.settings_scroll_area_in(&self.settings_layout())
    }

    pub(in crate::app) fn settings_scroll_area_in(&self, layout: &SettingsLayout) -> (Rect, f32) {
        if layout.page == SettingsPage::Keys && !layout.searching {
            let keys = self.keys_layout_for(layout);
            (keys.list, keys.max_scroll())
        } else {
            if layout.page == SettingsPage::Extensions && !layout.searching {
                let ext = self.extensions_layout_in(layout);
                return (ext.scroll_body, ext.max_scroll());
            }
            if let Some(sub) = &layout.font_subpage_layout {
                return (sub.scroll_body, sub.max_scroll());
            }
            if let Some(sub) = &layout.theme_studio_layout {
                return (sub.scroll_body, sub.max_scroll());
            }
            (layout.body, layout.max_scroll())
        }
    }

    /// 处理 `←` `→`（`forward` 为 `true` 时为 `→`）：数值减一或加一，分段控件左右移动。
    pub(in crate::app) fn settings_step(&mut self, forward: bool) {
        let setting = self.settings.selected;
        self.settings.keyboard = true;

        if let Setting::ThemePalette { dark } = setting {
            let step = if forward {
                super::colors::ColorwayStep::Next
            } else {
                super::colors::ColorwayStep::Previous
            };
            self.step_colorway(dark, step);
            return;
        }
        if self.settings_searching() && setting.detail_parent().is_some() {
            if forward {
                self.settings_open_result(setting);
            }
            return;
        }
        match setting.control() {
            SettingControl::Stepper => self.settings_adjust(setting, forward),
            SettingControl::Slider => {
                if setting == Setting::SidebarTransparency {
                    let step = self.sidebar_transparency_step();
                    let next = if forward {
                        (step + 1).min(super::SIDEBAR_TRANSPARENCY_STOPS.len() - 1)
                    } else {
                        step.saturating_sub(1)
                    };
                    self.set_sidebar_transparency(Some(super::SIDEBAR_TRANSPARENCY_STOPS[next]));
                } else {
                    self.settings_adjust(setting, forward);
                }
            }
            SettingControl::Segmented => {
                let Some(labels) = setting.segmented_labels_for(self.body_supports_light()) else {
                    return;
                };
                let current = self.segmented_index(setting);
                // 到两端后停止，不绕回。
                let next = if forward {
                    (current + 1).min(labels.len().saturating_sub(1))
                } else {
                    current.saturating_sub(1)
                };
                self.set_segmented_choice(setting, next);
            }
            SettingControl::Switch => self.settings_set_switch(setting, forward),
            SettingControl::Font if forward => self.settings_open_menu(setting),
            SettingControl::Choice if forward && setting.opens_detail_subpage() => {
                self.settings_open_menu(setting)
            }
            SettingControl::Choice if forward && setting.opens_font_subpage() => {
                self.open_font_subpage(setting);
            }
            SettingControl::Font
            | SettingControl::Text
            | SettingControl::Command
            | SettingControl::Choice
            | SettingControl::Search
            | SettingControl::CopyValue
            | SettingControl::Link
            | SettingControl::Button => {}
        }
    }

    /// 回车或空格激活当前控件。可编辑的滑杆进入数值输入，侧栏透明度滑杆恢复默认。
    pub(in crate::app) fn settings_activate(&mut self) {
        self.settings.keyboard = true;
        let setting = self.settings.selected;
        if self.settings_searching()
            && (setting.detail_parent().is_some()
                || setting.opens_detail_subpage()
                || !setting.visible_in_status_mode(self.status_bar_mode()))
        {
            self.settings_open_result(setting);
            return;
        }

        match setting.control() {
            SettingControl::Font | SettingControl::Text => self.settings_start_editing(setting),
            SettingControl::Switch => self.settings_toggle(setting),
            SettingControl::Command | SettingControl::Choice | SettingControl::Button => {
                self.settings_open_menu(setting)
            }
            SettingControl::CopyValue => self.settings_copy_value(setting),
            SettingControl::Link => self.settings_open_link(setting),
            SettingControl::Stepper | SettingControl::Segmented => self.settings_step(true),
            SettingControl::Slider => {
                if setting == Setting::SidebarTransparency {
                    self.set_sidebar_transparency(None);
                } else if setting.stepper_editable() {
                    self.settings_start_editing(setting);
                }
            }
            SettingControl::Search => self.focus = Focus::KeySearch,
        }
    }
}

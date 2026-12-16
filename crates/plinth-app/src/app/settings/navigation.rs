//! 设置浮层的搜索跳转、分页切换、键盘移动与滚动视口控制。

use super::*;

impl App {
    /// 返回键盘上下移动经过的设置项：搜索时为搜索结果，否则为各页的全部设置项。
    fn settings_items(&self) -> Vec<Setting> {
        let modules = self.settings_modules();
        if self.settings_searching() {
            Setting::found(self.settings.search.text(), modules)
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
        self.clear_settings_subpages();
        self.set_recording(false);
        self.settings.search.select_all();
        self.focus = Focus::SettingsSearch;
        self.reset_blink();
        self.request_redraw();
    }

    /// 搜索框的内容变化后：结果从顶部显示，选中第一条结果；清空后回到选中项所在的页。
    pub(in crate::app) fn settings_search_changed(&mut self) {
        self.clear_writing_preview();
        self.settings.scroll = 0.0;
        self.settings.keyboard = false;
        if let Some(&first) = self.settings_items().first()
            && self.settings_searching()
        {
            self.settings.selected = first;
        }
        self.request_redraw();
    }

    /// 从搜索框进入结果列表：键盘焦点回到浮层，选中第一条结果；没有结果时不处理。
    pub(in crate::app) fn settings_enter_results(&mut self) {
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
        self.clear_settings_subpages();
        self.settings_show_page(page);
        self.settings.selected = if setting.visible_in_status_mode(self.status_bar_mode()) {
            setting
        } else {
            Setting::StatusBarMode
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
        self.clear_writing_preview();
        // 未列出的页（模块关闭后正在淡出的那一项）不切换过去。
        if !SettingsPage::listed(self.settings_modules()).any(|listed| listed == page) {
            return;
        }
        self.settings_leave_field();
        self.clear_settings_subpages();
        // 换页即离开搜索结果；选中的结果在该页时仍选中它。
        if self.settings_searching() {
            self.settings.search.set_text("");
            self.settings.scroll = 0.0;
        }
        if self.settings.selected.page() != Some(page) {
            self.settings.selected = page.first();
            self.settings.scroll = 0.0;
            self.settings.copied = None;
            self.settings.error = self.broken_font(page);
        }
        self.set_recording(false);
        if page == SettingsPage::Agent && !self.settings.agent_probe.probed {
            self.refresh_agent_probe();
        }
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
            self.settings.error = all[next].page().and_then(|page| self.broken_font(page));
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

    /// 滚动设置页，使选中的设置项进入可见范围。
    fn settings_scroll_into_view(&mut self) {
        self.settings_scroll_setting_into_view(self.settings.selected);
    }

    /// 滚动设置页，使指定设置项进入可见范围。
    pub(in crate::app) fn settings_scroll_setting_into_view(&mut self, setting: Setting) {
        let layout = self.settings_layout();
        let (rect, max_scroll) = if layout.page == SettingsPage::Agent && !layout.searching {
            let agent = self.agent_layout(layout.body);
            let Some(&(rect, _)) = agent.parts.iter().find(|(_, part)| {
                matches!(*part, SettingsPart::Copy(s) | SettingsPart::Action(s) | SettingsPart::Link(s) | SettingsPart::Switch(s) if s == setting)
            }) else { return };
            (rect, agent.max_scroll())
        } else if layout.page == SettingsPage::Extensions && !layout.searching {
            let ext = self.extensions_layout(layout.body);
            let Some(&(rect, _)) = ext.parts.iter().find(|(_, part)| {
                matches!(*part, SettingsPart::Action(s) | SettingsPart::Switch(s) if s == setting)
            }) else {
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
        if self.settings.color_picker.is_some() {
            if matches!(self.pointer.drag, Drag::ThemeColor { .. }) {
                return;
            }
            self.settings_leave_field();
        }
        self.clear_writing_preview();
        if self.settings.font_subpage().is_some_and(|s| s.show_filters)
            && let Some(panel) = self
                .settings_layout()
                .font_subpage_layout
                .and_then(|s| s.panel)
            && let Some(state) = self.settings.font_subpage_mut()
        {
            state.panel_scroll = (panel.offset - dy).clamp(0., panel.max_scroll);
            self.request_redraw();
            return;
        }
        let (_, max) = self.settings_scroll_area();
        // 列表收短后（如快捷键页收起一行）滚动量可能超出范围，从有效范围内的位置起算。
        self.settings.scroll = (self.settings.scroll.min(max) - dy).clamp(0.0, max);
        self.settings.scrolled_at = Some(Instant::now());
        self.request_redraw();
    }

    /// 当前设置页的滚动区域和最大滚动量：快捷键页为命令列表，其他页为正文。
    pub(in crate::app) fn settings_scroll_area(&self) -> (Rect, f32) {
        if self.settings.selected.page() == Some(SettingsPage::Keys) {
            let keys = self.keys_layout();
            (keys.list, keys.max_scroll())
        } else {
            let layout = self.settings_layout();
            if layout.page == SettingsPage::Agent && !layout.searching {
                return (layout.body, self.agent_layout(layout.body).max_scroll());
            }
            if layout.page == SettingsPage::Extensions && !layout.searching {
                return (
                    layout.body,
                    self.extensions_layout(layout.body).max_scroll(),
                );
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
            use crate::layout::settings::themes::PaletteSample;
            let (_, selected) = self.theme_swatches(dark);
            let samples = PaletteSample::ALL;
            let next = match samples.iter().position(|&s| Some(s) == selected) {
                Some(i) if forward => (i + 1).min(samples.len() - 1),
                Some(i) => i.saturating_sub(1),
                None if forward => 0,
                None => samples.len() - 1,
            };
            self.select_palette_sample(dark, samples[next]);
            return;
        }
        match setting.control() {
            SettingControl::Stepper => self.settings_adjust(setting, forward),
            SettingControl::Slider => {
                let value = self.sidebar_transparency();
                let next = if forward {
                    (value + 1).min(100)
                } else {
                    value.saturating_sub(1)
                };
                self.set_sidebar_transparency(Some(next));
            }
            SettingControl::Segmented => {
                let Some(labels) = setting.segmented_labels() else {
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
            SettingControl::Choice
                if setting == Setting::ThemeOption(plinth_theme::ThemeOption::Colorway) =>
            {
                use plinth_theme::ThemeOption::Colorway;
                let current = self.theme_option_index(Colorway);
                let last = self.active_theme.options.labels(Colorway).len();
                let next = if forward {
                    (current + 1).min(last)
                } else {
                    current.saturating_sub(1)
                };
                if current != next {
                    self.select_theme_option(Colorway, next, self.theme_rev);
                }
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

    /// 处理 `↩` 或空格：输入框进入编辑，开关切换，格式化命令、「添加语言…」「排除的语言」弹出菜单，
    /// 滑杆恢复默认，步进器和主题项向前一步，版本号复制到剪贴板，链接在浏览器中打开，搜索项把焦点移到
    /// 搜索框。
    pub(in crate::app) fn settings_activate(&mut self) {
        self.settings.keyboard = true;
        let setting = self.settings.selected;
        if self.settings_searching() && !setting.visible_in_status_mode(self.status_bar_mode()) {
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
            SettingControl::Slider => self.set_sidebar_transparency(None),
            SettingControl::Search => self.focus = Focus::KeySearch,
        }
    }
}

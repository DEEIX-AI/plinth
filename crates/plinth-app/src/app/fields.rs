//! 输入框：找出有焦点的单行输入框，编辑、复制和剪切其中的文字。

use super::*;

impl App {
    pub(super) fn run_field_edit_action(&mut self, action: crate::keymap::Action) -> bool {
        use crate::keymap::Action::*;

        match action {
            Copy => self.copy_field(false),
            Cut => self.copy_field(true),
            Paste => self.paste(),
            Undo => self.edit_field(TextField::undo),
            Redo => self.edit_field(TextField::redo),
            SelectAll => self.edit_field(|field| {
                field.select_all();
                false
            }),
            _ => return false,
        }
        true
    }

    /// 返回 `Focus::Prompt` 对应的输入框：文件树中正在输入名字的那一行，或跳转条；都没有时
    /// 返回 `None`。
    fn prompt_field_mut(&mut self) -> Option<&mut TextField> {
        if let Some(entry) = &mut self.panels.name_input {
            return Some(&mut entry.field);
        }

        self.bars.goto_input.as_mut()
    }

    /// 返回当前持有焦点的输入框；焦点不在输入框上时返回 `None`。
    pub(super) fn focused_field(&mut self) -> Option<&mut TextField> {
        if self.has_popup_search_field() {
            return self.popup_search_field_mut();
        }
        match self.focus {
            Focus::Search => Some(&mut self.bars.find.input),
            Focus::Replace => Some(&mut self.bars.find.replace_input),
            Focus::Prompt => self.prompt_field_mut(),
            Focus::GlobalQuery => Some(&mut self.panels.global.query),
            Focus::GlobalReplace => Some(&mut self.panels.global.replace),
            Focus::GlobalInclude => Some(&mut self.panels.global.include),
            Focus::GlobalExclude => Some(&mut self.panels.global.exclude),
            Focus::Picker => {
                if self.overlays.picker.folder_dropdown_open {
                    Some(&mut self.overlays.picker.folder_query)
                } else {
                    Some(&mut self.overlays.picker.input)
                }
            }
            Focus::Setting => self.settings.editing.as_mut().map(|(_, field)| field),
            Focus::ExtensionSearch => Some(&mut self.settings.extension_query),
            Focus::KeySearch => Some(&mut self.settings.keys_query),
            Focus::SettingsSearch => Some(&mut self.settings.search),
            Focus::FontSample => self.settings.font_subpage_mut().map(|sub| &mut sub.sample),
            Focus::FontSearch => self.settings.font_subpage_mut().map(|sub| &mut sub.search),
            Focus::ThemeStudioField => self
                .settings
                .theme_studio_mut()
                .and_then(|sub| sub.editing.as_mut().map(|(_, f)| f)),
            Focus::ThemeStudioSource => self
                .settings
                .theme_studio_mut()
                .map(|sub| &mut sub.source_editor),
            Focus::Dialog => self.overlays.form_dialog.as_mut().map(|d| match d.focus {
                crate::layout::DialogPart::Second => &mut d.second,
                crate::layout::DialogPart::Third => &mut d.third,
                _ => &mut d.name,
            }),
            Focus::TerminalFind => self.terminal.find.as_mut().map(|f| &mut f.field),
            Focus::TerminalRename => self.terminal.rename.as_mut().map(|(_, field)| field),
            Focus::BaseSearch => self.preview.base.active_search_field(),
            Focus::BaseCell => self.preview.base.cell_edit.as_mut().map(|e| &mut e.field),
            Focus::BaseFilterValue => self.preview.base.active_filter_field(),
            Focus::Editor => self.seamless_popover_field_mut(),
            Focus::Tree
            | Focus::Results
            | Focus::Settings
            | Focus::RightSidebar
            | Focus::Terminal => None,
        }
    }

    /// 修改当前输入框；`edit` 返回文字是否发生变化，变化时同步依赖该文字的状态。
    pub(super) fn edit_field(&mut self, edit: impl FnOnce(&mut TextField) -> bool) {
        if self.has_popup_search_field() {
            let changed = self.popup_search_field_mut().is_some_and(edit);
            if changed {
                if let Some(popup) = self.popup_mut() {
                    popup.sync_query();
                }
                self.update_ime_area();
            }
            self.reset_blink();
            self.request_overlay_redraw();
            return;
        }
        let sample_height = if self.focus == Focus::FontSample {
            self.settings
                .font_subpage()
                .map(crate::layout::FontSubpageLayout::row_height)
        } else {
            None
        };
        let Some(field) = self.focused_field() else {
            return;
        };

        if edit(field) {
            match self.focus {
                Focus::Search => {
                    self.bars
                        .search
                        .set_query(self.bars.find.input.text().to_owned());
                    self.search_changed();
                }
                Focus::Replace => self
                    .bars
                    .search
                    .set_replacement(self.bars.find.replace_input.text().to_owned()),
                Focus::GlobalQuery | Focus::GlobalInclude | Focus::GlobalExclude => {
                    self.global_changed(false);
                }
                Focus::Picker => {
                    if self.overlays.picker.folder_dropdown_open {
                        self.refresh_folder_dropdown_options();
                    } else {
                        self.picker_refresh();
                    }
                }
                Focus::Setting => self.settings_live_font(),
                Focus::TerminalFind => self.terminal_find_changed(),
                Focus::SettingsSearch => self.settings_search_changed(),
                Focus::ExtensionSearch => {
                    self.settings.extension_detail_scroll = 0.;
                    self.settings.scroll = 0.;
                    self.settings.snapshots.invalidate_motion();
                }
                Focus::BaseSearch => self.base_search_changed(),
                // 筛选后列表变短，滚动位置回到顶部。
                Focus::KeySearch => {
                    self.settings.scroll = 0.0;
                    self.settings.keys_recorded = false;
                }
                Focus::FontSearch | Focus::FontSample => {
                    let search = self.focus == Focus::FontSearch;
                    if let Some(sub) = self.settings.font_subpage_mut() {
                        sub.custom_error = None;
                        if !search {
                            sub.limit_sample();
                        }
                        // 默认样文有附加字符行。切换时保留列表顶端的字族和行内位置。
                        if search || sub.filters.active(super::settings::FontFilter::Complete) {
                            self.settings.scroll = 0.0;
                        } else if let Some(old) = sample_height {
                            let height = crate::layout::FontSubpageLayout::row_height(sub);
                            if height != old {
                                self.settings.scroll = (self.settings.scroll * height / old)
                                    .min(self.settings_scroll_area().1);
                            }
                        }
                    }
                }
                Focus::ThemeStudioField => {
                    if let Some(sub) = self.settings.theme_studio_mut() {
                        sub.field_error = None;
                    }
                }
                Focus::ThemeStudioSource => {
                    if let Some(sub) = self.settings.theme_studio_mut() {
                        sub.source_dirty = true;
                        sub.source_error = None;
                    }
                }
                Focus::Dialog => {
                    if let Some(dialog) = &mut self.overlays.form_dialog {
                        dialog.error = None;
                    }
                }
                Focus::Prompt => {
                    if let Some(entry) = &mut self.panels.name_input {
                        entry.error = None;
                    }
                }
                _ => {}
            }
        }

        self.reset_blink();
        if (self.focus == Focus::Dialog && self.overlays.form_dialog.is_some())
            || (self.focus == Focus::Picker && self.picker_backdrop_eligible())
        {
            self.request_overlay_redraw();
        } else {
            self.request_redraw();
        }
    }

    /// 复制输入框中选中的文字；`cut` 为 `true` 时同时删除选中的文字。
    pub(super) fn copy_field(&mut self, cut: bool) {
        let Some(text) = self
            .focused_field()
            .filter(|f| !f.is_masked())
            .map(|f| f.selected_text().to_owned())
            .filter(|t| !t.is_empty())
        else {
            return;
        };

        if self.set_clipboard(text, false) && cut {
            self.edit_field(|f| f.delete(Unit::Char, false));
        }
    }
}

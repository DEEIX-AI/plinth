//! 各区域的点击：全局搜索面板、设置浮层、快速打开、输入框、文件树、编辑区。

use super::*;
use crate::app::SidebarHover;
use crate::app::{EditorDrag, SettingsDrag};
use crate::layout::Setting;

impl App {
    /// 处理设置浮层打开时的点击。
    ///
    /// 点在卡片外面（遮罩上）时关闭设置，不会同时点到下方的内容。正在编辑时，点到输入框
    /// 以外的地方先离开输入框（见 [`App::settings_leave_field`]），再处理这次点击。
    pub(super) fn click_settings(&mut self, x: f32, y: f32) {
        self.preview_colorway(None);
        let layout = self.settings_layout();
        let part = self.settings_part_in(&layout, x, y);

        if let Some(panel) = layout
            .font_subpage_layout
            .as_ref()
            .and_then(|s| s.panel.as_ref())
        {
            if !panel.rect.contains(x, y) {
                self.font_toggle_filters();
                if !matches!(
                    part,
                    Some(
                        SettingsPart::FontCatalogSearch
                            | SettingsPart::FontCatalogSearchClear
                            | SettingsPart::FontSample
                            | SettingsPart::FontSampleClear
                    )
                ) {
                    return;
                }
            }
            if part.is_none() {
                return;
            }
        }
        if matches!(part, Some(SettingsPart::PreviewBody)) {
            return;
        }
        if let Some(SettingsPart::Preview(setting)) = part {
            self.show_hover_preview(setting);
            return;
        }
        // 悬停预览不吞掉其他控件的点击，键盘打开的预览仍可点空白处关闭。
        self.dismiss_hover_preview();
        if self.settings.preview.is_some() {
            self.close_writing_preview();
            return;
        }
        self.settings.preview_focus = false;
        if !layout.card.contains(x, y) {
            self.close_settings();
            return;
        }
        // The blank band beside the native buttons moves the window, not the settings content.
        if self.settings.standalone && y < layout.header.y {
            self.click_title_bar(x, y);
            return;
        }
        // 顶部一条的空白处：拖动卡片，正在编辑的输入框保持不变。
        if !self.settings.standalone && part.is_none() && layout.title_strip().contains(x, y) {
            let grab = (x - layout.card.x, y - layout.card.y);
            self.pointer.drag = Drag::Settings(SettingsDrag::Card { grab });
            return;
        }

        if !self.keeps_key_edit(part) {
            self.cancel_key_edit();
        }
        let editing = self.settings.editing.as_ref().map(|(s, _)| *s);
        if editing == Some(Setting::ImageFolder)
            && matches!(part, Some(SettingsPart::Action(Setting::ImageBrowse)))
        {
            // Opening or cancelling the native dialog must not commit the field on blur.
            self.settings_open_menu(Setting::ImageBrowse);
            return;
        }
        if editing == Some(Setting::ImageFolder)
            && matches!(
                part,
                Some(SettingsPart::Action(
                    Setting::ImageBase(_) | Setting::ImageScope
                ))
            )
        {
            self.settings_cancel_field();
        } else if editing.is_some() && part != editing.map(SettingsPart::Field) {
            self.settings_leave_field();
        }
        let studio_editing = self
            .settings
            .theme_studio()
            .and_then(|s| s.editing.as_ref().map(|(f, _)| *f));
        if let Some(editing_field) = studio_editing
            && part
                != Some(SettingsPart::ThemeStudio(
                    crate::app::settings::theme_studio::ThemeStudioPart::FieldEdit(editing_field),
                ))
        {
            self.theme_studio_commit_field();
            if self
                .settings
                .theme_studio()
                .is_some_and(|s| s.editing.is_some())
            {
                let err = self
                    .settings
                    .theme_studio_mut()
                    .and_then(|s| s.field_error.take());
                self.theme_studio_cancel_field();
                if let Some(studio) = self.settings.theme_studio_mut() {
                    studio.field_error = err;
                }
            }
        }

        if self
            .settings
            .theme_studio()
            .is_some_and(|s| s.color_picker.is_some())
        {
            use crate::app::settings::theme_studio::ThemeStudioPart;
            let keep_picker = matches!(
                part,
                Some(SettingsPart::ThemeStudio(
                    ThemeStudioPart::PickerSv
                        | ThemeStudioPart::PickerHue
                        | ThemeStudioPart::PickerAlpha
                        | ThemeStudioPart::PickerSemantic(_)
                        | ThemeStudioPart::PickerSwatch(_)
                        | ThemeStudioPart::PickerClose
                        | ThemeStudioPart::PickerBody
                        | ThemeStudioPart::SwatchToggle(_)
                ))
            );
            if !keep_picker {
                self.theme_studio_close_picker();
                if part.is_none() {
                    return;
                }
            }
        }

        // 鼠标点击之后不再显示键盘选中的底色。
        self.settings.keyboard = false;
        #[cfg(not(target_arch = "wasm32"))]
        if self.focus == Focus::ExtensionSearch
            && !matches!(
                part,
                Some(SettingsPart::Plugin(
                    crate::layout::PluginAction::Search | crate::layout::PluginAction::ClearSearch
                ))
            )
        {
            self.focus = Focus::Settings;
            self.request_redraw();
        }

        // 右边缘的滚动条：没有点到控件时按下即抓住滑块。
        if part.is_none()
            && let Some(grab) = self.settings_scrollbar_at(x, y)
        {
            self.grab_scrollbar(Scrollbar::Settings, grab);
            return;
        }

        self.click_settings_part(part, &layout, editing, x, y);

        self.request_redraw();
    }

    fn click_settings_theme_studio(
        &mut self,
        studio_part: crate::app::settings::theme_studio::ThemeStudioPart,
        x: f32,
        y: f32,
    ) {
        use crate::app::settings::theme_studio::{StudioColorChannel, ThemeStudioPart};
        let studio_editing = self
            .settings
            .theme_studio()
            .and_then(|s| s.editing.as_ref().map(|(f, _)| *f));
        match studio_part {
            ThemeStudioPart::Tab(tab) => self.theme_studio_set_tab(tab),
            ThemeStudioPart::Shuffle => self.theme_studio_shuffle(),
            ThemeStudioPart::Save => self.theme_studio_save(),
            ThemeStudioPart::Reset => self.theme_studio_reset(),
            ThemeStudioPart::SetPolarity(dark) => self.theme_studio_set_polarity(dark),
            ThemeStudioPart::OpenInEditor => self.theme_studio_open_in_editor(),
            ThemeStudioPart::ToggleLock(dim) => self.theme_studio_toggle_lock(dim),
            ThemeStudioPart::RerollLayer(dim) => self.theme_studio_reroll_layer(dim),
            ThemeStudioPart::BuiltinPreset(idx) => self.theme_studio_apply_builtin(idx),
            ThemeStudioPart::StylePreset(id) => self.theme_studio_apply_style(id),
            ThemeStudioPart::ToggleSection(sec) => self.theme_studio_toggle_section(sec),
            ThemeStudioPart::SelectHeading(lvl) => self.theme_studio_select_heading(lvl),
            ThemeStudioPart::SwatchToggle(field) => {
                self.theme_studio_toggle_picker(field);
            }
            ThemeStudioPart::FieldEdit(field) => {
                if studio_editing == Some(field) {
                    self.focus = Focus::ThemeStudioField;
                    self.click_field(x, y);
                } else {
                    self.theme_studio_start_field(field);
                }
            }
            ThemeStudioPart::FieldReset(field) => self.theme_studio_clear_field(field),
            ThemeStudioPart::PickerSv
            | ThemeStudioPart::PickerHue
            | ThemeStudioPart::PickerAlpha => {
                let channel = match studio_part {
                    ThemeStudioPart::PickerSv => StudioColorChannel::Sv,
                    ThemeStudioPart::PickerHue => StudioColorChannel::Hue,
                    _ => StudioColorChannel::Alpha,
                };
                if let Some(rect) = self
                    .settings_layout()
                    .theme_studio_layout
                    .as_ref()
                    .and_then(|s| s.picker_channel_rect(channel))
                {
                    self.pointer.drag =
                        Drag::Settings(SettingsDrag::StudioColorPicker { channel, rect });
                    self.theme_studio_picker_drag(channel, rect, x, y);
                }
            }
            ThemeStudioPart::PickerSemantic(idx) => {
                self.theme_studio_picker_apply_semantic(idx);
            }
            ThemeStudioPart::PickerSwatch(idx) => {
                self.theme_studio_picker_apply_swatch(idx);
            }
            ThemeStudioPart::PickerClose => self.theme_studio_close_picker(),
            ThemeStudioPart::PickerBody => {}
            ThemeStudioPart::MetricStep(metric, delta) => {
                self.theme_studio_step_metric(metric, delta);
            }
            ThemeStudioPart::ChoiceCycle(choice) => self.theme_studio_cycle_choice(choice),
            ThemeStudioPart::FontOpen(slot) => self.open_theme_studio_font_subpage(slot),
            ThemeStudioPart::SourceEditor => {
                self.focus = Focus::ThemeStudioSource;
                self.click_field(x, y);
            }
            ThemeStudioPart::SourceApply => {
                self.theme_studio_apply_source();
            }
            ThemeStudioPart::SourceSync => self.theme_studio_sync_source_from_draft(),
        }
    }

    fn click_settings_part(
        &mut self,
        part: Option<SettingsPart>,
        layout: &crate::layout::SettingsLayout,
        editing: Option<Setting>,
        x: f32,
        y: f32,
    ) {
        match part {
            Some(SettingsPart::Preview(_) | SettingsPart::PreviewBody) => {}
            Some(SettingsPart::Modified) => self.toggle_modified(),
            Some(SettingsPart::AllCategories) => self.modified_page(None),
            Some(SettingsPart::ResetOne(s, workspace)) => self.reset_one(s, workspace),
            Some(SettingsPart::UndoReset) => self.undo_reset(),
            Some(SettingsPart::ConfirmReset) => self.confirm_reset(),
            Some(SettingsPart::Page(page) | SettingsPart::NavToggle(page))
                if self.settings.modified.active =>
            {
                self.modified_page(Some(page))
            }
            Some(SettingsPart::Close) => self.close_settings(),
            Some(SettingsPart::EditActiveTheme) => self.edit_active_theme_file(),
            Some(SettingsPart::SubpageBack) => {
                self.close_settings_subpage();
            }
            Some(SettingsPart::FontChainReset) => self.font_subpage_reset(),
            Some(SettingsPart::TypographyReset) => self.reset_typography_settings(),
            Some(SettingsPart::SourceDiffReset) => self.reset_source_diff_settings(),
            Some(SettingsPart::MotionReset) => self.reset_motion_settings(),
            Some(SettingsPart::FontChainDrag(from)) => {
                self.pointer.drag = Drag::Settings(SettingsDrag::FontChain { from });
                self.focus = Focus::Settings;
                self.update_cursor_icon();
                self.request_redraw();
            }
            Some(SettingsPart::FontChainRemove(i)) => self.font_subpage_remove(i),
            Some(SettingsPart::FontCatalogSearch) => {
                self.focus = Focus::FontSearch;
                self.click_field(x, y);
            }
            Some(SettingsPart::FontSample) => {
                self.focus = Focus::FontSample;
                self.click_field(x, y);
            }
            Some(SettingsPart::FontSampleClear) => self.font_subpage_clear_sample(),
            Some(SettingsPart::FontFacet(facet)) => self.font_clear_facet(facet),
            Some(SettingsPart::FontCatalogSearchClear) => self.font_subpage_clear_search(),
            Some(SettingsPart::FontFilters) => self.font_toggle_filters(),
            Some(SettingsPart::FontImport) =>
            {
                #[cfg(not(target_arch = "wasm32"))]
                if !self.link.shared.font_library.borrow().importing {
                    self.font_toggle_filters();
                    self.pick(crate::app::Pick::Desktop(
                        crate::app::DesktopPick::ImportFonts,
                    ));
                }
            }
            Some(SettingsPart::FontTab(tab)) => self.font_switch_tab(tab),
            Some(SettingsPart::FontPackageAction(idx)) => self.font_package_action(idx),
            Some(SettingsPart::FontCatalogRefresh) => self.font_subpage_refresh_catalog(),
            Some(SettingsPart::FontCatalogFilter(filter)) => {
                self.font_subpage_set_filter(filter);
            }
            Some(SettingsPart::FontCatalogRow(idx)) => self.font_click_catalog_row(idx),
            Some(SettingsPart::NavToggle(page)) => {
                self.settings.toggle_nav_expanded(page);
                if self.settings.selected.page() != Some(page)
                    || self.settings.subpage.is_some()
                    || self.settings_searching()
                {
                    self.settings_show_page(page);
                } else {
                    self.settings.scroll = 0.0;
                    self.settings.selected = page.first();
                    self.settings.keyboard = false;
                }
                let max = self.settings_layout().nav_max_scroll();
                self.settings.nav_scroll = self.settings.nav_scroll.clamp(0.0, max);
                self.ensure_settings_nav_visible(page, None);
                self.request_redraw();
            }
            Some(SettingsPart::Page(page)) => {
                let double = self.click_count(x, y) == 2;
                let collapsible = self.settings_layout().collapsible_pages.contains(&page);
                if double && collapsible {
                    self.settings.toggle_nav_expanded(page);
                }
                if self.settings.selected.page() != Some(page)
                    || self.settings.subpage.is_some()
                    || self.settings_searching()
                {
                    self.settings_show_page(page);
                } else {
                    self.settings.scroll = 0.0;
                    self.settings.selected = page.first();
                    self.settings.keyboard = false;
                }
                let max = self.settings_layout().nav_max_scroll();
                self.settings.nav_scroll = self.settings.nav_scroll.clamp(0.0, max);
                self.ensure_settings_nav_visible(page, None);
                self.request_redraw();
            }
            Some(SettingsPart::NavSection(page, idx)) => {
                if self.settings.selected.page() != Some(page)
                    || self.settings.subpage.is_some()
                    || self.settings_searching()
                {
                    self.settings_show_page(page);
                }
                let layout = self.settings_layout();
                if let Some(&off) = layout.heading_offsets.get(idx) {
                    self.settings.scroll = off.clamp(0.0, layout.max_scroll());
                }
                if let Some(first_setting) = page
                    .visible_sections(self.settings_modules())
                    .into_iter()
                    .filter(|s| s.title.is_some())
                    .nth(idx)
                    .and_then(|s| s.items.into_iter().next())
                {
                    self.settings.selected = first_setting;
                }
                self.settings.keyboard = false;
                self.ensure_settings_nav_visible(page, Some(idx));
                self.settings.scrolled_at = Some(Instant::now());
                self.request_redraw();
            }
            Some(SettingsPart::About(action)) => self.settings_about_action(action),
            Some(SettingsPart::Result(setting)) => self.settings_open_result(setting),
            Some(SettingsPart::Field(setting)) => {
                self.settings.selected = setting;
                if editing == Some(setting) {
                    // 已经在编辑这一项时：点击定位光标，拖动选择文字。
                    self.focus = Focus::Setting;
                    self.click_field(x, y);
                } else if setting.control() == SettingControl::Command {
                    self.settings_open_menu(setting);
                } else {
                    self.settings_start_editing(setting);
                }
            }
            Some(SettingsPart::FontMenu(setting)) => self.settings_open_menu(setting),
            Some(SettingsPart::SidebarTransparency) => {
                self.settings.selected = crate::layout::Setting::SidebarTransparency;
                if let Some(row) = layout.row(self.settings.selected) {
                    let slider = crate::layout::SliderParts::new(row.control);
                    let track = slider.drag_track(x, self.sidebar_transparency_fraction());
                    self.focus = Focus::Settings;
                    self.drag_sidebar_transparency(track, x);
                }
            }
            Some(SettingsPart::Slider(setting)) => {
                self.settings_leave_field();
                self.settings.selected = setting;
                self.focus = Focus::Settings;
                if let Some(row) = layout.row(setting)
                    && let Some(spec) = setting.slider_spec_for(self.body_supports_light())
                {
                    let parts = crate::layout::TickSliderParts::new(row.control);
                    let fraction = spec.fraction(self.slider_value(setting));
                    let track = parts.drag_track(x, fraction);
                    self.drag_setting_slider(setting, track, x);
                }
            }
            Some(SettingsPart::Decrease(setting)) => {
                self.settings.selected = setting;
                self.settings_adjust(setting, false);
            }
            Some(SettingsPart::Increase(setting)) => {
                self.settings.selected = setting;
                self.settings_adjust(setting, true);
            }
            Some(SettingsPart::ThemeMixShuffle) => {
                self.settings.selected = crate::layout::Setting::Theme;
                self.shuffle_theme_mix();
            }
            Some(SettingsPart::ThemeMixSave) => {
                self.settings.selected = crate::layout::Setting::Theme;
                self.save_theme_mix();
            }
            Some(SettingsPart::ThemeMixReset) => {
                self.settings.selected = crate::layout::Setting::Theme;
                self.reset_theme_mix();
            }
            Some(SettingsPart::ThemeStudio(studio_part)) => {
                self.click_settings_theme_studio(studio_part, x, y);
            }
            Some(SettingsPart::Segment(setting, index)) => {
                self.settings.selected = setting;
                self.set_segmented_choice(setting, index);
            }
            Some(SettingsPart::SyncFolderOpen(i)) => {
                if self.pointer.modifiers.alt_key() {
                    self.open_sync_folder_in_new_window(i);
                } else {
                    self.open_sync_folder(i);
                }
            }
            Some(SettingsPart::SyncFolderRename(i)) => self.start_rename_workspace(i),
            Some(SettingsPart::SyncFolderPin(i)) => self.toggle_pin_sync_folder(i),
            Some(SettingsPart::SyncFolderRemove(i)) => self.remove_sync_folder(i),
            #[cfg(not(target_arch = "wasm32"))]
            Some(SettingsPart::ExtensionToggle(i)) => self.toggle_extension(i),
            #[cfg(not(target_arch = "wasm32"))]
            Some(SettingsPart::Plugin(crate::layout::PluginAction::Search)) => {
                self.focus = Focus::ExtensionSearch;
                self.click_field(x, y);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Some(SettingsPart::Plugin(action)) => {
                let menu_target = match action {
                    crate::layout::PluginAction::PageMenu => Some(crate::app::MenuTarget::Desktop(
                        crate::app::input::context_menu::DesktopMenuTarget::ExtensionsPage,
                    )),
                    crate::layout::PluginAction::ItemMenu(i) => {
                        Some(crate::app::MenuTarget::Desktop(
                            crate::app::input::context_menu::DesktopMenuTarget::ExtensionItem(i),
                        ))
                    }
                    _ => None,
                };
                if let Some(target) = menu_target {
                    if self.extensions_enabled() && !self.plugin_transfer_active() {
                        let at = if action == crate::layout::PluginAction::PageMenu
                            && let Some(r) = self.settings_layout().ext_menu
                        {
                            (r.x, r.bottom() + 4.0)
                        } else {
                            self.hits
                                .extensions_parts
                                .rect_of(&SettingsPart::Plugin(action))
                                .map_or((x, y), |r| (r.x, r.bottom() + 4.0))
                        };
                        self.open_context_menu(target, at);
                    }
                } else {
                    self.manage_plugin(action);
                }
            }
            Some(SettingsPart::Switch(setting)) => {
                self.settings.selected = setting;
                self.settings_toggle(setting);
            }
            Some(SettingsPart::StatusBarReset) => {
                self.reset_status_bar_defaults();
            }
            Some(SettingsPart::Colorway(dark, action)) => self.choose_colorway(dark, action),
            Some(SettingsPart::Action(setting)) => self.settings_open_menu(setting),
            Some(SettingsPart::Record) => self.toggle_recording(),
            Some(
                part @ (SettingsPart::KeyRow(_)
                | SettingsPart::KeyClear
                | SettingsPart::KeyReset(_)
                | SettingsPart::KeyResetAll
                | SettingsPart::KeySave
                | SettingsPart::KeyCancel),
            ) => self.click_keys_part(part),
            Some(SettingsPart::KeySearch) => {
                self.set_recording(false);
                self.focus = Focus::KeySearch;
                self.click_field(x, y);
            }
            Some(SettingsPart::KeySearchClear) => {
                self.settings.keys_query.set_text("");
                self.settings.keys_recorded = false;
                self.settings.scroll = 0.0;
                self.set_recording(false);
                self.focus = Focus::KeySearch;
                self.reset_blink();
            }
            Some(SettingsPart::SearchField) => {
                self.focus_settings_search();
                self.click_field(x, y);
            }
            Some(SettingsPart::SearchClear) => {
                self.settings_leave_field();
                self.set_recording(false);
                self.cancel_settings_search();
            }
            Some(SettingsPart::Copy(setting)) => self.settings_copy_value(setting),
            Some(SettingsPart::Link(setting)) => self.settings_open_link(setting),
            None => {
                // 点在卡片内的空白处：落在某一行上时选中该行，焦点回到浮层。
                if let Some(row) = layout.rows.iter().find(|r| r.row.contains(x, y)) {
                    self.settings.selected = row.setting;
                }
                if matches!(
                    self.focus,
                    Focus::Setting
                        | Focus::FontSearch
                        | Focus::FontSample
                        | Focus::ThemeStudioField
                        | Focus::ThemeStudioSource
                ) {
                    self.focus = Focus::Settings;
                }
            }
        }
    }

    /// 是否已处理对快速打开面板的点击。
    ///
    /// 点在面板内交给面板处理；点在面板外则关闭面板，不会同时点到下方的内容。
    /// 面板没有打开时返回 `false`。
    pub(super) fn click_picker(&mut self, x: f32, y: f32) -> bool {
        if !self.overlays.picker.open {
            return false;
        }

        let rect = self.layout.picker;

        if self.property_input_at(x, y) {
            self.click_field(x, y);
            return true;
        }

        if !rect.contains(x, y) {
            self.dismiss_picker_or_popover();
            return true;
        }

        let parts = crate::app::workspace::picker::picker_parts(self, rect);

        if let Some(&part) = self.hits.picker_parts.at(x, y) {
            match part {
                crate::app::PickerPart::SearchInput => {
                    self.overlays.picker.dismiss_active_popover();
                    self.focus = Focus::Picker;
                    self.click_field(x, y);
                    self.request_overlay_redraw();
                }
                crate::app::PickerPart::FolderDropdownInput => {
                    self.overlays.picker.folder_dropdown_open = true;
                    self.focus = Focus::Picker;
                    self.click_field(x, y);
                    self.request_overlay_redraw();
                }
                crate::app::PickerPart::DismissFolderDropdown => {
                    self.overlays.picker.folder_dropdown_open = false;
                    self.focus = Focus::Picker;
                    if parts.bar.contains(x, y) {
                        self.click_field(x, y);
                    }
                    self.request_overlay_redraw();
                }
                other => {
                    self.focus = Focus::Picker;
                    self.press_picker_part(other);
                }
            }
            return true;
        }

        if parts.bar.contains(x, y)
            && self
                .overlays
                .picker
                .property
                .as_ref()
                .is_none_or(|p| !p.calendar())
            || self
                .overlays
                .picker
                .property
                .as_ref()
                .is_some_and(|p| !p.calendar() && !p.choices())
        {
            self.focus = Focus::Picker;
            // 位置浮窗的标题行没有输入框：筛选文字直接打字输入。
            if self.overlays.picker.places.is_none() {
                self.click_field(x, y);
                if self.picker_backdrop_eligible() {
                    self.request_overlay_redraw();
                } else {
                    self.request_redraw();
                }
            }
            return true;
        }

        self.focus = Focus::Picker;

        let scroll = if self.product_search_dialog() {
            crate::layout::drawn_scroll(self.overlays.picker.scroll)
        } else {
            self.overlays.picker.scroll
        };
        if parts.list.contains(x, y)
            && let Some(index) = parts.row_at(y, scroll)
        {
            if self.picker_lists_commands() && self.overlays.picker.command_rows_pending {
                return true;
            }
            if index < self.overlays.picker.hits.len() {
                self.overlays.picker.selected = index;
                self.picker_accept();
            } else if index == 0
                && self.overlays.picker.is_templates()
                && self.overlays.picker.hits.is_empty()
                && self.overlays.picker.input.text().trim().is_empty()
            {
                self.picker_accept();
            }
        }

        true
    }

    /// 是否已处理对侧栏顶部切换按钮或搜索面板的点击。
    pub(super) fn click_panel(&mut self, x: f32, y: f32) -> bool {
        if self.preview.markdown.diagram.is_none()
            && self.layout.outline.contains(x, y)
            && !(self.panels.sidebar.peek
                && !self.panels.sidebar.visible
                && self.layout.sidebar.contains(x, y))
        {
            if self.panels.sidebar.visible
                && self.layout.sidebar.contains(x, y)
                && self.layout.splitter.contains(x, y)
            {
                return false;
            }
            if let Some(&target) = self.hits.outline.at(x, y) {
                self.press_outline(target);
            } else if self.outline_list().contains(x, y) {
                self.focus = Focus::Outline;
            }
            self.request_redraw();
            return true;
        }

        let sidebar = self.layout.sidebar;

        let spilled = self.in_result_overflow(x, y);
        if sidebar.right() <= 0.0 || !(sidebar.contains(x, y) || spilled) {
            return false;
        }

        // 点击切换按钮：已在该页时也把焦点交给它（文件树或搜索输入框）。
        if let Some(view) = hit(&self.sidebar_tabs(), x, y) {
            match view {
                SidebarView::Files => self.show_files(),
                SidebarView::Search => self.open_global_search(false),
            }

            return true;
        }
        if let Some(target) = self.notebook_sidebar_at(x, y) {
            self.press_notebook_sidebar(target);
            return true;
        }
        if self.hits.sidebar_header.at(x, y) == Some(&crate::app::hits::SidebarHeaderHit::Project) {
            self.open_project_menu();
            return true;
        }

        if !self.panel_shown() || (y < self.panel_rect().y) {
            return false;
        }

        // 分隔条在侧栏右边缘，由后面的分支处理；写全名的结果行覆盖在分隔条之上。
        if self.panels.sidebar.visible
            && self.layout.splitter.contains(x, y)
            && !self.over_result_overflow_row(y)
        {
            return false;
        }

        match self.panel_hover_at(x, y) {
            Some(Hover::Sidebar(SidebarHover::Panel(button))) => self.press_panel_button(button),
            Some(Hover::Sidebar(SidebarHover::RowAction(index, action))) => {
                self.press_row_action(index, action)
            }
            Some(Hover::Sidebar(SidebarHover::Result(index))) => {
                let double = self.click_count(x, y) == 2;
                self.click_result(index, double);
            }
            _ => {
                if let Some(focus) = self.field_at(x, y) {
                    self.focus = focus;
                    self.click_field(x, y);
                }
            }
        }

        self.request_redraw();
        true
    }

    /// 处理对当前输入框的点击：单击放置光标（按住 `Shift` 时扩展选区），双击选词，三击全选。
    pub(in crate::app) fn click_field(&mut self, x: f32, y: f32) {
        let count = self.click_count(x, y);
        let shift = self.pointer.modifiers.shift_key();

        let Some(field) = self.focused_field() else {
            return;
        };
        let pos = field.view.position_at_point(x, y);

        match count {
            2 => field.select_word_at(pos),
            3 => field.select_all(),
            _ => {
                field.set_caret(pos, shift);
                self.pointer.drag = Drag::Editor(EditorDrag::Field);
            }
        }

        self.reset_blink();
    }

    /// 处理在文件树一行上的按下：先选中该行。
    ///
    /// 松开时没有拖动才算单击，拖动则表示移动选中的各项（见 `TreeDrag`）。
    ///
    /// `⌘` 单击把这一行加入或移出选区，`⇧` 单击选中从上次单击的行到这一行；这两种只改选区，
    /// 不打开文件、不拖动。按在已经多选的一行上时先保留选区，好拖动全部；松开时没有拖动才只选
    /// 这一行。
    pub(super) fn click_tree(&mut self, x: f32, y: f32) {
        self.focus = Focus::Tree;
        let (command, shift) = (self.command_held(), self.pointer.modifiers.shift_key());

        // 点击侧栏空白回到开始页，保留已打开的文稿和未保存的改动。
        if self.tree_blank_at(y) {
            let count = self.click_count(x, y);
            if command || shift {
                return;
            }
            if self.window.standalone_doc {
                if let Some(ws) = self.sidebar_tree_mut() {
                    ws.select(None);
                }
                self.request_redraw();
            } else if self.notebook_sidebar() {
                if count == 2
                    && self
                        .editor
                        .workspace
                        .as_ref()
                        .is_some_and(|ws| ws.rows().is_empty())
                {
                    if let Some(ws) = &mut self.editor.workspace {
                        ws.select(None);
                    }
                    self.start_new_entry(false);
                }
            } else if let Some(ws) = &mut self.editor.workspace {
                ws.select(None);
                if count == 2 {
                    self.start_new_entry(false);
                }
            }
            return;
        }

        let Some(index) = self.tree_row_at(y) else {
            return;
        };
        let count = self.click_count(x, y);
        let sticky = self.tree_sticky_at(y).map(|s| s.level);
        let segment = self.tree_segment_at(index, x);
        let Some(ws) = self.sidebar_tree_mut() else {
            return;
        };
        if command {
            ws.toggle_selected(index);
            return;
        }
        if shift {
            ws.select_range(index);
            return;
        }
        if !(ws.multi_selected() && ws.is_selected(index)) {
            ws.select_segment(index, segment.as_deref());
        }
        let mut drag = TreeDrag::new(ws, index, (x, y));
        drag.sticky = sticky;
        drag.keep = count == 2;
        self.begin_exclusive_drag(drag_session::ActiveDragKind::Tree);
        self.panels.tree.drag = Some(drag);
    }

    /// 处理对编辑区窗口坐标 (`x`, `y`)（逻辑像素）处的点击：放置光标，双击选词，三击或点击行号栏
    /// 选中整行。
    ///
    /// `⌘` 单击转到定义，其他平台上为 `Ctrl` 单击。
    pub(super) fn click_editor(&mut self, x: f32, y: f32) {
        let l = self.layout;

        if self.click_diff(x, y) {
            return;
        }
        self.focus = Focus::Editor;
        self.ime.preedit.clear();

        // 差异、图片、表格这类不显示文本的标签：点击只拿焦点，表格底部的工作表标签例外，
        // 点它会换工作表。
        // 文档中的文本看不见，在它上面放光标、转到定义都没有意义，放了光标还会把视图滚到看不见
        // 的光标那里。
        if !self.active_shows_text() {
            self.click_table(x, y);
            return;
        }

        let Some(pos) = self.pos_at(x.max(l.text.x), y) else {
            return;
        };

        let count = self.click_count(x, y);

        // `⇧⌥` 按下拖动框出一列；`⌥` 单击添加或移除一个光标，按住拖动则添加一个选区。
        let (shift, alt) = (
            self.pointer.modifiers.shift_key(),
            self.pointer.modifiers.alt_key(),
        );
        if alt && !l.gutter.contains(x, y) {
            if shift {
                self.start_column_drag(x, y);
            } else if count == 1 {
                let before = self.editor.active().map(|d| d.selections().0.len());
                self.toggle_cursor(pos);
                // 点在已有的光标上是移除，不继续拖动。
                let added = self.editor.active().map(|d| d.selections().0.len()) > before;
                if added {
                    self.pointer.drag = Drag::Editor(EditorDrag::AddSelect { origin: pos });
                }
            }
            return;
        }

        // 点在行号栏上选中整行。
        let count = if l.gutter.contains(x, y) { 3 } else { count };
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        doc.goal_cell = None;
        // 普通的点击回到单光标（`⇧` 单击扩展的也只是主选区）；点之前的选区可以用 `⌘U` 退回。
        doc.record_cursors();
        doc.collapse_selections();

        match count {
            2 => {
                let (a, b) = movement::word_at(doc.text(), pos);
                doc.selection = Selection::new(a, b);
                self.pointer.drag = Drag::Editor(EditorDrag::Select {
                    by_word: true,
                    origin: (a, b),
                });
            }
            3 => {
                let (line, _) = doc.text().pos_to_line_col(pos);
                let span = doc.text().line_span(line);
                doc.selection = Selection::new(span.start, span.end);
                self.pointer.drag = Drag::Editor(EditorDrag::SelectLine { line });
            }
            _ => {
                let anchor = if shift { doc.selection.anchor } else { pos };
                doc.selection = Selection::new(anchor, pos);
                self.pointer.drag = Drag::Editor(EditorDrag::Select {
                    by_word: false,
                    origin: (anchor, anchor),
                });
            }
        }
    }

    /// 在窗口坐标 (`x`, `y`)（逻辑像素）处开始列选择：先在这里放一个光标，拖动时框出一列。
    pub(super) fn start_column_drag(&mut self, x: f32, y: f32) {
        self.focus = Focus::Editor;
        self.ime.preedit.clear();
        let x = x.max(self.layout.text.x);
        if let Some(anchor) = self.line_cell_at(x, y) {
            if let Some(doc) = self.editor.active_mut() {
                doc.record_cursors();
            }
            self.pointer.drag = Drag::Editor(EditorDrag::Columns { anchor });
            self.drag_columns(x, y, anchor);
        }
    }
}

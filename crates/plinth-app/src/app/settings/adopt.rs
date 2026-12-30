//! 采用配置文件中的新配置：按变化的项更新本窗口。

use super::*;

impl App {
    /// 改用配置文件中刚写好的配置 `config`，按变化的项更新本窗口。
    ///
    /// `config` 由另一个窗口写入，或者是本窗口写回时文件中带有手动修改的项。更新的内容包括字体和
    /// 字号、Tab 宽度、主题和各开关，效果与在本窗口的设置页中修改相同，只是不再写文件。
    pub(crate) fn adopt_config(&mut self, config: Config) {
        let old = std::mem::replace(&mut self.config, config);
        if old.markdown_default_view != self.config.markdown_default_view {
            // 只更新后续加载的文档，保留已打开标签各自的视图。
            Self::apply_markdown_default_view(&mut self.editor, &self.config, &self.state);
        }
        if self.config.ui_developer_mode != Some(true)
            || self.config.ui_markdown_input_trace != Some(true)
        {
            self.clear_input_trace();
        }
        if old.telemetry_enabled != self.config.telemetry_enabled {
            crate::usage::configure(self.config.telemetry_enabled != Some(false));
        }
        self.check_image_upload_permission();
        let new = &self.config;
        if old.auto_save != new.auto_save || old.save_on_switch != new.save_on_switch {
            self.reset_auto_save();
        }
        if old.shortcuts != self.config.shortcuts {
            self.reinstall_keymap();
        }
        let new = &self.config;
        let zoom = old.ui_zoom != new.ui_zoom;
        let fonts = old.editor_font != new.editor_font
            || old.ui_advanced_fonts != new.ui_advanced_fonts
            || old.ui_latin_font != new.ui_latin_font
            || old.ui_cjk_font != new.ui_cjk_font
            || old.editor_latin_font != new.editor_latin_font
            || old.editor_cjk_font != new.editor_cjk_font
            || old.markdown_latin_font != new.markdown_latin_font
            || old.markdown_cjk_font != new.markdown_cjk_font
            || old.ui_font != new.ui_font
            || old.ui_size != new.ui_size
            || old.markdown_body_font != new.markdown_body_font
            || old.markdown_heading_font != new.markdown_heading_font
            || old.editor_size != new.editor_size
            || old.markdown_custom_font_size != new.markdown_custom_font_size
            || old.markdown_font_size != new.markdown_font_size
            || old.terminal_font != new.terminal_font
            || old.terminal_size != new.terminal_size;
        let theme = (old.theme != new.theme || old.dark_theme != new.dark_theme)
            || old.light_theme != new.light_theme
            || old.theme_colors != new.theme_colors
            || old.theme_colorways != new.theme_colorways
            || old.theme_rhythms != new.theme_rhythms
            || old.theme_options != new.theme_options
            || old.ui_accent_color != new.ui_accent_color;
        let tab_width = (old.tab_width != new.tab_width)
            .then_some(new.tab_width)
            .flatten();
        let markdown_indent = (old.markdown_indent_size != new.markdown_indent_size).then(|| {
            new.markdown_indent_size
                .map(plinth_config::MarkdownIndentSize::spaces)
        });
        let terminal = old.terminal_minimum_contrast != new.terminal_minimum_contrast
            || old.terminal_bold_is_bright != new.terminal_bold_is_bright;
        let (wrap, sticky) = (
            old.word_wrap != new.word_wrap,
            old.sticky_scroll != new.sticky_scroll,
        );
        let images = old.remote_images_enabled() != new.remote_images_enabled();
        let writing_focus = old.markdown_focus != new.markdown_focus;
        let minimap = old.minimap != new.minimap
            || old.line_numbers != new.line_numbers
            || old.status_bar != new.status_bar
            || old.ui_menu_button != new.ui_menu_button
            || old.ui_native_menus != new.ui_native_menus
            || old.outline != new.outline;
        let hide_outline = old.outline != new.outline && new.outline == Some(false);
        let stop_preview_tabs =
            old.preview_on_click != new.preview_on_click && new.preview_on_click == Some(false);
        let compact = old.compact_folders != new.compact_folders;
        let hidden_changed = old.files_show_hidden != new.files_show_hidden;
        let file_excludes = old.files_exclude != new.files_exclude
            || old.files_visibility != new.files_visibility
            || old.files_show_hidden != new.files_show_hidden
            || old.files_respect_gitignore != new.files_respect_gitignore
            || old.files_filter_mode != new.files_filter_mode
            || old.files_show_notes != new.files_show_notes
            || old.files_show_attachments != new.files_show_attachments
            || old.files_show_config != new.files_show_config
            || old.files_show_code != new.files_show_code
            || old.files_custom_formats != new.files_custom_formats;
        let sort_order_changed = old.file_tree_sort_order != new.file_tree_sort_order;
        let word_unit_changed = old.ui_word_count_unit != new.ui_word_count_unit;
        let spell_changed = old.markdown_spell_check != new.markdown_spell_check
            || old.markdown_spell_check_dictionary != new.markdown_spell_check_dictionary;
        let front_matter_changed = old.markdown_front_matter_view != new.markdown_front_matter_view
            || old.markdown_hide_empty_front_matter != new.markdown_hide_empty_front_matter;
        let markdown_parse_changed = old.markdown_preserve_line_breaks
            != new.markdown_preserve_line_breaks
            || old.markdown_strict_mode != new.markdown_strict_mode
            || old.markdown_ext_highlight != new.markdown_ext_highlight
            || old.markdown_ext_super_sub != new.markdown_ext_super_sub
            || old.markdown_ext_wiki_links != new.markdown_ext_wiki_links
            || old.markdown_ext_footnotes != new.markdown_ext_footnotes
            || old.markdown_ext_callouts != new.markdown_ext_callouts
            || old.markdown_ext_comments != new.markdown_ext_comments
            || old.markdown_ext_emoji != new.markdown_ext_emoji
            || old.markdown_ext_autolink != new.markdown_ext_autolink
            || old.markdown_ext_toc != new.markdown_ext_toc
            || old.markdown_math_enabled != new.markdown_math_enabled
            || old.markdown_math_single_dollar != new.markdown_math_single_dollar
            || old.markdown_math_latex_delimiters != new.markdown_math_latex_delimiters;
        let default_eol_changed = old.default_line_ending != new.default_line_ending;
        let diff_layout = old.diff_inline != new.diff_inline;
        // 窗口字体同步。
        let language = old.language != new.language;
        if language {
            crate::set_locale(new.language.unwrap_or_default().resolve());
            #[cfg(target_os = "macos")]
            crate::macos::refresh_menu_titles();
        }
        let title_bar = old.ui_native_title_bar != new.ui_native_title_bar;
        let terminal_module = old.terminal_enabled != new.terminal_enabled;
        let stop_terminal = terminal_module && new.terminal_enabled == Some(false);
        let experimental_extensions_changed =
            old.experimental_extensions != new.experimental_extensions;
        if language || (experimental_extensions_changed && !self.extensions_enabled()) {
            self.advance_language_choice();
        }

        if fonts || language {
            // 别的窗口已经用上了这些字体，这里也用得上；万一用不上，留着原来的字体。
            let _ = self.apply_fonts();
        }
        if zoom {
            self.apply_zoom();
        }
        if let Some(width) = tab_width {
            self.editor.tab_width = width;
            self.ensure_caret_visible();
        }
        if let Some(spaces) = markdown_indent {
            self.editor.set_markdown_indent(spaces);
            self.ensure_caret_visible();
        }
        if theme {
            self.apply_theme(self.config.theme.unwrap_or(ThemeChoice::Auto));
        } else if terminal {
            self.terminal_theme_changed();
        }
        if sticky {
            self.caches.sticky_cache = None;
        }
        if wrap {
            self.word_wrap_changed();
        }
        let _ = minimap || terminal_module;
        if hide_outline {
            self.outline_disabled();
        }
        if stop_preview_tabs {
            self.preview_tab = None;
        }
        if compact {
            self.apply_compact_folders();
        }
        if default_eol_changed {
            self.editor.default_line_ending = self
                .config
                .default_line_ending
                .map(plinth_config::DefaultEol::to_line_ending);
        }
        if file_excludes {
            self.apply_file_filters();
        }
        if hidden_changed {
            self.panels.tree.motion = None;
        }
        if sort_order_changed {
            self.apply_file_tree_sort_order();
        }
        if word_unit_changed {
            self.status.words.done = None;
            self.status.words.read_done = None;
            self.track_words();
        }
        if spell_changed {
            self.invalidate_spelling();
        }
        if front_matter_changed {
            self.preview.markdown.property_layout_dirty = true;
        }
        if markdown_parse_changed {
            self.advance_markdown();
        }
        if old.markdown_collapsible_headings.unwrap_or(true)
            != self.markdown_collapsible_headings_on()
        {
            self.on_markdown_collapsible_headings_changed();
        }
        if diff_layout {
            self.apply_diff_layout();
        }
        plinth_editor::proxy::set_proxy_mode(plinth_editor::proxy::mode_from_config(
            self.config.system_proxy,
            self.config.network_proxy.as_deref(),
        ));
        self.sync_update_settings();
        if images {
            self.preview.markdown.forget_images();
        }
        if writing_focus {
            self.apply_markdown_focus(self.config.markdown_focus_mode().is_on());
        }
        if stop_terminal {
            self.stop_terminal();
        }
        // 模块关闭后它的那一页不再列出：设置停在该页时回到「通用」。
        if self.settings.open
            && let Some(page) = self.settings.selected.page()
            && !SettingsPage::listed(self.settings_modules()).any(|p| p == page)
        {
            self.settings_show_page(SettingsPage::General);
        }
        if title_bar {
            self.sync_title_bar();
        }
        self.refresh_project_markdown();
        if experimental_extensions_changed || (language && self.extensions_enabled()) {
            self.sync_extensions();
        }
        self.relayout();
        self.request_redraw();
    }

    /// 设置何时显示空格和制表符。
    pub(in crate::app) fn set_render_whitespace(
        &mut self,
        choice: plinth_config::RenderWhitespace,
    ) {
        self.config.render_whitespace = Some(choice);
        self.save_config();
        self.request_redraw();
    }

    /// 设置新建终端时运行的命令（`terminal.shell`）；`None` 表示系统默认。已打开的终端不受影响。
    pub(in crate::app) fn set_terminal_shell(&mut self, command: Option<String>) {
        self.settings.selected = Setting::TerminalShell;
        self.config.terminal_shell = command;
        self.save_config();
        self.request_redraw();
    }

    /// 设置终端面板的位置：`right` 为编辑区右侧，否则为下方。
    pub(in crate::app) fn set_terminal_position(&mut self, right: bool) {
        if right != self.terminal_right() {
            self.toggle_terminal_position();
        }
    }

    /// 设置终端标签的位置：`right` 为右侧，否则为顶部。
    pub(in crate::app) fn set_terminal_tab_position(&mut self, right: bool) {
        self.settings.selected = Setting::TerminalTabPosition;
        if right == (self.config.terminal_vertical_tabs == Some(true)) {
            return;
        }
        self.config.terminal_vertical_tabs = Some(right);
        self.relayout();
        self.save_config();
        self.request_redraw();
    }

    /// 设置终端中用作 Meta 键的 ⌥。
    pub(in crate::app) fn set_option_as_meta(&mut self, choice: plinth_config::OptionAsMeta) {
        self.config.option_as_meta = Some(choice);
        self.save_config();
        self.request_redraw();
    }
}

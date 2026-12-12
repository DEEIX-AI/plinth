//! 设置页的布尔开关、文件树过滤策略与行尾配置更新。

use super::*;

impl App {
    /// 返回当前工作区应启用的（仅显示受支持文件，自定义排除列表）。
    pub(crate) fn effective_file_filters(&self) -> (bool, &[String]) {
        match self.config.files_visibility {
            Some(plinth_config::FileTreeVisibility::All) => (false, &[]),
            Some(plinth_config::FileTreeVisibility::SupportedOnly) => {
                (true, &self.config.files_exclude)
            }
            None | Some(plinth_config::FileTreeVisibility::Custom) => {
                (false, &self.config.files_exclude)
            }
        }
    }

    /// 把当前的 `files.visibility` 与 `files.exclude` 应用到工作区文件树、⌘P 索引与全局搜索。
    pub(in crate::app) fn apply_file_filters(&mut self) {
        let supported_only =
            self.config.files_visibility == Some(plinth_config::FileTreeVisibility::SupportedOnly);
        let excludes: Vec<String> = match self.config.files_visibility {
            Some(plinth_config::FileTreeVisibility::All) => Vec::new(),
            _ => self.config.files_exclude.clone(),
        };
        if let Some(ws) = &mut self.editor.workspace {
            ws.set_supported_only(supported_only);
            ws.set_excludes(&excludes);
        }
        self.overlays.picker.index.set_excludes(&excludes);
        if self.overlays.picker.open {
            self.picker_refresh();
        }
        if !self.panels.global.query.text().is_empty() {
            self.run_global_search();
        }
    }

    /// 设置新建文档的默认行尾风格（LF / CRLF）。
    pub(in crate::app) fn set_default_line_ending(&mut self, eol: plinth_config::DefaultEol) {
        self.config.default_line_ending = Some(eol);
        self.editor.default_line_ending = Some(eol.to_line_ending());
        self.save_config();
        self.request_redraw();
    }

    /// 切换滚动粘滞标题栏（命令面板与快捷键用）。
    pub(in crate::app) fn toggle_sticky_scroll(&mut self) {
        let next = self.config.sticky_scroll == Some(false);
        self.config.sticky_scroll = Some(next);
        self.caches.sticky_cache = None;
        self.save_config();
        self.request_redraw();
    }

    /// 切换编辑区右侧缩略图（命令面板与快捷键用）。
    pub(in crate::app) fn toggle_minimap(&mut self) {
        let next = self.config.minimap != Some(true);
        self.config.minimap = Some(next);
        self.relayout();
        self.save_config();
        self.request_redraw();
    }

    /// 设定写作专注模式（关闭 / 当前句 / 当前段），并同步切换侧栏专注态。
    pub(in crate::app) fn set_markdown_focus_mode(&mut self, mode: plinth_config::FocusMode) {
        let was_on = self.config.markdown_focus_mode().is_on();
        self.config.markdown_focus = Some(mode);
        let is_on = mode.is_on();
        if was_on != is_on {
            self.apply_markdown_focus(is_on);
        }
        if self.config.markdown_typewriter_sync_focus == Some(true) {
            self.config.markdown_typewriter = Some(is_on);
        }
        self.reset_settings_demos();
        self.save_config();
        self.request_redraw();
    }

    /// 按命令快捷键在「关闭 ↔ 当前段」（或已开启当前句时切回关闭）间切换专注模式。
    pub(in crate::app) fn toggle_markdown_focus_mode(&mut self) {
        let next = if self.config.markdown_focus_mode().is_on() {
            plinth_config::FocusMode::Off
        } else {
            plinth_config::FocusMode::Paragraph
        };
        self.set_markdown_focus_mode(next);
    }

    /// 设定实时排版视图单击链接时的行为（编辑 vs 打开）。
    pub(in crate::app) fn set_markdown_link_click(
        &mut self,
        behavior: plinth_config::LinkClickBehavior,
    ) {
        self.config.markdown_link_click = Some(behavior);
        self.save_config();
        self.request_redraw();
    }

    /// 设置文件树的可见范围预设。
    pub(in crate::app) fn set_files_visibility(
        &mut self,
        visibility: plinth_config::FileTreeVisibility,
    ) {
        self.config.files_visibility = Some(visibility);
        self.apply_file_filters();
        self.save_config();
        self.request_redraw();
    }
    /// 开关 `setting` 当前是否开启。
    pub(crate) fn switch_on(&self, setting: Setting) -> bool {
        match setting {
            Setting::RestoreWindow => self.config.restore_window != Some(false),
            Setting::RemoteImages => self.config.markdown_remote_images != Some(false),
            Setting::StatusBar => self.status_bar_shown(),
            Setting::HideMarkdownExt => self.config.ui_hide_markdown_extension != Some(false),
            Setting::UiAnimations => self.animations_on(),
            Setting::AppMenuButton => self.app_menu_button_shown(),
            Setting::SelectionToolbar => self.config.markdown_selection_toolbar != Some(false),
            Setting::MarkdownAutoPair => self.markdown_auto_pair(),
            Setting::MarkdownShortcuts => self.config.markdown_shortcuts != Some(false),
            Setting::MarkdownTabEscape => self.config.markdown_tab_escape != Some(false),
            Setting::AutoSpaceCjk => self.config.markdown_auto_space_cjk == Some(true),
            Setting::AutoPairCjk => self.config.markdown_auto_pair_cjk != Some(false),
            Setting::CornerQuotes => self.config.markdown_corner_quotes == Some(true),
            Setting::CjkShortcuts => self.config.markdown_cjk_shortcuts != Some(false),
            Setting::MarkdownTypewriter => self.config.markdown_typewriter == Some(true),
            Setting::MarkdownTypewriterSyncFocus => {
                self.config.markdown_typewriter_sync_focus == Some(true)
            }
            Setting::MarkdownCopyAsMarkdown => self.config.markdown_copy_as_markdown != Some(false),
            Setting::MarkdownPasteHtmlAsMarkdown => {
                self.config.markdown_paste_html_as_markdown != Some(false)
            }
            Setting::SpellCheck => self.config.markdown_spell_check == Some(true),
            Setting::AutoSave => self.effective_auto_save() != plinth_config::AutoSave::Off,
            Setting::HotExit => self.config.hot_exit != Some(false),
            Setting::ConfirmClose => self.config.confirm_close == Some(true),
            Setting::QuitOnLastWindowClose => self.config.quit_on_last_window_close == Some(true),
            Setting::RememberRecentFiles => self.config.remember_recent_files != Some(false),
            Setting::InsertFinalNewline => self.config.insert_final_newline == Some(true),
            Setting::WordWrap => self.config.word_wrap == Some(true),
            Setting::Outline => self.config.outline != Some(false),
            Setting::LineNumbers => self.config.line_numbers != Some(false),
            Setting::DiffInline => self.config.diff_inline == Some(true),
            Setting::ExperimentalExtensions => self.extensions_enabled(),
            Setting::AttributionEnabled => self.config.attribution_enabled == Some(true),
            Setting::AttributionShowHighlights => {
                self.config.attribution_show_highlights != Some(false)
            }
            Setting::CompactFolders => self.config.compact_folders != Some(false),
            Setting::PreviewOnClick => self.config.preview_on_click == Some(true),
            Setting::MarkdownLineNumbers => self.markdown_line_numbers_on(),
            Setting::MarkdownCodeLineNumbers => self.markdown_code_line_numbers_on(),
            Setting::MarkdownPreserveLineBreaks => self.markdown_preserve_line_breaks(),
            Setting::CheckUpdates => self.config.update_auto_check != Some(false),
            Setting::TerminalModule => self.terminal_enabled(),
            Setting::TerminalCopyOnSelect => self.config.terminal_copy_on_select == Some(true),
            Setting::TerminalConfirmClose => self.config.terminal_confirm_close != Some(false),
            Setting::TerminalPrompt => self.config.terminal_prompt != Some(false),
            Setting::TerminalApplicationPriority => {
                self.config.terminal_application_priority == Some(true)
            }
            Setting::TerminalShellIntegration => {
                self.config.terminal_shell_integration != Some(false)
            }
            Setting::ImportLocalizeImages => self.config.import_localize_images != Some(false),
            Setting::ImportOpenAfter => self.config.import_open_after != Some(false),
            Setting::ExportHtmlInlineAssets => self.config.export_html_inline_assets != Some(false),
            _ => false,
        }
    }

    /// 切换开关 `setting` 的状态。
    pub(in crate::app) fn settings_toggle(&mut self, setting: Setting) {
        self.settings_set_switch(setting, !self.switch_on(setting));
    }

    pub(super) fn settings_set_switch(&mut self, setting: Setting, on: bool) {
        if self.switch_on(setting) == on {
            return;
        }
        match setting {
            Setting::RestoreWindow => self.config.restore_window = Some(on),
            Setting::RemoteImages => {
                self.config.markdown_remote_images = Some(on);
                self.preview.markdown.forget_images();
            }
            Setting::StatusBar => self.config.status_bar = Some(on),
            Setting::HideMarkdownExt => {
                self.config.ui_hide_markdown_extension = Some(on);
            }
            Setting::UiAnimations => self.config.ui_animations = Some(on),
            Setting::AppMenuButton => self.config.ui_menu_button = Some(on),
            Setting::SelectionToolbar => self.config.markdown_selection_toolbar = Some(on),
            Setting::MarkdownAutoPair => self.config.markdown_auto_pair = Some(on),
            Setting::MarkdownShortcuts => self.config.markdown_shortcuts = Some(on),
            Setting::MarkdownTabEscape => self.config.markdown_tab_escape = Some(on),
            Setting::AutoSpaceCjk => self.config.markdown_auto_space_cjk = Some(on),
            Setting::AutoPairCjk => self.config.markdown_auto_pair_cjk = Some(on),
            Setting::CornerQuotes => self.config.markdown_corner_quotes = Some(on),
            Setting::CjkShortcuts => self.config.markdown_cjk_shortcuts = Some(on),
            Setting::AutoSave => {
                self.config.auto_save = Some(if on {
                    plinth_config::AutoSave::AfterDelay
                } else {
                    plinth_config::AutoSave::Off
                });
            }
            Setting::HotExit => self.config.hot_exit = Some(on),
            Setting::ConfirmClose => self.config.confirm_close = Some(on),
            Setting::QuitOnLastWindowClose => self.config.quit_on_last_window_close = Some(on),
            Setting::RememberRecentFiles => self.config.remember_recent_files = Some(on),
            Setting::InsertFinalNewline => self.config.insert_final_newline = Some(on),
            Setting::WordWrap => self.config.word_wrap = Some(on),
            Setting::Outline => self.config.outline = Some(on),
            Setting::LineNumbers => self.config.line_numbers = Some(on),
            Setting::DiffInline => self.config.diff_inline = Some(on),
            Setting::ExperimentalExtensions => self.set_experimental_extensions(on),
            Setting::AttributionEnabled => {
                self.config.attribution_enabled = Some(on);
                if on {
                    let ids: Vec<DocumentId> = self.editor.documents.iter().map(|d| d.id).collect();
                    for id in ids {
                        self.load_document_attribution(id);
                    }
                }
            }
            Setting::AttributionShowHighlights => {
                self.config.attribution_show_highlights = Some(on);
            }
            Setting::CompactFolders => self.config.compact_folders = Some(on),
            Setting::PreviewOnClick => self.config.preview_on_click = Some(on),
            Setting::MarkdownLineNumbers => self.config.markdown_line_numbers = Some(on),
            Setting::MarkdownCodeLineNumbers => self.config.markdown_code_line_numbers = Some(on),
            Setting::MarkdownPreserveLineBreaks => {
                self.config.markdown_preserve_line_breaks = Some(on);
                self.advance_markdown();
            }
            Setting::MarkdownTypewriter => {
                self.config.markdown_typewriter = Some(on);
                if self.config.markdown_typewriter_sync_focus == Some(true) {
                    let target = if on {
                        if self.config.markdown_focus_mode().is_on() {
                            self.config.markdown_focus_mode()
                        } else {
                            plinth_config::FocusMode::Paragraph
                        }
                    } else {
                        plinth_config::FocusMode::Off
                    };
                    let was_on = self.config.markdown_focus_mode().is_on();
                    self.config.markdown_focus = Some(target);
                    if was_on != target.is_on() {
                        self.apply_markdown_focus(target.is_on());
                    }
                }
            }
            Setting::MarkdownTypewriterSyncFocus => {
                self.config.markdown_typewriter_sync_focus = Some(on);
                if on
                    && self.config.markdown_typewriter == Some(true)
                    && !self.config.markdown_focus_mode().is_on()
                {
                    self.config.markdown_focus = Some(plinth_config::FocusMode::Paragraph);
                    self.apply_markdown_focus(true);
                }
            }
            Setting::MarkdownCopyAsMarkdown => {
                self.config.markdown_copy_as_markdown = Some(on);
            }
            Setting::MarkdownPasteHtmlAsMarkdown => {
                self.config.markdown_paste_html_as_markdown = Some(on);
            }
            Setting::SpellCheck => {
                self.config.markdown_spell_check = Some(on);
                self.preview.markdown.spell_deco_key = None;
            }
            Setting::CheckUpdates => self.config.update_auto_check = Some(on),
            Setting::TerminalModule => self.config.terminal_enabled = Some(on),
            Setting::TerminalCopyOnSelect => self.config.terminal_copy_on_select = Some(on),
            Setting::TerminalConfirmClose => self.config.terminal_confirm_close = Some(on),
            Setting::TerminalPrompt => self.config.terminal_prompt = Some(on),
            Setting::TerminalApplicationPriority => {
                self.config.terminal_application_priority = Some(on)
            }
            Setting::TerminalShellIntegration => self.config.terminal_shell_integration = Some(on),
            Setting::ImportLocalizeImages => self.config.import_localize_images = Some(on),
            Setting::ImportOpenAfter => self.config.import_open_after = Some(on),
            Setting::ExportHtmlInlineAssets => self.config.export_html_inline_assets = Some(on),
            _ => return,
        }
        if matches!(
            setting,
            Setting::MarkdownAutoPair
                | Setting::MarkdownTabEscape
                | Setting::AutoSpaceCjk
                | Setting::AutoPairCjk
                | Setting::CornerQuotes
                | Setting::MarkdownTypewriter
                | Setting::MarkdownTypewriterSyncFocus
        ) {
            self.reset_settings_demos();
        }
        // 由命令切换（如 ⌥Z 自动换行）时只在设置可见时播放开关动画。
        let visible = self.settings.open && setting.page().is_some();
        self.settings.switch_slide = self
            .clock(super::animation::SWITCH_SLIDE)
            .filter(|_| visible)
            .map(|clock| (setting, clock));
        if setting == Setting::WordWrap {
            self.word_wrap_changed();
        }
        if matches!(
            setting,
            Setting::LineNumbers
                | Setting::Outline
                | Setting::StatusBar
                | Setting::AppMenuButton
                | Setting::TerminalModule
        ) {
            self.relayout();
        }
        if setting == Setting::Outline && !on {
            self.outline_disabled();
        }
        if setting == Setting::DiffInline {
            self.apply_diff_layout();
        }
        // 关闭预览标签时，现有的预览标签成为普通标签。
        if setting == Setting::PreviewOnClick && !on {
            self.preview_tab = None;
        }
        if setting == Setting::CompactFolders {
            self.apply_compact_folders();
        }
        // 关闭终端模块时辅助进程和里面的 shell 一起结束；开着时等用户按 ⌃` 再启动。
        if setting == Setting::TerminalModule && !on {
            self.stop_terminal();
        }
        self.save_config();
        self.request_redraw();
    }
}

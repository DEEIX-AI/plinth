//! 设置页的布尔开关查询与切换逻辑。

use super::*;

impl App {
    /// 开关 `setting` 当前是否开启。
    pub(crate) fn switch_on(&self, setting: Setting) -> bool {
        match setting {
            Setting::RestoreWindow => self.config.restore_window != Some(false),
            Setting::RemoteImages => self.config.markdown_remote_images != Some(false),
            Setting::StatusBar => self.status_bar_shown(),
            Setting::AppMenuButton => self.app_menu_button_shown(),
            Setting::SelectionToolbar => self.config.markdown_selection_toolbar != Some(false),
            Setting::MarkdownShortcuts => self.config.markdown_shortcuts != Some(false),
            Setting::AutoSave => self.effective_auto_save() != plinth_config::AutoSave::Off,
            Setting::HotExit => self.config.hot_exit != Some(false),
            Setting::ConfirmClose => self.config.confirm_close == Some(true),
            Setting::RememberRecentFiles => self.config.remember_recent_files != Some(false),
            Setting::StickyScroll => self.config.sticky_scroll != Some(false),
            Setting::WordWrap => self.config.word_wrap == Some(true),
            Setting::WholeLines => self.config.whole_lines == Some(true),
            Setting::Minimap => self.config.minimap == Some(true),
            Setting::Outline => self.config.outline != Some(false),
            Setting::LineNumbers => self.config.line_numbers != Some(false),
            Setting::DiffInline => self.config.diff_inline == Some(true),
            Setting::ExperimentalAgent => self.agent_enabled(),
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
            Setting::MarkdownFocus => self.config.markdown_focus == Some(true),
            Setting::MarkdownTypewriter => self.config.markdown_typewriter == Some(true),
            Setting::CheckUpdates => self.config.update_auto_check != Some(false),
            Setting::SystemProxy => self.config.system_proxy != Some(false),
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
        if setting == Setting::StickyScroll {
            self.caches.sticky_cache = None;
        }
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
            Setting::AppMenuButton => self.config.ui_menu_button = Some(on),
            Setting::SelectionToolbar => self.config.markdown_selection_toolbar = Some(on),
            Setting::MarkdownShortcuts => self.config.markdown_shortcuts = Some(on),
            Setting::AutoSave => {
                self.config.auto_save = Some(if on {
                    plinth_config::AutoSave::AfterDelay
                } else {
                    plinth_config::AutoSave::Off
                });
            }
            Setting::HotExit => self.config.hot_exit = Some(on),
            Setting::ConfirmClose => self.config.confirm_close = Some(on),
            Setting::RememberRecentFiles => self.config.remember_recent_files = Some(on),
            Setting::StickyScroll => self.config.sticky_scroll = Some(on),
            Setting::WordWrap => self.config.word_wrap = Some(on),
            Setting::WholeLines => self.config.whole_lines = Some(on),
            Setting::Minimap => self.config.minimap = Some(on),
            Setting::Outline => self.config.outline = Some(on),
            Setting::LineNumbers => self.config.line_numbers = Some(on),
            Setting::DiffInline => self.config.diff_inline = Some(on),
            Setting::ExperimentalAgent => {
                self.config.experimental_agent = Some(on);
                if on {
                    if self.attribution_enabled() {
                        let ids: Vec<DocumentId> =
                            self.editor.documents.iter().map(|d| d.id).collect();
                        for id in ids {
                            self.load_document_attribution(id);
                        }
                    }
                } else {
                    self.attribution.last_paste = None;
                    if self.settings.open
                        && self.settings.selected.page() == Some(SettingsPage::Agent)
                    {
                        self.settings_show_page(SettingsPage::General);
                    }
                }
            }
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
            Setting::MarkdownFocus => self.config.markdown_focus = Some(on),
            Setting::MarkdownTypewriter => self.config.markdown_typewriter = Some(on),
            Setting::CheckUpdates => self.config.update_auto_check = Some(on),
            Setting::SystemProxy => {
                self.config.system_proxy = Some(on);
                plinth_editor::proxy::follow_system_proxy(on);
            }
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
            Setting::Minimap
                | Setting::LineNumbers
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
        if setting == Setting::MarkdownFocus {
            self.apply_markdown_focus(on);
        }
        self.save_config();
        self.request_redraw();
    }
}

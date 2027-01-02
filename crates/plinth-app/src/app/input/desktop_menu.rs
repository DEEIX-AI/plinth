//! Availability and dispatch for desktop application menus (macOS menu bar and Windows/Linux app menu).

#[cfg(target_os = "linux")]
pub(crate) mod plasma;
pub(crate) mod spec;
pub(crate) use spec::DesktopMenuState;

use plinth_config::ThemeChoice;
use plinth_editor::PreviewMode;
use plinth_i18n::t;

use crate::app::{App, Focus};
use crate::keymap::{Action, Module};

use super::context_menu::{MenuButton, MenuCommand, MenuEntry, MenuTarget, menu_below};
use spec::DesktopEntry;

impl App {
    pub(crate) fn desktop_menu_state(&self, action: Action) -> DesktopMenuState {
        let mut state = self.desktop_command_state(action);
        if state.enabled
            && matches!(action, Action::Undo | Action::Redo)
            && self.focus == Focus::Editor
            && !self.has_popup_search_field()
            && !self.editable_diff_active()
            && let Some(doc) = self.editor.active()
        {
            state.enabled = if action == Action::Undo {
                doc.history.version() != doc.history.base_version()
            } else {
                doc.history.redo_origin().is_some()
            };
        }
        state
    }

    // Command dispatch can still receive a no-op undo/redo after the menu
    // opened. Preserve that input trace while disabling empty menu actions.
    fn desktop_command_state(&self, action: Action) -> DesktopMenuState {
        use Action::*;

        let doc = self.editor.active();
        let field = self.focus.is_field() || self.has_popup_search_field();
        let accepts_copy = field
            || self.focus.in_terminal()
            || self.focus == Focus::Tree && self.editor.workspace.is_some()
            || self.focus == Focus::Editor && doc.is_some();
        let writable_text = !self.editor.all_locked()
            && doc.is_some_and(|doc| doc.edits_text() && doc.text_editable() && !doc.is_locked());
        let modal = self.settings.open || self.overlays.form_dialog.is_some();
        let hidden = !action.available_in_build()
            || match action.module() {
                Some(Module::Terminal) => !self.terminal_enabled(),
                None => action == EnableTerminal && self.terminal_enabled(),
            };
        let enabled = !hidden
            && self.overlays.alert.is_none()
            && self.action_available(action)
            && match action {
                Undo | Redo | Cut | Copy | Paste | SelectAll if modal => field,
                _ if modal => false,
                ShowOutline => self.outline_view_available(),
                MarkdownTableInsertRowAbove
                | MarkdownTableInsertRowBelow
                | MarkdownTableInsertColLeft
                | MarkdownTableInsertColRight
                | MarkdownTableDeleteRow
                | MarkdownTableDeleteCol
                | MarkdownTableDelete => {
                    self.focus == Focus::Editor
                        && self.markdown_live()
                        && self.live_leaf().is_some_and(|l| l.kind.is_table())
                }
                MarkdownOpenLink | MarkdownCopyLinkAddress => {
                    self.focus == Focus::Editor
                        && self.markdown_writing()
                        && self.markdown_link_at_caret().is_some()
                }
                ToggleHideMarkdownSyntax => self.focus == Focus::Editor && self.markdown_live(),
                MarkdownSplitPreview => {
                    self.markdown_edit_mode_available() && self.markdown_split_fits()
                }
                action if action.markdown_only() => {
                    self.focus == Focus::Editor && self.markdown_writing()
                }
                CheckSpellingNow => self.focus == Focus::Editor && self.spell_checkable_document(),
                NewNoteFromSelection => {
                    self.focus == Focus::Editor && doc.is_some_and(|d| !d.selection.is_empty())
                }
                NewFromTemplate | OpenTemplatesFolder => {
                    self.sidebar_root().or_else(|| self.editor.root()).is_some()
                }
                InsertTemplate | InsertCurrentDate | InsertCurrentTime => {
                    self.focus == Focus::Editor && writable_text
                }
                SaveAsTemplate => {
                    self.sidebar_root().or_else(|| self.editor.root()).is_some()
                        && doc.is_some_and(|d| d.shows_text())
                }
                ConvertFullHalfWidth => self.focus == Focus::Editor && writable_text,
                DuplicateFile => {
                    !cfg!(target_arch = "wasm32")
                        && (self.shortcut_target().is_some() || doc.is_some())
                }
                MoveFile => {
                    !cfg!(target_arch = "wasm32")
                        && (self.shortcut_target().is_some()
                            || doc.is_some_and(|d| d.path.is_some()))
                }
                ExportLastSettings => {
                    !cfg!(target_arch = "wasm32")
                        && doc.is_some()
                        && self.tasks.last_export_format.is_some()
                }
                Copy | SelectAll => accepts_copy,
                Paste => {
                    field
                        || self.focus.in_terminal()
                        || self.focus == Focus::Tree && self.editor.workspace.is_some()
                        || self.focus == Focus::Editor
                            && (writable_text || self.editable_diff_active())
                }
                Undo | Redo => {
                    field
                        || self.focus == Focus::Editor
                            && (writable_text || self.editable_diff_active())
                }
                Cut => {
                    field
                        || self.focus == Focus::Tree && self.editor.workspace.is_some()
                        || self.focus == Focus::Editor
                            && (writable_text || self.editable_diff_active())
                }
                ImportAuto | ImportNotion | ImportFeishu | ImportDocx | ImportMarkdownFolder => {
                    !cfg!(target_arch = "wasm32")
                }
                #[cfg(feature = "experimental-modules")]
                SyncWorkspace => !cfg!(target_arch = "wasm32") && self.editor.root().is_some(),
                Save | SaveAs | SaveAll | ExportPdf | ExportHtml | ExportImage | ExportMarkdown
                | ExportDocx | ExportEpub | ExportLatex | ExportRtf | MarkdownCopyPlain
                | MarkdownCopyHtml | MarkdownCopyRich | CloseTab => doc.is_some(),
                Print => !cfg!(target_arch = "wasm32") && doc.is_some(),
                ClearRecent => !self.state.recent.is_empty() || !self.state.recent_files.is_empty(),
                LocalHistory => {
                    !cfg!(target_arch = "wasm32") && doc.is_some_and(|d| d.path.is_some())
                }
                SaveWithEncoding => doc.is_some_and(|d| d.encoding.writable()),
                ReopenWithEncoding => doc.is_some_and(|d| d.path.is_some()),
                ReloadAll => self.editor.documents.iter().any(|d| d.path.is_some()),
                MoveTabToWindow => doc.is_some_and(|d| !d.is_pending() && !self.saving(d.id)),
                RenameFile | DeleteFile => self.shortcut_target().is_some(),
                ReopenClosed => !self.history.closed.is_empty(),
                CloseFolder => self.editor.root().is_some(),
                RevealActiveFile | CopyActivePath | CopyRelativePath | CopyReference => {
                    doc.is_some_and(|doc| doc.path.is_some())
                }
                OpenInTerminal => {
                    self.editor.root().is_some() || doc.is_some_and(|d| d.path.is_some())
                }
                PreviousTab | NextTab => self.editor.tab_count() > 1,
                SplitRight | SplitDown => doc.is_some(),
                Unsplit => self.editor.panes.is_split(),
                ToggleDiffLayout => doc.is_some_and(|doc| doc.diff.is_some()),
                Find if self.focus.in_terminal() => self.terminal.tab().is_some(),
                FindNext | FindPrevious if self.focus.in_terminal() => self.terminal.find.is_some(),
                Find | FindNext | FindPrevious | GoToLine | GoToSymbol | GoBack | GoForward
                | ToggleFold | FoldAll | UnfoldAll => doc.is_some(),
                Replace => !self.focus.in_terminal() && doc.is_some(),
                FindInFiles | ReplaceInFiles => self.editor.root().is_some(),
                ToggleReadOnly => {
                    doc.is_some_and(|doc| doc.can_lock()) && !self.editor.all_locked()
                }
                ToggleReadOnlyAll => doc.is_some() || self.editor.all_locked(),
                ChangeEndOfLine => writable_text,
                ToggleComment
                | IndentLines
                | OutdentLines
                | MoveLinesUp
                | MoveLinesDown
                | TransformToUppercase
                | TransformToLowercase
                | TransformToTitlecase
                | SortLinesAscending
                | SortLinesDescending
                | TrimTrailingWhitespace => self.focus == Focus::Editor && writable_text,
                _ => true,
            };
        DesktopMenuState {
            enabled,
            checked: self.desktop_toggle(action).unwrap_or(false),
            hidden,
        }
    }

    // Plasma decides if an action is checkable when it first creates the
    // menu. An unchecked toggle must be distinguishable from a plain action.
    fn desktop_toggle(&self, action: Action) -> Option<bool> {
        use Action::*;
        let doc = self.editor.active();
        Some(match action {
            ThemeAuto => self.theme.choice == ThemeChoice::Auto,
            ThemeLight => self.theme.choice == ThemeChoice::Light,
            ThemeDark => self.theme.choice == ThemeChoice::Dark,
            ToggleSidebar => self.panels.sidebar.visible,
            ToggleRightSidebar => {
                self.panels.right_sidebar.visible || self.panels.right_sidebar.peek
            }
            LayoutPresetMinimal => {
                self.effective_layout_preset() == plinth_config::LayoutPreset::Minimal
            }
            LayoutPresetDocument => {
                self.effective_layout_preset() == plinth_config::LayoutPreset::Document
            }
            LayoutPresetWorkbench => {
                self.effective_layout_preset() == plinth_config::LayoutPreset::Workbench
            }
            ToggleHiddenFiles => self.switch_on(crate::layout::Setting::ShowHiddenFiles),
            ShowOutline => {
                (self.right_sidebar_open() || self.panels.right_sidebar.peek)
                    && matches!(
                        self.active_right_panel(),
                        Some(crate::app::workspace::right_sidebar::RightPanel::Outline)
                    )
            }
            ToggleStatusBar => self.status_bar_shown(),
            ToggleTerminalPanel => self.terminal.open,
            ToggleLineNumbers => self.line_numbers_mode().is_shown(),
            ToggleWordWrap => self.effective_word_wrap(),
            ToggleStickyScroll => self.config.sticky_scroll.unwrap_or(true),
            ToggleMinimap => self.config.minimap.unwrap_or(false),
            ToggleDiffLayout => self.config.diff_inline.unwrap_or(false),
            ToggleReadOnly => doc.is_some_and(|doc| doc.is_locked()),
            ToggleReadOnlyAll => self.editor.all_locked(),
            MarkdownSourceMode => self.effective_markdown_mode() == Some(PreviewMode::Source),
            MarkdownLivePreview => self.effective_markdown_mode() == Some(PreviewMode::Preview),
            MarkdownSourceView => self.effective_markdown_mode() == Some(PreviewMode::Source),
            MarkdownSplitPreview => self.effective_markdown_mode() == Some(PreviewMode::Split),
            ToggleHideMarkdownSyntax => self.markdown_hide_syntax(),
            MarkdownFocusMode => self.config.markdown_focus_mode().is_on(),
            MarkdownFocusParagraph => {
                self.config.markdown_focus_mode() == plinth_config::FocusMode::Paragraph
            }
            MarkdownFocusSentence => {
                self.config.markdown_focus_mode() == plinth_config::FocusMode::Sentence
            }
            MarkdownTypewriterMode => self.config.markdown_typewriter.unwrap_or(false),
            ToggleAutoPair => self.switch_on(crate::layout::Setting::MarkdownAutoPair),
            ToggleAutoPairCjk => self.switch_on(crate::layout::Setting::AutoPairCjk),
            ToggleAutoSpaceCjk => self.switch_on(crate::layout::Setting::AutoSpaceCjk),
            ToggleCjkShortcuts => self.switch_on(crate::layout::Setting::CjkShortcuts),
            ToggleSmartQuotes => self.smart_quotes(),
            ToggleSmartDashes => self.smart_dashes(),
            ToggleTextReplacements => self.text_replacements(),
            ToggleInsertFinalNewline => self.switch_on(crate::layout::Setting::FileSwitch(
                crate::layout::FileSwitch::InsertFinalNewline,
            )),
            ToggleSpellCheck => self.switch_on(crate::layout::Setting::SpellCheck),
            ToggleAutoCorrectSpelling => self.spell_auto_correct(),
            MarkdownPreserveLineBreaks => self.markdown_preserve_line_breaks(),
            AlwaysOnTop => self.window.always_on_top,
            _ => return None,
        })
    }

    pub(in crate::app) fn run_desktop_menu_action(&mut self, action: Action) {
        use Action::*;

        if !self.desktop_command_state(action).enabled {
            return;
        }
        if (self.focus.is_field() || self.has_popup_search_field())
            && self.run_field_edit_action(action)
        {
            return;
        }
        if self.focus.in_terminal() {
            match action {
                Find => return self.open_terminal_find(),
                FindNext => return self.terminal_find_step(false),
                FindPrevious => return self.terminal_find_step(true),
                _ => {}
            }
        }
        let observation = self.trace_menu_edit(action);
        if self.run_action(action) {
            self.discard_displaced_composition();
            self.trace_result(observation);
        }
    }

    pub(crate) fn title_menu_labels() -> [&'static str; 5] {
        [
            t!("menu-file"),
            t!("menu-edit"),
            t!("menu-format"),
            t!("menu-view"),
            t!("menu-help"),
        ]
    }

    pub(in crate::app) fn open_title_menu(&mut self, index: usize) {
        self.dismiss_popup();
        let rect = self.layout.title_menu.items[index];
        self.open_button_menu(
            MenuButton::TitleMenu(index),
            MenuTarget::AppMenu,
            menu_below(rect),
        );
    }

    /// 打开或收起非 macOS 桌面端左上角主菜单（`☰` / 单按 `Alt`）。
    pub(in crate::app) fn toggle_app_menu(&mut self) {
        if matches!(
            self.overlays.menu_button,
            Some(MenuButton::AppMenu | MenuButton::TitleMenu(_))
        ) {
            self.dismiss_popup();
            return;
        }
        self.dismiss_popup();
        let button = self.layout.app_menu_button;
        let at = if button.w > 0.0 && button.h > 0.0 {
            menu_below(button)
        } else {
            (crate::theme::ISLAND_MARGIN + 8.0, crate::theme::TOP_BAR_END)
        };
        self.open_button_menu(MenuButton::AppMenu, MenuTarget::AppMenu, at);
    }

    /// 构造非 macOS 桌面端左上角主菜单的多级结构（与 macOS 菜单栏共享命令定义）。
    pub(in crate::app) fn app_menu_entries(&self) -> Vec<MenuEntry> {
        let mut entries = Vec::new();
        let selected = match self.overlays.menu_button {
            Some(MenuButton::TitleMenu(index)) => Some(index),
            _ => None,
        };
        if let Some(index) = selected {
            return self.title_menu_section(index);
        }
        for (index, title) in Self::title_menu_labels().into_iter().enumerate() {
            let children = self.desktop_section(index);
            if !children.is_empty() {
                entries.push(MenuEntry::Submenu(title.to_owned(), None, children));
            }
        }
        entries.push(MenuEntry::Separator);
        entries.extend(
            [Action::ShowCommands, Action::QuickOpen, Action::Settings]
                .map(|action| self.action_item(action)),
        );
        entries.push(self.update_menu_item());
        entries.push(MenuEntry::Separator);
        entries.push(self.action_item(Action::Quit));
        entries
    }

    fn action_item(&self, action: Action) -> MenuEntry {
        MenuEntry::Item(
            MenuCommand::DesktopAction(action),
            self.desktop_menu_state(action).enabled,
        )
    }

    fn desktop_section(&self, index: usize) -> Vec<MenuEntry> {
        let sections: [fn() -> Vec<DesktopEntry>; 5] = [
            || spec::file_entries(true),
            spec::edit_entries,
            spec::format_entries,
            || spec::view_entries(true),
            spec::help_entries,
        ];
        self.desktop_popup_section(&sections[index]())
    }

    fn title_menu_section(&self, index: usize) -> Vec<MenuEntry> {
        let mut items = self.desktop_section(index);
        // 横向菜单没有独立的应用菜单，把原有入口分到对应分组。
        match index {
            0 => items.extend([
                MenuEntry::Separator,
                self.action_item(Action::Settings),
                self.action_item(Action::Quit),
            ]),
            3 => items.extend([MenuEntry::Separator, self.action_item(Action::ShowCommands)]),
            4 => items.extend([MenuEntry::Separator, self.update_menu_item()]),
            _ => {}
        }
        items
    }

    fn update_menu_item(&self) -> MenuEntry {
        let update = self.window_update();
        let updates_enabled = self.overlays.alert.is_none()
            && !self.settings.open
            && self.overlays.form_dialog.is_none();
        MenuEntry::Item(
            update.map_or(MenuCommand::CheckForUpdates, MenuCommand::ApplyUpdate),
            updates_enabled && update.is_none_or(|update| update.enabled()),
        )
    }

    fn desktop_popup_section(&self, raw: &[DesktopEntry]) -> Vec<MenuEntry> {
        let mut items = Vec::new();
        for entry in raw {
            match entry {
                DesktopEntry::Command(action) => {
                    let state = self.desktop_menu_state(*action);
                    if !state.hidden {
                        items.push(MenuEntry::Item(
                            MenuCommand::DesktopAction(*action),
                            state.enabled,
                        ));
                    }
                }
                DesktopEntry::Group(title, icon, actions) => {
                    let children: Vec<MenuEntry> = actions
                        .iter()
                        .filter_map(|&action| {
                            let state = self.desktop_menu_state(action);
                            (!state.hidden).then_some(MenuEntry::Item(
                                MenuCommand::DesktopAction(action),
                                state.enabled,
                            ))
                        })
                        .collect();
                    if !children.is_empty() {
                        items.push(MenuEntry::Submenu(title().to_owned(), *icon, children));
                    }
                }
                DesktopEntry::Submenu(title, icon, raw_children) => {
                    let children = self.desktop_popup_section(raw_children);
                    if !children.is_empty() {
                        items.push(MenuEntry::Submenu(title().to_owned(), *icon, children));
                    }
                }
                DesktopEntry::Link(label, url) => {
                    items.push(MenuEntry::Item(MenuCommand::OpenLink(label(), url()), true));
                }
                DesktopEntry::ToggleFullscreen => {
                    let enabled = self.overlays.alert.is_none()
                        && !self.settings.open
                        && self.overlays.form_dialog.is_none();
                    items.push(MenuEntry::Item(MenuCommand::ToggleFullscreen, enabled));
                }
                DesktopEntry::Divider => {
                    if items.last().is_some_and(|e| *e != MenuEntry::Separator) {
                        items.push(MenuEntry::Separator);
                    }
                }
            }
        }
        if items.last() == Some(&MenuEntry::Separator) {
            items.pop();
        }
        items
    }
}

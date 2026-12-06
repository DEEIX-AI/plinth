//! Availability and dispatch for the macOS menu bar.

use plinth_config::ThemeChoice;
use plinth_editor::PreviewMode;

use crate::app::{App, Focus};
use crate::keymap::{Action, Module};
use crate::macos::DesktopMenuState;

impl App {
    pub(crate) fn desktop_menu_state(&self, action: Action) -> DesktopMenuState {
        use Action::*;

        let doc = self.editor.active();
        let field = self.focus.is_field();
        let accepts_copy = field
            || self.focus.in_terminal()
            || self.focus == Focus::Tree && self.editor.workspace.is_some()
            || self.focus == Focus::Editor && doc.is_some();
        let writable_text =
            doc.is_some_and(|doc| doc.edits_text() && doc.text_editable() && !doc.is_locked());
        let modal = self.settings.open || self.overlays.form_dialog.is_some();
        let hidden = match action.module() {
            Some(Module::Agent) => !self.agent_enabled(),
            Some(Module::Terminal) => !self.terminal_enabled(),
            None => action == EnableTerminal && self.terminal_enabled(),
        };
        let enabled = !hidden
            && self.overlays.alert.is_none()
            && self.action_available(action)
            && match action {
                Undo | Redo | Cut | Copy | Paste | SelectAll if modal => field,
                _ if modal => false,
                action if action.markdown_only() && action != ToggleAttribution => {
                    self.focus == Focus::Editor && self.markdown_writing()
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
                SyncWorkspace => !cfg!(target_arch = "wasm32") && self.editor.root().is_some(),
                Save | SaveAs | ExportPdf | ExportHtml | ExportImage | ExportMarkdown
                | ExportDocx | MarkdownCopyRich | CloseTab => doc.is_some(),
                ReopenClosed => !self.history.closed.is_empty(),
                CloseFolder => self.editor.root().is_some(),
                RevealActiveFile | CopyActivePath | CopyRelativePath | CopyReference => {
                    doc.is_some_and(|doc| doc.path.is_some())
                }
                OpenInTerminal => {
                    self.editor.root().is_some() || doc.is_some_and(|d| d.path.is_some())
                }
                PreviousTab | NextTab => self.editor.tab_count() > 1,
                ToggleDiffLayout => doc.is_some_and(|doc| doc.diff.is_some()),
                Find if self.focus.in_terminal() => self.terminal.tab().is_some(),
                FindNext | FindPrevious if self.focus.in_terminal() => self.terminal.find.is_some(),
                Find | FindNext | FindPrevious | GoToLine | GoToSymbol => doc.is_some(),
                Replace => !self.focus.in_terminal() && doc.is_some(),
                FindInFiles | ReplaceInFiles => self.editor.root().is_some(),
                ToggleReadOnly => doc.is_some(),
                ToggleComment | IndentLines | OutdentLines | MoveLinesUp | MoveLinesDown => {
                    self.focus == Focus::Editor && writable_text
                }
                _ => true,
            };
        let checked = match action {
            ThemeAuto => self.theme_choice == ThemeChoice::Auto,
            ThemeLight => self.theme_choice == ThemeChoice::Light,
            ThemeDark => self.theme_choice == ThemeChoice::Dark,
            ToggleSidebar => self.panels.sidebar.visible,
            ToggleStatusBar => self.status_bar_shown(),
            ToggleTerminalPanel => self.terminal.open,
            ToggleLineNumbers => self.config.line_numbers.unwrap_or(true),
            ToggleWordWrap => self.config.word_wrap.unwrap_or(false),
            ToggleStickyScroll => self.config.sticky_scroll.unwrap_or(true),
            ToggleMinimap => self.config.minimap.unwrap_or(false),
            ToggleDiffLayout => self.config.diff_inline.unwrap_or(false),
            ToggleReadOnly => doc.is_some_and(|doc| doc.is_locked()),
            MarkdownSourceMode => doc.is_some_and(|doc| doc.preview_mode() == PreviewMode::Source),
            MarkdownFocusMode => self.config.markdown_focus.unwrap_or(false),
            MarkdownTypewriterMode => self.config.markdown_typewriter.unwrap_or(false),
            ToggleAttribution => doc.is_some_and(|doc| self.attribution_highlights_visible(doc.id)),
            _ => false,
        };
        DesktopMenuState {
            enabled,
            checked,
            hidden,
        }
    }

    pub(in crate::app) fn run_desktop_menu_action(&mut self, action: Action) {
        use Action::*;

        if !self.desktop_menu_state(action).enabled {
            return;
        }
        if self.focus.is_field() && self.run_field_edit_action(action) {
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
        self.run_action(action);
    }
}

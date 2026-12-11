//! Restrained SF Symbol anchor mapping for action-oriented native popup/context menus.

#[cfg(target_os = "macos")]
use crate::app::desktop_menu::spec;
use crate::app::desktop_menu::spec::MenuAnchorIcon;
#[cfg(target_os = "macos")]
use crate::keymap::Action;

use super::{MenuCommand, MenuTarget};

/// Returns whether a popup/context menu target should display restrained action-anchor icons.
///
/// Option pickers (Settings dropdowns, Status bar pickers) and existing domain-icon menus
/// (Workspace switcher, Tab list, Project switcher) stay untouched.
pub(super) fn target_uses_anchor_icons(target: &MenuTarget) -> bool {
    matches!(
        target,
        MenuTarget::Tree(_)
            | MenuTarget::DocumentMore
            | MenuTarget::Editor(_)
            | MenuTarget::Markdown
            | MenuTarget::Tab(_)
            | MenuTarget::Terminal(_)
            | MenuTarget::TerminalTab(_)
            | MenuTarget::SearchResult(..)
            | MenuTarget::Diff(..)
    )
}

/// Optional restrained anchor icon for an action item inside a context/popup menu.
pub(super) fn command_anchor_icon(command: MenuCommand) -> Option<MenuAnchorIcon> {
    match command {
        MenuCommand::NewFile => Some(MenuAnchorIcon::NewFile),
        MenuCommand::NewFolder => Some(MenuAnchorIcon::NewFolder),
        MenuCommand::Reveal => Some(MenuAnchorIcon::OpenFolder),
        MenuCommand::OpenInTerminal | MenuCommand::NewTerminal => Some(MenuAnchorIcon::Terminal),
        MenuCommand::FindInFolder | MenuCommand::TerminalFind => Some(MenuAnchorIcon::Search),
        MenuCommand::Cut => Some(MenuAnchorIcon::Cut),
        MenuCommand::Copy => Some(MenuAnchorIcon::Copy),
        MenuCommand::Paste => Some(MenuAnchorIcon::Paste),
        MenuCommand::Delete => Some(MenuAnchorIcon::Trash),
        MenuCommand::Close | MenuCommand::CloseTerminal => Some(MenuAnchorIcon::Close),
        MenuCommand::SplitRight | MenuCommand::TreeOpenSplitRight => {
            Some(MenuAnchorIcon::SplitRight)
        }
        MenuCommand::SplitDown => Some(MenuAnchorIcon::SplitDown),
        MenuCommand::AddBookmark => Some(MenuAnchorIcon::Bookmark),
        MenuCommand::CopyLinkAddress | MenuCommand::TreeCopyNoteLink => Some(MenuAnchorIcon::Link),
        MenuCommand::OpenImage => Some(MenuAnchorIcon::Image),
        #[cfg(target_os = "macos")]
        MenuCommand::DesktopAction(Action::Find) => Some(MenuAnchorIcon::Search),
        #[cfg(target_os = "macos")]
        MenuCommand::DesktopAction(action) => spec::action_icon(action),
        #[cfg(not(target_os = "macos"))]
        MenuCommand::DesktopAction(action) => match action {
            crate::keymap::Action::Find => Some(MenuAnchorIcon::Search),
            other => crate::app::desktop_menu::spec::action_icon(other),
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::input::context_menu::{
        MenuEntry, Setting, editor_menu, tab_menu, terminal_menu, tree_menu, tree_selection_menu,
    };
    use plinth_editor::{DocumentId, EntryKind};

    fn assert_unique_anchors_in_menu(entries: &[MenuEntry], label: &str) {
        let mut seen = std::collections::BTreeSet::new();
        for entry in entries {
            let icon = match entry {
                MenuEntry::Item(cmd, _) | MenuEntry::Alternate(cmd, _) => command_anchor_icon(*cmd),
                MenuEntry::Submenu(title, _) => crate::app::desktop_menu::spec::submenu_icon(title),
                MenuEntry::Heading(_) | MenuEntry::Separator => None,
            };
            if let Some(icon) = icon {
                assert!(
                    seen.insert(icon.sf_symbol()),
                    "duplicate anchor SF symbol {} in {label}",
                    icon.sf_symbol()
                );
            }
        }
    }

    #[test]
    fn action_targets_use_anchors_and_pickers_stay_pure_text() {
        let doc = DocumentId(1);
        for target in [
            MenuTarget::Tree(None),
            MenuTarget::DocumentMore,
            MenuTarget::Editor(doc),
            MenuTarget::Markdown,
            MenuTarget::Tab(doc),
            MenuTarget::Terminal(None),
            MenuTarget::TerminalTab(1),
            MenuTarget::SearchResult("note.md".into(), None),
            MenuTarget::Diff(doc, true),
        ] {
            assert!(
                target_uses_anchor_icons(&target),
                "action target {target:?} should enable restrained anchor icons"
            );
        }

        for picker in [
            MenuTarget::MarkdownFontSize,
            MenuTarget::LineHeight,
            MenuTarget::SettingsLanguage,
            MenuTarget::Indent(doc),
            MenuTarget::LineEnding(doc),
            MenuTarget::Encoding(doc),
            MenuTarget::Language(doc),
            MenuTarget::LayoutPreset,
            MenuTarget::Project,
            MenuTarget::TabList,
            MenuTarget::TreeTools,
            MenuTarget::Font(Setting::EditorFont),
        ] {
            assert!(
                !target_uses_anchor_icons(&picker),
                "picker/domain target {picker:?} should not use anchor icons"
            );
        }
    }

    #[test]
    fn abstract_and_variant_commands_stay_text_only() {
        for command in [
            MenuCommand::CopyPath,
            MenuCommand::CopyRelativePath,
            MenuCommand::Rename,
            MenuCommand::SelectAll,
            MenuCommand::CloseOthers,
            MenuCommand::CloseAll,
            MenuCommand::CopyReference,
            MenuCommand::CopyRichText,
            MenuCommand::CopyPlainText,
            MenuCommand::CopyHtml,
            MenuCommand::RemoveBookmark,
        ] {
            assert_eq!(
                command_anchor_icon(command),
                None,
                "abstract/variant command {command:?} should stay text-only"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn context_menus_have_no_duplicate_sf_symbols() {
        assert_unique_anchors_in_menu(&tree_menu(Some(EntryKind::Dir), true), "tree_menu");
        assert_unique_anchors_in_menu(&tree_selection_menu(2), "tree_selection_menu");
        assert_unique_anchors_in_menu(&tab_menu((0, 0), 1, 3, true, true, true), "tab_menu");
        assert_unique_anchors_in_menu(&editor_menu(true, true, false), "editor_menu");
        assert_unique_anchors_in_menu(
            &terminal_menu(true, true, Some((true, true))),
            "terminal_menu",
        );
    }
}

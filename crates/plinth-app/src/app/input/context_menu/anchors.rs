//! Restrained semantic anchor mapping for native macOS and in-window popup/context menus.

use crate::app::desktop_menu::spec::{self, MenuAnchorIcon};
use crate::keymap::Action;

use super::{MenuCommand, MenuTarget};

/// Returns whether a popup/context menu target should display restrained action-anchor icons.
///
/// Option pickers (Settings dropdowns, Status bar pickers) and tab/project pickers stay untouched.
pub(super) fn target_uses_anchor_icons(target: &MenuTarget) -> bool {
    matches!(
        target,
        MenuTarget::Tree(_)
            | MenuTarget::NotebookWorkspaces { .. }
            | MenuTarget::NotebookWorkspaceItem(_)
            | MenuTarget::SidebarNew
            | MenuTarget::DocumentMore
            | MenuTarget::Editor(_)
            | MenuTarget::Markdown(_)
            | MenuTarget::Tab(_)
            | MenuTarget::Terminal(_)
            | MenuTarget::TerminalTab(_)
            | MenuTarget::SearchResult(..)
            | MenuTarget::Diff(..)
            | MenuTarget::TableHandle { .. }
            | MenuTarget::NoteProperty(_)
            | MenuTarget::CalloutKind { .. }
            | MenuTarget::Base(_)
            | MenuTarget::Picture(_)
    )
}

/// Optional restrained anchor icon for an action item inside a context/popup menu.
pub(super) fn command_anchor_icon(command: MenuCommand) -> Option<MenuAnchorIcon> {
    match command {
        MenuCommand::AddNotebookWorkspace => Some(MenuAnchorIcon::NewFolder),
        MenuCommand::NewManagedWorkspace => Some(MenuAnchorIcon::NewWorkspace),
        MenuCommand::ManageWorkspaces => Some(MenuAnchorIcon::Settings),
        MenuCommand::WorkspacePinToggle => Some(MenuAnchorIcon::Pin),
        MenuCommand::NewFile => Some(MenuAnchorIcon::NewFile),
        MenuCommand::NewFolder => Some(MenuAnchorIcon::NewFolder),
        MenuCommand::Reveal => Some(MenuAnchorIcon::OpenFolder),
        MenuCommand::OpenInTerminal | MenuCommand::NewTerminal => Some(MenuAnchorIcon::Terminal),
        MenuCommand::FindInFolder | MenuCommand::TerminalFind => Some(MenuAnchorIcon::Search),
        MenuCommand::Cut | MenuCommand::Table("cut-column" | "cut-row") => {
            Some(MenuAnchorIcon::Cut)
        }
        MenuCommand::Copy
        | MenuCommand::CopyImagePixels
        | MenuCommand::Table("copy-table" | "copy-column") => Some(MenuAnchorIcon::Copy),
        MenuCommand::Paste => Some(MenuAnchorIcon::Paste),
        MenuCommand::Delete
        | MenuCommand::Table("delete" | "delete-column")
        | MenuCommand::PropertyNestedDelete => Some(MenuAnchorIcon::Trash),
        MenuCommand::Close | MenuCommand::CloseTerminal => Some(MenuAnchorIcon::Close),
        MenuCommand::SplitRight | MenuCommand::TreeOpenSplitRight => {
            Some(MenuAnchorIcon::SplitRight)
        }
        MenuCommand::SplitDown | MenuCommand::TreeOpenSplitDown => Some(MenuAnchorIcon::SplitDown),
        MenuCommand::AddBookmark => Some(MenuAnchorIcon::Bookmark),
        MenuCommand::CopyLinkAddress | MenuCommand::TreeCopyNoteLink => Some(MenuAnchorIcon::Link),
        MenuCommand::TreePinNote(_) | MenuCommand::PinTab(_) => Some(MenuAnchorIcon::Pin),
        MenuCommand::Rename => Some(MenuAnchorIcon::Rename),
        MenuCommand::OpenImage => Some(MenuAnchorIcon::Image),
        MenuCommand::Table("sort-asc") | MenuCommand::BaseSortAsc => Some(MenuAnchorIcon::SortAsc),
        MenuCommand::Table("sort-desc") | MenuCommand::BaseSortDesc => {
            Some(MenuAnchorIcon::SortDesc)
        }
        MenuCommand::PropertyExportYaml => Some(MenuAnchorIcon::Export),
        MenuCommand::DesktopAction(Action::Find) => Some(MenuAnchorIcon::Search),
        MenuCommand::DesktopAction(action) => spec::action_icon(action),
        _ => None,
    }
}

/// Native macOS SF Symbol name for a popup/context menu command.
#[cfg(target_os = "macos")]
pub(super) fn command_sf_symbol(command: MenuCommand) -> Option<&'static str> {
    use plinth_preview::markdown::Alert;
    match command {
        MenuCommand::CalloutKind(Alert::Note) => Some("info.circle"),
        MenuCommand::CalloutKind(Alert::Tip) => Some("lightbulb"),
        MenuCommand::CalloutKind(Alert::Important) => Some("exclamationmark.circle"),
        MenuCommand::CalloutKind(Alert::Warning) => Some("exclamationmark.triangle"),
        MenuCommand::CalloutKind(Alert::Caution) => Some("xmark.circle"),
        _ => command_anchor_icon(command).map(MenuAnchorIcon::sf_symbol),
    }
}

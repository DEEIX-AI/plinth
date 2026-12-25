//! Desktop-only context menu commands, targets, entry builders, and dispatch handlers.

use super::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::App;
use crate::app::settings::{FontFacet, FontFilter};
use plinth_i18n::t;

/// Desktop-only context menu commands gated behind `not(target_arch = "wasm32")`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopMenuCommand {
    /// Copy a folder prompt snapshot to the clipboard.
    CopyFolderPrompt,
    /// Open a native picker to choose the default file location.
    DefaultFileLocationChoose,
    /// Run a contributed plugin menu item by index.
    Plugin(usize),
    /// Refresh the remote extension catalog.
    ExtensionPageRefresh,
    /// Reload local extensions from disk.
    ExtensionPageReload,
    /// Open the extensions directory in the system file manager.
    ExtensionPageOpenDir,
    /// Disable experimental extensions.
    ExtensionPageDisable,
    /// Run an action on an installed extension entry.
    ExtensionItemAction(crate::layout::PluginAction),
    /// Toggle a font catalog tag on a font family.
    FontTag(plinth_theme::font_catalog::FontTag, bool),
    /// Reset custom font tag edits for a font family.
    ResetFontTags,
    /// Download or update a catalog language pack.
    InstallCatalogLanguage(usize),
    /// Open a category in the remote extension catalog.
    MoreExtensions(crate::app::CatalogView),
    /// Reveal a custom theme package in the system file manager.
    RevealTheme,
    /// Remove a custom theme package from the local theme directory.
    RemoveTheme,
}

impl From<DesktopMenuCommand> for MenuCommand {
    fn from(command: DesktopMenuCommand) -> Self {
        Self::Desktop(command)
    }
}

impl DesktopMenuCommand {
    pub(super) fn label(self) -> &'static str {
        match self {
            DesktopMenuCommand::CopyFolderPrompt => t!("menu-copy-folder-prompt"),
            DesktopMenuCommand::DefaultFileLocationChoose => {
                t!("settings-default-file-location-choose")
            }
            DesktopMenuCommand::Plugin(_)
            | DesktopMenuCommand::InstallCatalogLanguage(_)
            | DesktopMenuCommand::MoreExtensions(_) => "",
            DesktopMenuCommand::ExtensionPageRefresh => t!("catalog-refresh"),
            DesktopMenuCommand::ExtensionPageReload => t!("settings-extensions-reload"),
            DesktopMenuCommand::ExtensionPageOpenDir => t!("settings-extensions-open-dir"),
            DesktopMenuCommand::ExtensionPageDisable => t!("catalog-disable-extensions"),
            DesktopMenuCommand::ExtensionItemAction(action) => {
                use crate::layout::PluginAction::*;
                match action {
                    Options(_) => t!("catalog-options"),
                    ApplyTheme(_) => t!("plugin-use-theme"),
                    ApplyIcons(_) => t!("plugin-use-icons"),
                    EditManifest(_) => t!("plugin-edit-manifest"),
                    EditResource(_) => t!("plugin-edit-resource"),
                    Reveal(_) => t!("catalog-reveal"),
                    Permissions(_) => t!("plugin-permissions"),
                    Update(_) => t!("plugin-choose-update"),
                    Restore(_) => t!("plugin-restore"),
                    Remove(_) => t!("plugin-remove"),
                    _ => "",
                }
            }
            DesktopMenuCommand::FontTag(tag, _) => FontFilter::Tag(tag).label(),
            DesktopMenuCommand::ResetFontTags => t!("settings-font-tags-reset"),
            DesktopMenuCommand::RevealTheme => t!("settings-theme-reveal"),
            DesktopMenuCommand::RemoveTheme => t!("settings-theme-remove"),
        }
    }
}

/// Desktop-only context menu targets gated behind `not(target_arch = "wasm32")`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopMenuTarget {
    /// Tag editor menu bound to a font family key rather than a mutable row index.
    FontTags(String, Vec<plinth_theme::font_catalog::FontTag>),
    /// Context menu for a custom theme package index.
    CustomTheme(usize),
    /// Overflow menu in the extensions page header.
    ExtensionsPage,
    /// Overflow menu for an installed extension row.
    ExtensionItem(usize),
}

impl From<DesktopMenuTarget> for MenuTarget {
    fn from(target: DesktopMenuTarget) -> Self {
        Self::Desktop(target)
    }
}

impl App {
    pub(super) fn desktop_menu_entries(&self, target: &DesktopMenuTarget) -> Vec<MenuEntry> {
        match target {
            DesktopMenuTarget::CustomTheme(index) => vec![
                MenuEntry::Item(MenuCommand::Desktop(DesktopMenuCommand::RevealTheme), true),
                MenuEntry::Item(
                    MenuCommand::Desktop(DesktopMenuCommand::RemoveTheme),
                    self.theme.registry.is_user_theme_index(*index),
                ),
            ],
            DesktopMenuTarget::ExtensionsPage => vec![
                MenuEntry::Item(
                    MenuCommand::Desktop(DesktopMenuCommand::ExtensionPageRefresh),
                    !self.plugin_transfer_active(),
                ),
                MenuEntry::Item(
                    MenuCommand::Desktop(DesktopMenuCommand::ExtensionPageReload),
                    true,
                ),
                MenuEntry::Item(
                    MenuCommand::Desktop(DesktopMenuCommand::ExtensionPageOpenDir),
                    true,
                ),
                MenuEntry::Separator,
                MenuEntry::Item(
                    MenuCommand::Desktop(DesktopMenuCommand::ExtensionPageDisable),
                    true,
                ),
            ],
            DesktopMenuTarget::ExtensionItem(index) => self.extension_item_menu_entries(*index),
            DesktopMenuTarget::FontTags(family, current) => {
                let mut entries = Vec::new();
                for facet in [FontFacet::Style, FontFacet::Usage] {
                    entries.push(MenuEntry::Heading(facet.label().to_owned()));
                    for &filter in facet.options() {
                        if let FontFilter::Tag(tag) = filter {
                            entries.push(MenuEntry::Item(
                                MenuCommand::Desktop(DesktopMenuCommand::FontTag(
                                    tag,
                                    current.contains(&tag),
                                )),
                                true,
                            ));
                        }
                    }
                    entries.push(MenuEntry::Separator);
                }
                let edited = self
                    .link
                    .shared
                    .font_library
                    .borrow()
                    .tag_edits
                    .contains_key(family);
                entries.push(MenuEntry::Item(
                    MenuCommand::Desktop(DesktopMenuCommand::ResetFontTags),
                    edited,
                ));
                entries
            }
        }
    }

    pub(super) fn run_desktop_target_command(
        &mut self,
        target: DesktopMenuTarget,
        command: MenuCommand,
    ) {
        match target {
            DesktopMenuTarget::FontTags(family, _) => match command {
                MenuCommand::Desktop(DesktopMenuCommand::FontTag(tag, checked)) => {
                    self.font_edit_tags(&family, Some((tag, !checked)))
                }
                MenuCommand::Desktop(DesktopMenuCommand::ResetFontTags) => {
                    self.font_edit_tags(&family, None)
                }
                _ => {}
            },
            DesktopMenuTarget::CustomTheme(index) => match command {
                MenuCommand::Desktop(DesktopMenuCommand::RevealTheme) => {
                    self.reveal_custom_theme(index)
                }
                MenuCommand::Desktop(DesktopMenuCommand::RemoveTheme) => {
                    self.confirm_remove_theme(index)
                }
                _ => {}
            },
            DesktopMenuTarget::ExtensionsPage => match command {
                MenuCommand::Desktop(DesktopMenuCommand::ExtensionPageRefresh) => {
                    self.manage_plugin(crate::layout::PluginAction::Refresh);
                }
                MenuCommand::Desktop(DesktopMenuCommand::ExtensionPageReload) => {
                    self.reload_extensions()
                }
                MenuCommand::Desktop(DesktopMenuCommand::ExtensionPageOpenDir) => {
                    self.open_extensions_dir()
                }
                MenuCommand::Desktop(DesktopMenuCommand::ExtensionPageDisable) => {
                    self.set_experimental_extensions(false)
                }
                _ => {}
            },
            DesktopMenuTarget::ExtensionItem(_) => {
                if let MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(action)) =
                    command
                {
                    self.manage_plugin(action);
                }
            }
        }
    }
}

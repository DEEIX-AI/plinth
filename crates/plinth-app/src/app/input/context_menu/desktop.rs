//! Desktop-only context menu commands, targets, entry builders, and dispatch handlers.

use super::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::App;
use crate::app::settings::{FontFacet, FontFilter};
use plinth_i18n::t;
use plinth_plugin::Starter;

/// Desktop-only context menu commands gated behind `not(target_arch = "wasm32")`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopMenuCommand {
    /// Reveal the active document or open a local recovery folder.
    RevealActiveFile,
    RecoverDrafts,
    RecoverFiles,
    #[cfg(feature = "experimental-modules")]
    RecoverSync,
    /// Copy a folder prompt snapshot to the clipboard.
    CopyFolderPrompt,
    /// Open a native picker to choose the default file location.
    DefaultFileLocationChoose,
    ExtensionZip,
    ExtensionFolder,
    CreateExtension(Starter),
    /// Run an action on an installed extension entry.
    ExtensionItemAction(crate::layout::PluginAction),
    /// Toggle a font catalog tag on a font family.
    FontTag(plinth_theme::font_catalog::FontTag, bool),
    /// Reset custom font tag edits for a font family.
    ResetFontTags,
    /// Download or update a catalog language pack.
    InstallCatalogLanguage(crate::app::plugins::languages::CatalogLanguage),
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
            DesktopMenuCommand::RevealActiveFile => crate::system::reveal_label(),
            DesktopMenuCommand::RecoverDrafts => t!("settings-discarded-drafts-folder"),
            DesktopMenuCommand::RecoverFiles => t!("settings-file-recovery-folder"),
            #[cfg(feature = "experimental-modules")]
            DesktopMenuCommand::RecoverSync => t!("settings-sync-recovery-folder"),
            DesktopMenuCommand::CopyFolderPrompt => t!("menu-copy-folder-prompt"),
            DesktopMenuCommand::DefaultFileLocationChoose => {
                t!("settings-default-file-location-choose")
            }
            DesktopMenuCommand::InstallCatalogLanguage(_)
            | DesktopMenuCommand::MoreExtensions(_) => "",
            DesktopMenuCommand::ExtensionZip => plinth_i18n::trusted!("plugin-source-zip"),
            DesktopMenuCommand::ExtensionFolder => plinth_i18n::trusted!("plugin-source-folder"),
            DesktopMenuCommand::CreateExtension(kind) => match kind {
                Starter::Theme => t!("plugin-create-theme"),
                Starter::Overlay => t!("plugin-create-overlay"),
                Starter::Icons => t!("plugin-create-icons"),
                Starter::Templates => t!("plugin-create-templates"),
            },
            DesktopMenuCommand::ExtensionItemAction(action) => {
                use crate::layout::PluginAction::*;
                match action {
                    Browse(view) | FilterInstalled(view) => view.label(),
                    ApplyTheme(_) => t!("plugin-use-theme"),
                    ApplyIcons(_) => t!("plugin-use-icons"),
                    EditManifest(_) => t!("plugin-edit-manifest"),
                    EditResource(_) => t!("plugin-edit-resource"),
                    Reveal(_) => crate::system::reveal_label(),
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
    ExtensionCategories,
    /// Overflow menu for an installed extension row.
    ExtensionItem(usize),
}

impl From<DesktopMenuTarget> for MenuTarget {
    fn from(target: DesktopMenuTarget) -> Self {
        Self::Desktop(target)
    }
}

impl App {
    /// Build the save popover from in-memory state without scanning recovery folders.
    pub(in crate::app) fn desktop_save_menu_entries(&self, has_path: bool) -> [MenuEntry; 2] {
        let mut items = Vec::with_capacity(5);
        items.extend([
            MenuEntry::Item(
                MenuCommand::DesktopAction(crate::keymap::Action::ReopenClosed),
                !self.history.closed.is_empty(),
            ),
            MenuEntry::Separator,
            MenuEntry::Item(DesktopMenuCommand::RecoverDrafts.into(), true),
            MenuEntry::Item(DesktopMenuCommand::RecoverFiles.into(), true),
        ]);
        // Disabled profiles may still have recovery copies.
        #[cfg(feature = "experimental-modules")]
        if !self.registries.sync_profiles.profiles.is_empty() {
            items.push(MenuEntry::Item(
                DesktopMenuCommand::RecoverSync.into(),
                true,
            ));
        }
        [
            MenuEntry::Submenu(t!("workspace-status-recovery").to_owned(), None, items),
            MenuEntry::Item(DesktopMenuCommand::RevealActiveFile.into(), has_path),
        ]
    }

    pub(in crate::app) fn run_desktop_save_command(&mut self, command: DesktopMenuCommand) -> bool {
        match command {
            DesktopMenuCommand::RevealActiveFile => {
                if let Some(path) = self.editor.active().and_then(|d| d.path.as_deref()) {
                    let _ = crate::system::reveal_in_file_manager(path);
                }
            }
            DesktopMenuCommand::RecoverDrafts => self.open_discarded_drafts_dir(),
            DesktopMenuCommand::RecoverFiles => {
                self.open_recovery_folder(plinth_config::files::FILE_RECOVERY);
            }
            #[cfg(feature = "experimental-modules")]
            DesktopMenuCommand::RecoverSync => {
                self.open_recovery_folder(plinth_config::files::SYNC_RECOVERY);
            }
            _ => return false,
        }
        true
    }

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
                    DesktopMenuCommand::ExtensionZip.into(),
                    !self.plugin_transfer_active(),
                ),
                MenuEntry::Item(
                    DesktopMenuCommand::ExtensionFolder.into(),
                    !self.plugin_transfer_active(),
                ),
                MenuEntry::Submenu(
                    t!("plugin-create").to_owned(),
                    None,
                    [
                        Starter::Theme,
                        Starter::Overlay,
                        Starter::Icons,
                        Starter::Templates,
                    ]
                    .into_iter()
                    .map(|kind| {
                        MenuEntry::Item(DesktopMenuCommand::CreateExtension(kind).into(), true)
                    })
                    .collect(),
                ),
            ],
            DesktopMenuTarget::ExtensionCategories => {
                use crate::{app::CatalogView, layout::PluginAction};
                let installed = matches!(
                    self.extension_browser().view,
                    CatalogView::Installed | CatalogView::Updates
                );
                CatalogView::GROUPS
                    .into_iter()
                    .chain(installed.then_some(CatalogView::Updates))
                    .map(|cat| {
                        let action = if installed && cat != CatalogView::Updates {
                            PluginAction::FilterInstalled(cat)
                        } else {
                            PluginAction::Browse(cat)
                        };
                        MenuEntry::Item(
                            DesktopMenuCommand::ExtensionItemAction(action).into(),
                            true,
                        )
                    })
                    .collect()
            }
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
                MenuCommand::Desktop(DesktopMenuCommand::ExtensionZip) => {
                    self.plugin_source(None, 0)
                }
                MenuCommand::Desktop(DesktopMenuCommand::ExtensionFolder) => {
                    self.plugin_source(None, 1)
                }
                MenuCommand::Desktop(DesktopMenuCommand::CreateExtension(kind)) => {
                    self.pick(crate::app::Pick::Desktop(
                        crate::app::DesktopPick::CreateExtension(kind),
                    ));
                }
                _ => {}
            },
            DesktopMenuTarget::ExtensionCategories | DesktopMenuTarget::ExtensionItem(_) => {
                if let MenuCommand::Desktop(DesktopMenuCommand::ExtensionItemAction(action)) =
                    command
                {
                    self.manage_plugin(action);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_status_recovery_menu_keeps_local_folders_available_without_sync() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.new_file();
        let target = MenuTarget::StatusSaveState(app.editor.active().unwrap().id);
        let entries = app.status_menu_entries(&target).unwrap();
        assert!(entries.contains(&MenuEntry::Item(
            DesktopMenuCommand::RevealActiveFile.into(),
            false
        )));
        let drafts = MenuEntry::Item(DesktopMenuCommand::RecoverDrafts.into(), true);
        let recovery = entries
            .iter()
            .find_map(|entry| match entry {
                MenuEntry::Submenu(_, _, items) if items.contains(&drafts) => Some(items),
                _ => None,
            })
            .expect("missing recovery submenu");
        assert!(recovery.contains(&MenuEntry::Item(
            DesktopMenuCommand::RecoverFiles.into(),
            true
        )));
        #[cfg(feature = "experimental-modules")]
        {
            let sync = MenuEntry::Item(DesktopMenuCommand::RecoverSync.into(), true);
            assert!(!recovery.contains(&sync));
            app.registries.sync_profiles = plinth_config::sync::SyncProfiles::parse(
                r#"{"profiles":[{"folder":"notes","channel":"webdav","enabled":false}]}"#,
            );
            assert!(app.status_menu_entries(&target).unwrap().iter().any(
                |entry| matches!(entry, MenuEntry::Submenu(_, _, items) if items.contains(&sync))
            ));
        }
    }
}

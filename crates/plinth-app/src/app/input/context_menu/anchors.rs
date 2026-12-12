//! Restrained semantic anchor mapping for native macOS and in-window popup/context menus.

use crate::app::desktop_menu::spec::{self, MenuAnchorIcon};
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
            | MenuTarget::TableHandle { .. }
            | MenuTarget::NoteProperty(_)
            | MenuTarget::Base(_)
            | MenuTarget::Picture(_)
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
        MenuCommand::SplitDown => Some(MenuAnchorIcon::SplitDown),
        MenuCommand::AddBookmark => Some(MenuAnchorIcon::Bookmark),
        MenuCommand::CopyLinkAddress | MenuCommand::TreeCopyNoteLink => Some(MenuAnchorIcon::Link),
        MenuCommand::OpenImage => Some(MenuAnchorIcon::Image),
        MenuCommand::Table("sort-asc") | MenuCommand::BaseSortAsc => Some(MenuAnchorIcon::SortAsc),
        MenuCommand::Table("sort-desc") | MenuCommand::BaseSortDesc => {
            Some(MenuAnchorIcon::SortDesc)
        }
        MenuCommand::PropertyExportYaml => Some(MenuAnchorIcon::Export),
        MenuCommand::Planned(title) => spec::planned_icon(title),
        MenuCommand::DesktopAction(Action::Find) => Some(MenuAnchorIcon::Search),
        MenuCommand::DesktopAction(action) => spec::action_icon(action),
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
        #[cfg(target_os = "macos")]
        let mut seen_sf = std::collections::BTreeSet::new();
        let mut seen_lucide = std::collections::BTreeSet::new();
        for entry in entries {
            let icon = match entry {
                MenuEntry::Item(cmd, _) | MenuEntry::Alternate(cmd, _) => command_anchor_icon(*cmd),
                MenuEntry::Submenu(title, _) => crate::app::desktop_menu::spec::submenu_icon(title),
                MenuEntry::Heading(_) | MenuEntry::Separator => None,
            };
            if let Some(icon) = icon {
                #[cfg(target_os = "macos")]
                assert!(
                    seen_sf.insert(icon.sf_symbol()),
                    "duplicate anchor SF symbol {} in {label}",
                    icon.sf_symbol()
                );
                let lucide = format!("{:?}", icon.lucide_icon());
                assert!(
                    seen_lucide.insert(lucide.clone()),
                    "duplicate anchor Lucide icon {lucide} in {label}"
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
            MenuTarget::TableHandle {
                doc,
                revision: 0,
                block: 0,
                range: 0..1,
                kind: super::super::TableMenuKind::Table,
            },
            MenuTarget::NoteProperty(
                crate::app::preview::markdown::properties::PropertyMenu::dummy(doc),
            ),
            MenuTarget::Base(crate::app::preview::base::BaseMenu {
                doc,
                revision: 0,
                view_index: 0,
                kind: crate::app::preview::base::BaseMenuKind::Column(0),
                col_key: "status".into(),
                col_label: "Status".into(),
                col_index: 0,
                col_count: 1,
                is_note_prop: false,
                note_keys: Vec::new(),
                active_group: None,
                active_sort: None,
                active_summary: None,
                view_kind: plinth_preview::base::ViewKind::Table,
                view_count: 1,
                prop_choices: Vec::new(),
                active_filter_prop: None,
                active_filter_op: None,
            }),
            MenuTarget::Picture("cover.png".into()),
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

    #[test]
    fn context_menus_have_no_duplicate_anchors() {
        assert_unique_anchors_in_menu(&tree_menu(Some(EntryKind::Dir), true), "tree_menu");
        assert_unique_anchors_in_menu(&tree_selection_menu(2), "tree_selection_menu");
        assert_unique_anchors_in_menu(&tab_menu((0, 0), 1, 3, true, true, true), "tab_menu");
        assert_unique_anchors_in_menu(&editor_menu(true, true, false), "editor_menu");
        assert_unique_anchors_in_menu(
            &terminal_menu(true, true, Some((true, true))),
            "terminal_menu",
        );
        for (label, kind) in [
            ("table_menu_table", super::super::TableMenuKind::Table),
            (
                "table_menu_column",
                super::super::TableMenuKind::Column {
                    col: 1,
                    cols: 3,
                    align: plinth_preview::markdown::Align::Left,
                },
            ),
            (
                "table_menu_row",
                super::super::TableMenuKind::Row { row: 1, rows: 3 },
            ),
        ] {
            assert_unique_anchors_in_menu(
                &super::super::present::table_handle_menu(kind, true, false),
                label,
            );
        }
        assert_unique_anchors_in_menu(
            &[
                MenuEntry::Item(MenuCommand::BaseSortAsc, true),
                MenuEntry::Item(MenuCommand::BaseSortDesc, true),
                MenuEntry::Item(MenuCommand::BaseSortClear, true),
                MenuEntry::Item(MenuCommand::BaseGroupColumn, true),
                MenuEntry::Item(MenuCommand::BaseGroupClear, true),
            ],
            "base_column_menu",
        );
        assert_unique_anchors_in_menu(
            &[
                MenuEntry::Item(MenuCommand::EditProperty, true),
                MenuEntry::Item(MenuCommand::PropertyExportYaml, true),
                MenuEntry::Item(MenuCommand::PropertyNestedDelete, true),
                MenuEntry::Item(MenuCommand::PropertyMoveUp, true),
                MenuEntry::Item(MenuCommand::PropertyMoveDown, true),
            ],
            "note_property_menu",
        );
        assert_unique_anchors_in_menu(
            &[
                MenuEntry::Item(MenuCommand::CopyImagePixels, true),
                MenuEntry::Item(MenuCommand::Reveal, true),
                MenuEntry::Item(MenuCommand::OpenDefaultApp, true),
            ],
            "picture_menu",
        );
    }

    #[test]
    fn popup_anchor_mode_controls_app_menu_depth_and_picker_purity() {
        let mut app = crate::app::App::new(
            plinth_editor::Editor::default(),
            None,
            crate::bench::Bench::from_env(),
            plinth_config::Config::default(),
        );
        let app_entries = app.app_menu_entries();
        let rows = app.popup_rows(
            &app_entries,
            crate::keymap::Context::Editor,
            super::super::popup::PopupAnchorMode::AppMenuRoot,
            &mut 0,
        );
        let level0_submenus: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                super::super::PopupRow::Submenu { icon, rows, .. } => Some((*icon, rows)),
                _ => None,
            })
            .collect();
        assert!(!level0_submenus.is_empty());
        assert!(level0_submenus.iter().all(|(icon, _)| icon.is_none()));
        assert!(rows.iter().any(|row| {
            matches!(
                row,
                super::super::PopupRow::Item {
                    icon: Some(super::super::MenuIcon::Anchor(_)),
                    ..
                }
            )
        }));
        let mut saw_level1_anchor = false;
        let mut saw_level2_row = false;
        for (_, level1) in level0_submenus {
            for row in level1 {
                match row {
                    super::super::PopupRow::Item {
                        icon: Some(super::super::MenuIcon::Anchor(_)),
                        ..
                    } => saw_level1_anchor = true,
                    super::super::PopupRow::Submenu {
                        icon, rows: level2, ..
                    } => {
                        if matches!(icon, Some(super::super::MenuIcon::Anchor(_))) {
                            saw_level1_anchor = true;
                        }
                        for nested in level2 {
                            saw_level2_row = true;
                            if let super::super::PopupRow::Item { icon, .. }
                            | super::super::PopupRow::Submenu { icon, .. } = nested
                            {
                                assert!(
                                    !matches!(icon, Some(super::super::MenuIcon::Anchor(_))),
                                    "Level 2 nested submenu items must stay text-only"
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        assert!(saw_level1_anchor);
        assert!(saw_level2_row);

        let picker_entries = vec![
            MenuEntry::Item(MenuCommand::WordCountUnit(0), true),
            MenuEntry::Item(MenuCommand::NewFile, true),
        ];
        let picker_rows = app.popup_rows(
            &picker_entries,
            crate::keymap::Context::Editor,
            super::super::popup::PopupAnchorMode::None,
            &mut 0,
        );
        assert!(picker_rows.iter().all(|row| !matches!(
            row,
            super::super::PopupRow::Item {
                icon: Some(super::super::MenuIcon::Anchor(_)),
                ..
            }
        )));
    }
}

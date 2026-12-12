//! Desktop menu bar P0 wiring and planned placeholder tests.

use plinth_i18n::t;

use super::*;
use crate::app::input::context_menu::MenuEntry;
use crate::app::input::desktop_menu::spec::{MenuAnchorIcon, action_icon, planned_title};
use crate::keymap::Action;

fn collect_planned(entries: &[MenuEntry], out: &mut Vec<MenuCommand>) {
    for entry in entries {
        match entry {
            MenuEntry::Item(cmd @ MenuCommand::Planned(..), enabled) => {
                assert!(!enabled, "planned menu item must stay disabled");
                out.push(*cmd);
            }
            MenuEntry::Submenu(_, _, items) => collect_planned(items, out),
            _ => {}
        }
    }
}

#[test]
fn desktop_menu_bar_p0_wires_actions_and_planned_placeholders() {
    let mut app = blank_app(false);
    let entries = app.app_menu_entries();
    let sections: Vec<&str> = entries
        .iter()
        .filter_map(|entry| match entry {
            MenuEntry::Submenu(title, _, _) => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        sections,
        [
            t!("menu-file"),
            t!("menu-edit"),
            t!("menu-format"),
            t!("menu-view"),
            t!("menu-help"),
        ]
    );
    assert!(MenuEntry::offers(&entries, MenuCommand::CheckForUpdates));

    // Verify top-level Bear-style restraint across menus (File <= 26, other sections <= 20).
    for entry in &entries {
        if let MenuEntry::Submenu(title, _, children) = entry {
            let direct_items = children
                .iter()
                .filter(|child| !matches!(child, MenuEntry::Separator))
                .count();
            let limit = if title == t!("menu-file") { 26 } else { 20 };
            assert!(
                direct_items <= limit,
                "section {title} has too many direct items ({direct_items} > {limit})"
            );
        }
    }

    // Verify Plan A grouped submenus exist cleanly under their expected parents.
    let find_submenu = |entries: &[MenuEntry], title: &str| -> bool {
        entries.iter().any(|e| match e {
            MenuEntry::Submenu(name, _, children) => {
                name == title
                    || children
                        .iter()
                        .any(|c| matches!(c, MenuEntry::Submenu(n, _, _) if n == title))
            }
            _ => false,
        })
    };
    assert!(find_submenu(&entries, t!("menu-copy-as-group")));
    assert!(find_submenu(&entries, t!("menu-find-and-jump-group")));
    assert!(find_submenu(&entries, t!("menu-editor-options-group")));
    assert!(find_submenu(&entries, t!("menu-heading-group")));
    assert!(find_submenu(&entries, t!("menu-image-group")));

    let mut planned = Vec::new();
    collect_planned(&entries, &mut planned);
    assert!(
        planned.is_empty(),
        "expected 0 deferred planned items, got {}",
        planned.len()
    );
    assert_eq!(action_icon(Action::Print), Some(MenuAnchorIcon::Print));
    assert_eq!(
        planned_title("Print"),
        t!("menu-planned-item", label = "Print")
    );

    for action in [
        Action::SaveAll,
        Action::ReloadAll,
        Action::RenameFile,
        Action::DeleteFile,
        Action::TransformToUppercase,
        Action::ChangeEndOfLine,
        Action::GoBack,
        Action::FoldAll,
        Action::ExportLastSettings,
        Action::DuplicateFile,
        Action::MoveFile,
        Action::NewNoteFromSelection,
        Action::MarkdownOpenLink,
    ] {
        assert!(
            !app.desktop_menu_state(action).enabled,
            "{action:?} should be disabled"
        );
    }

    for action in [
        Action::OpenExportSettings,
        Action::OpenImageSettings,
        Action::SwitchInstalledTheme,
        Action::MarkdownReference,
        Action::ToggleAutoPair,
        Action::ToggleSmartQuotes,
        Action::ToggleSmartDashes,
        Action::ToggleTextReplacements,
        Action::ToggleInsertFinalNewline,
        Action::ToggleSpellCheck,
        Action::ToggleAutoCorrectSpelling,
        Action::NewFromTemplate,
        Action::PageSetup,
    ] {
        assert!(
            app.desktop_menu_state(action).enabled,
            "{action:?} should be enabled"
        );
    }

    let dir = sample_folder("desktop-menu-p0");
    let path = dir.join("note.md");
    std::fs::write(&path, "- [ ] todo [plinth](https://example.com)\n").unwrap();
    app.open_path(&path);
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    app.config.markdown_preserve_line_breaks = Some(true);
    app.set_markdown_focus_mode(plinth_config::FocusMode::Paragraph);
    app.config.insert_final_newline = Some(true);
    app.window.always_on_top = true;

    for action in [
        Action::SaveAll,
        Action::ReloadAll,
        Action::RenameFile,
        Action::DeleteFile,
        Action::DuplicateFile,
        Action::MoveFile,
        Action::MarkdownToggleTask,
        Action::MarkdownTaskList,
        Action::MarkdownUnderline,
        Action::MarkdownInlineMath,
        Action::MarkdownCalloutNote,
        Action::MarkdownFocusParagraph,
        Action::ConvertFullHalfWidth,
        Action::TransformToUppercase,
        Action::ChangeEndOfLine,
        Action::AlwaysOnTop,
        Action::GoBack,
        Action::FoldAll,
    ] {
        assert!(
            app.desktop_menu_state(action).enabled,
            "{action:?} should be enabled"
        );
    }
    assert!(
        app.desktop_menu_state(Action::MarkdownPreserveLineBreaks)
            .checked
    );
    assert!(
        app.desktop_menu_state(Action::MarkdownFocusParagraph)
            .checked
    );
    assert!(
        !app.desktop_menu_state(Action::MarkdownFocusSentence)
            .checked
    );
    assert!(
        app.desktop_menu_state(Action::ToggleInsertFinalNewline)
            .checked
    );
    assert!(app.desktop_menu_state(Action::ToggleAutoPair).checked);
    assert!(!app.desktop_menu_state(Action::ToggleSpellCheck).checked);
    assert!(app.desktop_menu_state(Action::AlwaysOnTop).checked);
    let active_entries = app.app_menu_entries();
    assert!(MenuEntry::offers(
        &active_entries,
        MenuCommand::DesktopAction(Action::CleanUnusedImages)
    ));
    assert!(MenuEntry::offers(
        &active_entries,
        MenuCommand::DesktopAction(Action::MarkdownReference)
    ));
    assert!(MenuEntry::offers(
        &active_entries,
        MenuCommand::DesktopAction(Action::SwitchInstalledTheme)
    ));

    // Caret placed inside `[plinth](https://example.com)` enables link commands.
    if let Some(doc) = app.editor.active_mut() {
        doc.selection.head = 15;
        doc.selection.anchor = 15;
    }
    assert!(app.desktop_menu_state(Action::MarkdownOpenLink).enabled);
    assert!(
        app.desktop_menu_state(Action::MarkdownCopyLinkAddress)
            .enabled
    );

    let _ = std::fs::remove_dir_all(&dir);
}

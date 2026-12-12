//! Desktop menu bar P0 wiring and planned placeholder tests.

use plinth_i18n::t;

use super::*;
use crate::app::input::context_menu::MenuEntry;
use crate::app::input::desktop_menu::spec::planned_title;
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
        planned.len() >= 25,
        "expected >= 25 planned items, got {}",
        planned.len()
    );
    assert!(!MenuEntry::offers(&entries, planned[0]));
    let planned_label = &app.menu_label(planned[0]).title;
    assert!(
        planned_label.contains("（待实现）") || planned_label.contains("(Planned)"),
        "unexpected planned label: {planned_label}"
    );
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
    ] {
        assert!(
            !app.desktop_menu_state(action).enabled,
            "{action:?} should be disabled"
        );
    }

    let dir = sample_folder("desktop-menu-p0");
    let path = dir.join("note.md");
    std::fs::write(&path, "- [ ] todo\n").unwrap();
    app.open_path(&path);
    app.set_preview_mode(plinth_editor::PreviewMode::Source);
    app.config.markdown_preserve_line_breaks = Some(true);
    app.window.always_on_top = true;

    for action in [
        Action::SaveAll,
        Action::ReloadAll,
        Action::RenameFile,
        Action::DeleteFile,
        Action::MarkdownToggleTask,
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
    assert!(app.desktop_menu_state(Action::AlwaysOnTop).checked);
    let active_entries = app.app_menu_entries();
    assert!(MenuEntry::offers(
        &active_entries,
        MenuCommand::DesktopAction(Action::CleanUnusedImages)
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

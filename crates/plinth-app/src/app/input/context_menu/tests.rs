//! 右键菜单的测试：菜单项编号、快捷键的显示，以及菜单项随点击目标变化。

use super::*;

#[test]
fn menu_items_are_numbered_in_display_order() {
    let entries = vec![
        MenuEntry::Item(MenuCommand::NewFile, true),
        MenuEntry::Separator,
        MenuEntry::Submenu(
            "缩进".to_owned(),
            None,
            vec![
                MenuEntry::Item(MenuCommand::IndentSize(4), true),
                MenuEntry::Item(MenuCommand::IndentSize(8), false),
            ],
        ),
        MenuEntry::Item(MenuCommand::CopyPath, true),
    ];
    let at = |tag| MenuEntry::command_at(&entries, tag);
    assert_eq!(at(1), Some(MenuCommand::NewFile));
    assert_eq!(at(2), Some(MenuCommand::IndentSize(4)));
    // 序号再大也不会串到别的命令上。
    assert_eq!(at(3), Some(MenuCommand::IndentSize(8)));
    assert_eq!(at(4), Some(MenuCommand::CopyPath));
    assert_eq!(at(0), None);
    assert_eq!(at(5), None);
    assert_eq!(at(-1), None);
}

#[test]
fn menus_show_the_key_for_where_they_open() {
    crate::keymap::install(&Default::default());
    let text = |c: MenuCommand, context| {
        c.shortcut(context)
            .map(|s| s.label(crate::keymap::Os::CURRENT))
    };
    if cfg!(target_os = "macos") {
        assert_eq!(text(MenuCommand::CopyPath, Context::Tree).as_deref(), None);
        assert_eq!(
            text(MenuCommand::CopyRelativePath, Context::Other).as_deref(),
            None
        );
        assert_eq!(
            text(MenuCommand::Delete, Context::Tree).as_deref(),
            Some("⌘⌫")
        );
        assert_eq!(
            text(MenuCommand::Rename, Context::Tree).as_deref(),
            Some("↩")
        );
        assert_eq!(
            text(MenuCommand::Close, Context::Other).as_deref(),
            Some("⌘W")
        );
        assert_eq!(
            text(MenuCommand::Copy, Context::Editor).as_deref(),
            Some("⌘C")
        );
    }
    // 右键菜单中的「新建文件…」不是 `⌘N`，也不显示。
    assert_eq!(text(MenuCommand::NewFile, Context::Tree), None);
}

#[test]
fn menus_depend_on_what_was_clicked() {
    use MenuCommand::*;
    let commands = |menu: Vec<MenuEntry>| -> Vec<(MenuCommand, bool)> {
        menu.into_iter()
            .filter_map(|e| match e {
                MenuEntry::Item(c, enabled) | MenuEntry::Alternate(c, enabled) => {
                    Some((c, enabled))
                }
                MenuEntry::Separator | MenuEntry::Heading(_) | MenuEntry::Submenu(..) => None,
            })
            .collect()
    };

    // 根目录不能复制、改名、删除，没有相对路径，但可以粘贴；文件没有「在目录中查找」。
    let root: Vec<_> = commands(tree_menu(None, true))
        .into_iter()
        .map(|(c, _)| c)
        .collect();
    assert_eq!(
        root,
        [
            NewFile,
            NewBase,
            NewFolder,
            Reveal,
            OpenInTerminal,
            FindInFolder,
            Paste,
            CopyPath
        ]
    );
    let file: Vec<_> = commands(tree_menu(Some(EntryKind::File), false))
        .into_iter()
        .map(|(c, _)| c)
        .collect();
    assert!(!file.contains(&FindInFolder) && file.contains(&Delete) && file.contains(&Copy));
    assert!(file.contains(&Cut));
    assert!(commands(tree_menu(Some(EntryKind::Dir), true)).contains(&(FindInFolder, true)));
    // 多选：正好两个文件时才能比较，没有文件时「打开」灰显。
    assert!(commands(tree_selection_menu(2)).contains(&(CompareFiles, true)));
    assert!(
        !commands(tree_selection_menu(3))
            .iter()
            .any(|(c, _)| *c == CompareFiles)
    );
    assert!(commands(tree_selection_menu(0)).contains(&(OpenFiles, false)));
    // 剪贴板中没有文件或图片时「粘贴」灰显。
    assert!(commands(tree_menu(Some(EntryKind::File), false)).contains(&(Paste, false)));

    // 只有一个未命名的标签：关闭其他、关闭右侧、路径相关的命令都灰显。
    let only = commands(tab_menu((0, 0), 1, 1, false, false, false, false));
    for command in [
        CloseOthers,
        CloseRight,
        CloseSaved,
        CopyPath,
        Reveal,
        RevealInTree,
    ] {
        assert!(only.contains(&(command, false)), "{command:?}");
    }
    assert!(only.contains(&(PinTab(true), true)));
    assert!(only.contains(&(Close, true)) && only.contains(&(CloseAll, true)));

    let pinned_only = commands(tab_menu((0, 0), 1, 1, true, true, false, true));
    assert!(pinned_only.contains(&(PinTab(false), true)));
    assert!(pinned_only.contains(&(Close, false)));

    // 最后一个标签没有右侧，第一个没有左侧。
    let last = commands(tab_menu((2, 2), 1, 3, true, true, true, false));
    assert!(last.contains(&(CloseRight, false)) && last.contains(&(CloseOthers, true)));
    assert!(last.contains(&(CloseLeft, true)));
    assert!(
        commands(tab_menu((0, 0), 1, 3, true, true, true, false)).contains(&(CloseLeft, false))
    );
    // 选中了全部标签时没有「其他」；选中的不相邻时有。
    assert!(
        commands(tab_menu((0, 2), 3, 3, true, true, true, false)).contains(&(CloseOthers, false))
    );
    assert!(
        commands(tab_menu((0, 2), 2, 3, true, true, true, false)).contains(&(CloseOthers, true))
    );

    // 可编辑的文件菜单项全部可用；只读的文件只能复制、复制代码引用和查看书签。
    assert_eq!(
        commands(editor_menu(true, false, false)),
        [
            (AddBookmark, true),
            (RemoveBookmark, false),
            (ListBookmarks, true),
            (Cut, true),
            (Copy, true),
            (Paste, true),
            (CopyReference, true)
        ]
    );
    assert_eq!(
        commands(editor_menu(false, false, false)),
        [
            (AddBookmark, true),
            (RemoveBookmark, false),
            (ListBookmarks, true),
            (Cut, false),
            (Copy, true),
            (Paste, false),
            (CopyReference, true)
        ]
    );
    // 光标所在行已有书签时只能删除，不能重复添加。
    let marked = commands(editor_menu(true, false, true));
    assert!(marked.contains(&(AddBookmark, false)));
    assert!(marked.contains(&(RemoveBookmark, true)));
}

#[test]
fn new_window_move_tab_and_encoding_entries_are_unified_across_menus() {
    use crate::app::input::desktop_menu::spec::{DesktopEntry, file_entries, window_tab_actions};
    use crate::app::input::palette::palette;
    use crate::keymap::Action;

    // 标签右键菜单与桌面窗口菜单包含「将标签移到新窗口」。
    assert!(
        tab_menu((0, 0), 1, 1, true, true, true, false)
            .iter()
            .any(|e| matches!(e, MenuEntry::Item(MenuCommand::MoveTabToWindow, true)))
    );
    assert!(window_tab_actions().contains(&Action::MoveTabToWindow));

    // 文件树（普通和写作）在文件和目录项提供「在新窗口中打开」。
    let file_tree = tree_menu(Some(EntryKind::File), false);
    assert!(file_tree.contains(&MenuEntry::Item(MenuCommand::OpenInNewWindow, true)));
    let dir_tree = tree_menu(Some(EntryKind::Dir), false);
    assert!(dir_tree.contains(&MenuEntry::Item(MenuCommand::OpenInNewWindow, true)));

    // 文件菜单与命令面板暴露编码重开、编码保存与从磁盘重新加载（支持位于「文件编码」子菜单内）。
    fn collect_actions(entries: &[DesktopEntry], out: &mut Vec<Action>) {
        for entry in entries {
            match entry {
                DesktopEntry::Command(a) => out.push(*a),
                DesktopEntry::Group(_, _, actions) => out.extend_from_slice(actions),
                DesktopEntry::Submenu(_, _, children) => collect_actions(children, out),
                DesktopEntry::Planned(..)
                | DesktopEntry::Link(_, _)
                | DesktopEntry::ToggleFullscreen
                | DesktopEntry::Divider => {}
            }
        }
    }
    let mut file_actions = Vec::new();
    collect_actions(&file_entries(true), &mut file_actions);
    for action in [
        Action::ReopenWithEncoding,
        Action::SaveWithEncoding,
        Action::ReloadAll,
    ] {
        assert!(
            file_actions.contains(&action),
            "{action:?} missing from File menu"
        );
        assert!(
            palette().contains(&action),
            "{action:?} missing from palette"
        );
    }
}

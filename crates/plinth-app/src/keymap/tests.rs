//! `keymap` 的测试：三个系统上绑定表不冲突、留白胶囊写法、「快捷键」页分组与筛选，
//! 差异标签接手的命令清单，以及输入法接管的按键。

use super::*;

#[test]
fn terminal_switching_uses_one_key_set_and_leaves_program_paging() {
    for os in ALL_OS {
        let cmd = if os == Os::Mac {
            Mods::META
        } else {
            Mods::CTRL
        };
        for (ch, action) in [('[', Action::PreviousTerminal), (']', Action::NextTerminal)] {
            assert_eq!(
                runs(os, cmd | Mods::SHIFT, KeyCode::Char(ch), Context::Terminal),
                Some(action)
            );
        }
        if os == Os::Mac {
            for (ch, tab) in [('[', Action::PreviousTab), (']', Action::NextTab)] {
                assert_eq!(
                    runs(os, cmd | Mods::SHIFT, KeyCode::Char(ch), Context::Editor),
                    Some(tab)
                );
            }
        } else {
            for (key, tab) in [
                (KeyCode::PageUp, Action::PreviousTab),
                (KeyCode::PageDown, Action::NextTab),
            ] {
                assert_eq!(runs(os, cmd, key, Context::Editor), Some(tab));
            }
        }
        for key in [KeyCode::PageUp, KeyCode::PageDown] {
            assert_eq!(press(os, Mods::CTRL, key, Context::Terminal), Lookup::None);
        }
        for (index, action) in Action::TERMINAL_FOCUS.into_iter().enumerate() {
            assert_eq!(action.terminal_index(), Some(index));
            assert!(ACTIONS.contains(&action));
            assert_eq!(
                runs(
                    os,
                    if os == Os::Mac {
                        Mods::CTRL
                    } else {
                        Mods::CTRL | Mods::SHIFT
                    },
                    KeyCode::Char(char::from(b'1' + index as u8)),
                    Context::Terminal
                ),
                Some(action)
            );
        }
    }
}

#[test]
fn terminal_clipboard_keys_follow_each_system() {
    use Action::{TerminalCopy, TerminalPaste};
    let (ctrl, shift) = (Mods::CTRL, Mods::SHIFT);
    let (c, v) = (KeyCode::Char('c'), KeyCode::Char('v'));
    let shared = [
        (ctrl | shift, c, TerminalCopy),
        (ctrl, KeyCode::Insert, TerminalCopy),
        (ctrl | shift, v, TerminalPaste),
        (shift, KeyCode::Insert, TerminalPaste),
    ];
    for os in [Os::Windows, Os::Linux] {
        for (mods, key, action) in shared {
            assert_eq!(
                runs(os, mods, key, Context::Terminal),
                Some(action),
                "{os:?}"
            );
        }
        // 编辑区的复制、粘贴不变。
        assert_eq!(runs(os, ctrl, v, Context::Editor), Some(Action::Paste));
    }
    // Windows 上单按 Ctrl 的 C、V 也是复制、粘贴；Linux 上留给程序。
    assert_eq!(
        runs(Os::Windows, ctrl, c, Context::Terminal),
        Some(TerminalCopy)
    );
    assert_eq!(
        runs(Os::Windows, ctrl, v, Context::Terminal),
        Some(TerminalPaste)
    );
    for key in [c, v] {
        assert_eq!(press(Os::Linux, ctrl, key, Context::Terminal), Lookup::None);
    }
    assert_eq!(
        runs(Os::Mac, Mods::META, c, Context::Terminal),
        Some(TerminalCopy)
    );
    assert_eq!(
        runs(Os::Mac, Mods::META, v, Context::Terminal),
        Some(TerminalPaste)
    );
}

#[test]
fn filtered_bindings_do_not_reserve_a_chord_prefix() {
    let first = Stroke {
        key: KeyCode::Char('k'),
        mods: Mods::META,
    };
    let table = [Binding {
        action: Action::KeyboardShortcuts,
        first,
        second: Some(Stroke {
            key: KeyCode::Char('s'),
            mods: Mods::META,
        }),
        when: When::Global,
    }];
    assert_eq!(
        lookup(&table, first, None, Context::Terminal),
        Lookup::Chord
    );
    assert_eq!(
        lookup_allowed(&table, first, None, Context::Terminal, |_| false),
        Lookup::None
    );
}

const ALL_OS: [Os; 3] = [Os::Mac, Os::Windows, Os::Linux];

fn bindings(os: Os) -> Vec<Binding> {
    default_bindings(os)
}

fn press(os: Os, mods: Mods, key: KeyCode, context: Context) -> Lookup {
    lookup(&bindings(os), Stroke { key, mods }, None, context)
}

fn runs(os: Os, mods: Mods, key: KeyCode, context: Context) -> Option<Action> {
    match press(os, mods, key, context) {
        Lookup::Run(actions) => actions.first().copied(),
        _ => None,
    }
}

#[test]
fn no_two_bindings_fight_over_a_key() {
    for os in ALL_OS {
        let table = bindings(os);
        for (i, a) in table.iter().enumerate() {
            for b in &table[i + 1..] {
                let same_key = a.first == b.first && a.second == b.second;
                if !same_key || a.when.mask() & b.when.mask() == 0 {
                    continue;
                }
                // 范围重叠时，前面那条的范围必须更小（优先匹配），且两者不能完全相同。
                let narrower = a.when.mask() & !b.when.mask() == 0 && a.when != b.when;
                assert!(
                    narrower || a.action == b.action,
                    "{os:?}: {} 同时是 {:?}（{:?}）和 {:?}（{:?}）",
                    a.label(os),
                    a.action,
                    a.when,
                    b.action,
                    b.when
                );
            }
            if a.second.is_some() {
                assert!(
                    !table.iter().any(|b| b.first == a.first
                        && b.second.is_none()
                        && b.when != When::Terminal
                        && b.when.mask() & a.when.mask() != 0),
                    "{os:?}: {} 的第一下自己也是命令",
                    a.label(os)
                );
            }
        }
    }
}

#[test]
fn source_mode_shortcut_works_across_platforms() {
    for (os, mods) in [
        (Os::Mac, Mods::META),
        (Os::Windows, Mods::CTRL),
        (Os::Linux, Mods::CTRL),
    ] {
        let stroke = Stroke {
            key: KeyCode::Char('/'),
            mods,
        };
        let table = bindings(os);
        for context in [Context::Markdown, Context::Editor] {
            assert_eq!(
                lookup(&table, stroke, None, context),
                Lookup::Run(vec![Action::MarkdownSourceMode]),
                "{os:?} {context:?}"
            );
        }
    }
}

#[test]
fn every_action_is_listed_once_in_order() {
    for (i, a) in ACTIONS.iter().enumerate() {
        assert!(!ACTIONS[i + 1..].contains(a), "{a:?}");
    }
    for os in ALL_OS {
        for b in bindings(os) {
            assert!(ACTIONS.contains(&b.action), "{:?}", b.action);
        }
    }
}

#[test]
fn zoom_keys_are_separate_from_font_size_and_work_in_the_terminal() {
    for (os, cmd) in [
        (Os::Mac, Mods::META),
        (Os::Windows, Mods::CTRL),
        (Os::Linux, Mods::CTRL),
    ] {
        let zoom_mods = cmd | Mods::SHIFT;
        for context in [Context::Editor, Context::Terminal] {
            let table = bindings(os);
            let run = |mods, key| match lookup(
                &table,
                Stroke {
                    key: KeyCode::Char(key),
                    mods,
                },
                None,
                context,
            ) {
                Lookup::Run(actions) => actions.first().copied(),
                _ => None,
            };
            assert_eq!(run(zoom_mods, '='), Some(Action::ZoomIn), "{os:?}");
            assert_eq!(run(zoom_mods, '-'), Some(Action::ZoomOut), "{os:?}");
            assert_eq!(run(zoom_mods, '0'), Some(Action::ResetZoom), "{os:?}");
        }
        assert_eq!(
            runs(os, cmd, KeyCode::Char('='), Context::Editor),
            Some(Action::IncreaseFontSize)
        );
        assert_eq!(
            runs(os, cmd, KeyCode::Char('-'), Context::Editor),
            Some(Action::DecreaseFontSize)
        );
    }
}

#[test]
fn writing_key_labels_and_spaced_labels_per_system() {
    let (cmd, ctrl, shift, alt) = (Mods::META, Mods::CTRL, Mods::SHIFT, Mods::ALT);
    let label = |os: Os, action: Action| {
        bindings(os)
            .iter()
            .filter(|b| b.action == action)
            .map(|b| b.label(os))
            .collect::<Vec<_>>()
    };
    let spaced = |os: Os, action: Action| {
        bindings(os)
            .iter()
            .filter(|b| b.action == action)
            .map(|b| b.spaced_label(os))
            .collect::<Vec<_>>()
    };

    assert_eq!(label(Os::Mac, Action::ShowCommands), ["⇧⌘P"]);
    assert_eq!(spaced(Os::Mac, Action::ShowCommands), ["⇧ ⌘ P"]);
    assert_eq!(label(Os::Windows, Action::ShowCommands), ["Ctrl+Shift+P"]);
    assert_eq!(
        spaced(Os::Windows, Action::ShowCommands),
        ["Ctrl + Shift + P"]
    );
    assert_eq!(label(Os::Mac, Action::ToggleSidebar), ["⌘\\"]);
    assert_eq!(spaced(Os::Mac, Action::ToggleSidebar), ["⌘ \\"]);
    assert_eq!(label(Os::Windows, Action::ToggleSidebar), ["Ctrl+\\"]);
    assert_eq!(label(Os::Mac, Action::Settings), ["⌘,"]);
    assert_eq!(label(Os::Windows, Action::Settings), ["Ctrl+,"]);
    assert_eq!(label(Os::Mac, Action::MarkdownLink), ["⌘K"]);
    assert_eq!(label(Os::Windows, Action::MarkdownLink), ["Ctrl+K"]);
    assert_eq!(label(Os::Mac, Action::MarkdownCode), ["⌘E"]);
    assert_eq!(label(Os::Windows, Action::MarkdownCode), ["Ctrl+E"]);
    assert_eq!(label(Os::Mac, Action::MarkdownStrikethrough), ["⇧⌘X"]);
    assert_eq!(label(Os::Mac, Action::MarkdownHighlight), ["⇧⌘H"]);
    assert_eq!(label(Os::Mac, Action::MarkdownOrderedList), ["⌥⌘O"]);
    assert_eq!(
        label(Os::Windows, Action::MarkdownOrderedList),
        ["Ctrl+Alt+O"]
    );
    assert_eq!(label(Os::Mac, Action::MarkdownBulletList), ["⌥⌘U"]);
    assert_eq!(label(Os::Mac, Action::MarkdownToggleTask), ["⌥⌘X"]);
    assert_eq!(label(Os::Mac, Action::MarkdownSourceMode), ["⌘/"]);
    assert_eq!(label(Os::Windows, Action::MarkdownSourceMode), ["Ctrl+/"]);
    assert_eq!(label(Os::Mac, Action::CloseTerminal), ["⌘W"]);
    assert_eq!(label(Os::Windows, Action::CloseTerminal), ["Ctrl+Shift+W"]);
    assert_eq!(label(Os::Linux, Action::CloseTerminal), ["Ctrl+Shift+W"]);
    assert!(label(Os::Windows, Action::Quit).is_empty());
    assert_eq!(label(Os::Linux, Action::Quit), ["Ctrl+Q"]);
    assert!(label(Os::Mac, Action::OpenFolder).is_empty());

    // 按键事件里的字母总是小写（`Stroke::from_event`），表里写大写的那条永远按不到。
    for os in ALL_OS {
        for b in bindings(os) {
            for stroke in [Some(b.first), b.second].into_iter().flatten() {
                if let KeyCode::Char(c) = stroke.key {
                    assert_eq!(c, c.to_ascii_lowercase(), "{os:?}: {}", b.label(os));
                }
            }
        }
    }

    // ⌘J 显示或隐藏面板，在终端里也生效；其他系统上 Ctrl+J 在终端里是 shell 的换行。
    for context in [Context::Editor, Context::Terminal] {
        assert_eq!(
            runs(Os::Mac, Mods::META, KeyCode::Char('j'), context),
            Some(Action::ToggleTerminalPanel)
        );
    }
    assert_eq!(
        runs(Os::Linux, Mods::CTRL, KeyCode::Char('j'), Context::Editor),
        Some(Action::ToggleTerminalPanel)
    );
    assert_eq!(
        runs(Os::Linux, Mods::CTRL, KeyCode::Char('j'), Context::Terminal),
        None
    );

    // 同一个键在不同区域下的语义。
    assert_eq!(
        runs(Os::Mac, cmd | alt, KeyCode::Char('c'), Context::Markdown),
        Some(Action::MarkdownCodeBlock)
    );
    assert_eq!(
        runs(Os::Mac, cmd | alt, KeyCode::Char('c'), Context::Find),
        Some(Action::ToggleCase)
    );
    assert_eq!(
        runs(Os::Mac, cmd | alt, KeyCode::Char('c'), Context::Panel),
        Some(Action::ToggleCase)
    );
    assert_eq!(
        runs(Os::Mac, cmd, KeyCode::Backspace, Context::Editor),
        Some(Action::DeleteAllLeft)
    );
    assert_eq!(
        runs(Os::Mac, cmd, KeyCode::Backspace, Context::Tree),
        Some(Action::DeleteFile)
    );
    assert_eq!(
        runs(Os::Mac, cmd | alt, KeyCode::Backspace, Context::Tree),
        Some(Action::DeleteFilePermanently)
    );
    for os in [Os::Windows, Os::Linux] {
        let shift_delete = |context| runs(os, Mods::SHIFT, KeyCode::Delete, context);
        assert_eq!(
            shift_delete(Context::Tree),
            Some(Action::DeleteFilePermanently)
        );
        assert_ne!(
            shift_delete(Context::Editor),
            Some(Action::DeleteFilePermanently)
        );
    }
    assert_eq!(
        runs(Os::Mac, Mods::NONE, KeyCode::Enter, Context::Tree),
        Some(Action::RenameFile)
    );
    assert_eq!(
        runs(Os::Mac, Mods::NONE, KeyCode::Enter, Context::Editor),
        None
    );
    assert_eq!(
        runs(Os::Windows, Mods::NONE, KeyCode::Enter, Context::Tree),
        Some(Action::OpenSelected)
    );
    assert_eq!(
        runs(Os::Mac, cmd, KeyCode::Char('-'), Context::Editor),
        Some(Action::DecreaseFontSize)
    );
    assert_eq!(
        runs(Os::Mac, cmd | alt, KeyCode::Left, Context::Editor),
        Some(Action::GoBack)
    );
    assert_eq!(
        runs(Os::Windows, alt, KeyCode::Left, Context::Editor),
        Some(Action::GoBack)
    );
    // 不带修饰键的字符是打字。
    assert_eq!(
        press(Os::Mac, Mods::NONE, KeyCode::Char('g'), Context::Editor),
        Lookup::None
    );
    assert_eq!(
        press(Os::Mac, alt, KeyCode::Char('c'), Context::Editor),
        Lookup::None
    );
    let _ = (ctrl, shift);
}

#[test]
fn ide_actions_are_excluded_from_shortcuts_page() {
    let grouped = rows(&bindings(Os::Mac), Os::Mac);
    let groups: Vec<Group> = grouped.iter().map(|(g, _)| *g).collect();
    assert_eq!(groups, Group::ALL);
    let listed: Vec<Action> = grouped
        .iter()
        .flat_map(|(_, r)| r.iter().map(|row| row.action))
        .collect();
    for hidden in [
        Action::ToggleComment,
        Action::Fold,
        Action::FoldLevel1,
        Action::AddCursorBelow,
        Action::ColumnSelectDown,
        Action::ToggleMinimap,
        Action::ToggleLineNumbers,
        Action::CopyReference,
        Action::InstallShellCommand,
        Action::ToggleDiffLayout,
    ] {
        assert!(!listed.contains(&hidden), "{hidden:?} should be hidden");
    }
    for visible in [
        Action::MarkdownBold,
        Action::MarkdownSourceMode,
        Action::Undo,
        Action::Find,
        Action::Save,
        Action::ShowCommands,
        Action::ToggleSidebar,
    ] {
        assert!(listed.contains(&visible), "{visible:?} should be listed");
    }
}

#[test]
fn rows_merge_identical_keys_and_split_different_ones() {
    let all: Vec<Row> = rows(&bindings(Os::Mac), Os::Mac)
        .into_iter()
        .flat_map(|(_, r)| r)
        .collect();
    let of = |action| {
        all.iter()
            .filter(|r| r.action == action)
            .collect::<Vec<_>>()
    };
    // 查找条和搜索面板里都是 ⌥⌘C：合并为一行。
    let case = of(Action::ToggleCase);
    assert_eq!(case.len(), 1);
    assert_eq!(case[0].keys, ["⌥⌘C"]);
    assert_eq!(case[0].display_keys, ["⌥ ⌘ C"]);
    assert_eq!(case[0].when, When::Global);
    // 没有键的命令也列出，显示为空。
    assert!(of(Action::OpenFolder)[0].keys.is_empty());
    assert!(of(Action::OpenFolder)[0].display_keys.is_empty());
    // 写作与编辑组的组名已说明生效范围，不再标注范围说明。
    assert_eq!(of(Action::MarkdownBold)[0].when.note(), None);
    assert_eq!(of(Action::Undo)[0].when.note(), None);
}

#[test]
fn search_matches_names_and_keys() {
    let all: Vec<Row> = rows(&bindings(Os::Mac), Os::Mac)
        .into_iter()
        .flat_map(|(_, r)| r)
        .collect();
    let found = |q: &str| {
        all.iter()
            .filter(|r| row_matches(r, q, Os::Mac, false))
            .map(|r| r.action)
            .collect::<Vec<_>>()
    };
    assert!(found("保存").contains(&Action::Save));
    assert!(found("toggle bold").contains(&Action::MarkdownBold));
    assert!(found("cmd k").contains(&Action::MarkdownLink));
    assert!(found("shift cmd p").contains(&Action::ShowCommands));
    assert!(found("没有这个").is_empty());
    // 录制的键：只匹配以所录各段开头的键，⌘K 不会匹配 ⌥⌘K。
    let recorded = |q: &str| {
        all.iter()
            .filter(|r| row_matches(r, q, Os::Mac, true))
            .map(|r| r.action)
            .collect::<Vec<_>>()
    };
    assert!(recorded("⌘K").contains(&Action::MarkdownLink));
    assert!(!recorded("⌘K").contains(&Action::MarkdownCodeBlock));
    assert!(recorded("⌘S").contains(&Action::Save));
    assert!(!recorded("⌘S").contains(&Action::SaveAs));
    let linux: Vec<Row> = rows(&bindings(Os::Linux), Os::Linux)
        .into_iter()
        .flat_map(|(_, r)| r)
        .collect();
    assert!(
        linux.iter().any(|r| r.action == Action::MarkdownCodeBlock
            && row_matches(r, "ctrl+alt+c", Os::Linux, false))
    );
}

/// 差异右侧接手的命令正好是这份清单：「编辑」分组去掉折叠、书签和缩进、换行符设置，
/// 加上保存和「选中全部匹配」。
#[test]
fn edits_in_diff_matches_the_diff_command_list() {
    use Action::*;
    let expected = [
        Save,
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        SelectAll,
        ToggleComment,
        DeleteLine,
        DeleteAllLeft,
        IndentLines,
        OutdentLines,
        MoveLinesUp,
        MoveLinesDown,
        CopyLinesUp,
        CopyLinesDown,
        JoinLines,
        ExpandSelection,
        ShrinkSelection,
        AddCursorAbove,
        AddCursorBelow,
        AddNextOccurrence,
        SkipToNextOccurrence,
        SelectAllOccurrences,
        RemoveSecondaryCursors,
        AddCursorsToLineEnds,
        CursorUndo,
        CursorRedo,
        ColumnSelectUp,
        ColumnSelectDown,
        ColumnSelectLeft,
        ColumnSelectRight,
        SelectAllMatches,
        JumpToBracket,
        TransformToUppercase,
        TransformToLowercase,
        TransformToTitlecase,
        SortLinesAscending,
        SortLinesDescending,
        TrimTrailingWhitespace,
        ConvertFullHalfWidth,
    ];
    for &action in ACTIONS {
        assert_eq!(
            action.edits_in_diff(),
            expected.contains(&action),
            "{action:?}"
        );
    }
}

#[test]
fn the_tree_gets_plain_letters_and_paging_keys() {
    for os in ALL_OS {
        for key in [
            KeyCode::Char('d'),
            KeyCode::Char('7'),
            KeyCode::PageUp,
            KeyCode::PageDown,
        ] {
            assert_eq!(
                runs(os, Mods::NONE, key, Context::Tree),
                None,
                "{os:?} {key:?}"
            );
        }
    }
}

#[test]
fn a_key_taken_by_the_input_method_still_matches_with_ctrl() {
    use winit::keyboard::{
        Key, KeyCode as Code, KeyLocation, ModifiersState, NamedKey, PhysicalKey,
    };

    let stroke = |physical, m| {
        let key = Key::Named(NamedKey::Process);
        Stroke::from_event(&key, "", physical, KeyLocation::Standard, m)
    };
    let comma = PhysicalKey::Code(Code::Comma);

    assert_eq!(
        stroke(comma, ModifiersState::CONTROL),
        Some(Stroke {
            key: KeyCode::Char(','),
            mods: Mods::CTRL,
        })
    );
    assert_eq!(
        stroke(
            PhysicalKey::Code(Code::KeyS),
            ModifiersState::CONTROL | ModifiersState::ALT
        ),
        Some(Stroke {
            key: KeyCode::Char('s'),
            mods: Mods::CTRL | Mods::ALT,
        })
    );
    // 没按 Ctrl 是在打字；不对应字符的键没有快捷键可匹配。
    assert_eq!(stroke(comma, ModifiersState::empty()), None);
    assert_eq!(stroke(comma, ModifiersState::SHIFT), None);
    assert_eq!(
        stroke(PhysicalKey::Code(Code::F1), ModifiersState::CONTROL),
        None
    );
}

#[test]
fn non_latin_shortcuts_use_the_physical_letter_without_intercepting_altgr() {
    use winit::keyboard::{Key, KeyCode as Code, KeyLocation, ModifiersState, PhysicalKey};

    let character = Key::Character("с".into());
    let physical = PhysicalKey::Code(Code::KeyC);
    let stroke = |mods| {
        Stroke::from_event(&character, "с", physical, KeyLocation::Standard, mods)
            .map(|stroke| stroke.key)
    };

    assert_eq!(stroke(ModifiersState::CONTROL), Some(KeyCode::Char('c')));
    assert_eq!(stroke(ModifiersState::SUPER), Some(KeyCode::Char('c')));
    assert_eq!(
        stroke(ModifiersState::CONTROL | ModifiersState::ALT),
        Some(KeyCode::Char('с')),
    );
}

/// 按键的写法读入后再写出不变；写法不对时读不出来。
#[test]
fn key_specs_round_trip() {
    for os in ALL_OS {
        for b in bindings(os) {
            let text = binding_spec(b.first, b.second, os);
            assert_eq!(parse_spec(&text), Some((b.first, b.second)), "{text}");
        }
    }
    let ctrl_plus = Stroke {
        key: KeyCode::Char('+'),
        mods: Mods::CTRL,
    };
    assert_eq!(parse_spec("Ctrl++"), Some((ctrl_plus, None)));
    assert_eq!(
        parse_spec("win+F4").map(|(s, _)| s),
        Some(Stroke {
            key: KeyCode::F(4),
            mods: Mods::META
        })
    );
    for bad in [
        "",
        "ctrl+",
        "ctrl+shift",
        "f13",
        "a b c",
        "ctrl+hyper+a",
        "numpad_x",
    ] {
        assert_eq!(parse_spec(bad), None, "{bad}");
    }
}

/// 改过的键整组替换默认键位，并从其他命令上拿走同一个键；配置中的写法读写一致。
#[test]
fn custom_keys_replace_the_default_and_take_the_key() {
    let mut map = std::collections::BTreeMap::new();
    map.insert("quickOpen".to_owned(), vec!["cmd+o".to_owned()]);
    map.insert("markdownBold".to_owned(), vec![]);
    map.insert("noSuchCommand".to_owned(), vec!["cmd+j".to_owned()]);
    map.insert(
        "save".to_owned(),
        vec!["cmd+s".to_owned(), "cmd+".to_owned()],
    );
    let (custom, problems) = Custom::from_config(&map);
    assert_eq!(problems.len(), 2, "{problems:?}");
    let table = custom.apply(Os::Mac);
    let keys = |action| {
        (table.iter())
            .filter(|b| b.action == action)
            .map(|b| b.label(Os::Mac))
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(Action::QuickOpen), ["⌘O"]);
    assert!(keys(Action::OpenFile).is_empty());
    assert!(keys(Action::MarkdownBold).is_empty());
    assert_eq!(keys(Action::Save), ["⌘S"]);
    let mut written = map.clone();
    written.remove("noSuchCommand");
    written.insert("save".to_owned(), vec!["cmd+s".to_owned()]);
    assert_eq!(custom.to_config(Os::Mac), written);

    // ⌘D 改给「斜体」后，「向下复制行」或新冲突方按优先级只保留一个命令。
    let mut custom = Custom::default();
    let cmd_d = parse_spec("cmd+d").unwrap();
    custom.set(Action::MarkdownItalic, vec![cmd_d]);
    let table = custom.apply(Os::Mac);
    let found = lookup(&table, cmd_d.0, None, Context::Markdown);
    assert_eq!(found, Lookup::Run(vec![Action::MarkdownItalic]));
    // 两个改过的命令抢同一个键时，只有一个命令得到它；去掉其中一个后另一个得到。
    custom.set(Action::MarkdownBold, vec![cmd_d]);
    let table = custom.apply(Os::Mac);
    let Lookup::Run(found) = lookup(&table, cmd_d.0, None, Context::Markdown) else {
        panic!("⌘D 应有命令");
    };
    assert_eq!(found.len(), 1);
    custom.release(found[0], cmd_d);
    let table = custom.apply(Os::Mac);
    let other = lookup(&table, cmd_d.0, None, Context::Markdown);
    assert!(matches!(other, Lookup::Run(ref a) if a.len() == 1 && a[0] != found[0]));
    custom.reset(Action::MarkdownBold);
    custom.reset(Action::MarkdownItalic);
    assert!(custom.is_empty());
    for (i, action) in ACTIONS.iter().enumerate() {
        assert_eq!(Action::from_id(&action.id()), Some(*action));
        assert!(!ACTIONS[i + 1..].iter().any(|a| a.id() == action.id()));
    }
}

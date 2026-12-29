//! `keymap` 的测试：三个系统上绑定表不冲突、留白胶囊写法、「快捷键」页分组与筛选，
//! 差异标签接手的命令清单，以及输入法接管的按键。

use super::*;

#[test]
fn retired_shortcuts_are_inert_even_with_experimental_modules() {
    let (custom, problems) = Custom::from_config(
        &[
            (
                "cleanUnusedImages".to_owned(),
                vec!["ctrl+shift+i".to_owned()],
            ),
            ("pasteAsAi".to_owned(), vec!["ctrl+v".to_owned()]),
            ("toggleAttribution".to_owned(), vec![]),
        ]
        .into(),
    );
    assert!(Action::from_id("cleanUnusedImages").is_none());
    assert!(problems.is_empty());
    assert!(custom.is_empty());
}

#[test]
fn workspace_sync_shortcut_survives_other_edits_without_binding_in_default_builds() {
    let original = vec!["ctrl+s".to_owned()];
    let shortcuts = [("syncWorkspace".to_owned(), original.clone())].into();
    let (mut custom, problems) = Custom::from_config(&shortcuts);
    assert!(problems.is_empty(), "{problems:?}");
    let table = custom.apply(Os::Linux);
    let key = parse_spec("ctrl+s").unwrap();
    let expected = if cfg!(feature = "experimental-modules") {
        Action::from_id("syncWorkspace").unwrap()
    } else {
        Action::Save
    };
    assert_eq!(
        lookup(&table, key.0, None, Context::Markdown),
        Lookup::Run(vec![expected])
    );

    custom.set(Action::QuickOpen, Vec::new());
    let mut written = shortcuts;
    custom.write_config(Os::Linux, &mut written);
    assert_eq!(written["syncWorkspace"], original);
    assert!(written["quickOpen"].is_empty());
}

const ALL_OS: [Os; 3] = [Os::Mac, Os::Windows, Os::Linux];

fn bindings(os: Os) -> Vec<Binding> {
    default_bindings(os)
}

#[test]
fn hidden_files_shortcut_uses_the_unshifted_period_in_the_editor_and_tree() {
    let action = Action::ToggleHiddenFiles;
    assert!(action.in_shortcuts_page());
    assert_eq!(Action::from_id(&action.id()), Some(action));
    for os in ALL_OS {
        let modifier = if os == Os::Mac {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        let stroke = Stroke::from_event(
            &Key::Character(">".into()),
            ".",
            PhysicalKey::Code(winit::keyboard::KeyCode::Period),
            KeyLocation::Standard,
            modifier | ModifiersState::SHIFT,
        )
        .unwrap();
        let table = bindings(os);
        for context in [Context::Tree, Context::Editor, Context::Markdown] {
            assert!(
                matches!(lookup(&table, stroke, None, context), Lookup::Run(actions) if actions.first() == Some(&action))
            );
        }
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
    custom.write_config(Os::Mac, &mut map);
    assert_eq!(map, written);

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

#[test]
fn ime_punctuation_and_source_mode_shortcuts_resolve_across_platforms() {
    use winit::keyboard::{KeyCode as WinitCode, NativeKey, NativeKeyCode};

    let slash_phys = PhysicalKey::Code(WinitCode::Slash);
    let jis_slash = PhysicalKey::Code(WinitCode::IntlRo);
    let unid_phys = PhysicalKey::Unidentified(NativeKeyCode::Unidentified);

    for (os, mods, expected_mods) in [
        (Os::Mac, ModifiersState::SUPER, Mods::META),
        (Os::Windows, ModifiersState::CONTROL, Mods::CTRL),
        (Os::Linux, ModifiersState::CONTROL, Mods::CTRL),
    ] {
        let table = bindings(os);
        let expected = Stroke {
            key: KeyCode::Char('/'),
            mods: expected_mods,
        };
        let cases: Vec<(Key, &str, PhysicalKey)> = vec![
            (Key::Character("、".into()), "、", slash_phys),
            (Key::Character("／".into()), "／", slash_phys),
            (Key::Character("・".into()), "・", jis_slash),
            (Key::Character("／".into()), "／", unid_phys),
            (Key::Character("、".into()), "、", unid_phys),
            (Key::Character("・".into()), "・", unid_phys),
            (Key::Named(NamedKey::Process), "", slash_phys),
            (Key::Dead(None), "", slash_phys),
            (Key::Unidentified(NativeKey::Unidentified), "", slash_phys),
            (Key::Character("/".into()), "", unid_phys),
            (Key::Character("\u{1f}".into()), "\u{1f}", slash_phys),
        ];
        for (key, base, phys) in cases {
            let stroke = Stroke::from_event(&key, base, phys, KeyLocation::Standard, mods);
            assert_eq!(
                stroke,
                Some(expected),
                "{os:?}: failed for key={key:?}, base={base:?}, phys={phys:?}"
            );
            assert!(
                matches!(
                    lookup(&table, expected, None, Context::Markdown),
                    Lookup::Run(actions) if actions.first() == Some(&Action::MarkdownSourceMode)
                ),
                "{os:?}: MarkdownSourceMode should bind to {expected:?}"
            );
        }
    }

    // 多字符中文标点（如 `……`、`——`）在按住主修饰键时也应回退到物理键。
    let ellipsis = Stroke::from_event(
        &Key::Character("……".into()),
        "……",
        PhysicalKey::Code(WinitCode::Digit6),
        KeyLocation::Standard,
        ModifiersState::SUPER | ModifiersState::SHIFT,
    );
    assert_eq!(
        ellipsis,
        Some(Stroke {
            key: KeyCode::Char('6'),
            mods: Mods::META | Mods::SHIFT,
        })
    );
}

#[test]
fn font_size_and_paragraph_shortcuts_are_consistent_across_platforms() {
    for os in ALL_OS {
        let table = bindings(os);
        let primary = if os == Os::Mac {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };

        let reset_font = Stroke::from_event(
            &Key::Character("0".into()),
            "0",
            PhysicalKey::Code(winit::keyboard::KeyCode::Digit0),
            KeyLocation::Standard,
            primary,
        )
        .unwrap();
        for ctx in [
            Context::Markdown,
            Context::Editor,
            Context::Tree,
            Context::Find,
            Context::Other,
        ] {
            assert_eq!(
                lookup(&table, reset_font, None, ctx),
                Lookup::Run(vec![Action::ResetFontSize]),
                "{os:?}: reset font size in {ctx:?}"
            );
        }
        if os == Os::Mac {
            assert_eq!(
                lookup(&table, reset_font, None, Context::Terminal),
                Lookup::Run(vec![Action::ResetFontSize]),
                "{os:?}: reset font size in Terminal"
            );
        } else {
            assert_eq!(
                lookup(&table, reset_font, None, Context::Terminal),
                Lookup::None,
                "{os:?}: Ctrl+0 stays unassigned in Terminal"
            );
        }

        let paragraph = Stroke::from_event(
            &Key::Character("0".into()),
            "0",
            PhysicalKey::Code(winit::keyboard::KeyCode::Digit0),
            KeyLocation::Standard,
            primary | ModifiersState::ALT,
        )
        .unwrap();
        assert_eq!(
            lookup(&table, paragraph, None, Context::Markdown),
            Lookup::Run(vec![Action::MarkdownParagraph]),
            "{os:?}: MarkdownParagraph in Markdown"
        );

        let reset_zoom = Stroke::from_event(
            &Key::Character("0".into()),
            "0",
            PhysicalKey::Code(winit::keyboard::KeyCode::Digit0),
            KeyLocation::Standard,
            primary | ModifiersState::SHIFT,
        )
        .unwrap();
        for ctx in [Context::Markdown, Context::Editor, Context::Terminal] {
            assert_eq!(
                lookup(&table, reset_zoom, None, ctx),
                Lookup::Run(vec![Action::ResetZoom]),
                "{os:?}: ResetZoom in {ctx:?}"
            );
        }

        for (ch, code, expected) in [
            (
                "=",
                winit::keyboard::KeyCode::Equal,
                Action::IncreaseFontSize,
            ),
            (
                "-",
                winit::keyboard::KeyCode::Minus,
                Action::DecreaseFontSize,
            ),
        ] {
            let stroke = Stroke::from_event(
                &Key::Character(ch.into()),
                ch,
                PhysicalKey::Code(code),
                KeyLocation::Standard,
                primary,
            )
            .unwrap();
            for ctx in [Context::Markdown, Context::Editor] {
                assert_eq!(
                    lookup(&table, stroke, None, ctx),
                    Lookup::Run(vec![expected]),
                    "{os:?}: {expected:?} in {ctx:?}"
                );
            }
        }
    }
}

#[test]
fn polish_command_delete_keeps_distinct_editor_and_tree_scopes() {
    let table = bindings(Os::Mac);
    let rows = page::rows(&table, Os::Mac);
    let stroke = parse_spec("cmd+backspace").unwrap().0;
    for (context, action, when) in [
        (Context::Tree, Action::DeleteFile, When::Tree),
        (Context::Editor, Action::DeleteAllLeft, When::Editor),
    ] {
        assert_eq!(
            lookup(&table, stroke, None, context),
            Lookup::Run(vec![action])
        );
        assert!(
            rows.iter()
                .flat_map(|(_, rows)| rows)
                .any(|row| row.action == action && row.when == when)
        );
    }
}

#[test]
fn insert_table_avoids_the_desktop_terminal_shortcut() {
    let ctrl_t = parse_spec("ctrl+t").unwrap().0;
    let terminal = parse_spec("ctrl+alt+t").unwrap();
    let insert = Lookup::Run(vec![Action::MarkdownTable]);
    for os in [Os::Linux, Os::Windows] {
        let table = default_bindings(os);
        assert_eq!(
            lookup(&table, ctrl_t, None, Context::Markdown),
            insert,
            "{os:?}"
        );
        assert_eq!(
            lookup(&table, terminal.0, None, Context::Markdown),
            Lookup::None
        );
        for context in [Context::Editor, Context::Terminal] {
            assert_eq!(lookup(&table, ctrl_t, None, context), Lookup::None);
        }

        let mut custom = Custom::default();
        custom.set(Action::MarkdownTable, vec![terminal]);
        let table = custom.apply(os);
        assert_eq!(lookup(&table, terminal.0, None, Context::Markdown), insert);
        assert_eq!(
            lookup(&table, ctrl_t, None, Context::Markdown),
            Lookup::None
        );
    }
    let mac = default_bindings(Os::Mac);
    let option_cmd_t = parse_spec("alt+cmd+t").unwrap().0;
    assert_eq!(lookup(&mac, option_cmd_t, None, Context::Markdown), insert);
}

//! 对照实际排版项和输入法光标。仅检查保存原文无法发现位置跳动和样式越界。
use super::*;
use plinth_typeset::Item;

const ENTER: Action = Key(NamedKey::Enter);
const BACK: Action = Key(NamedKey::Backspace);
const DASH: Action = Character("-", KeyCode::Minus);
const SPACE: Action = Character(" ", KeyCode::Space);

fn setup(app: &mut App) {
    app.config.ui_animations = Some(false);
    app.window.focused = true;
}

enum RuleView {
    Text,
    Divider,
    PossibleHeader,
}

fn check_rule(app: &mut App, expected: &str, view: RuleView) -> f32 {
    paint_once(app);
    let center = |app: &App| {
        let rect = app.ime.cursor.unwrap();
        rect.y + rect.h / 2.
    };
    let first = center(app);
    let first_height = app.ime.cursor.unwrap().h;
    for frame in 0..2 {
        assert_eq!(with_caret(app), expected);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        let fills = layout
            .iter_blocks()
            .flat_map(|(_, _, block)| block.items())
            .filter(|it| matches!(it, Item::Fill {rect,..} if rect.w > 100. && rect.h < 10.))
            .count();
        // 文首 --- 可能打开 YAML。后台解析完成前沿用上一帧的段落结构，
        // 但必须立刻显示全部短横线，且稳定帧必须给出正确的横线和光标。
        let pending = !app
            .preview
            .markdown
            .is_checked(app.editor.active().unwrap());
        if frame == 1 {
            assert!(!pending, "未收敛 {expected:?}");
        }
        let line = expected.strip_suffix('|').unwrap().lines().last();
        assert_eq!(layout.full_text().trim_end().lines().last(), line);
        let visible = match view {
            RuleView::Text => false,
            RuleView::Divider => true,
            RuleView::PossibleHeader => !pending,
        };
        assert_eq!(fills, usize::from(visible), "{expected:?} frame={frame}");
        let current = center(app);
        assert!(
            (first - current).abs() <= 1.,
            "{expected:?} frame={frame} pending={pending} center={first} -> {current}"
        );
        assert_eq!(
            app.ime.cursor.unwrap().h,
            first_height,
            "{expected:?} frame={frame}"
        );
        settle(app);
    }
    first
}

#[test]
fn rule_preview_tracks_typing_without_jumping() {
    use RuleView::{Divider, PossibleHeader, Text};

    // 空文件没有可探测的换行格式。已有前段的样本分别用 LF 和 CRLF。
    for (prefix, eol, cost_ms) in [
        ("", "\n", 0),
        ("", "\n", 25),
        ("9\n\n", "\n", 25),
        ("9\r\n\r\n", "\r\n", 25),
    ] {
        let (mut app, dir) = live_editing_doc("md-rule-transition", prefix, prefix, setup);
        DASH.apply(&mut app);
        check_rule(&mut app, &format!("{prefix}-|"), Text);
        DASH.apply(&mut app);
        let y = check_rule(&mut app, &format!("{prefix}--|"), Text);
        let height = app.ime.cursor.unwrap().h;
        let third = || {
            if prefix.is_empty() && cost_ms > 0 {
                PossibleHeader
            } else {
                Divider
            }
        };
        for (key, raw, view) in [
            (DASH, "---", third()),
            (DASH, "----", Divider),
            (BACK, "---", Divider),
            (BACK, "--", Text),
            (DASH, "---", third()),
        ] {
            // 固定上次解析耗时，分别验证同步和超出预算的回退路径。
            app.preview.markdown.cost = Some(std::time::Duration::from_millis(cost_ms));
            key.apply(&mut app);
            let actual = check_rule(&mut app, &format!("{prefix}{raw}|"), view);
            assert_eq!(app.ime.cursor.unwrap().h, height, "{prefix:?} {raw}");
            assert!(
                (actual - y).abs() <= 1.,
                "{prefix:?} {raw} center {y} -> {actual}"
            );
        }
        ENTER.apply(&mut app);
        settle(&mut app);
        Type("7").apply(&mut app);
        check_rule(&mut app, &format!("{prefix}---{eol}{eol}7|"), Divider);
        assert!(app.live_leaf().is_some_and(|leaf| leaf.kind.is_prose()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

fn check_style(app: &mut App, mark: &str, expected: &str) {
    use plinth_render::FontKind;
    paint_once(app);
    for _ in 0..2 {
        assert_eq!(with_caret(app), expected);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        let items = layout.block_at(0).unwrap().items();
        // 逐个检查可见数字，允许为不同字体拆成多个排版项。
        let mut digits = String::new();
        for item in items {
            let Item::Text {
                text,
                x,
                baseline,
                font,
                faux,
                size,
                ..
            } = item
            else {
                continue;
            };
            for ch in text.chars().filter(char::is_ascii_digit) {
                digits.push(ch);
                let inside = matches!(ch, '1' | '7');
                assert_eq!(faux.bold, inside && mark == "**", "{expected} {ch}");
                assert_eq!(
                    *font == FontKind::Mono,
                    inside && mark == "`",
                    "{expected} {ch}"
                );
                assert_eq!(
                    faux.italic || *font == FontKind::BodyEmphasis,
                    inside && mark == "*",
                    "{expected} {ch}"
                );
                if matches!(mark, "~~" | "`") {
                    let decorated = items.iter().any(|it| {
                        let Item::Fill { rect, .. } = it else {
                            return false;
                        };
                        let probe = *x + *size * 0.2;
                        let mid = *baseline - *size * 0.3;
                        rect.x <= probe
                            && probe < rect.right()
                            && rect.y <= mid + 0.5
                            && mid <= rect.y + rect.h + 0.5
                            && (rect.h < *size / 2.) == (mark == "~~")
                    });
                    assert_eq!(
                        decorated, inside,
                        "{expected} {ch} x={x} baseline={baseline} size={size}"
                    );
                }
            }
        }
        assert_eq!(
            digits,
            expected
                .chars()
                .filter(char::is_ascii_digit)
                .collect::<String>()
        );
        settle(app);
    }
}

#[test]
fn inline_style_stays_inside_delimiters_when_reentering() {
    for (mark, key) in [("*", STAR), ("**", STAR), ("~~", TILDE), ("`", TICK)] {
        let (mut app, dir) = live_editing_doc("md-inline-style", "9 ", "9 ", setup);
        for action in std::iter::repeat_n(key, mark.len())
            .chain([Type("1")])
            .chain(std::iter::repeat_n(key, mark.len()))
        {
            action.apply(&mut app);
            settle(&mut app);
        }
        Type("2").apply(&mut app);
        check_style(&mut app, mark, &format!("9 {mark}1{mark}2|"));
        for _ in 0..=mark.len() {
            LEFT.apply(&mut app);
            settle(&mut app);
        }
        Type("7").apply(&mut app);
        check_style(&mut app, mark, &format!("9 {mark}17|{mark}2"));
        TAB.apply(&mut app);
        check_style(&mut app, mark, &format!("9 {mark}17{mark}|2"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn inline_code_expands_on_click_without_changing_the_hit() {
    let x = |app: &App, at| {
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        layout.caret_point(at).unwrap().0
    };
    for ticks in ["`", "``"] {
        let src = format!("前{ticks}ab{ticks}、`cd`后\n\n末行");
        let (mut app, dir) = live_editing_doc("md-code-click", &src, "末行", setup);
        let b = src.find('b').unwrap();
        let d = src.find('d').unwrap();
        let (before_b, before_d) = (x(&app, b), x(&app, d));

        // 按收起时的坐标点击。展开后光标和后文右移，插入位置仍是原文中的同一字节。
        click_at(&mut app, b);
        assert_eq!(with_caret(&app), src.replace("ab", "a|b"));
        let shift = x(&app, b) - before_b;
        assert!(shift > 0.0, "{src}");
        assert!((x(&app, d) - before_d - 2.0 * shift).abs() < 0.1, "{src}");
        click_at(&mut app, d);
        assert_eq!(with_caret(&app), src.replace("cd", "c|d"));
        assert!((x(&app, b) - before_b).abs() < 0.1, "{src}");
        Type("7").apply(&mut app);
        assert_eq!(with_caret(&app), src.replace("cd", "c7|d"));
        Undo.apply(&mut app);
        settle(&mut app);
        click_at(&mut app, src.len());
        assert_eq!(with_caret(&app), format!("{src}|"));
        assert!((x(&app, d) - before_d).abs() < 0.1, "{src}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

const HASH: Action = Character("#", KeyCode::Digit3);

fn play(app: &mut App, keys: &[Action]) {
    for key in keys {
        key.apply(app);
        settle(app);
    }
}

#[test]
fn typed_prefixes_keep_tags_breaks_and_reversible_indents() {
    for (keys, expected) in [
        (&[HASH, Type("1"), Type("2"), ENTER][..], "#12\n\n|"),
        (&[HASH, SPACE, Type("8"), HardBreak, Type("9")], "# 8  \n9|"),
        (&[HASH, TAB, Type("1"), ENTER], "# 1\n\n|"),
        (&[HASH, SPACE, TAB, Outdent, Type("5"), ENTER], "# 5\n\n|"),
        (
            &[
                HASH,
                HASH,
                HASH,
                HASH,
                HASH,
                HASH,
                HASH,
                SPACE,
                Type("7"),
                ENTER,
            ],
            "####### 7\n\n|",
        ),
        (
            &[Clipboard("# 中文标题"), LEFT, Type("7"), ENTER],
            "# 中文标7\n\n|题",
        ),
    ] {
        let (mut app, dir) = live_editing_doc("md-typed-prefixes", "", "", setup);
        play(&mut app, keys);
        assert_eq!(with_caret(&app), expected, "{keys:?}");
        app.save_active();
        app.wait_for_saves();
        assert_eq!(
            std::fs::read_to_string(dir.join("LIVE.md")).unwrap(),
            expected.replace('|', "")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn marker_retraction_and_decimal_to_list_leave_normal_prose() {
    for (keys, expected) in [
        (&[DASH, SPACE, BACK, Type("7")][..], "7|"),
        (
            &[
                Type("1"),
                Character(".", KeyCode::Period),
                Type("2"),
                BACK,
                SPACE,
                Type("3"),
                ENTER,
                ENTER,
                Type("4"),
            ],
            "1. 3\n\n4|",
        ),
    ] {
        let (mut app, dir) = live_editing_doc("md-retract-marker", "", "", setup);
        for (i, action) in keys.iter().enumerate() {
            play(&mut app, &[*action]);
            if expected.starts_with('1') {
                match i {
                    2 => assert_eq!(with_caret(&app), "1.2|"),
                    4 => assert_eq!(with_caret(&app), "1. |"),
                    6 => assert_eq!(with_caret(&app), "1. 3\n2. |"),
                    _ => {}
                }
            }
        }
        assert_eq!(with_caret(&app), expected);
        assert!(app.live_leaf().is_some_and(|leaf| leaf.kind.is_prose()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn select_all_after_typing_expands_from_block_to_document() {
    let (mut app, dir) = live_editing_doc("md-typed-select", "", "", setup);
    play(&mut app, &[Type("1"), ENTER, Type("2")]);
    for selected in ["2", "1\n\n2"] {
        app.run_action(crate::keymap::Action::SelectAll);
        let doc = app.editor.active().unwrap();
        assert_eq!(
            doc.text().rope().unwrap().slice(doc.selection.range()),
            selected
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn saved_draft_confirms_and_supports_reentry_from_the_next_line() {
    let (mut app, dir) = live_editing_doc("md-heading-save-return", "", "", setup);
    let height = app.ime.cursor.unwrap().h;
    play(&mut app, &[HASH, SPACE, Type("1"), Type("3")]);
    app.save_active();
    app.wait_for_saves();
    settle(&mut app);
    let path = dir.join("LIVE.md");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# 13");
    assert_eq!(app.ime.cursor.unwrap().h, height);
    assert_eq!(app.preview.markdown.full_text().unwrap().trim(), "# 13");
    play(&mut app, &[ENTER, Key(NamedKey::ArrowUp)]);
    assert!(app.ime.cursor.unwrap().h > height);
    let end = if cfg!(target_os = "macos") {
        app.pointer.modifiers = command_modifiers();
        NamedKey::ArrowRight
    } else {
        NamedKey::End
    };
    Key(end).apply(&mut app);
    app.pointer.modifiers = ModifiersState::empty();
    play(&mut app, &[Type("4"), Key(NamedKey::ArrowDown)]);
    assert_eq!(with_caret(&app), "# 134\n\n|");
    app.save_active();
    app.wait_for_saves();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "# 134\n\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn heading_list_and_tab_inside_a_pasted_fence_are_code() {
    let (mut app, dir) = live_editing_doc("md-fence-markers", "", "", setup);
    play(
        &mut app,
        &[
            Clipboard("```js"),
            ENTER,
            HASH,
            SPACE,
            Type("1"),
            ENTER,
            DASH,
            SPACE,
            Type("2"),
            TAB,
            Type("3"),
        ],
    );
    assert_eq!(with_caret(&app), "```js\n# 1\n- 2 3|\n```");
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let items = layout.block_at(0).unwrap().items();
    assert!(items.iter().any(|item| matches!(item, Item::Code { .. })));
    assert!(!items.iter().any(|item| matches!(item, Item::Marker { .. })));
    std::fs::remove_dir_all(dir).unwrap();
}

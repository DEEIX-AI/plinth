use super::*;

fn insert(text: &str, at: usize, crlf: bool) -> String {
    let mut rope = Rope::from_str(text);
    let tx = plan_insert_footnote(&rope, Selection::point(at), crlf);
    tx.apply(&mut rope);
    assert_eq!(tx.after, Selection::point(rope.len_chars()));
    rope.to_string()
}

#[test]
fn a_missing_closing_bracket_and_the_largest_number_do_not_steal_an_earlier_reference() {
    let text = format!("未完成 [^ [^1] [^3] [^{}]", u64::MAX);
    assert_eq!(insert(&text, 0, false), format!("[^2]{text}\n\n[^2]: "));
    let text = "甲[^没有结束[^5]";
    assert_eq!(insert(text, 1, false), "甲[^6][^没有结束[^5]\n\n[^6]: ");
}

#[test]
fn only_the_breaks_after_the_reference_separate_the_definition() {
    for nl in ["\n", "\r\n"] {
        for before in 0..=3 {
            for after in 0..=3 {
                let left = format!("月亮🌙{}", nl.repeat(before));
                let text = format!("{left}{}", nl.repeat(after));
                assert_eq!(
                    insert(&text, left.chars().count(), nl == "\r\n"),
                    format!("{left}[^1]{}[^1]: ", nl.repeat(after.max(2))),
                    "{text:?} + {before}"
                );
            }
        }
    }
}

fn at_bar(text: &str) -> (String, Selection) {
    let (before, after) = text.split_once('│').unwrap();
    (
        format!("{before}{after}"),
        Selection::point(before.chars().count()),
    )
}

#[test]
fn in_a_long_document_check_the_actual_insertion_and_definition_blocks() {
    let part = "保留原文\n\n";
    let middle = part.repeat(1 + crate::mapping::COMMAND_PARSE_BYTES / part.len());
    for (here, tail, allowed) in [
        ("甲│", "[^7]: 早先的说明", true),
        ("甲│", "```\n代码", false),
        ("甲│", "```\n代码\n```", true),
        ("甲│", "<!-- 尚未结束", false),
        ("甲│", "> ```\n> 示例", true),
        ("`代│码`", "乙", false),
        ("[甲](a│.md)", "乙", false),
        ("> ---│", "乙", false),
        ("---│c", "乙", true),
    ] {
        let (text, caret) = at_bar(&format!("{middle}{here}\n\n{middle}{tail}"));
        let rope = Rope::from_str(&text);
        let parsed = plinth_markdown::parse_with_options(&text, Default::default());
        let src = SourceBridge::current(&rope, &parsed);
        let plan = plan_live_footnote(&src, caret, false);
        assert_eq!(plan.is_some(), allowed, "{here} + {tail}");
        if let Some(tx) = plan {
            let label = if tail.starts_with("[^7]") {
                "[^8]"
            } else {
                "[^1]"
            };
            assert_eq!(tx.changes[0].inserted, label);
            assert_eq!(tx.changes[1].inserted, format!("\n\n{label}: "));
        }
    }
}

#[test]
fn after_a_local_edit_in_a_long_document_use_the_current_block() {
    let before = "长段落\n\n".repeat(1800);
    let after = "\n\n后文\n";
    let old = format!("{before}> {after}");
    let parsed = plinth_markdown::parse_with_options(&old, Default::default());
    let at = before.len() + 2;
    for (paste, allowed) in [
        ("---", false),
        ("---c", true),
        ("`代码`", true),
        ("~~~", false),
    ] {
        let text = format!("{before}> {paste}{after}");
        let rope = Rope::from_str(&text);
        let src = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
            at,
            0,
            paste.len(),
        )]);
        let caret = Selection::point(rope.byte_to_char(at + paste.len()));
        assert_eq!(
            plan_live_footnote(&src, caret, false).is_some(),
            allowed,
            "{paste}"
        );
    }
}

#[test]
fn disabled_footnotes_do_not_add_unusable_markers() {
    let text = "甲乙";
    let rope = Rope::from_str(text);
    let parsed = plinth_markdown::parse_with_options(
        text,
        plinth_markdown::ParseOptions {
            footnotes: false,
            ..Default::default()
        },
    );
    let src = SourceBridge::current(&rope, &parsed);
    let caret = Selection::point(1);
    assert!(plan_live_footnote(&src, caret, false).is_none());
    assert_eq!(
        plan_insert_footnote(&rope, caret, false).changes[0].inserted,
        "[^1]"
    );
}

#[test]
fn a_note_command_cannot_rename_definitions_or_split_reference_labels() {
    for (initial, allowed) in [
        ("甲[│^茶]后\n\n[^茶]: 一杯茶", false),
        ("甲[^茶│]后\n\n[^茶]: 一杯茶", false),
        ("甲│[^茶]后\n\n[^茶]: 一杯茶", true),
        ("甲[^茶]│后\n\n[^茶]: 一杯茶", true),
        ("甲[^茶]后\n\n│[^茶]: 一杯茶", false),
        ("甲[^茶]后\n\n[^茶]│: 一杯茶", false),
        ("甲[^茶]后\n\n[^茶]: │一杯茶", true),
        ("甲[^茶]后\n\n[^茶]: 一│杯茶", true),
        ("甲[^茶]后\n\n[^茶]: │", true),
        ("[茶]\n\n[│茶]: 茶.md", false),
        ("[茶]\n\n[茶]│: 茶.md", false),
        ("[茶]\n\n[茶]: 茶.md│", false),
        ("[茶]\n\n[茶]: 茶.md\n│", true),
        ("甲[茶][a│bc]后\n\n[abc]: a.md", false),
        ("甲[^未│配对]后", false),
        ("甲[未│配对]后", true),
    ] {
        let (text, caret) = at_bar(initial);
        let rope = Rope::from_str(&text);
        let parsed = plinth_markdown::parse(&text);
        let fresh = SourceBridge::current(&rope, &parsed);
        let old = plinth_markdown::parse("");
        let pending =
            SourceBridge::new(&rope, &old, 1, Some(0)).with_byte_changes(vec![(0, 0, text.len())]);
        for bridge in [&fresh, &pending] {
            assert_eq!(
                plan_live_footnote(bridge, caret, false).is_some(),
                allowed,
                "{initial} fresh={}",
                bridge.is_fresh()
            );
        }
    }
}

#[test]
fn a_concurrent_edit_at_the_end_can_swallow_or_release_a_definition() {
    let initial = format!("甲\n\n{}结尾", "长文\n\n".repeat(2400));
    let parsed = plinth_markdown::parse(&initial);
    for (added, allowed) in [
        ("\n\n```\n示例", false),
        ("\n\n<!--", false),
        ("\n\n~~~\n示例\n~~~", true),
        ("继续", true),
    ] {
        let text = format!("{initial}{added}");
        let rope = Rope::from_str(&text);
        let pending = SourceBridge::new(&rope, &parsed, 2, Some(1)).with_byte_changes(vec![(
            initial.len(),
            0,
            added.len(),
        )]);
        assert_eq!(
            plan_live_footnote(&pending, Selection::point(1), false).is_some(),
            allowed,
            "{added:?}"
        );
    }
}

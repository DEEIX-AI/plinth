//! `plinth-richtext::seamless` 单元测试：隐藏定界符导航、待输入样式、智能退格/前删、跨边界选区配平及浮层修改。

use plinth_core::Selection;
use plinth_markdown::{ParseOptions, parse_with_options};
use ropey::Rope;

use crate::commands::EditPlan;
use crate::mapping::SourceBridge;

use super::*;

fn apply_plan(rope: &mut Rope, plan: EditPlan) -> Selection {
    let replace_bytes = rope.char_to_byte(plan.replace.start)..rope.char_to_byte(plan.replace.end);
    let _ = replace_bytes;
    rope.remove(plan.replace.clone());
    rope.insert(plan.replace.start, &plan.insert);
    plan.selection
}

fn leaf_for(rope: &Rope, byte: usize, opts: ParseOptions) -> crate::LiveLeaf {
    let text = rope.to_string();
    let parsed = parse_with_options(&text, opts);
    SourceBridge::new(rope, &parsed, 1, Some(1))
        .leaf_at(byte)
        .expect("leaf expected")
}

#[test]
fn horizontal_navigation_skips_hidden_syntax_and_atomic_math_in_single_press() {
    let opts = ParseOptions::default();
    let mut rope = Rope::from_str("## Hi **bold** and $x^2$ end");
    let text = rope.to_string();
    let parsed = parse_with_options(&text, opts);
    let leaf = leaf_for(&rope, 3, opts);

    // 光标停在 "## " 之后（byte 3），向右单步依次跨越普通文字、`**`、`$` 公式原子项。
    let mut sel = Selection::point(3);
    let mut visited = Vec::new();
    for _ in 0..16 {
        let Some(next) = plan_horizontal_move(
            &rope,
            Some(&parsed),
            None,
            true,
            Some(&leaf),
            sel,
            true,
            false,
            0,
            opts,
        ) else {
            break;
        };
        sel = next;
        visited.push(sel.head);
    }
    // `Hi **bold**` 中 `' '` 后落在 byte 8 (`**` 前)，再向右一次直接跨过 `**` + `'b'` 到 byte 9 (`**b|old**`)，无卡顿。
    assert!(visited.contains(&9), "visited={visited:?}");
    let math_end = text.find("$x^2$").unwrap() + "$x^2$".len();
    assert!(visited.contains(&math_end), "visited={visited:?}");

    // 反向向左同理，一步跨过 `$x^2$` 回到之前，且停在 `**bold**` 的各可见字符上，不卡在 `0..3` 的 `## ` 上。
    for _ in 0..8 {
        if let Some(prev) = plan_horizontal_move(
            &rope,
            Some(&parsed),
            None,
            true,
            Some(&leaf),
            sel,
            false,
            false,
            0,
            opts,
        ) {
            sel = prev;
        }
    }
    assert!(sel.head >= 3);
    let _ = &mut rope;
}

#[test]
fn pending_marks_wrap_first_typed_text_and_toggle_cleanly_at_closing_mark() {
    let opts = ParseOptions::default();
    let mut rope = Rope::from_str("Hello ");
    let mut sel = Selection::point(6);
    let mut state = SeamlessState::default();
    let leaf = leaf_for(&rope, 6, opts);

    // 空选区按 ⌘B 不写入 `****`，只挂起待输入状态。
    let out = plan_format_toggle(&rope, Some(&leaf), sel, "**", &mut state, 1u32, 1, opts);
    assert_eq!(out, FormatToggleOutcome::UpdatedPending);
    assert_eq!(rope.to_string(), "Hello ");
    assert_eq!(state.active_pending(1u32, 1, 6), &["**"]);

    // 键入 "world" 自动包裹为 "**world**"，光标留在 closing `**` 内侧（offset 13）。
    let plan = plan_insert(
        &rope,
        Some(&leaf),
        sel,
        "world",
        state.active_pending(1u32, 1, 6),
        opts,
    )
    .expect("pending wrap expected");
    sel = apply_plan(&mut rope, plan);
    assert_eq!(rope.to_string(), "Hello **world**");
    assert_eq!(sel.head, 13);

    // 光标停在闭合 `**` 内侧再按 ⌘B，直接跳出到闭合标记外（offset 15）而无需改写 Rope。
    let leaf2 = leaf_for(&rope, 13, opts);
    let out = plan_format_toggle(&rope, Some(&leaf2), sel, "**", &mut state, 1u32, 2, opts);
    assert_eq!(out, FormatToggleOutcome::MoveCaret(15));
}

#[test]
fn smart_backspace_and_delete_downgrade_prefixes_and_clean_empty_wrappers() {
    let opts = ParseOptions::default();

    // 1. 标题行首退格降级为正文。
    let mut rope = Rope::from_str("## Title");
    let leaf = leaf_for(&rope, 3, opts);
    let plan = plan_backspace(&rope, None, Some(&leaf), Selection::point(3), 0, opts)
        .expect("heading prefix backspace");
    let sel = apply_plan(&mut rope, plan);
    assert_eq!(rope.to_string(), "Title");
    assert_eq!(sel.head, 0);

    // 2. 删除 `**a**` 中唯一字符（光标在外侧 `**a**|` 或内侧 `**a|**`）会连同 `****` 一并清干净。
    for caret in [5usize, 3usize] {
        let mut r = Rope::from_str("**a**");
        let l = leaf_for(&r, caret, opts);
        let plan = plan_backspace(&r, None, Some(&l), Selection::point(caret), 0, opts).unwrap();
        let s = apply_plan(&mut r, plan);
        assert_eq!(r.to_string(), "");
        assert_eq!(s.head, 0);
    }

    // 3. 光标在 `**hi**` 末尾退格删除 'i'，保留 `'h'` 为 `**h**`。
    let mut r = Rope::from_str("**hi**");
    let l = leaf_for(&r, 6, opts);
    let plan = plan_backspace(&r, None, Some(&l), Selection::point(6), 0, opts).unwrap();
    let s = apply_plan(&mut r, plan);
    assert_eq!(r.to_string(), "**h**");
    assert_eq!(s.head, 3);

    // 4. 向前 Delete `**|a**`（光标在开头）或 `[a](url)` 内仅剩一字时同样清除空壳。
    let mut r = Rope::from_str("**a**");
    let l = leaf_for(&r, 0, opts);
    let plan = plan_delete(&r, None, Some(&l), Selection::point(0), opts).unwrap();
    apply_plan(&mut r, plan);
    assert_eq!(r.to_string(), "");

    let mut r = Rope::from_str("hi $x^2$ ok");
    let math_end = "hi $x^2$".chars().count();
    let l = leaf_for(&r, math_end, opts);
    let plan = plan_backspace(&r, None, Some(&l), Selection::point(math_end), 0, opts).unwrap();
    apply_plan(&mut r, plan);
    assert_eq!(r.to_string(), "hi  ok");
}

#[test]
fn cross_boundary_selection_deletion_and_replacement_keep_markdown_balanced() {
    let opts = ParseOptions::default();

    // Case A: 普通正文 -> 粗体内部跨边界删除："Hello **world**" 选 "lo **wor"
    let mut rope = Rope::from_str("Hello **world**");
    let leaf = leaf_for(&rope, 3, opts);
    let sel = Selection::new(3, 11);
    let plan = plan_backspace(&rope, None, Some(&leaf), sel, 0, opts).unwrap();
    apply_plan(&mut rope, plan);
    assert_eq!(rope.to_string(), "Hel**ld**");

    // Case B: 粗体内部 -> 普通正文跨边界替换："**bold** world" 选 "ld** wo" 输入 "X"
    let mut rope = Rope::from_str("**bold** world");
    let leaf = leaf_for(&rope, 4, opts);
    let sel = Selection::new(4, 11);
    let plan = plan_insert(&rope, Some(&leaf), sel, "X", &[], opts).unwrap();
    apply_plan(&mut rope, plan);
    assert_eq!(rope.to_string(), "**boX**rld");

    // Case C: 两个相同粗体区间跨空白合并删除："**one** and **two**" 选 "ne** and **tw"
    let mut rope = Rope::from_str("**one** and **two**");
    let leaf = leaf_for(&rope, 3, opts);
    let sel = Selection::new(3, 16);
    let plan = plan_backspace(&rope, None, Some(&leaf), sel, 0, opts).unwrap();
    apply_plan(&mut rope, plan);
    assert_eq!(rope.to_string(), "**oo**");
}

#[test]
fn link_and_math_popover_plans_update_cleanly() {
    let mut rope = Rope::from_str("see [old](https://a.com) and $x$");
    let edit_link = plan_link_edit(&rope, 4..24, "new", "https://b.com");
    apply_plan(&mut rope, edit_link);
    assert_eq!(rope.to_string(), "see [new](https://b.com) and $x$");

    let unlink = plan_link_unlink(&rope, 4..24, "new");
    apply_plan(&mut rope, unlink);
    assert_eq!(rope.to_string(), "see new and $x$");

    let math_edit = plan_math_edit(&rope, 12..15, "y^2", false);
    apply_plan(&mut rope, math_edit);
    assert_eq!(rope.to_string(), "see new and $y^2$");
}

#[test]
fn editing_latex_keeps_delimiters_even_before_a_digit() {
    for (source, display, expected) in [
        (r"\(x^2\)", false, r"\(y^3\)"),
        ("\\[\nx^2\n\\]", true, "\\[\ny^3\n\\]"),
    ] {
        let mut rope = Rope::from_str(&format!("前{source}2"));
        let start = "前".len();
        let plan = plan_math_edit(&rope, start..start + source.len(), "y^3", display);
        apply_plan(&mut rope, plan);
        assert_eq!(rope.to_string(), format!("前{expected}2"));
    }
}

#[test]
fn trailing_closing_syntax_handles_nested_lists_and_ignores_indented_code() {
    let opts = ParseOptions::default();

    for line in [
        "  - `任务/已完成/`：`status: Done`",
        "    - `三级`：`status: Deep`",
        "\t- `制表`：`status: Tab`",
    ] {
        let before_close = line.len() - 1;
        assert_eq!(
            trailing_closing_syntax_end(line, before_close, opts),
            Some(line.len()),
            "expected trailing backtick match for {line:?}"
        );
        assert_eq!(trailing_closing_syntax_end(line, line.len(), opts), None);
    }

    let bold = "    - 标题：**重点**";
    let before_bold_close = bold.len() - 2;
    assert_eq!(
        trailing_closing_syntax_end(bold, before_bold_close, opts),
        Some(bold.len())
    );

    let indented_code = "    `status: Code`";
    assert_eq!(
        trailing_closing_syntax_end(indented_code, indented_code.len() - 1, opts),
        None
    );

    let indent_pos = "    - `x`";
    assert_eq!(trailing_closing_syntax_end(indent_pos, 2, opts), None);
}

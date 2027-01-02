//! `enter` 的测试：回车拆分段落、续写和结束列表与引用、闭合围栏，退格逐个删除标记，Tab
//! 嵌套列表项。

use super::*;

#[test]
fn task_continuation_uses_the_list_margin_without_the_checkbox() {
    for (before, expected) in [
        ("- [ ] 甲", "  \n  "),
        ("- [x] 甲", "  \n  "),
        ("  1. [X] 甲", "  \n     "),
        ("> - [ ] 甲", "  \n>   "),
    ] {
        assert_eq!(hard_break(before).text, expected);
    }
}

/// 在 `text` 的光标处（用 `|` 标出）按回车，返回改完的文字（光标仍用 `|` 标出）。
fn press(text: &str) -> String {
    let at = text.find('|').unwrap();
    let text = text.replace('|', "");
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let next = match text.get(end + 1..).and_then(|t| t.split('\n').next()) {
        Some(line) if !line.trim().is_empty() => {
            if super::super::parse(&text).leaves.iter().any(|leaf| {
                leaf.kind.is_prose() && leaf.range.contains(&at) && leaf.range.end > end + 1
            }) {
                NextLine::Continuation
            } else {
                NextLine::Block
            }
        }
        _ => NextLine::BlankOrEnd,
    };
    let above = text[..start.saturating_sub(1)].rsplit('\n');
    let above: Vec<&str> = if start == 0 {
        Vec::new()
    } else {
        above.collect()
    };
    let (edit, trailing) = enter(&text[start..at], &text[at..end], next, above.into_iter());
    let from = at - edit.before;
    let to = at + edit.after;
    format!("{}{}|{trailing}{}", &text[..from], edit.text, &text[to..])
}

#[test]
fn lists_continue_and_end() {
    assert_eq!(press("- 一|"), "- 一\n- |");
    assert_eq!(press("* 一|二"), "* 一\n* |二");
    assert_eq!(press("9. 九|"), "9. 九\n10. |");
    assert_eq!(press("1) 一|"), "1) 一\n2) |");
    assert_eq!(press("- [x] 做完|"), "- [x] 做完\n- [ ] |");
    // 空项：结束列表，另起一段。
    assert_eq!(press("- 一\n- |"), "- 一\n\n|");
    assert_eq!(press("- 一\n- [ ] |"), "- 一\n\n|");
    // 列表中间的空项：上下各留 1 个分隔空行，光标落中间独立段。
    assert_eq!(press("- 一\n- |\n- 二"), "- 一\n\n|\n\n- 二");
    assert_eq!(press("- |\n- 二"), "|\n\n- 二");
    assert_eq!(press("\n- |\n- 二"), "\n|\n\n- 二");
    assert_eq!(
        press("- [ ] 一\n- [ ] |\n- [ ] 二"),
        "- [ ] 一\n\n|\n\n- [ ] 二"
    );
    assert_eq!(press("1. 一\n2. |\n3. 二"), "1. 一\n\n|\n\n3. 二");
    // 写过子项后双回车先回父项正文，不抢先创建新的父项。
    assert_eq!(press("1. 一\n   - 甲\n   - |"), "1. 一\n   - 甲\n\n   |");
    assert_eq!(
        press("- 一\n  - 甲\n    - 子\n    - |"),
        "- 一\n  - 甲\n    - 子\n\n    |"
    );
    // 分隔线、粗体开头不是列表。
    assert_eq!(press("**粗**|"), "**粗**\n\n|");
}

#[test]
fn list_heading_enters_body_before_an_empty_paragraph_starts_a_sibling() {
    for (head, margin, sibling) in [
        ("- 甲", "  ", "- "),
        ("9. 甲", "   ", "10. "),
        ("- [x] 甲", "  ", "- [ ] "),
        ("1. 父\n   * 甲", "     ", "   * "),
        ("> > 10) 甲", "> >     ", "> > 11) "),
    ] {
        let blank = format!("\n{}\n", margin.trim_end());
        let gap = format!("{blank}{margin}");
        for level in 1..=6 {
            let title = format!("{head}{gap}{} 标题", "#".repeat(level));
            let body = press(&format!("{title}|"));
            assert_eq!(body, format!("{title}{gap}|"));
            assert_eq!(press(&body), format!("{title}{blank}{sibling}|"));
            let next = press(&body.replace('|', "说明|"));
            assert_eq!(next, format!("{title}{gap}说明{gap}|"));
            assert_eq!(press(&next), format!("{title}{gap}说明{blank}{sibling}|"));
        }
    }
    assert_eq!(
        press("- 甲\n  # 标|题\n- 乙"),
        "- 甲\n  # 标\n\n  |题\n- 乙"
    );
    assert_eq!(
        press("- 甲\n\n  |说明\n\n- 乙"),
        "- 甲\n\n  \n\n  |说明\n\n- 乙"
    );
    assert_eq!(
        press("- 甲\n  # 标题\n  正文|"),
        "- 甲\n  # 标题\n  正文\n\n  |"
    );
    // 首段的普通换行和显式硬换行都不创建独立段落。
    assert_eq!(press("- 甲\n  换行|"), "- 甲\n  换行\n- |");
    assert_eq!(press("- 甲  \n  换行|"), "- 甲  \n  换行\n- |");
    assert_eq!(press("  # 标题|"), "  # 标题\n\n|");
    assert_eq!(
        press("- 甲\n\n外文\n\n  # 标题|"),
        "- 甲\n\n外文\n\n  # 标题\n\n|"
    );
}

/// 在 `before` 末尾按删除键，返回修改后的行；按普通删除处理时返回 `None`。
fn delete(before: &str) -> Option<String> {
    let edit = backspace(before)?;
    Some(format!(
        "{}{}",
        &before[..before.len() - edit.before],
        edit.text
    ))
}

#[test]
fn backspace_removes_one_marker() {
    assert_eq!(delete("- [ ] ").as_deref(), Some("- "));
    assert_eq!(delete("- [x]").as_deref(), Some("- "));
    assert_eq!(delete("- ").as_deref(), Some("  "));
    assert_eq!(delete("  10. ").as_deref(), Some("      "));
    assert_eq!(delete("> - ").as_deref(), Some(">   "));
    assert_eq!(delete("> ").as_deref(), Some(""));
    assert_eq!(delete("> > ").as_deref(), Some("> "));
    assert_eq!(delete("\t> ").as_deref(), Some("\t"));
    assert_eq!(delete("    > ").as_deref(), Some("    "));
    assert_eq!(delete("\t> > ").as_deref(), Some("\t> "));
    assert_eq!(delete("## ").as_deref(), Some(""));
    assert_eq!(delete("> # ").as_deref(), Some("> "));
    assert_eq!(delete("- ### ").as_deref(), Some("- "));
    assert_eq!(delete("#"), None);
    assert_eq!(delete("####### "), None);
    assert_eq!(delete("# 标"), None);
    // 光标前还有文字、只有缩进、或为空行时按普通删除处理。
    assert_eq!(delete("- 甲"), None);
    assert_eq!(delete("  "), None);
    assert_eq!(delete(""), None);
    assert_eq!(delete("**"), None);
}

/// 在 `text` 的最后一行上按 Tab（`outdent` 为真时为 ⇧Tab），返回修改后的文字。
fn tab(text: &str, outdent: bool) -> Option<String> {
    let (above, line) = text.rsplit_once('\n').unwrap_or(("", text));
    let lines: Vec<&str> = if above.is_empty() {
        Vec::new()
    } else {
        above.rsplit('\n').collect()
    };
    let (range, indent) = shift(line, lines.into_iter(), outdent)?;
    let mut text = text.to_owned();
    let start = text.len() - line.len();
    text.replace_range(start + range.start..start + range.end, &indent);
    Some(text)
}

#[test]
fn enter_after_a_fence_closes_it() {
    let close = |line: &str, below: &[&str]| fence(line, "", below.iter().copied());
    let open = |head: &str, tail: &str| {
        Some(Fence::Open {
            head: head.to_owned(),
            tail: tail.to_owned(),
        })
    };
    assert_eq!(close("```rust", &[]), open("\n", "\n```"));
    assert_eq!(close("> ~~~~", &["后文"]), open("\n> ", "\n> ~~~~"));
    assert_eq!(close(">   ~~~js", &[]), open("\n>   ", "\n>   ~~~"));
    assert_eq!(close("    ```", &[]), None);
    assert_eq!(
        opening_backtick_fence_close("  ```text"),
        Some((5, "  ```".to_owned()))
    );
    assert_eq!(close("$$", &["", "$$"]), open("\n", "\n$$"));
    // 下一个代码块的开围栏不视为闭围栏。
    assert_eq!(
        close("```", &["文字", "```js", "x", "```"]),
        open("\n", "\n```")
    );
    // 已闭合时按普通换行处理。
    assert_eq!(close("```rust", &["x", "```"]), Some(Fence::Closed));
    assert_eq!(close("$$", &["x^2", "$$"]), Some(Fence::Closed));
    assert_eq!(close("`` `a` ``", &[]), None);
    assert_eq!(close("正文", &[]), None);
    assert_eq!(fence("```", "x", std::iter::empty()), None);
}

#[test]
fn tab_nests_list_items() {
    assert_eq!(tab("- 一\n- 二", false).as_deref(), Some("- 一\n  - 二"));
    // 有序列表项成为第一个子项时从 1 开始编号，之后的子项接着上一项编号。
    assert_eq!(
        tab("1. 一\n2. 二", false).as_deref(),
        Some("1. 一\n   1. 二")
    );
    assert_eq!(
        tab("1. 一\n   1. 甲\n2. 乙", false).as_deref(),
        Some("1. 一\n   1. 甲\n   2. 乙")
    );
    assert_eq!(
        tab("- 一\n  - 甲\n  - 乙", false).as_deref(),
        Some("- 一\n  - 甲\n    - 乙")
    );
    // 第一项没有上一项，保持不变。
    assert_eq!(tab("段落\n- 一", false).as_deref(), Some("段落\n- 一"));
    assert_eq!(tab("- 一\n  - 甲", false).as_deref(), Some("- 一\n  - 甲"));
    assert_eq!(
        tab("> - 一\n> - 二", false).as_deref(),
        Some("> - 一\n>   - 二")
    );
    // ⇧Tab 退出一层。
    assert_eq!(
        tab("- 一\n  - 甲\n    - 子", true).as_deref(),
        Some("- 一\n  - 甲\n  - 子")
    );
    assert_eq!(tab("1. 一\n   - 甲", true).as_deref(), Some("1. 一\n- 甲"));
    // 有序列表项退出一层后接在上一层的那一项之后编号。
    assert_eq!(
        tab("1. 一\n2. 二\n   1. 甲\n   2. 乙", true).as_deref(),
        Some("1. 一\n2. 二\n   1. 甲\n3. 乙")
    );
    assert_eq!(tab("- 一", true).as_deref(), Some("- 一"));
    // 不是列表项时按普通缩进处理。
    assert_eq!(tab("- 一\n段落", false), None);
}

#[test]
fn above_item_boundaries_stop_across_paragraphs_headings_and_fences() {
    assert_eq!(
        tab("- a\n\nParagraph\n\n- b", false).as_deref(),
        Some("- a\n\nParagraph\n\n- b")
    );
    assert_eq!(
        tab("- a\n# Heading\n- b", false).as_deref(),
        Some("- a\n# Heading\n- b")
    );
    assert_eq!(
        tab("- a\n```\ncode\n```\n- b", false).as_deref(),
        Some("- a\n```\ncode\n```\n- b")
    );
    assert_eq!(
        tab("- a\n  ```\n  code\n  ```\n- b", false).as_deref(),
        Some("- a\n  ```\n  code\n  ```\n  - b")
    );
    assert_eq!(
        tab("- a\n  - child\n\n  para\n\n  - child2", false).as_deref(),
        Some("- a\n  - child\n\n  para\n\n  - child2")
    );
    assert_eq!(
        press("- a\n  - child\n\n  para\n\n  - |"),
        "- a\n  - child\n\n  para\n\n- |"
    );
}

#[test]
fn orphan_indented_empty_ordered_item_keeps_number_and_quotes_split() {
    assert_eq!(press("  1. |"), "1. |");
    assert_eq!(press("Paragraph\n\n  1. |"), "Paragraph\n\n1. |");
    assert_eq!(press("> - a\n> - |\n> - b"), "> - a\n>\n> |\n>\n> - b");
    assert_eq!(press("> - |\n> - b"), "> |\n>\n> - b");
}

#[test]
fn continuation_and_child_indent_follow_commonmark_content_column() {
    assert_eq!(hard_break("-\tfoo").text, "  \n    ");
    assert_eq!(tab("-\ta\n- b", false).as_deref(), Some("-\ta\n    - b"));
    assert_eq!(hard_break("-     foo").text, "  \n  ");
    // Tab-stop starts from column 0 including quote prefix.
    assert_eq!(hard_break("> -\ta").text, "  \n>   ");
    // ">  -\ta": quote_cols=2, indent=1, marker="-" at 3->4, "\t"->col 8 (m_width=5), child indent = 6 spaces.
    assert_eq!(
        tab(">  -\ta\n>  - b", false).as_deref(),
        Some(">  -\ta\n>       - b")
    );
    // Quoted fence blocks tabbing across it.
    assert_eq!(
        tab("- a\n> ```\n> code\n- b", false).as_deref(),
        Some("- a\n> ```\n> code\n- b")
    );
    // Indented quotes still match active_above_items.
    assert_eq!(
        tab("    > - a\n    > - b", false).as_deref(),
        Some("    > - a\n    >   - b")
    );
    // outdent_continuation_lines preserves 4-col width on empty "-   ".
    assert_eq!(
        outdent_continuation_lines("  - ", "-   ", "", ["  - sibling"].into_iter()),
        0
    );
    // Quoted mid-list split after outside paragraph emits no spurious leading '>'.
    assert_eq!(
        press("Outside paragraph\n> - |\n> - b"),
        "Outside paragraph\n> |\n>\n> - b"
    );
}

#[test]
fn list_indent_uses_the_nearest_owner_and_excludes_extra_spaces() {
    for (above, prefix, expected) in [
        ("- [x] 工具\n", "   ", Some(2)),
        ("> 9. 准备\n>    - 工具\n>", ">       ", Some(7)),
        ("> > 10. 准备\n> >", "> >     ", Some(8)),
        ("10. 工具\n", "\t ", Some(1)),
        ("- 工具\n", " ", None),
        ("> - 工具\n>", "  ", None),
        ("- 工具\n\n  ```rs\n  - 假项", "  ", None),
        ("- 工具\n", "      ", None),
        ("普通段落\n", "  ", None),
    ] {
        assert_eq!(
            item_continuation_bytes(prefix, above.split('\n').rev()),
            expected,
            "{above:?} {prefix:?}"
        );
    }
    let far = std::iter::repeat_n("  续行", LOOKBACK).chain(["- 远处"]);
    assert_eq!(item_continuation_bytes("  ", far), None);
}

#[test]
fn generated_markers_stay_valid_at_the_nine_digit_limit() {
    assert_eq!(press("999999998. 九|"), "999999998. 九\n999999999. |");
    assert_eq!(press("999999999. 九|"), "999999999. 九\n999999999. |");
    assert_eq!(
        press("> 999999999) [x] 好|"),
        "> 999999999) [x] 好\n> 999999999) [ ] |"
    );
    assert_eq!(
        tab("999999999. 父\n           1. 子", true).as_deref(),
        Some("999999999. 父\n999999999. 子")
    );
    assert_eq!(
        tab("1. 父\n   999999999. 子\n2. 新", false).as_deref(),
        Some("1. 父\n   999999999. 子\n   999999999. 新")
    );
    assert!(parse("1000000000. 手写").marker.is_none());
    assert_eq!(press("1000000000. 手写|"), "1000000000. 手写\n\n|");
}

#[test]
fn shift_with_four_spaces_respects_commonmark_bounds_and_sibling_alignment() {
    let shift4 = |text: &str, outdent: bool| {
        let mut lines: Vec<&str> = text.split('\n').collect();
        let last = lines.pop()?;
        let (range, repl) = shift_with(last, lines.iter().copied().rev(), outdent, 4)?;
        let mut out = last.to_owned();
        out.replace_range(range, &repl);
        lines.push(&out);
        Some(lines.join("\n"))
    };
    // Bullet, task, and ordered lists nest at 4 spaces per level (0 -> 4 -> 8).
    assert_eq!(
        shift4("- 父\n- 子", false).as_deref(),
        Some("- 父\n    - 子")
    );
    assert_eq!(
        shift4("- 父\n    - 子\n    - 孙", false).as_deref(),
        Some("- 父\n    - 子\n        - 孙")
    );
    assert_eq!(
        shift4("- [ ] 父\n- [ ] 子", false).as_deref(),
        Some("- [ ] 父\n    - [ ] 子")
    );
    assert_eq!(
        shift4("1. 父\n2. 子", false).as_deref(),
        Some("1. 父\n    1. 子")
    );
    assert_eq!(
        shift4("10. 父\n11. 子", false).as_deref(),
        Some("10. 父\n    1. 子")
    );
    // 100. has marker width 5, so 4 would fail to nest — keep 5 spaces.
    assert_eq!(
        shift4("100. 父\n101. 子", false).as_deref(),
        Some("100. 父\n     1. 子")
    );
    // Existing valid 2-space direct child aligns the new sibling instead of nesting deeper.
    assert_eq!(
        shift4("- 父\n  - 子1\n- 子2", false).as_deref(),
        Some("- 父\n  - 子1\n  - 子2")
    );
    // Outdenting from 4 spaces returns cleanly to parent level.
    assert_eq!(
        shift4("- 父\n    - 子", true).as_deref(),
        Some("- 父\n- 子")
    );
}

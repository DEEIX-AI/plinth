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
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));

    // 光标停在 "## " 之后（byte 3），向右单步依次跨越普通文字、`**`、`$` 公式原子项。
    let mut sel = Selection::point(3);
    let mut visited = Vec::new();
    for _ in 0..16 {
        let Some(next) = plan_horizontal_move(&bridge, None, sel, true, false, 0, opts) else {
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
        if let Some(prev) = plan_horizontal_move(&bridge, None, sel, false, false, 0, opts) {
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

#[test]
fn horizontal_navigation_and_edits_handle_scripts_comments_links_footnotes_and_quotes() {
    let opts = ParseOptions::default();

    // 1. 注释 `%%隐藏注释%%`：向右单步越过整段注释，退格跨过注释删 `'前'` 且保留注释本体。
    let comment_doc = "前%%隐藏注释%%后";
    let rope = Rope::from_str(comment_doc);
    let parsed = parse_with_options(comment_doc, opts);
    let bridge = SourceBridge::new(&rope, &parsed, 1, Some(1));
    let after_front = "前".chars().count();
    let before_back = "前%%隐藏注释%%".chars().count();
    let moved_r = plan_horizontal_move(
        &bridge,
        None,
        Selection::point(after_front),
        true,
        false,
        0,
        opts,
    )
    .expect("step over comment right");
    assert_eq!(moved_r.head, rope.len_chars());
    let moved_l = plan_horizontal_move(
        &bridge,
        None,
        Selection::point(before_back),
        false,
        false,
        0,
        opts,
    )
    .expect("step over comment left");
    assert_eq!(moved_l.head, 0);

    let leaf = leaf_for(&rope, rope.char_to_byte(before_back), opts);
    let mut edited = rope.clone();
    let bs = plan_backspace(
        &edited,
        None,
        Some(&leaf),
        Selection::point(before_back),
        0,
        opts,
    )
    .expect("backspace across comment");
    apply_plan(&mut edited, bs);
    assert_eq!(edited.to_string(), "%%隐藏注释%%后");

    // 2. 上下标 `x^2^` 与 `H~2~O`：隐藏定界符不卡住水平光标。
    let scripts = "x^2^ H~2~O";
    let s_rope = Rope::from_str(scripts);
    let s_parsed = parse_with_options(scripts, opts);
    let s_bridge = SourceBridge::new(&s_rope, &s_parsed, 1, Some(1));
    let mut cur = Selection::point(0);
    let mut seen = Vec::new();
    for _ in 0..16 {
        let Some(next) = plan_horizontal_move(&s_bridge, None, cur, true, false, 0, opts) else {
            break;
        };
        cur = next;
        seen.push(cur.head);
    }
    assert_eq!(
        seen,
        vec![1, 3, 5, 6, 8, 10],
        "should step cleanly over each visible grapheme (x, 2, ' ', H, 2, O) without stalling on ^ or ~"
    );

    // 3. WikiLinks 与尖括号链接：整块退格/前删不留下残缺 `[[]]` / `<>`。
    for doc in ["[[笔记]]", "[[目录/笔记|别名]]", "<https://example.com>"] {
        let mut r = Rope::from_str(doc);
        let end_char = r.len_chars();
        let l = leaf_for(&r, r.len_bytes(), opts);
        let bs = plan_backspace(&r, None, Some(&l), Selection::point(end_char), 0, opts)
            .unwrap_or_else(|| panic!("expected backspace plan for {doc:?}"));
        apply_plan(&mut r, bs);
        assert_eq!(r.to_string(), "", "backspace {doc:?}");

        let mut r2 = Rope::from_str(doc);
        let l2 = leaf_for(&r2, 0, opts);
        let del = plan_delete(&r2, None, Some(&l2), Selection::point(0), opts)
            .unwrap_or_else(|| panic!("expected delete plan for {doc:?}"));
        apply_plan(&mut r2, del);
        assert_eq!(r2.to_string(), "", "delete {doc:?}");
    }

    // 4. 脚注引用 `[^note]`：带定义时产出 FootnoteAtomic；单叶子无定义时与 reveal_blocks_hidden 一致保持可见文本。
    let fn_resolved = "正文[^note]继续\n\n[^note]: 注释";
    let fn_analysis = analyze_leaf(fn_resolved, opts);
    assert!(
        fn_analysis.hidden.iter().any(|h| {
            h.kind == HiddenKind::FootnoteAtomic && &fn_resolved[h.range.clone()] == "[^note]"
        }),
        "expected FootnoteAtomic for resolved footnote: {fn_analysis:?}"
    );
    let fn_leaf = "正文[^note]继续";
    let fn_leaf_analysis = analyze_leaf(fn_leaf, opts);
    assert!(
        fn_leaf_analysis
            .hidden
            .iter()
            .all(|h| h.kind != HiddenKind::FootnoteAtomic),
        "unresolved footnote in single leaf must stay visible: {fn_leaf_analysis:?}"
    );
    let fn_revealed =
        plinth_markdown::reveal::reveal_blocks_hidden(fn_leaf, Some(0), None, false, opts);
    let [plinth_markdown::Block::Paragraph(fn_inline)] = fn_revealed.as_slice() else {
        panic!("expected single paragraph, got {fn_revealed:?}");
    };
    assert_eq!(fn_inline.text, fn_leaf);

    // 4b. 行内图片与 LaTeX 行内公式：水平移动按单个原子单步越过。
    for (doc, token) in [
        ("正文![图](a.png)继续", "![图](a.png)"),
        (r"正文\(x+y\)继续", r"\(x+y\)"),
    ] {
        let r = Rope::from_str(doc);
        let p = parse_with_options(doc, opts);
        let b = SourceBridge::new(&r, &p, 1, Some(1));
        let before = "正文".chars().count();
        let after = before + token.chars().count();
        let jumped = plan_horizontal_move(&b, None, Selection::point(before), true, false, 0, opts)
            .unwrap_or_else(|| panic!("expected atomic jump over {token:?}"));
        assert_eq!(jumped.head, after, "doc={doc:?}");
    }

    // 5. 多行引用续行 `第一行 **甲\n> 乙** 结束`：隐藏标记分析识别跨行粗体定界符。
    let quote_doc = "第一行 **甲\n> 乙** 结束";
    let analysis = analyze_leaf(quote_doc, opts);
    assert!(
        analysis
            .marks
            .iter()
            .any(|m| &quote_doc[m.open.clone()] == "**" && &quote_doc[m.close.clone()] == "**"),
        "expected bold mark across quote continuation: {analysis:?}"
    );
}

#[test]
fn hidden_spans_match_parse_and_reveal_hidden_visible_text_corpus() {
    let opts = ParseOptions::default();
    let samples = [
        "普通文字",
        "***粗斜*** 与 **foo *bar***",
        "**中文（括号）**后续与 ***三重（注）***后续",
        "上下标 x^2^ 和 H~2~O",
        "高亮 ==重点== 与注释 %%隐藏%% 混合",
        "链接 [甲](https://example.com) 与 [[笔记]] 与 [[目录/笔记|别名]] 与 <https://a.test>",
        "[带 ==高亮== 的链接](https://example.com/?a==1&b==2) 与 `==字面==`",
        "%% **被注释的粗体** %% 剩余",
    ];

    let strip_hidden = |text: &str| {
        let analysis = analyze_leaf(text, opts);
        let mut ranges: Vec<_> = analysis
            .hidden
            .iter()
            .filter(|h| {
                !matches!(
                    h.kind,
                    HiddenKind::MathAtomic | HiddenKind::ImageAtomic | HiddenKind::FootnoteAtomic
                )
            })
            .map(|h| h.range.clone())
            .collect();
        ranges.sort_unstable_by_key(|r| (r.start, r.end));
        let mut out = String::new();
        let mut cur = 0usize;
        for r in ranges {
            if r.start > cur {
                out.push_str(&text[cur..r.start]);
            }
            cur = cur.max(r.end);
        }
        if cur < text.len() {
            out.push_str(&text[cur..]);
        }
        out
    };

    for sample in samples {
        let parsed = parse_with_options(sample, opts);
        let [plinth_markdown::Block::Paragraph(parsed_inline)] = parsed.blocks.as_slice() else {
            panic!(
                "expected single paragraph for {sample:?}: {:?}",
                parsed.blocks
            );
        };
        let revealed =
            plinth_markdown::reveal::reveal_blocks_hidden(sample, Some(0), None, false, opts);
        let [plinth_markdown::Block::Paragraph(revealed_inline)] = revealed.as_slice() else {
            panic!("expected single revealed paragraph for {sample:?}: {revealed:?}");
        };
        let stripped = strip_hidden(sample);
        assert_eq!(
            stripped, parsed_inline.text,
            "strip_hidden != parse for {sample:?}"
        );
        assert_eq!(
            stripped, revealed_inline.text,
            "strip_hidden != reveal_blocks_hidden for {sample:?}"
        );
    }

    // 反斜杠转义与带对称填充空格的代码段：parse 与 reveal_blocks_hidden 保持完全一致。
    for sample in [
        r"转义 \*星号\* 与 \==等号\== 保留",
        "行内代码 `` `tick` `` 与 **粗体**",
    ] {
        let parsed = parse_with_options(sample, opts);
        let [plinth_markdown::Block::Paragraph(parsed_inline)] = parsed.blocks.as_slice() else {
            panic!("expected single paragraph for {sample:?}");
        };
        let revealed =
            plinth_markdown::reveal::reveal_blocks_hidden(sample, Some(0), None, false, opts);
        let [plinth_markdown::Block::Paragraph(revealed_inline)] = revealed.as_slice() else {
            panic!("expected single revealed paragraph for {sample:?}");
        };
        assert_eq!(parsed_inline.text, revealed_inline.text, "{sample:?}");
    }
    // 双反引号填充空格仅保留反引号在 HiddenSpan 中，便于原地编辑代码内空格。
    let padded_code = "行内代码 `` `tick` `` 与 **粗体**";
    assert_eq!(strip_hidden(padded_code), "行内代码  `tick`  与 粗体");
}

#[test]
fn stale_mid_char_leaf_bounds_do_not_panic_during_slicing_or_navigation() {
    let opts = ParseOptions::default();
    let doc = "中文👨‍👩‍👧‍👦**粗体**";
    let rope = Rope::from_str(doc);
    let parsed = parse_with_options(doc, opts);

    // 刻意构造落在多字节汉字/ZWJ emoji 内部、越界以及倒序的过期字节区间。
    let mid_cjk = 1usize; // inside "中" (0..3)
    let mid_emoji = "中文".len() + 2; // inside family emoji
    let tail_mid = doc.len() - 1; // inside trailing '*' or multi-byte char

    assert_eq!(
        crate::mapping::snap_byte_range(&rope, mid_cjk..mid_emoji),
        0.."中文".len()
    );
    assert_eq!(
        crate::mapping::snap_byte_range(&rope, mid_emoji..doc.len() + 32),
        "中文".len()..doc.len()
    );
    assert_eq!(
        crate::mapping::snap_byte_range(&rope, tail_mid..mid_cjk),
        0..0
    );

    let stale_leaf = crate::LiveLeaf {
        block: 0,
        range: mid_cjk..tail_mid,
        leaf: mid_cjk..mid_emoji,
        parsed_end: mid_emoji,
        revision: 0,
        fresh: false,
        may_have_math_fence: false,
        kind: plinth_markdown::LeafKind::Prose,
        parse_options: opts,
        blank: false,
        at: mid_cjk,
        preedit_end: None,
        edge: None,
        typing_rule: false,
    };

    // snap_in_leaf / plan_delete / plan_backspace / visible_position 均不应因非字符边界切片 panic。
    let snapped_fwd = caret::snap_in_leaf(&rope, mid_cjk..mid_emoji, 1, true, opts);
    assert!(snapped_fwd <= rope.len_chars());
    let snapped_back = caret::snap_in_leaf(&rope, mid_cjk..tail_mid, 2, false, opts);
    assert!(snapped_back <= rope.len_chars());

    let _ = plan_delete(&rope, None, Some(&stale_leaf), Selection::point(0), opts);
    let _ = plan_backspace(&rope, None, Some(&stale_leaf), Selection::point(1), 0, opts);

    let bridge = SourceBridge::new(&rope, &parsed, 2, Some(1));
    let vis = crate::visible_position(&bridge, None, 1, true, 0);
    assert!(vis <= rope.len_chars());
    let vis_back = crate::visible_position(&bridge, None, 2, false, 0);
    assert!(vis_back <= rope.len_chars());
    assert!(crate::mapping::fenced_lines(&rope, mid_cjk..mid_emoji).is_none());
}

#[test]
fn pending_marks_expire_on_document_revision_or_selection_changes() {
    for (doc, revision, selection) in [
        (2, 4, Selection::point(7)),
        (1, 5, Selection::point(7)),
        (1, 4, Selection::point(8)),
        (1, 4, Selection::new(8, 7)),
    ] {
        let mut state = SeamlessState::default();
        state.toggle_pending(1, 4, 7, "**");
        assert_eq!(state.toggle_pending(1, 4, 7, "~~"), &["**", "~~"]);
        state.prune(1, 4, Selection::point(7));
        assert_eq!(state.active_pending(1, 4, 7), &["**", "~~"]);
        state.prune(doc, revision, selection);
        assert!(state.active_pending(1, 4, 7).is_empty());
        assert_eq!(
            state.toggle_pending(doc, revision, selection.head, "*"),
            &["*"]
        );
    }
}

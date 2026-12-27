//! 针对 `plinth-markdown` 局部增量重解析与 Mermaid 解析器的属性不变量测试。

use plinth_markdown::{
    ParseOptions, mermaid, parse, parse_for_editing, parse_with_options, reparse_for_editing,
    reparse_local, reparse_local_bounded,
};
use proptest::prelude::*;
use proptest::test_runner::Config as ProptestConfig;

fn prop_config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(64);
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn block_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("# 标题 Heading"),
        Just("## 子标题 🚀"),
        Just("普通段落 with **bold** and *em* and `code`"),
        Just("中文混排![图](a.png)与[链接](https://example.com)"),
        Just("- 第一项\n- [ ] 待办项\n- [x] 已完成"),
        Just("> 引用内容 Quote\n> 第二行"),
        Just("```rust\nlet x = 1;\n```"),
        Just("| 列A | 列B |\n| --- | --- |\n| 1 | 二 |"),
        Just("$$x^2 + y^2 = z^2$$"),
        Just("---"),
        Just(""),
    ]
}

fn replacement_strategy() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just(""),
        Just("a"),
        Just("新"),
        Just("🚀"),
        Just("abc中文🎉"),
        Just("\n"),
        Just("\r"),
        Just("\r\n"),
        Just("\n\n"),
        Just("# "),
        Just("> "),
        Just("- "),
        Just("```"),
        Just("[^1]"),
        Just("]: https://x.test"),
        Just("| a |"),
    ]
}

fn line_of_byte(src: &str, byte: usize) -> usize {
    src.as_bytes()[..byte]
        .iter()
        .enumerate()
        .filter(|&(i, b)| *b == b'\n' || (*b == b'\r' && src.as_bytes().get(i + 1) != Some(&b'\n')))
        .count()
}

fn char_boundary_offsets(src: &str) -> Vec<usize> {
    let mut offsets: Vec<usize> = src.char_indices().map(|(i, _)| i).collect();
    offsets.push(src.len());
    offsets
}

proptest! {
    #![proptest_config(prop_config())]

    #[test]
    fn reparse_local_matches_full_parse(
        blocks in proptest::collection::vec(block_strategy(), 1..=8),
        crlf in any::<bool>(),
        start_pick in any::<usize>(),
        end_pick in any::<usize>(),
        rep in replacement_strategy(),
    ) {
        let nl = if crlf { "\r\n" } else { "\n" };
        let old_src = format!("{}{nl}", blocks.join("\n\n").replace('\n', nl));
        let old_doc = parse(&old_src);

        let offsets = char_boundary_offsets(&old_src);
        let a = start_pick % offsets.len();
        let b = end_pick % offsets.len();
        let (old_start, old_end) = (offsets[a.min(b)], offsets[a.max(b)]);

        let mut new_src = old_src;
        new_src.replace_range(old_start..old_end, rep);
        let new_edit = old_start..old_start + rep.len();

        if let Some(inc) = reparse_local(
            &old_doc,
            old_start..old_end,
            new_edit,
            new_src.len(),
            |byte| line_of_byte(&new_src, byte),
            |range| new_src[range].to_owned(),
        ) {
            let full = parse(&new_src);
            prop_assert_eq!(inc, full, "old={:?}..{:?}, rep={:?}", old_start, old_end, rep);
        }
    }

    // 每一步都在上一步实际获得的结构上继续。只比较一次按键的最终文字
    // 容易漏掉下一次才显现的旧范围、临时块或链接目标。
    #[test]
    fn repeated_edits_preserve_the_full_parse_or_leave_the_old_tree_untouched(
        pieces in prop::collection::vec(
            prop::sample::select(vec![
                "", " ", "甲", "👩‍🔬", "e\u{301}", "**粗**", "\n", "- ", "-", "- 点", "1. 项",
                "- a\n- b\n- c", "- [ ] 事", "  - 子项", "  # 标题", "> 引用", "> - [f]: /url",
                "[f]", "x@a.test", "---", "___", "```", "~~~", "```\t", "$$", "$$\n甲\n$$",
                "    code", "   ", "<table>", "<details>", "</li>", "<!-- 注 -->",
                "|a|b|\n|-|-|", "[^a]: 注", "[^a]", "[TOC]", "# 标题",
            ]), 1..=9),
        eol in prop::sample::select(vec!["\n", "\n\n", "\r\n"]),
        ops in prop::collection::vec((
            any::<u16>(), 0..=4usize, prop::sample::select(vec![
                "", "中", "😺", " ", "\t", "\n", "\n  ", "\r\n", "# ", "- ", "1. ", "> ",
                "`", "```", "~~~", "___", "---", "$$", "|", "[]", ":", "  ", "**", "\\", "  \n",
            ])), 2..=10),
        show_marker_spaces in any::<bool>(),
        strict_mode in any::<bool>(),
    ) {
        let options = ParseOptions { show_marker_spaces, strict_mode, ..Default::default() };
        let mut source = pieces.join(eol);
        let mut document = parse_with_options(&source,options);
        let mut editing = parse_for_editing(&source,options,0);
        for (index, count, insert) in ops {
            let boundaries = char_boundary_offsets(&source);
            let index = usize::from(index) % boundaries.len();
            let start = boundaries[index];
            let end = boundaries[(index+count).min(boundaries.len()-1)];
            let caret = start+insert.len();
            let old = source.clone();
            source.replace_range(start..end, insert);
            for (tree, live) in [(&mut document,false), (&mut editing,true)] {
                let expected = if live {
                    parse_for_editing(&source,options,caret)
                } else {
                    parse_with_options(&source,options)
                };
                let before = tree.clone();
                let line = |b| line_of_byte(&source,b);
                let slice = |range: std::ops::Range<usize>|source[range].to_owned();
                let done = if live {
                    reparse_for_editing(tree,start..end,start..caret,source.len(),line,slice,65536)
                } else {
                    reparse_local_bounded(tree,start..end,start..caret,source.len(),line,slice,65536)
                };
                prop_assert_eq!(&*tree, if done {&expected} else {&before},
                    "live={} accepted={} before={:?}, {}..{} -> {:?} after={:?}",
                    live,done,old,start,end,insert,source);
                if !done {
                    *tree = expected;
                }
            }
        }
    }

    // 组合标记、缩进、混合行尾在显露和隐藏路径都可能改变字节映射。
    // 用户逐字输入时的前缀也必须可显示，不以语法是否完整为前提。
    #[test]
    fn revealing_markup_preserves_utf8_source_positions(
        prefix in prop::sample::select(vec!["", "> ", ">  ", "  >", "> > ", "- ", "1. ", "   "]),
        parts in prop::collection::vec(prop::sample::select(vec![
            " ", "  ", "   ", "\t", "\n", "\r", "\r\n", "\n> ", "    > ", "#", "## ",
            "-", "- [ ] ", "=", "===", "---", "[", "]", "](/a)", "![图](x)", "\\",
            "~~", "`", "*", "**", "_", ">", "%%", "$", "<br>", "&amp;", "文", "👩‍💻", "e\u{301}",
        ]), 1..=16),
        suffix in prop::sample::select(vec!["", "字", "#", "\n-", "\r\n=", "\n    >---", "\n> ==="]),
        point in 0usize..256,
        preserve_line_breaks in any::<bool>(),
        composing in any::<bool>(),
    ) {
        let text = format!("{prefix}{}{suffix}", parts.concat());
        let stops = char_boundary_offsets(&text);
        let caret = stops[point % stops.len()];
        let opts = ParseOptions { show_marker_spaces: true, preserve_line_breaks, ..Default::default() };
        let quote = text.trim_start_matches([' ', '\t']).starts_with('>');
        for reveal in [
            plinth_markdown::reveal::reveal_blocks_with_options,
            plinth_markdown::reveal::reveal_blocks_hidden,
        ] {
            for block in reveal(&text, Some(caret), composing.then_some("拼"), quote, opts) {
                if let plinth_markdown::Block::Heading(_, line) | plinth_markdown::Block::Paragraph(line) = block {
                    for at in char_boundary_offsets(&line.text) {
                        if let Some(src) = line.char_source_of(at) {
                            prop_assert!(text.is_char_boundary(src), "{:?} @ {} -> {} in {:?}", line.text, at, src, text);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn parse_and_mermaid_never_panic_and_keep_valid_utf8_ranges(
        header in prop_oneof![
            Just(""),
            Just("flowchart TD\n"),
            Just("graph LR\n"),
            Just("sequenceDiagram\n"),
            Just("pie\n"),
            Just("erDiagram\n"),
            Just("gantt\n"),
            Just("classDiagram\n"),
            Just("stateDiagram-v2\n"),
            Just("mindmap\n"),
            Just("C4Context\n"),
        ],
        pieces in proptest::collection::vec(
            prop_oneof![
                Just("A-->B\n".to_owned()),
                Just("A[\"标签 (1)\"]\n".to_owned()),
                Just("\"甲\" : 42\n".to_owned()),
                Just("\"乙\" : NaN\n".to_owned()),
                Just("\"丙\" : Infinity\n".to_owned()),
                Just("alice->>bob: 你好🚀\r\n".to_owned()),
                Just("```mermaid\n".to_owned()),
                Just("# 标题\n\n段落 `x` **y**\n".to_owned()),
                Just("![图](a.png) [链](b)\n".to_owned()),
                Just("\0".to_owned()),
                Just("[{()}]<>|:\"'`".to_owned()),
                "\\PC{0,16}",
            ],
            0..=16,
        ),
    ) {
        let mut src = String::from(header);
        for p in pieces {
            src.push_str(&p);
        }

        let doc = parse(&src);
        for range in &doc.ranges {
            prop_assert!(
                range.start <= range.end && range.end <= src.len(),
                "block range out of bounds: {range:?}, len={}",
                src.len()
            );
            prop_assert!(
                src.is_char_boundary(range.start) && src.is_char_boundary(range.end),
                "block range splits UTF-8 char: {range:?}"
            );
        }
        for leaf in &doc.leaves {
            let r = &leaf.range;
            prop_assert!(
                r.start <= r.end && r.end <= src.len(),
                "leaf range out of bounds: {r:?}, len={}",
                src.len()
            );
            prop_assert!(
                src.is_char_boundary(r.start) && src.is_char_boundary(r.end),
                "leaf range splits UTF-8 char: {r:?}"
            );
        }

        let _ = mermaid::parse(&src);
        let _ = mermaid::parse_detailed(&src);
    }
}

#[test]
fn blank_lines_end_active_math_even_between_different_line_endings() {
    for gap in ["\n\n", "\r\n\r\n", "\r\r\n", "\r\n\r", "\r\r"] {
        let src = format!("$${gap}# 标题\n- 事项");
        let doc = parse(&src);
        let anchor = src.find('#').unwrap();
        let head = doc.ranges.iter().position(|r| r.start == anchor).unwrap();
        assert!(
            matches!(doc.blocks[head], plinth_markdown::Block::Heading(1, _)),
            "{src:?}"
        );
        assert_eq!(doc.lines[head], 2, "{src:?}");
        let mut next = src.clone();
        next.insert(anchor + 2, '新');
        if let Some(local) = reparse_local(
            &doc,
            anchor + 2..anchor + 2,
            anchor + 2..anchor + 5,
            next.len(),
            |pos| line_of_byte(&next, pos),
            |r| next[r].to_owned(),
        ) {
            assert_eq!(local, parse(&next));
        }
    }
}

#[test]
fn removing_a_lone_carriage_return_preserves_all_preceding_blank_rows() {
    let before = "```\r\n```\r\n\n\r\n\r后文";
    let at = before.find("\r后文").unwrap();
    let old = parse(before);
    assert_eq!(old.lines, [0, 5]);
    assert_eq!(
        &old.blank_rows.offsets()[old.blank_rows.before(1)],
        &[10, 11, 13, 14]
    );
    let mut after = before.to_owned();
    after.remove(at);
    let expected = parse(&after);
    assert_eq!(expected.lines, [0, 4]);
    assert_eq!(
        &expected.blank_rows.offsets()[expected.blank_rows.before(1)],
        &[10, 11, 13]
    );
    if let Some(local) = reparse_local(
        &old,
        at..at + 1,
        at..at,
        after.len(),
        |pos| line_of_byte(&after, pos),
        |r| after[r].to_owned(),
    ) {
        assert_eq!(local, expected);
    }
}

#[test]
fn reparse_local_falls_back_cleanly_on_bare_cr_before_crlf() {
    let blocks = [
        "```rust\nlet x = 1;\n```",
        "",
        "普通段落 with **bold** and *em* and `code`",
    ];
    let old_src = format!("{}\r\n", blocks.join("\r\n\r\n").replace('\n', "\r\n"));
    let old_doc = parse(&old_src);
    let rep = "| a |";
    let mut new_src = old_src;
    new_src.replace_range(33..33, rep);
    if let Some(inc) = reparse_local(
        &old_doc,
        33..33,
        33..33 + rep.len(),
        new_src.len(),
        |byte| line_of_byte(&new_src, byte),
        |range| new_src[range].to_owned(),
    ) {
        assert_eq!(inc, parse(&new_src));
    }
}

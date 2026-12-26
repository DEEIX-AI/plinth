//! 针对 `plinth-markdown` 局部增量重解析与 Mermaid 解析器的属性不变量测试。

use plinth_markdown::{mermaid, parse, reparse_local};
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
    src[..byte].bytes().filter(|&b| b == b'\n').count()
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

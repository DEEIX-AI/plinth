//! `syntax` 统一行内语法扫描器的单元测试：嵌套/同字符定界符组、CJK 强调、链接全形态、
//! 字面量/网址保护、续行引用映射与表格单元格扫描。

use super::*;

#[test]
fn contiguous_and_nested_emphasis_delimiters_never_overlap() {
    for (text, expected_italic, expected_bold, expected_italic_full, expected_bold_full) in [
        ("***abc***", (0..1, 8..9), (1..3, 6..8), 0..9, 0..9),
        ("___abc___", (0..1, 8..9), (1..3, 6..8), 0..9, 0..9),
        (
            "**foo *bar***",
            (6..7, 10..11),
            (0..2, 11..13),
            6..11,
            0..13,
        ),
        ("***foo* bar**", (2..3, 6..7), (0..2, 11..13), 2..7, 0..13),
    ] {
        let syn = inspect_inline_syntax(text, ParseOptions::default());
        let italic = syn
            .marks
            .iter()
            .find(|m| m.kind == MarkDelimiterKind::Italic)
            .unwrap_or_else(|| panic!("missing italic in {text:?}: {syn:?}"));
        let bold = syn
            .marks
            .iter()
            .find(|m| m.kind == MarkDelimiterKind::Bold)
            .unwrap_or_else(|| panic!("missing bold in {text:?}: {syn:?}"));
        assert_eq!(
            (italic.open.clone(), italic.close.clone()),
            expected_italic,
            "{text}"
        );
        assert_eq!(
            (bold.open.clone(), bold.close.clone()),
            expected_bold,
            "{text}"
        );
        assert_eq!(italic.full, expected_italic_full, "{text}");
        assert_eq!(bold.full, expected_bold_full, "{text}");
    }
}

#[test]
fn delimiter_groups_do_not_leak_between_separate_or_mixed_marks() {
    let text = "***中文*** **a** *b* ___c___ **_d_** ".repeat(64);
    let syntax = inspect_inline_syntax(&text, ParseOptions::default());
    assert_eq!(syntax.marks.len(), 64 * 8);
    for group in syntax.marks.as_chunks::<8>().0 {
        let full = group
            .iter()
            .map(|m| &text[m.full.clone()])
            .collect::<Vec<_>>();
        assert_eq!(
            full,
            [
                "***中文***",
                "***中文***",
                "**a**",
                "*b*",
                "___c___",
                "___c___",
                "**_d_**",
                "_d_"
            ]
        );
        assert_eq!(group[0].full, group[1].full);
        assert_eq!(group[4].full, group[5].full);
        assert!(
            group
                .iter()
                .all(|m| m.full.start <= m.open.start && m.full.end >= m.close.end)
        );
    }
}

#[test]
fn cjk_emphasis_and_scripts_are_scanned_consistently() {
    let text = "**中文（括号）**后续 ***三重（注）***后续 x^2^ H~2~O";
    let syn = inspect_inline_syntax(text, ParseOptions::default());
    let pairs: Vec<_> = syn
        .marks
        .iter()
        .map(|m| {
            (
                m.kind,
                &text[m.open.clone()],
                &text[m.visible.clone()],
                &text[m.close.clone()],
            )
        })
        .collect();
    assert!(
        pairs.contains(&(MarkDelimiterKind::Bold, "**", "中文（括号）", "**")),
        "{pairs:?}"
    );
    assert!(
        pairs.contains(&(MarkDelimiterKind::Italic, "*", "**三重（注）**", "*")),
        "{pairs:?}"
    );
    assert!(
        pairs.contains(&(MarkDelimiterKind::Bold, "**", "三重（注）", "**")),
        "{pairs:?}"
    );
    assert!(
        pairs.contains(&(MarkDelimiterKind::Superscript, "^", "2", "^")),
        "{pairs:?}"
    );
    assert!(
        pairs.contains(&(MarkDelimiterKind::Subscript, "~", "2", "~")),
        "{pairs:?}"
    );
}

#[test]
fn link_forms_split_prefix_text_and_suffix_without_enabling_edit_on_non_inline() {
    let text = "[甲](https://a.test) [[笔记]] [[目录/笔记|别名]] <https://b.test> [引用][ref]\n\n[ref]: https://c.test";
    let syn = inspect_inline_syntax(text, ParseOptions::default());
    let summary: Vec<_> = syn
        .links
        .iter()
        .map(|l| {
            (
                &text[l.prefix.clone()],
                &text[l.text.clone()],
                &text[l.suffix.clone()],
                l.editable,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("[", "甲", "](https://a.test)", true),
            ("[[", "笔记", "]]", false),
            ("[[目录/笔记|", "别名", "]]", false),
            ("<", "https://b.test", ">", false),
            ("[", "引用", "][ref]", false),
        ]
    );
}

#[test]
fn urls_code_and_comments_protect_delimiters_from_spurious_matches() {
    let text = concat!(
        "[link ==mark==](https://example.com/?a==1&b==2) ",
        "and ==real== ",
        "<https://example.com/?a==1&b==2> ",
        "https://example.com/?a==1&b==2 ",
        "`==keep==` ",
        "%% **中文（括号）**后续 %%"
    );
    let syn = inspect_inline_syntax(text, ParseOptions::default());
    let highlights: Vec<_> = syn
        .marks
        .iter()
        .filter(|m| m.kind == MarkDelimiterKind::Highlight)
        .map(|m| &text[m.visible.clone()])
        .collect();
    assert_eq!(highlights, vec!["mark", "real"]);

    let bolds: Vec<_> = syn
        .marks
        .iter()
        .filter(|m| m.kind == MarkDelimiterKind::Bold)
        .collect();
    assert!(
        bolds.is_empty(),
        "comment should suppress CJK bold: {bolds:?}"
    );

    assert_eq!(syn.comments.len(), 1);
    assert_eq!(&text[syn.comments[0].clone()], "%% **中文（括号）**后续 %%");

    let off = inspect_inline_syntax(
        text,
        ParseOptions {
            comments: false,
            highlight: false,
            ..ParseOptions::default()
        },
    );
    assert!(off.comments.is_empty());
    assert!(
        off.marks
            .iter()
            .all(|m| m.kind != MarkDelimiterKind::Highlight)
    );
}

#[test]
fn quote_continuation_and_table_cell_scans_preserve_exact_source_offsets() {
    let quoted = "前 **甲\n> 乙** 后";
    let syn = inspect_inline_syntax(quoted, ParseOptions::default());
    assert_eq!(syn.marks.len(), 1);
    let bold = &syn.marks[0];
    assert_eq!(bold.kind, MarkDelimiterKind::Bold);
    assert_eq!(&quoted[bold.open.clone()], "**");
    assert_eq!(&quoted[bold.visible.clone()], "甲\n> 乙");
    assert_eq!(&quoted[bold.close.clone()], "**");

    let cell_h = "# 标题字面 **粗体**";
    let cell_syn = inspect_cell_inline_syntax(cell_h, ParseOptions::default());
    assert_eq!(cell_syn.marks.len(), 1);
    assert_eq!(&cell_h[cell_syn.marks[0].visible.clone()], "粗体");

    let cell_l = "- 列表 ==高亮==";
    let cell_l_syn = inspect_cell_inline_syntax(cell_l, ParseOptions::default());
    assert_eq!(cell_l_syn.marks.len(), 1);
    assert_eq!(&cell_l[cell_l_syn.marks[0].visible.clone()], "高亮");
}

#[test]
fn footnotes_follow_resolved_definitions_and_inline_html_tags_are_collected() {
    let opts = ParseOptions::default();

    let resolved = "正文[^note]继续\n\n[^note]: 注释";
    let syn_resolved = inspect_inline_syntax(resolved, opts);
    let fn_spans: Vec<_> = syn_resolved
        .footnotes
        .iter()
        .map(|r| &resolved[r.clone()])
        .collect();
    assert_eq!(fn_spans, vec!["[^note]"]);

    let unresolved = "正文[^note]继续";
    let syn_unresolved = inspect_inline_syntax(unresolved, opts);
    assert!(
        syn_unresolved.footnotes.is_empty(),
        "unresolved footnote in single leaf must stay literal to match reveal_blocks_hidden: {syn_unresolved:?}"
    );

    let html_line = "按 <kbd>Cmd</kbd> 继续";
    let syn_html = inspect_inline_syntax(html_line, opts);
    let tags: Vec<_> = syn_html
        .html_tags
        .iter()
        .map(|r| &html_line[r.clone()])
        .collect();
    assert_eq!(tags, vec!["<kbd>", "</kbd>"]);
}

#[test]
fn paragraph_reference_queries_use_resolved_labels_and_source_offsets() {
    for eol in ["\n", "\r\n"] {
        let text = format!("[第一行{eol}> **中文**][A b] 后");
        let doc = crate::parse(&format!("> {text}{eol}{eol}[a  B]: /url"));
        let at = text.find("][").unwrap();
        let leaf = &doc.leaves[0];
        let link = doc.reference_at(leaf, &text, at).expect("引用中的跨行链接");
        let opening = doc
            .reference_at(leaf, &text, link.text.start)
            .expect("左括号内侧");
        assert_eq!(opening.full, link.full);
        assert_eq!(opening.prefix, 0..1);
        assert_eq!(&text[link.text], format!("第一行{eol}> **中文**"));
        assert_eq!(&text[link.suffix], "][A b]");
        assert!(!link.editable);
        assert!(doc.reference_at(leaf, &text, at + 1).is_none());
        for literal in [
            "[甲][无]",
            "\\[甲][A b]",
            "`[甲][A b]`",
            "[甲][A b",
            "![图][A b]",
        ] {
            let at = literal.find("][").unwrap();
            assert!(doc.reference_at(leaf, literal, at).is_none(), "{literal}");
            let opening = literal.find('[').unwrap() + 1;
            assert!(
                doc.reference_at(leaf, literal, opening).is_none(),
                "{literal}"
            );
        }
    }
}

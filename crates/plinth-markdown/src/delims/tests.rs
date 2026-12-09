//! `delims`、`math_source` 保护、LaTeX 公式定界符与表格内公式的单元测试。

use super::super::cells::cells;
use super::super::incremental::reparse_local;
use super::super::reveal::{reveal_blocks, reveal_table_cell};
use super::super::{Block, Style, options, parse};
use super::*;

/// 提取各顶层块的公式原文；非公式块为 `None`。
fn maths(text: &str) -> Vec<Option<String>> {
    let doc = parse(text);
    doc.blocks
        .iter()
        .map(|b| match b {
            Block::Math(latex, _) => Some(latex.clone()),
            _ => None,
        })
        .collect()
}

/// 提取第一个段落里标为行内公式的文本列表。
fn inline_maths(text: &str) -> Vec<String> {
    let doc = parse(text);
    let Some(Block::Paragraph(inline)) = doc.blocks.first() else {
        panic!("expected paragraph: {:?}", doc.blocks);
    };
    inline
        .runs()
        .filter(|(_, style)| style.has(Style::MATH))
        .map(|(range, _)| inline.text[range].to_owned())
        .collect()
}

#[test]
fn delimiters_become_dollars_of_the_same_length() {
    let text = "a \\(x^2\\) b\n\n\\[\ny\n\\]\n";
    let masked = mask(text, options());
    assert_eq!(masked, "a $$x^2$$ b\n\n$$\ny\n$$\n");
    assert_eq!(masked.len(), text.len());
    let env = "\\begin{align*}\na &= b\n\\end{align*}\n";
    assert_eq!(
        mask(env, options()),
        "$$xxxxxxxxxxxx\na &= b\nxxxxxxxxxx$$\n"
    );
    assert!(matches!(
        mask("plain $x$ text", options()),
        Cow::Borrowed(_)
    ));
}

#[test]
fn bracket_and_paren_delimiters_are_math() {
    assert_eq!(
        maths("\\[\na^2 + b^2 = c^2\n\\]\n"),
        [Some("a^2 + b^2 = c^2".to_owned())]
    );
    assert_eq!(
        maths("\\[ A\\mathbf{x} \\]"),
        [Some("A\\mathbf{x}".to_owned())]
    );
    assert_eq!(
        inline_maths("设 \\(x_1\\) 与 \\( y \\) 为实数"),
        ["x_1", " y "]
    );
    assert_eq!(inline_maths("a \\(x +\ny\\) b"), ["x +\ny"]);
    assert_eq!(
        maths("前文 \\[x\\] 后文"),
        [None, Some("x".to_owned()), None]
    );
    let doc = parse("前文\n\\[x\\]\n后文");
    assert!(
        matches!(doc.blocks.last(), Some(Block::Paragraph(p)) if p.text == "后文"),
        "{:?}",
        doc.blocks
    );
    // Currency digit filter must not swallow `\(x\)2`.
    assert_eq!(inline_maths("a \\(x\\)2 b"), ["x"]);
}

#[test]
fn environments_keep_their_begin_and_end() {
    for env in [
        "equation", "align", "align*", "alignat", "gather", "multline", "flalign", "eqnarray",
    ] {
        let text = format!("\\begin{{{env}}}\na &= b\n\\end{{{env}}}\n");
        assert_eq!(maths(&text), [Some(text.trim_end().to_owned())]);
    }
    assert_eq!(maths("\\begin{itemize}\nx\n\\end{itemize}"), [None]);
    assert_eq!(maths("\\begin{pmatrix}\nx\n\\end{pmatrix}"), [None]);
}

#[test]
fn code_escapes_links_currency_and_blank_lines_stay_text() {
    assert_eq!(mask("`\\(x\\)`", options()), "`\\(x\\)`");
    assert_eq!(
        mask("```\n\\[x\\]\n```\n", options()),
        "```\n\\[x\\]\n```\n"
    );
    let link = "[维基](https://en.wikipedia.org/wiki/Set_\\(mathematics\\))";
    assert_eq!(mask(link, options()), link);
    assert_eq!(mask("\\\\(x\\\\)", options()), "\\\\(x\\\\)");
    assert_eq!(mask("\\[\nx\n\n\\]", options()), "\\[\nx\n\n\\]");
    assert_eq!(mask("\\(  \\)", options()), "\\(  \\)");
    assert_eq!(mask("\\[1] 参考文献", options()), "\\[1] 参考文献");
    assert_eq!(mask("$\\(x\\)$", options()), "$\\(x\\)$");
    // Currency `$5` before and `$10` after must not suppress `\(x\)`.
    assert_eq!(inline_maths("costs $5 and \\(x^2\\) or $10"), ["x^2"]);
    // YAML frontmatter stays literal.
    let fm = "---\ntitle: \"\\\\(x\\\\)\"\n---\n\n\\(y\\)\n";
    let doc = parse(fm);
    assert!(doc.properties.is_some());
    assert!(matches!(doc.blocks.last(), Some(Block::Paragraph(p)) if p.text == "y"));
}

#[test]
fn unclosed_openers_only_search_their_paragraph() {
    let line = "\\[1] 参考文献\n\n";
    let text = line.repeat(20_000);
    let started = std::time::Instant::now();
    assert!(matches!(mask(&text, options()), Cow::Borrowed(_)));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(mask("\\(x\n\ny\\)", options()), "\\(x\n\ny\\)");
    assert_eq!(mask("\\begin{equation", options()), "\\begin{equation");
}

#[test]
fn lines_inside_display_math_stay_math() {
    let text =
        "before\n$$\na\n=\nb\n- c\n+ d\n* e\n_ f\n# g\n> h\n< i\n` j\n~ k\n1. l\n$$\nafter\n";
    assert_eq!(
        maths(text),
        [
            None,
            Some("a\n=\nb\n- c\n+ d\n* e\n_ f\n# g\n> h\n< i\n` j\n~ k\n1. l".into()),
            None
        ]
    );
    let aligned = "\\begin{align}\na\n= b\n- c\n\\end{align}\n";
    assert_eq!(
        maths(aligned),
        [Some("\\begin{align}\na\n= b\n- c\n\\end{align}".into())]
    );

    // Literal control characters outside display math are untouched.
    let doc = parse("a\u{2}b\n\n$$\nx\n=\n$$\n");
    assert!(matches!(&doc.blocks[0], Block::Paragraph(inline) if inline.text == "a\u{2}b"));

    let doc = parse("Title\n=\n\n```\n$$\n=\n```\n");
    assert!(
        matches!(doc.blocks[0], Block::Heading(1, _)),
        "{:?}",
        doc.blocks
    );
    assert!(matches!(&doc.blocks[1], Block::Code { text, .. } if text == "$$\n="));
}

#[test]
fn table_math_supports_dollar_double_dollar_and_latex_delimiters() {
    let body = r"| $|x|$ | $$|y|$$ | \(|z|\) | \[|w|\] |";
    let source = format!("| A | B | C | D |\n| --- | --- | --- | --- |\n{body}\n");
    let doc = parse(&source);
    let [Block::Table(_, rows, _)] = doc.blocks.as_slice() else {
        panic!("expected table: {:?}", doc.blocks);
    };
    assert_eq!(rows[1].len(), 4);
    assert_eq!(rows[1][0].text, "|x|");
    assert_eq!(rows[1][1].text, "|y|");
    assert_eq!(rows[1][2].text, "|z|");
    assert_eq!(rows[1][3].text, "|w|");
    for cell in &rows[1] {
        assert!(cell.runs.iter().any(|r| r.style.has(Style::MATH)));
    }
    let parsed_cells = cells(body);
    assert_eq!(parsed_cells.len(), 4);
    assert_eq!(&body[parsed_cells[0].content.clone()], "$|x|$");
    assert_eq!(&body[parsed_cells[1].content.clone()], "$$|y|$$");
    assert_eq!(&body[parsed_cells[2].content.clone()], r"\(|z|\)");
    assert_eq!(&body[parsed_cells[3].content.clone()], r"\[|w|\]");

    // Reveal preserves hidden vs exposed delimiters accurately for both paragraph and cell.
    let p_revealed = reveal_blocks(r"a \(x\) b", Some(4), None, false);
    let [Block::Paragraph(p_inline)] = p_revealed.as_slice() else {
        panic!("expected paragraph reveal");
    };
    assert_eq!(p_inline.text, r"a \(x\) b");

    let p_hidden = reveal_blocks(r"a \(x\) b", Some(0), None, false);
    let [Block::Paragraph(h_inline)] = p_hidden.as_slice() else {
        panic!("expected paragraph hidden");
    };
    assert_eq!(h_inline.text, "a x b");

    let cell_revealed = reveal_table_cell(r"\(|z|\)", 2, None);
    assert_eq!(cell_revealed.text, r"\(|z|\)");
}

#[test]
fn incremental_reparse_matches_full_parse_with_latex_delimiters() {
    let before = "# Heading\n\nParagraph before.\n\n\\begin{equation}\nE = mc^2\n\\end{equation}\n\nAfter.\n";
    let mut after = before.to_owned();
    let at = after.find("before").unwrap();
    after.replace_range(at..at + "before".len(), "updated");
    let old_doc = parse(before);
    let reparsed = reparse_local(
        &old_doc,
        at..at + "before".len(),
        at..at + "updated".len(),
        after.len(),
        |b| after[..b].bytes().filter(|&c| c == b'\n').count(),
        |r| after[r].to_owned(),
    )
    .expect("local paragraph edit before latex block should reparse incrementally");
    assert_eq!(reparsed, parse(&after));

    // Editing inside a LaTeX equation block safely falls back to full parse.
    let mut math_edited = before.to_owned();
    let eq_at = math_edited.find("mc^2").unwrap();
    math_edited.replace_range(eq_at..eq_at + 4, "hv");
    assert!(
        reparse_local(
            &old_doc,
            eq_at..eq_at + 4,
            eq_at..eq_at + 2,
            math_edited.len(),
            |b| math_edited[..b].bytes().filter(|&c| c == b'\n').count(),
            |r| math_edited[r].to_owned(),
        )
        .is_none()
    );
}

#[test]
fn code_fence_with_info_string_inside_fence_does_not_leak_math_protection() {
    let source = "```\n```rust\n$$\n```\n\nTitle\n=\n";
    let doc = parse(source);
    assert!(
        matches!(&doc.blocks[0], Block::Code { text, .. } if text == "```rust\n$$"),
        "{:?}",
        doc.blocks
    );
    assert!(
        matches!(&doc.blocks[1], Block::Heading(1, inline) if inline.text == "Title"),
        "{:?}",
        doc.blocks
    );
}

#[test]
fn blockquoted_display_math_protects_markdown_syntax_lines() {
    let source = "> $$\n> a\n> - c\n> = b\n> 1. d\n> $$\n";
    let doc = parse(source);
    let [Block::Quote(None, inner)] = doc.blocks.as_slice() else {
        panic!("expected single blockquote: {:?}", doc.blocks);
    };
    assert_eq!(
        inner.len(),
        1,
        "expected single math block inside quote: {inner:?}"
    );
    let Block::Math(latex, _) = &inner[0] else {
        panic!("expected math block inside quote: {inner:?}");
    };
    assert_eq!(latex, "a\n- c\n= b\n1. d");
}

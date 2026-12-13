//! `delims`、`math_source` 保护、LaTeX 公式定界符与表格内公式的单元测试。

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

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
    assert_eq!(maths("用 [待定] 标注，继续写。"), [None]);
    assert_eq!(
        maths(r"用 \[待定\] 标注，继续写。"),
        [None, Some("待定".to_owned()), None]
    );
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
fn unfinished_math_does_not_steal_the_next_quote_or_heading() {
    for gap in ["", "\n\n$$", "\n\n$$\n1\n$$"] {
        let input = format!("{}{}", "$$\n> 引用\n# 标题", gap);
        let doc = parse(&input);
        assert!(
            matches!(&doc.blocks[1], Block::Quote(..)),
            "{input:?} {:?}",
            doc.blocks
        );
        assert!(matches!(&doc.blocks[2], Block::Heading(1, ..)), "{input:?}");
    }
    let doc = parse("$$\n> 引用\n# 标题\n$$");
    assert!(matches!(doc.blocks.as_slice(), [Block::Math(body, _)] if body == "> 引用\n# 标题"));
    let mixed = "$$\n- 负号\n$$\n\n$$\n- 列表";
    assert!(matches!(
        parse(mixed).blocks.as_slice(),
        [Block::Math(..), Block::Paragraph(_), Block::List(..)]
    ));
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
fn price_before_inline_code_with_dollars_is_not_parsed_as_math() {
    use crate::{Inline, Style};

    let inline_math_count = |inline: &Inline| {
        inline
            .runs
            .iter()
            .filter(|r| (r.style.flags & Style::MATH) != 0)
            .count()
    };
    fn inline_codes(inline: &Inline) -> Vec<&str> {
        let mut start = 0usize;
        let mut out = Vec::new();
        for run in &inline.runs {
            if (run.style.flags & Style::CODE) != 0 {
                out.push(&inline.text[start..run.end]);
            }
            start = run.end;
        }
        out
    }

    // Case 1: 价格后紧跟含 `$` 的行内代码
    let doc = parse("价格 $25，示例 `$x$`。");
    let Block::Paragraph(inline) = &doc.blocks[0] else {
        panic!("expected paragraph: {:?}", doc.blocks);
    };
    assert_eq!(
        inline_math_count(inline),
        0,
        "unexpected math in {inline:?}"
    );
    assert_eq!(inline_codes(inline), vec!["$x$"]);
    assert!(
        inline.text.contains("$25"),
        "missing $25 in {:?}",
        inline.text
    );

    // Case 2: 多个价格 + 含 `$` 的行内代码
    let doc = parse("价格 $12 和 $25，美金与 `$E=mc^2$` 应按字面显示。");
    let Block::Paragraph(inline) = &doc.blocks[0] else {
        panic!("expected paragraph: {:?}", doc.blocks);
    };
    assert_eq!(
        inline_math_count(inline),
        0,
        "unexpected math in {inline:?}"
    );
    assert_eq!(inline_codes(inline), vec!["$E=mc^2$"]);
    assert!(inline.text.contains("$12") && inline.text.contains("$25"));

    // Case 3: 对照 — 价格后跟真正行内公式仍只排版最后一个公式
    let doc = parse("价格 $25，示例 $x^2$。");
    let Block::Paragraph(inline) = &doc.blocks[0] else {
        panic!("expected paragraph: {:?}", doc.blocks);
    };
    assert_eq!(
        inline_math_count(inline),
        1,
        "expected 1 math in {inline:?}"
    );
    assert!(
        inline.text.contains("$25"),
        "missing $25 in {:?}",
        inline.text
    );

    // Case 4: 对照 — 表格内的价格与含竖线和 `$` 的行内代码
    let doc = parse("| 价格 $25 | `$a|b$` | 通过 |\n| --- | --- | --- |\n| 1 | 2 | 3 |");
    let Block::Table(_, rows, _) = &doc.blocks[0] else {
        panic!("expected table: {:?}", doc.blocks);
    };
    assert_eq!(rows[0].len(), 3);
    assert_eq!(inline_math_count(&rows[0][0]), 0);
    assert_eq!(inline_math_count(&rows[0][1]), 0);
    assert_eq!(inline_codes(&rows[0][1]), vec!["$a|b$"]);
    assert_eq!(rows[0][2].text, "通过");
}

#[test]
fn code_dollar_candidate_fast_path_skips_fenced_blocks_and_catches_inline_code() {
    use crate::math_source::has_code_dollar_candidate;

    // 只有正文美元符与围栏代码块（含 `$`）：快路径返回 false，跳过额外 Parser 遍。
    assert!(!has_code_dollar_candidate(
        "价格 $100。\n\n```sh\necho $HOME\n```\n"
    ));
    // 正文有 `$` 且行内代码不含 `$`：快路径返回 false。
    assert!(!has_code_dollar_candidate("价格 $100，命令 `ls -la`。\n"));
    // 正常含 `$` 的行内代码、跨软换行行内代码、三反引号行内代码均命中。
    assert!(has_code_dollar_candidate("价格 $25，示例 `$x$`。"));
    assert!(has_code_dollar_candidate("示例 `$a\n+ b$`。"));
    assert!(has_code_dollar_candidate("```$x$```"));
}

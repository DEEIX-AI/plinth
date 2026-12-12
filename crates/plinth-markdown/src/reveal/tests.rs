//! `reveal` 的测试：只显示光标所在元素的标记，续行去掉容器的标记。

use super::*;

/// 返回光标位于 `text` 的 `|` 处时显示的文字，标记用 `‹›` 括起。
fn shown(text: &str) -> String {
    let caret = text.find('|').unwrap();
    let text = text.replace('|', "");
    let (Block::Paragraph(inline) | Block::Heading(_, inline)) =
        reveal(&text, Some(caret), None, false)
    else {
        panic!();
    };
    let mut out = String::new();
    for (range, style) in inline.runs() {
        let part = &inline.text[range];
        if style.has(Style::SYNTAX) {
            out.push_str(&format!("‹{part}›"));
        } else {
            out.push_str(part);
        }
    }
    out
}

#[test]
fn only_the_touched_element_shows_its_markers() {
    // 未接触任何元素时，显示结果即排版后的文字。
    assert_eq!(shown("|默认 **关** 和 `x`"), "默认 关 和 x");
    assert_eq!(shown("默认 **关|** 和 `x`"), "默认 ‹**›关‹**› 和 x");
    assert_eq!(shown("默认 **关** 和 |`x`"), "默认 关 和 ‹`›x‹`›");
    assert_eq!(shown("见 [文档|](a.md)。"), "见 ‹[›文档‹](a.md)›。");
    // 嵌套元素只显示被接触的各层。
    assert_eq!(shown("**粗 *斜|* 粗**"), "‹**›粗 ‹*›斜‹*› 粗‹**›");
    // 标题的 `#` 在光标接触时显示。
    assert_eq!(shown("## 标|题"), "标题");
    assert_eq!(shown("|## 标题"), "‹## ›标题");
    // 光标接触到的公式显示 LaTeX 原文。
    assert_eq!(shown("设 $x|^2$。"), "设 ‹$›x^2‹$›。");
    // 光标接触到的图片显示原文，图片另起一行排在下方。
    let mark = super::super::IMAGE_MARK;
    assert_eq!(shown("|![图](a.png)"), format!("‹![图](a.png)›\n{mark}"));
    assert_eq!(shown("见 ![图](a.png) |尾"), format!("见 {mark} 尾"));
}

#[test]
fn continuation_lines_drop_container_markers() {
    // 续行的 `>` 和缩进不显示，软换行按通常规则处理（中文之间不加空格）；文字与原文逐字对照。
    let text = "一 **二**\n> 三";
    let Block::Paragraph(inline) = reveal(text, Some(0), None, false) else {
        panic!();
    };
    assert_eq!(inline.text, "一 二三");
    let three = inline.text.find('三').unwrap();
    assert_eq!(inline.source_of(three), text.find('三'));
    let two = inline.text.find('二').unwrap();
    assert_eq!(inline.source_of(two), text.find('二'));
    // 输入法组字排在光标处，其后的文字向后移动。
    let Block::Paragraph(inline) = reveal("甲乙", Some(3), Some("丙"), false) else {
        panic!();
    };
    assert_eq!(inline.text, "甲丙乙");
    // 已输入为其他种类的块（尚未重新解析）时逐字显示。
    let Block::Paragraph(inline) = reveal("- 一\n- 二", Some(0), None, false) else {
        panic!();
    };
    assert_eq!(inline.text, "- 一\n- 二");
}

#[test]
fn highlight_markers_show_when_touched() {
    // 光标在高亮里：两个 `==` 显示出来。
    assert_eq!(shown("前面 ==高|亮== 后面"), "前面 ‹==›高亮‹==› 后面");
    assert_eq!(shown("前面 =|=高亮== 后面"), "前面 ‹==›高亮‹==› 后面");
    assert_eq!(shown("前面 ==高亮==| 后面"), "前面 ‹==›高亮‹==› 后面");
    // 光标在别处：标记不显示。
    assert_eq!(shown("前面| ==高亮== 后面"), "前面 高亮 后面");
    // 不成对的 `==` 是文字。
    assert_eq!(shown("前面 == 高|亮 后面"), "前面 == 高亮 后面");
    // 转义的 `\==` 是文字，不随光标显示为标记。
    assert_eq!(shown("前面 \\==高|亮== 后面"), "前面 ==高亮== 后面");
}

#[test]
fn expanding_selection_across_a_quote_continuation_uses_source_offsets() {
    let source = "前 **甲\r\n> 乙** 后";
    let selected = source.find('甲').unwrap()..source.find("** 后").unwrap();
    let expanded = include_hidden_paragraph_markers(source, selected.clone(), None);
    assert_eq!(&source[expanded], "**甲\r\n> 乙**");
    let caret = Some(source.find('甲').unwrap());
    assert_eq!(
        include_hidden_paragraph_markers(source, selected.clone(), caret),
        selected
    );
}

#[test]
fn trailing_and_leading_spaces_are_preserved_when_caret_touches_them() {
    // 行尾输入多个空格时必须保留为普通文字，不能被吞掉或标成灰色标记。
    assert_eq!(shown("你好，打了很多空格   |"), "你好，打了很多空格   ");
    assert_eq!(shown("**摘要**   |"), "摘要   ");
    assert_eq!(shown("   |开头空格"), "   开头空格");

    // 验证行尾空格都带精确的原文位置映射。
    let text = "你好   ";
    let Block::Paragraph(inline) = reveal(text, Some(text.len()), None, false) else {
        panic!();
    };
    assert_eq!(inline.text, text);
    assert_eq!(inline.source_of("你好".len()), Some("你好".len()));
    assert_eq!(inline.source_of("你好  ".len()), Some("你好  ".len()));
}

#[test]
fn reveal_blocks_keeps_formatting_when_paragraph_splits_into_multiple_blocks() {
    let text = "2024 年 3 月 · 第 1.2 版\\\n适用读者\n\n**摘要** 经典 *SIR* 模型 $R_0$";
    let caret = text.find("**摘要**").unwrap();
    let blocks = reveal_blocks(text, Some(caret), None, false);
    assert_eq!(blocks.len(), 2);

    // 第一段不在光标下：保留排版，不露硬换行反斜杠 `\`。
    let Block::Paragraph(first) = &blocks[0] else {
        panic!("第一块应为段落");
    };
    assert!(
        !first.text.contains('\\'),
        "第一段不应显露反斜杠: {}",
        first.text
    );

    // 第二段仅在光标接触到的 `**摘要**` 处显露标记，其余 `*SIR*` 和 `$R_0$` 保持排版。
    let Block::Paragraph(second) = &blocks[1] else {
        panic!("第二块应为段落");
    };
    assert!(second.text.starts_with("**摘要**"));
    assert!(
        !second.text.contains("*SIR*"),
        "未接触的斜体不应退化为原文: {}",
        second.text
    );
    assert!(
        !second.text.contains("$R_0$"),
        "未接触的公式不应退化为原文: {}",
        second.text
    );
    assert_eq!(second.source_of(0), Some(caret));
}

#[test]
fn reveal_blocks_splits_newly_inserted_list_items_from_previous_line() {
    for text in ["123\n   2. ", "123\n      1. 1"] {
        let caret = text.len();
        let blocks = reveal_blocks(text, Some(caret), None, false);
        assert_eq!(blocks.len(), 2, "{text:?} -> {blocks:?}");
        let Block::Paragraph(first) = &blocks[0] else {
            panic!("第一块应为段落");
        };
        assert_eq!(first.text, "123");
        let Block::Paragraph(second) = &blocks[1] else {
            panic!("第二块应为段落");
        };
        assert!(second.text.starts_with("2. ") || second.text.starts_with("1. 1"));
    }
}

#[test]
fn reveal_keeps_lazy_setext_lines_inside_quote_as_paragraph() {
    let text = "> foo\n===";
    let Block::Paragraph(inline) = reveal(text, Some(3), None, true) else {
        panic!("lazy === inside quote must stay a paragraph");
    };
    assert_eq!(inline.text, "foo ===");
    assert_eq!(inline.source_of(0), Some(2));
    assert_eq!(
        inline.source_of(inline.text.find("===").unwrap()),
        text.find("===")
    );

    // Same behavior when preserve_line_breaks is enabled: stays a paragraph with the newline intact.
    let blocks = reveal_blocks_with_line_breaks(text, Some(3), None, true, true);
    let [Block::Paragraph(inline)] = blocks.as_slice() else {
        panic!("lazy === inside quote with line breaks must stay a paragraph, got {blocks:?}");
    };
    assert_eq!(inline.text, "foo\n===");
    assert_eq!(inline.source_of(0), Some(2));
    assert_eq!(
        inline.source_of(inline.text.find("===").unwrap()),
        text.find("===")
    );

    // `> foo\n---` breaks out of the quote in CommonMark; reveal must keep it a paragraph, not H2.
    let Block::Paragraph(dash_inline) = reveal("> foo\n---", Some(3), None, true) else {
        panic!("lazy --- inside quote must not become Heading(2)");
    };
    assert_eq!(dash_inline.text, "foo\n---");

    let bold = "> **foo**\n===";
    let Block::Paragraph(inline) = reveal(bold, Some(5), None, true) else {
        panic!("bold lazy underline inside quote must stay a paragraph");
    };
    assert_eq!(inline.text, "**foo** ===");

    let bold_lb = reveal_blocks_with_line_breaks(bold, Some(5), None, true, true);
    let [Block::Paragraph(inline)] = bold_lb.as_slice() else {
        panic!(
            "bold lazy underline inside quote with line breaks must stay a paragraph, got {bold_lb:?}"
        );
    };
    assert_eq!(inline.text, "**foo**\n===");

    // Explicit `> ===` inside a quote still stays a Setext heading.
    assert!(matches!(
        reveal("> foo\n> ===", Some(3), None, true),
        Block::Heading(1, _)
    ));
    assert!(matches!(
        reveal_blocks_with_line_breaks("> foo\n> ===", Some(3), None, true, true).as_slice(),
        [Block::Heading(1, _)]
    ));
}

#[test]
fn reveal_blocks_with_line_breaks_preserves_single_newlines_and_inline_syntax() {
    let text = "第一点：更新文案。\n第二点：移除 ~~旧文~~。\n第三点：调整顺序。";
    let blocks = reveal_blocks_with_line_breaks(text, Some(0), None, false, true);
    let [Block::Paragraph(inline)] = blocks.as_slice() else {
        panic!("expected single paragraph, got {blocks:?}");
    };
    assert_eq!(
        inline.text,
        "第一点：更新文案。\n第二点：移除 旧文。\n第三点：调整顺序。"
    );
    let third = inline.text.find("第三点").unwrap();
    assert_eq!(inline.source_of(third), text.find("第三点"));

    // Touching strikethrough reveals markers while keeping surrounding newlines intact.
    let caret = text.find("旧文").unwrap();
    let touched = reveal_blocks_with_line_breaks(text, Some(caret), None, false, true);
    let [Block::Paragraph(inline)] = touched.as_slice() else {
        panic!("expected single paragraph, got {touched:?}");
    };
    assert_eq!(inline.text, text);

    // CRLF and quote continuations keep single breaks too.
    let crlf = "第一行\r\n第二行";
    let blocks = reveal_blocks_with_line_breaks(crlf, Some(0), None, false, true);
    let [Block::Paragraph(inline)] = blocks.as_slice() else {
        panic!();
    };
    assert_eq!(inline.text, "第一行\n第二行");
    assert_eq!(
        inline.source_of(inline.text.find("第二行").unwrap()),
        crlf.find("第二行")
    );

    let quoted = "第一行\n> 第二行";
    let blocks = reveal_blocks_with_line_breaks(quoted, Some(0), None, false, true);
    let [Block::Paragraph(inline)] = blocks.as_slice() else {
        panic!();
    };
    assert_eq!(inline.text, "第一行\n第二行");

    // Disabled flag keeps CommonMark soft-break folding.
    let folded = reveal_blocks_with_line_breaks("第一行\n第二行", Some(0), None, false, false);
    let [Block::Paragraph(inline)] = folded.as_slice() else {
        panic!();
    };
    assert_eq!(inline.text, "第一行第二行");
}

#[test]
fn reveal_blocks_hidden_hides_markers_and_keeps_math_and_empty_heading() {
    let opts = crate::ParseOptions::default();

    // Bold, code, link URL, and inline math stay rendered even with caret inside each element.
    let line = "**bold** and `code` and [link](https://example.com) and $x^2$";
    for caret in [2, 14, 26, 56] {
        let blocks = reveal_blocks_hidden(line, Some(caret), None, false, opts);
        let [Block::Paragraph(inline)] = blocks.as_slice() else {
            panic!("expected paragraph, got {blocks:?}");
        };
        assert_eq!(inline.text, "bold and code and link and x^2");
        assert!(inline.runs.iter().any(|r| r.style.has(Style::MATH)));
    }

    // Heading prefix `# ` stays hidden when caret is on the heading, and empty heading stays a heading.
    let h = "## Title";
    let blocks = reveal_blocks_hidden(h, Some(3), None, false, opts);
    let [Block::Heading(2, inline)] = blocks.as_slice() else {
        panic!("expected heading 2, got {blocks:?}");
    };
    assert_eq!(inline.text, "Title");
    assert_eq!(inline.source_of(0), Some(3));

    let empty_h = "## ";
    let blocks = reveal_blocks_hidden(empty_h, Some(3), None, false, opts);
    let [Block::Heading(2, inline)] = blocks.as_slice() else {
        panic!("expected empty heading 2, got {blocks:?}");
    };
    assert_eq!(inline.text, "");
    assert_eq!(inline.source, 3);

    // Trailing spaces and IME preedit are preserved accurately.
    let spaced = "**hi** ";
    let blocks = reveal_blocks_hidden(spaced, Some(spaced.len()), Some("中"), false, opts);
    let [Block::Paragraph(inline)] = blocks.as_slice() else {
        panic!("expected paragraph");
    };
    assert_eq!(inline.text, "hi 中");

    // Empty quote renders as clean paragraph without literal `>`.
    let quote = "> ";
    let blocks = reveal_blocks_hidden(quote, Some(2), None, true, opts);
    let [Block::Paragraph(inline)] = blocks.as_slice() else {
        panic!("expected paragraph");
    };
    assert_eq!(inline.text, "");
    assert_eq!(inline.source, 2);
}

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
    // 标题的 `#` 前缀在光标接触时不显露，仅显露标题内部的行内语法标记。
    assert_eq!(shown("## 标|题"), "标题");
    assert_eq!(shown("|## 标题"), "标题");
    assert_eq!(shown("## |**粗体**"), "‹**›粗体‹**›");
    // 裸 `##`（未敲空格）保持纯文本显示。
    assert_eq!(shown("##|"), "##");
    // 光标接触到的公式显示 LaTeX 原文。
    assert_eq!(shown("设 $x|^2$。"), "设 ‹$›x^2‹$›。");
    // 光标接触到的图片不再在行内展开原文，改由悬停按钮开启顶部源码抽屉。
    let mark = super::super::IMAGE_MARK;
    assert_eq!(shown("|![图](a.png)"), format!("{mark}"));
    assert_eq!(shown("见 ![图](a.png) |尾"), format!("见 {mark} 尾"));
}

#[test]
fn inline_code_backticks_carry_code_and_syntax_flags_while_math_does_not() {
    let text = "`code`";
    let Block::Paragraph(inline) = reveal(text, Some(0), None, false) else {
        panic!("expected paragraph");
    };
    let runs: Vec<(&str, u16)> = inline
        .runs()
        .map(|(r, s)| (&inline.text[r], s.flags))
        .collect();
    assert_eq!(
        runs,
        vec![
            ("`", Style::CODE | Style::SYNTAX),
            ("code", Style::CODE),
            ("`", Style::CODE | Style::SYNTAX),
        ]
    );

    let math_text = "$x^2$";
    let Block::Paragraph(math_inline) = reveal(math_text, Some(2), None, false) else {
        panic!("expected paragraph");
    };
    for (r, s) in math_inline.runs() {
        if &math_inline.text[r] == "$" {
            assert_eq!(s.flags, Style::SYNTAX);
        }
    }
}

#[test]
fn expanding_selection_across_a_quote_continuation_uses_source_offsets() {
    let source = "前 **甲\r\n> 乙** 后";
    let selected = source.find('甲').unwrap()..source.find("** 后").unwrap();
    let expanded =
        include_hidden_paragraph_markers(source, selected.clone(), None, Default::default());
    assert_eq!(&source[expanded], "**甲\r\n> 乙**");
    let caret = Some(source.find('甲').unwrap());
    assert_eq!(
        include_hidden_paragraph_markers(source, selected.clone(), caret, Default::default()),
        selected
    );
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

#[test]
fn atx_heading_prefix_stays_hidden_and_leading_hashes_stay_literal() {
    let opts = crate::ParseOptions::default();

    // Non-empty heading with caret at content start (`## |Title`) keeps `## ` hidden and preserves H2.
    let h = "## Title";
    let blocks = reveal_blocks_with_options(h, Some(3), None, false, opts);
    let [Block::Heading(2, inline)] = blocks.as_slice() else {
        panic!("expected H2, got {blocks:?}");
    };
    assert_eq!(inline.text, "Title");
    assert_eq!(inline.source_of(0), Some(3));

    // Empty heading (`## `) keeps H2 and anchors caret after `## ` even when `hide_syntax` is false.
    let empty_h = "## ";
    let blocks = reveal_blocks_with_options(empty_h, Some(3), None, false, opts);
    let [Block::Heading(2, inline)] = blocks.as_slice() else {
        panic!("expected empty H2, got {blocks:?}");
    };
    assert_eq!(inline.text, "");
    assert_eq!(inline.source, 3);

    // Typing `#` or `### ` at heading start preserves level 2 and renders literal `#` in heading text.
    let hashed = "## ### Title";
    let blocks = reveal_blocks_with_options(hashed, Some(7), None, false, opts);
    let [Block::Heading(2, inline)] = blocks.as_slice() else {
        panic!("expected H2 on leading hash input, got {blocks:?}");
    };
    assert_eq!(inline.text, "### Title");
    assert_eq!(inline.source_of(0), Some(3));
}

#[test]
fn explicit_cell_breaks_keep_an_anchor_after_the_tag() {
    for source in ["甲<br>", "<br>", "甲<br/><BR />"] {
        for reveal in [reveal_table_cell_with_options, reveal_table_cell_hidden] {
            let inline = reveal(
                source,
                source.len(),
                None,
                super::super::ParseOptions::default(),
            );
            assert!(inline.text.ends_with('\n'), "{source} -> {inline:?}");
            assert_eq!(inline.char_source_of(inline.text.len()), Some(source.len()));
        }
    }
}

#[test]
fn table_cells_and_quote_continuations_share_unified_reveal_rules() {
    let opts = super::super::ParseOptions::default();
    let cell_heading = "# 标题字面 **粗体**";
    let caret = cell_heading.find("粗").unwrap();
    let revealed_cell = reveal_table_cell_with_options(cell_heading, caret, None, opts);
    assert_eq!(revealed_cell.text, "# 标题字面 **粗体**");
    let hidden_cell = reveal_table_cell_hidden(cell_heading, caret, None, opts);
    assert_eq!(hidden_cell.text, "# 标题字面 粗体");

    let cell_list = "- 列表 ==高亮==";
    let hi_at = cell_list.find("高").unwrap();
    assert_eq!(
        reveal_table_cell_with_options(cell_list, hi_at, None, opts).text,
        "- 列表 ==高亮=="
    );
    assert_eq!(
        reveal_table_cell_hidden(cell_list, hi_at, None, opts).text,
        "- 列表 高亮"
    );

    let quoted = "前 **甲\n> 乙** 后";
    let q_caret = quoted.find('乙').unwrap();
    let q_shown = reveal_blocks_with_options(quoted, Some(q_caret), None, false, opts);
    let [Block::Paragraph(inline)] = q_shown.as_slice() else {
        panic!("expected paragraph, got {q_shown:?}");
    };
    // 光标紧贴引用续行前缀 `> ` 后时显露 `> `，同时保留跨行粗体定界符（中日韩软换行不插空格）。
    assert_eq!(inline.text, "前 **甲> 乙** 后");
    let q_hidden = reveal_blocks_hidden(quoted, Some(q_caret), None, false, opts);
    let [Block::Paragraph(inline_hidden)] = q_hidden.as_slice() else {
        panic!("expected paragraph, got {q_hidden:?}");
    };
    assert_eq!(inline_hidden.text, "前 甲乙 后");
}

#[test]
fn bare_heading_marks_keep_source_positions_while_composing() {
    let opts = crate::ParseOptions::default();
    for n in 1..=6 {
        let text = "#".repeat(n);
        let parsed = crate::parse(&text);
        assert!(
            matches!(parsed.blocks.as_slice(), [Block::Heading(level, _)] if *level as usize == n)
        );
        assert_eq!(crate::enter::atx_heading_prefix_len(&text), None);
        let Some(Block::Paragraph(inline)) = draft_heading(&text, Some(1), Some("中"), opts)
        else {
            panic!("expected body text for {text:?}");
        };
        assert_eq!(inline.text, format!("#中{}", &text[1..]));
        assert_eq!(inline.char_source_of(0), Some(0));
        assert_eq!(inline.char_source_of(1), None);
        assert!(
            inline
                .runs()
                .any(|(r, s)| s.has(Style::PREEDIT) && &inline.text[r] == "中")
        );
        for at in 1..n {
            assert_eq!(inline.char_source_of(at + "中".len()), Some(at));
        }
    }
    for literal in ["", "#字", "######中", "#######", "# ", "#\t", "#\n"] {
        assert!(!bare_heading_marks(literal), "{literal:?}");
    }
}

#[test]
fn hand_typed_heading_prefix_has_its_own_style_and_source_positions() {
    let opts = crate::ParseOptions::default();
    let text = "### 标题 *斜体*";
    let Some(Block::Paragraph(inline)) = draft_heading(text, Some(4), None, opts) else {
        panic!("expected an editable heading prefix");
    };
    assert_eq!(inline.text, "### 标题 斜体");
    for (offset, _) in "### 标题".char_indices() {
        assert_eq!(inline.source_of(offset), Some(offset));
    }
    let mut runs = inline.runs();
    let (marks, style) = runs.next().unwrap();
    assert_eq!(&inline.text[marks], "### ");
    assert!(style.has(Style::SYNTAX));
    let runs: Vec<_> = runs.collect();
    assert!(runs.iter().all(|(_, s)| s.has(Style::STRONG)));
    assert!(runs.iter().any(|(_, s)| s.has(Style::EMPHASIS)));
    for literal in ["#1", "####### 7", "正文", "标题\n==="] {
        assert!(draft_heading(literal, None, None, opts).is_none());
    }
}

#[test]
fn indented_bare_heading_keeps_each_source_byte() {
    let options = crate::ParseOptions {
        show_marker_spaces: true,
        ..Default::default()
    };
    for spaces in 1..=3 {
        for marks in 1..=6 {
            let text = format!("{}{}", " ".repeat(spaces), "#".repeat(marks));
            for caret in spaces..=text.len() {
                for reveal in [reveal_blocks_with_options, reveal_blocks_hidden] {
                    let blocks = reveal(&text, Some(caret), None, false, options);
                    let [Block::Paragraph(line)] = blocks.as_slice() else {
                        panic!("expected literal draft {text:?} at {caret} got {blocks:?}");
                    };
                    assert_eq!(line.text, text);
                    for byte in 0..text.len() {
                        assert_eq!(line.char_source_of(byte), Some(byte), "{text:?} at {caret}");
                    }
                }
            }
        }
    }
}

#[test]
fn quoted_setext_lookalikes_preserve_indent_utf8_and_ime_positions() {
    let opts = crate::ParseOptions {
        show_marker_spaces: true,
        preserve_line_breaks: true,
        ..Default::default()
    };
    for eol in ["\n", "\r\n"] {
        for extra in [" ", "  ", "   "] {
            let source = format!("> {extra}甲{eol}=");
            let at = source.find('甲').unwrap();
            for caret in [0, 1, 2, at, at + "甲".len(), source.len()] {
                for hide in [true, false] {
                    let reveal = if hide {
                        reveal_blocks_hidden
                    } else {
                        reveal_blocks_with_options
                    };
                    for preedit in [None, Some("拼")] {
                        let blocks = reveal(&source, Some(caret), preedit, true, opts);
                        let [Block::Paragraph(line)] = blocks.as_slice() else {
                            panic!("quote continuation became a heading at {caret} in {source:?}");
                        };
                        let prefix = if !hide && caret <= at { "> " } else { "" };
                        assert_eq!(line.text.replace('拼', ""), format!("{prefix}{extra}甲\n="));
                        for (ch, offset) in [('甲', at), ('=', source.len() - 1)] {
                            assert_eq!(
                                line.char_source_of(line.text.find(ch).unwrap()),
                                Some(offset)
                            );
                        }
                        if preedit.is_some() {
                            assert_eq!(line.text.matches('拼').count(), 1);
                            assert_eq!(line.char_source_of(line.text.find('拼').unwrap()), None);
                        }
                    }
                }
            }
        }
        let heading = format!("> 文{eol}> ===");
        let blocks = reveal_blocks_with_options(&heading, Some(2), None, true, opts);
        assert!(matches!(&blocks[..], [Block::Heading(1, _)]));
    }
}

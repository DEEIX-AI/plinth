//! `lines` 模块的测试：行与位置的换算、默认方法与 `Rope` 实现的结果一致、行尾风格识别，
//! 以及列布局与显示列换算。

use super::*;

#[test]
fn rope_lines_strip_endings() {
    let text = Rope::from_str("ab\r\ncd\nef");
    assert_eq!(text.line_len(0), 2);
    assert_eq!(line_slice(&text, 0), "ab");
    assert_eq!(text.line_content(1).slice(), "cd");
    assert_eq!(text.line_end(0), 2);
    assert_eq!(text.line_start(1), 4);
    assert_eq!(text.line_span(0), 0..4);
    assert_eq!(text.line_span(2), 7..9);
    assert_eq!(text.pos_to_line_col(3), (0, 2));
    assert_eq!(text.line_col_to_pos(1, 99), 6);
    assert_eq!(text.end_pos(), 9);
}

#[test]
fn detect_line_endings() {
    assert_eq!(
        LineEnding::detect(&Rope::from_str("a\r\nb\r\nc")),
        LineEnding::CrLf
    );
    assert_eq!(
        LineEnding::detect(&Rope::from_str("a\rb\rc")),
        LineEnding::Cr
    );
    assert_eq!(
        LineEnding::detect(&Rope::from_str("a\nb\n")),
        LineEnding::Lf
    );
    assert_eq!(LineEnding::detect(&Rope::from_str("abc")), LineEnding::Lf);
}

#[test]
fn csv_columns_line_up() {
    let rope = Rope::from_str("id,name,city\n1,\"Doe, John\",北京\n22,Al,LA\n");
    let columns = Columns::measure(',', rope.chunks(), 4);
    // 第 0 列最宽的字段占 2 个显示列（`id`、`22`），第 1 列最宽的占 11 个（`"Doe, John"`，
    // 引号内的逗号不分列）。
    assert_eq!(columns.starts, [0, 4, 17]);

    // 分隔符紧跟内容，下一列的字符从该列的起始显示列开始。
    let line = line_slice(&rope, 1);
    let mut positions = Vec::new();
    columns.layout(line, 4, usize::MAX, &mut positions, None);
    assert_eq!(&positions[..3], [0, 1, 4]);
    assert_eq!(positions[14], 17, "北京从第三列开始");
    assert_eq!(*positions.last().unwrap(), 21, "北京两个字各占两格");

    let aligned = Aligned {
        columns: &columns,
        tab_width: 4,
    };
    assert_eq!(aligned.col_to_cell(line, 2), 4);
    // 显示列落在第 0 列与第 1 列之间的空隙：距下一列起点更近时取逗号之后（列 2），否则取逗号
    // 之前（列 1）。
    assert_eq!(aligned.cell_to_col(line, 3), 2);
    assert_eq!(aligned.cell_to_col(line, 1), 1);
    assert_eq!(aligned.cell_to_col(line, 99), line.len_chars());

    // 只排前 `limit` 个字符时，末项是这些字符绘制结束处的显示列。
    let mut fields = Vec::new();
    columns.layout(line, 4, 3, &mut positions, Some(&mut fields));
    assert_eq!(
        (&positions[..], &fields[..]),
        (&[0, 1, 4, 5][..], &[0, 0, 1][..])
    );

    let quoted = Rope::from_str("a,\",\",b");
    columns.layout(
        line_slice(&quoted, 0),
        4,
        usize::MAX,
        &mut positions,
        Some(&mut fields),
    );
    assert_eq!(fields, [0, 0, 1, 1, 1, 1, 2]);
    assert_eq!(positions.len(), fields.len() + 1);
}

#[test]
fn emoji_sequences_take_two_cells() {
    let cells = |text: &str| text_cells(text.chars(), 0, 4);
    for unit in [
        "❤\u{fe0f}",
        "⭐\u{fe0f}",
        "👍\u{1f3fd}",
        "✌\u{1f3fd}",
        "1\u{fe0f}\u{20e3}",
        "🇨🇳",
        "👨\u{200d}👩\u{200d}👧",
        "👩\u{200d}❤\u{fe0f}\u{200d}👨",
        "🏳\u{fe0f}\u{200d}🌈",
        "🧑\u{1f3ff}\u{200d}💻",
    ] {
        assert_eq!(cells(unit), 2, "{unit:?}");
        // 前后的文字各占自己的列。
        assert_eq!(cells(&format!("a{unit}中b")), 6, "{unit:?}");
    }
    // 不成序列的字符按各自的宽度：单独的符号、连接符、修饰符，文字之后的连接符。
    assert_eq!((cells("❤"), cells("👍"), cells("\u{200d}")), (1, 2, 0));
    assert_eq!(
        (cells("\u{1f3fd}"), cells("a\u{fe0f}"), cells("😀😀")),
        (2, 1, 4)
    );
    assert_eq!(cells("a\u{200d}😀"), 3);

    // 逐列的表、列与显示列的换算和从中间算起的结果都与从行首算起一致。
    let chars: Vec<char> = "a❤\u{fe0f}b👨\u{200d}👩c".chars().collect();
    assert_eq!(prefix_cells(&chars, 4), [0, 1, 2, 3, 4, 6, 6, 6, 7]);
    assert_eq!(slice_cells(&chars, 0, 4), 7);
    for index in 0..chars.len() {
        let mut behind = Behind::before(&chars, index);
        let width = behind.cells(chars[index], 0, 4);
        let table = prefix_cells(&chars, 4);
        assert_eq!(width, table[index + 1] - table[index], "{index}");
    }
}

#[test]
fn visit_lines_preserves_offsets_and_whole_characters_across_chunks() {
    let long = "文🙂".repeat(900);
    let text = Rope::from_str(&format!("a🙂\r\n文🙂\r{long}\n\n尾"));
    for cap in [0, 1, 3, 4, 5, 6, 7, 1025, usize::MAX] {
        let mut seen = 0;
        let stopped = text.visit_lines(0, cap, |i, start, content| {
            assert_eq!((i, start), (seen, text.line_start(i)));
            let expected = line_slice(&text, i).to_string();
            assert!(expected.starts_with(content) && content.len() <= cap);
            if let Some(next) = expected[content.len()..].chars().next() {
                assert!(content.len() + next.len_utf8() > cap);
            }
            seen += 1;
            ControlFlow::Continue(())
        });
        assert_eq!(stopped, None);
        assert_eq!(seen, text.len_lines());
    }
}

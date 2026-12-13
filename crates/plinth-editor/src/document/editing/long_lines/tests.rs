//! 超长行的测试：展开后的列换算、按列读取、随修改移动，以及换行时按整行断开。

use plinth_core::{Lines, Selection};

use crate::document::Document;
use crate::{Command, DocumentId};

/// 第 1 行超长：含制表符和宽字符，共 30 005 个字符。
fn sample() -> Document {
    let long = format!("a\t{}中文\t{}", "x".repeat(15_000), "y".repeat(15_000));
    Document::from_text(DocumentId(1), &format!("short\n{long}\nlast\n"))
}

#[test]
fn whole_lines_follow_edits_and_wrap_in_full() {
    let mut doc = sample();
    doc.ensure_wrap(Some(100), 4);
    // 没有展开时只断开前 `MAX_LINE_CHARS` 个字符。
    let capped = doc.rows_of(1);
    assert!((100..=102).contains(&capped), "{capped}");
    doc.show_whole_line(1);
    let whole = doc.rows_of(1);
    assert!((300..=303).contains(&whole), "{whole}");
    assert_eq!(doc.row_of(2), 1 + whole);
    // 靠后的段可以读取。
    let window = doc.line_window(1, 250..251).unwrap();
    assert!(window.col > plinth_core::text::MAX_LINE_CHARS);

    // 在上方插入一行：展开的行随之下移，仍按整行断开。
    doc.selection = Selection::point(0);
    doc.execute(Command::Insert("new\n".into()), 10, 4);
    assert!(doc.shows_whole_line(2) && !doc.shows_whole_line(1));
    assert_eq!(doc.rows_of(2), whole);
    // 在该行内输入：重新断开后仍是整行。
    let end = doc.text().line_end(2);
    doc.selection = Selection::point(end);
    doc.execute(Command::Insert("z".repeat(200)), 10, 4);
    assert_eq!(doc.rows_of(2), whole + 2);

    // 全部展开：其余超长行同样按整行断开。
    let mut doc = sample();
    doc.ensure_wrap(Some(100), 4);
    assert!(doc.show_whole_lines(true) && !doc.show_whole_lines(true));
    assert_eq!(doc.rows_of(1), whole);
    assert!(doc.show_whole_lines(false));
    assert_eq!(doc.rows_of(1), capped);
}

#[test]
fn emoji_sequences_across_an_index_record_map_like_short_lines() {
    // 列索引每 1024 个字符记录一次：序列跨在记录处时，其后的字符仍按序列计。第一处的修饰符、
    // 第二处的键帽（前面是 ASCII 数字）、第三处连接符之后的字符都落在记录之后。
    let long = format!(
        "{}👍\u{1f3fd}{}1\u{fe0f}\u{20e3}{}👨\u{200d}👩{}",
        "x".repeat(1023),
        "y".repeat(1022),
        "z".repeat(1019),
        "w".repeat(40_000),
    );
    let mut doc = Document::from_text(DocumentId(1), &format!("short\n{long}\nlast\n"));
    let cols = [
        0, 1023, 1024, 1025, 2047, 2048, 2049, 2050, 3069, 3071, 3072, 3073, 9000,
    ];
    let naive: Vec<usize> = cols
        .iter()
        .map(|&col| plinth_core::text::col_to_cell(doc.text().line_content(1).slice(), col, 4))
        .collect();
    // 三个序列各占 2 列：键帽和连接符组合各 3 个字符，合计比字符数少 2 列。
    assert_eq!(naive[12], 9000 - 2);
    doc.show_whole_line(1);
    for (&col, &cells) in cols.iter().zip(&naive) {
        assert_eq!(doc.col_to_cell(1, col, 4), cells, "{col}");
    }
    // 从显示列换回来时落在序列之后的字符上。
    assert_eq!(doc.cell_to_col(1, naive[12], 4), 9000);
}

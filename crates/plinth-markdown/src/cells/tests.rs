//! `cells` 的测试：按行拆分单元格、Tab 与回车在单元格之间移动，以及增删行和列。

use super::*;

fn contents(line: &str) -> Vec<&str> {
    cells(line)
        .iter()
        .map(|c| &line[c.content.clone()])
        .collect()
}

#[test]
fn rows_split_into_cells() {
    assert_eq!(contents("| a | b |"), ["a", "b"]);
    assert_eq!(contents("a | b"), ["a", "b"]);
    assert_eq!(contents("| a \\| b | `c` |"), ["a \\| b", "`c`"]);
    assert_eq!(contents("| `a | b` | c |"), ["`a | b`", "c"]);
    assert_eq!(contents("| ``a | ` | b`` | c |"), ["``a | ` | b``", "c"]);
    assert_eq!(contents("| a \\\\| b |"), ["a \\\\", "b"]);
    assert_eq!(cells("|  | x |")[0].content, 2..2);
    assert_eq!(contents("|　| x |"), ["", "x"]);
    assert!(is_delimiter("|---|:-:|"));
    assert!(is_delimiter("--- | ---"));
    assert!(!is_delimiter("| a | b |"));
}

/// 在 `text` 的光标处（用 `^` 标出）走一步，返回改完的文字，选区用 `[` `]` 标出。
fn walk(text: &str, step_by: Step) -> String {
    let caret = text.find('^').unwrap();
    let text = text.replace('^', "");
    let target = step(&text, caret, step_by).unwrap();
    let mut text = text;
    if let Some((at, row)) = target.insert {
        text.insert_str(at, &row);
    }
    text.insert(target.select.end, ']');
    text.insert(target.select.start, '[');
    text
}

#[test]
fn tab_and_enter_move_between_cells() {
    let table = "| a | b |\n|---|---|\n| c^ | d |\n| e | f |";
    assert_eq!(
        walk(table, Step::Next),
        "| a | b |\n|---|---|\n| c | [d] |\n| e | f |"
    );
    assert_eq!(
        walk(table, Step::Previous),
        "| a | [b] |\n|---|---|\n| c | d |\n| e | f |"
    );
    assert_eq!(
        walk(table, Step::Down),
        "| a | b |\n|---|---|\n| c | d |\n| [e] | f |"
    );
    // 行末的 Tab 移到下一行的第一格。
    let table = "| a | b^ |\n|---|---|\n| c | d |";
    assert_eq!(walk(table, Step::Next), "| a | b |\n|---|---|\n| [c] | d |");
    // 在最后一行继续向下：新增一行。
    let table = "| a | b |\n|---|---|\n| c | d^ |\n";
    assert_eq!(
        walk(table, Step::Next),
        "| a | b |\n|---|---|\n| c | d |\n| [] |  |\n"
    );
    assert_eq!(
        walk(table, Step::Down),
        "| a | b |\n|---|---|\n| c | d |\n|  | [] |\n"
    );
    // 表头下面那一行不在任何单元格中。
    assert!(step("| a |\n|---|\n| b |", 7, Step::Next).is_none());
    // 单元格内行内代码的竖线不被误拆为列分隔符。
    assert_eq!(
        walk("| `a | b`^ | c |\n|---|---|\n| 1 | 2 |", Step::Next),
        "| `a | b` | [c] |\n|---|---|\n| 1 | 2 |"
    );
}

#[test]
fn navigation_skips_empty_rows_and_appends_before_the_line_ending() {
    let text = "| a | b |\n|---|---|\n|\n| 中 |\n";
    let target = step(text, text.find('b').unwrap(), Step::Down).unwrap();
    assert_eq!(&text[target.select], "中");
    assert!(step(text, text.find("|\n| 中").unwrap(), Step::Next).is_none());
    assert!(step(text, usize::MAX, Step::Next).is_none());
    let caret = text.find('中').unwrap();
    let previous = step(text, caret, Step::Previous).unwrap();
    assert_eq!(&text[previous.select], "b");

    for ending in ["\n", "\r\n"] {
        let text = format!("a | b{ending}--- | ---{ending}c | d{ending}");
        let caret = text.rfind('d').unwrap();
        let target = step(&text, caret, Step::Next).unwrap();
        let (at, _) = target.insert.unwrap();
        assert_eq!(&text[at..], ending);
    }
}

/// 在 `text` 的 `^` 处按 `how` 修改表格，返回修改后的文字，光标位置用 `^` 标出。
fn edit(text: &str, how: Change) -> Option<String> {
    let caret = text.find('^').unwrap();
    let (mut text, at) = change(&text.replace('^', ""), caret, how)?;
    text.insert(at, '^');
    Some(text)
}

#[test]
fn rows_and_columns_are_added_and_removed() {
    use super::super::Align;
    let table = "| a | b |\n|---|---|\n| c^ | d |\n\n后文";
    assert_eq!(
        edit(table, Change::RowBelow).unwrap(),
        "| a | b |\n|---|---|\n| c | d |\n| ^ |  |\n\n后文"
    );
    assert_eq!(
        edit(table, Change::RowAbove).unwrap(),
        "| a | b |\n|---|---|\n| ^ |  |\n| c | d |\n\n后文"
    );
    assert_eq!(
        edit(table, Change::ColumnRight).unwrap(),
        "| a |  | b |\n|---|---|---|\n| c | ^ | d |\n\n后文"
    );
    assert_eq!(
        edit(table, Change::ColumnLeft).unwrap(),
        "|  | a | b |\n|---|---|---|\n| ^ | c | d |\n\n后文"
    );
    assert_eq!(
        edit(table, Change::DeleteColumn).unwrap(),
        "| b |\n|---|\n| ^d |\n\n后文"
    );
    assert_eq!(
        edit(table, Change::DeleteRow).unwrap(),
        "| ^a | b |\n|---|---|\n\n后文"
    );
    assert_eq!(
        edit(table, Change::Align(Align::Center)).unwrap(),
        "| a | b |\n|:---:|---|\n| c^ | d |\n\n后文"
    );
    assert_eq!(
        edit("| a | b |\n|:---:|---|\n| c^ |", Change::Align(Align::None)).unwrap(),
        "| a | b |\n|---|---|\n| c^ |"
    );
    // 光标在表头上：插入到表头下方，不能在其上方插入，也不能删除。
    let head = "| a^ | b |\n|---|---|\n| c | d |";
    assert_eq!(
        edit(head, Change::RowBelow).unwrap(),
        "| a | b |\n|---|---|\n| ^ |  |\n| c | d |"
    );
    assert_eq!(edit(head, Change::RowAbove), None);
    assert_eq!(edit(head, Change::DeleteRow), None);
    // 两端没有 `|` 的写法，以及只剩一列的表格。
    assert_eq!(
        edit("a^ | b\n--- | ---", Change::ColumnLeft).unwrap(),
        "| ^ |a | b\n|---|--- | ---"
    );
    assert_eq!(edit("| a^ |\n|---|", Change::DeleteColumn), None);
    assert_eq!(edit("| a |\n|---^|", Change::RowBelow), None);
}

#[test]
fn spreadsheet_cells_become_a_table() {
    let text = "名称\t数量\r\n苹果\t3\r\n a|b \t\r\n";
    assert_eq!(
        from_tsv(text).as_deref(),
        Some("| 名称 | 数量 |\n| --- | --- |\n| 苹果 | 3 |\n| a\\|b |  |\n")
    );
    // 只有一行、一列或列数不同时不是表格。
    assert_eq!(from_tsv("a\tb"), None);
    assert_eq!(from_tsv("a\nb"), None);
    assert_eq!(from_tsv("a\tb\nc"), None);
    assert_eq!(from_tsv("\tgcc a.c\n\tstrip a.out"), None);
}

#[test]
fn table_change_at_move_sort_insert_and_copy() {
    let table = "| Name | Score |\n| --- | --- |\n| Bob | 20 |\n| alice | 10 |\n| Carol | 30 |";
    // Insert row at boundaries 1 (right under header) and 4 (bottom).
    let (inserted_top, caret) = change_at(table, 0, 1, Change::InsertRowAt(1)).unwrap();
    assert_eq!(
        inserted_top,
        "| Name | Score |\n| --- | --- |\n|  |  |\n| Bob | 20 |\n| alice | 10 |\n| Carol | 30 |"
    );
    assert_eq!(caret, cell_caret(&inserted_top, 1, 1).unwrap());
    assert!(change_at(table, 0, 0, Change::InsertRowAt(0)).is_none());

    let (inserted_bottom, _) = change_at(table, 0, 0, Change::InsertRowAt(4)).unwrap();
    assert!(inserted_bottom.ends_with("| Carol | 30 |\n|  |  |"));

    // Insert column at boundary 0, 1, and 2.
    let (col_mid, _) = change_at(table, 0, 0, Change::InsertColumnAt(1)).unwrap();
    assert!(col_mid.starts_with("| Name |  | Score |\n| --- |---| --- |"));

    // Move rows up/down (header and out-of-bounds blocked).
    assert!(change_at(table, 0, 0, Change::MoveRowUp).is_none());
    assert!(change_at(table, 1, 0, Change::MoveRowUp).is_none());
    assert!(change_at(table, 3, 0, Change::MoveRowDown).is_none());
    let (moved_up, _) = change_at(table, 2, 0, Change::MoveRowUp).unwrap();
    assert!(moved_up.contains("| --- | --- |\n| alice | 10 |\n| Bob | 20 |"));

    // Move columns left/right.
    assert!(change_at(table, 0, 0, Change::MoveColumnLeft).is_none());
    assert!(change_at(table, 0, 1, Change::MoveColumnRight).is_none());
    let (moved_col, _) = change_at(table, 1, 0, Change::MoveColumnRight).unwrap();
    assert_eq!(
        moved_col,
        "| Score | Name |\n| --- | --- |\n| 20 | Bob |\n| 10 | alice |\n| 30 | Carol |"
    );

    // Sort ascending / descending (case-insensitive, header preserved).
    let (sorted_asc, _) = change_at(table, 0, 0, Change::SortColumn { ascending: true }).unwrap();
    assert_eq!(
        sorted_asc,
        "| Name | Score |\n| --- | --- |\n| alice | 10 |\n| Bob | 20 |\n| Carol | 30 |"
    );
    let (sorted_desc, _) = change_at(table, 0, 1, Change::SortColumn { ascending: false }).unwrap();
    assert_eq!(
        sorted_desc,
        "| Name | Score |\n| --- | --- |\n| Carol | 30 |\n| Bob | 20 |\n| alice | 10 |"
    );

    // Copy row & column.
    assert_eq!(copy_row(table, 1).as_deref(), Some("Bob\t20"));
    assert_eq!(
        copy_column(table, 0).as_deref(),
        Some("Name\nBob\nalice\nCarol")
    );

    // Cell bounds, copy_cells, clear_cells.
    let bounds = cell_bounds(table, 1, 1).unwrap();
    assert_eq!(table[bounds].trim(), "20");
    assert_eq!(
        copy_cells(table, 1..=2, 0..=1).as_deref(),
        Some("Bob\t20\nalice\t10")
    );
    let (cleared, caret) = clear_cells(table, 1..=2, 0..=1).unwrap();
    assert_eq!(
        cleared,
        "| Name | Score |\n| --- | --- |\n|  |  |\n|  |  |\n| Carol | 30 |"
    );
    assert_eq!(caret, cell_caret(&cleared, 1, 0).unwrap());

    // MoveRowTo & MoveColumnTo.
    let (moved_row, _) = change_at(table, 1, 0, Change::MoveRowTo(3)).unwrap();
    assert_eq!(
        moved_row,
        "| Name | Score |\n| --- | --- |\n| alice | 10 |\n| Carol | 30 |\n| Bob | 20 |"
    );
    let (moved_col, _) = change_at(table, 0, 0, Change::MoveColumnTo(1)).unwrap();
    assert_eq!(
        moved_col,
        "| Score | Name |\n| --- | --- |\n| 20 | Bob |\n| 10 | alice |\n| 30 | Carol |"
    );

    // Multi-cell TSV paste (auto-expands rows/cols) and single-value fill.
    let small = "| A | B |\n| --- | --- |\n| 1 | 2 |";
    let (pasted, _, r_range, c_range) = paste_tsv(small, 1..=1, 1..=1, "x|y\tz\nw\tu").unwrap();
    assert_eq!(r_range, 1..=2);
    assert_eq!(c_range, 1..=2);
    assert_eq!(
        pasted,
        "| A | B |  |\n| --- | --- |---|\n| 1 | x\\|y | z |\n|  | w | u |"
    );
    let (filled, _, fr, fc) = paste_tsv(small, 0..=1, 0..=1, "OK").unwrap();
    assert_eq!((fr, fc), (0..=1, 0..=1));
    assert_eq!(filled, "| OK | OK |\n| --- | --- |\n| OK | OK |");
}

#[test]
fn sorting_keeps_the_caret_on_a_utf8_boundary() {
    let table = "| name |\n| --- |\n| aa^a |\n| a中 |";
    assert_eq!(
        edit(table, Change::SortColumn { ascending: false }).unwrap(),
        "| name |\n| --- |\n| a^中 |\n| aaa |"
    );
}

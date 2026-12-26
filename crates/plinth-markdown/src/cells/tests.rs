//! `cells` 的测试：按行拆分单元格、Tab 与回车在单元格之间移动，以及增删行和列。

use super::*;

const DEFAULT: ParseOptions = ParseOptions::with_line_breaks(false);

/// 在 `text` 的光标处（用 `^` 标出）走一步，返回改完的文字，选区用 `[` `]` 标出。
fn walk(text: &str, step_by: Step) -> String {
    let caret = text.find('^').unwrap();
    let text = text.replace('^', "");
    let target = step(DEFAULT, &text, caret, step_by).unwrap();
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
    assert!(step(DEFAULT, "| a |\n|---|\n| b |", 7, Step::Next).is_none());
    // 单元格内行内代码的竖线不被误拆为列分隔符。
    assert_eq!(
        walk("| `a | b`^ | c |\n|---|---|\n| 1 | 2 |", Step::Next),
        "| `a | b` | [c] |\n|---|---|\n| 1 | 2 |"
    );
}

/// 在 `text` 的 `^` 处按 `how` 修改表格，返回修改后的文字，光标位置用 `^` 标出。
fn edit(text: &str, how: Change) -> Option<String> {
    let caret = text.find('^').unwrap();
    let (mut text, at) = change(DEFAULT, &text.replace('^', ""), caret, how)?;
    text.insert(at, '^');
    Some(text)
}

#[test]
fn table_change_at_move_sort_insert_and_copy() {
    let table = "| Name | Score |\n| --- | --- |\n| Bob | 20 |\n| alice | 10 |\n| Carol | 30 |";
    // Insert row at boundaries 1 (right under header) and 4 (bottom).
    let (inserted_top, caret) = change_at(DEFAULT, table, 0, 1, Change::InsertRowAt(1)).unwrap();
    assert_eq!(
        inserted_top,
        "| Name | Score |\n| --- | --- |\n|  |  |\n| Bob | 20 |\n| alice | 10 |\n| Carol | 30 |"
    );
    assert_eq!(caret, cell_caret(DEFAULT, &inserted_top, 1, 1).unwrap());
    assert!(change_at(DEFAULT, table, 0, 0, Change::InsertRowAt(0)).is_none());

    let (inserted_bottom, _) = change_at(DEFAULT, table, 0, 0, Change::InsertRowAt(4)).unwrap();
    assert!(inserted_bottom.ends_with("| Carol | 30 |\n|  |  |"));

    // Insert column at boundary 0, 1, and 2.
    let (col_mid, _) = change_at(DEFAULT, table, 0, 0, Change::InsertColumnAt(1)).unwrap();
    assert!(col_mid.starts_with("| Name |  | Score |\n| --- |---| --- |"));

    // Move rows up/down (header and out-of-bounds blocked).
    assert!(change_at(DEFAULT, table, 0, 0, Change::MoveRowUp).is_none());
    assert!(change_at(DEFAULT, table, 1, 0, Change::MoveRowUp).is_none());
    assert!(change_at(DEFAULT, table, 3, 0, Change::MoveRowDown).is_none());
    let (moved_up, _) = change_at(DEFAULT, table, 2, 0, Change::MoveRowUp).unwrap();
    assert!(moved_up.contains("| --- | --- |\n| alice | 10 |\n| Bob | 20 |"));

    // Move columns left/right.
    assert!(change_at(DEFAULT, table, 0, 0, Change::MoveColumnLeft).is_none());
    assert!(change_at(DEFAULT, table, 0, 1, Change::MoveColumnRight).is_none());
    let (moved_col, _) = change_at(DEFAULT, table, 1, 0, Change::MoveColumnRight).unwrap();
    assert_eq!(
        moved_col,
        "| Score | Name |\n| --- | --- |\n| 20 | Bob |\n| 10 | alice |\n| 30 | Carol |"
    );

    // Sort ascending / descending (case-insensitive, header preserved).
    let (sorted_asc, _) =
        change_at(DEFAULT, table, 0, 0, Change::SortColumn { ascending: true }).unwrap();
    assert_eq!(
        sorted_asc,
        "| Name | Score |\n| --- | --- |\n| alice | 10 |\n| Bob | 20 |\n| Carol | 30 |"
    );
    let (sorted_desc, _) = change_at(
        DEFAULT,
        table,
        0,
        1,
        Change::SortColumn { ascending: false },
    )
    .unwrap();
    assert_eq!(
        sorted_desc,
        "| Name | Score |\n| --- | --- |\n| Carol | 30 |\n| Bob | 20 |\n| alice | 10 |"
    );

    // Copy row & column.
    assert_eq!(copy_row(DEFAULT, table, 1).as_deref(), Some("Bob\t20"));
    assert_eq!(
        copy_column(DEFAULT, table, 0).as_deref(),
        Some("Name\nBob\nalice\nCarol")
    );

    // Cell bounds, copy_cells, clear_cells.
    let bounds = cell_bounds(DEFAULT, table, 1, 1).unwrap();
    assert_eq!(table[bounds].trim(), "20");
    assert_eq!(
        copy_cells(DEFAULT, table, 1..=2, 0..=1).as_deref(),
        Some("Bob\t20\nalice\t10")
    );
    let (cleared, caret) = clear_cells(DEFAULT, table, 1..=2, 0..=1).unwrap();
    assert_eq!(
        cleared,
        "| Name | Score |\n| --- | --- |\n|  |  |\n|  |  |\n| Carol | 30 |"
    );
    assert_eq!(caret, cell_caret(DEFAULT, &cleared, 1, 0).unwrap());

    // MoveRowTo & MoveColumnTo.
    let (moved_row, _) = change_at(DEFAULT, table, 1, 0, Change::MoveRowTo(3)).unwrap();
    assert_eq!(
        moved_row,
        "| Name | Score |\n| --- | --- |\n| alice | 10 |\n| Carol | 30 |\n| Bob | 20 |"
    );
    let (moved_col, _) = change_at(DEFAULT, table, 0, 0, Change::MoveColumnTo(1)).unwrap();
    assert_eq!(
        moved_col,
        "| Score | Name |\n| --- | --- |\n| 20 | Bob |\n| 10 | alice |\n| 30 | Carol |"
    );

    // Multi-cell TSV paste (auto-expands rows/cols) and single-value fill.
    let small = "| A | B |\n| --- | --- |\n| 1 | 2 |";
    let (pasted, _, r_range, c_range) =
        paste_tsv(DEFAULT, small, 1..=1, 1..=1, "x|y\tz\nw\tu").unwrap();
    assert_eq!(r_range, 1..=2);
    assert_eq!(c_range, 1..=2);
    assert_eq!(
        pasted,
        "| A | B |  |\n| --- | --- |---|\n| 1 | x\\|y | z |\n|  | w | u |"
    );
    let (filled, _, fr, fc) = paste_tsv(DEFAULT, small, 0..=1, 0..=1, "OK").unwrap();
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

#[test]
fn column_edits_and_tsv_use_the_visible_width_of_short_rows() {
    let table = "物品 | 数量 | 人员\n--- | ---: | :---:\n雨棚 | 2\n灯架 | 10 | 小宁";
    for op in [Change::MoveColumnRight, Change::MoveColumnTo(2)] {
        let (moved, _) = change_at(DEFAULT, table, 0, 1, op).unwrap();
        assert_eq!(
            copy_cells(DEFAULT, &moved, 0..=2, 0..=2).unwrap(),
            "物品\t人员\t数量\n雨棚\t\t2\n灯架\t小宁\t10"
        );
        let doc = crate::parse(&moved);
        let crate::Block::Table(align, _, _) = &doc.blocks[0] else {
            panic!("{moved}")
        };
        assert_eq!(
            align,
            &[
                crate::Align::None,
                crate::Align::Center,
                crate::Align::Right
            ]
        );
    }
    let (pasted, ..) = paste_tsv(DEFAULT, table, 1..=1, 1..=1, "3\t刘芳\n4\t小白").unwrap();
    assert_eq!(
        copy_cells(DEFAULT, &pasted, 1..=2, 0..=2).unwrap(),
        "雨棚\t3\t刘芳\n灯架\t4\t小白"
    );
    let (filled, ..) = paste_tsv(DEFAULT, table, 1..=2, 2..=2, "小青").unwrap();
    assert_eq!(
        copy_column(DEFAULT, &filled, 2).unwrap(),
        "人员\n小青\n小青"
    );
}

#[test]
fn a_header_only_table_grows_below_the_separator_and_keeps_a_single_column() {
    let text = "物品 | 数^量\n--- | ---:";
    for (step, col) in [(Step::Next, 0), (Step::Down, 1)] {
        let result = walk(text, step);
        assert!(result.starts_with("物品 | 数量\n--- | ---:\n|"));
        assert_eq!(
            cell_at(DEFAULT, &result, result.find('[').unwrap()),
            Some((1, col))
        );
    }
    for drop in [0, 1] {
        let (single, _) = change_at(
            DEFAULT,
            "物品 | 数量\n--- | ---:\n雨棚 | 2",
            1,
            drop,
            Change::DeleteColumn,
        )
        .unwrap();
        let doc = crate::parse(&single);
        let crate::Block::Table(_, rows, _) = &doc.blocks[0] else {
            panic!("{single}")
        };
        assert_eq!(rows[1][0].text, if drop == 0 { "2" } else { "雨棚" });
    }
}

#[test]
fn code_pipes_have_the_same_column_boundaries_in_preview_and_destructive_edits() {
    for code in ["`a|b`", r"`a\|b`", "`` a|b ``"] {
        let source = format!("| 代码 | 人员 |\n| --- | --- |\n| {code} | 秦青 |");
        for math_enabled in [true, false] {
            let doc = crate::parse_with_options(
                &source,
                crate::ParseOptions {
                    math_enabled,
                    ..Default::default()
                },
            );
            let crate::Block::Table(_, rows, _) = &doc.blocks[0] else {
                panic!("{source}")
            };
            assert_eq!(rows[1][0].text, "a|b");
            assert_eq!(rows[1][1].text, "秦青");
        }
        let (cleared, _) = clear_cells(DEFAULT, &source, 1..=1, 1..=1).unwrap();
        assert!(cleared.ends_with(&format!("| {code} |  |")));
    }
}

#[test]
fn reordering_unframed_cells_cannot_start_a_heading_list_or_code_block() {
    for (header, value) in [("# 级别", "1"), ("数量", "- 还书"), ("    名字", "    王")] {
        let source = format!("物品 | {header}\n--- | ---\n书 | {value}\n笔 | 2\n");
        let (moved, _) = change_at(DEFAULT, &source, 0, 1, Change::MoveColumnLeft).unwrap();
        let doc = crate::parse(&moved);
        let [crate::Block::Table(_, rows, _)] = &doc.blocks[..] else {
            panic!("{moved}")
        };
        assert_eq!(rows.len(), 3, "{moved}");
        assert_eq!(rows[0][0].text, header.trim());
        assert_eq!(rows[1][0].text, value.trim());
    }
}

#[test]
fn strict_and_disabled_math_keep_rendered_columns_in_sync_with_edits() {
    for (first, opts) in [
        (
            "$a|b$",
            ParseOptions {
                math_single_dollar: false,
                ..DEFAULT
            },
        ),
        (
            r"\(a|b\)",
            ParseOptions {
                strict_mode: true,
                ..DEFAULT
            },
        ),
    ] {
        let source = format!("| A | B | C |\n|---|---|---|\n| {first} | 原图 |");
        let doc = crate::parse_with_options(&source, opts);
        let crate::Block::Table(_, rows, _) = &doc.blocks[0] else {
            panic!("{source}")
        };
        assert_eq!(rows[1][2].text, "原图");
        let (pasted, ..) = paste_tsv(opts, &source, 1..=1, 1..=1, "新值").unwrap();
        assert!(pasted.ends_with("| 新值 | 原图 |"), "{pasted}");
    }
}

#[test]
fn prices_in_separate_cells_survive_preview_navigation_and_deletion() {
    for (left, right) in [("$10", "20$"), ("$10", "$20"), ("$1,200.50", "2.50$")] {
        let source = format!("| A | B |\n| --- | --- |\n| {left} | {right} |");
        let doc = crate::parse(&source);
        let crate::Block::Table(_, rows, _) = &doc.blocks[0] else {
            panic!("{source}")
        };
        assert_eq!(rows[1][0].text, left);
        assert_eq!(rows[1][1].text, right);
        let next = step(DEFAULT, &source, source.find(left).unwrap(), Step::Next).unwrap();
        assert_eq!(&source[next.select], right);
        assert_eq!(
            copy_row(DEFAULT, &source, 1).unwrap(),
            format!("{left}\t{right}")
        );
        let (cleared, _) = clear_cells(DEFAULT, &source, 1..=1, 0..=0).unwrap();
        assert_eq!(cleared, source.replace(left, ""));
        let (deleted, _) = change_at(DEFAULT, &source, 1, 0, Change::DeleteColumn).unwrap();
        assert_eq!(copy_row(DEFAULT, &deleted, 1).unwrap(), right);
    }
    for formula in ["$|x|$", "$a | b$", "$2|x|3$", r"$10\|20$"] {
        let source = format!("| A | B |\n| --- | --- |\n| {formula} |");
        assert_eq!(copy_row(DEFAULT, &source, 1).unwrap(), formula);
    }
}

#[test]
fn quoted_table_steps_skip_only_container_markers() {
    for prefix in ["> ", "> > ", ">>"] {
        let text = format!("| A | B |\n{prefix}|---|---|\n{prefix}| >x | y |");
        let go =
            |from, direction| step(DEFAULT, &text, text.find(from).unwrap(), direction).unwrap();
        assert_eq!(&text[go("B", Step::Next).select], ">x");
        assert_eq!(&text[go(">x", Step::Previous).select], "B");
        let next = go("y", Step::Next);
        assert_eq!(
            next.insert,
            Some((text.len(), format!("\n{prefix}|  |  |")))
        );
        let at = text.len() + prefix.len() + 3;
        assert_eq!(next.select, at..at);
        let header = text.lines().take(2).collect::<Vec<_>>().join("\n");
        assert_eq!(
            step(DEFAULT, &header, header.find('B').unwrap(), Step::Next)
                .unwrap()
                .insert,
            Some((header.len(), format!("\n{prefix}|  |  |")))
        );
    }
}

#[test]
fn container_table_edits_keep_the_same_grid_and_source_offsets() {
    for prefix in ["  ", "   ", "> ", ">   ", "  > ", "> > ", "\t", ""] {
        let sample = format!("| 甲 | 乙 |\n{prefix}|:---|---:|\n{prefix}| a | b^ |");
        assert_eq!(
            walk(&sample, Step::Next),
            format!("{}\n{prefix}| [] |  |", sample.replace('^', ""))
        );
        for eol in ["\n", "\r\n"] {
            let table = sample.replace('^', "").replace('\n', eol);
            let at = table.find('a').unwrap();
            assert_eq!(cell_at(DEFAULT, &table, at), Some((1, 0)));
            let (grid, caret, rows, cols) = paste_tsv(
                DEFAULT,
                &table,
                1..=1,
                0..=0,
                "乙\t已核对\t多列\r\n丙\t待定\ta|b",
            )
            .unwrap();
            assert_eq!(&grid[caret..][.."乙".len()], "乙");
            assert_eq!(
                copy_cells(DEFAULT, &grid, rows.clone(), cols.clone()).unwrap(),
                "乙\t已核对\t多列\n丙\t待定\ta\\|b"
            );
            assert_eq!(grid.matches(eol).count(), 3, "{grid:?}");
            assert!(
                grid.lines()
                    .skip(1)
                    .all(|row| row.starts_with(&format!("{prefix}|"))),
                "{grid:?}"
            );
            let (cleared, pos) = clear_cells(DEFAULT, &grid, rows, cols).unwrap();
            assert_eq!(cell_at(DEFAULT, &cleared, pos), Some((1, 0)));
            assert_eq!(copy_row(DEFAULT, &cleared, 2).unwrap(), "\t\t");
            let (shorter, _) = change_at(DEFAULT, &cleared, 1, 2, Change::DeleteColumn).unwrap();
            let (shorter, _) = change_at(DEFAULT, &shorter, 2, 0, Change::DeleteRow).unwrap();
            assert_eq!(shorter, table.replace("| a | b |", "|  |  |"));
        }
    }
}

#[test]
fn unicode_space_is_cell_content_across_clipboard_and_destructive_edits() {
    for value in ["　", "\u{a0}", "\u{202f}", "　字\u{a0}"] {
        let text = format!("A | B | C\n--- | --- | ---\n前 | {value} | 尾");
        let bounds = cell_content_bounds(DEFAULT, &text, 1, 1).unwrap();
        assert_eq!(&text[bounds], value);
        assert_eq!(
            copy_cells(DEFAULT, &text, 1..=1, 1..=1).as_deref(),
            Some(value)
        );
        let cleared = clear_cells(DEFAULT, &text, 1..=1, 1..=1).unwrap().0;
        assert_eq!(cleared, text.replace(value, ""));
        let restored = paste_tsv(DEFAULT, &cleared, 1..=1, 1..=1, value).unwrap().0;
        assert_eq!(restored, text);
    }
}

#[test]
fn navigation_skips_only_the_second_line_when_cells_contain_dashes() {
    let text = "| --- | --- |\r\n> | --- | --- |\r\n> | --- | --- |\r\n> | 甲 | 乙 |";
    let opts = Default::default();
    let start = text.find("---").unwrap();
    let body = text.rfind("> | --- | --- |").unwrap() + "> | ".len();
    let last = text.find('甲').unwrap();
    assert_eq!(
        step(opts, text, start, Step::Down).unwrap().select.start,
        body
    );
    assert_eq!(
        step(opts, text, body, Step::Down).unwrap().select.start,
        last
    );
    assert_eq!(
        step(opts, text, last, Step::Previous).unwrap().select.start,
        body + "--- | ".len()
    );
}

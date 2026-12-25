//! `diff_view` 模块的测试：两侧各自排列的显示行、滚动位置与显示行的换算、长段折叠与展开、
//! 逐词标记，以及重新比较后沿用的状态。

use super::*;

fn view(old: &str, new: &str) -> DiffView {
    let language = plinth_syntax::detect("a.rs");
    DiffView::new(
        DiffSide::new("old", old, None, language),
        DiffSide::new("new", new, None, language),
    )
}

fn numbered(n: usize) -> String {
    (0..n).map(|i| format!("line {i}\n")).collect()
}

fn line(line: usize, hunk: Option<usize>) -> SideRow {
    SideRow::Line {
        line,
        hunk,
        part: 0,
    }
}

#[test]
#[allow(
    clippy::single_range_in_vec_init,
    reason = "test fixture uses a single-element Range array"
)]
fn each_side_lists_its_own_lines_without_padding() {
    let v = view("a\nb\nc\n", "a\nB\nX\nc\n");
    assert_eq!(
        v.rows[LEFT],
        [line(0, None), line(1, Some(0)), line(2, None)]
    );
    assert_eq!(
        v.rows[RIGHT],
        [
            line(0, None),
            line(1, Some(0)),
            line(2, Some(0)),
            line(3, None)
        ]
    );
    assert_eq!(v.hunk_rows, [vec![1..2], vec![1..3]]);
    assert_eq!(v.stats(), (2, 1));
    // 纯删除：右侧是插入位置上的空区间。
    let v = view("a\nb\nc\n", "a\nc\n");
    assert_eq!(v.hunk_rows, [vec![1..2], vec![1..1]]);
}

#[test]
fn editing_the_right_side_rediffs_and_maps_lines() {
    let old = numbered(40);
    let mut v = view(&old, &old.replace("line 20\n", "line twenty\n"));
    assert_eq!(v.hunks.len(), 1);
    // 右侧第 2 行位于开头的折叠内，展开后才显示。
    assert!(matches!(
        v.rows[RIGHT][v.row_of_new(2)],
        SideRow::Fold { .. }
    ));
    v.reveal_line(RIGHT, 2);
    assert_eq!(v.line_at(RIGHT, v.row_of_new(2)), Some(2));

    // 还原后两侧相同。
    v.set_new_text(Rope::from_str(&old));
    assert!(v.is_identical());
    // 修改另一处。
    v.set_new_text(Rope::from_str(&old.replace("line 3\n", "line three\n")));
    assert_eq!(v.hunks.len(), 1);
    assert_eq!(v.hunks[0].new, 3..4);
    assert_eq!(v.old_lines(0), "line 3\n");
}

#[test]
fn the_unified_layout_lists_old_rows_before_new_rows() {
    let old = "same\nold 1\nold 2\nsame\ngone\nsame\n";
    let new = "same\nnew 1\nsame\nsame\nadded\n";
    let mut v = view(old, new);
    v.set_unified(true);
    assert!(v.is_unified());
    let rows: Vec<_> = (0..v.scroll_rows())
        .map(|i| v.unified_row(i).unwrap())
        .collect();
    assert_eq!(v.unified_row(rows.len()), None);
    // 每一行只出现一次，两侧各自按顺序排列；改动中左侧的行排在右侧的行之前。
    for side in [LEFT, RIGHT] {
        let of_side: Vec<_> = rows.iter().filter(|r| r.0 == side).map(|r| r.1).collect();
        assert!(of_side.windows(2).all(|w| w[0] < w[1]), "{of_side:?}");
    }
    let first = &v.hunk_rows;
    let at = v.hunk_pos(0) as usize;
    let old_rows = first[LEFT][0].len();
    assert_eq!(rows[at], (LEFT, first[LEFT][0].start));
    assert_eq!(rows[at + old_rows], (RIGHT, first[RIGHT][0].start));
    // 未改动的行计入右侧，只显示一次：总行数为右侧的行数加上左侧改动中的行数。
    let changed: usize = first[LEFT].iter().map(|r| r.len()).sum();
    assert_eq!(rows.len(), v.rows[RIGHT].len() + changed);

    // 滚动位置与显示行可以互相换算。
    let map = v.unified_map();
    for (index, &(side, row)) in rows.iter().enumerate() {
        assert_eq!(v.pos_of(side, row as f64), index as f64, "{side} {row}");
        assert_eq!(map.pos_of(side, row as f64), index as f64, "{side} {row}");
        assert_eq!(v.row_at(side, index as f64), row as f64, "{side} {row}");
        assert_eq!(v.row_under(side, 0.0, 10.0, index as f64), row);
    }

    // 切换回并排显示后排列恢复原状。
    let side_by_side = view(old, new);
    v.set_unified(false);
    assert_eq!(v.scroll_rows(), side_by_side.scroll_rows());
    assert_eq!(v.rows, side_by_side.rows);
}

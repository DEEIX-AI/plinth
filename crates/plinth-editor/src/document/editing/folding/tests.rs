//! 折叠的测试：折叠状态随修改移动、显示行换算、按行筛选、自动换行的断行与追加。

use super::*;
use crate::scopes::line_breaks;
use crate::{Command, DocumentId};

const PY: &str = "\
class A:
    def f(self):
        if x:
            a()
        return 1

    def g(self):
        pass
x = 1
";

fn doc(text: &str) -> Document {
    let mut doc = Document::from_text(DocumentId(1), text);
    doc.set_language("a.py");
    doc
}

fn put(doc: &mut Document, line: usize) {
    let pos = doc.text().line_start(line);
    doc.selection = Selection::point(pos);
}

fn collapsed(doc: &Document) -> Vec<(usize, usize)> {
    doc.folds().iter().map(|f| (f.start, f.end)).collect()
}

#[test]
fn filtering_shows_only_the_given_lines() {
    let mut d = doc("a\nb\nc\nd\ne\nf\n");
    // 第 0 行也可以被隐藏，此时光标移到第一个显示的行上。
    assert!(d.filter_lines(Some(&[2, 4]), usize::MAX));
    assert_eq!(d.folds().hidden, [(0, 1), (3, 3), (5, 6)]);
    assert!(d.folds().is_filtered());
    assert_eq!(d.row_count(), 2);
    assert_eq!((d.line_of_row(0), d.line_of_row(1)), (2, 4));
    assert_eq!(
        (d.row_of(0), d.row_of(2), d.row_of(3), d.row_of(4)),
        (0, 0, 0, 1)
    );
    assert_eq!(d.text().line_of(d.selection.head), 2);

    // 上下移动只经过显示的行。
    d.execute(Command::MoveDown { extend: false }, 10, 4);
    assert_eq!(d.text().line_of(d.selection.head), 4);

    // 与折叠块合并计算。
    let mut d = doc("fn a() {\n    x\n    y\n}\nz\n");
    d.run_fold(FoldCommand::FoldAll, 4);
    d.filter_lines(Some(&[0, 4]), usize::MAX);
    assert_eq!(d.row_count(), 2);
    assert_eq!(d.folds().iter().count(), 1, "折起来的块还在");

    // 尚未搜索到的行仍然显示；没有任何匹配时保留最后一行。
    let mut d = doc("a\nb\nc\nd");
    d.filter_lines(Some(&[0]), 2);
    assert_eq!(d.row_count(), 3);
    d.filter_lines(Some(&[]), usize::MAX);
    assert_eq!(d.row_count(), 1);

    // 修改文本后取消筛选（待重新搜索完成后再筛选）；取消筛选后所有行都显示。
    d.filter_lines(Some(&[0]), usize::MAX);
    d.selection = Selection::point(0);
    d.execute(Command::Insert("x".into()), 10, 4);
    assert!(!d.folds().is_filtered());
    d.filter_lines(Some(&[0]), usize::MAX);
    d.filter_lines(None, usize::MAX);
    assert!(d.folds().is_empty());

    // 文件只有一行且没有匹配时该行仍然显示：行数相减不能得到负数。
    for text in ["abc", ""] {
        let mut d = doc(text);
        d.filter_lines(Some(&[]), usize::MAX);
        assert!(!d.folds().is_hidden(0));
        assert_eq!(d.row_count(), 1);
    }
}

#[test]
fn rows_skip_folded_lines() {
    let mut d = doc(PY);
    put(&mut d, 2);
    assert!(d.run_fold(FoldCommand::Fold, 4));
    // 光标在 `if` 所在的行：折叠 `if` 块。
    assert_eq!(collapsed(&d), [(2, 3)]);
    assert_eq!((d.row_of(4), d.line_of_row(3)), (3, 4));
    // 再次折叠时折叠外层的块；不显示的行合并为一段。
    d.run_fold(FoldCommand::Fold, 4);
    assert_eq!(collapsed(&d), [(1, 4), (2, 3)]);
    assert_eq!(d.folds().hidden, [(2, 4)]);
    // 光标所在的 `if` 行被隐藏：光标移到 `def` 行的行尾。
    assert_eq!(d.selection, Selection::point(d.text().line_end(1)));
    assert_eq!(d.row_count(), PY.lines().count() + 1 - 3);
    assert_eq!(d.row_of(3), 1);
    assert_eq!(d.line_of_row(2), 5);
    assert_eq!(d.folds().segments(0, 4, 10), [0..2, 5..7]);
    assert_eq!(d.folds().segments(1, 100, 10), [1..2, 5..10]);

    // 展开外层的块，内层的块仍保持折叠。
    d.run_fold(FoldCommand::Unfold, 4);
    assert_eq!(collapsed(&d), [(2, 3)]);
    d.run_fold(FoldCommand::UnfoldAll, 4);
    assert!(d.folds().is_empty());
}

#[test]
fn edits_move_folds_and_crossing_edits_unfold() {
    let mut d = doc(PY);
    d.toggle_fold_at(6, 4);
    assert_eq!(collapsed(&d), [(6, 7)]);

    // 在上方插入一行：折叠块随之下移。
    put(&mut d, 0);
    d.execute(Command::Insert("# top\n".into()), 10, 4);
    assert_eq!(collapsed(&d), [(7, 8)]);
    // 在块第一行的行尾输入：仍保持折叠。
    d.selection = Selection::point(d.text().line_end(7));
    d.execute(Command::Insert(" # ok".into()), 10, 4);
    assert_eq!(collapsed(&d), [(7, 8)]);
    // 撤销时折叠块同样随之移动。
    d.execute(Command::Undo, 10, 4);
    d.execute(Command::Undo, 10, 4);
    assert_eq!(collapsed(&d), [(6, 7)]);
    assert_eq!(d.text_range(0, 1000).unwrap(), PY);

    // 在块第一行的行首退格，与上一行合并：仍保持折叠，块随之上移一行。
    let head = d.text().line_start(6);
    d.selection = Selection::point(head);
    d.execute(Command::Backspace { word: false }, 10, 4);
    assert_eq!(collapsed(&d), [(5, 6)]);
    d.execute(Command::Undo, 10, 4);
    assert_eq!(collapsed(&d), [(6, 7)]);

    // 在块第一行的行尾删除换行符：与块内的下一行合并，块展开，块内的行重新显示。
    d.selection = Selection::point(d.text().line_end(6));
    let rows = d.row_count();
    d.execute(Command::Delete { word: false }, 10, 4);
    assert!(d.folds().is_empty());
    assert_eq!(
        d.row_count(),
        d.text().line_count(),
        "没有折起来的块了，每行都显示"
    );
    assert!(d.row_count() >= rows);
    for line in 0..d.text().line_count() {
        assert!(!d.folds().is_hidden(line), "第 {line} 行还藏着");
    }
    d.execute(Command::Undo, 10, 4);

    // 修改折叠块内部的行（全部替换、格式化）：仍保持折叠，块的末尾随之移动。
    d.toggle_fold_at(1, 4);
    let inside = d.text().line_start(3);
    d.selection = Selection::new(inside, inside + 12);
    d.apply(plinth_core::edit::Transaction::new(
        vec![plinth_core::edit::Change {
            start: inside,
            removed: d.text().substring(inside, inside + 12),
            inserted: "            a()\n            b()".into(),
        }],
        d.selection,
        Selection::point(0),
        plinth_core::edit::EditKind::Other,
    ));
    assert_eq!(collapsed(&d), [(1, 5)]);
}

#[test]
fn wrapping_maps_rows_with_folds_and_follows_edits() {
    // 宽 10 个显示列：第 1 行断成「aaaa bbbb 」「cccc dddd 」「eeee」三段，其他行不断。
    let mut d = doc("a\naaaa bbbb cccc dddd eeee\nb\nc\n");
    assert!(d.ensure_wrap(Some(10), 4));
    assert_eq!((d.rows_of(1), d.row_count()), (3, 7));
    assert_eq!((d.row_of(1), d.row_of(2)), (1, 4));
    assert_eq!(d.line_and_part(2), (1, 1));
    assert_eq!(d.line_and_part(4), (2, 0));
    // 段的起点属于其后的一段。
    let start = d.text().line_start(1);
    assert_eq!(d.row_at(start + 10), 2);
    assert_eq!(d.pos_in_row(2, 0, 4), start + 10);

    // 在被断开的行之前加一行：被断开的行随之下移。
    d.selection = Selection::point(0);
    d.execute(Command::Insert("x\n".into()), 10, 4);
    assert_eq!((d.rows_of(2), d.row_count()), (3, 8));
    // 输入只重算受影响的行，并同步记录版本：下一帧 `ensure_wrap` 不会整体重算。
    assert_eq!(d.folds().wrap().map(|w| w.revision), Some(d.revision));
    // 把被断开的行改短：该行不再断开。
    let line = d.text().line_start(2);
    d.selection = Selection::new(line + 4, d.text().line_end(2));
    d.execute(Command::Backspace { word: false }, 10, 4);
    assert_eq!((d.rows_of(2), d.row_count()), (1, 6));
    // 把一个短行改长：记录随之更新，按记录直接返回的断行与逐字符重新计算的结果相同。
    d.selection = Selection::point(d.text().line_end(3));
    d.execute(Command::Insert(" cccc dddd eeee".into()), 10, 4);
    for line in 0..d.text().line_count() {
        assert_eq!(
            d.line_breaks(line),
            line_breaks(d.text(), line, 10, 4, MAX_LINE_CHARS, false)
        );
        assert_eq!(d.line_breaks(line).rows(), d.rows_of(line));
    }
    assert!(d.rows_of(3) > 1);

    // 与折叠同时使用：被折叠的行不占显示行，被断开的行仍额外占用显示行。
    let mut d = doc("class A:\n    def f(self): return the_longest_value_here\n    x = 1\ny = 2\n");
    d.ensure_wrap(Some(20), 4);
    let (wrapped, inner) = (d.row_count(), d.rows_of(1));
    assert!(inner > 1);
    d.selection = Selection::point(0);
    d.run_fold(FoldCommand::Fold, 4);
    assert_eq!(d.row_count(), wrapped - inner - 1);
    assert_eq!(d.line_of_row(1), 3);
    // 关闭自动换行。
    assert!(!d.ensure_wrap(None, 4));
    assert_eq!(d.row_count(), 3);
}

#[test]
fn uniform_wrapping_keeps_a_compact_index_across_edits_and_filters() {
    let line = "aaaa bbbb cccc dddd eeee\n";
    let mut d = doc(&line.repeat(4096));
    d.ensure_wrap(Some(10), 4);
    assert_eq!(d.row_count(), 4096 * 3 + 1);
    assert_eq!(d.folds().wrapped.len(), 1);
    assert_eq!(d.folds().wrap().unwrap().extra.len(), 1);
    for i in [0, 1, 2048, 4095] {
        assert_eq!(d.row_of(i), i * 3);
        assert_eq!(d.line_and_part(i * 3 + 2), (i, 2));
    }
    put(&mut d, 2048);
    d.execute(Command::Insert("x\n".into()), 10, 4);
    assert_eq!(d.line_and_part(6144), (2048, 0));
    assert_eq!(d.line_and_part(6145), (2049, 0));
    assert_eq!(d.rows_of(2048), 1);
    assert_eq!(d.row_count(), 4096 * 3 + 2);
    d.execute(Command::Undo, 10, 4);
    assert_eq!(d.line_and_part(6145), (2048, 1));
    assert_eq!(d.row_count(), 4096 * 3 + 1);
    assert!(d.filter_lines(Some(&[0, 1, 2048, 2049, 4095]), usize::MAX));
    assert_eq!(d.row_count(), 15);
    assert_eq!(d.line_and_part(8), (2048, 2));
    assert_eq!(d.row_of(4095), 12);
}

#[test]
fn wrap_run_edits_keep_the_same_offsets_as_fresh_layout() {
    let line = "aaaa bbbb cccc dddd eeee\n";
    let mut d = doc(&line.repeat(64));
    d.ensure_wrap(Some(10), 4);
    let mut rng = 42_u32;
    for step in 0..100 {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        let count = d.text().line_count();
        let from = (rng as usize) % count;
        let to = (from + (step % 4)).min(count - 1);
        d.selection = Selection::new(d.text().line_start(from), d.text().line_start(to));
        let input = [
            line,
            "short\n",
            "extra extra extra extra extra extra\n",
            "abc",
            "\n",
            "x\ny\nz\n",
        ][step % 6];
        d.execute(Command::Insert(input.into()), 10, 4);
        let mut fresh = doc(&d.text().substring(0, d.text().end_pos()));
        fresh.ensure_wrap(Some(10), 4);
        assert_eq!(d.row_count(), fresh.row_count(), "step {step}");
        for i in 0..d.text().line_count() {
            assert_eq!(d.row_of(i), fresh.row_of(i), "line {i}, step {step}");
            assert_eq!(d.rows_of(i), fresh.rows_of(i));
        }
        for row in 0..d.row_count() {
            assert_eq!(
                d.line_and_part(row),
                fresh.line_and_part(row),
                "row {row}, step {step}"
            );
        }
    }
}

#[test]
fn repeated_lines_match_independent_wrapping_and_long_row_indexes() {
    let text = [
        "- [x] 列表和 emoji 👩‍💻\t完成\r\n".repeat(7),
        "短\n".to_owned(),
        "中".repeat(500) + "\n",
        "中".repeat(500) + "\n",
        "a    bb cc d dd e\n".repeat(3),
        "a    bb cc d  de \n".repeat(3),
        " abc ".repeat(900),
    ]
    .concat();
    let d = doc(&text);
    let limits = Limits {
        base: usize::MAX,
        whole: None,
    };
    for markdown in [false, true] {
        for width in [2, 7, 18, 120] {
            let lines = 0..d.text().line_count();
            let rows = wrapped_lines(d.text(), lines.clone(), width, 4, limits, markdown);
            let mut expected = WrapRows::default();
            for line in lines {
                let (breaks, len) = measure_line(d.text(), line, width, 4, usize::MAX, markdown);
                expected.push(line, len, &breaks, true);
            }
            assert_eq!(rows, expected, "width={width}, markdown={markdown}");
        }
    }
}

#[test]
fn borrowed_line_breaks_match_the_document_for_selection_text_and_minimap() {
    let mut d = doc("短行\r\n- [ ] 这是一个\t列表 👋🏽 末尾\r\n\ttext  wrapped again\n");
    for language in ["a.py", "a.md"] {
        d.set_language(language);
        for width in [None, Some(3), Some(14), Some(80)] {
            d.ensure_wrap(width, 4);
            for line in 0..d.text().line_count() {
                let content = d.text().line_content(line);
                let chars = content.slice().chars().collect::<Vec<_>>();
                assert_eq!(d.line_breaks_for_chars(line, &chars), d.line_breaks(line));
            }
        }
    }
}

#[test]
fn line_fit_bound_preserves_split_lines_tabs_and_unicode() {
    use ropey::Rope;
    let split = Rope::from_str(&"x".repeat(2048));
    assert!(split.chunks().count() > 1);
    assert!(!all_lines_fit(&split, 2047, 4));
    assert!(all_lines_fit(&split, 2048, 4));
    let lines = Rope::from_str(&"abcd\n\t\n字\n\r\n".repeat(1000));
    assert!(all_lines_fit(&lines, 4, 4));
    assert!(!all_lines_fit(&Rope::from_str("abc\n\t\n"), 3, 4));
    assert!(!all_lines_fit(&Rope::from_str("a\nb\n字字"), 3, 4));

    let mut d = doc("aaaa\nbbbb\ncccc");
    assert!(d.ensure_wrap(Some(4), 4));
    assert_eq!(d.row_count(), 3);
    d.selection = Selection::point(0);
    d.execute(Command::Insert("x".into()), 10, 4);
    assert_eq!(d.row_count(), 4);
    assert!(d.ensure_wrap(Some(5), 4));
    assert_eq!(d.row_count(), 3);
}

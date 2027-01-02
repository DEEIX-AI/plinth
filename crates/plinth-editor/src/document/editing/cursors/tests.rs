//! 多光标与列选择的测试：各命令在每个选区上执行、选区随修改移动、光标撤销与重做。

use super::*;
use crate::DocumentId;

/// 创建内容为 `text` 的 Python 文档（4 空格缩进、`#` 注释），光标放在 `cursors` 各处，
/// 最后一个为主光标。
fn doc(text: &str, cursors: &[usize]) -> Document {
    let mut doc = Document::from_text(DocumentId(1), text);
    doc.set_language("a.py");
    let all = cursors.iter().map(|&p| Selection::point(p)).collect();
    doc.set_selections(all, cursors.len() - 1);
    doc
}

fn text(doc: &Document) -> String {
    doc.text_range(0, usize::MAX).unwrap()
}

fn run(doc: &mut Document, command: Command) {
    doc.execute(command, 10, 4);
}

fn heads(doc: &Document) -> Vec<usize> {
    doc.selections().0.iter().map(|s| s.head).collect()
}

#[test]
fn typing_and_deleting_at_every_cursor_is_one_undo_step() {
    let mut d = doc("ab\nab\nab", &[1, 4, 7]);
    for c in ["x", "y"] {
        run(&mut d, Command::Insert(c.into()));
    }
    assert_eq!(text(&d), "axyb\naxyb\naxyb");
    assert_eq!(heads(&d), [3, 8, 13]);
    // 主光标仍是最后添加的那个。
    assert_eq!(d.selection, Selection::point(13));

    run(&mut d, Command::Backspace { word: false });
    run(&mut d, Command::Delete { word: false });
    assert_eq!(text(&d), "ax\nax\nax");

    // 连续键入合成一个撤销单元；退格、删除各是一个。撤销后光标也回到各自的位置。
    run(&mut d, Command::Undo);
    run(&mut d, Command::Undo);
    assert_eq!(text(&d), "axyb\naxyb\naxyb");
    run(&mut d, Command::Undo);
    assert_eq!(text(&d), "ab\nab\nab");
    assert_eq!(heads(&d), [1, 4, 7]);
    assert!(!d.is_dirty());
    run(&mut d, Command::Redo);
    assert_eq!(text(&d), "axyb\naxyb\naxyb");
    assert_eq!(heads(&d), [3, 8, 13]);
}

#[test]
fn paste_spreads_lines_when_the_counts_match() {
    let mut d = doc("a\nb\nc", &[1, 3, 5]);
    run(&mut d, Command::Paste("1\n2\n3".into()));
    assert_eq!(text(&d), "a1\nb2\nc3");

    // 行数不同时，每个光标都粘贴整段。
    let mut d = doc("a\nb", &[1, 3]);
    run(&mut d, Command::Paste("xy".into()));
    assert_eq!(text(&d), "axy\nbxy");
    run(&mut d, Command::Undo);
    assert_eq!(text(&d), "a\nb");

    // 整行粘贴：每个光标所在行的上方各插入一行。
    let mut d = doc("a\nb", &[0, 2]);
    run(&mut d, Command::InsertLinesAbove("1\n2\n".into()));
    assert_eq!(text(&d), "1\na\n2\nb");
}

#[test]
fn mixed_script_word_selection_and_deletion_share_edges() {
    let source = "我在用Plinth写作，也用Plinth阅读。Plinth2 _Plinth Plinth_var";
    let mut d = doc(source, &[5]);
    d.set_language("note.md");
    let selected = vec![Selection::new(3, 9), Selection::new(14, 20)];
    assert_eq!(movement::word_at(d.text(), 5), (3, 9));
    assert_eq!(d.select_all_occurrences(), Ok(2));
    assert_eq!(d.selections().0, selected);
    run(&mut d, Command::Insert("Rust".into()));
    assert_eq!(text(&d), source.replacen("Plinth", "Rust", 2));
    run(&mut d, Command::Undo);
    assert_eq!(text(&d), source);
    assert_eq!(d.selections().0, selected);

    let mut d = doc(source, &[3]);
    run(
        &mut d,
        Command::MoveRight {
            word: true,
            extend: false,
        },
    );
    assert_eq!(d.selection, Selection::point(9));
    run(&mut d, Command::Backspace { word: true });
    assert_eq!(text(&d), source.replacen("Plinth", "", 1));
    run(&mut d, Command::Undo);
    assert_eq!(d.selection, Selection::point(9));
    run(
        &mut d,
        Command::MoveLeft {
            word: true,
            extend: false,
        },
    );
    assert_eq!(d.selection, Selection::point(3));
    assert_eq!(d.add_next_occurrence(), Ok(true));
    assert_eq!(d.add_next_occurrence(), Ok(true));
    assert_eq!(d.selections().0, selected);
    assert_eq!(d.add_next_occurrence(), Ok(false));
}

#[test]
fn next_occurrence_selects_the_word_then_each_match() {
    let mut d = doc("foo bar foo foobar\nfoo", &[1]);
    assert_eq!(d.add_next_occurrence(), Ok(true));
    assert_eq!(d.selection, Selection::new(0, 3));
    assert_eq!(d.add_next_occurrence(), Ok(true));
    // 从光标处选中的词按全字匹配：跳过 `foobar`。
    assert_eq!(d.add_next_occurrence(), Ok(true));
    assert_eq!(d.selection, Selection::new(19, 22));
    assert_eq!(d.add_next_occurrence(), Ok(false));
    assert_eq!(d.selections().0.len(), 3);
    run(&mut d, Command::Insert("baz".into()));
    assert_eq!(text(&d), "baz bar baz foobar\nbaz");

    // 跳过当前这一处：去掉主选区，选中下一处。
    let mut d = doc("a1 a2 a1 a1", &[0]);
    d.selection = Selection::new(0, 2);
    assert_eq!(d.skip_to_next_occurrence(), Ok(true));
    assert_eq!(d.selections().0, vec![Selection::new(6, 8)]);
    assert_eq!(d.add_next_occurrence(), Ok(true));
    assert_eq!(d.skip_to_next_occurrence(), Ok(true));
    assert_eq!(
        d.selections().0,
        vec![Selection::new(0, 2), Selection::new(6, 8)]
    );

    // 手动选中的文字不限全字，到末尾后从头继续查找。
    let mut d = doc("ab xab ab", &[0]);
    d.selection = Selection::new(7, 9);
    assert_eq!(d.add_next_occurrence(), Ok(true));
    assert_eq!(d.selection, Selection::new(0, 2));
    assert_eq!(d.add_next_occurrence(), Ok(true));
    assert_eq!(d.selection, Selection::new(4, 6));
}

#[test]
fn positions_match_mapping_every_selection_through_every_change() {
    // 伪随机：每个选区上各一两处修改，可能删到、插到相邻选区的边上；覆盖从前往后与
    // 从后往前两种处理顺序，结果与逐个映射全部选区的结果比较。
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound.max(1) as u64) as usize
    };
    for round in 0..200 {
        let forward = round % 4 == 0;
        let mut all = Vec::new();
        let mut pos = 0;
        for _ in 0..1 + next(12) {
            pos += 1 + next(4);
            let len = next(3);
            all.push(if next(2) == 0 {
                Selection::new(pos, pos + len)
            } else {
                Selection::new(pos + len, pos)
            });
            pos += len;
        }
        let mut expected = all.clone();
        let mut positions = Positions::new(all.clone(), forward);
        let order: Vec<usize> = if forward {
            (0..expected.len()).collect()
        } else {
            (0..expected.len()).rev().collect()
        };
        for i in order {
            let lo = if i > 0 { expected[i - 1].to() } else { 0 };
            let hi = match expected.get(i + 1) {
                Some(s) => s.from().max(lo),
                None => expected[i].to() + 3,
            };
            let mut changes = Vec::new();
            for _ in 0..1 + next(2) {
                let start = lo + next(hi - lo + 1);
                let removed = next(hi.saturating_sub(start) + 1);
                changes.push(Change {
                    start,
                    removed: "r".repeat(removed),
                    inserted: "i".repeat(next(4)),
                });
            }
            for s in &mut expected {
                *s = shift_selection(*s, &changes);
            }
            let transaction = Transaction::new(changes, all[i], expected[i], EditKind::Other);
            positions.apply(i..i + 1, &Command::Newline, &transaction);
        }
        assert_eq!(positions.finish(), expected, "round {round}");
    }
}

#[test]
fn byte_matches_are_found_across_rope_chunks() {
    // 足够长，ropey 会分成很多块；有多字节字符，块的边界落在各种位置。
    let unit = "ab中文aab_x\n";
    let text = unit.repeat(2000);
    let rope = ropey::Rope::from_str(&text);
    assert!(rope.chunks().count() > 10);
    for needle in ["a", "ab", "中文a", "aab_x\nab", &unit.repeat(3)] {
        for from in [0, 1, 777, text.len() / 2] {
            let want: Vec<usize> =
                memchr::memmem::find_iter(&text.as_bytes()[from..], needle.as_bytes())
                    .map(|at| from + at)
                    .collect();
            let mut got = Vec::new();
            super::each_byte_match(&rope, needle.as_bytes(), from, |at| {
                got.push(at);
                true
            });
            assert_eq!(got, want, "{needle:?} from {from}");
        }
    }
}

#[test]
fn markdown_byte_steps_replay_multicursor_edits_and_history() {
    let initial = "甲\r\n乙\r\n丙";
    let insert = "👩‍💻e\u{301}";
    let mut d = doc(initial, &[1, 4, 7]);
    let mut replay = initial.to_owned();
    for (command, replacement) in [
        (Command::Insert(insert.into()), insert),
        (Command::Undo, ""),
        (Command::Redo, insert),
    ] {
        let rev = d.revision;
        run(&mut d, command);
        // 多光标编辑及其撤销、重做都不提供单一包络。装饰层仍须能按顺序映射每一处改动。
        assert!(d.byte_edit_since(rev).is_none());
        let steps = d.byte_changes_since(rev).unwrap();
        assert_eq!(steps.len(), 3);
        for (start, old_len, new_len) in steps {
            assert_eq!(new_len, replacement.len());
            let range = start..start + old_len;
            assert_eq!(
                &replay[range.clone()],
                if replacement.is_empty() { insert } else { "" }
            );
            replay.replace_range(range, replacement);
        }
        assert_eq!(replay, text(&d));
    }
}

#[test]
fn markdown_byte_edit_single_step_history_uses_the_same_log_as_typing() {
    let mut d = doc("甲\r\n\r\n乙", &[3]);
    let mut versions = Vec::new();
    for command in [Command::Insert("潮🌊".into()), Command::Undo, Command::Redo] {
        versions.push((d.revision, text(&d)));
        run(&mut d, command);
        let current = text(&d);
        for (rev, before) in &versions {
            let (old, new) = d.byte_edit_since(*rev).unwrap();
            let mut replay = before.clone();
            replay.replace_range(old, &current[new]);
            assert_eq!(replay, current);
        }
    }
}

#[test]
fn markdown_byte_edit_envelope_reconstructs_each_revision() {
    let initial = "头\r\n**粗体** 尾";
    let mut d = doc(initial, &[5]);
    let mut snapshots = Vec::new();
    // 在上一次新增的区域之中、之前、之后分别编辑。
    for (head, value) in [(5, "👩‍💻"), (6, "中"), (1, "e\u{301}"), (14, "🎵")] {
        snapshots.push((d.revision, text(&d)));
        d.selection = Selection::point(head);
        run(&mut d, Command::Insert(value.into()));
        let current = text(&d);
        for (rev, before) in &snapshots {
            let (old, new) = d.byte_edit_since(*rev).unwrap();
            assert_eq!(old.start, new.start);
            let mut replay = before.clone();
            replay.replace_range(old, &current[new]);
            assert_eq!(replay, current, "revision={rev}");
        }
    }
}

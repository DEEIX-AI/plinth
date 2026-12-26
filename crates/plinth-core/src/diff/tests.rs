//! `diff` 模块的测试：逐行差分的应用、位置映射、行改动报告与按块套用。

use super::*;
use crate::text::EditBuffer;
use ropey::Rope;
use std::ops::Range;

fn map_position(changes: &[Change], pos: usize) -> usize {
    map_positions(changes, &[pos])[0]
}

fn apply(old: &str, changes: &[Change]) -> String {
    let mut rope = Rope::from_str(old);
    for change in changes {
        rope.replace(
            change.start,
            change.removed.chars().count(),
            &change.inserted,
        );
    }
    rope.to_string()
}

/// xorshift 伪随机数发生器，固定种子使测试结果可复现。
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

#[test]
fn changes_cover_only_the_lines_that_differ() {
    assert!(line_changes("a\nb\n", "a\nb\n").is_empty());

    let changes = line_changes("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n");
    assert_eq!(
        changes,
        [
            Change {
                start: 8,
                removed: String::new(),
                inserted: "e\n".into(),
            },
            Change {
                start: 2,
                removed: "b\n".into(),
                inserted: "B\n".into(),
            },
        ]
    );
    assert_eq!(apply("a\nb\nc\nd\n", &changes), "a\nB\nc\nd\ne\n");

    // 覆盖的边界：只多出末尾换行、全部删除、从空文本开始、中文按字符计位置、CRLF、单独的 CR。
    for (old, new) in [
        ("a\nb", "a\nb\n"),
        ("x\ny\n", ""),
        ("", "fn main() {}\n"),
        ("中文\n一\n二\n", "中文\n一\n三\n"),
        ("a\r\nb\r\n", "a\r\nc\r\n"),
        ("a\rb\rc\r", "a\rB\rc\r"),
    ] {
        let changes = line_changes(old, new);
        assert_eq!(apply(old, &changes), new, "{old:?} → {new:?}");
    }
    let changes = line_changes("中文\n一\n二\n", "中文\n一\n三\n");
    assert_eq!(changes[0].start, 5);
    // 单独的 `\r` 也算换行，只替换中间一行。
    assert_eq!(line_changes("a\rb\rc\r", "a\rB\rc\r")[0].removed, "b\r");
}

#[test]
fn random_texts_round_trip() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let words = ["fn", "x", "    ", "}", "", "let a = 1;", "\t", "中"];
    let text = |rng: &mut Rng| -> String {
        (0..rng.below(30))
            .map(|_| format!("{}\n", words[rng.below(words.len())]))
            .collect()
    };
    for _ in 0..500 {
        let (old, new) = (text(&mut rng), text(&mut rng));
        let changes = line_changes(&old, &new);
        assert_eq!(apply(&old, &changes), new, "{old:?} → {new:?}");
        // 修改按从后往前的顺序排列，前后两处互不重叠。
        for pair in changes.windows(2) {
            assert!(pair[1].start + pair[1].removed.chars().count() <= pair[0].start);
        }
    }
}

#[test]
fn positions_follow_the_text_they_were_on() {
    let old = "fn a() {\n  let x = 1;\n  call(x)\n}\nfn b() {}\n";
    let new = "fn a() {\n    let x = 1;\n    call(x);\n}\nfn b() {}\n";
    let changes = line_changes(old, new);
    let at = |text: &str, needle: &str| text.find(needle).unwrap();
    let map = |pos| map_position(&changes, pos);

    // 没改的行原样平移。
    assert_eq!(map(0), 0);
    assert_eq!(map(at(old, "fn b")), at(new, "fn b"));
    // 缩进变化后，光标仍在同一个字符之前；位于行首缩进内的光标移到该行首个字符之前。
    assert_eq!(map(at(old, "x = 1")), at(new, "x = 1"));
    assert_eq!(map(at(old, "  let")), at(new, "let"));
    // 行尾位置跟随该行最后一个字符，不会移到下一行。
    assert_eq!(map(at(old, "\n}")), at(new, ";\n}"));
    // 前面某行增加了一个字符（分号）后，后面各行的位置按增加量平移。
    assert_eq!(map(at(old, "}\nfn b")), at(new, "}\nfn b"));
}

/// 返回只跳过 `old`、`new` 所列行的 [`Pick`]。
fn skipping(old: &[usize], new: &[usize]) -> Pick {
    Pick::Lines(LineSet {
        old: old.iter().copied().collect(),
        new: new.iter().copied().collect(),
    })
}

/// 撤去选中的改动后，结果是旧文本加上没有选中的部分：整段与按行都与 [`pick_changes`] 互补；
/// 没有改动的行保持新文本中的换行符写法。
#[test]
fn drop_changes_keeps_only_the_unchosen_changes() {
    let old = "a\nb\nc\nz\ny\n";
    let new = "a\r\nB\r\nC\r\nD\r\nz\r\nY\r\n";
    let last = |o: &Range<usize>| o.start == 4;
    let drop = |pick: Pick| {
        drop_changes(old, new, true, |_, o| {
            if last(&o) { Pick::Skip } else { pick.clone() }
        })
    };
    assert_eq!(drop(Pick::Apply), "a\r\nb\nc\nz\r\nY\r\n");
    assert_eq!(drop(Pick::Skip), new);
    // 只提交了 c 的删除和 B 的加入：撤去它们，c 回来，B 去掉。
    assert_eq!(
        drop(skipping(&[0], &[1, 2])),
        "a\r\nc\nC\r\nD\r\nz\r\nY\r\n"
    );
}

#[test]
fn pick_changes_keeps_kept_lines_apart_at_the_end_of_the_file() {
    // 旧文本末尾没有换行符，保留它之后再接新行时需要补上。
    assert_eq!(
        pick_changes_with("a\nb", "a\nc\n", true, |_, _| skipping(&[0], &[])),
        "a\nb\nc\n"
    );
    assert_eq!(
        pick_changes_with("a\r\nb", "a\r\nc\r\n", true, |_, _| skipping(&[0], &[])),
        "a\r\nb\r\nc\r\n"
    );
    // 新文本末尾没有换行符，未加入最后一行时前面的行保持原样。
    assert_eq!(
        pick_changes_with("a\n", "a\nb\nc", true, |_, _| skipping(&[], &[1])),
        "a\nb\n"
    );
}

/// 提交版本为 `\r\n`（`core.autocrlf` 下按检出方向转换的结果）、工作区文件为 `\n` 时按块提交：
/// 只差换行符的行不成为改动，新增的一行可以单独选择，未选择的改动保留提交版本的内容。
#[test]
fn picking_ignores_line_ending_style() {
    let (head, disk) = ("a\r\nb\r\nc\r\n", "a\nB\nc\nd\n");
    assert_eq!(line_hunks(head, disk).len(), 2);
    let added = |_, old: Range<usize>| {
        if old.start == 3 {
            Pick::Apply
        } else {
            Pick::Skip
        }
    };
    assert_eq!(pick_changes(head, disk, added), "a\r\nb\r\nc\r\nd\n");
    assert_eq!(pick_changes(head, disk, |_, _| Pick::Skip), head);
}

#[test]
fn pick_changes_applies_only_the_chosen_changes() {
    let old = "a\nb\nc\nd\ne\n";
    let new = "a\nB\nc\nd\nx\ne\n";
    let (a, b) = (lines(old), lines(new));
    let hunks = line_hunks(old, new);
    let key = |h: &LineHunk| {
        hunk_key(
            a[h.old.clone()].iter().copied(),
            b[h.new.clone()].iter().copied(),
        )
    };
    let first = key(&hunks[0]);
    let only = |keep: bool| if keep { Pick::Apply } else { Pick::Skip };
    assert_eq!(
        pick_changes(old, new, |k, _| only(k == first)),
        "a\nB\nc\nd\ne\n"
    );
    assert_eq!(
        pick_changes(old, new, |k, _| only(k != first)),
        "a\nb\nc\nd\nx\ne\n"
    );
    assert_eq!(pick_changes(old, new, |_, _| Pick::Apply), new);
    assert_eq!(pick_changes(old, new, |_, _| Pick::Skip), old);
    // 按旧文本的行区间认：第二段在旧文本里是插在第 4 行的位置。
    assert_eq!(
        pick_changes(old, new, |_, o| only(o != (4..4))),
        "a\nB\nc\nd\ne\n"
    );
    // 插入与删除互换后是不同的改动，键也不同。
    assert_ne!(hunk_key(["a\n"], []), hunk_key([], ["a\n"]));
}

#[test]
fn merge3_handles_disjoint_identical_and_conflicting_edits() {
    let base = "p1\np2\np3\np4\np5\n";
    let ours = "p1-ours\np2\np3\np4\np5\n";
    let theirs = "p1\np2\np3\np4\np5-theirs\n";
    assert_eq!(
        merge3(base, ours, theirs),
        Merge3Result::Clean("p1-ours\np2\np3\np4\np5-theirs\n".to_owned())
    );

    // 两侧做出完全相同的修改应无冲突合并。
    let same = "p1-same\np2\np3\np4\np5\n";
    assert_eq!(
        merge3(base, same, same),
        Merge3Result::Clean(same.to_owned())
    );

    // 交叉修改同一段落时产生 1 处冲突，不丢任何一方内容。
    let conflict_theirs = "p1-theirs\np2\np3\np4\np5\n";
    match merge3(base, ours, conflict_theirs) {
        Merge3Result::Conflict { merged, conflicts } => {
            assert_eq!(conflicts, 1);
            assert!(merged.contains("<<<<<<< ours\np1-ours\n=======\np1-theirs\n>>>>>>> theirs"));
            assert!(merged.ends_with("p2\np3\np4\np5\n"));
        }
        Merge3Result::Clean(text) => panic!("expected conflict, got clean: {text}"),
    }

    // 分别在首尾插入不冲突。
    assert_eq!(
        merge3("mid\n", "top\nmid\n", "mid\nbottom\n"),
        Merge3Result::Clean("top\nmid\nbottom\n".to_owned())
    );
}

#[test]
fn merge3_preserves_line_endings_and_an_unterminated_last_line() {
    for eol in ["\n", "\r\n", "\r"] {
        let base = format!("one{eol}two{eol}three");
        let ours = format!("甲{eol}two{eol}three");
        let theirs = format!("one{eol}two{eol}乙");
        assert_eq!(
            merge3(&base, &ours, &theirs),
            Merge3Result::Clean(format!("甲{eol}two{eol}乙"))
        );
    }
}

#[test]
fn indent_heuristic_splits_inserted_and_deleted_blocks_at_block_boundaries() {
    // 顶部有一处无关改动，避免公共前缀直接吃掉重复的 `}`，让 Myers 真正面临两个等价切分点：
    // 切在 `if a` 的 `}` 之前（4..7），还是切在完整块 `if b { ... }`（5..8）。
    let old =
        "head\nfn main() {\n    if a {\n        x();\n    }\n    if c {\n        z();\n    }\n}\n";
    let new = "HEAD\nfn main() {\n    if a {\n        x();\n    }\n    if b {\n        y();\n    }\n    if c {\n        z();\n    }\n}\n";

    let ins_on = line_hunks_with(old, new, true);
    let ins_off = line_hunks_with(old, new, false);
    assert_ne!(ins_on, ins_off);
    assert_eq!(
        ins_on[1],
        LineHunk {
            old: 5..5,
            new: 5..8,
        }
    );

    let del_on = line_hunks_with(new, old, true);
    let del_off = line_hunks_with(new, old, false);
    assert_ne!(del_on, del_off);
    assert_eq!(
        del_on[1],
        LineHunk {
            old: 5..8,
            new: 5..5,
        }
    );
}

#[test]
fn compact_aligns_with_single_line_opposite_hunk() {
    // 对侧存在单行改动时，滑动遇到它应与之对齐合并为单段，不能把单行对侧组错判为空。
    let old = "a\nX\n}\nb\n";
    let new = "a\n}\nY\n}\nb\n";
    let hunks = line_hunks_with(old, new, true);
    assert_eq!(
        hunks,
        vec![LineHunk {
            old: 1..2,
            new: 1..3,
        }]
    );
}

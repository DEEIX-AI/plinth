//! 正文断行。先由逐行折行确定行数和强制断点，再在合法断点中寻找留白较均匀的方案。

use std::ops::Range;

use super::{Atom, FIT_EPSILON};

// 限制临时空间和一次重排的工作量（例如极宽窗口中大量零宽字符）。超限保留原断行。
const MAX_ATOMS: usize = 4096;
const MAX_STEPS: usize = 65_536;

pub(super) fn optimize(atoms: &[Atom], width: f32, indent: f32, lines: &mut [Range<usize>]) {
    if lines.len() < 3 || atoms.len() > MAX_ATOMS {
        return;
    }
    // 硬换行和紧急拆开的长词均不可挪动。两行时首行已尽可能满，无需搜索。
    for group in lines.chunk_by_mut(|a, b| a.end == b.start && atoms[b.start].brk) {
        if group.len() < 3 {
            continue;
        }
        // 非末行均已填满九成时保留自然参差，也省去常见中文段落的搜索开销。
        if group[..group.len() - 1].iter().all(|line| {
            let inset = if line.start == 0 { indent } else { 0.0 };
            inset + visible_width(&atoms[line.clone()]) >= width * 0.9
        }) {
            continue;
        }
        let start = group[0].start;
        let end = group[group.len() - 1].end;
        let inset = if start == 0 { indent } else { 0.0 };
        solve(&atoms[start..end], width, inset, start, group);
    }
}

/// 短标题（2–4 行）平衡断行：保持行数不变，最小化各行宽度相对均值的平方差，避免末行孤字。
pub(super) fn balance(atoms: &[Atom], width: f32, lines: &mut [Range<usize>]) {
    if !(2..=4).contains(&lines.len()) || atoms.len() > MAX_ATOMS {
        return;
    }
    for group in lines.chunk_by_mut(|a, b| a.end == b.start && atoms[b.start].brk) {
        if !(2..=4).contains(&group.len()) {
            continue;
        }
        let start = group[0].start;
        let end = group[group.len() - 1].end;
        let total: f32 = group
            .iter()
            .map(|line| visible_width(&atoms[line.clone()]))
            .sum();
        let target = (total / group.len() as f32).min(width);
        solve_balanced(&atoms[start..end], width, target, start, group);
    }
}

fn solve_balanced(
    atoms: &[Atom],
    width: f32,
    target: f32,
    offset: usize,
    lines: &mut [Range<usize>],
) {
    let n = atoms.len();
    let mut best = vec![None; n + 1];
    best[n] = Some(Plan {
        rows: 0,
        cost: 0.0,
        next: n,
    });
    let mut budget = MAX_STEPS;
    for i in (0..n).rev() {
        if i != 0 && (!atoms[i].brk || atoms[i].attached || atoms[i].space) {
            continue;
        }
        let mut x = 0.0_f32;
        let mut used = 0.0_f32;
        for (j, atom) in atoms.iter().enumerate().skip(i) {
            if budget == 0 {
                return;
            }
            budget -= 1;
            if !atom.space {
                used = x + (atom.width - atom.trailing_gap);
                if used > width + FIT_EPSILON {
                    break;
                }
            }
            x += atom.width;
            let next = j + 1;
            let Some(tail) = best[next] else { continue };
            let diff = used - target;
            let cost = tail.cost + diff * diff;
            let rows = tail.rows + 1;
            if best[i].is_none_or(|old| (rows, cost) <= (old.rows, old.cost)) {
                best[i] = Some(Plan { rows, cost, next });
            }
        }
    }
    if best[0].is_none_or(|plan| plan.rows != lines.len()) {
        return;
    }
    let mut i = 0;
    for line in lines {
        let Some(plan) = best[i] else { return };
        *line = offset + i..offset + plan.next;
        i = plan.next;
    }
}

pub(super) fn visible_width(row: &[Atom]) -> f32 {
    let Some(end) = row.iter().rposition(|a| !a.space) else {
        return 0.0;
    };
    row[..=end].iter().map(|a| a.width).sum::<f32>() - row[end].trailing_gap
}

#[derive(Clone, Copy)]
struct Plan {
    rows: usize,
    cost: f32,
    next: usize,
}

fn solve(atoms: &[Atom], width: f32, indent: f32, offset: usize, lines: &mut [Range<usize>]) {
    // best[i] 是从 i 到段末的最优方案。先最小化行数，再最小化非末行留白的平方和。
    // 末行可以自然收短。代价相同时优先排满前面的行。
    let n = atoms.len();
    let mut best = vec![None; n + 1];
    best[n] = Some(Plan {
        rows: 0,
        cost: 0.0,
        next: n,
    });
    let mut budget = MAX_STEPS;
    for i in (0..n).rev() {
        if i != 0 && (!atoms[i].brk || atoms[i].attached || atoms[i].space) {
            continue;
        }
        let mut x = if i == 0 { indent } else { 0.0 };
        let mut used = x;
        for (j, atom) in atoms.iter().enumerate().skip(i) {
            if budget == 0 {
                return;
            }
            budget -= 1;
            // 行尾空格仍归原行，保留复制和光标位置，但不参与视觉宽度评分。
            if !atom.space {
                used = x + (atom.width - atom.trailing_gap);
                if used > width + FIT_EPSILON {
                    break;
                }
            }
            x += atom.width;
            let next = j + 1;
            let Some(tail) = best[next] else { continue };
            let gap = if next == n {
                0.0
            } else {
                (width - used).max(0.0)
            };
            let cost = tail.cost + gap * gap;
            let rows = tail.rows + 1;
            if best[i].is_none_or(|old| (rows, cost) <= (old.rows, old.cost)) {
                best[i] = Some(Plan { rows, cost, next });
            }
        }
    }
    if best[0].is_none_or(|plan| plan.rows != lines.len()) {
        return;
    }
    let mut i = 0;
    for line in lines {
        let Some(plan) = best[i] else { return };
        *line = offset + i..offset + plan.next;
        i = plan.next;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{AtomKind, break_lines};
    use super::*;

    // 单位字宽，允许在空格后换行。用固定度量隔离系统字体差异。
    fn atoms(text: &str) -> Vec<Atom> {
        text.bytes()
            .enumerate()
            .map(|(i, c)| Atom {
                kind: if c == b'\n' {
                    AtomKind::Newline
                } else {
                    AtomKind::Char(c as char)
                },
                width: 1.0,
                trailing_gap: 0.0,
                lead_shift: 0.0,
                run: 0,
                brk: i > 0 && text.as_bytes()[i - 1] == b' ',
                attached: false,
                space: c == b' ',
                source: None,
            })
            .collect()
    }

    fn wrap(text: &str, width: f32, indent: f32) -> Vec<&str> {
        let atoms = atoms(text);
        let mut lines = break_lines(&atoms, width, indent);
        optimize(&atoms, width, indent, &mut lines);
        lines.into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn moves_a_word_to_fill_a_deep_gap_without_adding_a_line() {
        // 10、4、6 → 7、7、6。折行处的空格仍留在上一行。
        assert_eq!(
            wrap("Heading to town safely", 10.0, 0.0),
            ["Heading ", "to town ", "safely"]
        );
    }

    #[test]
    fn moves_two_breaks_when_neither_move_alone_improves_the_paragraph() {
        // 只挪动一个断点无法改善 8、8、2、8 的组合。
        assert_eq!(
            wrap("The road is clear in daylight", 10.0, 0.0),
            ["The ", "road is ", "clear in ", "daylight"]
        );
    }

    #[test]
    fn keeps_full_lines_even_when_the_last_word_stands_alone() {
        assert_eq!(
            wrap("the river lies still now", 10.0, 0.0),
            ["the river ", "lies still ", "now"]
        );
    }

    #[test]
    fn balance_eliminates_lone_runt_word_on_two_line_heading() {
        let text = "Designing Typography That Feels Effortless";
        let atoms = atoms(text);
        let mut lines = break_lines(&atoms, 33.0, 0.0);
        assert_eq!(lines.len(), 2);
        balance(&atoms, 33.0, &mut lines);
        let result: Vec<_> = lines.into_iter().map(|r| &text[r]).collect();
        assert_eq!(result.len(), 2);
        assert!(
            result[1].trim().contains(' '),
            "expected balanced second line, got {result:?}"
        );
    }

    #[test]
    fn balance_never_adds_extra_lines() {
        let text = "Short heading with three neat lines here";
        let atoms = atoms(text);
        let mut lines = break_lines(&atoms, 18.0, 0.0);
        let original = lines.len();
        balance(&atoms, 18.0, &mut lines);
        assert_eq!(lines.len(), original);
    }

    #[test]
    fn honors_first_indent_and_optimizes_each_side_of_a_hard_break() {
        assert_eq!(
            wrap("Early in June people\nHeading to town safely", 10.0, 2.0),
            [
                "Early ", "in June ", "people", "Heading ", "to town ", "safely"
            ]
        );
    }

    #[test]
    fn keeps_forced_breaks_and_empty_lines() {
        assert_eq!(
            wrap("abcdefghijklmnop\n\nabc", 5.0, 0.0),
            ["abcde", "fghij", "klmno", "p", "", "abc"]
        );
    }

    #[test]
    fn skips_pathological_paragraphs_without_partial_changes() {
        let atoms = atoms(&"Heading to town safely ".repeat(200));
        let mut lines = break_lines(&atoms, 10.0, 0.0);
        let original = lines.clone();
        optimize(&atoms, 10.0, 0.0, &mut lines);
        assert_eq!(lines, original);
    }
}

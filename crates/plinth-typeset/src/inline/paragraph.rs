//! 标题和正文均按可用宽度逐行折行。只复用光标上方仍然有效的断点，不为后续行回排前文。

use super::{
    Atom, AtomKind, FontKind, PinnedBreak, RunStyle, Style, is_cjk_close_or_stop, no_break_after,
    no_break_before,
};
use std::ops::Range;

fn visible_width(row: &[Atom]) -> f32 {
    let Some(end) = row.iter().rposition(|a| !a.space) else {
        return 0.0;
    };
    row[..=end].iter().map(|a| a.width).sum::<f32>() - row[end].trailing_gap
}

/// 返回已冻结的行和需要重新折行的起点。显露语法、输入法预编辑或宽度变化都可能使断点失效。
fn pinned_prefix(
    atoms: &[Atom],
    runs: &[RunStyle],
    width: f32,
    first_indent: f32,
    pins: &[PinnedBreak],
) -> (Vec<Range<usize>>, usize) {
    let mut lines = Vec::new();
    let mut start = 0;
    for pin in pins {
        let Some(rel) = atoms[start..].iter().position(|a| {
            if pin.hard_break {
                matches!(a.kind, AtomKind::Newline)
            } else {
                a.source.is_some_and(|s| s >= pin.end_source)
            }
        }) else {
            break;
        };
        let mut end = start + rel;
        if !pin.hard_break {
            while end > start && atoms[end].attached && atoms[end - 1].source.is_none() {
                end -= 1;
            }
            if end == start
                || atoms[start..end]
                    .iter()
                    .any(|a| matches!(a.kind, AtomKind::Newline))
            {
                break;
            }
        }
        let row = &atoms[start..end];
        let syntax_count = row
            .iter()
            .filter(|a| runs[a.run].flags & Style::SYNTAX != 0)
            .count() as u32;
        let inset = if start == 0 { first_indent } else { 0.0 };
        if syntax_count != pin.syntax_atoms
            || row.iter().any(|a| runs[a.run].flags & Style::PREEDIT != 0)
            || inset + visible_width(row) > width + FIT_EPSILON
        {
            break;
        }
        lines.push(start..end);
        start = end;
        if pin.hard_break {
            start += 1;
        } else {
            while start < atoms.len() && atoms[start].space {
                start += 1;
            }
        }
    }
    (lines, start)
}

/// 段末、硬换行前的全角标点，最多收回 1/4 em 的右侧空白，保留与行首开括号相同的墨迹边距。
/// 只在换行临界点查询墨迹，未知字形按原宽折行。
fn can_trim_end(
    tail: &[Atom],
    runs: &[RunStyle],
    overflow: f32,
    ink_right: impl FnOnce(char, RunStyle) -> Option<f32>,
) -> bool {
    let atom = &tail[0];
    let AtomKind::Char(c) = atom.kind else {
        return false;
    };
    if atom.attached
        || !is_cjk_close_or_stop(c)
        || tail
            .get(1)
            .is_some_and(|next| !matches!(next.kind, AtomKind::Newline))
    {
        return false;
    }
    let st = runs[atom.run];
    matches!(
        st.font,
        FontKind::Body | FontKind::BodyEmphasis | FontKind::Heading
    ) && st.flags & (Style::CODE | Style::SYNTAX | Style::PREEDIT) == 0
        && atom.width >= 0.85 * st.size
        && overflow <= 0.25 * st.size
        && ink_right(c, st).is_some_and(|right| {
            right + 0.06 * st.size <= atom.width - atom.trailing_gap - overflow
        })
}

/// 只有整词已经放不下、必须拆字时，才尝试在后半行的路径或标识符分隔符后断开。
/// 不改变普通文本的合法断点，也不为了一个很短的前缀让大半行空出来。
fn token_break(atoms: &[Atom], runs: &[RunStyle], start: usize, end: usize) -> Option<usize> {
    (start + (end - start).div_ceil(2)..=end).rev().find(|&i| {
        let (prev, next) = (&atoms[i - 1], &atoms[i]);
        let (AtomKind::Char(p), AtomKind::Char(c)) = (&prev.kind, &next.kind) else {
            return false;
        };
        let st = runs[prev.run];
        if next.attached
            || prev.run != next.run
            || !c.is_ascii_alphanumeric()
            || st.flags & (Style::PREEDIT | Style::SYNTAX) != 0
        {
            return false;
        }
        match p {
            '/' | '\\' => true,
            '.' if c.is_ascii_digit() => false,
            '.' | '_' | '-' | '?' | '&' | '#' => st.flags & Style::CODE != 0 || st.link != 0,
            _ => false,
        }
    })
}

// 浮点测量与容器边距换算的误差不应把贴边的末字挤到下一行。
const FIT_EPSILON: f32 = 0.01;

/// 返回各行的范围：按 `width`（逻辑像素）把 `atoms` 分成行；首行起始宽度计入 `first_indent`。
pub(super) fn break_lines(
    atoms: &mut [Atom],
    runs: &[RunStyle],
    width: f32,
    first_indent: f32,
    pins: &[PinnedBreak],
    mut ink_right: impl FnMut(usize, char, RunStyle) -> Option<f32>,
) -> Vec<Range<usize>> {
    let (mut lines, mut start) = pinned_prefix(atoms, runs, width, first_indent, pins);
    let mut i = start;
    let mut x = if start == 0 { first_indent } else { 0.0 };
    let mut last_break: Option<usize> = None;
    while i < atoms.len() {
        let atom = &atoms[i];
        if matches!(atom.kind, AtomKind::Newline) {
            lines.push(start..i);
            start = i + 1;
            i = start;
            x = 0.0;
            last_break = None;
            continue;
        }
        if atom.brk && i > start {
            last_break = Some(i);
        }
        // 行末不计入因后一原子附加的 `trailing_gap`。
        let overflow = x + (atom.width - atom.trailing_gap) - width;
        if overflow > FIT_EPSILON && i > start && !atom.space {
            if can_trim_end(&atoms[i..], runs, overflow, |c, st| ink_right(i, c, st)) {
                atoms[i].width -= overflow;
                i += 1;
                continue;
            }
            // 没有可断处、只能在字与字之间强制断行时，若下一行将以不可拆分的附属原子
            // （如字素簇、行内代码或双链留白）或行首禁则标点开头，或上一行将以行尾禁则
            // 开括号结尾，断点向前退至合法位置。
            let forced = |mut at: usize| -> Option<usize> {
                while at > start
                    && (atoms[at].attached
                        || matches!(atoms[at].kind, AtomKind::Char(c) if no_break_before(c))
                        || matches!(atoms[at - 1].kind, AtomKind::Char(p) if no_break_after(p)))
                {
                    at -= 1;
                }
                if at > start {
                    Some(at)
                } else if !atoms[i].attached
                    && ((matches!(atoms[i].kind, AtomKind::Char(c) if no_break_before(c))
                        && atoms[start..i]
                            .iter()
                            .all(|a| matches!(a.kind, AtomKind::Char(c) if no_break_before(c))))
                        || (matches!(atoms[i].kind, AtomKind::Char(c) if no_break_after(c))
                            && atoms[start..i]
                                .iter()
                                .all(|a| matches!(a.kind, AtomKind::Char(c) if no_break_after(c)))))
                {
                    Some(i)
                } else {
                    None
                }
            };
            if let Some(at) = last_break
                .or_else(|| token_break(atoms, runs, start, i))
                .or_else(|| forced(i))
            {
                lines.push(start..at);
                start = at;
                while start < atoms.len() && atoms[start].space {
                    start += 1;
                }
                i = start;
                x = 0.0;
                last_break = None;
                continue;
            }
        }
        x += atom.width;
        i += 1;
    }
    // 末尾仍带原文落点的显式换行拥有空的下一行，普通自动折行不增加空行。
    if start < atoms.len()
        || lines.is_empty()
        || atoms
            .last()
            .is_some_and(|a| matches!(a.kind, AtomKind::Newline) && a.source.is_some())
    {
        lines.push(start..atoms.len());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    // 单位字宽，允许在空格后换行。用固定度量隔离系统字体差异。
    fn atoms(text: &str) -> Vec<Atom> {
        text.char_indices()
            .map(|(i, c)| Atom {
                kind: if c == '\n' {
                    AtomKind::Newline
                } else {
                    AtomKind::Char(c)
                },
                width: 1.0,
                trailing_gap: 0.0,
                lead_shift: 0.0,
                run: 0,
                brk: i > 0 && text.as_bytes()[i - 1] == b' ',
                attached: false,
                space: c == ' ',
                source: None,
            })
            .collect()
    }

    fn body() -> RunStyle {
        RunStyle {
            font: FontKind::Body,
            faux: Default::default(),
            size: 1.0,
            color: plinth_render::Color::hex(0),
            flags: 0,
            link: 0,
            wiki: false,
            rise: 0.0,
            broken: false,
        }
    }

    #[test]
    fn only_reclaims_measured_blank_space_at_a_terminal_stop() {
        for (text, width, ink, flags, fits) in [
            ("a b。", 3.8, Some(0.4), 0, true),
            ("a b）\nc", 3.8, Some(0.4), 0, true),
            ("a b。", 3.7, Some(0.4), 0, false),
            ("a b。", 3.8, Some(0.78), 0, false),
            ("a b。", 3.8, None, 0, false),
            ("a b。c", 3.8, Some(0.4), 0, false),
            ("a b。", 3.8, Some(0.4), Style::CODE, false),
            ("a b。", 3.8, Some(0.4), Style::PREEDIT, false),
            ("a b。", 3.8, Some(0.4), Style::SYNTAX, false),
        ] {
            let mut row = atoms(text);
            let runs = [RunStyle { flags, ..body() }];
            let lines = break_lines(&mut row, &runs, width, 0.0, &[], |_, _, _| ink);
            assert_eq!(
                lines[0].end,
                if fits { 4 } else { 2 },
                "{text} {width} {ink:?} {flags}"
            );
            if fits {
                assert!((visible_width(&row[..4]) - width).abs() < FIT_EPSILON);
            } else {
                assert_eq!(row[3].width, 1.0);
            }
        }
    }

    fn wrap(text: &str, width: f32, indent: f32) -> Vec<&str> {
        let mut atoms = atoms(text);
        let lines = break_lines(&mut atoms, &[body()], width, indent, &[], |_, _, _| None);
        lines.into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn later_words_do_not_rebalance_earlier_lines() {
        assert_eq!(
            wrap("Heading to town safely", 10.0, 0.0),
            ["Heading to ", "town ", "safely"]
        );
        assert_eq!(
            wrap("The road is clear in daylight", 10.0, 0.0),
            ["The road ", "is clear ", "in ", "daylight"]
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
    fn indents_only_the_first_visual_line() {
        assert_eq!(
            wrap("Early in June people\nHeading to town safely", 10.0, 3.0),
            [
                "Early ",
                "in June ",
                "people",
                "Heading to ",
                "town ",
                "safely"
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
}

//! 编号和子树缩进必须一起改，才能在重新解析时保留原来的父子关系。

use super::{Marker, advance_column, depth, indent_columns, parse, parse_fence_line};
use std::ops::Range;

/// 编号编辑。依次是后续行的索引、行内字节范围、替换文本。
pub type NumberingEdit = (usize, Range<usize>, String);

/// 插入有序项后，重编后续同层项。编号宽度变化时同步移动该项的续行和子项。
pub fn renumber<S: AsRef<str>>(item: &str, below: impl Iterator<Item = S>) -> Vec<NumberingEdit> {
    renumber_from(item, below, Change::Insert)
}

/// 在父项内回车时，分拆后紧跟新项的子树原本按旧项的宽度缩进。
pub fn renumber_after_split<S: AsRef<str>>(
    original: &str,
    item: &str,
    below: impl Iterator<Item = S>,
) -> Vec<NumberingEdit> {
    renumber_from(item, below, Change::Split(original))
}

enum Change<'a> {
    Insert,
    Split(&'a str),
    Remove,
}

/// 删除有序项后，后续同层项从被删除的序号开始重编。
pub fn renumber_after_removal<S: AsRef<str>>(
    removed_line: &str,
    below: impl Iterator<Item = S>,
) -> Vec<NumberingEdit> {
    renumber_from(removed_line, below, Change::Remove)
}

/// 列表内容列以分隔符后的空白为界。任务框属于正文，制表符可能抵消编号宽度变化。
pub(crate) fn content_shift(line: &str, digits: Range<usize>, new_len: usize) -> (usize, isize) {
    let before = indent_columns(&line[..digits.start]);
    let gap = &line[digits.end + 1..];
    let gap = &gap[..gap.len() - gap.trim_start_matches([' ', '\t']).len()];
    let column = |len| gap.bytes().fold(before + len + 1, advance_column);
    let old = column(digits.len());
    (old, column(new_len) as isize - old as isize)
}

/// 保留能原样复用的制表符，只替换缩进末端。
pub(crate) fn shift_indent(indent: &str, delta: isize) -> (Range<usize>, String) {
    let target = indent_columns(indent).saturating_add_signed(delta);
    let mut col = 0;
    let mut keep = 0;
    for b in indent.bytes() {
        let next = advance_column(col, b);
        if next > target {
            break;
        }
        col = next;
        keep += 1;
    }
    (keep..indent.len(), " ".repeat(target - col))
}

// 只跳过与父项共有的引用层。子项自身的引用标记也要跟随缩进。
fn inside_quotes(mut line: &str, count: usize) -> Option<&str> {
    for _ in 0..count {
        line = line.trim_start_matches([' ', '\t']).strip_prefix('>')?;
        line = line.strip_prefix([' ', '\t']).unwrap_or(line);
    }
    Some(line)
}

fn renumber_from<S: AsRef<str>>(
    item: &str,
    below: impl Iterator<Item = S>,
    change: Change<'_>,
) -> Vec<NumberingEdit> {
    let parent = parse(item);
    let Some(number) = parent.marker.as_ref().and_then(Marker::number) else {
        return Vec::new();
    };
    let mut next = number + u64::from(!matches!(change, Change::Remove));
    let level = indent_columns(parent.indent);
    let quotes = depth(parent.quote);
    let mut changes = Vec::new();
    let mut fence = None;
    let mut shift = (0, 0);
    if let Change::Split(original) = change {
        let old = parse(original);
        if let Some(marker) = old.marker
            && marker.number().is_some_and(|n| n + 1 == number)
            && old.indent == parent.indent
            && old.quote == parent.quote
        {
            let start = old.indent.len();
            shift = content_shift(
                &original[old.quote.len()..],
                start..start + marker.bullet.len() - 1,
                number.to_string().len(),
            );
        }
    }
    for (i, raw) in below.enumerate() {
        let raw = raw.as_ref();
        if raw.trim().is_empty() {
            continue;
        }
        let Some(line) = inside_quotes(raw, quotes) else {
            break;
        };
        let text = line.trim_start_matches([' ', '\t']);
        if text.is_empty() {
            continue;
        }
        let indent = &line[..line.len() - text.len()];
        let cols = indent_columns(indent);
        let base = raw.len() - line.len();
        if shift.1 != 0 && cols >= shift.0 {
            let (r, value) = shift_indent(indent, shift.1);
            changes.push((i, base + r.start..base + r.end, value));
        }
        if let Some((open_ch, open_len)) = fence {
            if let Some((c, len, false)) = parse_fence_line(line)
                && c == open_ch
                && len >= open_len
            {
                fence = None;
            }
            continue;
        }
        if cols > level {
            if let Some((c, len, _)) = parse_fence_line(line) {
                fence = Some((c, len));
            }
            continue;
        }
        let peer = parse(text);
        let Some(marker) = peer.marker.filter(|m| m.ordered()) else {
            break;
        };
        if cols < level || !peer.quote.is_empty() || marker.number() == Some(next) {
            break;
        }
        let digits = indent.len()..indent.len() + marker.bullet.len() - 1;
        let value = next.to_string();
        shift = content_shift(line, digits.clone(), value.len());
        changes.push((i, base + digits.start..base + digits.end, value));
        next += 1;
    }
    changes
}

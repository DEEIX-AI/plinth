//! 编号和子树缩进必须一起改，才能在重新解析时保留原来的父子关系。

use super::{Marker, depth, indent_columns, parse};
pub use crate::list_numbering::NumberingEdit;
use crate::list_numbering::{NumberingPlan, ordered_lists};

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
    let Some(parent_marker) = parent.marker.as_ref() else {
        return Vec::new();
    };
    let Some(number) = parent_marker.number() else {
        return Vec::new();
    };
    let mut next = number + u64::from(!matches!(change, Change::Remove));
    let level = indent_columns(parent.indent);
    let quotes = depth(parent.quote);
    let anchor = match change {
        Change::Split(original) => {
            let old = parse(original);
            if old.indent == parent.indent
                && old.quote == parent.quote
                && old
                    .marker
                    .as_ref()
                    .and_then(Marker::number)
                    .is_some_and(|n| crate::list_syntax::next_marker(n) == number)
            {
                &original[old.quote.len()..]
            } else {
                &item[parent.quote.len()..]
            }
        }
        _ => &item[parent.quote.len()..],
    };

    // 只解析当前列表附近的原文。剥掉共同的引用和外层缩进，让深层列表也能作为独立片段解析。
    // 保留原行用来计算 Tab 列宽与编辑偏移，不能把片段的字节位置写回原文。
    // 空的新项尚无正文，解析片段临时补一个字符，避免其后的空行提前结束该项。
    let mut source = anchor[parent.indent.len()..].to_owned();
    if parse(&source).rest.is_empty() {
        source.push('x');
    }
    source.push('\n');
    let mut starts = vec![0];
    let mut raw_lines = Vec::new();
    let mut blank = false;
    for raw in below {
        let Some(line) = inside_quotes(raw.as_ref(), quotes) else {
            break;
        };
        let body = line.trim_start_matches([' ', '\t']);
        let cols = indent_columns(&line[..line.len() - body.len()]);
        if !body.is_empty() {
            if cols < level {
                break;
            }
            if cols == level {
                let prefix = parse(body);
                if let Some(marker) = &prefix.marker {
                    if !marker.ordered()
                        || !prefix.quote.is_empty()
                        || marker.bullet.as_bytes().last() != parent_marker.bullet.as_bytes().last()
                        || (raw_lines.is_empty() && marker.number() == Some(next))
                    {
                        break;
                    }
                } else if blank
                    || !prefix.quote.is_empty()
                    || crate::list_syntax::ListFence::open(body).is_some()
                {
                    break;
                }
            }
        }
        blank = body.is_empty();
        starts.push(source.len());
        source.extend(std::iter::repeat_n(' ', cols.saturating_sub(level)));
        source.push_str(body);
        source.push('\n');
        raw_lines.push((raw.as_ref().len() - line.len(), raw));
    }
    if raw_lines.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![anchor];
    lines.extend(
        raw_lines
            .iter()
            .map(|(offset, raw)| &raw.as_ref()[*offset..]),
    );
    let Some(list) = ordered_lists(&source, &starts).into_iter().next() else {
        return Vec::new();
    };
    let Some((first, rest)) = list
        .items
        .split_first()
        .filter(|(first, _)| first.start == 0)
    else {
        return Vec::new();
    };
    let mut plan = NumberingPlan::default();
    if matches!(change, Change::Split(_)) {
        plan.renumber(&lines, first, number);
    }
    for rows in rest {
        if !plan.renumber(&lines, rows, next) {
            break;
        }
        next += 1;
    }
    plan.finish(&lines)
        .into_iter()
        .filter_map(|(row, span, value)| {
            let i = row.checked_sub(1)?;
            let base = raw_lines[i].0;
            Some((i, base + span.start..base + span.end, value))
        })
        .collect()
}

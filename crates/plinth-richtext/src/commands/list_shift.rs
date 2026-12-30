//! Resolve the selected roots once, then plan a single reversible edit.
//! A child brought along with its parent never receives a second Tab.

use super::*;
use plinth_markdown::list_syntax::{self as syntax, ListFence, ListScan};

/// The range belongs to list editing only if every non-empty row is
/// a marker or a continuation of a selected marker. Indices are source
/// line numbers, independent of the direction of the selection.
struct ListSpan {
    first: usize,
    last: usize,
    roots: Vec<bool>,
}

impl ListSpan {
    fn resolve(rope: &Rope, selection: Selection, leaf: Option<&LiveLeaf>) -> Option<Self> {
        if leaf.is_some_and(|l| !l.kind.is_prose()) {
            return None;
        }
        let (first, last, _) = writing::selected_lines(rope, selection);
        let mut scan = ListScan::default();
        let mut roots = Vec::with_capacity(last - first + 1);
        let mut saw_item = false;
        for line in first..=last {
            let text = line_text(rope, line);
            let row = scan.push(&text);
            let root = row.item.is_some() && row.owner.is_none();
            roots.push(root);
            if row.item.is_some() {
                if !saw_item && crate::context::block_at(rope, line, leaf).is_some() {
                    return None;
                }
                saw_item = true;
            } else if row.owner.is_none() && !text.trim().is_empty() && !(saw_item && row.blank) {
                return None;
            }
        }
        saw_item.then_some(Self { first, last, roots })
    }
}

/// 规划 Tab / ⇧Tab 调整列表项缩进（连同子项与续行一起缩进，支持单行及多行列表选区）。
///
/// - `None`：当前选区不是列表项（或位于代码块/公式/属性头内），交由普通缩进处理；
/// - `Some(None)`：已经是目标缩进，消费按键即可；
/// - `Some(Some(plan))`：应用替换方案（`insert` 始终为纯 LF，`selection` 按 `crlf` 换算）。
pub fn plan_list_shift(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    outdent: bool,
) -> Option<Option<EditPlan>> {
    plan_list_shift_in(rope, selection, leaf, outdent, LineEnding::detect(rope))
}

/// [`plan_list_shift`] 的显式行尾版本。
pub fn plan_list_shift_in(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    outdent: bool,
    line_ending: LineEnding,
) -> Option<Option<EditPlan>> {
    plan_list_shift_in_with(rope, selection, leaf, outdent, line_ending, 2)
}

/// [`plan_list_shift_in`] with an explicit preferred list indentation width in spaces.
pub fn plan_list_shift_in_with(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    outdent: bool,
    line_ending: LineEnding,
    min_indent: usize,
) -> Option<Option<EditPlan>> {
    list_shift(rope, selection, leaf, outdent, line_ending, min_indent)
        .map(|shift| shift.map(|s| s.plan))
}

pub(super) struct ListShift {
    pub(super) plan: EditPlan,
    pub(super) separator: Option<CharRange>,
}

// 空子项只是插入点。提升到父级时，紧随其后的同级项仍属于原父项，
// 应先按原来的内容列保留它们，再生成父级编号（例如 9. 变成 10.）。
fn siblings_before_promotion(rope: &Rope, line: usize, item: &str) -> Option<Vec<String>> {
    let prefix = syntax::parse_list_line(item)?;
    if !prefix.rest.trim().is_empty() || prefix.task.is_some_and(|t| t.checked) {
        return None;
    }
    let below = (line + 1..rope.len_lines()).map(|i| line_text(rope, i));
    let count = enter::remaining_item_lines(item, true, below.clone());
    let mut siblings: Vec<_> = below.take(count).collect();
    let next = siblings.iter().find(|row| {
        let parsed = enter::parse(row);
        parsed.marker.is_some() || !parsed.rest.trim().is_empty()
    })?;
    if enter::list_level(next) != enter::list_level(item) {
        return None;
    }
    for (row, range, text) in enter::renumber_after_removal(item, siblings.iter())
        .into_iter()
        .rev()
    {
        siblings[row].replace_range(range, &text);
    }
    Some(siblings)
}

pub(super) fn list_shift(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    outdent: bool,
    line_ending: LineEnding,
    min_indent: usize,
) -> Option<Option<ListShift>> {
    let crlf = line_ending == LineEnding::CrLf;
    let ListSpan {
        first,
        last: last_sel,
        roots,
    } = ListSpan::resolve(rope, selection, leaf)?;

    let mut output = ShiftedLines::new(rope, first);
    let mut numbering = Numbering::default();
    let mut single_no_children_edit: Option<(Range<usize>, String)> = None;
    let mut any_changed = false;

    let mut last = last_sel;
    let mut cur = first;
    while cur <= last_sel {
        let text = line_text(rope, cur);
        // Only selection roots own a transform. If a parent could not
        // move, never reinterpret a fenced literal or promote its children.
        if !roots[cur - first] {
            let len = text.len();
            output.push(cur, len, text, len, len);
            cur += 1;
            continue;
        }
        let Some(shift_res) = enter::shift_with(&text, output.above(), outdent, min_indent) else {
            let len = text.len();
            output.push(cur, len, text, len, len);
            cur += 1;
            continue;
        };
        let (range, indent) = if text[shift_res.0.clone()] == shift_res.1 {
            if let Some(renum) = renumber_unchanged_ordered_line(&text, output.above()) {
                renum
            } else {
                if let Some(pl) = syntax::parse_list_line(&text) {
                    numbering.observe(&pl, &text);
                }
                let len = text.len();
                output.push(cur, len, text, len, len);
                cur += 1;
                continue;
            }
        } else {
            shift_res
        };
        any_changed = true;
        let new_line = format!("{}{indent}{}", &text[..range.start], &text[range.end..]);
        let old_parsed = syntax::parse_list_line(&text);
        let new_parsed = syntax::parse_list_line(&new_line);
        // Automatic indentation must still describe a list marker. A
        // transform cannot silently turn the writer's item into a paragraph.
        let (Some(old), Some(new)) = (old_parsed, new_parsed) else {
            return Some(None);
        };
        let old_cols = old.indent_cols;
        let new_cols = new.indent_cols;
        let new_content_col = new.content_col();
        // If the previous level is outside our window, an empty indent
        // from shift() could skip several ancestors. Keep the whole edit atomic.
        if outdent
            && old_cols > 0
            && new_cols == 0
            && !outer_level_known(cur, old.quote_depth, output.above())
        {
            return Some(None);
        }
        if old.is_ordered() && new_cols != old_cols {
            numbering.remove(&old, &text);
        }
        numbering.observe(&new, &new_line);

        if first == last_sel && cur == first {
            if outdent
                && selection.is_empty()
                && old_cols > new_cols
                && selection.head == line_end(rope, cur)
                && let Some(siblings) = siblings_before_promotion(rope, cur, &text)
            {
                last = cur + siblings.len();
                for (i, row) in siblings.into_iter().enumerate() {
                    let len = row.len();
                    output.push(cur + 1 + i, len, row, len, len);
                }
                output.push(
                    cur,
                    text.len(),
                    new_line,
                    range.end,
                    range.start + indent.len(),
                );
                break;
            }
            // Directly after paragraph text, an indented lone "-" is a
            // Setext underline. Separate a generated empty child at the source
            // so reopening it needs no cursor state or parser exception.
            let quote = &text[..range.start];
            let empty_dash = !outdent
                && selection.is_empty()
                && text[range.end..].trim_end() == "-"
                && output
                    .above()
                    .next()
                    .is_some_and(|prev| enter::is_child_item(prev, &new_line));
            single_no_children_edit = Some(if empty_dash {
                (
                    0..range.end,
                    format!("{}\n{quote}{indent}", quote.trim_end()),
                )
            } else {
                (range.clone(), indent.clone())
            });
        }
        output.push(
            cur,
            text.len(),
            new_line,
            range.end,
            range.start + indent.len(),
        );

        // Tab on a just-created empty peer changes only that marker.
        // Its apparent children are the preceding item's original subtree.
        if !outdent
            && first == last_sel
            && selection.is_empty()
            && enter::parse(&text).rest.trim().is_empty()
        {
            cur += 1;
            continue;
        }
        let last_consumed = output.move_children(rope, cur, old, new_content_col);
        if last_consumed > cur {
            single_no_children_edit = None;
        }
        last = last.max(last_consumed);
        cur = last_consumed + 1;
    }

    if !any_changed {
        return Some(None);
    }

    let changes = numbering.following((last + 1..rope.len_lines()).map(|l| line_text(rope, l)));

    let start = rope.line_to_char(first);
    let end = line_end(rope, last);
    let mut separator = None;
    let (mut replace, mut insert, after) = if let Some((range, indent)) = single_no_children_edit
        && changes.is_empty()
    {
        let text = line_text(rope, first);
        let range_start_chars = text[..range.start].chars().count();
        let range_end_chars = text[..range.end].chars().count();
        let range_len_chars = range_end_chars - range_start_chars;
        let indent_chars = writing::chars_in(&indent, indent.len(), crlf);
        let (a, b) = (start + range_start_chars, start + range_end_chars);
        // 只有为避免 Setext 歧义而新加的缩进前缀才含换行。
        // 被替换的前缀和原光标已经在撤销单元里。只标出本次新增的范围。
        if indent.contains('\n') {
            separator = Some(CharOffset::range(a..a + indent_chars));
        }
        let moved = |c: usize| {
            if c >= b {
                (c + indent_chars).saturating_sub(range_len_chars)
            } else {
                c.min(a + indent_chars)
            }
        };
        (
            a..b,
            indent,
            Selection::new(moved(selection.anchor), moved(selection.head)),
        )
    } else {
        let insert = output.rows.join("\n");
        let new_span_chars = writing::chars_in(&insert, insert.len(), crlf);
        let map_pos = |c: usize| {
            let c = c.min(rope.len_chars());
            if c >= end {
                return start + new_span_chars + (c - end);
            }
            if c <= start {
                return c;
            }
            let l = rope.char_to_line(c);
            let Some(m) = output.maps.iter().find(|m| m.line == l) else {
                return start + new_span_chars;
            };
            let local_byte =
                (rope.char_to_byte(c) - rope.line_to_byte(l)).min(m.old_line_len_bytes);
            let new_local_byte = if local_byte == 0 && l > last_sel {
                0
            } else if local_byte >= m.old_prefix_end_byte {
                (local_byte - m.old_prefix_end_byte + m.new_prefix_end_byte)
                    .min(m.new_line_len_bytes)
            } else {
                local_byte.min(m.new_prefix_end_byte)
            };
            start + writing::chars_in(&insert, m.insert_start_byte + new_local_byte, crlf)
        };
        let after = Selection::new(map_pos(selection.anchor), map_pos(selection.head));
        (start..end, insert, after)
    };

    if !changes.is_empty() {
        let mut end_byte = rope.char_to_byte(replace.end);
        for (i, range, replacement) in changes {
            let line_start = rope.line_to_byte(last + 1 + i);
            let from = line_start + range.start;
            let to = line_start + range.end;
            if from < end_byte {
                continue;
            }
            for chunk in rope.byte_slice(end_byte..from).chunks() {
                if chunk.contains('\r') {
                    for ch in chunk.chars() {
                        if ch != '\r' {
                            insert.push(ch);
                        }
                    }
                } else {
                    insert.push_str(chunk);
                }
            }
            insert.push_str(&replacement);
            end_byte = to;
        }
        replace.end = rope.byte_to_char(end_byte);
    }
    Some(Some(ListShift {
        plan: EditPlan {
            replace,
            insert,
            selection: after,
            paste: false,
            slide: false,
        },
        separator,
    }))
}

fn renumber_unchanged_ordered_line<'a>(
    text: &str,
    above: impl Iterator<Item = &'a str>,
) -> Option<(Range<usize>, String)> {
    let cur = syntax::parse_list_line(text)?;
    let syntax::ListMarkerKind::Ordered {
        number: cur_num,
        delimiter: cur_delim,
    } = cur.kind
    else {
        return None;
    };
    let mut prev_num = None;
    for line in above {
        let Some(after_q) = syntax::strip_n_quotes(line, cur.quote_depth) else {
            break;
        };
        if after_q.trim().is_empty() {
            continue;
        }
        let q_cols = syntax::indent_columns(&line[..line.len() - after_q.len()]);
        let trimmed = after_q.trim_start_matches([' ', '\t']);
        let cols = syntax::advance_columns(q_cols, &after_q[..after_q.len() - trimmed.len()])
            .saturating_sub(q_cols);
        if cols < cur.indent_cols {
            break;
        }
        if let Some(prev) = syntax::parse_list_line(line)
            && prev.quote_depth == cur.quote_depth
            && prev.indent_cols == cur.indent_cols
        {
            if let syntax::ListMarkerKind::Ordered {
                number, delimiter, ..
            } = prev.kind
                && delimiter == cur_delim
            {
                prev_num = Some(number);
            }
            break;
        }
        if cols == cur.indent_cols {
            break;
        }
    }
    let target = prev_num?.checked_add(1)?;
    if target == cur_num || target > syntax::MAX_ORDERED_MARKER {
        return None;
    }
    let digits = cur.bullet.len() - 1;
    let start = cur.quote.len();
    Some((
        start..start + cur.indent.len() + digits,
        format!("{}{target}", cur.indent),
    ))
}

// Staged rows are the only source of truth for the next marker. Do not
// duplicate every transformed line just to look back at its prefix.
struct LineMap {
    line: usize,
    insert_start_byte: usize,
    old_prefix_end_byte: usize,
    new_prefix_end_byte: usize,
    old_line_len_bytes: usize,
    new_line_len_bytes: usize,
}

struct ShiftedLines {
    prior: Vec<String>,
    rows: Vec<String>,
    maps: Vec<LineMap>,
    bytes: usize,
}

impl ShiftedLines {
    fn new(rope: &Rope, first: usize) -> Self {
        Self {
            prior: lines_above(rope, first),
            rows: vec![],
            maps: vec![],
            bytes: 0,
        }
    }

    fn above(&self) -> impl Iterator<Item = &str> {
        self.rows
            .iter()
            .rev()
            .chain(&self.prior)
            .take(enter::LOOKBACK)
            .scan(CONTEXT_BYTES, |remaining, row| {
                *remaining = remaining.checked_sub(row.len() + 1)?;
                Some(row.as_str())
            })
    }

    fn push(
        &mut self,
        line: usize,
        old_len: usize,
        text: String,
        old_prefix: usize,
        new_prefix: usize,
    ) {
        if !self.rows.is_empty() {
            self.bytes += 1;
        }
        self.maps.push(LineMap {
            line,
            insert_start_byte: self.bytes,
            old_prefix_end_byte: old_prefix,
            new_prefix_end_byte: new_prefix,
            old_line_len_bytes: old_len,
            new_line_len_bytes: text.len(),
        });
        self.bytes += text.len();
        self.rows.push(text);
    }

    fn move_children(
        &mut self,
        rope: &Rope,
        cur: usize,
        old: syntax::ParsedListLine<'_>,
        new_content_col: usize,
    ) -> usize {
        let quote_depth = old.quote_depth;
        let old_content_col = old.content_col();
        let mut last_consumed = cur;
        let mut blanks = 0usize;
        let mut in_fence = old
            .task
            .is_none()
            .then(|| ListFence::open(old.rest))
            .flatten();
        for c in cur + 1..rope.len_lines() {
            let child = line_text(rope, c);
            let Some(tail) = syntax::strip_n_quotes(&child, quote_depth) else {
                break;
            };
            let q_bytes = child.len() - tail.len();
            let head = &child[..q_bytes];
            if in_fence.is_none() && tail.trim().is_empty() {
                blanks += 1;
                continue;
            }
            let q_cols = syntax::indent_columns(head);
            let tail_trimmed = tail.trim_start_matches([' ', '\t']);
            let tail_ws = &tail[..tail.len() - tail_trimmed.len()];
            let child_cols = syntax::advance_columns(q_cols, tail_ws).saturating_sub(q_cols);
            if !tail_trimmed.is_empty() && child_cols < old_content_col {
                break;
            }
            let indent = child_cols.saturating_sub(old_content_col);
            if let Some(delimiter) = in_fence {
                if delimiter.closes(tail_trimmed, indent) {
                    in_fence = None;
                }
            } else if indent <= 3 {
                in_fence = ListFence::open(tail_trimmed);
            }
            if blanks > 0 {
                for b_idx in c - blanks..c {
                    let b_text = line_text(rope, b_idx);
                    let b_len = b_text.len();
                    self.push(b_idx, b_len, b_text, b_len, b_len);
                }
                blanks = 0;
            }
            let (shifted, old_pre, new_pre) = if tail.trim().is_empty() {
                let len = child.len();
                (child.clone(), len, len)
            } else if tail_ws.contains('\t') || new_content_col < old_content_col {
                let delta = new_content_col as isize - old_content_col as isize;
                let target_cols = (child_cols as isize + delta).max(0) as usize;
                let new_ws = " ".repeat(target_cols);
                let old_pre = q_bytes + tail_ws.len();
                let new_pre = q_bytes + new_ws.len();
                (format!("{head}{new_ws}{tail_trimmed}"), old_pre, new_pre)
            } else {
                let pad = " ".repeat(new_content_col - old_content_col);
                let old_pre = q_bytes;
                let new_pre = q_bytes + pad.len();
                (format!("{head}{pad}{tail}"), old_pre, new_pre)
            };
            self.push(c, child.len(), shifted, old_pre, new_pre);
            last_consumed = c;
        }

        last_consumed
    }
}

// A later parent or a changed delimiter ends the preceding numbering scope.
type Siblings = std::collections::BTreeMap<(usize, usize, u8), String>;

#[derive(Default)]
struct Numbering {
    removed: Siblings,
    inserted: Siblings,
}

impl Numbering {
    fn remove(&mut self, item: &syntax::ParsedListLine<'_>, line: &str) {
        let key = (item.quote_depth, item.indent_cols, item.delimiter_byte());
        self.removed.entry(key).or_insert_with(|| line.to_owned());
    }

    fn observe(&mut self, item: &syntax::ParsedListLine<'_>, line: &str) {
        let (quote, cols, delim) = (item.quote_depth, item.indent_cols, item.delimiter_byte());
        for anchors in [&mut self.removed, &mut self.inserted] {
            anchors.retain(|&(q, c, d), _| {
                q < quote || (q == quote && (c < cols || (c == cols && d == delim)))
            });
        }
        if item.is_ordered() {
            self.removed.remove(&(quote, cols, delim));
            self.inserted.insert((quote, cols, delim), line.to_owned());
        }
    }

    fn following(self, below: impl Iterator<Item = String> + Clone) -> Vec<enter::NumberingEdit> {
        // Pull rows only while numbering needs them. Unordered lists don't
        // visit the rest of a long note and a boundary ends the scan.
        let mut changes = Vec::new();
        for line in self.removed.into_values() {
            changes.extend(enter::renumber_after_removal(&line, below.clone()));
        }
        for line in self.inserted.into_values() {
            changes.extend(enter::renumber(&line, below.clone()));
        }
        changes.sort_by_key(|(i, range, _)| (*i, range.start));
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_scan_following_rows_inside_an_affected_ordered_list() {
        let tail = std::iter::from_fn(|| -> Option<String> {
            panic!("list operation read past its numbering scope");
        });
        let mut bullets = Numbering::default();
        let bullet = "- 笔记";
        bullets.observe(&syntax::parse_list_line(bullet).unwrap(), bullet);
        assert!(bullets.following(tail.clone()).is_empty());

        let mut ordered = Numbering::default();
        let item = "1. 笔记";
        ordered.observe(&syntax::parse_list_line(item).unwrap(), item);
        let below = ["4. 继续", "- 结束"]
            .map(str::to_owned)
            .into_iter()
            .chain(tail);
        assert_eq!(ordered.following(below), [(0, 0..1, "2".to_owned())]);
    }
}

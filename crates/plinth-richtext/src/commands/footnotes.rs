//! 脚注可以在源文件里夹在两段正文之间，在画面里却排到最后。
//! 编辑时以原文归属为准。插入引用和追加定义共用一个撤销单元。
use super::*;
use std::collections::BTreeSet;

/// 在选区的原文末尾插入引用，保留选中的字，光标移至文末的定义。
pub fn plan_insert_footnote(rope: &Rope, selection: Selection, crlf: bool) -> Transaction {
    let at = selection.to().min(rope.len_chars());
    let marker = format!("[^{}]", next_number(rope));
    let newline = if crlf { "\r\n" } else { "\n" };
    // 只有引用右侧留下的换行能分隔定义。文末已有两个换行时，
    // 在它们前后插入同一引用，所需的新换行数分别是零和二。
    let suffix = rope.slice(at.max(rope.len_chars().saturating_sub(4))..);
    let tail = Cow::<str>::from(suffix);
    let count = match tail
        .strip_suffix("\r\n")
        .or_else(|| tail.strip_suffix(['\n', '\r']))
    {
        None => 2,
        Some(before) if before.ends_with(['\n', '\r']) => 0,
        Some(_) => 1,
    };
    let definition = format!("{}{marker}: ", newline.repeat(count));
    let eof = rope.len_chars() + marker.chars().count();
    let caret = eof + definition.chars().count();
    Transaction::new(
        vec![
            Change {
                start: at,
                removed: String::new(),
                inserted: marker,
            },
            Change {
                start: eof,
                removed: String::new(),
                inserted: definition,
            },
        ],
        selection,
        Selection::point(caret),
        EditKind::Other,
    )
}

// 连尚未配对的数字引用也要避开，以免给旧引用接上错误的定义。
// 不把整份 Rope 复制成字符串。遇到最大编号，改取第一个空号。
fn next_number(rope: &Rope) -> u64 {
    let mut numbers = BTreeSet::new();
    for line in rope.lines() {
        let text = Cow::<str>::from(line);
        for part in text.split("[^").skip(1) {
            if let Some((label, _)) = part.split_once(']')
                && let Ok(id) = label.parse::<u64>()
            {
                numbers.insert(id);
            }
        }
    }
    if let Some(next) = numbers.last().copied().unwrap_or(0).checked_add(1) {
        return next;
    }
    let mut gap = 1;
    for &id in numbers.range(1..) {
        if id != gap {
            break;
        }
        gap += 1;
    }
    gap
}

/// 可编辑预览中的脚注命令。先查真正插入引用的那一端，确认引用、定义都成立后
/// 才提交两处改动。直接敲字和源码模式不经过这层检查。
pub fn plan_live_footnote(
    src: &SourceBridge<'_>,
    selection: Selection,
    crlf: bool,
) -> Option<Transaction> {
    let opts = src.parsed.parse_options;
    if !opts.footnotes {
        return None;
    }
    let rope = src.rope;
    let at = selection.to().min(rope.len_chars());
    let byte = rope.char_to_byte(at);
    let (mut text, local) = command_text(src, at, byte)?;
    if splits_label(&text, local) {
        return None;
    }
    let txn = plan_insert_footnote(rope, selection, crlf);
    let [reference, definition] = txn.changes.as_slice() else {
        return None;
    };
    let marker = &reference.inserted;
    text.insert_str(local, marker);
    text.push_str(&definition.inserted);
    // 规划器使用全文没有用过的编号。如果标记进了行内代码、地址，或文末
    // 的未闭合围栏吞下了定义，语法解析器就不会产生这条脚注引用。
    let span = plinth_markdown::syntax::footnote_reference_at(&text, local, opts)?;
    (span == (local..local + marker.len())).then_some(txn)
}

// 原文很长时，只拼接当前块和可能吞下定义的末块。不能通过旧叶子
// 来确认刚粘贴的 --- 是普通文字还是分隔线。
fn command_text(src: &SourceBridge<'_>, at: usize, byte: usize) -> Option<(String, usize)> {
    use crate::mapping::COMMAND_PARSE_BYTES;
    let rope = src.rope;
    let n = rope.len_bytes();
    let fresh = src.is_fresh();
    let leaf = fresh.then(|| src.leaf_at(byte)).flatten();
    if leaf.as_ref().is_some_and(|l| !l.kind.is_prose())
        || (fresh && definitions::protects_marker(src, byte))
    {
        return None;
    }
    let window = if n <= COMMAND_PARSE_BYTES {
        0..n
    } else if fresh {
        let row = rope.char_to_line(at);
        let line = rope.line_to_byte(row)..rope.line_to_byte(row + 1);
        let range = leaf
            .and_then(|l| {
                [l.range, l.leaf]
                    .into_iter()
                    .find(|r| r.start <= byte && byte <= r.end && r.len() <= COMMAND_PARSE_BYTES)
            })
            .unwrap_or(line);
        let start = rope.line_to_byte(rope.byte_to_line(range.start));
        let end = rope.line_to_byte(rope.byte_to_line(range.end.saturating_sub(1).max(byte)) + 1);
        if end - start > COMMAND_PARSE_BYTES {
            return None;
        }
        start..end
    } else {
        src.selection_window(Selection::point(at))?
    };
    let offset = byte.checked_sub(window.start)?;
    let mut text = rope.byte_slice(window.clone()).to_string();
    if !text.is_char_boundary(offset) {
        return None;
    }
    // 解析落后时，先从当前文字确认块类型。
    if !fresh {
        let current = plinth_markdown::parse_with_options(&text, src.parsed.parse_options);
        let piece = Rope::from_str(&text);
        let now = SourceBridge::current(&piece, &current);
        if definitions::protects_marker(&now, offset)
            || now
                .leaf_at(offset)
                .is_some_and(|leaf| !leaf.kind.is_prose())
        {
            return None;
        }
    }
    append_tail(src, window.end, &mut text)?;
    Some((text, offset))
}

// 长文只读当前文字附近时，引用的定义可能不在窗口里。
// 已经成对的 [^标签] 和 [文字][标签] 都不能从标签中间拆开。
fn splits_label(text: &str, at: usize) -> bool {
    let Some(left) = text[..at].rfind('[') else {
        return false;
    };
    let inner = &text[left + 1..];
    if !inner.starts_with('^') && !text[..left].ends_with(']') {
        return false;
    }
    if text[..left]
        .bytes()
        .rev()
        .take_while(|&b| b == b'\\')
        .count()
        % 2
        == 1
    {
        return false;
    }
    inner
        .find([']', '[', '\r', '\n'])
        .is_some_and(|i| left + 1 + i >= at && inner.as_bytes()[i] == b']')
}

// 核对可能吞下文末定义的最后一块。大段正文无需跟着光标反复复制。
// 末尾也在本轮编辑中改过时，只用能证明上文完整的当前原文。
fn append_tail(src: &SourceBridge<'_>, end: usize, text: &mut String) -> Option<()> {
    use crate::mapping::COMMAND_PARSE_BYTES;
    let rope = src.rope;
    let n = rope.len_bytes();
    if end == n {
        return Some(());
    }
    let start = if !src.unchanged_suffix(end) {
        src.selection_window(Selection::point(rope.len_chars()))?
            .start
    } else if let Some(leaf) = src
        .parsed
        .leaves
        .last()
        .filter(|leaf| !leaf.kind.is_prose())
    {
        let start = src.shift_parsed(leaf.range.start);
        let row = rope.line_to_byte(rope.byte_to_line(start));
        if row < end {
            return Some(());
        }
        if n - row > COMMAND_PARSE_BYTES {
            return fenced_lines(rope, start..n)?.closed.then_some(());
        }
        row
    } else {
        return Some(());
    };
    if start > end {
        text.push_str("\n\n");
    }
    text.extend(rope.byte_slice(start.max(end)..).chars());
    Some(())
}

#[cfg(test)]
mod tests;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(text: &str, at: usize, crlf: bool) -> String {
        let mut rope = Rope::from_str(text);
        let tx = plan_insert_footnote(&rope, Selection::point(at), crlf);
        tx.apply(&mut rope);
        assert_eq!(tx.after, Selection::point(rope.len_chars()));
        rope.to_string()
    }

    #[test]
    fn a_missing_closing_bracket_and_the_largest_number_do_not_steal_an_earlier_reference() {
        let text = format!("未完成 [^ [^1] [^3] [^{}]", u64::MAX);
        assert_eq!(insert(&text, 0, false), format!("[^2]{text}\n\n[^2]: "));
        let text = "甲[^没有结束[^5]";
        assert_eq!(insert(text, 1, false), "甲[^6][^没有结束[^5]\n\n[^6]: ");
    }

    #[test]
    fn only_the_breaks_after_the_reference_separate_the_definition() {
        for nl in ["\n", "\r\n"] {
            for before in 0..=3 {
                for after in 0..=3 {
                    let left = format!("月亮🌙{}", nl.repeat(before));
                    let text = format!("{left}{}", nl.repeat(after));
                    assert_eq!(
                        insert(&text, left.chars().count(), nl == "\r\n"),
                        format!("{left}[^1]{}[^1]: ", nl.repeat(after.max(2))),
                        "{text:?} + {before}"
                    );
                }
            }
        }
    }
}

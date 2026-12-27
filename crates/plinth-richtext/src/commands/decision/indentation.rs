use super::*;
use plinth_markdown::list_syntax::{parse_list_line, parse_quote_prefix};

// 全角空格有一个汉字的宽度，在 CommonMark 中属于正文。普通空格或制表符
// 会改变后续行所需的列表缩进列，或把独立段落解析为缩进代码。
pub(super) const PROSE_INDENT: char = '\u{3000}';

impl KeyContext<'_> {
    pub(super) fn prose_indent(
        &self,
        reverse: bool,
        indent: &str,
        tab_width: usize,
    ) -> Option<KeyPlan> {
        let (first, last, caret) = writing::selected_lines(self.rope, self.selection);
        if (first == last && self.leaf.as_ref().is_some_and(|l| !l.prose))
            || (self.leaf.is_none() && crate::context::block_context(self.rope, first).is_some())
        {
            return None;
        }
        let mut changes = Vec::new();
        let mut delta = 0isize;
        let width = if indent == "\t" {
            tab_width
        } else {
            indent.len()
        }
        .max(1);
        for line in first..=last {
            let text = line_text(self.rope, line);
            if caret.is_none() && text.trim().is_empty() {
                continue;
            }
            let quote = parse_quote_prefix(&text).0.len();
            let list = parse_list_line(&text);
            if caret.is_some() && list.is_some_and(|l| l.rest.trim().is_empty()) {
                return None;
            }
            // 列表续段的结构缩进需要随原文保留，整行选区也从正文起点增减。
            let marker = if let Some(list) = list {
                list.editing_start()
            } else if text[quote..].starts_with([' ', '\t']) {
                self.source
                    .as_ref()
                    .and_then(|s| s.list_continuation_bytes(self.rope.line_to_byte(line), &text))
                    .unwrap_or(quote)
            } else {
                quote
            };
            let heading = enter::atx_heading_prefix_len(&text[marker..]);
            let start = marker + heading.unwrap_or(0);
            let body = &text[start..];
            let leading = body.len() - body.trim_start_matches([' ', '\t', PROSE_INDENT]).len();
            let end = start + leading;
            let at = caret.unwrap_or(start).min(text.len());
            if at < start {
                return None;
            }
            // 已有缩进代码和混合选区中的非正文块不可当作可编辑的段首。
            if list.is_none()
                && heading.is_none()
                && plinth_markdown::list_syntax::indent_columns(
                    &body[..body.len() - body.trim_start_matches([' ', '\t']).len()],
                ) >= 4
            {
                continue;
            }
            if first != last
                && self.source.as_ref().is_some_and(|s| {
                    s.leaf_at(self.rope.line_to_byte(line) + text.len())
                        .is_some_and(|l| !l.prose)
                })
            {
                continue;
            }
            let (pos, removed, inserted) = if reverse {
                let Some(range) = outdent_range(&text, start..end, at, width) else {
                    continue;
                };
                (range.start, text[range].to_owned(), String::new())
            } else {
                if at > end && list.is_none() {
                    return None;
                }
                let unit = if heading.is_some() || at > end {
                    indent.to_owned()
                } else {
                    PROSE_INDENT.to_string()
                };
                (at, String::new(), unit)
            };
            let start = (self.rope.line_to_char(line) + text[..pos].chars().count())
                .checked_add_signed(delta)?;
            delta += inserted.chars().count() as isize - removed.chars().count() as isize;
            changes.push(Change {
                start,
                removed,
                inserted,
            });
        }
        if changes.is_empty() {
            return (!self.selection.is_empty()).then_some(KeyPlan::Consume);
        }
        let after = plinth_core::edit::shift_selection(self.selection, &changes);
        Some(KeyPlan::Indent(Transaction::new(
            changes,
            self.selection,
            after,
            EditKind::Other,
        )))
    }
}

// 段首选区从空白右侧回退。光标紧跟空白时则从光标回退，不能越过结构前缀。
fn outdent_range(
    text: &str,
    leading: Range<usize>,
    at: usize,
    width: usize,
) -> Option<Range<usize>> {
    let right = if at > leading.start && text[..at].ends_with([' ', '\t', PROSE_INDENT]) {
        at
    } else {
        leading.end
    };
    let before = &text[leading.start..right];
    let bytes = match before.chars().next_back()? {
        PROSE_INDENT => PROSE_INDENT.len_utf8(),
        '\t' => 1,
        ' ' => before
            .bytes()
            .rev()
            .take(width)
            .take_while(|&b| b == b' ')
            .count(),
        _ => return None,
    };
    Some(right - bytes..right)
}

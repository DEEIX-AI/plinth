//! 行内触发检测、徽标目标定位与候选提交规划器。

use plinth_core::Selection;
pub use plinth_markdown::Alert;
use plinth_markdown::paragraph;
pub use plinth_markdown::paragraph::{Target as LinkTarget, WikiTarget};
use ropey::Rope;

use super::{EditPlan, chars_in};
use crate::mapping::line_text;

/// 触发候选的对象类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    /// Markdown 链接或图片目标（`[...](...)`）。
    Link(LinkTarget),
    /// 双链目标（`[[...]]`）。
    WikiLink(WikiTarget),
    /// Callout 提示块类型。
    Callout,
    /// 斜杠写作命令（`/`）。
    Command,
    /// 代码围栏语言。
    CodeLanguage,
}

/// 在光标前检测到的行内触发上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineTrigger {
    /// 触发关键词起始位置的文档字符偏移。
    pub start_char: usize,
    /// 触发对象类型。
    pub kind: TriggerKind,
    /// 已输入的过滤查询词。
    pub query: String,
}

/// 命中的 Callout 徽标原文目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalloutBadgeTarget {
    /// 当前的 Callout 类型。
    pub alert: Alert,
    /// 类型标识起始位置（紧跟 `[!` 之后）的文档字符偏移。
    pub start_char: usize,
    /// `[!...]` 结束位置的文档字符偏移。
    pub end_char: usize,
}

/// 命中的代码块语言徽标原文目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeLanguageBadgeTarget {
    /// 当前语言标识。
    pub query: String,
    /// 语言标识起始字符偏移。
    pub start_char: usize,
    /// 语言标识结束字符偏移。
    pub end_char: usize,
}

/// 基于光标前的局部文本识别行内触发上下文；`allow_slash` 控制是否在正文区域允许 `/` 命令触发。
pub fn detect_inline_trigger(
    rope: &Rope,
    caret_char: usize,
    look_back: usize,
    allow_slash: bool,
) -> Option<InlineTrigger> {
    let caret = caret_char.min(rope.len_chars());
    let line = rope.char_to_line(caret);
    let from = rope.line_to_char(line).max(caret.saturating_sub(look_back));
    let before = rope.slice(from..caret).to_string();

    let (start_byte, kind) = if let Some((start, target)) = paragraph::link_target(&before) {
        (start, TriggerKind::Link(target))
    } else if let Some((start, target)) = paragraph::wiki_link_target(&before) {
        (start, TriggerKind::WikiLink(target))
    } else if let Some(start) = paragraph::code_fence_lang(&before)
        && {
            let above: Vec<String> = (0..line).map(|l| line_text(rope, l)).collect();
            paragraph::is_opening_fence_line(above.iter().map(String::as_str))
        }
    {
        (start, TriggerKind::CodeLanguage)
    } else if let Some(start) = paragraph::callout_kind_target(&before) {
        (start, TriggerKind::Callout)
    } else if allow_slash {
        let at = paragraph::slash(&before)?;
        let len = before[at..].chars().next()?.len_utf8();
        (at + len, TriggerKind::Command)
    } else {
        return None;
    };

    let query = before[start_byte..].to_owned();
    let start_char = from + before[..start_byte].chars().count();
    Some(InlineTrigger {
        start_char,
        kind,
        query,
    })
}

/// 从预览渲染中的提示字节偏移向上查找 Callout 头行并定位可替换范围。
pub fn locate_callout_badge(rope: &Rope, hint_byte: usize) -> Option<CalloutBadgeTarget> {
    let hint_line = rope.byte_to_line(hint_byte.min(rope.len_bytes()));
    let mut header = None;
    for l in (hint_line.saturating_sub(64)..=hint_line).rev() {
        let text = line_text(rope, l);
        if let Some(parsed) = paragraph::callout_header(&text) {
            header = Some((l, text, parsed));
            break;
        }
        if paragraph::quote_parts(&text).is_none() {
            break;
        }
    }
    let (line, line_str, header) = header?;
    let line_start = rope.line_to_char(line);
    let start_char = line_start + line_str[..header.marker.start + 2].chars().count();
    let end_char = line_start + line_str[..header.marker.end].chars().count();
    Some(CalloutBadgeTarget {
        alert: header.alert,
        start_char,
        end_char,
    })
}

/// 从代码块围栏字节偏移定位第一行上的语言标识及字符范围。
pub fn locate_code_language_badge(
    rope: &Rope,
    fence_byte: usize,
) -> Option<CodeLanguageBadgeTarget> {
    let line = rope.byte_to_line(fence_byte.min(rope.len_bytes()));
    let line_str = line_text(rope, line);
    let span = paragraph::fence_language_span(&line_str)?;
    let line_start = rope.line_to_char(line);
    let start_char = line_start + line_str[..span.start].chars().count();
    let end_char = line_start + line_str[..span.end].chars().count();
    let query = line_str[span].to_owned();
    Some(CodeLanguageBadgeTarget {
        query,
        start_char,
        end_char,
    })
}

/// 当尚无完整异步解析结果时，仅扫描 `#`、反引号、`~` 开头行提取 ATX 标题列表。
pub fn extract_atx_headings(rope: &Rope) -> Vec<(u8, String, String)> {
    let lines: Vec<String> = rope
        .lines()
        .filter(|l| matches!(l.chars().find(|&c| c != ' '), Some('#' | '`' | '~')))
        .map(|l| l.to_string())
        .collect();
    paragraph::headings(lines.iter().map(String::as_str))
}

/// 规划代码块语言候选提交的原子替换方案（包括补全后自动折入正文首行）。
pub fn plan_accept_code_language(
    rope: &Rope,
    start_char: usize,
    lang_id: &str,
    from_badge: bool,
    crlf: bool,
) -> Option<EditPlan> {
    let line = rope.char_to_line(start_char.min(rope.len_chars()));
    let line_str = line_text(rope, line);
    let span = paragraph::fence_language_span(&line_str)?;
    let line_start = rope.line_to_char(line);
    if start_char != line_start + line_str[..span.start].chars().count() {
        return None;
    }
    let next_line = line + 1;
    let next_str = (next_line < rope.len_lines()).then(|| line_text(rope, next_line));
    let (body_prefix, next_prefix_chars) =
        paragraph::fence_language_accept(&line_str, next_str.as_deref());
    let token_end = line_start + line_str[..span.end].chars().count();
    let (end, insert, caret_col) = match body_prefix.as_deref() {
        Some(prefix) if !from_badge => {
            // 补全进入正文时，把开围栏剩余的信息保留在换行之前。
            let suffix = &line_str[span.end..];
            (
                line_start + line_str.chars().count(),
                format!("{lang_id}{suffix}\n{prefix}"),
                Some(prefix.chars().count()),
            )
        }
        Some(_) => (token_end, lang_id.to_owned(), None),
        None => (
            token_end,
            lang_id.to_owned(),
            next_str.as_ref().map(|_| next_prefix_chars),
        ),
    };
    let caret = match (body_prefix.is_some(), caret_col, next_str.as_deref()) {
        (true, Some(_), _) if !from_badge => start_char + chars_in(&insert, insert.len(), crlf),
        (false, Some(col), Some(next_text)) => {
            let line_len = next_text.chars().count();
            let shifted_next_start =
                rope.line_to_char(next_line) - (token_end - start_char) + lang_id.chars().count();
            shifted_next_start + col.min(line_len)
        }
        _ => start_char + lang_id.chars().count(),
    };
    Some(EditPlan {
        replace: start_char..end,
        insert,
        selection: Selection::point(caret),
        paste: true,
        slide: false,
    })
}

/// 规划 Callout 提示块类型修改或转为普通引用的原子替换方案。
pub fn plan_accept_callout(
    rope: &Rope,
    start_char: usize,
    caret_char: usize,
    alert: Option<Alert>,
    from_badge: bool,
    crlf: bool,
) -> Option<EditPlan> {
    let line = rope.char_to_line(start_char.min(rope.len_chars()));
    let line_str = line_text(rope, line);
    let line_start = rope.line_to_char(line);
    if from_badge {
        let header = paragraph::callout_header(&line_str)?;
        return Some(match alert {
            Some(new_alert) => {
                let from = line_start + line_str[..header.marker.start].chars().count();
                let to = line_start + line_str[..header.marker.end].chars().count();
                let replacement = format!("[!{}]", new_alert.tag());
                let caret = from + replacement.chars().count();
                EditPlan {
                    replace: from..to,
                    insert: replacement,
                    selection: Selection::point(caret),
                    paste: true,
                    slide: false,
                }
            }
            None => {
                let trailing = &line_str[header.trailing.clone()];
                let next_line_quote = (line + 1 < rope.len_lines())
                    .then(|| {
                        let next_str = line_text(rope, line + 1);
                        paragraph::quote_parts(&next_str).map(|(q, _, _)| q.chars().count())
                    })
                    .flatten();
                if trailing.trim().is_empty()
                    && let Some(quote_chars) = next_line_quote
                {
                    let next_start = rope.line_to_char(line + 1);
                    EditPlan {
                        replace: line_start..next_start,
                        insert: String::new(),
                        selection: Selection::point(line_start + quote_chars),
                        paste: true,
                        slide: false,
                    }
                } else if trailing.trim().is_empty() {
                    let from = line_start + line_str[..header.marker.start].chars().count();
                    let to = line_start + line_str[..header.marker.end].chars().count();
                    EditPlan {
                        replace: from..to,
                        insert: String::new(),
                        selection: Selection::point(from),
                        paste: true,
                        slide: false,
                    }
                } else {
                    let skip_space = usize::from(trailing.starts_with(' '));
                    let from = line_start + line_str[..header.marker.start].chars().count();
                    let to =
                        line_start + line_str[..header.marker.end + skip_space].chars().count();
                    EditPlan {
                        replace: from..to,
                        insert: String::new(),
                        selection: Selection::point(from),
                        paste: true,
                        slide: false,
                    }
                }
            }
        });
    }

    let new_alert = alert?;
    let caret = caret_char.min(rope.len_chars());
    let has_close = caret < rope.len_chars() && rope.char(caret) == ']';
    let quote = paragraph::quote_parts(&line_str).map_or("", |(q, _, _)| q);
    let after_caret_empty = caret >= line_start + line_str.chars().count()
        || (has_close && caret + 1 >= line_start + line_str.chars().count());
    let next_quoted =
        line + 1 < rope.len_lines() && paragraph::quote_parts(&line_text(rope, line + 1)).is_some();
    let tag = new_alert.tag();
    let (insert, end_caret) = if after_caret_empty && !next_quoted {
        let text = format!("{tag}]\n{quote}");
        let c = start_char + chars_in(&text, text.len(), crlf);
        (text, c)
    } else {
        let text = format!("{tag}]");
        let c = start_char + text.chars().count();
        (text, c)
    };
    let replace_to = caret + usize::from(has_close);
    Some(EditPlan {
        replace: start_char..replace_to,
        insert,
        selection: Selection::point(end_caret),
        paste: true,
        slide: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(rope: &Rope, plan: &EditPlan, crlf: bool) -> String {
        let insert = if crlf {
            plan.insert.replace('\n', "\r\n")
        } else {
            plan.insert.clone()
        };
        let mut s = rope.to_string();
        let a = rope.char_to_byte(plan.replace.start);
        let b = rope.char_to_byte(plan.replace.end);
        s.replace_range(a..b, &insert);
        s
    }

    #[test]
    fn detect_inline_trigger_covers_links_fences_callouts_and_slash() {
        let rope = Rope::from_str("See [note](dir/fi");
        let t = detect_inline_trigger(&rope, rope.len_chars(), 512, true).unwrap();
        assert_eq!(t.kind, TriggerKind::Link(LinkTarget::File));
        assert_eq!(t.query, "dir/fi");

        let rope = Rope::from_str("See [[#节");
        let t = detect_inline_trigger(&rope, rope.len_chars(), 512, true).unwrap();
        assert_eq!(t.kind, TriggerKind::WikiLink(WikiTarget::Heading));
        assert_eq!(t.query, "节");

        let rope = Rope::from_str("See [[笔记");
        let t = detect_inline_trigger(&rope, rope.len_chars(), 512, true).unwrap();
        assert_eq!(t.kind, TriggerKind::WikiLink(WikiTarget::Note));
        assert_eq!(t.query, "笔记");

        let open_fence = Rope::from_str("```ru");
        let t = detect_inline_trigger(&open_fence, open_fence.len_chars(), 512, true).unwrap();
        assert_eq!(t.kind, TriggerKind::CodeLanguage);
        assert_eq!(t.query, "ru");

        let close_fence = Rope::from_str("```rust\n```\n");
        assert!(
            detect_inline_trigger(&close_fence, close_fence.len_chars() - 1, 512, true).is_none()
        );

        let callout = Rope::from_str("> [!wa");
        let t = detect_inline_trigger(&callout, callout.len_chars(), 512, true).unwrap();
        assert_eq!(t.kind, TriggerKind::Callout);
        assert_eq!(t.query, "wa");

        let slash = Rope::from_str("/yy");
        assert!(detect_inline_trigger(&slash, slash.len_chars(), 512, false).is_none());
        let t = detect_inline_trigger(&slash, slash.len_chars(), 512, true).unwrap();
        assert_eq!(t.kind, TriggerKind::Command);
        assert_eq!(t.query, "yy");
    }

    #[test]
    fn badge_target_locators_resolve_callout_and_code_fence() {
        let md = "> [!WARNING] 标题\n> 正文中文\n\n```typescript\nlet x = 1;\n```\n";
        let rope = Rope::from_str(md);
        let hint = md.find("正文").unwrap();
        let callout = locate_callout_badge(&rope, hint).unwrap();
        assert_eq!(callout.alert, Alert::Warning);
        assert_eq!(
            rope.slice(callout.start_char..callout.end_char).to_string(),
            "WARNING]"
        );

        let fence = md.find("```typescript").unwrap();
        let lang = locate_code_language_badge(&rope, fence).unwrap();
        assert_eq!(lang.query, "typescript");
        assert_eq!(
            rope.slice(lang.start_char..lang.end_char).to_string(),
            "typescript"
        );
    }

    #[test]
    fn plan_accept_code_language_handles_inline_badge_and_crlf() {
        let rope = Rope::from_str("```ru\n```");
        let plan = plan_accept_code_language(&rope, 3, "rust", false, false).unwrap();
        let next = apply(&rope, &plan, false);
        assert_eq!(next, "```rust\n\n```");
        assert_eq!(plan.selection, Selection::point(8));

        let rope_crlf = Rope::from_str("```ru\r\n```\r\n");
        let plan = plan_accept_code_language(&rope_crlf, 3, "rust", false, true).unwrap();
        let next = apply(&rope_crlf, &plan, true);
        assert_eq!(next, "```rust\r\n\r\n```\r\n");
        assert_eq!(plan.selection, Selection::point(9));

        let badge = Rope::from_str("```rust\nlet a = 1;\n```");
        let plan = plan_accept_code_language(&badge, 3, "python", true, false).unwrap();
        let next = apply(&badge, &plan, false);
        assert_eq!(next, "```python\nlet a = 1;\n```");
        assert_eq!(plan.selection, Selection::point(10));
    }

    #[test]
    fn plan_accept_callout_handles_badge_and_inline_variants() {
        let badge = Rope::from_str("> [!NOTE]\n> 正文");
        let target = locate_callout_badge(&badge, 0).unwrap();
        let replace =
            plan_accept_callout(&badge, target.start_char, 0, Some(Alert::Tip), true, false)
                .unwrap();
        assert_eq!(apply(&badge, &replace, false), "> [!TIP]\n> 正文");

        let strip_to_next =
            plan_accept_callout(&badge, target.start_char, 0, None, true, false).unwrap();
        assert_eq!(apply(&badge, &strip_to_next, false), "> 正文");
        assert_eq!(strip_to_next.selection, Selection::point(2));

        let badge_same_line = Rope::from_str("> [!NOTE] 同行");
        let t2 = locate_callout_badge(&badge_same_line, 0).unwrap();
        let strip_inline =
            plan_accept_callout(&badge_same_line, t2.start_char, 0, None, true, false).unwrap();
        assert_eq!(apply(&badge_same_line, &strip_inline, false), "> 同行");

        let inline_crlf = Rope::from_str("> [!no");
        let plan = plan_accept_callout(&inline_crlf, 4, 6, Some(Alert::Note), false, true).unwrap();
        assert_eq!(apply(&inline_crlf, &plan, true), "> [!NOTE]\r\n> ");
        assert_eq!(plan.selection, Selection::point(13));
    }
}

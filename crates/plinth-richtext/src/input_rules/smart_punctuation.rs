//! 智能标点与符号自动替换规则（智能引号、智能破折号、常见短序列替换为排版符号）。

use plinth_core::{Change, EditKind, Selection, Transaction};
use ropey::Rope;

use super::InputRulePlan;
use crate::mapping::{LiveLeaf, line_text};

pub(crate) fn is_protected_typing_position(
    rope: &Rope,
    caret_char: usize,
    leaf: Option<&LiveLeaf>,
) -> bool {
    if leaf.is_some_and(|l| !l.prose && !l.table) {
        return true;
    }
    let caret_char = caret_char.min(rope.len_chars());
    let caret = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret);

    // YAML 属性头内（含首行与结束分隔行）跳过智能替换。
    let mut body_start_line = 0usize;
    if rope.len_lines() > 1 && line_text(rope, 0).trim() == "---" {
        for idx in 1..rope.len_lines() {
            if matches!(line_text(rope, idx).trim(), "---" | "...") {
                if line <= idx {
                    return true;
                }
                body_start_line = idx + 1;
                break;
            }
        }
    }

    // 围栏代码块与公式块内跳过。
    let mut fence: Option<(char, usize)> = None;
    for idx in body_start_line..=line {
        let cur = line_text(rope, idx);
        let trimmed = cur.trim_start_matches(' ');
        let indent = cur.len() - trimmed.len();
        if let Some((mark, open_len)) = fence {
            if idx == line {
                return true;
            }
            if indent <= 3 {
                let is_close = if mark == '$' {
                    trimmed.trim_end() == "$$"
                } else {
                    let count = trimmed.chars().take_while(|&c| c == mark).count();
                    count >= open_len && trimmed.trim_end().len() == count * mark.len_utf8()
                };
                if is_close {
                    fence = None;
                }
            }
        } else if indent <= 3 {
            let trimmed_end = trimmed.trim_end();
            if trimmed_end == "$$" {
                if idx == line {
                    return true;
                }
                fence = Some(('$', 2));
            } else if let Some(first @ ('`' | '~')) = trimmed_end.chars().next() {
                let count = trimmed_end.chars().take_while(|&c| c == first).count();
                if count >= 3 && (first != '`' || !trimmed_end[count..].contains('`')) {
                    if idx == line {
                        return true;
                    }
                    fence = Some((first, count));
                }
            }
        }
    }

    let text = line_text(rope, line);
    let at = (caret - rope.line_to_byte(line)).min(text.len());
    is_protected_inline_prefix(&text[..at])
}

/// Checks whether the current line prefix ends inside unclosed inline code, math, link destination,
/// HTML tag, or bare URL token.
pub fn is_protected_inline_prefix(before: &str) -> bool {
    let bytes = before.as_bytes();
    let mut i = 0usize;
    let mut code_ticks: Option<usize> = None;
    let mut in_math = false;
    let mut link_dest_depth = 0usize;
    let mut in_html_tag = false;
    let mut escaped = false;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(open_len) = code_ticks {
            if b == b'`' {
                let mut end = i + 1;
                while end < bytes.len() && bytes[end] == b'`' {
                    end += 1;
                }
                if end - i == open_len {
                    code_ticks = None;
                }
                i = end;
            } else {
                i += 1;
            }
            continue;
        }
        if in_html_tag {
            if b == b'>' {
                in_html_tag = false;
            }
            i += 1;
            continue;
        }
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            i += 1;
            continue;
        }
        if link_dest_depth > 0 {
            if b == b'(' {
                link_dest_depth += 1;
            } else if b == b')' {
                link_dest_depth -= 1;
            }
            i += 1;
            continue;
        }
        if b == b'`' {
            let mut end = i + 1;
            while end < bytes.len() && bytes[end] == b'`' {
                end += 1;
            }
            code_ticks = Some(end - i);
            i = end;
            continue;
        }
        if b == b'$' {
            if !in_math {
                let after = bytes.get(i + 1).copied();
                if after.is_some_and(|n| !n.is_ascii_whitespace() && n != b'$') {
                    in_math = true;
                }
            } else {
                let prev = before[..i].chars().next_back();
                if prev.is_some_and(|c| !c.is_whitespace()) {
                    in_math = false;
                }
            }
            i += 1;
            continue;
        }
        if !in_math && b == b']' && bytes.get(i + 1) == Some(&b'(') {
            link_dest_depth = 1;
            i += 2;
            continue;
        }
        if !in_math
            && b == b'<'
            && bytes
                .get(i + 1)
                .is_some_and(|&n| n.is_ascii_alphabetic() || n == b'/' || n == b'!')
        {
            in_html_tag = true;
            i += 1;
            continue;
        }
        i += 1;
    }

    if code_ticks.is_some() || in_math || link_dest_depth > 0 || in_html_tag {
        return true;
    }

    let token = before
        .rsplit(|c: char| {
            c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\'' | '<' | '（' | '【' | '「')
        })
        .next()
        .unwrap_or("");
    token.starts_with("https://") || token.starts_with("http://") || token.starts_with("www.")
}

/// 当启用智能引号与括号自动配对、且光标紧贴自动补全的右弯引号左侧时，再次输入直引号直接向右跳过。
pub fn plan_smart_quote_skip(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    inserted: &str,
    smart_quotes: bool,
    auto_pair_brackets: bool,
) -> Option<Selection> {
    if !smart_quotes
        || !auto_pair_brackets
        || !selection.is_empty()
        || !matches!(inserted, "\"" | "'")
        || is_protected_typing_position(rope, selection.head, leaf)
    {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    if caret_char >= rope.len_chars() {
        return None;
    }
    let next = rope.char(caret_char);
    if (inserted == "\"" && next == '”') || (inserted == "'" && next == '’') {
        Some(Selection::point(caret_char + 1))
    } else {
        None
    }
}

fn is_smart_quote_opening(prev: Option<char>) -> bool {
    prev.is_none_or(|p| {
        p.is_whitespace()
            || matches!(
                p,
                '(' | '[' | '{' | '—' | '–' | '/' | '（' | '【' | '《' | '「' | '『' | '“' | '‘'
            )
    })
}

fn before_smart_quote_gap(next: Option<char>) -> bool {
    next.is_none_or(|n| {
        n.is_whitespace()
            || matches!(
                n,
                ')' | ']'
                    | '}'
                    | ','
                    | ';'
                    | ':'
                    | '.'
                    | '!'
                    | '?'
                    | '）'
                    | '】'
                    | '》'
                    | '」'
                    | '』'
                    | '，'
                    | '。'
                    | '；'
                    | '：'
                    | '！'
                    | '？'
                    | '、'
            )
    })
}

/// 规划智能引号转换事务：按上下文把 `"` / `'` 转为弯引号（可选自动补全右侧弯引号）。
pub fn plan_smart_quote_rule(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    inserted: &str,
    smart_quotes: bool,
    auto_pair_brackets: bool,
) -> Option<InputRulePlan> {
    if !smart_quotes
        || !selection.is_empty()
        || !matches!(inserted, "\"" | "'")
        || is_protected_typing_position(rope, selection.head, leaf)
    {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    let prev = caret_char.checked_sub(1).map(|idx| rope.char(idx));
    if prev == Some('\\') {
        return None;
    }
    let next = (caret_char < rope.len_chars()).then(|| rope.char(caret_char));
    let opening = is_smart_quote_opening(prev);
    let replacement = match inserted {
        "\"" if opening && auto_pair_brackets && before_smart_quote_gap(next) => "“”",
        "\"" if opening => "“",
        "\"" => "”",
        "'" if opening && auto_pair_brackets && before_smart_quote_gap(next) => "‘’",
        "'" if opening => "‘",
        _ => "’",
    };

    let after_raw = caret_char + 1;
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: inserted.to_owned(),
        }],
        selection,
        Selection::point(after_raw),
        EditKind::Typing,
    );
    let transform = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: inserted.to_owned(),
            inserted: replacement.to_owned(),
        }],
        Selection::point(after_raw),
        Selection::point(caret_char + 1),
        EditKind::Other,
    );
    Some(InputRulePlan { raw, transform })
}

/// 规划智能破折号转换事务：`--` -> `–`（en dash）、`–-` -> `—`（em dash），跳过分隔线与表格分隔行。
pub fn plan_smart_dash_rule(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    inserted: &str,
    enabled: bool,
) -> Option<InputRulePlan> {
    if !enabled
        || !selection.is_empty()
        || inserted != "-"
        || is_protected_typing_position(rope, selection.head, leaf)
    {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    let caret = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret);
    let text = line_text(rope, line);
    let at = (caret - rope.line_to_byte(line)).min(text.len());
    let before = &text[..at];

    if before
        .trim_start_matches(' ')
        .chars()
        .all(|c| c == '-' || c == '–')
    {
        return None;
    }
    let trimmed = before.trim_start();
    if trimmed.starts_with('|') && trimmed.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
        return None;
    }
    if before.ends_with("<!") || before.ends_with("<!-") {
        return None;
    }

    let (trigger_bytes, replacement) = if before.ends_with('–') {
        ('–'.len_utf8(), "—")
    } else {
        let prefix = before.strip_suffix('-')?;
        if prefix.ends_with('-') || prefix.ends_with('\\') {
            return None;
        }
        (1, "–")
    };

    let start_char = rope.byte_to_char(caret - trigger_bytes);
    let removed = format!("{}{inserted}", &before[before.len() - trigger_bytes..]);
    let after_raw = caret_char + 1;
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: "-".to_owned(),
        }],
        selection,
        Selection::point(after_raw),
        EditKind::Typing,
    );
    let transform = Transaction::new(
        vec![Change {
            start: start_char,
            removed,
            inserted: replacement.to_owned(),
        }],
        Selection::point(after_raw),
        Selection::point(start_char + 1),
        EditKind::Other,
    );
    Some(InputRulePlan { raw, transform })
}

/// 规划常见文本替换规则（`...` -> `…`、`->` -> `→`、`<->` -> `↔`、`!=` -> `≠`、`(c)` -> `©` 等）。
pub fn plan_text_replacement_rule(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    inserted: &str,
    enabled: bool,
) -> Option<InputRulePlan> {
    const TABLE: &[(&str, &str)] = &[
        ("<->", "↔"),
        ("←>", "↔"),
        ("...", "…"),
        ("->", "→"),
        ("<-", "←"),
        ("=>", "⇒"),
        ("!=", "≠"),
        (">=", "≥"),
        ("<=", "≤"),
        ("(c)", "©"),
        ("(C)", "©"),
        ("(r)", "®"),
        ("(R)", "®"),
        ("(tm)", "™"),
        ("(TM)", "™"),
    ];
    if !enabled
        || !selection.is_empty()
        || inserted.is_empty()
        || inserted.contains(['\n', '\r'])
        || is_protected_typing_position(rope, selection.head, leaf)
    {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    let caret = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret);
    let text = line_text(rope, line);
    let at = (caret - rope.line_to_byte(line)).min(text.len());
    let before = &text[..at];
    let combined = format!("{before}{inserted}");

    let &(pattern, replacement) = TABLE.iter().find(|&&(pat, _)| combined.ends_with(pat))?;
    if pattern == "->" && (before.ends_with("--") || before.ends_with("<!-")) {
        return None;
    }
    let keep_prefix_bytes = combined.len() - pattern.len();
    if before[..keep_prefix_bytes.min(before.len())].ends_with('\\') {
        return None;
    }
    let already_in_before = pattern.len().saturating_sub(inserted.len());
    let start_char = rope.byte_to_char(caret - already_in_before);

    // 当括号自动配对已在光标右侧留出 `)` 时（如 `(c|)` 接着输入 `)`），跳过并消费右侧的 `)`。
    if inserted == ")"
        && text[at..].starts_with(')')
        && matches!(pattern, "(c)" | "(C)" | "(r)" | "(R)" | "(tm)" | "(TM)")
    {
        let after_raw = caret_char + 1;
        let raw = Transaction::new(
            vec![Change {
                start: caret_char,
                removed: ")".to_owned(),
                inserted: ")".to_owned(),
            }],
            selection,
            Selection::point(after_raw),
            EditKind::Typing,
        );
        let transform = Transaction::new(
            vec![Change {
                start: start_char,
                removed: pattern.to_owned(),
                inserted: replacement.to_owned(),
            }],
            Selection::point(after_raw),
            Selection::point(start_char + replacement.chars().count()),
            EditKind::Other,
        );
        return Some(InputRulePlan { raw, transform });
    }

    let after_raw = caret_char + inserted.chars().count();
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: inserted.to_owned(),
        }],
        selection,
        Selection::point(after_raw),
        EditKind::Typing,
    );
    let transform = Transaction::new(
        vec![Change {
            start: start_char,
            removed: pattern.to_owned(),
            inserted: replacement.to_owned(),
        }],
        Selection::point(after_raw),
        Selection::point(start_char + replacement.chars().count()),
        EditKind::Other,
    );
    Some(InputRulePlan { raw, transform })
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_core::History;

    fn run_rule(text: &str, plan: InputRulePlan) -> (Rope, History, Selection) {
        let mut rope = Rope::from_str(text);
        let mut history = History::default();
        plan.raw.apply(&mut rope);
        let after_raw = plan.raw.after;
        history.push(plan.raw);
        plan.transform.apply(&mut rope);
        let after_transform = plan.transform.after;
        history.push(plan.transform);
        assert_ne!(after_raw, Selection::point(usize::MAX));
        (rope, history, after_transform)
    }

    #[test]
    fn smart_quotes_convert_pair_apostrophe_skip_and_undo() {
        let rope = Rope::from_str("");
        let plan = plan_smart_quote_rule(&rope, Selection::point(0), None, "\"", true, true)
            .expect("opening double quote should pair with curly quotes");
        let (mut buf, mut hist, sel) = run_rule("", plan);
        assert_eq!(buf.to_string(), "“”");
        assert_eq!(sel, Selection::point(1));
        assert_eq!(
            plan_smart_quote_skip(&buf, sel, None, "\"", true, true),
            Some(Selection::point(2))
        );
        hist.undo(&mut buf);
        assert_eq!(buf.to_string(), "\"");
        hist.undo(&mut buf);
        assert_eq!(buf.to_string(), "");

        // Apostrophe inside word becomes right curly single quote without pairing.
        let apo = Rope::from_str("don");
        let apo_plan = plan_smart_quote_rule(&apo, Selection::point(3), None, "'", true, true)
            .expect("apostrophe after letter should become ’");
        let (apo_buf, _, apo_sel) = run_rule("don", apo_plan);
        assert_eq!(apo_buf.to_string(), "don’");
        assert_eq!(apo_sel, Selection::point(4));

        // Closing quote with auto-pair disabled stays single `”`.
        let close = Rope::from_str("hello");
        let close_plan =
            plan_smart_quote_rule(&close, Selection::point(5), None, "\"", true, false)
                .expect("closing quote should become ”");
        let (close_buf, _, _) = run_rule("hello", close_plan);
        assert_eq!(close_buf.to_string(), "hello”");
    }

    #[test]
    fn smart_dashes_convert_en_em_and_guard_hr_tables_and_comments() {
        let s1 = "a -";
        let r1 = Rope::from_str(s1);
        let p1 = plan_smart_dash_rule(&r1, Selection::point(3), None, "-", true)
            .expect("-- after word should become en dash");
        let (mut b1, mut h1, sel1) = run_rule(s1, p1);
        assert_eq!(b1.to_string(), "a –");
        assert_eq!(sel1, Selection::point(3));
        h1.undo(&mut b1);
        assert_eq!(b1.to_string(), "a --");

        let p2 = plan_smart_dash_rule(&Rope::from_str("a –"), Selection::point(3), None, "-", true)
            .expect("–- should become em dash");
        let (mut b2, mut h2, sel2) = run_rule("a –", p2);
        assert_eq!(b2.to_string(), "a —");
        assert_eq!(sel2, Selection::point(3));
        h2.undo(&mut b2);
        assert_eq!(b2.to_string(), "a –-");

        // Horizontal rule, table delimiter, and HTML comment stay intact.
        for guarded in ["--", "| --", "<!-"] {
            let r = Rope::from_str(guarded);
            let pos = guarded.chars().count();
            assert!(
                plan_smart_dash_rule(&r, Selection::point(pos), None, "-", true).is_none(),
                "should guard: {guarded:?}"
            );
        }
    }

    #[test]
    fn text_replacements_handle_symbols_and_auto_closed_parens() {
        for (before, typed, expected, undo1) in [
            ("wait..", ".", "wait…", "wait..."),
            ("a -", ">", "a →", "a ->"),
            ("a <", "-", "a ←", "a <-"),
            ("a =", ">", "a ⇒", "a =>"),
            ("a !", "=", "a ≠", "a !="),
            ("a >", "=", "a ≥", "a >="),
            ("a <", "=", "a ≤", "a <="),
        ] {
            let r = Rope::from_str(before);
            let pos = before.chars().count();
            let plan = plan_text_replacement_rule(&r, Selection::point(pos), None, typed, true)
                .unwrap_or_else(|| panic!("expected replacement for {before:?} + {typed:?}"));
            let (mut b, mut h, _) = run_rule(before, plan);
            assert_eq!(b.to_string(), expected);
            h.undo(&mut b);
            assert_eq!(b.to_string(), undo1);
        }

        let bidir_before = "a <-";
        let r_bidir = Rope::from_str(bidir_before);
        let p_bidir = plan_text_replacement_rule(&r_bidir, Selection::point(4), None, ">", true)
            .expect("<-> should become ↔");
        let (mut b_bidir, mut h_bidir, _) = run_rule(bidir_before, p_bidir);
        assert_eq!(b_bidir.to_string(), "a ↔");
        h_bidir.undo(&mut b_bidir);
        assert_eq!(b_bidir.to_string(), "a <->");

        let arrow_then_gt = Rope::from_str("a ←");
        let p_arrow_gt =
            plan_text_replacement_rule(&arrow_then_gt, Selection::point(3), None, ">", true)
                .expect("←> should become ↔");
        let (b_arrow_gt, _, _) = run_rule("a ←", p_arrow_gt);
        assert_eq!(b_arrow_gt.to_string(), "a ↔");

        // Auto-paired `(c|)` + `)` -> `©` cleanly consuming closing paren.
        let paired = Rope::from_str("(c)");
        let p_copy = plan_text_replacement_rule(&paired, Selection::point(2), None, ")", true)
            .expect("(c) should become ©");
        let (mut b_copy, mut h_copy, sel_copy) = run_rule("(c)", p_copy);
        assert_eq!(b_copy.to_string(), "©");
        assert_eq!(sel_copy, Selection::point(1));
        h_copy.undo(&mut b_copy);
        assert_eq!(b_copy.to_string(), "(c)");

        // Protected HTML comment close `-->` is not converted to `—` or `→`.
        let html_comment = Rope::from_str("<!-- x --");
        assert!(
            plan_text_replacement_rule(&html_comment, Selection::point(9), None, ">", true)
                .is_none()
        );
    }
}

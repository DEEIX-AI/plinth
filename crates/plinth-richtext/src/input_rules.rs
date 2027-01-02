//! 可单步撤销的 Markdown 输入规则引擎。
//!
//! 每条输入规则在触发时产出两条连续的原子事务（[`InputRulePlan`]）：
//! 1. [`InputRulePlan::raw`]：记录用户实际键入的原始输入（如空格、第三个围栏字符或换行）；
//! 2. [`InputRulePlan::transform`]：以 [`EditKind::Other`] 记录自动结构转换，使其在撤销栈中
//!    独立于前一步键入，绝不合并。
//!
//! 由此保证按第 1 次撤销只退回自动转换、保留用户原始输入；按第 2 次撤销才撤回原始输入。

use plinth_core::{Change, EditKind, LineEnding, Lines, Selection, Transaction};
use plinth_markdown::{
    cells,
    enter::{self, Fence},
};
use ropey::Rope;

use crate::mapping::{LiveLeaf, line_end, line_text};

mod smart_punctuation;
pub use smart_punctuation::{
    is_protected_inline_prefix, plan_smart_dash_rule, plan_smart_quote_rule, plan_smart_quote_skip,
    plan_text_replacement_rule,
};

/// 单条输入规则产出的两段式原子事务：先提交原始输入，再提交可独立撤销的结构转换。
#[derive(Debug, Clone)]
pub struct InputRulePlan {
    /// 用户原始键入对应的事务。
    pub raw: Transaction,
    /// 自动结构转换对应的事务（固定为 [`EditKind::Other`]，不与前一步合并）。
    pub transform: Transaction,
}

impl InputRulePlan {
    /// 检查第一步原始输入涉及的字符范围是否满足宿主编辑限制（如大文件或保护区校验）。
    pub fn raw_range(&self) -> Option<(usize, usize)> {
        let change = self.raw.changes.first()?;
        Some((change.start, change.start + change.removed.chars().count()))
    }
}

/// 围栏开行末尾按回车时的规则判定结果。
#[derive(Debug, Clone)]
pub enum FenceEnterRule {
    /// 下方已有闭围栏，只需按开行的容器前缀换行。
    Closed,
    /// 需要自动补全闭围栏（原始换行 + 可独立撤销的闭围栏插入）。
    AutoClose(Box<InputRulePlan>),
}

// A leading rule can also be a divider. Protect incomplete metadata only
// while the lines before the shortcut still look like property entries.
fn unfinished_properties(rope: &Rope, line: usize) -> bool {
    if line == 0 {
        return false;
    }
    let first = rope.line(0);
    let sep = match first.to_string().trim() {
        "---" => ':',
        "+++" => '=',
        _ => return false,
    };
    if crate::context::frontmatter_end_line(rope).is_some() {
        return false;
    }
    let mut property = false;
    for raw in rope.lines().take(line).skip(1) {
        let s = raw.to_string();
        let t = s.trim();
        if t.is_empty() {
            if !property {
                return false;
            }
            continue;
        }
        if t.starts_with('#')
            || (property && (s.starts_with(char::is_whitespace) || t.starts_with("- ")))
        {
            continue;
        }
        if !t.split_once(sep).is_some_and(|(k, rest)| {
            !k.trim().is_empty()
                && (sep == '=' || rest.is_empty() || rest.starts_with(char::is_whitespace))
        }) {
            return false;
        }
        property = true;
    }
    line == 1 || property
}

/// 规划空格触发的行首输入规则（如 `[]` / `-[]` / `- [` + 空格 -> `- [ ] `）。
///
/// 第 1 次撤销还原为用户敲完空格后的原文（如 `[] `），第 2 次撤销再撤回该空格。
pub fn plan_space_input_rule(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    line_ending: LineEnding,
) -> Option<InputRulePlan> {
    plan_space_input_rule_with(rope, selection, leaf, line_ending, true)
}

/// 规划空格触发的行首输入规则（如 `[]` / `-[]` / `- [` + 空格 -> `- [ ] `）；
/// `cjk_shortcuts` 为真时同时支持行首 `＃`、`＞`、`1、`、`【】`、`·` 等全角符号触发。
pub fn plan_space_input_rule_with(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    line_ending: LineEnding,
    cjk_shortcuts: bool,
) -> Option<InputRulePlan> {
    if !selection.is_empty() || leaf.is_some_and(|l| !l.kind.is_prose()) {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    let caret = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret);
    let text = line_text(rope, line);
    let at = (caret - rope.line_to_byte(line)).min(text.len());
    let (a_char, b_char, inserted_raw) =
        if let Some(edit) = allowed_task_input(&text[..at], &text[at..], cjk_shortcuts) {
            (
                rope.byte_to_char(caret - edit.before),
                rope.byte_to_char(caret + edit.after),
                edit.text,
            )
        } else if cjk_shortcuts
            && let Some((before_bytes, replace)) = fullwidth_block_prefix(&text[..at])
        {
            (rope.byte_to_char(caret - before_bytes), caret_char, replace)
        } else {
            return None;
        };
    if unfinished_properties(rope, line)
        || !crate::context::cursor_context(rope, caret_char, leaf).is_prose()
    {
        return None;
    }
    let after_raw_caret = caret_char + 1;
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: " ".to_owned(),
        }],
        selection,
        Selection::point(after_raw_caret),
        EditKind::Typing,
    );

    let mut removed = String::new();
    removed.push_str(&rope.slice(a_char..caret_char).to_string());
    removed.push(' ');
    removed.push_str(&rope.slice(caret_char..b_char).to_string());
    let inserted = inserted_raw.replace('\n', line_ending.as_str());
    let after_transform_caret = a_char + inserted.chars().count();
    let transform = Transaction::new(
        vec![Change {
            start: a_char,
            removed,
            inserted,
        }],
        Selection::point(after_raw_caret),
        Selection::point(after_transform_caret),
        EditKind::Other,
    );

    Some(InputRulePlan { raw, transform })
}

fn allowed_task_input(before: &str, after: &str, cjk_shortcuts: bool) -> Option<enter::Edit> {
    let edit = enter::task(before, after)?;
    let has_fullwidth = before.contains('【') || after.starts_with('】');
    if has_fullwidth {
        if !cjk_shortcuts {
            return None;
        }
        let parsed = plinth_markdown::list_syntax::parse_list_line(before);
        if parsed.is_none() && enter::margin_columns(before).1 > 3 {
            return None;
        }
    }
    Some(edit)
}

fn fullwidth_block_prefix(before: &str) -> Option<(usize, String)> {
    let indent_trimmed = before.trim_start_matches(' ');
    let indent_len = before.len() - indent_trimmed.len();
    if indent_len <= 3 && !indent_trimmed.is_empty() {
        let hash_count = indent_trimmed.chars().take_while(|&c| c == '＃').count();
        if (1..=6).contains(&hash_count) && hash_count * '＃'.len_utf8() == indent_trimmed.len() {
            return Some((indent_trimmed.len(), format!("{} ", "#".repeat(hash_count))));
        }
        let quote_count = indent_trimmed.chars().take_while(|&c| c == '＞').count();
        if quote_count >= 1 && quote_count * '＞'.len_utf8() == indent_trimmed.len() {
            return Some((
                indent_trimmed.len(),
                format!("{} ", ">".repeat(quote_count)),
            ));
        }
        if matches!(indent_trimmed, "·" | "•" | "—") {
            return Some((indent_trimmed.len(), "- ".to_owned()));
        }
    }
    if plinth_markdown::list_syntax::parse_list_line(before).is_some() {
        return None;
    }
    let (quote_len, indent_len2) = enter::margins(before);
    if enter::margin_columns(before).1 > 3 {
        return None;
    }
    let body = &before[quote_len + indent_len2..];
    let digits_len = body.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=9).contains(&digits_len) {
        return None;
    }
    let sep = &body[digits_len..];
    if !matches!(sep, "、" | "．") {
        return None;
    }
    Some((body.len(), format!("{}. ", &body[..digits_len])))
}

fn fence_line<'a>(rope: &Rope, line: usize, text: &'a str) -> Option<enter::FenceLine<'a>> {
    enter::FenceLine::new(text, |margin| {
        let above = crate::commands::lines_above(rope, line);
        enter::item_continuation_bytes(margin, above.iter().map(String::as_str))
    })
}

/// 规划行首输入第三个 `` ` `` 或 `~` 时自动补全闭围栏的两段式事务。
///
/// 第 1 次撤销移除自动补全的闭围栏，保留用户输入的三个围栏字符；第 2 次撤销撤回输入字符。
pub fn plan_fence_char_rule(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    mark: &str,
    line_ending: LineEnding,
) -> Option<InputRulePlan> {
    if !selection.is_empty() {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    let caret = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret);
    let on_leaf_first_line =
        leaf.is_none_or(|l| l.kind.is_prose() || rope.byte_to_line(l.leaf.start) == line);
    if !on_leaf_first_line {
        return None;
    }
    let current = line_text(rope, line);
    let at = (caret - rope.line_to_byte(line)).min(current.len());

    // If the user opened an eager fence with ``` and then closes an inline code span on the same
    // opening line (` ```code``` `), retract the speculative empty closing fence right below it.
    if mark == "`"
        && line + 1 < rope.len_lines()
        && let Some((open_end, expected_close)) =
            fence_line(rope, line, &current).and_then(|opening| opening.backtick_close())
        && at > open_end
        && !current[open_end..at].chars().all(|c| c == '`')
        && !current[open_end..].contains('`')
        && line_text(rope, line + 1).trim_end_matches(' ') == expected_close
    {
        let after_mark = caret_char + 1;
        let raw = Transaction::new(
            vec![Change {
                start: caret_char,
                removed: String::new(),
                inserted: "`".to_owned(),
            }],
            selection,
            Selection::point(after_mark),
            EditKind::Typing,
        );
        let del_start = line_end(rope, line);
        let del_end = line_end(rope, line + 1);
        let removed = rope.slice(del_start..del_end).to_string();
        let transform = Transaction::new(
            vec![Change {
                start: del_start + 1,
                removed,
                inserted: String::new(),
            }],
            Selection::point(after_mark),
            Selection::point(after_mark),
            EditKind::Other,
        );
        return Some(InputRulePlan { raw, transform });
    }

    if leaf.is_some_and(|l| !l.kind.is_prose()) {
        return None;
    }
    let typed = format!("{}{mark}", &current[..at]);
    if typed.len() - typed.trim_end_matches(mark).len() != 3 * mark.len() {
        return None;
    }
    let below = (line + 1..rope.len_lines()).map(|l| line_text(rope, l));
    let tail = match fence_line(rope, line, &typed)?.complete(&current[at..], below)? {
        Fence::Open { tail, .. } => tail,
        Fence::Closed => return None,
    };

    let after_mark = caret_char + mark.chars().count();
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: mark.to_owned(),
        }],
        selection,
        Selection::point(after_mark),
        EditKind::Typing,
    );
    let tail_inserted = tail.replace('\n', line_ending.as_str());
    let transform = Transaction::new(
        vec![Change {
            start: after_mark,
            removed: String::new(),
            inserted: tail_inserted,
        }],
        Selection::point(after_mark),
        Selection::point(after_mark),
        EditKind::Other,
    );

    Some(InputRulePlan { raw, transform })
}

/// 规划围栏开行末尾回车时的闭围栏自动补全。
///
/// - 返回 `None`：当前位置不是围栏开行，交由普通正文回车处理；
/// - 返回 `Some(FenceEnterRule::Closed)`：下方已闭合，只插入内容行；
/// - 返回 `Some(FenceEnterRule::AutoClose(plan))`：先提交换行与续行前缀，再提交可独立撤销的闭围栏。
pub fn plan_fence_enter_rule(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    line_ending: LineEnding,
) -> Option<FenceEnterRule> {
    if !selection.is_empty() {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    let line = rope.char_to_line(caret_char);
    if leaf.is_some_and(|l| !l.kind.is_prose() && rope.byte_to_line(l.leaf.start) != line) {
        return None;
    }
    let byte = rope.char_to_byte(caret_char);
    let start = rope.line_to_byte(line);
    let before = rope.byte_slice(start..byte).to_string();
    if !before.contains(['`', '~', '$']) {
        return None;
    }
    let line_str = line_text(rope, line);
    let after = &line_str[(byte - start).min(line_str.len())..];
    let below = (line + 1..rope.len_lines()).map(|l| line_text(rope, l));
    let fence = fence_line(rope, line, &before)?.complete(after, below)?;
    let (head, tail) = match fence {
        Fence::Open { head, tail } => (head, tail),
        Fence::Closed => return Some(FenceEnterRule::Closed),
    };

    let ending = line_ending.as_str();
    let head_inserted = head.replace('\n', ending);
    let tail_inserted = tail.replace('\n', ending);
    let after_head = caret_char + head_inserted.chars().count();
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: head_inserted,
        }],
        selection,
        Selection::point(after_head),
        EditKind::Other,
    );
    let transform = Transaction::new(
        vec![Change {
            start: after_head,
            removed: String::new(),
            inserted: tail_inserted,
        }],
        Selection::point(after_head),
        Selection::point(after_head),
        EditKind::Other,
    );

    Some(FenceEnterRule::AutoClose(Box::new(InputRulePlan {
        raw,
        transform,
    })))
}

/// 规划在独立分隔线行（`---` / `***` / `___`）末尾按回车时的两段式空行分隔规则。
///
/// 第 1 次撤销移除自动补齐的空段分隔换行，保留用户按下的回车；第 2 次撤销撤回回车本身。
pub fn plan_rule_enter_rule(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    line_ending: LineEnding,
) -> Option<InputRulePlan> {
    if !selection.is_empty() || leaf.is_some_and(|l| l.kind.is_table()) {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    let caret = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret);
    if let Some(l) = leaf
        && !l.kind.is_prose()
        && rope.byte_to_line(l.leaf.start.min(rope.len_bytes())) != line
    {
        return None;
    }
    if line > 0
        && line_text(rope, 0).trim() == "---"
        && (1..line).all(|l| !line_text(rope, l).trim().is_empty())
    {
        return None;
    }
    let text = line_text(rope, line);
    let at = (caret - rope.line_to_byte(line)).min(text.len());
    if !text[at..].trim().is_empty() {
        return None;
    }
    let before = &text[..at];
    let indent = before.len() - before.trim_start_matches(' ').len();
    let trimmed = before.trim();
    let marker @ ('-' | '*' | '_') = trimmed.chars().next()? else {
        return None;
    };
    let marker_count = trimmed.chars().filter(|&c| c == marker).count();
    if indent >= 4 || marker_count < 3 || !trimmed.chars().all(|c| c == marker || c == ' ') {
        return None;
    }
    if marker == '-' && line > 0 && !line_text(rope, line - 1).trim().is_empty() {
        return None;
    }
    // 后文已有的分隔行属于原文。本次回车产生独立的正文段，撤销时也只收回新增换行。
    let ending = line_ending.as_str().to_owned();
    let step = ending.chars().count();
    let after_raw = caret_char + step;
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: ending.clone(),
        }],
        selection,
        Selection::point(after_raw),
        EditKind::Typing,
    );
    let transform = Transaction::new(
        vec![Change {
            start: after_raw,
            removed: String::new(),
            inserted: ending,
        }],
        Selection::point(after_raw),
        Selection::point(after_raw + step),
        EditKind::Other,
    );

    Some(InputRulePlan { raw, transform })
}

fn ends_with_unescaped_pipe(s: &str) -> bool {
    if !s.ends_with('|') {
        return false;
    }
    let backslashes = s[..s.len() - 1]
        .bytes()
        .rev()
        .take_while(|&b| b == b'\\')
        .count();
    backslashes % 2 == 0
}

/// 规划在快捷表头行（如 `| 列1 | 列2 |`）末尾按回车自动补齐分隔行与首数据行的两段式规则。
///
/// 第 1 次撤销移除自动生成的分隔行与空数据行并保留回车；第 2 次撤销撤回回车。
pub fn plan_table_header_enter_rule(
    rope: &Rope,
    leaf: Option<&LiveLeaf>,
    selection: Selection,
    line_ending: LineEnding,
) -> Option<InputRulePlan> {
    if !selection.is_empty() || leaf.is_some_and(|l| !l.kind.is_prose()) {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    let caret = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret);
    let text = line_text(rope, line);
    let at = (caret - rope.line_to_byte(line)).min(text.len());
    let trailing = &text[at..];
    if !trailing.trim().is_empty() {
        return None;
    }
    let before = &text[..at];
    let lead_spaces = before.len() - before.trim_start_matches(' ').len();
    let trimmed = before.trim();
    if lead_spaces > 3
        || !trimmed.starts_with('|')
        || trimmed.len() < 3
        || !ends_with_unescaped_pipe(trimmed)
        || cells::is_delimiter(trimmed)
    {
        return None;
    }
    let row = cells::cells(leaf.map(|l| l.parse_options).unwrap_or_default(), trimmed);
    if row.len() < 2
        || row
            .iter()
            .all(|c| trimmed[c.content.clone()].trim().is_empty())
    {
        return None;
    }
    if line + 1 < rope.len_lines() && cells::is_delimiter(&line_text(rope, line + 1)) {
        return None;
    }
    if line > 0 && cells::is_delimiter(&line_text(rope, line - 1)) {
        return None;
    }

    let ending = line_ending.as_str();
    let step = ending.chars().count();
    let after_raw = caret_char + step;
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: ending.to_owned(),
        }],
        selection,
        Selection::point(after_raw),
        EditKind::Typing,
    );

    let cols = row.len();
    let delim = format!("|{}|", vec![" --- "; cols].join("|"));
    let body = format!("|{}", "  |".repeat(cols));
    let inserted = format!("{delim}{ending}{body}");
    let after_caret = after_raw + delim.chars().count() + step + 2;
    let transform = Transaction::new(
        vec![Change {
            start: after_raw,
            removed: trailing.to_owned(),
            inserted,
        }],
        Selection::point(after_raw),
        Selection::point(after_caret),
        EditKind::Other,
    );

    Some(InputRulePlan { raw, transform })
}

/// 在行内格式或配对符号的边缘，返回 Tab / Shift+Tab 的目标字符位置。
/// 调用方先判断编辑模式、选区以及表格、列表等优先于行内跳出的按键规则。
pub fn inline_tab_target(rope: &Rope, caret: usize, reverse: bool) -> Option<usize> {
    inline_tab_target_with_options(rope, caret, reverse, Default::default())
}

pub(crate) fn inline_tab_target_with_options(
    rope: &Rope,
    caret: usize,
    reverse: bool,
    opts: plinth_markdown::ParseOptions,
) -> Option<usize> {
    if caret > rope.len_chars() {
        return None;
    }
    const PAIRS: &[(&str, &str)] = &[
        ("**", "**"),
        ("__", "__"),
        ("~~", "~~"),
        ("==", "=="),
        ("$$", "$$"),
        ("*", "*"),
        ("_", "_"),
        ("`", "`"),
        ("$", "$"),
        ("(", ")"),
        ("[", "]"),
        ("{", "}"),
        ("\"", "\""),
        ("'", "'"),
        ("“", "”"),
        ("‘", "’"),
        ("「", "」"),
        ("『", "』"),
        ("（", "）"),
        ("【", "】"),
        ("《", "》"),
        ("〈", "〉"),
    ];

    let line_idx = rope.line_of(caret);
    let line_start = rope.line_to_char(line_idx);
    let raw_line = rope.line(line_idx).to_string();
    let line = raw_line.trim_end_matches(['\r', '\n']);
    let col_chars = caret.saturating_sub(line_start);
    let col_byte = line
        .char_indices()
        .nth(col_chars)
        .map_or(line.len(), |(b, _)| b);
    let (before, after) = line.split_at(col_byte);

    if !reverse {
        // 仅在链接文字的右边界解析本行。地址内的括号、转义和标题均由 Markdown 决定。
        if after.starts_with("](") && before.contains('[') {
            let syntax = plinth_markdown::syntax::inspect_inline_syntax(line, opts);
            let end = syntax
                .links
                .iter()
                .find(|link| link.editable && link.suffix.start == col_byte)
                .map(|link| link.full.end)
                .or_else(|| {
                    syntax
                        .images
                        .iter()
                        .find(|image| image.full.contains(&col_byte))
                        .map(|image| image.full.end)
                });
            if let Some(end) = end {
                return Some(line_start + line[..end].chars().count());
            }
        }
        PAIRS
            .iter()
            .find(|&&(open, close)| after.starts_with(close) && before.contains(open))
            .map(|&(_, close)| caret + close.chars().count())
    } else {
        PAIRS
            .iter()
            .find(|&&(open, close)| before.ends_with(open) && after.contains(close))
            .map(|&(open, _)| caret.saturating_sub(open.chars().count()))
    }
}

// 补对、越过右侧符号和删除空对必须使用同一套编辑范围与符号集合。
fn inline_pair_caret(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    enabled: bool,
) -> Option<usize> {
    if !enabled || !selection.is_empty() || leaf.is_some_and(|l| !l.kind.uses_text_position()) {
        return None;
    }
    Some(selection.head.min(rope.len_chars()))
}

fn is_inline_delimiter(ch: char) -> bool {
    matches!(ch, '*' | '_' | '`' | '~' | '$')
}

/// 可选（B-05）：行内成对定界符（`*` / `_` / `` ` `` / `~` / `$`）自动补全右侧定界符的两段式事务。
///
/// `enabled` 为假时不触发，确保不影响默认实时输入流；开启后第 1 次撤销移除自动补全的右定界符，
/// 第 2 次撤销移除用户输入的左定界符。
pub fn plan_inline_pair_rule(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    ch: char,
    enabled: bool,
) -> Option<InputRulePlan> {
    let caret_char = inline_pair_caret(rope, selection, leaf, enabled)?;
    if !is_inline_delimiter(ch) {
        return None;
    }
    if caret_char > 0 {
        let prev = rope.char(caret_char - 1);
        if prev == '\\' || (ch == '_' && prev.is_alphanumeric()) {
            return None;
        }
    }
    if caret_char < rope.len_chars() && rope.char(caret_char) == ch {
        return None;
    }
    if ch == '`' && caret_char > 0 && rope.char(caret_char - 1) != '`' {
        let start = rope.line_to_char(rope.char_to_line(caret_char));
        let prefix = rope.slice(start..caret_char).to_string();
        if crate::context::inline_context(&prefix, prefix.len())
            == crate::context::CursorContext::InlineCode
        {
            return None;
        }
    }
    let mark = ch.to_string();
    let after_raw = caret_char + 1;
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: mark.clone(),
        }],
        selection,
        Selection::point(after_raw),
        EditKind::Typing,
    );
    let transform = Transaction::new(
        vec![Change {
            start: after_raw,
            removed: String::new(),
            inserted: mark,
        }],
        Selection::point(after_raw),
        Selection::point(after_raw),
        EditKind::Other,
    );
    Some(InputRulePlan { raw, transform })
}

/// 可选（B-05）：当光标紧贴自动补全的右侧行内定界符左侧时，再次输入相同定界符直接向右跳过。
pub fn plan_inline_pair_skip(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    ch: char,
    enabled: bool,
) -> Option<Selection> {
    let caret_char = inline_pair_caret(rope, selection, leaf, enabled)?;
    if !is_inline_delimiter(ch) {
        return None;
    }
    if caret_char < rope.len_chars() && rope.char(caret_char) == ch {
        Some(Selection::point(caret_char + 1))
    } else {
        None
    }
}

/// 当光标位于空的行内定界符配对中间（`*|`、`_|_` 等）按退格时，一次删除左右两个定界符。
pub fn plan_inline_pair_backspace(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    enabled: bool,
) -> Option<Transaction> {
    let caret_char = inline_pair_caret(rope, selection, leaf, enabled)?;
    if caret_char == 0 || caret_char >= rope.len_chars() {
        return None;
    }
    let open = rope.char(caret_char - 1);
    let close = rope.char(caret_char);
    if open != close || !is_inline_delimiter(open) {
        return None;
    }
    if caret_char >= 2 && rope.char(caret_char - 2) == '\\' {
        return None;
    }
    let start = caret_char - 1;
    let removed = rope.slice(start..caret_char + 1).to_string();
    Some(Transaction::new(
        vec![Change {
            start,
            removed,
            inserted: String::new(),
        }],
        selection,
        Selection::point(start),
        EditKind::Other,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_core::History;
    use plinth_markdown as markdown;

    use crate::mapping::SourceBridge;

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
    fn space_task_rule_undoes_transform_first_then_space() {
        for (source, caret, expected_after, expected_undo1) in [
            ("[]", 2, "- [ ] ", "[] "),
            ("-[]", 3, "- [ ] ", "-[] "),
            ("- []", 4, "- [ ] ", "- [] "),
            ("- []", 3, "- [ ] ", "- [ ]"),
        ] {
            let rope = Rope::from_str(source);
            let parsed = markdown::parse(source);
            let leaf =
                SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(rope.char_to_byte(caret));
            let plan = plan_space_input_rule(
                &rope,
                Selection::point(caret),
                leaf.as_ref(),
                LineEnding::Lf,
            )
            .unwrap_or_else(|| panic!("应命中空格任务规则: {source:?}"));

            let (mut buf, mut history, sel) = run_rule(source, plan);
            assert_eq!(buf.to_string(), expected_after, "转换结果: {source:?}");
            assert_eq!(sel, Selection::point(expected_after.chars().count()));

            // 第 1 次撤销：只撤销自动转换，保留用户敲入的空格。
            let r1 = history.undo(&mut buf).expect("应可单步撤销转换");
            assert_eq!(buf.to_string(), expected_undo1, "第 1 次撤销: {source:?}");
            assert_eq!(r1.selection, Selection::point(caret + 1));

            // 第 2 次撤销：撤销空格，恢复原始文本。
            let r2 = history.undo(&mut buf).expect("应可撤销原始空格");
            assert_eq!(buf.to_string(), source, "第 2 次撤销: {source:?}");
            assert_eq!(r2.selection, Selection::point(caret));

            // 两次重做回到转换后的状态。
            assert!(history.redo(&mut buf).is_some());
            assert_eq!(buf.to_string(), expected_undo1);
            assert!(history.redo(&mut buf).is_some());
            assert_eq!(buf.to_string(), expected_after);
        }
    }

    #[test]
    fn fence_enter_rule_handles_caret_between_cr_and_lf_without_panicking() {
        let rope = Rope::from_str("```rust\r\nhello\r\n");
        // 光标落在 `\r` 与 `\n` 之间时，`byte - start` 比去尾后的 `line_text` 长 1，不能越界 panic。
        let caret = "```rust\r".chars().count();
        let _ = plan_fence_enter_rule(&rope, None, Selection::point(caret), LineEnding::CrLf);
    }

    #[test]
    fn inline_tab_target_uses_character_offsets_and_respects_both_edges() {
        let rope = Rope::from_str("前言\n**八点**");
        assert_eq!(inline_tab_target(&rope, 7, false), Some(9));
        assert_eq!(inline_tab_target(&rope, 5, true), Some(3));
        assert_eq!(inline_tab_target(&rope, 6, false), None);
        assert_eq!(inline_tab_target(&rope, 6, true), None);
        let link = Rope::from_str("[这里](笔记.md)");
        assert_eq!(inline_tab_target(&link, 3, false), Some(link.len_chars()));
    }

    #[test]
    fn inline_tab_target_uses_only_the_current_link_span() {
        for link in [
            "[中](文(一).md)",
            r"[中](文\)稿.md)",
            r#"[中](a.md "注)释")"#,
            "[中](<文)稿.md>)",
            "[中]()",
            "![中](图(一).png)",
            "[**中**](a(b(c)))",
        ] {
            let prefix = "上文\r\n> [甲](一) 👩‍💻 ";
            let text = format!("{prefix}{link} 后[乙](二)");
            let at = prefix.chars().count() + link.split_once("](").unwrap().0.chars().count();
            assert_eq!(
                inline_tab_target(&Rope::from_str(&text), at, false),
                Some(prefix.chars().count() + link.chars().count()),
                "{link}"
            );
        }
    }

    #[test]
    fn inline_pair_supports_underscore_with_word_guard_and_backspace_pair_delete() {
        // Underscore pairs at word boundaries but stays inert inside snake_case.
        let rope = Rope::from_str("prefix ");
        let plan = plan_inline_pair_rule(&rope, Selection::point(7), None, '_', true)
            .expect("underscore after space should pair");
        let (mut buf, _hist, sel) = run_rule("prefix ", plan);
        assert_eq!(buf.to_string(), "prefix __");
        assert_eq!(sel, Selection::point(8));

        let snake = Rope::from_str("snake");
        assert!(plan_inline_pair_rule(&snake, Selection::point(5), None, '_', true).is_none());

        let tx = plan_inline_pair_backspace(&buf, sel, None, true)
            .expect("backspace inside empty pair should delete both delimiters");
        tx.apply(&mut buf);
        assert_eq!(buf.to_string(), "prefix ");
        assert_eq!(tx.after, Selection::point(7));

        let escaped = Rope::from_str("\\**");
        assert!(plan_inline_pair_backspace(&escaped, Selection::point(2), None, true).is_none());
    }

    #[test]
    fn space_input_rule_skips_table_cells() {
        let doc = "[] | b\n---|---";
        let rope = Rope::from_str(doc);
        let parsed = plinth_markdown::parse(doc);
        let leaf = crate::mapping::SourceBridge::new(&rope, &parsed, 1, Some(1))
            .leaf_at(2)
            .expect("table leaf");
        assert!(leaf.kind.is_table());
        assert!(
            plan_space_input_rule_with(
                &rope,
                Selection::point(2),
                Some(&leaf),
                LineEnding::Lf,
                true,
            )
            .is_none()
        );
    }

    #[test]
    fn fullwidth_task_and_ordered_rules_respect_link_and_indent_guards() {
        // `【】(url)` is a link-like form, not a task shortcut.
        let link = Rope::from_str("【】(url)");
        assert!(
            plan_space_input_rule_with(&link, Selection::point(2), None, LineEnding::Lf, true,)
                .is_none()
        );

        // All fullwidth task shorthands still convert via `enter::task`.
        for raw in ["【】", "-【】", "- 【】", "【 】", "-【 】"] {
            let rope = Rope::from_str(raw);
            let plan = plan_space_input_rule_with(
                &rope,
                Selection::point(rope.len_chars()),
                None,
                LineEnding::Lf,
                true,
            )
            .unwrap_or_else(|| panic!("expected task rule for {raw:?}"));
            let (buf, _, _) = run_rule(raw, plan);
            assert_eq!(buf.to_string(), "- [ ] ", "unexpected output for {raw:?}");
        }

        // Mismatched ASCII/fullwidth brackets must not trigger.
        let mismatch = Rope::from_str("[x】");
        assert!(
            plan_space_input_rule_with(&mismatch, Selection::point(2), None, LineEnding::Lf, true,)
                .is_none()
        );

        // 4-space indented code blocks must not trigger fullwidth ordered list rule.
        let indented = Rope::from_str("    1、");
        assert!(
            plan_space_input_rule_with(
                &indented,
                Selection::point(indented.len_chars()),
                None,
                LineEnding::Lf,
                true,
            )
            .is_none()
        );

        // cjk_shortcuts == false disables fullwidth task brackets; 4-space bare 【】 is rejected.
        let fw_task = Rope::from_str("【】");
        assert!(
            plan_space_input_rule_with(&fw_task, Selection::point(2), None, LineEnding::Lf, false)
                .is_none()
        );
        let fw_indented = Rope::from_str("    【】");
        assert!(
            plan_space_input_rule_with(
                &fw_indented,
                Selection::point(fw_indented.len_chars()),
                None,
                LineEnding::Lf,
                true,
            )
            .is_none()
        );
    }
}

#[test]
fn closing_single_backtick_after_ime_does_not_open_another_pair() {
    for (text, pair) in [
        ("`abc", false),
        ("`中文", false),
        ("abc", true),
        ("\\`x", true),
        ("`a` ", true),
        ("``", true),
        ("`a\ntext", true),
    ] {
        let rope = Rope::from_str(text);
        assert_eq!(
            plan_inline_pair_rule(&rope, Selection::point(rope.len_chars()), None, '`', true)
                .is_some(),
            pair,
            "{text}"
        );
    }
}

#[test]
fn space_respects_unfinished_metadata_but_not_body_dividers() {
    for (s, trigger) in [
        ("---\n[]", false),
        ("+++\r\n[]", false),
        ("---\n1、", false),
        ("---\ntitle: test\n[]", false),
        ("+++\r\ntitle = 'x'\r\n[]", false),
        ("---\ntitle: test\n---\n[]", true),
        ("---\n\n[]", true),
        ("intro\n---\n[]", true),
    ] {
        let r = Rope::from_str(s);
        assert_eq!(
            plan_space_input_rule(&r, Selection::point(r.len_chars()), None, LineEnding::Lf)
                .is_some(),
            trigger,
            "{s}"
        );
    }
}

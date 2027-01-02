//! 中文写作排版辅助：中英文/数字自动空格（盘古之白）、中文标点配对、直角引号及当前句边界。

use std::ops::Range;

use plinth_core::{Change, EditKind, Selection, Transaction};
use ropey::Rope;

use crate::input_rules::InputRulePlan;
use crate::mapping::{LiveLeaf, line_text};

/// 实时录入时启用的中文排版选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CjkInsertOptions {
    /// 是否自动配对中文括号与引号（`（）` `「」` `『』` `《》` `【】` `〈〉` `“”` `‘’`）。
    pub auto_pair_cjk: bool,
    /// 是否将中文弯引号 `“”` / `‘’` 转换为直角引号 `「」` / `『』`。
    pub corner_quotes: bool,
    /// 是否在中日韩字符与 ASCII 字母/数字之间自动补充空格。
    pub auto_space_cjk: bool,
}

const CJK_PAIRS: &[(char, char)] = &[
    ('（', '）'),
    ('「', '」'),
    ('『', '』'),
    ('《', '》'),
    ('【', '】'),
    ('〈', '〉'),
    ('“', '”'),
    ('‘', '’'),
];

/// 判断字符是否属于中日韩文字（含汉字、平假名、片假名、韩文音节、注音符号）。
pub fn is_cjk(c: char) -> bool {
    plinth_markdown::is_cjk_letter(c)
}

/// 判断相邻两个字符之间是否需要自动补充盘古之白（CJK 与 ASCII 字母数字交界）。
pub fn needs_cjk_space(left: char, right: char) -> bool {
    (is_cjk(left) && right.is_ascii_alphanumeric())
        || (left.is_ascii_alphanumeric() && is_cjk(right))
}

/// 扫描 Markdown 源码，返回不应被自动空格与拼写检查触碰的受保护字节区间（有序且已合并）。
///
/// 覆盖：YAML/TOML Front Matter、围栏代码块、块级公式 `$$...$$`、行内公式 `$...$`、
/// 行内代码 `` `...` ``、Markdown 链接/图片目标 `(url)`、引用链接定义 `[id]: url`、
/// Wiki 链接 `[[...]]`、尖括号自动链接 `<https://...>`、行内 HTML 标签及裸 URL。
pub fn protected_ranges(source: &str) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut pos = 0usize;

    // 1. Front Matter（文件开头第 0 字节起的 --- 或 +++ 块）。
    if let Some(after_fm) = crate::context::frontmatter_end_byte(source) {
        ranges.push(0..after_fm);
        pos = after_fm;
    }

    let mut scanner = crate::context::BlockScanner::default();
    while pos < len {
        let line_start = pos;
        let line_end = source[pos..].find('\n').map_or(len, |rel| pos + rel + 1);
        let line = source[line_start..line_end].trim_end_matches(['\r', '\n']);

        if scanner.scan(line).is_some() {
            if let Some(last) = ranges.last_mut().filter(|r| r.end == line_start) {
                last.end = line_end;
            } else {
                ranges.push(line_start..line_end);
            }
            pos = line_end;
            continue;
        }

        if let Some(url_range) = scan_reference_def(source, line_start, line) {
            ranges.push(url_range);
            pos = line_end;
            continue;
        }

        scan_inline_protected(source, line_start, line_start + line.len(), &mut ranges);
        pos = line_end;
    }

    merge_ranges(ranges)
}

pub(crate) fn scan_reference_def(
    source: &str,
    line_start: usize,
    line: &str,
) -> Option<Range<usize>> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 || !trimmed.starts_with('[') {
        return None;
    }
    let close = trimmed.find("]:")?;
    let offset = line_start + (line.len() - trimmed.len()) + close + 2;
    Some(offset..(line_start + line.len()).min(source.len()))
}

pub(crate) fn scan_inline_protected(
    source: &str,
    line_start: usize,
    line_end: usize,
    out: &mut Vec<Range<usize>>,
) {
    let bytes = source.as_bytes();
    let mut i = line_start;
    while i < line_end {
        match bytes[i] {
            b'\\' => {
                if i + 1 < line_end {
                    let next_len = source[i + 1..].chars().next().map_or(1, char::len_utf8);
                    i += 1 + next_len;
                } else {
                    i += 1;
                }
            }
            b'`' => {
                let tick_len = bytes[i..line_end]
                    .iter()
                    .take_while(|&&b| b == b'`')
                    .count();
                let mut j = i + tick_len;
                let mut found = None;
                while j < line_end {
                    if bytes[j] == b'`' {
                        let run = bytes[j..line_end]
                            .iter()
                            .take_while(|&&b| b == b'`')
                            .count();
                        if run == tick_len {
                            found = Some(j + run);
                            break;
                        }
                        j += run;
                    } else {
                        j += 1;
                    }
                }
                if let Some(end) = found {
                    out.push(i..end);
                    i = end;
                } else {
                    i += tick_len;
                }
            }
            b'$' => {
                if let Some((_, close_end)) = crate::context::find_inline_math_close(
                    &bytes[line_start..line_end],
                    i - line_start,
                ) {
                    let end = line_start + close_end;
                    out.push(i..end);
                    i = end;
                    continue;
                }
                i += 1;
            }
            b'[' => {
                if i + 1 < line_end
                    && bytes[i + 1] == b'['
                    && let Some(rel) = source[i + 2..line_end].find("]]")
                {
                    let end = i + 2 + rel + 2;
                    out.push(i..end);
                    i = end;
                    continue;
                }
                i += 1;
            }
            b']' if i + 1 < line_end && bytes[i + 1] == b'(' => {
                let mut depth = 1usize;
                let mut j = i + 2;
                while j < line_end && depth > 0 {
                    match bytes[j] {
                        b'\\' => j = (j + 2).min(line_end),
                        b'(' => {
                            depth += 1;
                            j += 1;
                        }
                        b')' => {
                            depth -= 1;
                            j += 1;
                        }
                        _ => j += 1,
                    }
                }
                if depth == 0 {
                    out.push((i + 1)..j);
                    i = j;
                    continue;
                }
                i += 1;
            }
            b'<' => {
                if let Some(rel) = source[i + 1..line_end].find('>') {
                    let inner = &source[i + 1..i + 1 + rel];
                    let is_autolink = inner.starts_with("http://")
                        || inner.starts_with("https://")
                        || inner.starts_with("mailto:")
                        || inner.contains('@');
                    let is_tag = inner
                        .as_bytes()
                        .first()
                        .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!'));
                    if is_autolink || is_tag {
                        let end = i + 1 + rel + 1;
                        out.push(i..end);
                        i = end;
                        continue;
                    }
                }
                i += 1;
            }
            b'h' | b'm' | b'f' => {
                let rest = &source[i..line_end];
                if rest.starts_with("https://")
                    || rest.starts_with("http://")
                    || rest.starts_with("mailto:")
                    || rest.starts_with("ftp://")
                {
                    let url_len = rest
                        .char_indices()
                        .find(|&(_, c)| {
                            c.is_whitespace()
                                || is_cjk(c)
                                || matches!(c, ')' | ']' | '>' | '"' | '\'' | '，' | '。' | '）')
                        })
                        .map_or(rest.len(), |(idx, _)| idx);
                    let end = i + url_len;
                    out.push(i..end);
                    i = end;
                    continue;
                }
                i += 1;
            }
            _ => {
                i += source[i..line_end].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
}

pub(crate) fn merge_ranges(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for r in ranges {
        if r.start >= r.end {
            continue;
        }
        if let Some(last) = merged.last_mut()
            && r.start <= last.end
        {
            last.end = last.end.max(r.end);
        } else {
            merged.push(r);
        }
    }
    merged
}

/// 检查字节偏移是否位于受保护区间内部。
pub fn in_protected_ranges(ranges: &[Range<usize>], byte: usize) -> bool {
    let idx = ranges.partition_point(|r| r.end <= byte);
    ranges
        .get(idx)
        .is_some_and(|r| byte >= r.start && byte < r.end)
}

fn format_segment_cjk_spacing(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len() + 8);
    let mut prev: Option<char> = None;
    for ch in segment.chars() {
        if let Some(p) = prev
            && needs_cjk_space(p, ch)
        {
            out.push(' ');
        }
        out.push(ch);
        prev = Some(ch);
    }
    out
}

// 解析器确定正文，扫描器另行保护裸网址、双链等原文片段。
// 只在整篇整理时解析，不增加日常输入和拼写检查的成本。
fn spacing_offsets(source: &str) -> Vec<usize> {
    let protected = protected_ranges(source);
    let mut offsets = Vec::new();
    let mut next = 0;
    plinth_markdown::format::for_each_prose_range(source, |range| {
        let mut prev = None;
        for (offset, ch) in source[range.clone()].char_indices() {
            let at = range.start + offset;
            while protected.get(next).is_some_and(|r| r.end <= at) {
                next += 1;
            }
            if protected.get(next).is_some_and(|r| r.contains(&at)) {
                prev = None;
                continue;
            }
            if prev.is_some_and(|left| needs_cjk_space(left, ch)) {
                offsets.push(at);
            }
            prev = Some(ch);
        }
    });
    offsets
}

/// 一键整理整篇文档的中英文/数字空格，内容无变化时返回 `None`。
pub fn format_cjk_spacing(source: &str) -> Option<String> {
    let offsets = spacing_offsets(source);
    if offsets.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(source.len() + offsets.len());
    let mut cursor = 0;
    for at in offsets {
        out.push_str(&source[cursor..at]);
        out.push(' ');
        cursor = at;
    }
    out.push_str(&source[cursor..]);
    Some(out)
}

/// 从后往前插入空格，每个位置沿用原文字符偏移。空选区留在新空格左侧，
/// 非空选区两端仍贴住原先选中的文字，不额外选入边界处的空格。
pub fn plan_cjk_spacing(
    source: &str,
    selection: Selection,
    extra: &[Selection],
) -> Option<Transaction> {
    let mut offsets = spacing_offsets(source);
    if offsets.is_empty() {
        return None;
    }
    let (mut byte, mut pos) = (0, 0);
    for at in &mut offsets {
        pos += source[byte..*at].chars().count();
        byte = *at;
        *at = pos;
    }
    let map = |sel: Selection| {
        let shift = |p, other| p + offsets.partition_point(|&at| at < p || (at == p && p < other));
        Selection::new(shift(sel.anchor, sel.head), shift(sel.head, sel.anchor))
    };
    let changes = offsets
        .iter()
        .rev()
        .map(|&start| Change {
            start,
            removed: String::new(),
            inserted: " ".into(),
        })
        .collect();
    let mut tx = Transaction::new(changes, selection, map(selection), EditKind::Other);
    tx.extra_before = extra.to_vec();
    tx.extra_after = extra.iter().copied().map(map).collect();
    Some(tx)
}

fn cjk_close_for(open: char) -> Option<char> {
    CJK_PAIRS.iter().find(|&&(o, _)| o == open).map(|&(_, c)| c)
}

fn normalize_cjk_quote_char(ch: char, corner_quotes: bool) -> char {
    if !corner_quotes {
        return ch;
    }
    match ch {
        '“' => '「',
        '”' => '」',
        '‘' => '『',
        '’' => '』',
        other => other,
    }
}

/// 规划中文实时输入的自动配对、直角引号替换或中英文自动加空格（两段式可单步撤销）。
pub fn plan_cjk_insert_rule(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    text: &str,
    opts: CjkInsertOptions,
) -> Option<InputRulePlan> {
    if text.is_empty() || text.contains(['\n', '\r']) || !selection.is_empty() {
        return None;
    }

    let caret_char = selection.head.min(rope.len_chars());
    // 普通键入无需扫描光标前的文档。仅在规则确实会改写文本时检查保护区。
    let replacement = cjk_replacement(rope, caret_char, text, opts);
    let alternating_quote = match text {
        "”" if opts.auto_pair_cjk => Some('“'),
        "’" if opts.auto_pair_cjk => Some('‘'),
        _ => None,
    };
    if replacement.is_none() && alternating_quote.is_none() {
        return None;
    }
    if !crate::context::cursor_context(rope, caret_char, leaf).is_prose() {
        return None;
    }
    let caret_byte = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret_byte);
    let line_start_byte = rope.line_to_byte(line);
    let line_str = line_text(rope, line);
    let at_line_byte = (caret_byte - line_start_byte).min(line_str.len());
    let mut line_protected = Vec::new();
    scan_inline_protected(&line_str, 0, line_str.len(), &mut line_protected);
    let line_protected = merge_ranges(line_protected);
    if in_protected_ranges(&line_protected, at_line_byte) {
        return None;
    }

    let (transformed, caret_after) = if let Some(open) = alternating_quote
        && let Some(pair) = next_quote_pair(
            &line_str[..at_line_byte],
            &line_protected,
            open,
            opts.corner_quotes,
        ) {
        (pair, caret_char + 1)
    } else {
        replacement?
    };

    let text_chars = text.chars().count();
    let after_raw = caret_char + text_chars;
    let raw = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: String::new(),
            inserted: text.to_owned(),
        }],
        selection,
        Selection::point(after_raw),
        EditKind::Typing,
    );

    let transform = Transaction::new(
        vec![Change {
            start: caret_char,
            removed: text.to_owned(),
            inserted: transformed,
        }],
        Selection::point(after_raw),
        Selection::point(caret_after),
        EditKind::Other,
    );
    Some(InputRulePlan { raw, transform })
}

// Tab 或方向键跳出自动补全的引号后，输入法仍可能交替提交右引号。
// 只在本行正文已有同类完整配对、且没有待闭合的左引号时开始下一对。
fn next_quote_pair(
    before: &str,
    protected: &[Range<usize>],
    open: char,
    corner_quotes: bool,
) -> Option<String> {
    // 英文单词中的撇号与中文右单引号使用同一码位。
    if open == '‘' && before.ends_with(|ch: char| ch.is_ascii_alphanumeric()) {
        return None;
    }
    let open = normalize_cjk_quote_char(open, corner_quotes);
    let close = cjk_close_for(open)?;
    let mut depth = 0;
    let mut paired = false;
    for (at, ch) in before.char_indices() {
        if (ch != open && ch != close) || in_protected_ranges(protected, at) {
            continue;
        }
        if ch == open {
            depth += 1;
        } else if depth > 0 {
            depth -= 1;
            paired = true;
        }
    }
    (paired && depth == 0).then(|| format!("{open}{close}"))
}

fn cjk_replacement(
    rope: &Rope,
    caret_char: usize,
    text: &str,
    opts: CjkInsertOptions,
) -> Option<(String, usize)> {
    let mut chars = text.chars();
    let ch = chars.next()?;
    if chars.next().is_none() {
        let normalized = normalize_cjk_quote_char(ch, opts.corner_quotes);
        if opts.auto_pair_cjk
            && let Some(close) = cjk_close_for(normalized)
        {
            return Some((format!("{normalized}{close}"), caret_char + 1));
        }
        if normalized != ch {
            return Some((normalized.to_string(), caret_char + 1));
        }
    }

    // 中英文与数字间自动加空格（跳过受保护结构；第 1 次撤销仅去掉自动空格）。
    if !opts.auto_space_cjk {
        return None;
    }

    let prev = (caret_char > 0).then(|| rope.char(caret_char - 1));
    let next = (caret_char < rope.len_chars()).then(|| rope.char(caret_char));
    let internal = format_segment_cjk_spacing(text);
    let first_ch = internal.chars().next()?;
    let last_ch = internal.chars().next_back()?;
    let lead_space = prev.is_some_and(|p| needs_cjk_space(p, first_ch));
    let trail_space = next.is_some_and(|n| needs_cjk_space(last_ch, n));

    if !lead_space && !trail_space && internal == text {
        return None;
    }

    let mut transformed = String::with_capacity(internal.len() + 2);
    if lead_space {
        transformed.push(' ');
    }
    transformed.push_str(&internal);
    let caret_after = caret_char + transformed.chars().count();
    if trail_space {
        transformed.push(' ');
    }

    Some((transformed, caret_after))
}

/// 当光标紧贴自动补全的中文右括号/右引号左侧时，再次输入对应闭符直接向右跳过。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn plan_cjk_pair_skip(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    ch: char,
    auto_pair_cjk: bool,
    corner_quotes: bool,
) -> Option<Selection> {
    if !auto_pair_cjk || !selection.is_empty() || leaf.is_some_and(|l| !l.kind.uses_text_position())
    {
        return None;
    }
    let normalized = normalize_cjk_quote_char(ch, corner_quotes);
    if !CJK_PAIRS.iter().any(|&(_, close)| close == normalized) {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    if caret_char < rope.len_chars() && rope.char(caret_char) == normalized {
        Some(Selection::point(caret_char + 1))
    } else {
        None
    }
}

/// 当光标位于空的中文配对符号中间（如 `（|）`、`「|」`）按退格时，一次性成对删除。
pub fn plan_cjk_pair_backspace(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    auto_pair_cjk: bool,
) -> Option<Transaction> {
    if !auto_pair_cjk || !selection.is_empty() || leaf.is_some_and(|l| !l.kind.uses_text_position())
    {
        return None;
    }
    let caret_char = selection.head.min(rope.len_chars());
    if caret_char == 0 || caret_char >= rope.len_chars() {
        return None;
    }
    let open = rope.char(caret_char - 1);
    let close = rope.char(caret_char);
    if cjk_close_for(open) != Some(close) {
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

/// 在文档字节片段 `block`（基准偏移 `base`）内定位包含 `caret_byte` 的当前句字节区间。
///
/// 识别 `。`、`！`、`？`、换行符，以及后接空白、引号、括号或块尾的英文 `.` / `!` / `?`；
/// 避免误断小数/版本号（`3.14`、`v0.1.0-beta.3`）、省略号（`...`）、常见英文缩写
/// （`e.g.`、`i.e.`、`Dr.`、`etc.` 等）、单字母首字母缩写（`J. K. Rowling`）与有序列表编号。
pub fn sentence_range_at(block: &str, base: usize, caret_byte: usize) -> Range<usize> {
    let end_base = base + block.len();
    if block.is_empty() {
        return base..base;
    }
    let rel = caret_byte.saturating_sub(base).min(block.len());
    let mut ends: Vec<usize> = Vec::new();
    for (idx, ch) in block.char_indices() {
        let next_idx = idx + ch.len_utf8();
        let is_break = match ch {
            '。' | '！' | '？' | '\n' => true,
            '.' | '!' | '?' => {
                let mut rest = block[next_idx..].chars();
                match rest.next() {
                    None => true,
                    Some('\n') => true,
                    Some(c)
                        if c.is_whitespace()
                            || matches!(
                                c,
                                '"' | '\'' | '”' | '’' | '」' | '』' | ')' | '）' | ']' | '】'
                            ) =>
                    {
                        ch != '.' || !is_non_breaking_period(block, idx)
                    }
                    _ => false,
                }
            }
            _ => false,
        };
        if is_break {
            let mut end_pos = next_idx;
            while let Some(c) = block[end_pos..].chars().next() {
                if matches!(
                    c,
                    '"' | '\'' | '”' | '’' | '」' | '』' | ')' | '）' | ']' | '】'
                ) {
                    end_pos += c.len_utf8();
                } else {
                    break;
                }
            }
            ends.push(end_pos);
        }
    }

    let mut sent_start = 0usize;
    let mut sent_end = block.len();
    for b in ends {
        if rel <= b {
            sent_end = b;
            break;
        }
        sent_start = b;
    }
    while let Some(c) = block[sent_start..sent_end].chars().next() {
        if matches!(c, ' ' | '\t' | '\r' | '\n') {
            sent_start += c.len_utf8();
        } else {
            break;
        }
    }
    (base + sent_start).min(end_base)..(base + sent_end).min(end_base)
}

pub(crate) fn is_non_breaking_period(block: &str, dot_idx: usize) -> bool {
    let before = &block[..dot_idx];
    let after = &block[dot_idx + 1..];

    // 省略号（如 `...`）或前/后紧邻点号时不断句。
    if before.ends_with('.') || after.starts_with('.') {
        return true;
    }

    // 提取本行 `.` 之前的内容。
    let line_before = before.rsplit('\n').next().unwrap_or(before);
    let trimmed_line = line_before.trim_start_matches([' ', '\t']);

    // 行首有序列表编号（如 `1. First item.`）。
    if !trimmed_line.is_empty() && trimmed_line.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }

    // 紧贴 `.` 的词段（允许内部点号以匹配 `e.g`、`i.e`、`a.m`、`u.s`、`ph.d` 等）。
    let token = before
        .rsplit(|c: char| {
            c.is_whitespace()
                || matches!(c, '(' | '[' | '"' | '\'' | '（' | '【' | '「' | '“' | '‘')
        })
        .next()
        .unwrap_or("");
    if token.is_empty() {
        return false;
    }

    // 版本号（如 `v0.1.` 或 `v0.1.0-beta.3 后`），仅在后方非句尾时不断句。
    let lower = token.to_ascii_lowercase();
    if is_common_abbreviation(&lower) {
        return true;
    }

    // 单个 ASCII 字母加点（如姓名首字母 `J. K. Rowling`、`A. Smith`）。
    if token.len() == 1 && token.as_bytes()[0].is_ascii_alphabetic() {
        return true;
    }

    false
}

fn is_common_abbreviation(lower: &str) -> bool {
    matches!(
        lower,
        "e.g"
            | "i.e"
            | "etc"
            | "vs"
            | "mr"
            | "mrs"
            | "ms"
            | "dr"
            | "prof"
            | "sr"
            | "jr"
            | "st"
            | "no"
            | "fig"
            | "eq"
            | "vol"
            | "pp"
            | "al"
            | "a.m"
            | "p.m"
            | "u.s"
            | "u.k"
            | "ph.d"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_core::History;
    use plinth_markdown as markdown;

    use crate::mapping::SourceBridge;

    #[test]
    fn cjk_spacing_keeps_the_selected_word_and_caret_affinity() {
        for eol in ["\n", "\r\n"] {
            let prefix = format!("前A{eol}{eol}😀在");
            let source = format!("{prefix}Rust中{eol}{eol}末B");
            let start = prefix.chars().count();
            let end = start + 4;
            let tx = plan_cjk_spacing(
                &source,
                Selection::new(start, end),
                &[Selection::point(start)],
            )
            .unwrap();
            assert_eq!(tx.after, Selection::new(start + 2, end + 2));
            assert_eq!(tx.extra_after, [Selection::point(start + 1)]);
            let mut rope = Rope::from_str(&source);
            tx.apply(&mut rope);
            assert_eq!(rope.slice(tx.after.range()), "Rust");
        }
    }

    #[test]
    fn cjk_spacing_preserves_reference_identity_and_code() {
        let source = concat!(
            "[一][版本V2] 与 [二][版本 V2]，正文ID\n\n",
            "[版本V2]: /one\n[版本 V2]: /two\n\n",
            "[版本V2] [版本V2][] ![图A][版本V2] [文B](目录C)\n\n",
            "    print('中文ID')\n\n",
            "<pre>let 变量1 = 2</pre>\n\n",
            "行内 <code class=\"x\">中文ID</code> 和 `跨行ID\n代码A` 后文B",
        );
        for eol in ["\n", "\r\n"] {
            let src = source.replace('\n', eol);
            let got = format_cjk_spacing(&src).unwrap();
            let parsed = markdown::parse(&got);
            let markdown::Block::Paragraph(first) = &parsed.blocks[0] else {
                panic!()
            };
            assert_eq!(first.links, ["/one", "/two"]);
            assert_eq!(
                got,
                src.replace("正文ID", "正文 ID")
                    .replace("图A", "图 A")
                    .replace("文B]", "文 B]")
                    .replace("后文B", "后文 B")
            );
            assert_eq!(format_cjk_spacing(&got), None);
        }
    }

    #[test]
    fn cjk_spacing_does_not_turn_missing_references_into_links() {
        let source = "正文A [标题A][版本V2] [版本V2] [版本V2][] ![图][版本V2]\n\n[版本 V2]: /other";
        let got = format_cjk_spacing(source).unwrap();
        assert_eq!(got, source.replace("正文A", "正文 A"));
        let parsed = markdown::parse(&got);
        let markdown::Block::Paragraph(first) = &parsed.blocks[0] else {
            panic!()
        };
        assert!(first.links.is_empty());
    }

    #[test]
    fn format_cjk_spacing_protects_code_urls_wiki_links_and_math() {
        let src = "---\ntitle: 测试Plinth标题\n---\n\n在Plinth写Rust很舒服，详见 `useRust()` 和 [文档说明](https://example.com/v1/中文Path) 或 [[Plinth笔记]] 与 $x^2+y$。\n\n```rust\nlet 测试 = \"中文Rust\";\n```\n";
        let got = format_cjk_spacing(src).expect("应整理正文中的中英文空格");
        let expected = "---\ntitle: 测试Plinth标题\n---\n\n在 Plinth 写 Rust 很舒服，详见 `useRust()` 和 [文档说明](https://example.com/v1/中文Path) 或 [[Plinth笔记]] 与 $x^2+y$。\n\n```rust\nlet 测试 = \"中文Rust\";\n```\n";
        assert_eq!(got, expected);
        // 幂等性：再次整理返回 None。
        assert_eq!(format_cjk_spacing(&got), None);
    }

    #[test]
    fn alternating_cjk_quotes_respect_context_and_settings() {
        for (prefix, commit, enabled, corner_quotes, expected) in [
            ("「甲」", "”", true, true, Some("「甲」「」")),
            ("『甲』又说", "’", true, true, Some("『甲』又说『』")),
            ("正文", "”", true, false, None),
            ("“甲”又说“乙", "”", true, false, None),
            ("“外“内”", "”", true, false, None),
            ("‘甲’ don", "’", true, false, None),
            ("`“甲”`正文", "”", true, false, None),
            ("“甲”", "”", false, false, None),
        ] {
            let mut rope = Rope::from_str(prefix);
            let caret = Selection::point(rope.len_chars());
            let opts = CjkInsertOptions {
                auto_pair_cjk: enabled,
                corner_quotes,
                ..Default::default()
            };
            let plan = plan_cjk_insert_rule(&rope, caret, None, commit, opts);
            let result = plan.map(|rule| {
                rule.raw.apply(&mut rope);
                rule.transform.apply(&mut rope);
                rope.to_string()
            });
            assert_eq!(result.as_deref(), expected, "{prefix}{commit}");
        }
    }

    #[test]
    fn live_cjk_auto_space_undoes_space_before_typed_text() {
        let src = "使用";
        let rope = Rope::from_str(src);
        let parsed = markdown::parse(src);
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(src.len());
        let caret = src.chars().count();
        let plan = plan_cjk_insert_rule(
            &rope,
            Selection::point(caret),
            leaf.as_ref(),
            "Rust",
            CjkInsertOptions {
                auto_space_cjk: true,
                ..Default::default()
            },
        )
        .expect("使用后敲 Rust 应自动补空格");

        let mut buf = rope;
        let mut history = History::default();
        plan.raw.apply(&mut buf);
        history.push(plan.raw);
        plan.transform.apply(&mut buf);
        history.push(plan.transform);
        assert_eq!(buf.to_string(), "使用 Rust");

        history.undo(&mut buf).unwrap();
        assert_eq!(buf.to_string(), "使用Rust");
        history.undo(&mut buf).unwrap();
        assert_eq!(buf.to_string(), "使用");
    }

    #[test]
    fn sentence_range_keeps_abbreviations_initials_versions_and_list_numbers() {
        let s1 = "Use e.g. Rust or i.e. C++ here. Next sentence.";
        let r1 = sentence_range_at(s1, 0, s1.find("Rust").unwrap());
        assert_eq!(&s1[r1], "Use e.g. Rust or i.e. C++ here.");

        let s2 = "Dr. J. K. Rowling wrote v0.1.0-beta.3 notes. Done.";
        let r2 = sentence_range_at(s2, 0, s2.find("Rowling").unwrap());
        assert_eq!(&s2[r2], "Dr. J. K. Rowling wrote v0.1.0-beta.3 notes.");

        let s3 = "1. First sentence. Second sentence.";
        let r3 = sentence_range_at(s3, 0, s3.find("First").unwrap());
        assert_eq!(&s3[r3], "1. First sentence.");

        let s4 = "Wait... really? Yes.";
        let r4 = sentence_range_at(s4, 0, s4.find("really").unwrap());
        assert_eq!(&s4[r4], "Wait... really?");

        let s5 = "Upgrade to v0.1.0. Then restart.";
        let r5 = sentence_range_at(s5, 0, s5.find("Upgrade").unwrap());
        assert_eq!(&s5[r5], "Upgrade to v0.1.0.");
    }

    #[test]
    fn format_cjk_spacing_protects_fences_in_quotes_and_lists() {
        let src = "> ```rust\n> let 测试 = \"中文Rust\";\n> ```\n\n- item\n  ```rust\n  let 测试 = \"中文Rust\";\n  ```\n\n正文Plinth笔记。\n";
        let got = format_cjk_spacing(src).expect("应仅整理正文空格");
        let expected = "> ```rust\n> let 测试 = \"中文Rust\";\n> ```\n\n- item\n  ```rust\n  let 测试 = \"中文Rust\";\n  ```\n\n正文 Plinth 笔记。\n";
        assert_eq!(got, expected);
    }

    #[test]
    fn code_content_cannot_change_the_enclosing_fence() {
        for code in [
            "~~~md\n> ~~~\n中文Rust\n~~~",
            "~~~md\n    ~~~\n中文Rust\n~~~",
            "> ~~~md\n> > ~~~\n> 中文Rust\n> ~~~",
            "10. item\n    ~~~md\n        ~~~\n    中文Rust\n    ~~~",
            "- ~~~md\n  > ~~~\n  中文Rust\n  ~~~",
            "> ~~~md\n> 中文Rust",
        ] {
            let src = format!("{code}\n\n正文Rust");
            assert_eq!(
                format_cjk_spacing(&src),
                Some(format!("{code}\n\n正文 Rust"))
            );
            let rope = Rope::from_str(&src);
            let protected = rope.byte_to_line(src.find("中文").unwrap());
            assert_eq!(
                crate::context::block_context(&rope, protected),
                Some(crate::context::CursorContext::FencedCode)
            );
            assert_eq!(
                crate::context::block_context(&rope, rope.len_lines() - 1),
                None
            );
        }
    }

    #[test]
    fn protected_ranges_reuse_pandoc_inline_math_rules() {
        assert!(protected_ranges("价格$25和$30").is_empty());
        let src = "公式$$a+b$$正文";
        let start = src.find("$$").unwrap();
        let end = src.rfind("$$").unwrap() + 2;
        assert_eq!(protected_ranges(src), vec![start..end]);
    }
}

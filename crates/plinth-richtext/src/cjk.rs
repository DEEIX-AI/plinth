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
    matches!(
        c as u32,
        0x3400..=0x4DBF // CJK Unified Ideographs Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0x20000..=0x2A6DF // Extension B
            | 0x3040..=0x309F // Hiragana
            | 0x30A0..=0x30FF // Katakana
            | 0x3100..=0x312F // Bopomofo
            | 0xAC00..=0xD7AF // Hangul Syllables
    )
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
    if let Some(after_fm) = scan_front_matter(source) {
        ranges.push(0..after_fm);
        pos = after_fm;
    }

    let mut active_fence: Option<(u8, usize)> = None;
    let mut fence_start = 0usize;
    let mut active_block_math: Option<usize> = None;

    while pos < len {
        let line_start = pos;
        let line_end = source[pos..].find('\n').map_or(len, |rel| pos + rel + 1);
        let line = source[line_start..line_end].trim_end_matches(['\r', '\n']);

        if let Some((fence_ch, fence_len)) = active_fence {
            if is_closing_fence(line, fence_ch, fence_len) {
                ranges.push(fence_start..line_end);
                active_fence = None;
            }
            pos = line_end;
            continue;
        }

        if let Some(math_start) = active_block_math {
            if line.trim() == "$$" || line.trim_end().ends_with("$$") {
                ranges.push(math_start..line_end);
                active_block_math = None;
            }
            pos = line_end;
            continue;
        }

        if let Some((ch, count)) = parse_opening_fence(line) {
            active_fence = Some((ch, count));
            fence_start = line_start;
            pos = line_end;
            continue;
        }

        let trimmed = line.trim();
        if trimmed == "$$" {
            active_block_math = Some(line_start);
            pos = line_end;
            continue;
        }
        if trimmed.starts_with("$$") && trimmed.len() > 4 && trimmed.ends_with("$$") {
            ranges.push(line_start..line_end);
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

    if active_fence.is_some() {
        ranges.push(fence_start..len);
    }
    if let Some(math_start) = active_block_math {
        ranges.push(math_start..len);
    }

    merge_ranges(ranges)
}

fn scan_front_matter(source: &str) -> Option<usize> {
    let first_end = source.find('\n')?;
    let first = source[..first_end].trim_end_matches('\r');
    let delim = match first {
        "---" => "---",
        "+++" => "+++",
        _ => return None,
    };
    let mut pos = first_end + 1;
    while pos < source.len() {
        let end = source[pos..]
            .find('\n')
            .map_or(source.len(), |rel| pos + rel + 1);
        let line = source[pos..end].trim_end_matches(['\r', '\n']);
        if line == delim {
            return Some(end);
        }
        pos = end;
    }
    None
}

fn parse_opening_fence(line: &str) -> Option<(u8, usize)> {
    let bytes = line.as_bytes();
    let indent = bytes.iter().take(4).take_while(|&&b| b == b' ').count();
    if indent > 3 {
        return None;
    }
    let ch = *bytes.get(indent)?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let count = bytes[indent..].iter().take_while(|&&b| b == ch).count();
    if count < 3 {
        return None;
    }
    if ch == b'`' && line[indent + count..].contains('`') {
        return None;
    }
    Some((ch, count))
}

fn is_closing_fence(line: &str, ch: u8, min_count: usize) -> bool {
    let bytes = line.as_bytes();
    let indent = bytes.iter().take(4).take_while(|&&b| b == b' ').count();
    if indent > 3 {
        return false;
    }
    let count = bytes[indent..].iter().take_while(|&&b| b == ch).count();
    count >= min_count && line[indent + count..].trim().is_empty()
}

fn scan_reference_def(source: &str, line_start: usize, line: &str) -> Option<Range<usize>> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 || !trimmed.starts_with('[') {
        return None;
    }
    let close = trimmed.find("]:")?;
    let offset = line_start + (line.len() - trimmed.len()) + close + 2;
    Some(offset..(line_start + line.len()).min(source.len()))
}

fn scan_inline_protected(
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
                if i + 1 < line_end && bytes[i + 1] != b'$' && !matches!(bytes[i + 1], b' ' | b'\t')
                {
                    let mut j = i + 1;
                    let mut found = None;
                    while j < line_end {
                        if bytes[j] == b'\\' {
                            j += 2;
                            continue;
                        }
                        if bytes[j] == b'$' {
                            if j > i + 1 && !matches!(bytes[j - 1], b' ' | b'\t') {
                                found = Some(j + 1);
                            }
                            break;
                        }
                        j += 1;
                    }
                    if let Some(end) = found {
                        out.push(i..end);
                        i = end;
                        continue;
                    }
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

fn merge_ranges(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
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

/// 一键整理整篇文档的中英文/数字空格（跳过代码块、行内代码、URL/Wiki 链接与公式）。
///
/// 内容无变化时返回 `None`。
pub fn format_cjk_spacing(source: &str) -> Option<String> {
    let protected = protected_ranges(source);
    let mut out = String::with_capacity(source.len() + 16);
    let mut cursor = 0usize;
    for range in protected {
        let start = range.start.max(cursor).min(source.len());
        let end = range.end.max(start).min(source.len());
        if cursor < start {
            out.push_str(&format_segment_cjk_spacing(&source[cursor..start]));
        }
        out.push_str(&source[start..end]);
        cursor = end;
    }
    if cursor < source.len() {
        out.push_str(&format_segment_cjk_spacing(&source[cursor..]));
    }
    (out != source).then_some(out)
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
    if text.is_empty()
        || text.contains(['\n', '\r'])
        || !selection.is_empty()
        || leaf.is_some_and(|l| !l.prose && !l.table)
    {
        return None;
    }

    let caret_char = selection.head.min(rope.len_chars());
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

    // 1. 单字符中文引号/括号配对与直角引号替换。
    if text_chars == 1 {
        let ch = text.chars().next()?;
        let normalized = normalize_cjk_quote_char(ch, opts.corner_quotes);
        if opts.auto_pair_cjk
            && let Some(close) = cjk_close_for(normalized)
        {
            let paired = format!("{normalized}{close}");
            let transform = Transaction::new(
                vec![Change {
                    start: caret_char,
                    removed: text.to_owned(),
                    inserted: paired,
                }],
                Selection::point(after_raw),
                Selection::point(caret_char + 1),
                EditKind::Other,
            );
            return Some(InputRulePlan { raw, transform });
        }
        if normalized != ch {
            let inserted = normalized.to_string();
            let transform = Transaction::new(
                vec![Change {
                    start: caret_char,
                    removed: text.to_owned(),
                    inserted,
                }],
                Selection::point(after_raw),
                Selection::point(caret_char + 1),
                EditKind::Other,
            );
            return Some(InputRulePlan { raw, transform });
        }
    }

    // 2. 中英文与数字间自动加空格（跳过受保护结构；第 1 次撤销仅去掉自动空格）。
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

/// 当光标紧贴自动补全的中文右括号/右引号左侧时，再次输入对应闭符直接向右跳过。
pub fn plan_cjk_pair_skip(
    rope: &Rope,
    selection: Selection,
    leaf: Option<&LiveLeaf>,
    ch: char,
    auto_pair_cjk: bool,
    corner_quotes: bool,
) -> Option<Selection> {
    if !auto_pair_cjk || !selection.is_empty() || leaf.is_some_and(|l| !l.prose && !l.table) {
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
    if !auto_pair_cjk || !selection.is_empty() || leaf.is_some_and(|l| !l.prose && !l.table) {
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
/// 识别 `。`、`！`、`？`、换行符，以及后接空白、引号、括号或块尾的英文 `.` / `!` / `?`
/// （避免误断 `3.14` 或 `theme.toml`）。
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
                    Some(c)
                        if c.is_whitespace()
                            || matches!(
                                c,
                                '"' | '\'' | '”' | '’' | '」' | '』' | ')' | '）' | ']' | '】'
                            ) =>
                    {
                        true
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

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_core::History;
    use plinth_markdown as markdown;

    use crate::mapping::SourceBridge;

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
    fn live_cjk_pairs_corner_quotes_and_backspace() {
        let rope = Rope::from_str("写");
        let parsed = markdown::parse("写");
        let leaf = SourceBridge::new(&rope, &parsed, 1, Some(1)).leaf_at(3);
        let plan = plan_cjk_insert_rule(
            &rope,
            Selection::point(1),
            leaf.as_ref(),
            "“",
            CjkInsertOptions {
                auto_pair_cjk: true,
                corner_quotes: true,
                auto_space_cjk: false,
            },
        )
        .expect("直角引号配对应生效");
        let mut buf = rope;
        plan.raw.apply(&mut buf);
        plan.transform.apply(&mut buf);
        assert_eq!(buf.to_string(), "写「」");

        let skip = plan_cjk_pair_skip(&buf, plan.transform.after, leaf.as_ref(), '”', true, true)
            .expect("敲右引号应跳过直角闭引号");
        assert_eq!(skip, Selection::point(3));

        let del = plan_cjk_pair_backspace(&buf, plan.transform.after, leaf.as_ref(), true)
            .expect("空配对按退格应成对删除");
        del.apply(&mut buf);
        assert_eq!(buf.to_string(), "写");
    }

    #[test]
    fn sentence_range_handles_chinese_and_decimal_numbers() {
        let block = "Plinth 支持 3.14 版本。第二句在这里！最后一句？";
        let first_end = "Plinth 支持 3.14 版本。".len();
        let second_end = "Plinth 支持 3.14 版本。第二句在这里！".len();
        assert_eq!(
            sentence_range_at(block, 100, 100 + "Plinth 支持 3.".len()),
            100..(100 + first_end)
        );
        assert_eq!(
            sentence_range_at(block, 100, 100 + first_end + 3),
            (100 + first_end)..(100 + second_end)
        );
        assert_eq!(
            sentence_range_at(block, 100, 100 + second_end + 3),
            (100 + second_end)..(100 + block.len())
        );
    }
}

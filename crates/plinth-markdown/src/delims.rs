//! LaTeX 公式定界符（`\(…\)`、`\[…\]`、常见独立公式环境）保护与恢复。
//!
//! 解析前原地替换为等长的 `$$` 占位形式（保持所有 UTF-8 字节偏移完全不变），解析后还原；
//! 单独成行的公式中会被 `CommonMark` 当成标题下划线、列表、引用等新块开头的行首字符，也在解析前
//! 替换为单字节控制字符，事件产出时无损换回。

use std::borrow::Cow;
use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag};

/// 环境名最大字符数（`flalign*` 为 8 个字符）。
const MAX_NAME: usize = 16;

/// 正文中可直接作为独立公式块解析的 LaTeX 数学环境（可带 `*`）。
const ENVIRONMENTS: [&str; 7] = [
    "equation", "align", "alignat", "gather", "multline", "flalign", "eqnarray",
];

/// 原地把 `\(…\)`、`\[…\]` 与独立数学环境替换为等长 `$$…$$` 形式；无可替换定界符时零分配借用。
pub(super) fn mask(text: &str, options: Options) -> Cow<'_, str> {
    if !(text.contains("\\(") || text.contains("\\[") || text.contains("\\begin{")) {
        return Cow::Borrowed(text);
    }
    let skip = verbatim(text, options);
    let bytes = text.as_bytes();
    let mut out: Option<Vec<u8>> = None;
    let mut i = 0;
    while let Some(at) = bytes[i..].iter().position(|&b| b == b'\\').map(|at| i + at) {
        let found = (!escaped(bytes, at) && !inside(&skip, at))
            .then(|| span(text, at, &skip))
            .flatten();
        let Some((open, close)) = found else {
            i = at + 1;
            continue;
        };
        let out = out.get_or_insert_with(|| bytes.to_vec());
        out[open.clone()].fill(b'x');
        out[close.clone()].fill(b'x');
        out[open.start..open.start + 2].copy_from_slice(b"$$");
        out[close.end - 2..close.end].copy_from_slice(b"$$");
        i = close.end;
    }
    match out {
        Some(out) => Cow::Owned(String::from_utf8(out).unwrap_or_else(|_| text.to_owned())),
        None => Cow::Borrowed(text),
    }
}

/// 还原 [`mask`] 替换的定界符或环境名，返回 `(是否为行内公式, 还原后的公式正文)`。
pub(super) fn restore<'a>(source: &str, text: &'a str) -> (bool, Cow<'a, str>) {
    if source.starts_with("\\(") {
        return (true, Cow::Borrowed(text));
    }
    let (Some(open), Some(close)) = (
        source
            .strip_prefix("\\begin{")
            .and_then(|_| source.find('}')),
        source.rfind("\\end{"),
    ) else {
        return (false, Cow::Borrowed(text));
    };
    // 两端各保留等长占位 `x`（总长分别减去开闭 `$$` 的 2 字节）。
    let (head, tail) = (open - 1, source.len() - close - 2);
    if head + tail > text.len() {
        return (false, Cow::Borrowed(text));
    }
    match text.get(head..text.len() - tail) {
        Some(body) => {
            let latex = format!("{}{body}{}", &source[..=open], &source[close..]);
            (false, Cow::Owned(latex))
        }
        None => (false, Cow::Borrowed(text)),
    }
}

/// 独立公式块内部行首会被识别为块语法标记的字符与对应的单字节控制字符占位。
const PROTECTED: [(u8, u8); 11] = [
    (b'=', 0x01),
    (b'-', 0x02),
    (b'+', 0x03),
    (b'*', 0x04),
    (b'_', 0x05),
    (b'#', 0x06),
    (b'>', 0x07),
    (b'<', 0x08),
    (b'`', 0x0e),
    (b'~', 0x0f),
    (b'1', 0x10),
];

/// 行内代码中的 `$` 占位控制字符：防止紧邻其前的普通货币 `$25` 跨反引号配对成行内公式。
pub(super) const CODE_DOLLAR_SENTINEL: u8 = 0x11;

fn strip_blockquote_prefix(line: &str, max_depth: Option<usize>) -> (usize, usize) {
    let bytes = line.as_bytes();
    let mut at = 0usize;
    let mut depth = 0usize;
    while max_depth.is_none_or(|limit| depth < limit) {
        let mut spaces = 0usize;
        while at + spaces < bytes.len() && bytes[at + spaces] == b' ' && spaces < 3 {
            spaces += 1;
        }
        if bytes.get(at + spaces) != Some(&b'>') {
            break;
        }
        at += spaces + 1;
        if bytes.get(at) == Some(&b' ') {
            at += 1;
        }
        depth += 1;
    }
    (at, depth)
}

/// 把独立公式块中间各行行首的块语法字符替换为控制字符，返回处理后文本与被替换的字节位置（升序）。
pub(super) fn protect(text: &str) -> (Cow<'_, str>, Vec<usize>) {
    let mut swapped = Vec::new();
    if !text.contains("$$") {
        return (Cow::Borrowed(text), swapped);
    }
    let start_at = match super::properties::header(text) {
        super::properties::Header::Valid { end, .. } => end,
        _ => 0,
    };
    let mut out: Option<Vec<u8>> = None;
    let mut fence: Option<(usize, u8, usize)> = None;
    let mut math: Option<usize> = None;
    // 尚未见到闭合符号时，下一行仍可独立地成为列表、标题或引用。
    let mut pending = Vec::new();
    let mut at = start_at;
    for line in crate::source_map::lines_inclusive(&text[start_at..]) {
        let end = at + line.len();
        let inspect = |q_bytes: usize| {
            let rest = &line[q_bytes..];
            let space_body = rest.trim_start_matches(' ');
            let space_indent = rest.len() - space_body.len();
            let body = rest.trim_start_matches([' ', '\t']);
            let indent = rest.len() - body.len();
            let content = space_body.trim_end();
            (space_body, space_indent, body, indent, content)
        };
        if let Some((f_depth, mark, len)) = fence {
            let (q_bytes, q_depth) = strip_blockquote_prefix(line, Some(f_depth));
            if q_depth < f_depth {
                fence = None;
            } else {
                let (space_body, space_indent, _, _, content) = inspect(q_bytes);
                let run = space_body.bytes().take_while(|&b| b == mark).count();
                if space_indent <= 3
                    && space_body.as_bytes().first() == Some(&mark)
                    && run >= len
                    && content.len() == run
                {
                    fence = None;
                }
                at = end;
                continue;
            }
        }
        if let Some(m_depth) = math {
            let (q_bytes, q_depth) = strip_blockquote_prefix(line, Some(m_depth));
            if q_depth < m_depth {
                pending.clear();
                math = None;
            } else {
                let (_, _, body, indent, content) = inspect(q_bytes);
                if content.is_empty() {
                    pending.clear();
                    math = None;
                } else if content.contains("$$") {
                    for (pos, code) in pending.drain(..) {
                        out.get_or_insert_with(|| text.as_bytes().to_vec())[pos] = code;
                        swapped.push(pos);
                    }
                    math = None;
                } else if let Some(&(_, code)) =
                    (PROTECTED.iter()).find(|(from, _)| body.as_bytes().first() == Some(from))
                {
                    pending.push((at + q_bytes + indent, code));
                }
                at = end;
                continue;
            }
        }
        let (q_bytes, q_depth) = strip_blockquote_prefix(line, None);
        let (space_body, space_indent, _, _, content) = inspect(q_bytes);
        let run = |mark: u8| space_body.bytes().take_while(|&b| b == mark).count();
        if let Some(mark) = (space_body.as_bytes().first().copied())
            .filter(|&b| (b == b'`' || b == b'~') && space_indent < 4 && run(b) >= 3)
        {
            let run_len = run(mark);
            if mark != b'`' || !content[run_len..].contains('`') {
                fence = Some((q_depth, mark, run_len));
            }
        } else if space_indent <= 3 && content.starts_with("$$") && !content[2..].contains("$$") {
            math = Some(q_depth);
        }
        at = end;
    }
    let text = match out {
        Some(out) => Cow::Owned(String::from_utf8(out).unwrap_or_else(|_| text.to_owned())),
        None => Cow::Borrowed(text),
    };
    (text, swapped)
}

/// 将 [`protect`] 或行内代码 `$` 保护替换的控制字符换回原始字符；仅应对含已记录替换位置的事件调用。
pub(super) fn unprotect(text: &str) -> Option<String> {
    let protected = |b: u8| matches!(b, 0x01..=0x08 | 0x0e..=0x10) || b == CODE_DOLLAR_SENTINEL;
    if !text.bytes().any(protected) {
        return None;
    }
    let bytes = text.bytes().map(|b| {
        if b == CODE_DOLLAR_SENTINEL {
            return b'$';
        }
        (PROTECTED.iter())
            .find(|&&(_, code)| code == b)
            .map_or(b, |&(from, _)| from)
    });
    String::from_utf8(bytes.collect()).ok()
}

/// 查找从 `at` 开始的 LaTeX 公式起止定界符范围，限于同一段落内配对且内容非纯空白。
fn span(text: &str, at: usize, skip: &[Range<usize>]) -> Option<(Range<usize>, Range<usize>)> {
    let rest = &text[at..];
    let (open, close) = if rest.starts_with("\\(") {
        (2, "\\)".to_owned())
    } else if rest.starts_with("\\[") {
        (2, "\\]".to_owned())
    } else {
        let name = rest.strip_prefix("\\begin{")?;
        let len = name
            .char_indices()
            .take(MAX_NAME)
            .find(|&(_, c)| c == '}')?
            .0;
        let name = &name[..len];
        if !ENVIRONMENTS.contains(&name.strip_suffix('*').unwrap_or(name)) {
            return None;
        }
        (
            "\\begin{".len() + name.len() + 1,
            format!("\\end{{{name}}}"),
        )
    };
    let start = at + open;
    let end = paragraph_end(text, start);
    let mut from = start;
    loop {
        let found = from + text[from..end].find(close.as_str())?;
        if escaped(text.as_bytes(), found) || inside(skip, found) {
            from = found + 1;
            continue;
        }
        let inner = &text[start..found];
        return (!inner.trim().is_empty()).then_some((at..start, found..found + close.len()));
    }
}

/// 返回从 `from` 起当前段落在遇到空行前结束的位置。
fn paragraph_end(text: &str, from: usize) -> usize {
    let mut at = from;
    for (i, line) in crate::source_map::lines_inclusive(&text[from..]).enumerate() {
        if i != 0 && line.trim().is_empty() {
            return at;
        }
        at += line.len();
    }
    text.len()
}

/// 返回不进行定界符替换的源码区间（代码、HTML、YAML 属性头、链接/图片、已有 `$` 公式）。
fn verbatim(text: &str, options: Options) -> Vec<Range<usize>> {
    let mut skip: Vec<Range<usize>> = Vec::new();
    let mut events = Parser::new_ext(text, options).into_offset_iter();
    for (event, range) in events.by_ref() {
        let event = super::math_source::filter_math_event(event, &range, text, true);
        let whole = matches!(
            event,
            Event::Start(
                Tag::CodeBlock(_)
                    | Tag::HtmlBlock
                    | Tag::MetadataBlock(_)
                    | Tag::Link { .. }
                    | Tag::Image { .. }
            ) | Event::Code(_)
                | Event::Html(_)
                | Event::InlineHtml(_)
                | Event::InlineMath(_)
                | Event::DisplayMath(_)
        );
        let nested = skip.last().is_some_and(|last| last.end >= range.end);
        if whole && !nested {
            skip.push(range);
        }
    }
    // 引用定义不产生正文事件，路径中的 `\(…\)` 也应和内联链接一样按转义括号处理。
    let mut definitions = events.reference_definitions().iter().peekable();
    if definitions.peek().is_some() {
        skip.extend(definitions.map(|(_, def)| def.span.clone()));
        skip.sort_unstable_by_key(|range| range.start);
    }
    skip
}

/// `at` 是否位于有序无重叠区间集合 `skip` 内。
fn inside(skip: &[Range<usize>], at: usize) -> bool {
    let k = skip.partition_point(|r| r.start <= at);
    k > 0 && skip[k - 1].contains(&at)
}

/// `at` 处的反斜杠是否被奇数个连续前导反斜杠转义。
fn escaped(bytes: &[u8], at: usize) -> bool {
    bytes[..at]
        .iter()
        .rev()
        .take_while(|&&b| b == b'\\')
        .count()
        % 2
        == 1
}

#[cfg(test)]
mod tests;

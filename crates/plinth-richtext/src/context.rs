//! 统一的编辑器光标上下文判定模块（块级 + 行内）。
//!
//! 供智能标点、中英文自动空格、空格块级输入规则与智能粘贴共用同一份扫描逻辑，
//! 保证异步解析追平前后与有/无解析叶子时结论一致（契约 `richtext-matrix.md` §3 / M-8）。

use std::borrow::Cow;

use ropey::Rope;

use crate::mapping::LiveLeaf;

/// 借用 `rope` 的第 `idx` 行并去除末尾换行符，单块场景免堆分配。
fn rope_line_trimmed(rope: &Rope, idx: usize) -> Cow<'_, str> {
    match Cow::<str>::from(rope.line(idx)) {
        Cow::Borrowed(s) => Cow::Borrowed(s.trim_end_matches(['\r', '\n'])),
        Cow::Owned(mut s) => {
            let trimmed_len = s.trim_end_matches(['\r', '\n']).len();
            s.truncate(trimmed_len);
            Cow::Owned(s)
        }
    }
}

/// 光标当前所处的 Markdown 语法上下文。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorContext {
    /// 普通可触发规则/富文本粘贴的正文区域。
    Prose,
    /// YAML 属性头（含起止分隔行）。
    Frontmatter,
    /// 围栏代码块（含引用/列表容器内的围栏及起止围栏行）。
    FencedCode,
    /// 块级数学公式 `$$...$$`。
    DisplayMath,
    /// 行内代码（按 `CommonMark` 连续反引号串长度配对）。
    InlineCode,
    /// 行内数学公式（按 Pandoc 规则配对 `$...$` 或 `$$...$$`）。
    InlineMath,
    /// Markdown 链接目标 `[text](...)`。
    LinkDestination,
    /// HTML 标签 `<...>`。
    HtmlTag,
    /// 反斜杠转义字符后。
    Escaped,
    /// 裸 URL token（`http://`、`https://`、`www.`）。
    BareUrl,
}

impl CursorContext {
    /// 当前上下文是否为可触发智能规则与富文本粘贴的正文。
    pub fn is_prose(self) -> bool {
        matches!(self, Self::Prose)
    }
}

/// 剥离行首缩进与任意多层引用前缀（`>` 及其后单个空白）。
pub(crate) fn strip_quote_prefix(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut at = 0usize;
    loop {
        let ws = bytes[at..]
            .iter()
            .take_while(|&&b| b == b' ' || b == b'\t')
            .count();
        if bytes.get(at + ws) != Some(&b'>') {
            break;
        }
        at += ws + 1;
        if matches!(bytes.get(at), Some(b' ' | b'\t')) {
            at += 1;
        }
    }
    &line[at..]
}

/// 剥离行首引用前缀、可选的列表标记（`- `/`+ `/` * `/有序 `1. ` 等）及紧随缩进，
/// 返回 `(容器内的实际块级内容切片, 是否剥离了列表标记)`。
fn strip_container_prefix_info(line: &str) -> (&str, bool) {
    let after_quote = strip_quote_prefix(line);
    let mut rest = after_quote.trim_start_matches([' ', '\t']);
    let mut stripped_list = false;
    loop {
        let bytes = rest.as_bytes();
        let marker_len = match bytes.first() {
            Some(b'-' | b'*' | b'+') => 1,
            Some(b'0'..=b'9') => {
                let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
                if digits <= 9 && matches!(bytes.get(digits), Some(b'.' | b')')) {
                    digits + 1
                } else {
                    0
                }
            }
            _ => 0,
        };
        if marker_len == 0 {
            break;
        }
        let after_marker = &rest[marker_len..];
        let gap = after_marker
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        if gap == 0 {
            break;
        }
        stripped_list = true;
        rest = &after_marker[gap..];
        // 列表项后紧接嵌套引用时继续剥离。
        let next = strip_quote_prefix(rest);
        if next.len() != rest.len() {
            rest = next.trim_start_matches([' ', '\t']);
        }
    }
    (rest, stripped_list)
}

/// 剥离引用前缀后，行首空白是否不超过 3 个普通空格（不含制表符）。
fn has_shallow_indent_after_quote(line: &str) -> bool {
    let after_quote = strip_quote_prefix(line);
    let bytes = after_quote.as_bytes();
    let ws = bytes
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count();
    ws <= 3 && !bytes[..ws].contains(&b'\t')
}

/// 剥离引用前缀后，非空行是否无任何前导空白（用于结束列表容器缩进态）。
pub(crate) fn resets_list_container(line: &str) -> bool {
    let after_quote = strip_quote_prefix(line);
    !after_quote.trim().is_empty() && !after_quote.starts_with([' ', '\t'])
}

/// 判断该行是否在剥离引用前缀后以列表标记开头。
pub(crate) fn line_starts_list_container(line: &str) -> bool {
    strip_container_prefix_info(line).1
}

/// 剥离行首引用前缀、可选的列表标记（`- `/`+ `/` * `/有序 `1. ` 等）及紧随缩进，
/// 返回容器内的实际块级内容切片（用于检测开围栏与 `$$` 公式块）。
pub(crate) fn strip_container_prefix(line: &str) -> &str {
    strip_container_prefix_info(line).0
}

/// 识别开围栏代码行（支持引用块与列表项容器内），返回 `(围栏字符, 连续个数)`。
/// `allow_deep_indent` 为真时允许列表容器内 4+ 空格或制表符缩进的围栏；否则要求前导空白不超过 3 个空格。
pub(crate) fn parse_opening_fence_in(line: &str, allow_deep_indent: bool) -> Option<(u8, usize)> {
    let (body, stripped_list) = strip_container_prefix_info(line);
    if !stripped_list && !allow_deep_indent && !has_shallow_indent_after_quote(line) {
        return None;
    }
    let bytes = body.as_bytes();
    let ch = *bytes.first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let count = bytes.iter().take_while(|&&b| b == ch).count();
    if count < 3 {
        return None;
    }
    if ch == b'`' && body[count..].contains('`') {
        return None;
    }
    Some((ch, count))
}

/// 判断是否为匹配 `(ch, min_count)` 的闭围栏行（剥离引用前缀与空白，不误剥代码内列表符）。
pub(crate) fn is_closing_fence(line: &str, ch: u8, min_count: usize) -> bool {
    let body = strip_quote_prefix(line).trim_start_matches([' ', '\t']);
    let count = body.bytes().take_while(|&b| b == ch).count();
    count >= min_count && body[count..].trim().is_empty()
}

/// 判断容器内是否为独占一行的块级公式定界符 `$$`。
pub(crate) fn is_display_math_fence_in(line: &str, allow_deep_indent: bool) -> bool {
    let (body, stripped_list) = strip_container_prefix_info(line);
    if !stripped_list && !allow_deep_indent && !has_shallow_indent_after_quote(line) {
        return false;
    }
    body.trim() == "$$"
}

/// 判断是否为关闭的块级公式定界符行（剥离引用前缀与空白）。
pub(crate) fn is_closing_display_math(line: &str) -> bool {
    strip_quote_prefix(line).trim() == "$$"
}

/// 若文档首行为 YAML 属性头 `---` 或 TOML 属性头 `+++` 且存在闭合分隔行，返回闭合行号。
pub(crate) fn frontmatter_end_line(rope: &Rope) -> Option<usize> {
    if rope.len_lines() <= 1 {
        return None;
    }
    let first = rope_line_trimmed(rope, 0);
    let (delim, is_yaml) = match first.as_ref() {
        "---" => ("---", true),
        "+++" => ("+++", false),
        _ => return None,
    };
    (1..rope.len_lines()).find(|&idx| {
        let cur = rope_line_trimmed(rope, idx);
        cur.as_ref() == delim || (is_yaml && cur.as_ref() == "...")
    })
}

/// 若文档字符串首行为 YAML 属性头 `---` 或 TOML 属性头 `+++` 且闭合，返回属性头结束字节偏移。
pub(crate) fn frontmatter_end_byte(source: &str) -> Option<usize> {
    let first_end = source.find('\n')?;
    let first = source[..first_end].trim_end_matches('\r');
    let is_yaml = first == "---";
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
        if line == delim || (is_yaml && line == "...") {
            return Some(end);
        }
        pos = end;
    }
    None
}

/// 同步扫描块级保护上下文（YAML 属性头、容器内围栏代码块与公式块），不依赖异步解析结果。
pub(crate) fn block_context(rope: &Rope, line: usize) -> Option<CursorContext> {
    let line = line.min(rope.len_lines().saturating_sub(1));
    let mut body_start_line = 0usize;
    if let Some(end) = frontmatter_end_line(rope) {
        if line <= end {
            return Some(CursorContext::Frontmatter);
        }
        body_start_line = end + 1;
    }
    let mut fence: Option<(u8, usize)> = None;
    let mut in_list_container = false;
    for idx in body_start_line..=line {
        let cur = rope_line_trimmed(rope, idx);
        if let Some((mark, open_len)) = fence {
            if idx == line {
                return Some(if mark == b'$' {
                    CursorContext::DisplayMath
                } else {
                    CursorContext::FencedCode
                });
            }
            let is_close = if mark == b'$' {
                is_closing_display_math(&cur)
            } else {
                is_closing_fence(&cur, mark, open_len)
            };
            if is_close {
                fence = None;
            }
        } else if is_display_math_fence_in(&cur, in_list_container) {
            if idx == line {
                return Some(CursorContext::DisplayMath);
            }
            fence = Some((b'$', 2));
        } else if let Some((mark, count)) = parse_opening_fence_in(&cur, in_list_container) {
            if idx == line {
                return Some(CursorContext::FencedCode);
            }
            fence = Some((mark, count));
        } else {
            if idx == line {
                let (body, stripped_list) = strip_container_prefix_info(&cur);
                let trimmed = body.trim();
                if (stripped_list || in_list_container || has_shallow_indent_after_quote(&cur))
                    && trimmed.starts_with("$$")
                    && trimmed.len() > 4
                    && trimmed.ends_with("$$")
                {
                    return Some(CursorContext::DisplayMath);
                }
            }
            if line_starts_list_container(&cur) {
                in_list_container = true;
            } else if resets_list_container(&cur) {
                in_list_container = false;
            }
        }
    }
    None
}

/// 计算单行文本内字节偏移 `at` 处的行内上下文。
///
/// - 反引号行内代码严格按连续反引号长度配对（支持双反引号与转义反引号）。
/// - 单 `$` 行内公式遵循 Pandoc 规则（B-15）：开 `$` 右侧非空白非 `$`，且同行后方存在
///   合法闭合 `$`（左侧非空白、右侧非数字）；价格 `$100` 与变量 `$HOME` 视为正文。
pub fn inline_context(line: &str, at: usize) -> CursorContext {
    let at = at.min(line.len());
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut code_ticks: Option<usize> = None;
    let mut math_close: Option<(usize, usize)> = None; // (closing_start, closing_end)
    let mut link_dest_depth = 0usize;
    let mut in_html_tag = false;
    let mut escaped = false;

    while i < at {
        let b = bytes[i];
        if let Some(open_len) = code_ticks {
            if b == b'`' {
                let mut end = i + 1;
                while end < bytes.len() && bytes[end] == b'`' {
                    end += 1;
                }
                if end - i == open_len {
                    if end > at {
                        return CursorContext::InlineCode;
                    }
                    code_ticks = None;
                }
                i = end;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some((close_start, close_end)) = math_close {
            if i == close_start {
                if close_end > at {
                    return CursorContext::InlineMath;
                }
                math_close = None;
                i = close_end;
                continue;
            }
            i += 1;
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
            if end >= at {
                return CursorContext::InlineCode;
            }
            i = end;
            continue;
        }
        if b == b'$' {
            if let Some((close_start, close_end)) = find_inline_math_close(bytes, i) {
                if close_end > at {
                    return CursorContext::InlineMath;
                }
                math_close = Some((close_start, close_end));
                i += if bytes.get(i + 1) == Some(&b'$') {
                    2
                } else {
                    1
                };
                continue;
            }
            i += 1;
            continue;
        }
        if b == b']' && bytes.get(i + 1) == Some(&b'(') {
            link_dest_depth = 1;
            i += 2;
            continue;
        }
        if b == b'<'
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

    if code_ticks.is_some() {
        return CursorContext::InlineCode;
    }
    if math_close.is_some() {
        return CursorContext::InlineMath;
    }
    if link_dest_depth > 0 {
        return CursorContext::LinkDestination;
    }
    if in_html_tag {
        return CursorContext::HtmlTag;
    }
    if escaped {
        return CursorContext::Escaped;
    }

    let before = &line[..at];
    let token = before
        .rsplit(|c: char| {
            c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\'' | '<' | '（' | '【' | '「')
        })
        .next()
        .unwrap_or("");
    if token.starts_with("https://") || token.starts_with("http://") || token.starts_with("www.") {
        return CursorContext::BareUrl;
    }
    CursorContext::Prose
}

/// 从 `open` 位置的 `$`（或 `$$`）向后寻找合法的行内公式闭合位置 `(close_start, close_end)`。
///
/// - `$$...$$`：匹配同行下一个未转义的 `$$`。
/// - `$...$`（Pandoc B-15 规则）：开 `$` 右侧不能是空白或 `$`；闭合 `$` 左侧不能是空白、
///   右侧不能是 ASCII 数字。若中途遇到左侧为空白的未转义 `$`（说明前一个 `$` 只是价格/变量，
///   如 `价格 $25，示例 $x$`），立即放弃配对，以免误吞后方真正的公式。
pub(crate) fn find_inline_math_close(bytes: &[u8], open: usize) -> Option<(usize, usize)> {
    let len = bytes.len();
    if open >= len || bytes[open] != b'$' {
        return None;
    }
    // 行内双美元符 $$...$$
    if bytes.get(open + 1) == Some(&b'$') {
        let mut j = open + 2;
        while j + 1 < len {
            if bytes[j] == b'\\' {
                j += 2;
                continue;
            }
            if bytes[j] == b'$' && bytes[j + 1] == b'$' {
                return Some((j, j + 2));
            }
            j += 1;
        }
        return None;
    }
    // 行内单美元符 $...$
    let after = *bytes.get(open + 1)?;
    if after.is_ascii_whitespace() || after == b'$' {
        return None;
    }
    let mut j = open + 1;
    while j < len {
        if bytes[j] == b'\\' {
            j += 2;
            continue;
        }
        if bytes[j] == b'$' {
            let prev = bytes[j - 1];
            if prev.is_ascii_whitespace() {
                return None;
            }
            let next_is_digit = bytes.get(j + 1).is_some_and(u8::is_ascii_digit);
            if !next_is_digit {
                return Some((j, j + 1));
            }
            return None;
        }
        j += 1;
    }
    None
}

/// 统一判定 `rope` 中字符偏移 `caret_char` 处的光标上下文。
///
/// 无论 `leaf` 是否可用或是否新鲜，均先执行同步块级扫描，保证异步解析追平前后行为一致。
pub(crate) fn cursor_context(
    rope: &Rope,
    caret_char: usize,
    leaf: Option<&LiveLeaf>,
) -> CursorContext {
    let caret_char = caret_char.min(rope.len_chars());
    let caret_byte = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret_byte);
    if let Some(ctx) = block_context(rope, line) {
        return ctx;
    }
    if leaf.is_some_and(|l| !l.prose && !l.table) {
        return CursorContext::FencedCode;
    }
    let text = rope_line_trimmed(rope, line);
    let at = (caret_byte - rope.line_to_byte(line)).min(text.len());
    inline_context(&text, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapping::SourceBridge;
    use plinth_markdown as markdown;

    fn ctx_at(src: &str, marker: &str, use_leaf: bool) -> CursorContext {
        let at_byte = src.find(marker).expect("marker must exist");
        let clean = src.replace(marker, "");
        let rope = Rope::from_str(&clean);
        let caret_char = rope.byte_to_char(at_byte);
        let parsed = use_leaf.then(|| markdown::parse(&clean));
        let leaf = parsed
            .as_ref()
            .and_then(|p| SourceBridge::new(&rope, p, 1, Some(1)).leaf_at(at_byte));
        cursor_context(&rope, caret_char, leaf.as_ref())
    }

    #[test]
    fn m8_1_single_dollar_prices_and_vars_stay_prose() {
        assert_eq!(ctx_at("价格 $100，折扣|", "|", false), CursorContext::Prose);
        assert_eq!(
            ctx_at("变量 $HOME 与 $PATH|", "|", false),
            CursorContext::Prose
        );
        assert_eq!(ctx_at("$x + |", "|", false), CursorContext::Prose);
        assert_eq!(
            ctx_at("价格 $25，示例 $x$ 正文|", "|", false),
            CursorContext::Prose
        );
        assert_eq!(
            ctx_at("价格 $25，示例 $x|$ 正文", "|", false),
            CursorContext::InlineMath
        );
        assert_eq!(ctx_at("$x$| 与 $y$", "|", false), CursorContext::Prose);
        assert_eq!(ctx_at("$x|$ 与 $y$", "|", false), CursorContext::InlineMath);
        assert_eq!(ctx_at("$x$ 与 |$y$", "|", false), CursorContext::Prose);
        assert_eq!(ctx_at("$x$ 与 $y|$", "|", false), CursorContext::InlineMath);
    }

    #[test]
    fn m8_2_container_fences_and_display_math_are_protected() {
        assert_eq!(
            ctx_at("> ```rust\n> let x = |1;\n> ```", "|", false),
            CursorContext::FencedCode
        );
        assert_eq!(
            ctx_at("- item\n  ```rust\n  let x = |1;\n  ```", "|", false),
            CursorContext::FencedCode
        );
        assert_eq!(
            ctx_at("- ```rust\n  let x = |1;\n  ```", "|", false),
            CursorContext::FencedCode
        );
        assert_eq!(
            ctx_at("> $$\n> x^2 + |1\n> $$", "|", false),
            CursorContext::DisplayMath
        );
        assert_eq!(
            ctx_at("```rust\n- ```\nstill |code\n```", "|", false),
            CursorContext::FencedCode
        );
    }

    #[test]
    fn m8_3_frontmatter_and_fences_protected_without_leaf() {
        assert_eq!(
            ctx_at("---\ntitle: |demo\n---\n\n正文", "|", false),
            CursorContext::Frontmatter
        );
        assert_eq!(
            ctx_at("---\ntitle: demo\n---\n\n|正文", "|", false),
            CursorContext::Prose
        );
        assert_eq!(
            ctx_at("```\n|[] \n```", "|", false),
            CursorContext::FencedCode
        );
        assert_eq!(
            ctx_at("$$\n|[] \n$$", "|", false),
            CursorContext::DisplayMath
        );
    }

    #[test]
    fn m8_4_double_and_escaped_backticks_pair_accurately() {
        assert_eq!(ctx_at("``a ` b`` |正文", "|", false), CursorContext::Prose);
        assert_eq!(
            ctx_at("``a ` |b`` 正文", "|", false),
            CursorContext::InlineCode
        );
        assert_eq!(
            ctx_at("\\`不是代码 |正文", "|", false),
            CursorContext::Prose
        );
    }

    #[test]
    fn m8_6_links_html_escape_and_urls_are_protected() {
        assert_eq!(
            ctx_at("[说明](https://example.com/a|b)", "|", false),
            CursorContext::LinkDestination
        );
        assert_eq!(
            ctx_at("<div class=\"|a\">", "|", false),
            CursorContext::HtmlTag
        );
        assert_eq!(ctx_at("a\\|b", "|", false), CursorContext::Escaped);
        assert_eq!(
            ctx_at("访问 https://example.com/a|b", "|", false),
            CursorContext::BareUrl
        );
    }

    #[test]
    fn toml_frontmatter_and_deep_indent_fences() {
        assert_eq!(
            ctx_at("+++\ntitle = \"|demo\"\n+++\n\n正文", "|", false),
            CursorContext::Frontmatter
        );
        assert_eq!(
            ctx_at("+++\ntitle = \"demo\"\n+++\n\n|正文", "|", false),
            CursorContext::Prose
        );
        // 独立 4 空格缩进代码块里的反引号不误开围栏，不污染后续正文。
        assert_eq!(
            ctx_at("Normal para\n\n    ```rust\n\nAfter |para", "|", false),
            CursorContext::Prose
        );
        // 列表容器内 4 空格缩进的围栏仍正常保护。
        assert_eq!(
            ctx_at(
                "10. item\n    ```rust\n    let x = |1;\n    ```",
                "|",
                false
            ),
            CursorContext::FencedCode
        );
    }

    #[test]
    fn leaf_and_no_leaf_agree_across_samples() {
        let samples = [
            "---\ntitle: |demo\n---\n\n正文",
            "> ```rust\n> let a = |1;\n> ```",
            "- item\n  ```\n  |code\n  ```",
            "价格 $100，折扣|",
            "变量 $HOME 与 $PATH|",
            "$x|$ 与 $y$",
            "``a ` b`` |正文",
            "\\`不是代码 |正文",
            "$$\n|x+y\n$$",
        ];
        for s in samples {
            assert_eq!(
                ctx_at(s, "|", true),
                ctx_at(s, "|", false),
                "mismatch for sample: {s:?}"
            );
        }
    }
}

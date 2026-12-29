//! 统一的编辑器光标上下文判定模块（块级 + 行内）。
//!
//! 供智能标点、中英文自动空格、空格块级输入规则与智能粘贴共用同一份扫描逻辑，
//! 叶子缺失或过期时同步检查块级边界，再检查行内定界符。解析追平不能改变输入结果。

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
    /// 已核对的非正文块。例如列表中的分隔线或缩进代码。
    Block(crate::LeafKind),
    /// 旧画面中的块尚未确认。暂不触发智能输入，也不把它认作围栏。
    UnverifiedBlock,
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

/// 围栏只在开行所属的容器内生效。代码里的新引用或列表记号必须保留为代码内容。
#[derive(Clone, Copy)]
enum Container {
    Quote,
    List(usize),
}

impl Container {
    fn continuation(self, line: &str) -> Option<Cow<'_, str>> {
        match self {
            Self::Quote => {
                let rest = shallow_body(line)?.strip_prefix('>')?;
                Some(Cow::Borrowed(
                    rest.strip_prefix([' ', '\t']).unwrap_or(rest),
                ))
            }
            Self::List(width) => {
                let mut columns = 0;
                for (i, ch) in line.bytes().enumerate() {
                    match ch {
                        b' ' => columns += 1,
                        b'\t' => columns += 4 - columns % 4,
                        _ => return None,
                    }
                    if columns >= width {
                        let rest = &line[i + 1..];
                        if columns > width {
                            let mut out = " ".repeat(columns - width);
                            out.push_str(rest);
                            return Some(Cow::Owned(out));
                        }
                        return Some(Cow::Borrowed(rest));
                    }
                }
                Some(Cow::Borrowed("")) // 列表内的空行可以不缩进。
            }
        }
    }
}

/// 容器前缀之外，围栏最多允许三个空格。
fn shallow_body(line: &str) -> Option<&str> {
    let body = line.trim_start_matches(' ');
    (line.len() - body.len() <= 3 && !body.starts_with('\t')).then_some(body)
}

#[derive(Default)]
pub(crate) struct BlockScanner {
    containers: Vec<Container>,
    fence: Option<(u8, usize)>,
}

impl BlockScanner {
    /// 实时输入与全文整理共用开闭围栏判定，返回当前行的保护类型（包含开、闭行）。
    pub(crate) fn scan(&mut self, line: &str) -> Option<CursorContext> {
        self.scan_with_list_open(line).0
    }

    /// 扫描单行并返回 `(保护上下文, 本行是否开启了列表项容器)`。
    fn scan_with_list_open(&mut self, line: &str) -> (Option<CursorContext>, bool) {
        let mut cur = Cow::Borrowed(line);
        for i in 0..self.containers.len() {
            let next: Option<Result<usize, String>> =
                match self.containers[i].continuation(cur.as_ref()) {
                    Some(Cow::Borrowed("")) => Some(Ok(cur.len())),
                    Some(Cow::Borrowed(s)) => Some(Ok(s.as_ptr() as usize - cur.as_ptr() as usize)),
                    Some(Cow::Owned(s)) => Some(Err(s)),
                    None => None,
                };
            match next {
                Some(Ok(start)) => {
                    if start > 0 {
                        cur = match cur {
                            Cow::Borrowed(b) => Cow::Borrowed(&b[start..]),
                            Cow::Owned(mut o) => {
                                o.drain(..start);
                                Cow::Owned(o)
                            }
                        };
                    }
                }
                Some(Err(s)) => {
                    cur = Cow::Owned(s);
                }
                None => {
                    self.containers.truncate(i);
                    self.fence = None;
                    break;
                }
            }
        }
        let mut line = cur.as_ref();
        if let Some((mark, min_count)) = self.fence {
            if let Some(body) = shallow_body(line) {
                let count = body.bytes().take_while(|&b| b == mark).count();
                let closed = if mark == b'$' {
                    body.trim_end().ends_with("$$")
                } else {
                    count >= min_count && body[count..].trim_matches([' ', '\t']).is_empty()
                };
                if closed {
                    self.fence = None;
                }
            }
            return (
                Some(if mark == b'$' {
                    CursorContext::DisplayMath
                } else {
                    CursorContext::FencedCode
                }),
                false,
            );
        }

        let mut opened_list = false;
        let body = loop {
            let Some(body) = shallow_body(line) else {
                return (None, opened_list);
            };
            if let Some(Cow::Borrowed(rest)) = Container::Quote.continuation(line) {
                self.containers.push(Container::Quote);
                line = rest;
            } else if let Some(parsed) =
                plinth_markdown::list_syntax::parse_list_line_no_quote(line)
            {
                self.containers.push(Container::List(parsed.content_col()));
                opened_list = true;
                line = &line[parsed.marker_end()..];
            } else {
                break body;
            }
        };
        let Some(&mark) = body.as_bytes().first() else {
            return (None, opened_list);
        };
        if mark == b'$' {
            let trimmed = body.trim_end();
            if trimmed == "$$" {
                self.fence = Some((mark, 2));
                return (Some(CursorContext::DisplayMath), opened_list);
            }
            let ctx = (trimmed.len() > 4 && trimmed.starts_with("$$") && trimmed.ends_with("$$"))
                .then_some(CursorContext::DisplayMath);
            return (ctx, opened_list);
        }
        if !matches!(mark, b'`' | b'~') {
            return (None, opened_list);
        }
        let count = body.bytes().take_while(|&b| b == mark).count();
        if count < 3 || (mark == b'`' && body[count..].contains('`')) {
            return (None, opened_list);
        }
        self.fence = Some((mark, count));
        (Some(CursorContext::FencedCode), opened_list)
    }
}

/// 判断行号切片 `lines` 中的每一行是否处于正文中的真实列表项行首
/// （排除 YAML/TOML 属性头、围栏代码块、数学公式块及无外层列表的 4 空格缩进代码块）。
///
/// 仅流式扫描至 `lines` 的最后一行，避免拷贝整篇文档；输入未排序时会自动按行号排序后回填。
pub fn prose_task_lines(rope: &Rope, lines: &[usize]) -> Vec<bool> {
    let mut out = vec![false; lines.len()];
    if lines.is_empty() {
        return out;
    }
    let sorted = lines.windows(2).all(|w| w[0] <= w[1]);
    let ordered_buf: Vec<(usize, usize)>;
    let ordered: &[(usize, usize)] = if sorted {
        &[]
    } else {
        let mut pairs: Vec<(usize, usize)> = lines
            .iter()
            .copied()
            .enumerate()
            .map(|(i, l)| (l, i))
            .collect();
        pairs.sort_unstable_by_key(|&(l, _)| l);
        ordered_buf = pairs;
        &ordered_buf
    };
    let line_at = |idx: usize| -> usize { if sorted { lines[idx] } else { ordered[idx].0 } };
    let out_at = |idx: usize| -> usize { if sorted { idx } else { ordered[idx].1 } };

    let body_start = frontmatter_end_line(rope).map_or(0, |end| end + 1);
    let mut target = 0usize;
    while target < lines.len() && line_at(target) < body_start {
        target += 1;
    }
    if target >= lines.len() {
        return out;
    }
    let max_line = line_at(lines.len() - 1).min(rope.len_lines().saturating_sub(1));
    if body_start > max_line {
        return out;
    }
    let mut scanner = BlockScanner::default();
    for (offset, row) in rope
        .lines_at(body_start)
        .take(max_line + 1 - body_start)
        .enumerate()
    {
        let row_idx = body_start + offset;
        let text = Cow::<str>::from(row);
        let (_, opened_list) = scanner.scan_with_list_open(text.trim_end_matches(['\r', '\n']));
        while target < lines.len() && line_at(target) == row_idx {
            out[out_at(target)] = opened_list;
            target += 1;
        }
        if target >= lines.len() {
            break;
        }
    }
    out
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

#[cfg(test)]
thread_local! {
    // 性能回归按本测试线程进入前缀扫描的次数判断，避免机器速度影响结果。
    static PREFIX_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// 同步扫描块级保护上下文（YAML 属性头、容器内围栏代码块与公式块），不依赖异步解析结果。
/// 额外返回在目标行结束时是否仍处于未闭合的围栏/属性头内部。
pub(crate) fn block_context_with_open(rope: &Rope, line: usize) -> Option<(CursorContext, bool)> {
    #[cfg(test)]
    PREFIX_SCANS.set(PREFIX_SCANS.get() + 1);
    let line = line.min(rope.len_lines().saturating_sub(1));
    let mut body_start_line = 0usize;
    if let Some(end) = frontmatter_end_line(rope) {
        if line <= end {
            return Some((CursorContext::Frontmatter, true));
        }
        body_start_line = end + 1;
    }
    let mut scanner = BlockScanner::default();
    let mut result = None;
    for row in rope
        .lines_at(body_start_line)
        .take(line + 1 - body_start_line)
    {
        let text = Cow::<str>::from(row);
        result = scanner.scan(text.trim_end_matches(['\r', '\n']));
    }
    result.map(|ctx| (ctx, scanner.fence.is_some()))
}

/// 同步扫描块级保护上下文（YAML 属性头、容器内围栏代码块与公式块），不依赖异步解析结果。
pub(crate) fn block_context(rope: &Rope, line: usize) -> Option<CursorContext> {
    block_context_with_open(rope, line).map(|(ctx, _)| ctx)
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

/// 已解析的正文可排除围栏代码。属性头或潜在的未闭合公式仍须核对原文。
fn parsed_prose(rope: &Rope, leaf: &LiveLeaf, line: usize) -> bool {
    leaf.fresh
        && leaf.kind.is_prose()
        && leaf.at <= rope.len_bytes()
        && rope.byte_to_line(leaf.at) == line
        && !leaf.may_have_math_fence
        && !(rope.line(0).len_bytes() <= 5
            && matches!(rope_line_trimmed(rope, 0).as_ref(), "---" | "+++"))
}

/// 结构命令先核对当前原文。只有同一行的有效正文快照能够排除保护块。
/// 过期叶子即使仍有合法的字节范围，也不能替新输入的围栏作决定。
pub(crate) fn block_at(
    rope: &Rope,
    line: usize,
    leaf: Option<&LiveLeaf>,
) -> Option<(CursorContext, bool)> {
    if leaf.is_some_and(|l| parsed_prose(rope, l, line)) {
        return None;
    }
    block_context_with_open(rope, line)
}

/// 统一判定光标上下文。解析未追平时仍同步检查块级保护。
pub(crate) fn cursor_context(
    rope: &Rope,
    caret_char: usize,
    leaf: Option<&LiveLeaf>,
) -> CursorContext {
    let caret_char = caret_char.min(rope.len_chars());
    let caret_byte = rope.char_to_byte(caret_char);
    let line = rope.byte_to_line(caret_byte);
    if let Some((ctx, _)) = block_at(rope, line, leaf.filter(|l| l.at == caret_byte)) {
        return ctx;
    }
    if let Some(leaf) = leaf.filter(|l| !l.kind.uses_text_position()) {
        return if leaf.fresh && leaf.at == caret_byte {
            CursorContext::Block(leaf.kind)
        } else {
            CursorContext::UnverifiedBlock
        };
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

    #[test]
    fn resolved_prose_does_not_rescan_the_entire_prefix_for_a_structural_key() {
        use crate::commands::{DeleteOptions, KeyContext};
        use plinth_core::{LineEnding, Selection};
        let text = "普通段落与价格 $3\n\n".repeat(8000) + "- 末项";
        let rope = Rope::from_str(&text);
        let md = markdown::parse(&text);
        let src = SourceBridge::current(&rope, &md);
        let ctx = KeyContext::new(src, Selection::point(rope.len_chars()), LineEnding::Lf);
        PREFIX_SCANS.set(0);
        assert!(ctx.enter(false, None).is_some());
        let _ = ctx.delete(false, DeleteOptions::default());
        assert_eq!(ctx.item_path().unwrap().item.line, 16000);
        assert_eq!(PREFIX_SCANS.get(), 0);
    }

    #[test]
    fn ordinary_typing_without_parse_skips_prefix_scans() {
        use crate::cjk::{CjkInsertOptions, plan_cjk_insert_rule};
        let rope = Rope::from_str(&("正文\n".repeat(10_000) + "~~~rust\nlet x = "));
        let caret = plinth_core::Selection::point(rope.len_chars());
        let opts = CjkInsertOptions {
            auto_pair_cjk: true,
            ..Default::default()
        };
        PREFIX_SCANS.set(0);
        for input in ["a", "中", "👩‍💻", " ", "."] {
            assert!(plan_cjk_insert_rule(&rope, caret, None, input, opts).is_none());
        }
        assert_eq!(PREFIX_SCANS.get(), 0);
        // 会触发配对的输入仍需检查围栏，不能因为走快路径就改写代码。
        assert!(plan_cjk_insert_rule(&rope, caret, None, "（", opts).is_none());
        assert_eq!(PREFIX_SCANS.get(), 1);
    }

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
    fn non_text_leaves_do_not_masquerade_as_code_fences() {
        use crate::LeafKind;
        for (marked, kind) in [
            ("> │---", LeafKind::Rule),
            ("    │---", LeafKind::Code),
            ("<div>\n│---\n</div>", LeafKind::Html),
        ] {
            let context = ctx_at(marked, "│", true);
            assert_eq!(context, CursorContext::Block(kind), "{marked:?}");
            assert!(!context.is_prose());
        }
        let text = "前文\n\n---";
        let rope = Rope::from_str(text);
        let md = markdown::parse(text);
        let stale = SourceBridge::new(&rope, &md, 2, Some(1)).leaf_at(text.len());
        let at = rope.len_chars();
        assert_eq!(
            cursor_context(&rope, at, stale.as_ref()),
            CursorContext::UnverifiedBlock
        );
        assert_eq!(
            ctx_at("~~~\n│---\n~~~", "│", true),
            CursorContext::FencedCode
        );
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
    fn prefix_candidates_still_protect_unclosed_math_and_headers() {
        for (source, expected) in [
            ("价格 $3\n\n|正文\n\n$$", CursorContext::Prose),
            ("> $$\n> 还没写完 |", CursorContext::DisplayMath),
            ("$$\n- |标记\n$$", CursorContext::DisplayMath),
            ("---\r\n标题 |字\r\n---", CursorContext::Frontmatter),
            ("+++\n|正文\n+++", CursorContext::Frontmatter),
            ("段内 $$a$$\n\n- |文字", CursorContext::Prose),
            ("```\n$$\n```\n\n- |文字", CursorContext::Prose),
        ] {
            for parsed in [false, true] {
                assert_eq!(
                    ctx_at(source, "|", parsed),
                    expected,
                    "{source:?}, parsed={parsed}"
                );
            }
        }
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
        // 任务列表项内的围栏按 CommonMark 内容列计算（不计入 `[ ] ` 四列）。
        assert_eq!(
            ctx_at(
                "10. [ ] task\n    ```rust\n    let x = |1;\n    ```",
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
            "$$\n|x+y",
            "+++\ntitle = \"|demo\"\n+++\n\n正文",
            "~~~md\n> ~~~\n中文|Rust\n~~~\n\n正文Rust",
            "~~~md\n    ~~~\n中文Rust\n~~~\n\n正文|Rust",
        ];
        for s in samples {
            assert_eq!(
                ctx_at(s, "|", true),
                ctx_at(s, "|", false),
                "mismatch for sample: {s:?}"
            );
        }
    }

    #[test]
    fn prose_task_lines_matches_list_container_context_without_full_string() {
        let doc = concat!(
            "---\n",              // 0: fm
            "- [ ] fm\n",         // 1: fm
            "---\n",              // 2: fm
            "- [ ] top\n",        // 3: true
            "> - [ ] quoted\n",   // 4: true
            "- parent\n",         // 5: true (list)
            "  - child\n",        // 6: true (list)
            "    - [ ] deep\n",   // 7: true (3rd-level nested task)
            "```\n",              // 8: fence open
            "- [ ] in code\n",    // 9: false
            "```\n",              // 10: fence close
            "$$\n",               // 11: math open
            "- [ ] in math\n",    // 12: false
            "$$\n",               // 13: math close
            "Paragraph\n",        // 14: prose
            "\n",                 // 15: blank
            "    - [ ] indent\n"  // 16: indented code -> false
        );
        let rope = Rope::from_str(doc);
        let query = [1, 3, 4, 7, 9, 12, 16];
        assert_eq!(
            prose_task_lines(&rope, &query),
            vec![false, true, true, true, false, false, false]
        );

        // Unsorted query lines are handled cleanly.
        assert_eq!(
            prose_task_lines(&rope, &[9, 3, 16, 4]),
            vec![false, true, false, true]
        );

        // Real task after an unclosed fence inside a quote is still recognized.
        let after_q = Rope::from_str("> ```\n> code\n- [ ] real task\n");
        assert_eq!(
            prose_task_lines(&after_q, &[0, 1, 2]),
            vec![false, false, true]
        );

        // Tab overshoot past Container::List(2) leaves 2 spaces -> 4-space indented code.
        let tab_over = Rope::from_str("- item\n\t  - [ ] code\n");
        assert_eq!(prose_task_lines(&tab_over, &[0, 1]), vec![true, false]);
    }
}

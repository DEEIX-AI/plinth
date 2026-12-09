//! `CommonMark` 块拼接点的局部消歧。

use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};

use super::{ListMarker, first_line, last_eol, parse_list_marker_line};

/// 块拼接时的文档约束。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuardOptions {
    /// 已存在有效的属性头。
    pub has_frontmatter: bool,
    /// 写入新分隔符使用的行尾。
    pub eol: &'static str,
    /// 是否须保留相邻同标记列表的独立性。
    pub keep_separate_lists: bool,
}

impl GuardOptions {
    pub(super) fn new(has_frontmatter: bool, crlf: bool) -> Self {
        Self {
            has_frontmatter,
            eol: if crlf { "\r\n" } else { "\n" },
            keep_separate_lists: true,
        }
    }
}

/// 安全拼接的局部替换内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedSplice {
    /// 追加到前缀的闭合行和分隔符。
    pub prefix_fix: String,
    /// 待插入的块。
    pub body: String,
    /// 用指定内容替换后缀的最初若干字节。
    pub after_prefix_replace: Option<(usize, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListFamily {
    Bullet(char),
    Ordered(char),
}

fn list_family(line: &str) -> Option<ListFamily> {
    let (indent, marker, _) = parse_list_marker_line(line)?;
    if indent > 3 {
        return None;
    }
    Some(match marker {
        ListMarker::Bullet(bullet) | ListMarker::Task { bullet, .. } => ListFamily::Bullet(bullet),
        ListMarker::Ordered(delimiter) => ListFamily::Ordered(delimiter),
    })
}

#[derive(Default)]
struct ClosingEdge {
    fence: Option<String>,
    list: Option<ListFamily>,
    paragraph_container: bool,
}

struct OpeningEdge {
    list: Option<ListFamily>,
    html: bool,
}

impl ClosingEdge {
    fn at(text: &str) -> Self {
        let mut edge = Self::default();
        let mut depth = 0;
        let mut container = false;
        for (event, range) in Parser::new_ext(text, crate::options()).into_offset_iter() {
            match event {
                Event::Start(tag) => {
                    if depth == 0 {
                        container = matches!(tag, Tag::BlockQuote(_) | Tag::List(_));
                        edge.list = if matches!(tag, Tag::List(_)) {
                            list_family(first_line(&text[range.start..]).trim_end_matches('\r'))
                        } else {
                            None
                        };
                        edge.paragraph_container = false;
                        edge.fence = None;
                        if let Tag::CodeBlock(CodeBlockKind::Fenced(_)) = tag {
                            edge.fence = open_marker(&text[range]);
                        }
                    }
                    edge.paragraph_container |= container && matches!(tag, Tag::Paragraph);
                    depth += 1;
                }
                Event::End(_) => depth -= 1,
                Event::DisplayMath(_) | Event::Rule if depth == 0 => edge = Self::default(),
                _ => {}
            }
        }
        // The parser treats an unfinished display-math opener as ordinary text.
        if edge.fence.is_none() && !container {
            let fence_ranges: Vec<_> = crate::code_fences(text).map(|fence| fence.source).collect();
            let mut math = None;
            let mut line_start = 0;
            for raw_line in text.split_inclusive('\n') {
                let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
                let inside_fence = fence_ranges
                    .iter()
                    .any(|range| line_start >= range.start && line_start < range.end);
                line_start += raw_line.len();
                if inside_fence || line.starts_with([' ', '\t', '>']) {
                    continue;
                }
                if line.trim_end() == "$$" {
                    math = if math.is_some() {
                        None
                    } else {
                        Some("$$".to_owned())
                    };
                }
            }
            if math.is_some() {
                edge.fence = math;
            }
        }
        edge
    }
}

fn open_marker(source: &str) -> Option<String> {
    let opener = first_line(source).trim_start_matches(' ');
    let marker = opener.as_bytes().first().copied()?;
    let len = opener.bytes().take_while(|&byte| byte == marker).count();
    if len < 3 {
        return None;
    }
    let closed = source.lines().skip(1).any(|line| {
        let trimmed = line.trim_start_matches(' ');
        let run = trimmed.bytes().take_while(|&byte| byte == marker).count();
        line.len() - trimmed.len() <= 3 && run >= len && trimmed[run..].trim().is_empty()
    });
    (!closed).then(|| opener[..len].to_owned())
}

impl OpeningEdge {
    fn at(text: &str) -> Self {
        let first = text
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("");
        Self {
            list: list_family(first),
            html: first.trim_start().starts_with('<'),
        }
    }
}

fn required_blank_lines(left: &ClosingEdge, right: &OpeningEdge, separate: bool) -> Option<usize> {
    if separate && left.list.is_some() && left.list == right.list {
        None
    } else {
        Some(usize::from(
            separate || left.fence.is_some() || (left.paragraph_container && right.html),
        ))
    }
}

fn leading_rule(before: &str, right: &str, opts: GuardOptions) -> bool {
    if opts.has_frontmatter || !before.is_empty() {
        return false;
    }
    let mut lines = right.lines();
    lines
        .next()
        .is_some_and(|line| line.trim_start_matches('\u{feff}') == "---")
        && lines.any(|line| matches!(line, "---" | "..."))
}

fn seam(before: &str, after: &str, opts: GuardOptions) -> String {
    if before.trim().is_empty() || after.trim().is_empty() {
        return String::new();
    }
    let left = ClosingEdge::at(before);
    let right = OpeningEdge::at(after);
    let mut fix = String::new();
    if let Some(fence) = &left.fence {
        if last_eol(before) == 0 {
            fix.push_str(opts.eol);
        }
        fix.push_str(fence);
    }
    let available = if fix.is_empty() {
        before
            .bytes()
            .rev()
            .take_while(|b| matches!(b, b'\n' | b'\r'))
            .filter(|&b| b == b'\n')
            .count()
    } else {
        0
    };
    let following = after
        .bytes()
        .take_while(|b| matches!(b, b'\r' | b'\n'))
        .filter(|&b| b == b'\n')
        .count();
    let newlines = required_blank_lines(&left, &right, opts.keep_separate_lists);
    let needed = 1 + newlines.unwrap_or(1);
    fix.push_str(
        &opts.eol.repeat(
            needed.saturating_sub(available + if newlines.is_some() { following } else { 0 }),
        ),
    );
    if newlines.is_none() {
        // CommonMark joins same-marker lists regardless of blank lines. A hidden HTML block
        // preserves their markers, start numbers and independent list structure.
        fix.push_str("<!-- -->");
        fix.push_str(opts.eol);
    }
    fix
}

/// 如果正文在开放的顶层围栏内结束，返回建立可编辑空段需要追加的闭合行。
pub fn close_fence_before_paragraph(source: &str, eol: &str) -> Option<String> {
    let fence = ClosingEdge::at(source).fence?;
    let lead = if source.ends_with('\n') { "" } else { eol };
    Some(format!("{lead}{fence}{eol}{eol}"))
}

/// 规划插入块及其两侧分隔，仅改写切口暴露的边界。
pub fn guard_splice(
    before: &str,
    inserted: &str,
    after: &str,
    opts: GuardOptions,
) -> GuardedSplice {
    let prefix_fix = seam(before, inserted, opts);
    let mut body = inserted.to_owned();
    if leading_rule(
        before,
        &format!("{inserted}{eol}{after}", eol = opts.eol),
        opts,
    ) {
        let bom = usize::from(body.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
        body.insert(bom, '-');
    } else if !before.trim().is_empty()
        && body
            .lines()
            .next()
            .map(str::trim)
            .is_some_and(|line| !line.is_empty() && line.bytes().all(|b| b == b'='))
    {
        let trailing_newlines = before
            .bytes()
            .rev()
            .take_while(|b| matches!(b, b'\r' | b'\n'))
            .filter(|&b| b == b'\n')
            .count()
            + prefix_fix
                .bytes()
                .rev()
                .take_while(|b| matches!(b, b'\r' | b'\n'))
                .filter(|&b| b == b'\n')
                .count();
        if trailing_newlines < 2 {
            body.insert(0, '\\');
        }
    }
    body.push_str(&seam(inserted, after, opts));
    GuardedSplice {
        prefix_fix,
        body,
        after_prefix_replace: None,
    }
}

pub(super) fn guard_after_delete(
    before: &str,
    after: &str,
    opts: GuardOptions,
) -> Option<GuardedSplice> {
    let after_prefix_replace = leading_rule(before, after, opts).then(|| {
        let bom = usize::from(after.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
        (bom + 3, format!("{}----", &after[..bom]))
    });
    let left = ClosingEdge::at(before);
    let right = OpeningEdge::at(after);
    let needs_seam = left.fence.is_some()
        || (left.paragraph_container && right.html)
        || (opts.keep_separate_lists && left.list.is_some() && left.list == right.list);
    let prefix_fix = if needs_seam {
        seam(before, after, opts)
    } else {
        String::new()
    };
    (!prefix_fix.is_empty() || after_prefix_replace.is_some()).then_some(GuardedSplice {
        prefix_fix,
        body: String::new(),
        after_prefix_replace,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closes_top_level_fences_with_native_line_endings() {
        for fence in ["\x60\x60\x60\x60rust", "~~~text", "$$"] {
            let before = format!("# title\r\n\r\n{fence}\r\ncontent");
            let plan = guard_splice(&before, "new block", "", GuardOptions::new(false, true));
            let run = fence.trim_end_matches(char::is_alphabetic);
            assert_eq!(plan.prefix_fix, format!("\r\n{run}\r\n\r\n"));
        }
    }

    #[test]
    fn closes_unclosed_math_even_when_earlier_code_fence_contains_dollars() {
        let before = "```text\n$$\n```\n\n$$\nx + y";
        let plan = guard_splice(before, "after", "", GuardOptions::new(false, false));
        assert_eq!(plan.prefix_fix, "\n$$\n\n");
    }

    #[test]
    fn guard_after_delete_protects_open_fence_and_quote_before_html() {
        let fence_fix = guard_after_delete(
            "```rust\nlet x = 1;\n",
            "tail\n",
            GuardOptions::new(false, false),
        )
        .unwrap();
        assert_eq!(fence_fix.prefix_fix, "```\n\n");

        let html_fix =
            guard_after_delete("> quote\n", "<span>", GuardOptions::new(false, false)).unwrap();
        assert_eq!(html_fix.prefix_fix, "\n");
    }

    #[test]
    fn escapes_equals_only_when_adjacent_to_preceding_paragraph() {
        let at_start = guard_splice("", "===", "", GuardOptions::new(false, false));
        assert_eq!(at_start.body, "===");

        let separated = guard_splice("prev\n\n", "===", "", GuardOptions::new(false, false));
        assert_eq!(separated.body, "===");

        let adjacent = guard_splice(
            "prev\n",
            "===",
            "",
            GuardOptions {
                keep_separate_lists: false,
                ..GuardOptions::new(false, false)
            },
        );
        assert_eq!(adjacent.body, "\\===");
    }

    #[test]
    fn separates_non_interrupting_html_from_a_quote_paragraph() {
        let plan = guard_splice(
            "> paragraph\n",
            "<span>",
            "",
            GuardOptions::new(false, false),
        );
        assert_eq!(plan.prefix_fix, "\n");
    }

    #[test]
    fn disambiguates_leading_rule_closed_with_dots_or_preceded_by_bom() {
        let dots = guard_after_delete(
            "",
            "---\n\ntitle: foo\n...\n\nbody\n",
            GuardOptions::new(false, false),
        )
        .unwrap();
        assert_eq!(dots.after_prefix_replace, Some((3, "----".into())));

        let bom = guard_after_delete(
            "",
            "\u{feff}---\n\ntitle: foo\n---\n\nbody\n",
            GuardOptions::new(false, false),
        )
        .unwrap();
        let bom_len = '\u{feff}'.len_utf8();
        assert_eq!(
            bom.after_prefix_replace,
            Some((bom_len + 3, "\u{feff}----".into()))
        );
    }
}

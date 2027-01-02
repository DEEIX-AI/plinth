//! 可编辑的预览中行内格式的切换：为选中的文字添加或移除粗体、斜体、行内代码、删除线、高亮的标记。
//!
//! 仅作用于单行源码偏移，结合 `CommonMark` 行内事件与高亮/中日韩强调规则，支持词内自动选词、
//! 部分选区拆分与嵌套 `***` 粗斜体精确拆解。

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

/// 遍历可原样编辑的正文字节范围。引用定义和链接目标不会产生正文事件，
/// 简写引用的可见文字同时是查找键，也不能改写。
pub fn for_each_prose_range(source: &str, mut visit: impl FnMut(Range<usize>)) {
    use pulldown_cmark::LinkType;

    let mut skip_until = 0;
    let mut code_depth = 0usize;
    let mut labels = crate::references::Capture::preserve_labels();
    for (event, range) in crate::math_source::configured_events(
        source,
        crate::ParseOptions::default(),
        None,
        Some(&mut labels),
    ) {
        if range.start < skip_until {
            continue;
        }
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::MetadataBlock(_)) => {
                skip_until = range.end;
            }
            Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. })
                if !matches!(link_type, LinkType::Inline | LinkType::Reference) =>
            {
                skip_until = range.end;
            }
            Event::InlineHtml(raw) => {
                code_depth = super::html::code_depth(code_depth, &raw);
            }
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableCell | TagEnd::Item,
            ) => code_depth = 0,
            Event::Text(text)
                if code_depth == 0 && source.get(range.clone()) == Some(text.as_ref()) =>
            {
                visit(range);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;

/// 切换格式要做的修改：将一行中的 `range` 替换为 `text`，之后选中 `select`。
///
/// 位置均为该行中的字节偏移；`select` 按修改之后的文字计算。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toggle {
    /// 被替换的范围。
    pub range: Range<usize>,
    /// 替换成的文字。
    pub text: String,
    /// 修改之后的选区；起止相同时为光标。
    pub select: Range<usize>,
}

/// Return the source span and delimiter of a simple emphasis run cut at `at`.
/// Skip overlapping styles, links and inline code, which need their own edit rules.
pub fn emphasis_boundary(line: &str, at: usize) -> Option<(Range<usize>, &str)> {
    let mut found = None;
    for (event, range) in Parser::new_ext(line, super::options()).into_offset_iter() {
        if !(range.start < at && at < range.end) {
            continue;
        }
        let width = match event {
            Event::Start(Tag::Emphasis) => 1,
            Event::Start(Tag::Strong | Tag::Strikethrough) => 2,
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) | Event::Code(_) => return None,
            _ => continue,
        };
        let raw = &line[range.clone()];
        let Some(mark) = raw
            .get(..width)
            .filter(|mark| matches!(*mark, "*" | "**" | "~~"))
        else {
            continue;
        };
        if !raw.ends_with(mark) || at < range.start + width || at > range.end - width {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some((range, mark));
    }
    found
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn run_count(text: &str, byte: u8, back: bool) -> usize {
    let same = |b: &u8| *b == byte;
    if back {
        text.bytes().rev().take_while(same).count()
    } else {
        text.bytes().take_while(same).count()
    }
}

fn is_marked_count(mark_len: usize, count: usize) -> bool {
    if mark_len == 1 {
        count % 2 == 1
    } else {
        count >= mark_len
    }
}

fn target_flags(mark: &str) -> Option<u16> {
    Some(match mark {
        "*" => super::Style::EMPHASIS,
        "**" => super::Style::STRONG,
        "~~" => super::Style::STRIKE,
        "==" => super::Style::MARK,
        "`" => super::Style::CODE,
        "$" => super::Style::MATH,
        _ => return None,
    })
}

/// 若非空选区 `range` 严格落在单个 `mark` 行内样式之内，返回
/// `(外含标记范围, 内含正文范围, 是否为 ***...*** 粗斜体复合跨度)`。
pub fn find_enclosing_span(
    line: &str,
    range: Range<usize>,
    mark: &str,
) -> Option<(Range<usize>, Range<usize>, bool)> {
    if range.is_empty() || range.end > line.len() {
        return None;
    }
    let want_flags = target_flags(mark)?;
    let mut stack: Vec<(u16, Range<usize>)> = Vec::new();
    let mut spans: Vec<(u16, Range<usize>, Range<usize>, bool)> = Vec::new();
    let mut protect: Vec<Range<usize>> = Vec::new();
    let mut code_ranges: Vec<Range<usize>> = Vec::new();

    for (event, ev_range) in super::source_events(line, super::options()) {
        match event {
            Event::Start(Tag::Emphasis) => stack.push((super::Style::EMPHASIS, ev_range)),
            Event::Start(Tag::Strong) => stack.push((super::Style::STRONG, ev_range)),
            Event::Start(Tag::Strikethrough) => stack.push((super::Style::STRIKE, ev_range)),
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                protect.push(ev_range);
            }
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                if let Some((flags, outer)) = stack.pop() {
                    let raw = line.get(outer.clone()).unwrap_or_default();
                    let inner_of_triple =
                        matches!(flags, super::Style::EMPHASIS | super::Style::STRONG)
                            && outer.start > 0
                            && line.as_bytes().get(outer.start - 1) == Some(&b'*')
                            && line.as_bytes().get(outer.end) == Some(&b'*')
                            && raw.starts_with('*')
                            && raw.ends_with('*');
                    if inner_of_triple {
                        continue;
                    }
                    let triple = matches!(flags, super::Style::EMPHASIS | super::Style::STRONG)
                        && raw.starts_with("***")
                        && raw.ends_with("***")
                        && raw.len() > 6;
                    let width = match flags {
                        _ if triple => 3,
                        super::Style::EMPHASIS => 1,
                        super::Style::STRONG | super::Style::STRIKE => 2,
                        _ => 0,
                    };
                    let emitted_flags = if triple {
                        super::Style::STRONG | super::Style::EMPHASIS
                    } else {
                        flags
                    };
                    if width > 0 && outer.len() > 2 * width {
                        let inner = (outer.start + width)..(outer.end - width);
                        let valid_delim = if triple {
                            true
                        } else {
                            (flags != super::Style::EMPHASIS
                                || (raw.starts_with('*') && raw.ends_with('*')))
                                && (flags != super::Style::STRONG
                                    || (raw.starts_with("**") && raw.ends_with("**")))
                        };
                        if valid_delim {
                            spans.push((emitted_flags, outer.clone(), inner, triple));
                        }
                    }
                    if !triple {
                        protect.push(outer);
                    }
                }
            }
            Event::Code(_) => {
                code_ranges.push(ev_range.clone());
                let raw = &line[ev_range.clone()];
                let ticks = raw.bytes().take_while(|&b| b == b'`').count();
                if ticks > 0
                    && ev_range.len() > 2 * ticks
                    && raw[raw.len() - ticks..].bytes().all(|b| b == b'`')
                {
                    let inner = (ev_range.start + ticks)..(ev_range.end - ticks);
                    spans.push((super::Style::CODE, ev_range.clone(), inner, false));
                }
                protect.push(ev_range);
            }
            Event::InlineMath(_) => {
                let raw = &line[ev_range.clone()];
                if raw.len() > 2
                    && raw.starts_with('$')
                    && raw.ends_with('$')
                    && !raw.starts_with("$$")
                    && !raw.ends_with("$$")
                {
                    let inner = (ev_range.start + 1)..(ev_range.end - 1);
                    spans.push((super::Style::MATH, ev_range.clone(), inner, false));
                }
                code_ranges.push(ev_range.clone());
                protect.push(ev_range);
            }
            Event::DisplayMath(_) => {
                code_ranges.push(ev_range.clone());
                protect.push(ev_range);
            }
            _ => {}
        }
    }

    let inside =
        |at: usize| code_ranges.iter().any(|r| r.contains(&at)) || super::mark::escaped(line, at);
    for [open, close] in super::mark::pairs(line, inside) {
        spans.push((
            super::Style::MARK,
            open.start..close.end,
            open.end..close.start,
            false,
        ));
    }
    for span in super::emphasis::pairs(line, inside) {
        let triple = span.flags == (super::Style::STRONG | super::Style::EMPHASIS);
        spans.push((
            span.flags,
            span.open.start..span.close.end,
            span.open.end..span.close.start,
            triple,
        ));
    }

    // 选择最内层匹配且不会切裂内部受保护行内结构（链接、代码、公式或其他嵌套定界符）的跨度。
    spans
        .into_iter()
        .filter(|(flags, outer, inner, triple)| {
            let matches_mark = (*flags & want_flags) != 0
                && (*triple
                    || line
                        .get(outer.clone())
                        .is_some_and(|s| s.starts_with(mark) && s.ends_with(mark)));
            if !matches_mark || !(inner.start <= range.start && range.end <= inner.end) {
                return false;
            }
            let straddles = |r: &Range<usize>| {
                outer.start < r.start
                    && r.end < outer.end
                    && ((r.start < range.start && range.start < r.end)
                        || (r.start < range.end && range.end < r.end))
            };
            !protect.iter().any(straddles)
        })
        .min_by_key(|(_, outer, _, _)| outer.len())
        .map(|(_, outer, inner, triple)| (outer, inner, triple))
}

fn has_wrapped_inner(line: &str, selection: Range<usize>, mark: &str) -> bool {
    let n = mark.len();
    let inner = &line[selection.clone()];
    if inner.len() < 2 * n {
        return false;
    }
    let ch = mark.as_bytes()[0];
    if !is_marked_count(n, run_count(inner, ch, false))
        || !is_marked_count(n, run_count(inner, ch, true))
    {
        return false;
    }
    let core = (selection.start + n)..(selection.end - n);
    if core.is_empty() {
        return true;
    }
    if find_enclosing_span(line, core.clone(), mark)
        .is_some_and(|(outer, _, _)| outer.start <= selection.start && selection.end <= outer.end)
    {
        return true;
    }
    // 对纯手写空白或极短片段，检查内部是否未出现成对闭合再重开。
    !line[core].contains(mark)
}

/// 从待加粗/改写的 `core` 内部剥离已有的同类型成对 `mark` 标记（跳过行内代码与公式），
/// 使跨样式拼合时保持单一成对定界符（如 `a **b** c` -> `**a b c**`）。
fn strip_redundant_inner_marks(core: &str, mark: &str) -> String {
    let Some(want) = target_flags(mark) else {
        return core.to_owned();
    };
    let mut stack: Vec<(u16, Range<usize>)> = Vec::new();
    let mut remove: Vec<Range<usize>> = Vec::new();
    let mut code_ranges: Vec<Range<usize>> = Vec::new();

    for (event, range) in super::source_events(core, super::options()) {
        match event {
            Event::Start(Tag::Emphasis) => stack.push((super::Style::EMPHASIS, range)),
            Event::Start(Tag::Strong) => stack.push((super::Style::STRONG, range)),
            Event::Start(Tag::Strikethrough) => stack.push((super::Style::STRIKE, range)),
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                if let Some((flags, outer)) = stack.pop()
                    && flags == want
                {
                    let raw = &core[outer.clone()];
                    let n = mark.len();
                    if raw.len() >= 2 * n
                        && raw.starts_with(mark)
                        && raw.ends_with(mark)
                        && run_count(raw, mark.as_bytes()[0], false) == n
                        && run_count(raw, mark.as_bytes()[0], true) == n
                    {
                        remove.push(outer.start..outer.start + n);
                        remove.push(outer.end - n..outer.end);
                    }
                }
            }
            Event::Code(_) => {
                code_ranges.push(range.clone());
                if want == super::Style::CODE {
                    let raw = &core[range.clone()];
                    if raw.len() >= 2 && raw.starts_with('`') && raw.ends_with('`') {
                        let ticks = raw.bytes().take_while(|&b| b == b'`').count();
                        if ticks == 1 {
                            remove.push(range.start..range.start + 1);
                            remove.push(range.end - 1..range.end);
                        }
                    }
                }
            }
            Event::InlineMath(_) => {
                if want == super::Style::MATH {
                    let raw = &core[range.clone()];
                    if raw.len() > 2
                        && raw.starts_with('$')
                        && raw.ends_with('$')
                        && !raw.starts_with("$$")
                        && !raw.ends_with("$$")
                    {
                        remove.push(range.start..range.start + 1);
                        remove.push(range.end - 1..range.end);
                    }
                }
                code_ranges.push(range);
            }
            Event::DisplayMath(_) => code_ranges.push(range),
            _ => {}
        }
    }

    let inside =
        |at: usize| code_ranges.iter().any(|r| r.contains(&at)) || super::mark::escaped(core, at);
    if want == super::Style::MARK {
        for [open, close] in super::mark::pairs(core, inside) {
            remove.push(open);
            remove.push(close);
        }
    } else {
        for span in super::emphasis::pairs(core, inside) {
            if span.flags == want {
                remove.push(span.open);
                remove.push(span.close);
            }
        }
    }

    if remove.is_empty() {
        return core.to_owned();
    }
    remove.sort_unstable_by_key(|r| r.start);
    let mut out = String::with_capacity(core.len());
    let mut cursor = 0usize;
    for r in remove {
        if r.start < cursor {
            continue;
        }
        out.push_str(&core[cursor..r.start]);
        cursor = r.end;
    }
    out.push_str(&core[cursor..]);
    out
}

fn normalize_partial_mark(line: &str, selection: Range<usize>, mark: &str) -> Range<usize> {
    if selection.is_empty() || mark.is_empty() || selection.end > line.len() {
        return selection;
    }
    let (c, n) = (mark.as_bytes()[0], mark.len());
    let (mut start, mut end) = (selection.start, selection.end);
    let inner = &line[start..end];
    if inner.len() <= n {
        return selection;
    }
    let before = is_marked_count(n, run_count(&line[..start], c, true));
    let after = is_marked_count(n, run_count(&line[end..], c, false));
    if before && !after && is_marked_count(n, run_count(inner, c, true)) {
        let trimmed = start..(end - n);
        if find_enclosing_span(line, trimmed, mark)
            .is_some_and(|(outer, _, _)| outer.start <= start - n && outer.end >= end)
        {
            end -= n;
        }
    } else if after && !before && is_marked_count(n, run_count(inner, c, false)) {
        let trimmed = (start + n)..end;
        if find_enclosing_span(line, trimmed, mark)
            .is_some_and(|(outer, _, _)| outer.start <= start && outer.end >= end + n)
        {
            start += n;
        }
    }
    start..end
}

/// `line` 中的选区 `selection` 是否已有标记 `mark`。
pub fn active(line: &str, selection: Range<usize>, mark: &str) -> bool {
    let selection = normalize_partial_mark(line, selection, mark);
    if selection.is_empty() || mark.is_empty() || selection.end > line.len() {
        return false;
    }
    let (c, n) = (mark.as_bytes()[0], mark.len());
    let before = is_marked_count(n, run_count(&line[..selection.start], c, true));
    let after = is_marked_count(n, run_count(&line[selection.end..], c, false));
    if before && after {
        return true;
    }
    if has_wrapped_inner(line, selection.clone(), mark) {
        return true;
    }
    find_enclosing_span(line, selection, mark).is_some()
}

/// 按明确开关状态 `enable` 为 `line` 的选区 `selection` 设置标记 `mark`；
/// 若当前状态已与 `enable` 一致则返回无变更的保持选区。
pub fn set_mark(line: &str, selection: Range<usize>, mark: &str, enable: bool) -> Toggle {
    let currently = active(line, selection.clone(), mark);
    if currently == enable {
        return Toggle {
            range: selection.clone(),
            text: line[selection.clone()].to_owned(),
            select: selection,
        };
    }
    toggle_non_empty(line, selection, mark)
}

fn toggle_non_empty(line: &str, selection: Range<usize>, mark: &str) -> Toggle {
    let selection = normalize_partial_mark(line, selection, mark);
    let (c, n) = (mark.as_bytes()[0], mark.len());
    let (start, end) = (selection.start, selection.end);
    let before = is_marked_count(n, run_count(&line[..start], c, true));
    let after = is_marked_count(n, run_count(&line[end..], c, false));
    let inner = &line[start..end];

    if before && after {
        return Toggle {
            range: start - n..end + n,
            text: inner.to_owned(),
            select: start - n..end - n,
        };
    }
    if has_wrapped_inner(line, start..end, mark) {
        let text = &inner[n..inner.len() - n];
        return Toggle {
            range: start..end,
            text: text.to_owned(),
            select: start..start + text.len(),
        };
    }

    let lead = inner.len() - inner.trim_start().len();
    let core = inner.trim();
    if core.is_empty() {
        return Toggle {
            range: start..end,
            text: format!("{mark}{inner}{mark}"),
            select: start + n..end + n,
        };
    }
    let tail = &inner[lead + core.len()..];

    if let Some((outer, span_inner, triple)) = find_enclosing_span(line, start..end, mark) {
        let mid_lead = &inner[..lead];
        let raw_left = format!("{}{mid_lead}", &line[span_inner.start..start]);
        let raw_right = format!("{tail}{}", &line[end..span_inner.end]);
        let left_trimmed = raw_left.trim_end();
        let left_gap = &raw_left[left_trimmed.len()..];
        let right_gap_len = raw_right.len() - raw_right.trim_start().len();
        let right_gap = &raw_right[..right_gap_len];
        let right_trimmed = &raw_right[right_gap_len..];

        let outer_keep = if triple { "***" } else { mark };
        let (toggled_core, inner_mark_len) = if triple {
            let sub = if mark == "*" { "**" } else { "*" };
            (format!("{sub}{core}{sub}"), sub.len())
        } else {
            (core.to_owned(), 0)
        };

        let mut out = String::with_capacity(line[outer.clone()].len() + 8);
        if !left_trimmed.is_empty() {
            out.push_str(outer_keep);
            out.push_str(left_trimmed);
            out.push_str(outer_keep);
        }
        out.push_str(left_gap);
        let sel_start = outer.start + out.len() + inner_mark_len;
        out.push_str(&toggled_core);
        let sel_end = outer.start + out.len() - inner_mark_len;
        out.push_str(right_gap);
        if !right_trimmed.is_empty() {
            out.push_str(outer_keep);
            out.push_str(right_trimmed);
            out.push_str(outer_keep);
        }

        return Toggle {
            range: outer,
            text: out,
            select: sel_start..sel_end,
        };
    }

    let cleaned = strip_redundant_inner_marks(core, mark);
    let clean_len = cleaned.len();
    Toggle {
        range: start..end,
        text: format!("{}{mark}{cleaned}{mark}{tail}", &inner[..lead]),
        select: start + lead + n..start + lead + n + clean_len,
    }
}

/// 返回在 `line`（不含换行符）中对选区 `selection` 切换标记 `mark` 要做的修改。
///
/// `mark` 是 `**`、`*`、`` ` ``、`~~`、`==` 或 `$`。
/// - 有选区时：两侧/内部已有该标记则移除；处于同一跨度内部部分选区则精细拆分成保留两端与剥离选区；
///   否则贴紧文字包裹并剥离内部多余同级标记。
/// - 没有选区时：光标在一对空标记中间则移除这对标记；紧贴右定界符前则跳到其后；
///   严格落在连续 ASCII 英文词内部则自动扩选整词切换并将光标保持在原相对位置；
///   其余情形插入一对空标记并将光标留在中间。
///
/// # Panics
///
/// `mark` 为空，或 `selection` 不在 `line` 的字符边界上时 panic。
pub fn toggle(line: &str, selection: Range<usize>, mark: &str) -> Toggle {
    let (c, n) = (mark.as_bytes()[0], mark.len());
    let (start, end) = (selection.start, selection.end);
    let before = is_marked_count(n, run_count(&line[..start], c, true));
    let after = is_marked_count(n, run_count(&line[end..], c, false));
    if start == end {
        if before && after {
            return Toggle {
                range: start - n..end + n,
                text: String::new(),
                select: start - n..start - n,
            };
        }
        if after {
            return Toggle {
                range: start..start,
                text: String::new(),
                select: start + n..start + n,
            };
        }
        let bytes = line.as_bytes();
        if start > 0
            && start < bytes.len()
            && is_word_byte(bytes[start - 1])
            && is_word_byte(bytes[start])
        {
            let mut w_start = start;
            while w_start > 0 && is_word_byte(bytes[w_start - 1]) {
                w_start -= 1;
            }
            let mut w_end = start;
            while w_end < bytes.len() && is_word_byte(bytes[w_end]) {
                w_end += 1;
            }
            let rel = start - w_start;
            let toggled = toggle_non_empty(line, w_start..w_end, mark);
            let caret = (toggled.select.start + rel).min(toggled.select.end);
            return Toggle {
                range: toggled.range,
                text: toggled.text,
                select: caret..caret,
            };
        }
        return Toggle {
            range: start..start,
            text: mark.repeat(2),
            select: start + n..start + n,
        };
    }
    toggle_non_empty(line, selection, mark)
}

fn find_enclosing_pair(
    line: &str,
    range: Range<usize>,
    open: &str,
    close: &str,
) -> Option<(Range<usize>, Range<usize>)> {
    if range.is_empty() || range.end > line.len() {
        return None;
    }
    let mut stack: Vec<Range<usize>> = Vec::new();
    let mut spans: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut protect: Vec<Range<usize>> = Vec::new();

    for (event, ev_range) in super::source_events(line, super::options()) {
        match event {
            Event::Start(Tag::Link { .. } | Tag::Image { .. })
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_) => {
                protect.push(ev_range);
            }
            Event::InlineHtml(tag) => {
                let t = tag.trim();
                if t.eq_ignore_ascii_case(open) {
                    stack.push(ev_range);
                } else if t.eq_ignore_ascii_case(close)
                    && let Some(open_range) = stack.pop()
                    && open_range.end <= ev_range.start
                {
                    let outer = open_range.start..ev_range.end;
                    let inner = open_range.end..ev_range.start;
                    spans.push((outer, inner));
                }
            }
            _ => {}
        }
    }

    spans
        .into_iter()
        .filter(|(outer, inner)| {
            inner.start <= range.start
                && range.end <= inner.end
                && !protect.iter().any(|r| {
                    outer.start < r.start
                        && r.end < outer.end
                        && ((r.start < range.start && range.start < r.end)
                            || (r.start < range.end && range.end < r.end))
                })
        })
        .min_by_key(|(outer, _)| outer.len())
}

fn strip_inner_pair_tags(core: &str, open: &str, close: &str) -> String {
    let mut remove: Vec<Range<usize>> = Vec::new();
    for (event, range) in super::source_events(core, super::options()) {
        if let Event::InlineHtml(tag) = event {
            let t = tag.trim();
            if t.eq_ignore_ascii_case(open) || t.eq_ignore_ascii_case(close) {
                remove.push(range);
            }
        }
    }
    if remove.is_empty() {
        return core.to_owned();
    }
    remove.sort_unstable_by_key(|r| r.start);
    let mut out = String::with_capacity(core.len());
    let mut cursor = 0usize;
    for r in remove {
        if r.start < cursor {
            continue;
        }
        out.push_str(&core[cursor..r.start]);
        cursor = r.end;
    }
    out.push_str(&core[cursor..]);
    out
}

fn has_wrapped_pair_inner(line: &str, selection: Range<usize>, open: &str, close: &str) -> bool {
    let inner = &line[selection];
    if inner.len() < open.len() + close.len() {
        return false;
    }
    if !inner.starts_with(open) || !inner.ends_with(close) {
        return false;
    }
    let core = &inner[open.len()..inner.len() - close.len()];
    !core.contains(open) && !core.contains(close)
}

/// `line` 中的选区 `selection` 是否已由成对标记 `open` / `close` 包裹（如 `<u>...</u>`）。
pub fn active_pair(line: &str, selection: Range<usize>, open: &str, close: &str) -> bool {
    if selection.is_empty() || open.is_empty() || close.is_empty() || selection.end > line.len() {
        return false;
    }
    if line[..selection.start].ends_with(open) && line[selection.end..].starts_with(close) {
        return true;
    }
    if has_wrapped_pair_inner(line, selection.clone(), open, close) {
        return true;
    }
    find_enclosing_pair(line, selection, open, close).is_some()
}

/// 按明确开关状态 `enable` 为 `line` 的选区 `selection` 设置成对标签 `open` / `close`。
pub fn set_pair(
    line: &str,
    selection: Range<usize>,
    open: &str,
    close: &str,
    enable: bool,
) -> Toggle {
    let currently = active_pair(line, selection.clone(), open, close);
    if currently == enable {
        return Toggle {
            range: selection.clone(),
            text: line[selection.clone()].to_owned(),
            select: selection,
        };
    }
    toggle_pair_non_empty(line, selection, open, close)
}

fn toggle_pair_non_empty(line: &str, selection: Range<usize>, open: &str, close: &str) -> Toggle {
    let (start, end) = (selection.start, selection.end);
    let inner = &line[start..end];

    if line[..start].ends_with(open) && line[end..].starts_with(close) {
        return Toggle {
            range: (start - open.len())..(end + close.len()),
            text: inner.to_owned(),
            select: (start - open.len())..(end - open.len()),
        };
    }
    if has_wrapped_pair_inner(line, start..end, open, close) {
        let text = &inner[open.len()..inner.len() - close.len()];
        return Toggle {
            range: start..end,
            text: text.to_owned(),
            select: start..start + text.len(),
        };
    }

    let lead = inner.len() - inner.trim_start().len();
    let core = inner.trim();
    if core.is_empty() {
        return Toggle {
            range: start..end,
            text: format!("{open}{inner}{close}"),
            select: (start + open.len())..(end + open.len()),
        };
    }
    let tail = &inner[lead + core.len()..];

    if let Some((outer, span_inner)) = find_enclosing_pair(line, start..end, open, close) {
        let mid_lead = &inner[..lead];
        let raw_left = format!("{}{mid_lead}", &line[span_inner.start..start]);
        let raw_right = format!("{tail}{}", &line[end..span_inner.end]);
        let left_trimmed = raw_left.trim_end();
        let left_gap = &raw_left[left_trimmed.len()..];
        let right_gap_len = raw_right.len() - raw_right.trim_start().len();
        let right_gap = &raw_right[..right_gap_len];
        let right_trimmed = &raw_right[right_gap_len..];

        let mut out = String::with_capacity(line[outer.clone()].len() + open.len() + close.len());
        if !left_trimmed.is_empty() {
            out.push_str(open);
            out.push_str(left_trimmed);
            out.push_str(close);
        }
        out.push_str(left_gap);
        let sel_start = outer.start + out.len();
        out.push_str(core);
        let sel_end = outer.start + out.len();
        out.push_str(right_gap);
        if !right_trimmed.is_empty() {
            out.push_str(open);
            out.push_str(right_trimmed);
            out.push_str(close);
        }
        return Toggle {
            range: outer,
            text: out,
            select: sel_start..sel_end,
        };
    }

    let cleaned = strip_inner_pair_tags(core, open, close);
    let clean_len = cleaned.len();
    Toggle {
        range: start..end,
        text: format!("{}{open}{cleaned}{close}{tail}", &inner[..lead]),
        select: (start + lead + open.len())..(start + lead + open.len() + clean_len),
    }
}

/// 对 `line` 的选区 `selection` 切换非对称成对行内标签 `open` / `close`（例如 `<u>` 与 `</u>`）。
pub fn toggle_pair(line: &str, selection: Range<usize>, open: &str, close: &str) -> Toggle {
    let (start, end) = (selection.start, selection.end);
    if start == end {
        if line[..start].ends_with(open) && line[end..].starts_with(close) {
            return Toggle {
                range: (start - open.len())..(end + close.len()),
                text: String::new(),
                select: (start - open.len())..(start - open.len()),
            };
        }
        if line[end..].starts_with(close) {
            return Toggle {
                range: start..start,
                text: String::new(),
                select: (start + close.len())..(start + close.len()),
            };
        }
        let bytes = line.as_bytes();
        if start > 0
            && start < bytes.len()
            && is_word_byte(bytes[start - 1])
            && is_word_byte(bytes[start])
        {
            let mut w_start = start;
            while w_start > 0 && is_word_byte(bytes[w_start - 1]) {
                w_start -= 1;
            }
            let mut w_end = start;
            while w_end < bytes.len() && is_word_byte(bytes[w_end]) {
                w_end += 1;
            }
            let rel = start - w_start;
            let toggled = toggle_pair_non_empty(line, w_start..w_end, open, close);
            let caret = (toggled.select.start + rel).min(toggled.select.end);
            return Toggle {
                range: toggled.range,
                text: toggled.text,
                select: caret..caret,
            };
        }
        return Toggle {
            range: start..start,
            text: format!("{open}{close}"),
            select: (start + open.len())..(start + open.len()),
        };
    }
    toggle_pair_non_empty(line, selection, open, close)
}

/// 剥离行内 Markdown 样式定界符（`**`、`*`、`__`、`_`、`~~`、`==`、`` ` ``、`<u>...</u>`、`<ins>...</ins>`、`<mark>...</mark>`），保留正文内容。
pub fn clear_inline(line: &str) -> String {
    clear_selected_inline(line, 0..line.len()).1
}

/// Clear complete inline styles in a byte selection, including a pair whose
/// entire visible content is selected. Return the source range to replace.
pub fn clear_selected_inline(line: &str, selection: Range<usize>) -> (Range<usize>, String) {
    let Some(selected) = line.get(selection.clone()) else {
        return (0..0, String::new());
    };
    if selected.is_empty() {
        return (selection, String::new());
    }
    let mut replace = selection.clone();
    let mut remove = Vec::new();
    for_each_inline_pair(line, |open, close| {
        if open.end == selection.start && close.start == selection.end {
            replace = open.start..close.end;
        } else if open.start < selection.start || close.end > selection.end {
            return;
        }
        remove.extend([open, close]);
    });
    if remove.is_empty() {
        return (selection, selected.to_owned());
    }
    remove.sort_unstable_by(|a, b| a.start.cmp(&b.start).then(a.end.cmp(&b.end)));
    let mut out = String::with_capacity(replace.len());
    let mut cursor = replace.start;
    for r in remove {
        if r.start < cursor {
            continue;
        }
        out.push_str(&line[cursor..r.start]);
        cursor = r.end;
    }
    out.push_str(&line[cursor..replace.end]);
    (replace, out)
}

fn for_each_inline_pair(line: &str, mut pair: impl FnMut(Range<usize>, Range<usize>)) {
    let mut tags = Vec::new();
    let mut stack: Vec<(u16, Range<usize>)> = Vec::new();
    let mut protected: Vec<Range<usize>> = Vec::new();

    for (event, range) in super::source_events(line, super::options()) {
        match event {
            Event::Start(Tag::Emphasis) => stack.push((super::Style::EMPHASIS, range)),
            Event::Start(Tag::Strong) => stack.push((super::Style::STRONG, range)),
            Event::Start(Tag::Strikethrough) => stack.push((super::Style::STRIKE, range)),
            Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {
                if let Some((flags, outer)) = stack.pop() {
                    let raw = line.get(outer.clone()).unwrap_or_default();
                    let inner_of_triple =
                        matches!(flags, super::Style::EMPHASIS | super::Style::STRONG)
                            && outer.start > 0
                            && line.as_bytes().get(outer.start - 1) == Some(&b'*')
                            && line.as_bytes().get(outer.end) == Some(&b'*')
                            && raw.starts_with('*')
                            && raw.ends_with('*');
                    if inner_of_triple {
                        continue;
                    }
                    let width = if raw.len() > 6
                        && ((raw.starts_with("***") && raw.ends_with("***"))
                            || (raw.starts_with("___") && raw.ends_with("___")))
                    {
                        3
                    } else if flags == super::Style::EMPHASIS {
                        1
                    } else {
                        2
                    };
                    if outer.len() >= 2 * width {
                        pair(
                            outer.start..outer.start + width,
                            outer.end - width..outer.end,
                        );
                    }
                }
            }
            Event::Code(_) => {
                protected.push(range.clone());
                let raw = &line[range.clone()];
                let ticks = raw.bytes().take_while(|&b| b == b'`').count();
                if ticks > 0
                    && range.len() >= 2 * ticks
                    && raw[raw.len() - ticks..].bytes().all(|b| b == b'`')
                {
                    pair(
                        range.start..range.start + ticks,
                        range.end - ticks..range.end,
                    );
                }
            }
            Event::InlineMath(_) | Event::DisplayMath(_) => protected.push(range),
            Event::InlineHtml(tag) => {
                let name = tag.trim().to_ascii_lowercase();
                if matches!(name.as_str(), "<u>" | "<ins>" | "<mark>") {
                    tags.push((name, range));
                } else if let Some(end) = name.strip_prefix("</")
                    && tags.last().is_some_and(|(open, _)| &open[1..] == end)
                    && let Some((_, start)) = tags.pop()
                {
                    pair(start, range);
                }
            }
            _ => {}
        }
    }

    // Literal URL characters are not formatting even when the target looks highlighted.
    if line.contains('[') && line.contains(['=', '*', '_']) {
        use crate::note_links::{RewriteScope, rewrite_targets};
        protected.extend(
            rewrite_targets(line, RewriteScope::Document)
                .into_iter()
                .map(|d| d.source),
        );
    }
    let inside =
        |at: usize| protected.iter().any(|r| r.contains(&at)) || super::mark::escaped(line, at);
    for [open, close] in super::mark::pairs(line, inside) {
        pair(open, close);
    }
    for span in super::emphasis::pairs(line, inside) {
        pair(span.open, span.close);
    }
}

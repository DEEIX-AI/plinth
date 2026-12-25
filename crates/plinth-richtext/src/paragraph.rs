//! 段落的写作命令：设为几级标题或正文，加上或去掉引用、有序和无序列表的标记，以及插入代码块、
//! 公式块、表格、链接和图片的原文。
//!
//! 只读选中的各行，不依赖解析结果，源代码和可编辑的预览共用。

use plinth_markdown::line_prefix::parse;

#[cfg(test)]
mod tests;

/// 一行改成的样子：新的文字，以及改前、改后内容（标记之后的文字）的起点（字节偏移）。
///
/// 光标在内容里时随内容移动，在标记里时移到内容的起点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// 改后的文字。
    pub text: String,
    /// 改前内容的起点。
    pub old_start: usize,
    /// 改后内容的起点。
    pub new_start: usize,
}

/// 段落的类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 第几级标题，0 为正文。
    Heading(u8),
    /// 提升一级标题（H2–H6 升为上一级，H1 转为正文，正文不变）。
    PromoteHeading,
    /// 降低一级标题（正文变为 H1，H1–H5 降为下一级，H6 保持 H6）。
    DemoteHeading,
    /// 引用。
    Quote,
    /// 有序列表。
    Ordered,
    /// 无序列表。
    Bullet,
    /// 任务列表。
    Task,
}

/// 把各行 `lines`（不含换行符）改成 `kind`；各行已经都是这一种时改回正文（标题、列表）或去掉
/// 一层（引用）。单空行会写入对应前缀，多行选区中的空行保持不变。
pub fn change(lines: &[&str], kind: Kind) -> Vec<Line> {
    change_with_bullet(lines, kind, '-')
}

/// [`change`] 的扩展版本，在生成新的无序列表或任务项时使用指定的列表记号（`'-'`、`'*'` 或 `'+'`）。
pub fn change_with_bullet(lines: &[&str], kind: Kind, bullet: char) -> Vec<Line> {
    if lines.len() == 1 && lines[0].trim().is_empty() {
        let line = lines[0];
        let cols = plinth_markdown::list_syntax::indent_columns(line);
        let lead = if cols >= 4 { "" } else { line };
        let text = match kind {
            Kind::Heading(0) | Kind::PromoteHeading => line.to_owned(),
            Kind::Heading(level) => format!("{lead}{} ", "#".repeat(usize::from(level))),
            Kind::DemoteHeading => format!("{lead}# "),
            Kind::Quote => "> ".to_owned(),
            Kind::Bullet => format!("{lead}{bullet} "),
            Kind::Ordered => format!("{lead}1. "),
            Kind::Task => format!("{lead}{bullet} [ ] "),
        };
        let new_start = text.len();
        return vec![Line {
            text,
            old_start: line.len(),
            new_start,
        }];
    }

    let is_blank_like = |line: &str| -> (bool, usize) {
        if line.trim().is_empty() {
            return (true, 0);
        }
        if lines.len() > 1 {
            let (q_str, q_depth) = plinth_markdown::list_syntax::parse_quote_prefix(line);
            if q_depth > 0 && line[q_str.len()..].trim().is_empty() {
                return (true, q_depth);
            }
        }
        (false, 0)
    };

    let parse_fence_opener = |trimmed: &str| -> Option<(char, usize)> {
        let ch = trimmed.chars().next().filter(|&c| matches!(c, '`' | '~'))?;
        let len = trimmed.bytes().take_while(|&b| b == ch as u8).count();
        if len < 3 || (ch == '`' && trimmed[len..].contains('`')) {
            return None;
        }
        Some((ch, len))
    };

    let is_list_kind = matches!(kind, Kind::Ordered | Kind::Bullet | Kind::Task);
    let mut cont_owner: Vec<Option<(usize, usize)>> = vec![None; lines.len()];
    if is_list_kind {
        let mut active_stack: Vec<(usize, usize)> = Vec::new();
        let mut fence: Option<(char, usize, usize, usize)> = None;
        for (idx, &line) in lines.iter().enumerate() {
            let (blank, blank_q) = is_blank_like(line);
            if blank {
                if blank_q > 0 {
                    active_stack.retain(|&(eq, _)| eq <= blank_q);
                    if let Some(&(_, _, fq, _)) = fence.as_ref()
                        && fq > blank_q
                    {
                        fence = None;
                    }
                }
                continue;
            }
            if let Some((fch, flen, fq, fcol)) = fence {
                if let Some(after_fq) = plinth_markdown::list_syntax::strip_n_quotes(line, fq) {
                    let q_head = &line[..line.len() - after_fq.len()];
                    let q_cols = plinth_markdown::list_syntax::indent_columns(q_head);
                    let trimmed = after_fq.trim_start_matches([' ', '\t']);
                    let cols = plinth_markdown::list_syntax::advance_columns(
                        q_cols,
                        &after_fq[..after_fq.len() - trimmed.len()],
                    )
                    .saturating_sub(q_cols);
                    if cols >= fcol {
                        cont_owner[idx] = Some((fq, fcol));
                        if cols.saturating_sub(fcol) <= 3
                            && trimmed.starts_with(fch)
                            && trimmed.bytes().take_while(|&b| b == fch as u8).count() >= flen
                            && trimmed.trim_start_matches(fch).trim().is_empty()
                        {
                            fence = None;
                        }
                        continue;
                    }
                }
                fence = None;
            }

            while let Some(&(top_q, top_col)) = active_stack.last() {
                let Some(after_top) = plinth_markdown::list_syntax::strip_n_quotes(line, top_q)
                else {
                    active_stack.pop();
                    continue;
                };
                let q_head = &line[..line.len() - after_top.len()];
                let q_cols = plinth_markdown::list_syntax::indent_columns(q_head);
                let trimmed = after_top.trim_start_matches([' ', '\t']);
                let cols = plinth_markdown::list_syntax::advance_columns(
                    q_cols,
                    &after_top[..after_top.len() - trimmed.len()],
                )
                .saturating_sub(q_cols);
                if cols < top_col {
                    active_stack.pop();
                } else {
                    break;
                }
            }

            if let Some(&(top_q, top_col)) = active_stack.last()
                && let Some(after_top) = plinth_markdown::list_syntax::strip_n_quotes(line, top_q)
            {
                let q_head = &line[..line.len() - after_top.len()];
                let q_cols = plinth_markdown::list_syntax::indent_columns(q_head);
                let trimmed = after_top.trim_start_matches([' ', '\t']);
                let cols = plinth_markdown::list_syntax::advance_columns(
                    q_cols,
                    &after_top[..after_top.len() - trimmed.len()],
                )
                .saturating_sub(q_cols);
                if trimmed.starts_with('>') {
                    cont_owner[idx] = Some((top_q, top_col));
                    continue;
                }
                if cols.saturating_sub(top_col) <= 3
                    && let Some((fch, flen)) = parse_fence_opener(trimmed)
                {
                    fence = Some((fch, flen, top_q, top_col));
                    cont_owner[idx] = Some((top_q, top_col));
                    continue;
                }
            }

            if let Some(pl) = plinth_markdown::list_syntax::parse_list_line(line) {
                let c_col = pl.content_col();
                active_stack.push((pl.quote_depth, c_col));
                if pl.task.is_none() {
                    let rest_trimmed = pl.rest.trim_start_matches([' ', '\t']);
                    let rest_cols = plinth_markdown::list_syntax::indent_columns(
                        &pl.rest[..pl.rest.len() - rest_trimmed.len()],
                    );
                    if rest_cols <= 3
                        && let Some((fch, flen)) = parse_fence_opener(rest_trimmed)
                    {
                        fence = Some((fch, flen, pl.quote_depth, c_col));
                    }
                }
                continue;
            }

            if let Some(&(top_q, top_col)) = active_stack.last() {
                cont_owner[idx] = Some((top_q, top_col));
            }
        }
    }

    let filled = || lines.iter().filter(|l| !is_blank_like(l).0);
    let has_filled = filled().next().is_some();
    let list_items = || {
        lines
            .iter()
            .enumerate()
            .filter(|(i, l)| !is_blank_like(l).0 && cont_owner[*i].is_none())
            .map(|(_, l)| *l)
    };
    let has_list_items = list_items().next().is_some();
    let all = match kind {
        Kind::Heading(0) | Kind::PromoteHeading | Kind::DemoteHeading => false,
        Kind::Heading(level) => {
            has_filled
                && filled()
                    .all(|l| heading(parse(l).rest.trim_start_matches([' ', '\t'])).0 == level)
        }
        Kind::Quote => has_filled && filled().all(|l| !parse(l).quote.is_empty()),
        Kind::Task => {
            has_list_items && list_items().all(|l| parse(l).marker.is_some_and(|m| m.task))
        }
        Kind::Ordered => {
            has_list_items
                && list_items().all(|l| parse(l).marker.is_some_and(|m| m.ordered() && !m.task))
        }
        Kind::Bullet => {
            has_list_items
                && list_items().all(|l| parse(l).marker.is_some_and(|m| !m.ordered() && !m.task))
        }
    };

    struct ListLevel {
        quote_depth: usize,
        old_indent_cols: usize,
        old_content_col: usize,
        new_indent_cols: usize,
        new_content_col: usize,
        count: usize,
        had_marker: bool,
    }

    let mut levels: Vec<ListLevel> = Vec::new();
    lines
        .iter()
        .enumerate()
        .map(|(idx, &line)| {
            let (blank, blank_q) = is_blank_like(line);
            if blank {
                if blank_q > 0 {
                    levels.retain(|lvl| lvl.quote_depth <= blank_q);
                }
                let at = line.len();
                return Line {
                    text: line.to_owned(),
                    old_start: at,
                    new_start: at,
                };
            }
            let prefix = parse(line);
            // 不是列表项时缩进留在内容前面，改动写在缩进之后。
            let body = prefix.rest.trim_start_matches([' ', '\t']);
            let lead = &line[..line.len() - body.len()];
            let (head, rest) = if is_list_kind {
                if let Some((owner_q, owner_col)) = cont_owner[idx] {
                    if let Some(pos) = levels.iter().rposition(|lvl| {
                        lvl.quote_depth == owner_q && lvl.old_content_col == owner_col
                    }) {
                        levels.truncate(pos + 1);
                    }
                    let (q_head, after_q) =
                        plinth_markdown::list_syntax::strip_n_quotes(line, owner_q)
                            .map_or((prefix.quote, &line[prefix.quote.len()..]), |after| {
                                (&line[..line.len() - after.len()], after)
                            });
                    let q_cols = plinth_markdown::list_syntax::indent_columns(q_head);
                    let tail = after_q.trim_start_matches([' ', '\t']);
                    let raw_indent = &after_q[..after_q.len() - tail.len()];
                    let raw_indent_cols =
                        plinth_markdown::list_syntax::advance_columns(q_cols, raw_indent)
                            .saturating_sub(q_cols);
                    let delta = levels.last().map_or(0, |lvl| {
                        lvl.new_content_col as isize - lvl.old_content_col as isize
                    });
                    let new_cols = (raw_indent_cols as isize + delta).max(0) as usize;
                    let indent_str = if new_cols == raw_indent_cols {
                        raw_indent.to_owned()
                    } else {
                        " ".repeat(new_cols)
                    };
                    (format!("{q_head}{indent_str}"), tail)
                } else {
                    let parsed_list = plinth_markdown::list_syntax::parse_list_line(line);
                    let q_depth = prefix.quote.bytes().filter(|&b| b == b'>').count();
                    let q_cols = plinth_markdown::list_syntax::indent_columns(prefix.quote);
                    let after_quote = &line[prefix.quote.len()..];
                    let raw_indent = if prefix.marker.is_some() {
                        prefix.indent
                    } else {
                        &after_quote[..after_quote.len() - body.len()]
                    };
                    let raw_indent_cols =
                        plinth_markdown::list_syntax::advance_columns(q_cols, raw_indent)
                            .saturating_sub(q_cols);
                    while let Some(top) = levels.last() {
                        if top.quote_depth != q_depth || raw_indent_cols < top.old_indent_cols {
                            levels.pop();
                        } else {
                            break;
                        }
                    }
                    let old_content_col =
                        parsed_list.map_or(raw_indent_cols, |pl| pl.content_col());
                    let parent_match = levels.last().filter(|top| {
                        top.had_marker
                            && top.quote_depth == q_depth
                            && raw_indent_cols > top.old_indent_cols
                            && raw_indent_cols >= top.old_content_col
                    });
                    let is_child = parent_match.is_some();
                    let (new_indent_cols, count) = if let Some(parent) = parent_match {
                        let parent_delta =
                            parent.new_content_col as isize - parent.old_content_col as isize;
                        let new_cols = (raw_indent_cols as isize + parent_delta).max(0) as usize;
                        (new_cols, 1usize)
                    } else if let Some(top) = levels.last()
                        && top.quote_depth == q_depth
                    {
                        let parent_delta = if levels.len() >= 2 {
                            let parent = &levels[levels.len() - 2];
                            if parent.had_marker {
                                parent.new_content_col as isize - parent.old_content_col as isize
                            } else {
                                0
                            }
                        } else {
                            0
                        };
                        let mut new_cols =
                            (raw_indent_cols as isize + parent_delta).max(0) as usize;
                        if new_cols >= top.new_content_col {
                            new_cols = top.new_indent_cols;
                        }
                        (new_cols, top.count + 1)
                    } else {
                        (raw_indent_cols, 1usize)
                    };

                    let marker_width = if all {
                        0
                    } else {
                        match kind {
                            Kind::Ordered => count.to_string().len() + 2,
                            Kind::Bullet | Kind::Task => 2,
                            _ => 0,
                        }
                    };
                    let new_content_col = new_indent_cols + marker_width;
                    let had_marker = parsed_list.is_some();

                    if is_child || levels.is_empty() {
                        levels.push(ListLevel {
                            quote_depth: q_depth,
                            old_indent_cols: raw_indent_cols,
                            old_content_col,
                            new_indent_cols,
                            new_content_col,
                            count,
                            had_marker,
                        });
                    } else if let Some(top) = levels.last_mut() {
                        top.old_content_col = old_content_col;
                        top.new_indent_cols = new_indent_cols;
                        top.new_content_col = new_content_col;
                        top.count = count;
                        top.had_marker |= had_marker;
                    }

                    let indent_str = if new_indent_cols == raw_indent_cols {
                        raw_indent.to_owned()
                    } else {
                        " ".repeat(new_indent_cols)
                    };
                    let marker_str = if all {
                        String::new()
                    } else {
                        match kind {
                            Kind::Bullet => format!("{bullet} "),
                            Kind::Ordered => format!("{count}. "),
                            Kind::Task => {
                                let b = match prefix.marker.as_ref() {
                                    Some(m) if !m.ordered() => m.bullet.to_owned(),
                                    _ => bullet.to_string(),
                                };
                                let check = match prefix.marker.as_ref() {
                                    Some(m) if m.task && m.checked => "[x] ",
                                    _ => "[ ] ",
                                };
                                format!("{b} {check}")
                            }
                            _ => String::new(),
                        }
                    };
                    (format!("{}{indent_str}{marker_str}", prefix.quote), body)
                }
            } else {
                match kind {
                    Kind::Heading(level) => {
                        let level = if all { 0 } else { level };
                        let marks = "#".repeat(usize::from(level));
                        let gap = if level > 0 { " " } else { "" };
                        (format!("{lead}{marks}{gap}"), heading(body).1)
                    }
                    Kind::PromoteHeading => {
                        let (cur, content) = heading(body);
                        let next = cur.saturating_sub(1);
                        let marks = "#".repeat(usize::from(next));
                        let gap = if next > 0 { " " } else { "" };
                        (format!("{lead}{marks}{gap}"), content)
                    }
                    Kind::DemoteHeading => {
                        let (cur, content) = heading(body);
                        let next = (cur + 1).min(6);
                        let marks = "#".repeat(usize::from(next));
                        (format!("{lead}{marks} "), content)
                    }
                    Kind::Quote if all => (
                        unquote(prefix.quote) + &line[prefix.quote.len()..lead.len()],
                        body,
                    ),
                    Kind::Quote => (format!("> {lead}"), body),
                    _ => unreachable!(),
                }
            };
            let old_start = line.len() - rest.len();
            Line {
                text: format!("{head}{rest}"),
                old_start,
                new_start: head.len(),
            }
        })
        .collect()
}

/// `text` 开头标题的级别（不是标题为 0）和标记之后的内容。
fn heading(text: &str) -> (u8, &str) {
    let marks = text.bytes().take_while(|&b| b == b'#').count();
    let after = &text[marks..];
    if (1..=6).contains(&marks) && (after.is_empty() || after.starts_with([' ', '\t'])) {
        (marks as u8, after.trim_start_matches([' ', '\t']))
    } else {
        (0, text)
    }
}

/// 剥离行首的块级结构前缀（引用 `>`、列表/任务记号、ATX 标题 `#`），返回剩余正文切片及其在原行中的字节起点。
pub fn clear_block_prefix(line: &str) -> (&str, usize) {
    let mut rest = line;
    loop {
        let parsed = parse(rest);
        let stripped = !parsed.quote.is_empty() || parsed.marker.is_some();
        rest = parsed.rest.trim_start_matches([' ', '\t']);
        if !stripped {
            break;
        }
    }
    let (_, body) = heading(rest);
    let offset = line.len() - body.len();
    (&line[offset..], offset)
}

/// 去掉引用标记 `quote` 中最外面的一层。
fn unquote(quote: &str) -> String {
    let Some(at) = quote.find('>') else {
        return quote.to_owned();
    };
    let rest = &quote[at + 1..];
    let rest = rest.strip_prefix([' ', '\t']).unwrap_or(rest);
    format!("{}{rest}", &quote[..at])
}

/// 围栏块的原文：`fence` 是开、闭围栏（`` ``` ``、`$$`），`content` 是块中的各行（可以为空）。
///
/// 返回原文和光标的位置（字节偏移）：代码块在开围栏之后，可以接着写语言；公式块在内容末尾。
pub fn fenced(fence: &str, content: &str) -> (String, usize) {
    let text = format!("{fence}\n{content}\n{fence}");
    let caret = if fence.starts_with('`') {
        fence.len()
    } else {
        fence.len() + 1 + content.len()
    };
    (text, caret)
}

/// 三行三列的表格：表头一行和两行内容，单元格都空着；光标在第一个单元格里。
pub fn table() -> (String, usize) {
    (
        "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |".to_owned(),
        2,
    )
}

/// 链接或图片（`image`）的原文：文字是 `text`，地址是 `url`。
///
/// 返回原文和之后的选区（字节偏移）：有地址时光标在末尾；没有地址时有文字则光标在括号里，
/// 没有文字则光标在方括号里。
pub fn link(text: &str, url: Option<&str>, image: bool) -> (String, std::ops::Range<usize>) {
    let bang = if image { "!" } else { "" };
    let url = url.map(|u| {
        if u.contains(['(', ')', ' ']) {
            format!("<{u}>")
        } else {
            u.to_owned()
        }
    });
    let out = format!("{bang}[{text}]({})", url.as_deref().unwrap_or(""));
    let at = match (&url, text.is_empty()) {
        (Some(_), _) => out.len(),
        (None, false) => out.len() - 1,
        (None, true) => bang.len() + 1,
    };
    (out, at..at)
}

/// 链接地址要补全的内容。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// 链接到的文件。
    File,
    /// 图片文件。
    Image,
    /// 本文的标题（地址以 `#` 开头）。
    Anchor,
}

/// 返回光标之前的一行文字 `before` 所在链接或图片地址的开头（字节偏移）和补全对象；地址是
/// 网址或位于行内代码中时为 `None`。
///
/// 地址里还没有空白、`)` 和 `<`：写成 `<…>` 的地址和带标题的地址不补全。
pub fn link_target(before: &str) -> Option<(usize, Target)> {
    let open = before.rfind("](")?;
    let start = open + 2;
    let target = &before[start..];
    if target.contains(|c: char| c.is_whitespace() || matches!(c, ')' | '<' | '>')) {
        return None;
    }
    let url = ["http:", "https:", "mailto:", "www."];
    if url.iter().any(|p| target.starts_with(p)) {
        return None;
    }
    if before[..open].matches('`').count() % 2 == 1 {
        return None;
    }
    let bracket = before[..open].rfind('[')?;
    let image = before[..bracket].ends_with('!');
    let kind = match (target.starts_with('#'), image) {
        (true, false) => Target::Anchor,
        (true, true) => return None,
        (false, true) => Target::Image,
        (false, false) => Target::File,
    };
    Some((start, kind))
}

/// 双链 `[[…]]` 要补全的对象。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WikiTarget {
    /// 笔记文件名或库内相对路径。
    Note,
    /// 本文的标题锚点（`[[#…`）。
    Heading,
}

/// 返回光标之前的一行文字 `before` 所在双链 `[[…]]` 的输入起点（字节偏移）与补全对象。
///
/// 双链已闭合、位于行内代码中、处于别名 `|` 之后、或跨笔记标题锚点（`[[笔记#…`）时返回 `None`。
pub fn wiki_link_target(before: &str) -> Option<(usize, WikiTarget)> {
    let open = before.rfind("[[")?;
    if before[..open].matches('`').count() % 2 == 1 {
        return None;
    }
    let tail = &before[open + 2..];
    if tail.contains("]]") || tail.contains(['|', '\n', '\r']) {
        return None;
    }
    if let Some(rest) = tail.strip_prefix('#') {
        if rest.contains('#') {
            return None;
        }
        return Some((open + 3, WikiTarget::Heading));
    }
    if tail.contains('#') {
        return None;
    }
    Some((open + 2, WikiTarget::Note))
}

/// 已识别的 Callout 提示块首行（`> [!NOTE] ...`）切片。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalloutHeader {
    /// 引用前缀结束位置（字节偏移，相对行首）。
    pub quote_end: usize,
    /// `[!TYPE]` 标记的字节范围（相对行首）。
    pub marker: std::ops::Range<usize>,
    /// 识别出的提示块种类。
    pub alert: plinth_markdown::Alert,
    /// `[!TYPE]` 之后同行的剩余内容字节范围（含前导空白，不含换行符）。
    pub trailing: std::ops::Range<usize>,
}

/// 若光标前同行文字处于引用块开头的 `[!...` 中，返回 `[!` 之后类型的输入起点（字节偏移）。
pub fn callout_kind_target(before: &str) -> Option<usize> {
    let parsed = parse(before);
    if parsed.quote.is_empty() || parsed.marker.is_some() {
        return None;
    }
    let trimmed = parsed.rest.trim_start_matches(' ');
    let query = trimmed.strip_prefix("[!")?;
    if query.len() > 16 || !query.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(before.len() - query.len())
}

/// 解析一行是否为引用行：返回 `(引用前缀, 是否包含列表记号, 剩余内容)`；非引用行返回 `None`。
pub fn quote_parts(line: &str) -> Option<(&str, bool, &str)> {
    let parsed = parse(line.trim_end_matches(['\n', '\r']));
    (!parsed.quote.is_empty()).then_some((parsed.quote, parsed.marker.is_some(), parsed.rest))
}

/// 解析一行是否为 GFM Callout 提示块首行（`> [!NOTE]` 等）。
pub fn callout_header(line: &str) -> Option<CalloutHeader> {
    let line = line.trim_end_matches(['\n', '\r']);
    let parsed = parse(line);
    if parsed.quote.is_empty() || parsed.marker.is_some() {
        return None;
    }
    let quote_end = parsed.quote.len();
    let trimmed = parsed.rest.trim_start_matches(' ');
    let after_open = trimmed.strip_prefix("[!")?;
    let close = after_open.find(']')?;
    let tag = &after_open[..close];
    let alert = plinth_markdown::Alert::from_tag(tag)?;
    let after_close = &after_open[close + 1..];
    if !after_close.is_empty() && !after_close.starts_with(char::is_whitespace) {
        return None;
    }
    let marker_start = line.len() - trimmed.len();
    let marker_end = marker_start + 2 + close + 1;
    Some(CalloutHeader {
        quote_end,
        marker: marker_start..marker_end,
        alert,
        trailing: marker_end..line.len(),
    })
}

/// 返回光标之前的一行文字 `before` 中呼出命令列表的 `/` 的位置（字节偏移）。
///
/// `/` 位于行首或空白之后，其后到光标之间没有空白；位于链接地址或行内代码中时为 `None`。
pub fn slash(before: &str) -> Option<usize> {
    let (at, trigger) = before
        .char_indices()
        .rfind(|&(_, c)| matches!(c, '/' | '／' | '、'))?;
    let query = &before[at + trigger.len_utf8()..];
    let head = &before[..at];
    if query.contains(char::is_whitespace) || query.chars().count() > SLASH_QUERY {
        return None;
    }
    let free = head.is_empty() || head.ends_with(char::is_whitespace);
    let code = head.matches('`').count() % 2 == 1;
    (free && !code && link_target(before).is_none() && wiki_link_target(before).is_none())
        .then_some(at)
}

/// `/` 之后已输入的命令名的最大长度（字符）：超过时不再视为命令。
const SLASH_QUERY: usize = 24;

/// 返回行内处于开围栏（```` ``` ```` 或 `~~~`）之后语言标识的字节范围（不含前导空白与后续属性）。
///
/// 非围栏行、缩进超过 3 个空格、反引号信息字符串中含反引号时返回 `None`。
pub fn fence_language_span(line: &str) -> Option<std::ops::Range<usize>> {
    let line = line.trim_end_matches(['\n', '\r']);
    let rest = parse(line).rest;
    let body = rest.trim_start_matches(' ');
    if rest.len() - body.len() > 3 {
        return None;
    }
    let mark = body.chars().next().filter(|&c| matches!(c, '`' | '~'))?;
    let run = body.chars().take_while(|&c| c == mark).count();
    if run < 3 {
        return None;
    }
    let info = body[run..].trim_start();
    if mark == '`' && info.contains('`') {
        return None;
    }
    let start = line.len() - info.len();
    let token_len = info
        .find(|c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}'))
        .unwrap_or(info.len());
    Some(start..start + token_len)
}

/// 返回光标之前的一行文字 `before` 中紧跟在代码块开围栏（```` ``` ```` 或 `~~~`）后的位置（字节偏移）。
///
/// 语言标识之后已出现空白或属性标记、长度超过上限（24 个字符）时返回 `None`。
pub fn code_fence_lang(before: &str) -> Option<usize> {
    let span = fence_language_span(before)?;
    let query = &before[span.start..];
    if span.end != before.len() || query.chars().count() > SLASH_QUERY {
        return None;
    }
    Some(span.start)
}

/// 根据当前行之前的各行判断当前围栏行是否为开围栏（而非闭合上方已打开的围栏）。
pub fn is_opening_fence_line<'a>(above: impl IntoIterator<Item = &'a str>) -> bool {
    let mut fence: Option<(char, usize)> = None;
    for line in above {
        let line = line.trim_end_matches(['\n', '\r']);
        let rest = parse(line).rest;
        let body = rest.trim_start_matches(' ');
        if rest.len() - body.len() > 3 {
            continue;
        }
        let Some(mark) = body.chars().next().filter(|&c| matches!(c, '`' | '~')) else {
            continue;
        };
        let run = body.chars().take_while(|&c| c == mark).count();
        if run < 3 {
            continue;
        }
        let info = body[run..].trim();
        fence = match fence {
            Some((m, n)) if m == mark && run >= n && info.is_empty() => None,
            None if !(mark == '`' && info.contains('`')) => Some((mark, run)),
            open => open,
        };
    }
    fence.is_none()
}

/// 选中代码块语言时判定下一行状态：若 `next` 紧接着就是匹配的闭围栏（例如自动闭合生成的
/// ```` ```\n``` ````），返回 `Some(续行前缀)` 以插入空代码行；否则返回 `None` 与下一行的引用前缀字符数。
pub fn fence_language_accept(opening: &str, next: Option<&str>) -> (Option<String>, usize) {
    let parsed = parse(opening);
    let rest = parsed.rest.trim_start_matches(' ');
    let fence_ch = rest.chars().next().unwrap_or('`');
    let fence_len = rest.chars().take_while(|&c| c == fence_ch).count();
    let next_is_closing = next.is_some_and(|line| {
        let next_rest = parse(line).rest.trim_start_matches(' ').trim_end();
        next_rest.len() >= fence_len && next_rest.chars().all(|c| c == fence_ch)
    });
    if next_is_closing {
        let prefix = format!(
            "{}{}",
            parsed.quote,
            plinth_markdown::line_prefix::list_continuation(&parsed)
        );
        (Some(prefix), 0)
    } else {
        let quote_chars = next.map_or(0, |line| parse(line).quote.chars().count());
        (None, quote_chars)
    }
}

/// 返回文中的 ATX 标题（不含围栏代码块中的）：级别、文字和锚点。
///
/// 文字和锚点取自只含这些标题的解析结果（见 [`plinth_markdown::Markdown::headings`]），与预览相同。
pub fn headings<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<(u8, String, String)> {
    let mut found = String::new();
    let mut fence: Option<(u8, usize)> = None;
    for line in lines {
        let line = line.trim_end_matches(['\n', '\r']);
        let body = line.trim_start_matches(' ');
        if line.len() - body.len() > 3 {
            continue;
        }
        let mark = body.bytes().next().filter(|b| matches!(b, b'`' | b'~'));
        if let Some(mark) = mark {
            let run = body.bytes().take_while(|&b| b == mark).count();
            if run >= 3 {
                fence = match fence {
                    Some((m, n)) if m == mark && run >= n => None,
                    None => Some((mark, run)),
                    open => open,
                };
                continue;
            }
        }
        if fence.is_some() {
            continue;
        }
        if heading(body).0 > 0 {
            found.push_str(body);
            found.push_str("\n\n");
        }
    }
    plinth_markdown::parse(&found).headings()
}

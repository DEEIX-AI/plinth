//! 写作命令与行内/块级格式化编辑方案。

use std::ops::Range;

use crate::paragraph;
pub use crate::paragraph::Kind as ParagraphKind;
use plinth_core::Selection;
use plinth_markdown::{Markdown, cells, enter, format};
use ropey::Rope;

use super::EditPlan;
use crate::mapping::{LiveLeaf, SourceBridge, is_url, line_end, line_text};

/// 统一的 Markdown 写作命令，覆盖块级样式切换、插入块结构与链接/图片生成。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WritingCommand<'a> {
    /// 切换选中各行的段落/标题/列表/引用类型。
    Paragraph(ParagraphKind),
    /// 切换选中各行的段落/标题/列表/引用类型，并指定新建无序列表使用的项目符号字符。
    ParagraphWithBullet {
        /// 目标段落类型。
        kind: ParagraphKind,
        /// 无序列表项目符号字符（`'-'`、`'*'` 或 `'+'`）。
        bullet_marker: char,
    },
    /// 将选中行包裹进围栏代码块或数学公式块。
    Fenced(&'a str),
    /// 插入两列 Markdown 表格。
    Table,
    /// 将单行选区做成链接或图片；可选带入剪贴板中的网址。
    Link {
        /// 剪贴板当前文本（有效网址时自动填入）。
        clipboard_url: Option<&'a str>,
        /// 是否插入图片语法。
        image: bool,
    },
    /// 替换第 `first..=last` 行并按字节偏移设定新选区。
    ReplaceLines {
        /// 起始行号（含）。
        first: usize,
        /// 结束行号（含）。
        last: usize,
        /// 替换后的文本。
        text: &'a str,
        /// 替换后选中的字节范围（相对 `text`）。
        select: Range<usize>,
    },
    /// 在第 `line` 行下方空一行插入块，光标落于 `caret_byte`。
    InsertBelow {
        /// 基准行号。
        line: usize,
        /// 插入的块文本。
        block: &'a str,
        /// 光标相对 `block` 起点的字节偏移。
        caret_byte: usize,
    },
    /// 插入或切换 Callout 提示块（`> [!NOTE]` 等）。
    Callout(plinth_markdown::Alert),
    /// 清除选区或当前行的行内样式（无选区时同时将块级前缀还原为普通正文）。
    ClearFormatting,
    /// 在当前块/行上方或下方插入空行段落并移动光标到新段落。
    InsertParagraph {
        /// 为真时插在上方，否则插在下方。
        above: bool,
        /// 所在非正文叶子块的起止行号（含两端）。
        block_lines: Option<Range<usize>>,
    },
    /// 插入水平分割线 `---`。
    HorizontalRule,
    /// 插入 `[TOC]` 目录占位。
    Toc,
    /// 在当前选区处插入指定文本并把光标放在插入内容末尾。
    InsertText(&'a str),
}

/// 按统一入口规划写作命令，产出原子 [`EditPlan`]。
pub fn plan_writing(
    rope: &Rope,
    selection: Selection,
    command: WritingCommand<'_>,
    crlf: bool,
) -> Option<EditPlan> {
    match command {
        WritingCommand::Paragraph(kind) => Some(plan_paragraph_kind(rope, selection, kind, crlf)),
        WritingCommand::ParagraphWithBullet {
            kind,
            bullet_marker,
        } => Some(plan_paragraph_kind_with_bullet(
            rope,
            selection,
            kind,
            bullet_marker,
            crlf,
        )),
        WritingCommand::Fenced(fence) => Some(plan_insert_fenced(rope, selection, fence, crlf)),
        WritingCommand::Table => Some(plan_insert_table(rope, selection, crlf)),
        WritingCommand::Link {
            clipboard_url,
            image,
        } => plan_insert_link(rope, selection, clipboard_url, image, crlf),
        WritingCommand::ReplaceLines {
            first,
            last,
            text,
            select,
        } => Some(plan_replace_lines(
            rope,
            first,
            last,
            text.to_owned(),
            select,
            crlf,
        )),
        WritingCommand::InsertBelow {
            line,
            block,
            caret_byte,
        } => Some(plan_insert_below(rope, line, block, caret_byte, crlf)),
        WritingCommand::Callout(alert) => Some(plan_callout(rope, selection, alert, crlf)),
        WritingCommand::ClearFormatting => plan_clear_formatting(rope, selection, crlf),
        WritingCommand::InsertParagraph { above, block_lines } => Some(plan_insert_paragraph(
            rope,
            selection,
            above,
            block_lines,
            crlf,
        )),
        WritingCommand::HorizontalRule => Some(plan_horizontal_rule(rope, selection, crlf)),
        WritingCommand::Toc => Some(plan_toc(rope, selection, crlf)),
        WritingCommand::InsertText(text) => Some(plan_insert_text(rope, selection, text, crlf)),
    }
}

fn prose_content_start(line: &str) -> usize {
    let mut start = enter::body_start(line).min(line.len());
    let has_task =
        plinth_markdown::list_syntax::parse_list_line(line).is_some_and(|p| p.task.is_some());
    if !has_task {
        let rest = &line[start..];
        let lead_spaces = rest.bytes().take_while(|&b| b == b' ').count();
        let candidate = if lead_spaces <= 3 {
            &rest[lead_spaces..]
        } else {
            rest
        };
        let after_hashes = candidate.trim_start_matches('#');
        let hashes = candidate.len() - after_hashes.len();
        if (1..=6).contains(&hashes) {
            if after_hashes.starts_with([' ', '\t']) {
                start = line.len() - after_hashes.trim_start_matches([' ', '\t']).len();
            } else if after_hashes.is_empty() {
                start = line.len();
            }
        }
    }
    start.min(line.len())
}

fn clamp_single_line_inline(text: &str, a: usize, b: usize, is_table: bool) -> Range<usize> {
    if !is_table && a < b {
        let content = prose_content_start(text);
        if a < content {
            return if b > content {
                content..b
            } else {
                content..content
            };
        }
    }
    a..b
}

fn line_looks_like_non_prose(trimmed: &str) -> bool {
    let bytes = trimmed.as_bytes();
    trimmed.starts_with("```")
        || trimmed.starts_with("~~~")
        || trimmed == "$$"
        || trimmed.starts_with('<')
        || trimmed.starts_with('|')
        || trimmed.ends_with('|')
        || (bytes.len() >= 3
            && matches!(bytes[0], b'-' | b'*' | b'_')
            && bytes
                .iter()
                .all(|&b| b == bytes[0] || matches!(b, b' ' | b'\t')))
}

fn multiline_inline_segments(
    rope: &Rope,
    selection: Selection,
    parsed: Option<&Markdown>,
    live_leaf: Option<&LiveLeaf>,
) -> Option<Vec<(usize, String, Range<usize>)>> {
    if live_leaf.is_some_and(|leaf| !leaf.prose || leaf.table) {
        return None;
    }
    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    let (first_line, last_line, _) = selected_lines(rope, Selection::new(from, to));
    if first_line >= last_line {
        return None;
    }
    let from_byte = rope.char_to_byte(from);
    let to_byte = rope.char_to_byte(to);
    if parsed
        .and_then(|md| md.properties.as_ref())
        .is_some_and(|(prop_end, _)| from_byte < *prop_end)
    {
        return None;
    }
    let bridge = parsed.map(|md| SourceBridge::new(rope, md, 0, None));
    let mut segments = Vec::new();
    for line_idx in first_line..=last_line {
        let text = line_text(rope, line_idx);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let line_start = rope.line_to_byte(line_idx);
        if let Some(bridge) = &bridge {
            let lead = text.len() - text.trim_start().len();
            let probe = line_start + lead;
            if let Some(leaf) = bridge.leaf_at(probe)
                && (!leaf.prose || leaf.table)
            {
                return None;
            }
        } else if line_looks_like_non_prose(trimmed) {
            return None;
        }
        let sel_a = if line_idx == first_line {
            from_byte.saturating_sub(line_start).min(text.len())
        } else {
            0
        };
        let sel_b = if line_idx == last_line {
            to_byte.saturating_sub(line_start).min(text.len())
        } else {
            text.len()
        };
        let start = sel_a.max(prose_content_start(&text));
        if start < sel_b && !text[start..sel_b].trim().is_empty() {
            segments.push((line_idx, text, start..sel_b));
        }
    }
    (!segments.is_empty()).then_some(segments)
}

/// 返回选区内（单行或跨行纯正文）可用于行内格式检查/渲染的逐行正文片段。
pub fn inline_format_segments(
    rope: &Rope,
    selection: Selection,
    parsed: Option<&Markdown>,
    live_leaf: Option<&LiveLeaf>,
) -> Option<Vec<(String, Range<usize>)>> {
    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    let line = rope.char_to_line(from);
    if rope.char_to_line(to) == line {
        if !inline_format_available_in(rope, selection, parsed, live_leaf) {
            return None;
        }
        let start = rope.line_to_byte(line);
        let text = line_text(rope, line);
        let a = (rope.char_to_byte(from) - start).min(text.len());
        let b = (rope.char_to_byte(to) - start).min(text.len());
        let range = clamp_single_line_inline(&text, a, b, live_leaf.is_some_and(|l| l.table));
        return Some(vec![(text, range)]);
    }
    let segs = multiline_inline_segments(rope, selection, parsed, live_leaf)?;
    Some(
        segs.into_iter()
            .map(|(_, text, range)| (text, range))
            .collect(),
    )
}

/// 判断当前选区是否允许执行行内格式切换（支持单行正文、表格单个单元格及跨行纯正文/列表/标题）。
pub fn inline_format_available_in(
    rope: &Rope,
    selection: Selection,
    parsed: Option<&Markdown>,
    live_leaf: Option<&LiveLeaf>,
) -> bool {
    let chars = rope.len_chars();
    let (a, b) = (selection.from().min(chars), selection.to().min(chars));
    let line = rope.char_to_line(a);
    if rope.char_to_line(b) == line {
        return match live_leaf {
            Some(leaf) if leaf.table => {
                let start = rope.line_to_byte(line);
                let (a, b) = (rope.char_to_byte(a) - start, rope.char_to_byte(b) - start);
                let text = line_text(rope, line);
                !cells::is_delimiter(&text)
                    && cells::cells(leaf.parse_options, &text)
                        .into_iter()
                        .any(|c| c.segment.start <= a && b <= c.segment.end)
            }
            Some(leaf) => leaf.prose,
            None => true,
        };
    }
    multiline_inline_segments(rope, selection, parsed, live_leaf).is_some()
}

/// 判断当前选区是否允许执行行内格式切换（不依赖解析结果的兼容入口）。
pub fn inline_format_available(
    rope: &Rope,
    selection: Selection,
    live_leaf: Option<&LiveLeaf>,
) -> bool {
    inline_format_available_in(rope, selection, None, live_leaf)
}

#[derive(Clone, Copy)]
enum InlineDelim<'a> {
    Symmetric(&'a str),
    Pair(&'a str, &'a str),
}

impl InlineDelim<'_> {
    fn is_active(self, text: &str, range: Range<usize>) -> bool {
        match self {
            Self::Symmetric(mark) => format::active(text, range, mark),
            Self::Pair(open, close) => format::active_pair(text, range, open, close),
        }
    }

    fn toggle(self, text: &str, range: Range<usize>) -> format::Toggle {
        match self {
            Self::Symmetric(mark) => format::toggle(text, range, mark),
            Self::Pair(open, close) => format::toggle_pair(text, range, open, close),
        }
    }

    fn set(self, text: &str, range: Range<usize>, enable: bool) -> format::Toggle {
        match self {
            Self::Symmetric(mark) => format::set_mark(text, range, mark, enable),
            Self::Pair(open, close) => format::set_pair(text, range, open, close, enable),
        }
    }
}

/// 按共享的折行/跨行选区管线切换行内样式：支持对称 `mark` 或非对称成对标签。
fn plan_inline_with(
    rope: &Rope,
    selection: Selection,
    parsed: Option<&Markdown>,
    live_leaf: Option<&LiveLeaf>,
    delim: InlineDelim<'_>,
    crlf: bool,
) -> Option<EditPlan> {
    if !inline_format_available_in(rope, selection, parsed, live_leaf) {
        return None;
    }
    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    let line = rope.char_to_line(from);
    if rope.char_to_line(to) == line {
        let start = rope.line_to_byte(line);
        let text = line_text(rope, line);
        let local = |c: usize| (rope.char_to_byte(c) - start).min(text.len());
        let range = clamp_single_line_inline(
            &text,
            local(from),
            local(to),
            live_leaf.is_some_and(|l| l.table),
        );
        let toggled = delim.toggle(&text, range);
        let first = rope.line_to_char(line);
        let chars_to = |s: &str, byte: usize| first + s[..byte].chars().count();
        let (a, b) = (
            chars_to(&text, toggled.range.start),
            chars_to(&text, toggled.range.end),
        );
        let edited = format!(
            "{}{}{}",
            &text[..toggled.range.start],
            toggled.text,
            &text[toggled.range.end..]
        );
        let select = Selection::new(
            chars_to(&edited, toggled.select.start),
            chars_to(&edited, toggled.select.end),
        );
        return Some(EditPlan {
            replace: a..b,
            insert: toggled.text,
            selection: select,
            paste: true,
            slide: false,
        });
    }

    let segments = multiline_inline_segments(rope, selection, parsed, live_leaf)?;
    let enable = !segments
        .iter()
        .all(|(_, text, range)| delim.is_active(text, range.clone()));
    let (first_line, last_line, _) = selected_lines(rope, Selection::new(from, to));

    let mut out = String::new();
    let mut sel_start = None;
    let mut sel_end = 0usize;
    let mut seg_iter = segments.into_iter().peekable();
    for line_idx in first_line..=last_line {
        if line_idx > first_line {
            out.push('\n');
        }
        let line_offset = out.len();
        if let Some((_, text, range)) = seg_iter.next_if(|(idx, _, _)| *idx == line_idx) {
            let toggled = delim.set(&text, range, enable);
            out.push_str(&text[..toggled.range.start]);
            out.push_str(&toggled.text);
            out.push_str(&text[toggled.range.end..]);
            if sel_start.is_none() {
                sel_start = Some(line_offset + toggled.select.start);
            }
            sel_end = line_offset + toggled.select.end;
        } else {
            out.push_str(&line_text(rope, line_idx));
        }
    }
    let sel_start = sel_start?;
    Some(plan_replace_lines(
        rope,
        first_line,
        last_line,
        out,
        sel_start..sel_end,
        crlf,
    ))
}

/// 规划行内格式切换（`**`、`*`、`` ` ``、`~~`、`==`、`$`），支持单行及跨行正文。
pub fn plan_inline_format_in(
    rope: &Rope,
    selection: Selection,
    parsed: Option<&Markdown>,
    live_leaf: Option<&LiveLeaf>,
    mark: &str,
    crlf: bool,
) -> Option<EditPlan> {
    plan_inline_with(
        rope,
        selection,
        parsed,
        live_leaf,
        InlineDelim::Symmetric(mark),
        crlf,
    )
}

/// 规划非对称成对标签的行内格式切换（如 `<u>` / `</u>`），支持单行及跨行正文。
pub fn plan_inline_format_pair_in(
    rope: &Rope,
    selection: Selection,
    parsed: Option<&Markdown>,
    live_leaf: Option<&LiveLeaf>,
    open: &str,
    close: &str,
    crlf: bool,
) -> Option<EditPlan> {
    plan_inline_with(
        rope,
        selection,
        parsed,
        live_leaf,
        InlineDelim::Pair(open, close),
        crlf,
    )
}

/// 计算单选区覆盖的起止行号；无选区时另返回光标在行中的字节偏移。
pub fn selected_lines(rope: &Rope, selection: Selection) -> (usize, usize, Option<usize>) {
    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    let first = rope.char_to_line(from);
    let mut last = rope.char_to_line(to);
    if last > first && to == rope.line_to_char(last) {
        last -= 1;
    }
    let caret = (from == to).then(|| rope.char_to_byte(from) - rope.line_to_byte(first));
    (first, last, caret)
}

/// `text` 前 `byte` 个字节在文档里占的字符数（CRLF 下每个换行多占 1 个字符）。
pub(super) fn chars_in(text: &str, byte: usize, crlf: bool) -> usize {
    let head = &text[..byte];
    head.chars().count() + if crlf { head.matches('\n').count() } else { 0 }
}

/// 构造替换第 `first..=last` 行（不含末行换行符）的 [`EditPlan`]。
pub fn plan_replace_lines(
    rope: &Rope,
    first: usize,
    last: usize,
    text: String,
    select_bytes: Range<usize>,
    crlf: bool,
) -> EditPlan {
    let start = rope.line_to_char(first);
    let end = line_end(rope, last);
    let at = |byte: usize| start + chars_in(&text, byte, crlf);
    let selection = Selection::new(at(select_bytes.start), at(select_bytes.end));
    EditPlan {
        replace: start..end,
        insert: text,
        selection,
        paste: true,
        slide: false,
    }
}

/// 构造在第 `line` 行下方空一行插入块 `block` 的 [`EditPlan`]。
pub fn plan_insert_below(
    rope: &Rope,
    line: usize,
    block: &str,
    caret_byte: usize,
    crlf: bool,
) -> EditPlan {
    let text = format!("{}\n\n{block}", line_text(rope, line));
    let head = text.len() - block.len();
    plan_replace_lines(
        rope,
        line,
        line,
        text,
        head + caret_byte..head + caret_byte,
        crlf,
    )
}

/// 规划段落类型切换（标题、引用、无序/有序/任务列表、普通段落）。
pub fn plan_paragraph_kind(
    rope: &Rope,
    selection: Selection,
    kind: ParagraphKind,
    crlf: bool,
) -> EditPlan {
    plan_paragraph_kind_with_bullet(rope, selection, kind, '-', crlf)
}

/// 规划段落类型切换，并指定新建无序列表时使用的项目符号字符（`'-'`、`'*'` 或 `'+'`）。
pub fn plan_paragraph_kind_with_bullet(
    rope: &Rope,
    selection: Selection,
    kind: ParagraphKind,
    bullet_marker: char,
    crlf: bool,
) -> EditPlan {
    let (first, last, caret) = selected_lines(rope, selection);
    let lines: Vec<String> = (first..=last).map(|l| line_text(rope, l)).collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let changed = paragraph::change_with_bullet(&refs, kind, bullet_marker);
    let text = changed
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let select = match caret {
        Some(at) => {
            let line = &changed[0];
            let at = if at >= line.old_start {
                at - line.old_start + line.new_start
            } else {
                line.new_start
            };
            let at = at.min(line.text.len());
            at..at
        }
        None => 0..text.len(),
    };
    plan_replace_lines(rope, first, last, text, select, crlf)
}

/// 规划插入代码块或数学公式块。
pub fn plan_insert_fenced(rope: &Rope, selection: Selection, fence: &str, crlf: bool) -> EditPlan {
    let (first, last, caret) = selected_lines(rope, selection);
    let content = (first..=last)
        .map(|l| line_text(rope, l))
        .collect::<Vec<_>>()
        .join("\n");
    if caret.is_some() && !content.trim().is_empty() {
        let (block, at) = paragraph::fenced(fence, "");
        return plan_insert_below(rope, first, &block, at, crlf);
    }
    let body = if content.trim().is_empty() {
        ""
    } else {
        &content
    };
    let (text, at) = paragraph::fenced(fence, body);
    plan_replace_lines(rope, first, last, text, at..at, crlf)
}

/// 规划插入两列 Markdown 表格。
pub fn plan_insert_table(rope: &Rope, selection: Selection, crlf: bool) -> EditPlan {
    let (first, _, _) = selected_lines(rope, selection);
    let (table, at) = paragraph::table();
    if line_text(rope, first).trim().is_empty() {
        plan_replace_lines(rope, first, first, table, at..at, crlf)
    } else {
        plan_insert_below(rope, first, &table, at, crlf)
    }
}

/// 规划插入链接或图片标记（若 `clipboard_url` 是有效网址则自动填入）。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn plan_insert_link(
    rope: &Rope,
    selection: Selection,
    clipboard_url: Option<&str>,
    image: bool,
    crlf: bool,
) -> Option<EditPlan> {
    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    let text = rope.slice(from..to).to_string();
    if text.contains('\n') {
        return None;
    }
    let url = clipboard_url.map(str::trim).filter(|u| is_url(u));
    let (link, select) = paragraph::link(&text, url, image);
    let at = |byte: usize| from + chars_in(&link, byte, crlf);
    let selection = Selection::new(at(select.start), at(select.end));
    Some(EditPlan {
        replace: from..to,
        insert: link,
        selection,
        paste: true,
        slide: false,
    })
}

fn plan_callout(
    rope: &Rope,
    selection: Selection,
    alert: plinth_markdown::Alert,
    crlf: bool,
) -> EditPlan {
    let tag = alert.tag();
    let (first, last, caret) = selected_lines(rope, selection);
    let first_line = line_text(rope, first);
    if first == last
        && let Some(header) = paragraph::callout_header(&first_line)
    {
        let replacement = format!("[!{tag}]");
        let text = format!(
            "{}{}{}",
            &first_line[..header.marker.start],
            replacement,
            &first_line[header.marker.end..]
        );
        let new_marker_end = header.marker.start + replacement.len();
        let at = caret.map_or(text.len(), |at| {
            if at <= header.marker.end {
                new_marker_end
            } else {
                at + new_marker_end - header.marker.end
            }
        });
        let at = at.min(text.len());
        return plan_replace_lines(rope, first, first, text, at..at, crlf);
    }

    if caret.is_some() && first_line.trim().is_empty() {
        let text = format!("> [!{tag}]\n> ");
        let end = text.len();
        return plan_replace_lines(rope, first, first, text, end..end, crlf);
    }

    let mut out = format!("> [!{tag}]");
    let mut first_body_end = None;
    for l in first..=last {
        out.push('\n');
        let raw = line_text(rope, l);
        let body = paragraph::quote_parts(&raw)
            .map(|(_, _, rest)| rest)
            .unwrap_or(raw.as_str());
        if body.is_empty() {
            out.push('>');
        } else {
            out.push_str("> ");
            out.push_str(body);
        }
        if first_body_end.is_none() {
            first_body_end = Some(out.len());
        }
    }
    let select = if caret.is_some() {
        let at = first_body_end.unwrap_or(out.len());
        at..at
    } else {
        0..out.len()
    };
    plan_replace_lines(rope, first, last, out, select, crlf)
}

fn plan_clear_formatting(rope: &Rope, selection: Selection, crlf: bool) -> Option<EditPlan> {
    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    if from < to {
        let raw = rope.slice(from..to).to_string();
        let cleared = format::clear_inline(&raw);
        if cleared == raw {
            return None;
        }
        let new_chars = cleared.chars().count();
        return Some(EditPlan {
            replace: from..to,
            insert: cleared,
            selection: Selection::new(from, from + new_chars),
            paste: true,
            slide: false,
        });
    }

    let line = rope.char_to_line(from);
    let raw = line_text(rope, line);
    let (body, _) = paragraph::clear_block_prefix(&raw);
    let cleared = format::clear_inline(body);
    if cleared == raw {
        return None;
    }
    let end = cleared.len();
    Some(plan_replace_lines(
        rope,
        line,
        line,
        cleared,
        end..end,
        crlf,
    ))
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
fn plan_insert_paragraph(
    rope: &Rope,
    selection: Selection,
    above: bool,
    block_lines: Option<Range<usize>>,
    crlf: bool,
) -> EditPlan {
    let (first, last, _) = selected_lines(rope, selection);
    let target_first = block_lines.as_ref().map_or(first, |r| r.start);
    let target_last = block_lines
        .as_ref()
        .map_or(last, |r| r.end.min(rope.len_lines().saturating_sub(1)));
    let line_idx = if above { target_first } else { target_last };
    let existing = line_text(rope, line_idx);
    if above {
        let text = format!("\n{existing}");
        plan_replace_lines(rope, line_idx, line_idx, text, 0..0, crlf)
    } else {
        let text = format!("{existing}\n");
        let end = text.len();
        plan_replace_lines(rope, line_idx, line_idx, text, end..end, crlf)
    }
}

fn plan_horizontal_rule(rope: &Rope, selection: Selection, crlf: bool) -> EditPlan {
    let (first, _, _) = selected_lines(rope, selection);
    if line_text(rope, first).trim().is_empty() {
        plan_replace_lines(rope, first, first, "---\n".to_owned(), 4..4, crlf)
    } else {
        plan_insert_below(rope, first, "---\n", 4, crlf)
    }
}

fn plan_toc(rope: &Rope, selection: Selection, crlf: bool) -> EditPlan {
    let (first, _, _) = selected_lines(rope, selection);
    if line_text(rope, first).trim().is_empty() {
        plan_replace_lines(rope, first, first, "[TOC]".to_owned(), 5..5, crlf)
    } else {
        plan_insert_below(rope, first, "[TOC]", 5, crlf)
    }
}

fn plan_insert_text(rope: &Rope, selection: Selection, text: &str, _crlf: bool) -> EditPlan {
    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    let at = from + text.chars().count();
    EditPlan {
        replace: from..to,
        insert: text.to_owned(),
        selection: Selection::point(at),
        paste: true,
        slide: false,
    }
}

/// 规划原子脚注插入：在当前选区末尾插入 `[^N]`，同时在文末追加 `[^N]: ` 并把光标移至定义末尾。
pub fn plan_insert_footnote(
    rope: &Rope,
    selection: Selection,
    crlf: bool,
) -> plinth_core::Transaction {
    let source = rope.to_string();
    let max_num = scan_max_footnote_number(&source);
    let next = max_num + 1;
    let marker = format!("[^{next}]");
    let nl = if crlf { "\r\n" } else { "\n" };
    let suffix = if source.is_empty() || source.ends_with("\n\n") || source.ends_with("\r\n\r\n") {
        format!("[^{next}]: ")
    } else if source.ends_with('\n') || source.ends_with('\r') {
        format!("{nl}[^{next}]: ")
    } else {
        format!("{nl}{nl}[^{next}]: ")
    };

    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    let removed = rope.slice(from..to).to_string();
    let marker_chars = marker.chars().count();
    let delta = marker_chars as isize - (to - from) as isize;
    let eof = (chars as isize + delta) as usize;
    let caret = eof + suffix.chars().count();

    plinth_core::Transaction::new(
        vec![
            plinth_core::Change {
                start: from,
                removed,
                inserted: marker,
            },
            plinth_core::Change {
                start: eof,
                removed: String::new(),
                inserted: suffix,
            },
        ],
        selection,
        Selection::point(caret),
        plinth_core::EditKind::Other,
    )
}

fn scan_max_footnote_number(source: &str) -> usize {
    let mut max = 0usize;
    let mut rest = source;
    while let Some(pos) = rest.find("[^") {
        let after = &rest[pos + 2..];
        let Some(close) = after.find(']') else {
            break;
        };
        if let Ok(n) = after[..close].parse::<usize>() {
            max = max.max(n);
        }
        rest = &after[close + 1..];
    }
    max
}

/// 虚拟空尾激活时，按内核动作路由结果执行的状态迁移与宿主动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualTailKeyAction {
    /// 退出虚拟空尾并消费按键（不再触发正文退格/左移/上移）。
    ClearAndConsume,
    /// 退出虚拟空尾并继续执行向上翻页。
    ClearAndPageUp,
    /// 保持在虚拟空尾且消费按键（末尾右移/下移/前删无操作）。
    Consume,
    /// 透传给编辑框处理常规空格或围栏字符输入。
    PassThrough,
    /// 交由编辑器插入真实换行。
    InsertNewline,
    /// 退出虚拟空尾并回退到常规按键处理。
    ClearAndFallback,
}

/// 将实时按键动作映射为虚拟空尾状态下的处理意图。
pub fn route_virtual_tail_key(action: super::LiveKeyAction) -> VirtualTailKeyAction {
    use super::LiveKeyAction;
    match action {
        LiveKeyAction::Backspace
        | LiveKeyAction::Horizontal { right: false }
        | LiveKeyAction::Vertical {
            down: false,
            page: false,
        }
        | LiveKeyAction::LineEdge { .. } => VirtualTailKeyAction::ClearAndConsume,
        LiveKeyAction::Vertical {
            down: false,
            page: true,
        } => VirtualTailKeyAction::ClearAndPageUp,
        LiveKeyAction::Horizontal { right: true }
        | LiveKeyAction::Vertical { down: true, .. }
        | LiveKeyAction::Delete => VirtualTailKeyAction::Consume,
        LiveKeyAction::SpaceRule | LiveKeyAction::FenceChar(_) | LiveKeyAction::InlinePair(_) => {
            VirtualTailKeyAction::PassThrough
        }
        LiveKeyAction::Enter { .. } => VirtualTailKeyAction::InsertNewline,
        _ => VirtualTailKeyAction::ClearAndFallback,
    }
}

/// 检查由 [`inline_format_segments`] 产出的行内选区片段是否全部应用了指定格式标记。
pub fn inline_mark_active(segments: &[(String, Range<usize>)], mark: &str) -> bool {
    !segments.is_empty()
        && segments
            .iter()
            .all(|(text, range)| format::active(text, range.clone(), mark))
}

/// 检查由 [`inline_format_segments`] 产出的单行片段是否正好落在 Markdown 链接文本内部。
pub fn inline_link_active(segments: &[(String, Range<usize>)]) -> bool {
    matches!(
        segments,
        [(text, range)] if text[..range.start].ends_with('[') && text[range.end..].starts_with("](")
    )
}

/// 直接在触发词所在行规划替换，避免先删触发词再读一次已更改的文档。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn plan_snippet(
    rope: &Rope,
    trigger: Range<usize>,
    body: &str,
    inline: bool,
    crlf: bool,
) -> Option<EditPlan> {
    if trigger.start > trigger.end || trigger.end > rope.len_chars() {
        return None;
    }
    let mut replace = trigger;
    let mut insert = String::new();
    if !inline {
        let line = rope.char_to_line(replace.start);
        let start = rope.line_to_char(line);
        let end = line_end(rope, line);
        if replace.end > end {
            return None;
        }
        let prefix = rope.slice(start..replace.start);
        let suffix = rope.slice(replace.end..end);
        if prefix
            .chars()
            .chain(suffix.chars())
            .all(char::is_whitespace)
        {
            replace.start = start;
        } else {
            // 保留触发词两侧的正文，在它下方新起一段。
            insert.extend(suffix.chars());
            insert.push_str("\n\n");
        }
        replace.end = end;
    }
    let expanded = expand_snippet(&body.replace("\r\n", "\n").replace('\r', "\n"));
    let caret_byte = insert.len() + expanded.caret_byte;
    insert.push_str(&expanded.text);
    let caret = replace.start + chars_in(&insert, caret_byte, crlf);
    Some(EditPlan {
        replace,
        insert,
        selection: Selection::point(caret),
        paste: true,
        slide: false,
    })
}

/// 光标占位符 `\u{1}`，用于内部与 `/` 片段模板展开。
pub const SNIPPET_CARET_MARKER: char = '\u{1}';

/// 展开后的片段文本与对应的字节/字符光标偏移。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpandedSnippet {
    /// 移除光标占位符后待写入的文本。
    pub text: String,
    /// 光标在 [`Self::text`] 中的 UTF-8 字节偏移（适用于整行或块级替换）。
    pub caret_byte: usize,
    /// 光标在 [`Self::text`] 中的字符偏移（适用于行内插入）。
    pub caret_chars: usize,
}

/// 解析片段正文中的 `\u{1}` 或首个 `$0` 占位符，返回纯文本与安全的字节/字符光标位置。
pub fn expand_snippet(body: &str) -> ExpandedSnippet {
    let text_with_marker = if body.contains(SNIPPET_CARET_MARKER) {
        std::borrow::Cow::Borrowed(body)
    } else if let Some(pos) = body.find("$0") {
        let mut replaced = String::with_capacity(body.len());
        replaced.push_str(&body[..pos]);
        replaced.push(SNIPPET_CARET_MARKER);
        replaced.push_str(&body[pos + 2..]);
        std::borrow::Cow::Owned(replaced)
    } else {
        std::borrow::Cow::Borrowed(body)
    };
    let at = text_with_marker
        .find(SNIPPET_CARET_MARKER)
        .unwrap_or(text_with_marker.len());
    let head = &text_with_marker[..at];
    let caret_chars = head.chars().count();
    let mut text = String::with_capacity(text_with_marker.len());
    text.push_str(head);
    let caret_byte = text.len();
    for ch in text_with_marker[at..].chars() {
        if ch != SNIPPET_CARET_MARKER {
            text.push(ch);
        }
    }
    ExpandedSnippet {
        text,
        caret_byte,
        caret_chars,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_snippet_handles_utf8_and_placeholders() {
        let dollar = expand_snippet("中文$0测试");
        assert_eq!(dollar.text, "中文测试");
        assert_eq!(dollar.caret_byte, "中文".len());
        assert_eq!(dollar.caret_chars, 2);
        assert!(dollar.text.is_char_boundary(dollar.caret_byte));

        let marker = expand_snippet("> [!NOTE]\n> \u{1}");
        assert_eq!(marker.text, "> [!NOTE]\n> ");
        assert_eq!(marker.caret_byte, marker.text.len());
        assert_eq!(marker.caret_chars, 12);

        let plain = expand_snippet("abc");
        assert_eq!(plain.text, "abc");
        assert_eq!(plain.caret_byte, 3);
        assert_eq!(plain.caret_chars, 3);
    }

    #[test]
    fn callout_clear_insert_and_footnote_commands_produce_expected_plans() {
        let rope = Rope::from_str("hello world");
        let plan = plan_writing(
            &rope,
            Selection::point(5),
            WritingCommand::Callout(plinth_markdown::Alert::Tip),
            false,
        )
        .unwrap();
        assert_eq!(plan.insert, "> [!TIP]\n> hello world");

        let swap_rope = Rope::from_str("> [!NOTE] Title\n> Body");
        let swap = plan_writing(
            &swap_rope,
            Selection::point(12),
            WritingCommand::Callout(plinth_markdown::Alert::Warning),
            false,
        )
        .unwrap();
        assert_eq!(swap.insert, "> [!WARNING] Title");

        let styled = Rope::from_str("## **Bold** *Title*");
        let cleared = plan_writing(
            &styled,
            Selection::point(5),
            WritingCommand::ClearFormatting,
            false,
        )
        .unwrap();
        assert_eq!(cleared.insert, "Bold Title");

        let para = Rope::from_str("| a | b |\n| --- | --- |");
        let below = plan_writing(
            &para,
            Selection::point(2),
            WritingCommand::InsertParagraph {
                above: false,
                block_lines: Some(0..1),
            },
            false,
        )
        .unwrap();
        assert_eq!(below.insert, "| --- | --- |\n");

        let fn_rope = Rope::from_str("Text[^2]\n\n[^2]: old");
        let tx = plan_insert_footnote(&fn_rope, Selection::point(4), false);
        let mut out = fn_rope;
        tx.apply(&mut out);
        assert_eq!(out.to_string(), "Text[^3][^2]\n\n[^2]: old\n\n[^3]: ");
        assert_eq!(tx.after, Selection::point(out.len_chars()));

        let eof_rope = Rope::from_str("Hello");
        let eof_tx = plan_insert_footnote(&eof_rope, Selection::point(eof_rope.len_chars()), false);
        let mut eof_out = eof_rope;
        eof_tx.apply(&mut eof_out);
        assert_eq!(eof_out.to_string(), "Hello[^1]\n\n[^1]: ");
        assert_eq!(eof_tx.after, Selection::point(eof_out.len_chars()));
    }

    #[test]
    fn single_line_inline_format_clamps_past_block_prefixes() {
        for (src, expected) in [
            ("- item", "- **item**"),
            ("- [ ] task", "- [ ] **task**"),
            ("  ## title", "  ## **title**"),
        ] {
            let rope = Rope::from_str(src);
            let sel = Selection::new(0, rope.len_chars());
            let plan = plan_inline_format_in(&rope, sel, None, None, "**", false).unwrap();
            let mut out = rope;
            out.remove(plan.replace.clone());
            out.insert(plan.replace.start, &plan.insert);
            assert_eq!(out.to_string(), expected, "src={src:?}");
        }

        let bold_item = Rope::from_str("- **item**");
        let full = Selection::new(0, bold_item.len_chars());
        let segs = inline_format_segments(&bold_item, full, None, None).unwrap();
        assert!(inline_mark_active(&segs, "**"));
        let unbold = plan_inline_format_in(&bold_item, full, None, None, "**", false).unwrap();
        let mut out = bold_item;
        out.remove(unbold.replace.clone());
        out.insert(unbold.replace.start, &unbold.insert);
        assert_eq!(out.to_string(), "- item");
    }
}

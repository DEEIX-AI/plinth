//! 富文本选区语法补全、复制与智能粘贴内核。
//!
//! 本模块不依赖系统剪贴板 IO 或窗口状态，仅基于只读原文（[`Rope`]）、解析结构（[`Markdown`]）
//! 与当前选区计算：
//! - 粘贴处上下文（[`prose_spot`]）与智能改写（[`plan_paste_text`]、[`plan_paste_html`]）；
//! - 隐藏 Markdown 语法的选区扩展（[`operation_range`]）与跨行强调修复（[`plan_repair_emphasis`]）；
//! - 富文本/纯文本剪贴板复制载荷（[`plan_copy`]）。

use std::borrow::Cow;
use std::ops::Range;

use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_markdown::{
    self as markdown, Block, Markdown, cells, clipboard, enter, format, from_html::from_html,
    list_syntax, reveal,
};
use ropey::Rope;

use crate::context;
use crate::mapping::{is_image_url, is_url, leaf_at_or_before, line_text};

/// 生成富文本 HTML 剪贴板载荷的原文大小上限（字节）。
const HTML_BUDGET: usize = 512 * 1024;
/// 单行或跨行段落扫描隐藏标记的字节上限（避免超长单行拖慢交互）。
const SCAN_LIMIT: usize = 32 * 1024;

/// 粘贴处上下文：光标所在行中光标之前、之后的文字，以及上一行是否为空（或不存在）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteSpot {
    /// 光标之前本行内容。
    pub before: String,
    /// 光标之后本行内容。
    pub after: String,
    /// 上一行是否为空行（或当前就是首行）。
    pub blank_above: bool,
    /// 空白行是列表项内的说明段或显式硬换行，保留其容器前缀。
    pub item_paragraph: bool,
}

impl PasteSpot {
    /// 光标前只有容器前缀。硬换行后的引用没有分隔空行，仍要逐行续上。
    fn margin(&self) -> Option<&str> {
        if !self.after.trim().is_empty() {
            return None;
        }
        let (quote, indent) = enter::margins(&self.before);
        (self.item_paragraph || (quote > 0 && quote + indent == self.before.len()))
            .then_some(&self.before)
    }

    /// 在当前位置插入块级 Markdown（如表格、多块 HTML）时补足前后空行分隔。
    pub fn block(&self, text: &str, continue_after: bool) -> String {
        let lead = if !self.before.trim().is_empty() {
            "\n\n"
        } else if !self.blank_above {
            "\n"
        } else {
            ""
        };
        let text = text.trim_end_matches('\n');
        let tail = if continue_after || !self.after.trim().is_empty() {
            "\n\n"
        } else {
            ""
        };
        format!("{lead}{text}{tail}")
    }
}

/// 富文本复制规划产出的剪贴板载荷。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CopyPayload {
    /// 仅写入纯文本（例如显式复制 Markdown 源码、代码块内部或超长文本）。
    Plain(String),
    /// 同时写入 HTML 与纯文本，支持粘贴到富文本目标保留格式。
    Formatted {
        /// HTML 片段。
        html: String,
        /// 对应纯文本。
        plain: String,
    },
}

/// 计算光标处的正文粘贴上下文；光标位于行内代码、代码块、公式或 HTML 块中时返回 `None`。
pub fn prose_spot(
    rope: &Rope,
    selection: Selection,
    parsed: Option<&Markdown>,
    fresh: bool,
) -> Option<PasteSpot> {
    let from = selection.from().min(rope.len_chars());
    let (from_byte, line) = (rope.char_to_byte(from), rope.char_to_line(from));
    let start = rope.line_to_byte(line);
    let before = rope.byte_slice(start..from_byte).to_string();
    let fresh_non_prose = fresh
        && parsed
            .and_then(|p| leaf_at_or_before(p, from_byte))
            .is_some_and(|leaf| leaf.range.contains(&from_byte) && !leaf.prose);
    if fresh_non_prose || !context::cursor_context(rope, from, None).is_prose() {
        return None;
    }
    let to = selection.to().min(rope.len_chars());
    let end_line = rope.char_to_line(to);
    let end = rope.line_to_byte((end_line + 1).min(rope.len_lines()));
    let after = rope.byte_slice(rope.char_to_byte(to)..end).to_string();
    let blank_above = line == 0 || rope.line(line - 1).to_string().trim().is_empty();
    let item_paragraph = selection.is_empty()
        && !before.is_empty()
        && after.trim().is_empty()
        && before.trim_matches([' ', '\t', '>']).is_empty()
        && enter::item_paste_line(
            &before,
            crate::commands::lines_above(rope, line)
                .iter()
                .map(String::as_str),
        );
    Some(PasteSpot {
        item_paragraph,
        before,
        after,
        blank_above,
    })
}

/// 计算编辑或复制单选区时应一并覆盖的隐藏 Markdown 语法范围（字符偏移）。
///
/// 当选区完整覆盖某段隐藏标记的可见正文且该标记未因光标展开时，将其起止标记（及完整覆盖的
/// 列表前缀）一并纳入操作范围，避免编辑或删除后留下悬空残缺标记。
pub fn operation_range(
    rope: &Rope,
    selection: Selection,
    parsed: Option<&Markdown>,
    fresh: bool,
    revealed_at: Option<usize>,
) -> Range<usize> {
    if selection.is_empty() {
        return selection.range();
    }
    let options = parsed.map(|doc| doc.parse_options).unwrap_or_default();
    let parsed = parsed.filter(|_| fresh);
    let chars = rope.len_chars();
    let (from, to) = (
        rope.char_to_byte(selection.from().min(chars)),
        rope.char_to_byte(selection.to().min(chars)),
    );
    let (first, last) = (rope.byte_to_line(from), rope.byte_to_line(to));
    let (mut start, mut end) = (from, to);
    let mut paragraph = None;
    for line in std::iter::once(first).chain((last != first).then_some(last)) {
        let text = rope.line(line);
        if text.len_bytes() > SCAN_LIMIT {
            continue;
        }
        let base = rope.line_to_byte(line);
        let text = text.to_string();
        let text = text.trim_end_matches(['\r', '\n']);
        let part = from.saturating_sub(base)..(to - base).min(text.len());
        if part.is_empty() {
            continue;
        }
        let range = if let Some(parsed) = parsed {
            let Some(leaf) = [base + part.start, base + part.end - 1]
                .into_iter()
                .find_map(|at| {
                    leaf_at_or_before(parsed, at)
                        .filter(|leaf| leaf.prose && leaf.range.contains(&at))
                })
            else {
                continue;
            };
            leaf.range.clone()
        } else if last == first && context::block_context(rope, line).is_none() {
            base..base + text.len()
        } else {
            continue;
        };
        let multi_line =
            rope.byte_to_line(range.start) != rope.byte_to_line(range.end.saturating_sub(1));
        let relative_caret = |base: usize, len: usize| {
            revealed_at
                .and_then(|at| at.checked_sub(base))
                .filter(|&at| at <= len)
        };
        let mut expanded = if multi_line && range.len() <= SCAN_LIMIT {
            if paragraph != Some(range.start) {
                let source = Cow::<str>::from(rope.byte_slice(range.clone()));
                let selected =
                    from.saturating_sub(range.start)..(to - range.start).min(source.len());
                let expanded = reveal::include_hidden_paragraph_markers(
                    &source,
                    selected,
                    relative_caret(range.start, source.len()),
                    options,
                );
                start = start.min(range.start + expanded.start);
                end = end.max(range.start + expanded.end);
                paragraph = Some(range.start);
            }
            start.saturating_sub(base)..(end - base).min(text.len())
        } else {
            clipboard::include_hidden_markers(text, part, relative_caret(base, text.len()), options)
        };
        // 前缀后的空格可单独选中。解析落后时也不能把纯空白选区扩到列表标记。
        if let Some(list) = markdown::list_syntax::parse_list_line(text)
            && expanded.start <= list.editing_start()
            && !list.rest.trim().is_empty()
            && expanded.end >= text.trim_end().len()
        {
            expanded.start = expanded.start.min(list.marker_start);
        }
        start = start.min(base + expanded.start);
        end = end.max(base + expanded.end);
    }
    rope.byte_to_char(start)..rope.byte_to_char(end)
}

/// 单行选区经 [`operation_range`] 向左扩选后，键入或粘贴普通文本时保留原有的列表与任务前缀。
pub fn preserve_single_line_list_prefix(
    rope: &Rope,
    selection: Selection,
    mut range: Range<usize>,
    replace: &str,
) -> Range<usize> {
    if selection.is_empty() || replace.is_empty() || enter::list_prefix(replace).is_some() {
        return range;
    }
    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    let line = rope.char_to_line(from);
    if rope.char_to_line(to) != line {
        return range;
    }
    let text = line_text(rope, line);
    if let Some(list) = markdown::list_syntax::parse_list_line(&text) {
        let marker_end = rope.byte_to_char(rope.line_to_byte(line) + list.editing_start());
        if from >= marker_end && range.start < marker_end {
            range.start = marker_end.min(range.end);
        }
    }
    range
}

/// 规划 Markdown 单选区复制的剪贴板载荷；选区字节数超过 `max_copy_bytes` 时返回 `None`。
///
/// - `markdown` 为真、位于代码块/公式等字面块内或内容超限时，返回 [`CopyPayload::Plain`]；
/// - 否则同时生成纯文本与 HTML（[`CopyPayload::Formatted`]）。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn plan_copy(
    rope: &Rope,
    selection: Selection,
    parsed: Option<&Markdown>,
    fresh: bool,
    operation: Option<Range<usize>>,
    markdown: bool,
    max_copy_bytes: u64,
) -> Option<CopyPayload> {
    let options = parsed.map(|doc| doc.parse_options).unwrap_or_default();
    let parsed = parsed.filter(|_| fresh);
    let expanded = operation.clone().unwrap_or_else(|| selection.range());
    let chars = rope.len_chars();
    let (mut start, mut end) = (expanded.start.min(chars), expanded.end.min(chars));
    let line = rope.char_to_line(start);
    let end_line = rope.char_to_line(end);
    let from = rope.char_to_byte(start);
    let to = rope.char_to_byte(end);
    let literal_leaf = parsed
        .and_then(|md| leaf_at_or_before(md, from))
        .filter(|leaf| !leaf.prose && !leaf.table && from < leaf.range.end && to <= leaf.range.end);
    let literal = literal_leaf.is_some();

    let mut copied_run = None;
    if !literal && end_line == line && rope.line(line).len_bytes() <= SCAN_LIMIT {
        let offset = rope.line_to_byte(line);
        let source = rope.line(line).to_string();
        let range = rope.char_to_byte(start) - offset..rope.char_to_byte(end) - offset;
        let expanded = if operation.is_some() {
            range.clone()
        } else {
            clipboard::include_hidden_markers(&source, range.clone(), None, options)
        };
        if !markdown && expanded == range && (start..end) == selection.range() {
            copied_run = clipboard::formatted_run(&source, range, options);
        }
        start = rope.byte_to_char(offset + expanded.start);
        end = rope.byte_to_char(offset + expanded.end);
    } else if !literal && !markdown && end_line != line {
        let (a, b) = (rope.char_to_byte(start), rope.char_to_byte(end));
        let leaf_at = |at| {
            let leaf = leaf_at_or_before(parsed?, at)?;
            (leaf.prose && at <= leaf.range.end).then_some(&leaf.range)
        };
        let first = leaf_at(a).map_or(line, |r| rope.byte_to_line(r.start));
        let last = leaf_at(b).map_or(end_line, |r| rope.byte_to_line(r.end));
        let from = rope.line_to_byte(first);
        let to = rope.line_to_byte((last + 1).min(rope.len_lines()));
        if to - from <= HTML_BUDGET {
            let context = Cow::<str>::from(rope.byte_slice(from..to));
            copied_run = clipboard::formatted_range(&context, a - from..b - from, options);
        }
    }

    let copy_bytes = rope
        .char_to_byte(end)
        .saturating_sub(rope.char_to_byte(start)) as u64;
    if copy_bytes > max_copy_bytes {
        return None;
    }
    // 两阶段全选的第一步覆盖完整代码正文。只去掉容器前缀，保留行尾和代码自身的缩进。
    if let Some(leaf) = literal_leaf
        && let Some(md) = parsed
        && let Some(block) = md
            .ranges
            .partition_point(|range| range.start <= from)
            .checked_sub(1)
        && matches!(
            md.blocks.get(block),
            Some(Block::List(..) | Block::Quote(..))
        )
        && let Some(fence) = crate::mapping::fenced_lines(rope, leaf.range.clone())
        && matches!(rope.get_byte(leaf.range.start), Some(b'`' | b'~'))
        && !fence.content.is_empty()
        && start == rope.line_to_char(fence.content.start)
        && end == crate::mapping::line_end(rope, fence.content.end - 1)
        && let margin = crate::commands::fence_margin(rope, &fence)
        && !margin.is_empty()
    {
        let mut code = String::with_capacity(copy_bytes as usize);
        for row in rope.slice(start..end).lines() {
            let row = Cow::<str>::from(row);
            code.push_str(row.strip_prefix(&margin).unwrap_or(&row));
        }
        return Some(CopyPayload::Plain(code));
    }
    let source = rope.slice(start..end).to_string();
    if markdown || literal || source.len() > HTML_BUDGET {
        return Some(CopyPayload::Plain(source));
    }
    let (plain, html) =
        copied_run.unwrap_or_else(|| clipboard::formatted_with_options(&source, options));
    if plain.is_empty() {
        Some(CopyPayload::Plain(source))
    } else {
        Some(CopyPayload::Formatted { html, plain })
    }
}

/// 规划在正文中粘贴网址时的 Markdown 改写（选中文字变 `[文字](url)`，无选区图片网址变 `![](url)`）。
pub fn plan_paste_url(rope: &Rope, selection: Selection, content: &str) -> Option<String> {
    let url = content.trim();
    if !is_url(url) {
        return None;
    }
    let chars = rope.len_chars();
    let (from, to) = (selection.from().min(chars), selection.to().min(chars));
    let selected = rope.slice(from..to).to_string();
    let link = !selected.is_empty() && !selected.contains(['\n', '`']) && !is_url(selected.trim());
    let image = selected.is_empty() && is_image_url(url);
    if !link && !image {
        return None;
    }
    let text = if image { "" } else { selected.as_str() };
    Some(crate::paragraph::link(text, Some(url), image).0)
}

/// 规划在正文中粘贴制表符分隔内容（TSV）时的 GFM 表格改写。
pub fn plan_paste_tsv(
    selection: Selection,
    spot: &PasteSpot,
    content: &str,
    live: bool,
) -> Option<String> {
    if !selection.is_empty() || !content.contains('\t') {
        return None;
    }
    let table = cells::from_tsv(content)?;
    Some(spot.block(&table, live))
}

/// 统一规划在正文中粘贴纯文本时的智能改写（优先网址转链接/图片，其次 TSV 转表格）。
pub fn plan_paste_text(
    rope: &Rope,
    selection: Selection,
    spot: &PasteSpot,
    content: &str,
    live: bool,
) -> Option<String> {
    plan_paste_url(rope, selection, content)
        .or_else(|| plan_paste_tsv(selection, spot, content, live))
        .or_else(|| {
            if !live || !selection.is_empty() || !content.contains(['\r', '\n']) {
                return None;
            }
            if let Some(margin) = spot.margin() {
                return Some(paste_in_container(content, margin));
            }
            // 空项接收正文只使用一次原标记，续行按内容列缩进，任务框不计入列宽。
            let item = enter::parse(&spot.before);
            item.marker.as_ref()?;
            if !item.rest.is_empty() || !spot.after.trim().is_empty() {
                return None;
            }
            let margin = format!("{}{}", item.quote, enter::list_continuation(&item));
            Some(paste_in_container(content, &margin))
        })
}

/// 仅在独占空行且后面还有正文时补闭围栏。已有闭围栏时保留原文。
pub fn plan_paste_fence_opener(
    rope: &Rope,
    selection: Selection,
    spot: &PasteSpot,
    content: &str,
) -> Option<crate::EditPlan> {
    if !selection.is_empty()
        || !spot.before.is_empty()
        || !matches!(spot.after.as_str(), "\n" | "\r\n")
        || !content.starts_with(['`', '~'])
        || content.contains(['\r', '\n'])
    {
        return None;
    }
    let row = rope.try_char_to_line(selection.head).ok()?;
    let mut below = rope
        .lines_at(row + 1)
        .map(Cow::<str>::from)
        .skip_while(|line| line.trim().is_empty())
        .peekable();
    below.peek()?;
    let enter::Fence::Open { tail, .. } = enter::fence_lazy(content, "", below)? else {
        return None;
    };
    Some(crate::EditPlan {
        replace: selection.range(),
        insert: format!("{content}{tail}"),
        selection: Selection::point(selection.head + content.chars().count()),
        paste: true,
        slide: false,
    })
}

/// Planned replacement for pasting structured Markdown content (e.g., dedented lists).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastePlan {
    /// Bytes immediately before the caret on the current line to remove before inserting `text`.
    pub replace_before: usize,
    /// Normalized Markdown text to insert.
    pub text: String,
}

fn is_markdown_list_block(text: &str) -> bool {
    let mut lines = text
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty());
    let Some(first) = lines.next() else {
        return false;
    };
    let Some(first_parsed) = plinth_markdown::list_syntax::parse_list_line_no_quote(first) else {
        return false;
    };
    let base_indent = first_parsed.indent_cols;
    lines.all(|line| {
        let rest = line.trim_start_matches([' ', '\t']);
        let indent = plinth_markdown::list_syntax::indent_columns(&line[..line.len() - rest.len()]);
        indent > base_indent
            || plinth_markdown::list_syntax::parse_list_line_no_quote(rest).is_some()
    })
}

fn dedent_common_indent(text: &str) -> String {
    let min_indent = text
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let ws_len = l.bytes().take_while(|&b| b == b' ' || b == b'\t').count();
            plinth_markdown::list_syntax::indent_columns(&l[..ws_len])
        })
        .min()
        .unwrap_or(0);
    if min_indent == 0 {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    for segment in text.split_inclusive('\n') {
        let line = segment.strip_suffix('\n').unwrap_or(segment);
        if line.trim().is_empty() {
            out.push_str(line);
        } else {
            let (body, cr) = match line.strip_suffix('\r') {
                Some(b) => (b, "\r"),
                None => (line, ""),
            };
            out.push_str(&plinth_markdown::list_syntax::strip_columns(
                body, min_indent,
            ));
            out.push_str(cr);
        }
        if segment.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

/// The caret already follows the first margin. Leave EOL conversion to the editor.
pub(crate) fn continue_with_margin(text: &str, margin: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', &format!("\n{margin}"))
}

// 空行保留引用深度，但不写入段落缩进或行尾空格。围栏内仍使用逐字保留的版本。
fn paste_in_container(text: &str, margin: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = normalized.split('\n');
    let mut result = lines.next().unwrap_or_default().to_owned();
    for line in lines {
        result.push('\n');
        result.push_str(if line.is_empty() {
            margin.trim_end()
        } else {
            margin
        });
        result.push_str(line);
    }
    result
}

/// 空有序项接收列表时，沿用目标序号和分隔符。复选框属于粘贴内容，
/// 子项跟随父项标记的宽度变化，不把嵌套序号当成同级序号。
fn ordered_paste(target: &list_syntax::ParsedListLine<'_>, text: &str) -> Option<String> {
    use std::fmt::Write;
    let mut number = target.number()?;
    let delimiter = char::from(target.delimiter_byte());
    let mut result = String::new();
    let mut columns = None;
    for (i, line) in text.split('\n').enumerate() {
        let line = line.trim_end_matches('\r');
        if i > 0 {
            result.push('\n');
        }
        if line.trim().is_empty() {
            result.push_str(line);
        } else if line.starts_with([' ', '\t']) {
            let (old, new) = columns?;
            if enter::margin_columns(line).1 < old {
                return None;
            }
            result.push_str(&" ".repeat(new));
            result.push_str(&list_syntax::strip_columns(line, old));
        } else {
            let marker = list_syntax::parse_list_line_no_quote(line)?;
            if number > 999_999_999 {
                return None;
            }
            let start = result.len();
            write!(result, "{number}{delimiter}").ok()?;
            result.push_str(&line[marker.bullet.len()..]);
            let new = list_syntax::parse_list_line_no_quote(&result[start..])?;
            columns = Some((marker.content_col(), new.content_col()));
            number += 1;
        }
    }
    Some(result)
}

/// Preserve relative nesting at the insertion point, stripping only clipboard indentation.
pub fn plan_paste_list(selection: Selection, spot: &PasteSpot, content: &str) -> Option<PastePlan> {
    if !selection.is_empty() || !spot.after.trim().is_empty() || !is_markdown_list_block(content) {
        return None;
    }
    let normalized = dedent_common_indent(content);
    if let Some(margin) = spot.margin() {
        return Some(PastePlan {
            replace_before: 0,
            text: paste_in_container(&normalized, margin),
        });
    }
    if let Some(marker) = list_syntax::parse_list_line(&spot.before)
        && marker.rest.trim().is_empty()
    {
        let margin = &spot.before[..marker.marker_start];
        let body = ordered_paste(&marker, &normalized).unwrap_or(normalized);
        return Some(PastePlan {
            replace_before: spot.before.len() - marker.marker_start,
            text: paste_in_container(&body, margin),
        });
    }
    if spot.before.trim().is_empty() && !spot.before.is_empty() {
        let needs_leading_newline = !spot.blank_above && !normalized.starts_with('\n');
        let text = if needs_leading_newline {
            format!("\n{normalized}")
        } else {
            normalized
        };
        return Some(PastePlan {
            replace_before: spot.before.len(),
            text,
        });
    }
    if spot.before.is_empty() && normalized != content {
        return Some(PastePlan {
            replace_before: 0,
            text: normalized,
        });
    }
    None
}

/// 规划在正文中粘贴剪贴板 HTML 时的 Markdown 转换与块级分隔。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn plan_paste_html(
    spot: &PasteSpot,
    html: &str,
    has_plain: bool,
    live: bool,
) -> Option<String> {
    plan_paste_html_action(spot, html, has_plain, live).map(|plan| plan.text)
}

/// Plan pasting clipboard HTML, including stripping residual leading whitespace on blank continuation
/// lines before block/list inserts.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub fn plan_paste_html_action(
    spot: &PasteSpot,
    html: &str,
    has_plain: bool,
    live: bool,
) -> Option<PastePlan> {
    let converted = from_html(html);
    let body = converted.text.trim_end();
    if body.is_empty() || (!converted.rich && has_plain) {
        return None;
    }
    let first_line = body.lines().next().unwrap_or("");
    let starts_block = ["#", "> ", "|", "```", "---", "!["]
        .iter()
        .any(|p| body.starts_with(p))
        || plinth_markdown::list_syntax::parse_list_line_no_quote(first_line).is_some();
    if !body.contains('\n') && !starts_block {
        return Some(PastePlan {
            replace_before: 0,
            text: body.to_owned(),
        });
    }
    let end_in_prose = live
        && spot.after.trim().is_empty()
        && body
            .lines()
            .next_back()
            .is_some_and(|line| line.starts_with('|') && line.ends_with('|'))
        && matches!(markdown::parse(body).blocks.last(), Some(Block::Table(..)));
    if let Some(plan) = plan_paste_list(Selection::point(0), spot, body) {
        return Some(plan);
    }
    Some(PastePlan {
        replace_before: 0,
        text: spot.block(&converted.text, end_in_prose),
    })
}

/// 跨行（或插入含换行的内容）替换/删除选区时，修复两端未被完全覆盖的简单强调标记
/// （`*` / `**` / `~~`），避免留下残缺语法。
pub fn plan_repair_emphasis(
    rope: &Rope,
    selection: Selection,
    range: Range<usize>,
    replace: &str,
    prose_at: impl Fn(usize) -> Option<bool>,
) -> Option<Transaction> {
    let (a, b, inserted, caret) = compute_emphasis_repair(rope, range, replace, prose_at)?;
    let start_char = rope.byte_to_char(a);
    Some(Transaction::new(
        vec![Change {
            start: start_char,
            removed: rope.byte_slice(a..b).to_string(),
            inserted,
        }],
        selection,
        Selection::point(start_char + caret),
        EditKind::Other,
    ))
}

/// 规划跨结构选区替换/删除事务：
/// - 必要时配平两端未完全覆盖的强调标记（`*` / `**` / `~~`）；
/// - 涉及有序列表增删或跨块合并时，单步原子重编后继同层有序列表编号。
pub fn plan_selection_replace(
    rope: &Rope,
    selection: Selection,
    range: Range<usize>,
    replace: &str,
    prose_at: impl Fn(usize) -> Option<bool>,
) -> Option<Transaction> {
    let repaired = compute_emphasis_repair(rope, range.clone(), replace, prose_at);
    let did_repair = repaired.is_some();
    let (a_byte, mut b_byte, mut inserted, caret_chars) = repaired.unwrap_or_else(|| {
        let a = rope.char_to_byte(range.start);
        let b = rope.char_to_byte(range.end);
        (a, b, replace.to_owned(), replace.chars().count())
    });

    let renumbers = selection_renumber_changes(rope, a_byte, b_byte, &inserted);
    let did_renumber = !renumbers.is_empty();
    if !did_repair && !did_renumber {
        return None;
    }
    if did_renumber {
        let mut end_byte = b_byte;
        for (from, to, replacement) in renumbers {
            if from < end_byte {
                continue;
            }
            inserted.push_str(&rope.byte_slice(end_byte..from).to_string());
            inserted.push_str(&replacement);
            end_byte = to;
        }
        b_byte = end_byte;
    }

    let start_char = rope.byte_to_char(a_byte);
    Some(Transaction::new(
        vec![Change {
            start: start_char,
            removed: rope.byte_slice(a_byte..b_byte).to_string(),
            inserted,
        }],
        selection,
        Selection::point(start_char + caret_chars),
        EditKind::Other,
    ))
}

fn compute_emphasis_repair(
    rope: &Rope,
    range: Range<usize>,
    replace: &str,
    prose_at: impl Fn(usize) -> Option<bool>,
) -> Option<(usize, usize, String, usize)> {
    let (first, last) = (rope.char_to_line(range.start), rope.char_to_line(range.end));
    let multiline = replace.contains(['\n', '\r']);
    if (first == last && !multiline)
        || rope
            .line(first)
            .len_bytes()
            .max(rope.line(last).len_bytes())
            > SCAN_LIMIT
    {
        return None;
    }
    let (mut a, mut b) = (rope.char_to_byte(range.start), rope.char_to_byte(range.end));
    let (left, right) = (rope.line_to_byte(first), rope.line_to_byte(last));
    let (before, after) = (rope.line(first).to_string(), rope.line(last).to_string());
    let start = (prose_at(a) == Some(true))
        .then(|| format::emphasis_boundary(&before, a - left))
        .flatten();
    let end = (prose_at(b) == Some(true))
        .then(|| format::emphasis_boundary(&after, b - right))
        .flatten();
    if start.is_none() && end.is_none() {
        return None;
    }
    if !multiline
        && let (Some((_, l)), Some((_, r))) = (&start, &end)
        && l == r
    {
        return None;
    }
    let mut inserted = String::new();
    if let Some((span, mark)) = start {
        let body = &before[span.start + mark.len()..a - left];
        let kept = body.trim_end();
        if kept.is_empty() {
            a = left + span.start;
        } else {
            a -= body.len() - kept.len();
            inserted.push_str(mark);
        }
        inserted.push_str(&body[kept.len()..]);
    }
    inserted.push_str(replace);
    let caret = inserted.chars().count();
    if let Some((span, mark)) = end {
        let body = &after[b - right..span.end - mark.len()];
        let kept = body.trim_start();
        inserted.push_str(&body[..body.len() - kept.len()]);
        if kept.is_empty() {
            b = right + span.end;
        } else {
            b += body.len() - kept.len();
            inserted.push_str(mark);
        }
    }
    Some((a, b, inserted, caret))
}

fn quote_depth(quote: &str) -> usize {
    quote.bytes().filter(|&b| b == b'>').count()
}

fn line_quote_indent(line: &str) -> (usize, usize) {
    let (quote_len, indent_cols) = enter::margin_columns(line);
    (quote_depth(&line[..quote_len]), indent_cols)
}

fn is_ordered_line(line: &str) -> bool {
    enter::list_prefix(line).is_some_and(|prefix| {
        line.as_bytes()
            .get(prefix.start)
            .is_some_and(u8::is_ascii_digit)
    })
}

fn first_ordered_target(lines: &[String]) -> Option<(usize, usize)> {
    let first = lines.iter().find(|l| !l.trim().is_empty())?;
    is_ordered_line(first).then(|| line_quote_indent(first))
}

fn ordered_line_anchor(
    rope: &Rope,
    first_line: usize,
    last_line: usize,
    b_byte: usize,
    below: &[String],
) -> Vec<enter::NumberingEdit> {
    let Some((target_depth, target_cols)) = first_ordered_target(below) else {
        return Vec::new();
    };
    let top = first_line.saturating_sub(200);
    for line in (top..first_line).rev() {
        let raw = line_text(rope, line);
        if raw.trim().is_empty() {
            continue;
        }
        let (depth, cols) = line_quote_indent(&raw);
        if depth != target_depth {
            break;
        }
        if enter::list_prefix(&raw).is_some() {
            if cols < target_cols {
                break;
            }
            if cols == target_cols {
                if is_ordered_line(&raw) {
                    return enter::renumber(&raw, below.iter().map(String::as_str));
                }
                break;
            }
        } else if cols <= target_cols {
            break;
        }
    }

    let removed_end = if b_byte == rope.line_to_byte(last_line) {
        last_line
    } else {
        (last_line + 1).min(rope.len_lines())
    };
    for line in first_line..removed_end {
        let raw = line_text(rope, line);
        if is_ordered_line(&raw) && line_quote_indent(&raw) == (target_depth, target_cols) {
            return enter::renumber_after_removal(&raw, below.iter().map(String::as_str));
        }
    }
    Vec::new()
}

fn selection_renumber_changes(
    rope: &Rope,
    a_byte: usize,
    b_byte: usize,
    inserted: &str,
) -> Vec<(usize, usize, String)> {
    const MAX_BELOW: usize = 500;
    let first_line = rope.byte_to_line(a_byte);
    let last_line = rope.byte_to_line(b_byte);
    let first_raw = line_text(rope, first_line);
    if first_line == last_line && !inserted.contains(['\n', '\r']) && !is_ordered_line(&first_raw) {
        return Vec::new();
    }

    let prefix = rope
        .byte_slice(rope.line_to_byte(first_line)..a_byte)
        .to_string();
    let last_start = rope.line_to_byte(last_line);
    let last_raw = line_text(rope, last_line);
    let suffix = &last_raw[(b_byte - last_start).min(last_raw.len())..];
    let suffix_standalone =
        prefix.is_empty() && (inserted.is_empty() || inserted.ends_with(['\n', '\r']));

    let mut below: Vec<String> = Vec::new();
    if suffix_standalone {
        below.push(suffix.to_owned());
    }
    let tail_start = last_line + 1;
    let tail_end = (tail_start + MAX_BELOW).min(rope.len_lines());
    for line in tail_start..tail_end {
        below.push(line_text(rope, line));
    }

    // 空项接收整棵子树时，最后一行可能是子项、代码或引用空行。
    // 只从替换进来的最后一个同层项继续编号，不能沿用子项的序号。
    let replaced_level = list_syntax::parse_list_line(&first_raw)
        .filter(|m| {
            first_line == last_line
                && m.is_ordered()
                && m.rest.is_empty()
                && prefix.len() == m.marker_start
                && suffix.is_empty()
        })
        .and_then(|_| enter::list_level(&first_raw));
    let merged;
    let edited = if suffix_standalone {
        inserted
    } else {
        merged = format!("{prefix}{inserted}{suffix}");
        &merged
    };
    let anchor = edited.lines().rfind(|line| {
        !line.trim().is_empty()
            && replaced_level.is_none_or(|level| enter::list_level(line) == Some(level))
    });
    let raw_changes = match anchor {
        Some(line) if is_ordered_line(line) => {
            enter::renumber(line, below.iter().map(String::as_str))
        }
        Some(_) => Vec::new(),
        None => ordered_line_anchor(rope, first_line, last_line, b_byte, &below),
    };

    raw_changes
        .into_iter()
        .map(|(i, span, replacement)| {
            let line_base = if suffix_standalone {
                if i == 0 {
                    b_byte
                } else {
                    rope.line_to_byte(last_line + i)
                }
            } else {
                rope.line_to_byte(last_line + 1 + i)
            };
            (line_base + span.start, line_base + span.end, replacement)
        })
        .collect()
}

/// 转义纯文本中的 Markdown 语法控制字符（供「粘贴为纯文本」保持字面排版）。
pub fn escape_markdown_plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for segment in text.split_inclusive('\n') {
        let (raw_line, nl) = match segment.strip_suffix("\r\n") {
            Some(line) => (line, "\r\n"),
            None => match segment.strip_suffix('\n') {
                Some(line) => (line, "\n"),
                None => (segment, ""),
            },
        };
        out.push_str(&escape_markdown_line(raw_line));
        out.push_str(nl);
    }
    out
}

fn escape_markdown_line(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let indent = chars.iter().take_while(|&&c| c == ' ').count();
    let mut ordered_sep = None;
    let mut block_marker_at = None;
    if indent <= 3 && indent < chars.len() {
        let first = chars[indent];
        let is_bullet = matches!(first, '-' | '+') && chars.get(indent + 1) == Some(&' ');
        let is_dash_rule = first == '-'
            && chars[indent..].iter().filter(|&&c| c == '-').count() >= 3
            && chars[indent..].iter().all(|&c| c == '-' || c == ' ');
        if matches!(first, '#' | '>') || is_bullet || is_dash_rule {
            block_marker_at = Some(indent);
        } else {
            let digits = chars[indent..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            if (1..=9).contains(&digits)
                && matches!(chars.get(indent + digits), Some('.' | ')'))
                && chars.get(indent + digits + 1) == Some(&' ')
            {
                ordered_sep = Some(indent + digits);
            }
        }
    }
    let mut out = String::with_capacity(line.len() + 8);
    for (i, &c) in chars.iter().enumerate() {
        // Backslash-escaped brackets form a display-math delimiter on reopen.
        if matches!(c, '[' | ']') {
            out.push_str(if c == '[' { "&#91;" } else { "&#93;" });
            continue;
        }
        let inside_word = |k: Option<&char>| k.is_some_and(|ch| ch.is_alphanumeric());
        let underscore = c == '_'
            && !(inside_word(i.checked_sub(1).and_then(|k| chars.get(k)))
                && inside_word(chars.get(i + 1)));
        let inline_escape = matches!(c, '\\' | '*' | '`' | '<' | '~' | '$') || underscore;
        let start_escape = block_marker_at == Some(i) || ordered_sep == Some(i);
        if inline_escape || start_escape {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_list_selection_preserves_unselected_spaces_and_marker() {
        for marker in ["- ", "12. ", "- [x] "] {
            for suffix in ["  ", "  甲"] {
                let text = format!("{marker}{suffix}");
                let rope = Rope::from_str(&text);
                let parsed = markdown::parse(&text);
                let end = rope.len_chars();
                for fresh in [true, false] {
                    let select = |start| {
                        let sel = Selection::new(end, start);
                        let range = operation_range(&rope, sel, Some(&parsed), fresh, None);
                        let replace =
                            preserve_single_line_list_prefix(&rope, sel, range.clone(), "乙");
                        assert_eq!(replace, start..end, "{text:?} fresh={fresh}");
                        range
                    };
                    assert_eq!(select(end - 1), end - 1..end);
                    let full = select(marker.len());
                    assert_eq!(full.start, if suffix == "  " { marker.len() } else { 0 });
                }
            }
        }
    }

    #[test]
    fn operation_range_expands_single_line_markers_when_parse_is_stale() {
        let text = "前 **粗** `代码` ==高亮== $x+y$\n\n```rust\n**not_prose**\n```\n";
        let rope = Rope::from_str(text);
        let span_of = |needle: &str| {
            let s = rope.byte_to_char(text.find(needle).unwrap());
            let e = rope.byte_to_char(text.find(needle).unwrap() + needle.len());
            Selection::new(s, e)
        };
        assert_eq!(
            rope.slice(operation_range(&rope, span_of("粗"), None, false, None))
                .to_string(),
            "**粗**"
        );
        assert_eq!(
            rope.slice(operation_range(&rope, span_of("代码"), None, false, None))
                .to_string(),
            "`代码`"
        );
        assert_eq!(
            rope.slice(operation_range(&rope, span_of("高亮"), None, false, None))
                .to_string(),
            "==高亮=="
        );
        assert_eq!(
            rope.slice(operation_range(&rope, span_of("x+y"), None, false, None))
                .to_string(),
            "$x+y$"
        );
        // 代码块内部即便 fresh == false 也不得展开成 Markdown 标记。
        assert_eq!(
            rope.slice(operation_range(
                &rope,
                span_of("not_prose"),
                None,
                false,
                None
            ))
            .to_string(),
            "not_prose"
        );
    }

    #[test]
    fn script_selection_copies_and_edits_the_same_source_as_preview() {
        let text = "x^2^ H~2~O";
        let rope = Rope::from_str(text);
        let parsed = markdown::parse(text);
        let selection = Selection::new(2, 3);
        let full = Selection::new(0, rope.len_chars());
        assert_eq!(
            operation_range(&rope, selection, Some(&parsed), true, None),
            1..4
        );
        assert_eq!(
            operation_range(&rope, selection, Some(&parsed), true, Some(2)),
            2..3
        );
        assert_eq!(
            plan_copy(&rope, selection, Some(&parsed), true, None, true, 1024),
            Some(CopyPayload::Plain("^2^".into()))
        );
        let copy = |sel, doc| plan_copy(&rope, sel, Some(doc), true, None, false, 1024).unwrap();
        let CopyPayload::Formatted { html, plain } = copy(full, &parsed) else {
            panic!()
        };
        assert_eq!(plain, "x2 H2O");
        assert!(html.contains("x<sup>2</sup> H<sub>2</sub>O"), "{html}");
        let off = markdown::parse_with_options(
            text,
            markdown::ParseOptions {
                super_sub: false,
                ..Default::default()
            },
        );
        assert_eq!(
            operation_range(&rope, selection, Some(&off), true, None),
            2..3
        );
        let CopyPayload::Formatted { plain, .. } = copy(full, &off) else {
            panic!()
        };
        assert_eq!(plain, text);
    }

    #[test]
    fn plan_copy_generates_formatted_html_for_prose_and_plain_for_code_or_markdown() {
        let text = "前 **加粗** 后\n\n```rust\nlet a = 1;\n```\n";
        let rope = Rope::from_str(text);
        let parsed = markdown::parse(text);

        let bold_start = rope.byte_to_char(text.find("加粗").unwrap());
        let bold_end = rope.byte_to_char(text.find("加粗").unwrap() + "加粗".len());
        let sel = Selection::new(bold_start, bold_end);

        let formatted = plan_copy(&rope, sel, Some(&parsed), true, None, false, 1024)
            .expect("应生成富文本复制载荷");
        match formatted {
            CopyPayload::Formatted { html, plain } => {
                assert_eq!(plain, "加粗");
                assert!(html.contains("<strong>加粗</strong>"), "{html}");
            }
            CopyPayload::Plain(p) => panic!("期望 Formatted，实际 Plain({p:?})"),
        }

        let as_md = plan_copy(&rope, sel, Some(&parsed), true, None, true, 1024)
            .expect("复制为 Markdown 应保留源码标记");
        assert_eq!(as_md, CopyPayload::Plain("**加粗**".to_owned()));

        let code_start = rope.byte_to_char(text.find("let a").unwrap());
        let code_end = code_start + 5;
        let code_copy = plan_copy(
            &rope,
            Selection::new(code_start, code_end),
            Some(&parsed),
            true,
            None,
            false,
            1024,
        );
        assert_eq!(code_copy, Some(CopyPayload::Plain("let a".to_owned())));
    }

    #[test]
    fn smart_paste_rewrites_url_tsv_and_html() {
        let rope = Rope::from_str("点击这里");
        let spot = PasteSpot {
            item_paragraph: false,
            before: String::new(),
            after: String::new(),
            blank_above: true,
        };
        assert_eq!(
            plan_paste_text(
                &rope,
                Selection::new(0, 4),
                &spot,
                "https://example.com",
                true
            ),
            Some("[点击这里](https://example.com)".to_owned())
        );
        assert_eq!(
            plan_paste_text(
                &rope,
                Selection::point(4),
                &spot,
                "https://example.com/a.png",
                true
            ),
            Some("![](https://example.com/a.png)".to_owned())
        );
        let table = plan_paste_text(&rope, Selection::point(0), &spot, "A\tB\n1\t2", true)
            .expect("TSV 应转为 Markdown 表格");
        assert!(table.contains("| A | B |"));

        let html = plan_paste_html(&spot, "<strong>重点</strong>", true, true);
        assert_eq!(html.as_deref(), Some("**重点**"));
    }

    #[test]
    fn paste_list_dedents_mixed_tabs_and_spaces_by_columns() {
        let spot = PasteSpot {
            item_paragraph: false,
            before: String::new(),
            after: String::new(),
            blank_above: true,
        };
        let plan = plan_paste_list(Selection::point(0), &spot, "\t- a\n      - b")
            .expect("should normalize indented mixed-tab list");
        assert_eq!(plan.text, "- a\n  - b");
    }

    #[test]
    fn paste_html_does_not_treat_leading_dot_as_ordered_list() {
        let spot = PasteSpot {
            item_paragraph: false,
            before: "前缀 ".to_owned(),
            after: String::new(),
            blank_above: false,
        };
        let plan = plan_paste_html_action(&spot, "<p>. foo</p>", false, true)
            .expect("should return inline text");
        assert_eq!(plan.text, ". foo");
    }
}

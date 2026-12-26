//! Pure-text Markdown block & list-item scanning, extraction, atomic drag-reorder, and deletion.
//!
//! All transformations operate directly on UTF-8 source bytes and return minimal atomic byte diff
//! spans so undo/redo remains single-step and the `Rope` stays pure Markdown.

use std::cmp::Reverse;
use std::ops::Range;

use super::{
    Block, Markdown,
    list_syntax::{
        ListMarkerKind, ParsedListLine, indent_columns as indent_cols,
        parse_list_line_allow_bare_no_quote, parse_list_line_no_quote,
    },
};

mod numbering;
use numbering::renumber_ordered_lists;

mod guard;
pub use guard::{GuardOptions, close_fence_before_paragraph, guard_splice};

/// List marker syntax carried by a list item unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListMarker {
    /// Unordered bullet (`-`, `*`, or `+`).
    Bullet(char),
    /// Ordered marker with delimiter (`.` or `)`).
    Ordered(char),
    /// Task item with bullet char (`-`, `*`, or `+`) and check state.
    Task {
        /// Leading bullet character (`-`, `*`, or `+`).
        bullet: char,
        /// Whether the checkbox is currently checked (`[x]`).
        checked: bool,
    },
    /// Ordered task item (e.g. `1. [x]`) with delimiter (`.` or `)`) and check state.
    OrderedTask {
        /// Delimiter character (`.` or `)`).
        delimiter: char,
        /// Whether the checkbox is currently checked (`[x]`).
        checked: bool,
    },
}

/// Kind of structural unit surfaced to the left-gutter block handle and selection model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockUnitKind {
    /// Top-level block (paragraph, heading, quote/callout, code block, table, math, rule, etc.).
    TopBlock,
    /// Individual list item (including its nested child subtree), with column indent & marker.
    ListItem {
        /// Leading indentation width in columns (tabs expanded to 4-column tab stops).
        indent: usize,
        /// Marker syntax at the start of the item's first line.
        marker: ListMarker,
    },
}

/// One structural block or list-item unit mapped cleanly to UTF-8 line boundaries in `source`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockUnit {
    /// Index of the owning top-level block in [`Markdown::blocks`].
    pub block_index: usize,
    /// Byte range `[line_start .. trimmed_line_end]` (without trailing line ending).
    pub range: Range<usize>,
    /// Structural kind (`TopBlock` vs `ListItem`).
    pub kind: BlockUnitKind,
    /// List nesting depth (`0` for top-level blocks and outermost list items).
    pub list_depth: usize,
}

/// Complete top-level Markdown heading section spanning until the next same-or-higher heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadingSection {
    /// Block index of the opening [`Block::Heading`].
    pub heading_block: usize,
    /// Heading level (`1..=6`).
    pub level: u8,
    /// Exclusive block index where this section ends (before the next `<= level` heading or footnotes).
    pub end_block: usize,
    /// Number of top-level blocks in this section (`>= 1`).
    pub block_count: usize,
    /// Contiguous UTF-8 byte range `[line_start .. trimmed_line_end]` covering the full section.
    pub range: Range<usize>,
}

/// Number of top-level body blocks excluding synthetic footnotes appended by `finish()`.
pub fn main_body_block_count(parsed: &Markdown) -> usize {
    let mut len = parsed.blocks.len().min(parsed.ranges.len());
    let mut had_footnote = false;
    while len > 0 && matches!(parsed.blocks[len - 1], Block::Footnote(..)) {
        len -= 1;
        had_footnote = true;
    }
    if had_footnote
        && len > 0
        && matches!(parsed.blocks[len - 1], Block::Rule(None))
        && parsed.ranges[len - 1].is_empty()
    {
        len -= 1;
    }
    len
}

/// Return `(level, end_block)` for the top-level heading section starting at `block_index`.
pub fn heading_section_blocks(parsed: &Markdown, block_index: usize) -> Option<(u8, usize)> {
    let main_len = main_body_block_count(parsed);
    if (parsed.properties.is_some() && block_index == 0) || block_index >= main_len {
        return None;
    }
    let Block::Heading(level, _) = parsed.blocks[block_index] else {
        return None;
    };
    let mut end_block = block_index + 1;
    while end_block < main_len {
        if let Block::Heading(next_level, _) = parsed.blocks[end_block]
            && next_level <= level
        {
            break;
        }
        end_block += 1;
    }
    Some((level, end_block))
}

/// Compute the full section owned by top-level heading block `block_index`.
pub fn heading_section(
    source: &str,
    parsed: &Markdown,
    block_index: usize,
) -> Option<HeadingSection> {
    let (level, end_block) = heading_section_blocks(parsed, block_index)?;
    let heading_range = &parsed.ranges[block_index];
    if heading_range.is_empty() || heading_range.start > source.len() {
        return None;
    }
    let start = line_start(source, heading_range.start);
    let raw_end = parsed.ranges[block_index..end_block]
        .iter()
        .filter(|r| !r.is_empty())
        .map(|r| r.end)
        .max()?;
    let end = trim_end_eol(source, raw_end.min(source.len()));
    (start < end).then_some(HeadingSection {
        heading_block: block_index,
        level,
        end_block,
        block_count: end_block - block_index,
        range: start..end,
    })
}

/// Return all top-level heading sections in document order.
pub fn heading_sections(source: &str, parsed: &Markdown) -> Vec<HeadingSection> {
    let main_len = main_body_block_count(parsed);
    let start = usize::from(parsed.properties.is_some());
    (start..main_len)
        .filter_map(|i| heading_section(source, parsed, i))
        .collect()
}

/// Compute stable heading fold keys `(block_index, level, key)` in document order.
pub fn heading_fold_keys(parsed: &Markdown) -> Vec<(usize, u8, String)> {
    let main_len = main_body_block_count(parsed);
    let start = usize::from(parsed.properties.is_some());
    let mut counts: std::collections::HashMap<(u8, &str), usize> = std::collections::HashMap::new();
    let mut out = Vec::new();
    for i in start..main_len {
        let Block::Heading(level, inline) = &parsed.blocks[i] else {
            continue;
        };
        let title = inline.text.trim();
        let entry = counts.entry((*level, title)).or_insert(0);
        let occ = *entry;
        *entry += 1;
        out.push((i, *level, format!("h{level}:{occ}:{title}")));
    }
    out
}

/// Return the stable fold key for heading `block_index`, if any.
pub fn heading_fold_key(parsed: &Markdown, block_index: usize) -> Option<String> {
    let main_len = main_body_block_count(parsed);
    let start = usize::from(parsed.properties.is_some());
    if block_index < start || block_index >= main_len {
        return None;
    }
    let Block::Heading(target_level, target_inline) = &parsed.blocks[block_index] else {
        return None;
    };
    let target_title = target_inline.text.trim();
    let mut occ = 0usize;
    for i in start..block_index {
        if let Block::Heading(level, inline) = &parsed.blocks[i]
            && *level == *target_level
            && inline.text.trim() == target_title
        {
            occ += 1;
        }
    }
    Some(format!("h{target_level}:{occ}:{target_title}"))
}

/// Compute a per-block hidden mask from folded heading keys (empty when nothing is hidden).
pub fn hidden_blocks_for_folds(
    parsed: &Markdown,
    folded: &std::collections::HashSet<String>,
) -> Vec<bool> {
    use std::fmt::Write as _;

    if folded.is_empty() {
        return Vec::new();
    }
    let main_len = main_body_block_count(parsed);
    if main_len == 0 {
        return Vec::new();
    }
    let start = usize::from(parsed.properties.is_some());
    let mut counts: std::collections::HashMap<(u8, &str), usize> = std::collections::HashMap::new();
    let mut key_buf = String::new();
    let mut hidden = vec![false; parsed.blocks.len()];
    let mut collapsed_level: Option<u8> = None;
    let mut any_hidden = false;

    for (i, slot) in hidden.iter_mut().enumerate().take(main_len).skip(start) {
        if let Block::Heading(level, inline) = &parsed.blocks[i] {
            let title = inline.text.trim();
            let entry = counts.entry((*level, title)).or_insert(0);
            let occ = *entry;
            *entry += 1;
            if collapsed_level.is_some_and(|cl| *level <= cl) {
                collapsed_level = None;
            }
            if collapsed_level.is_some() {
                *slot = true;
                any_hidden = true;
                continue;
            }
            key_buf.clear();
            let _ = write!(&mut key_buf, "h{level}:{occ}:{title}");
            if folded.contains(key_buf.as_str()) {
                let has_body = (i + 1..main_len).next().is_some_and(|next| {
                    !matches!(parsed.blocks[next], Block::Heading(next_level, _) if next_level <= *level)
                });
                if has_body {
                    collapsed_level = Some(*level);
                }
            }
        } else if collapsed_level.is_some() {
            *slot = true;
            any_hidden = true;
        }
    }

    if any_hidden { hidden } else { Vec::new() }
}

/// Exact insertion boundary and surrounding list context for an atomic block/list-item move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropTarget {
    /// Target byte offset in `source` (start of line or end of final block line).
    pub insert_at: usize,
    /// Target list indentation and marker to adopt when dropping inside a list.
    pub list_context: Option<(usize, ListMarker)>,
}

/// Scan [`BlockUnit`] items for a single top-level block using only the UTF-8 line slice covering it.
///
/// `slice` starts at `slice_base` in the full document and must cover `block_range` including the
/// start of its opening line.
pub fn scan_block_units(
    slice: &str,
    slice_base: usize,
    block_index: usize,
    block: &Block,
    block_range: &Range<usize>,
) -> Vec<BlockUnit> {
    if block_range.is_empty()
        || block_range.start < slice_base
        || block_range.end > slice_base + slice.len()
    {
        return Vec::new();
    }
    let rel_start = line_start(slice, block_range.start - slice_base);
    let rel_end = trim_end_eol(slice, (block_range.end - slice_base).max(rel_start));
    if rel_start >= rel_end {
        return Vec::new();
    }
    if let Block::List(_, entries) = block {
        let mut items = scan_list_items(
            slice,
            block_index,
            rel_start..rel_end,
            block_range.start - slice_base,
            entries,
        );
        for item in &mut items {
            item.range.start += slice_base;
            item.range.end += slice_base;
        }
        if !items.is_empty() {
            return items;
        }
    }
    vec![BlockUnit {
        block_index,
        range: (slice_base + rel_start)..(slice_base + rel_end),
        kind: BlockUnitKind::TopBlock,
        list_depth: 0,
    }]
}

/// Scan visible body [`BlockUnit`] items in document order from `source` and `parsed`.
pub fn scan_units(source: &str, parsed: &Markdown) -> Vec<BlockUnit> {
    let mut out = Vec::new();
    let skip_first = parsed.properties.is_some();
    for (block_index, (block, range)) in parsed.blocks.iter().zip(&parsed.ranges).enumerate() {
        if skip_first && block_index == 0 {
            continue;
        }
        out.extend(scan_block_units(source, 0, block_index, block, range));
    }
    out
}

/// Sort byte ranges and strip nested child ranges already contained within a selected parent.
pub fn normalize_ranges(ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut sorted: Vec<Range<usize>> =
        ranges.iter().filter(|r| r.start < r.end).cloned().collect();
    sorted.sort_by_key(|r| (r.start, Reverse(r.end)));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(sorted.len());
    for r in sorted {
        if out.last().is_some_and(|prev| r.start < prev.end) {
            // Contained or overlapping inside previously retained parent/earlier span.
            continue;
        }
        out.push(r);
    }
    out
}

/// Join raw Markdown for the selected units, preserving tight list newlines and block blank lines.
pub fn extract_units_markdown(source: &str, ranges: &[Range<usize>]) -> String {
    let norm = normalize_ranges(ranges);
    if norm.is_empty() {
        return String::new();
    }
    let eol = if source
        .find('\n')
        .is_some_and(|byte| source[..byte].ends_with('\r'))
    {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::new();
    for (idx, r) in norm.iter().enumerate() {
        let end = r.end.min(source.len());
        let start = r.start.min(end);
        let chunk = &source[start..end];
        if idx > 0 {
            let prev_end = norm[idx - 1].end.min(start);
            let between = &source[prev_end..start];
            let tight = is_list_line(first_line(chunk))
                && is_list_line(last_line(&source[norm[idx - 1].start..prev_end]))
                && !between.contains("\n\n")
                && !between.contains("\r\n\r\n");
            out.push_str(eol);
            if !tight {
                out.push_str(eol);
            }
        }
        out.push_str(chunk);
    }
    out
}

/// Plan an atomic single-edit byte replacement moving `ranges` to `target`.
///
/// Returns `(replace_byte_range, replacement, new_caret_byte)`.
pub fn plan_move_units(
    source: &str,
    parsed: &Markdown,
    ranges: &[Range<usize>],
    target: &DropTarget,
    crlf: bool,
) -> Option<(Range<usize>, String, usize)> {
    let norm = normalize_ranges(ranges);
    if norm.is_empty() || target.insert_at > source.len() {
        return None;
    }
    if norm
        .iter()
        .any(|r| target.insert_at > r.start && target.insert_at < r.end)
    {
        return None;
    }

    let units = scan_units(source, parsed);
    let front_end = parsed
        .properties
        .as_ref()
        .map_or(0, |(e, _)| (*e).min(source.len()));
    let prefix = &source[..front_end];
    let body = &source[front_end..];
    let opts = GuardOptions::new(front_end != 0, crlf);
    let cuts = body_ranges(source, front_end, &norm)?;
    let insert_at = target.insert_at.checked_sub(front_end)?;
    if !body.is_char_boundary(insert_at) {
        return None;
    }
    let parts = cuts.iter().zip(&norm).map(|(range, absolute)| {
        let list = units
            .iter()
            .find(|u| u.range == *absolute)
            .and_then(|unit| match unit.kind {
                BlockUnitKind::ListItem { indent, marker } => Some((indent, marker)),
                BlockUnitKind::TopBlock => None,
            });
        adapt_unit_text(&body[range.clone()], list, target.list_context, opts.eol)
    });
    let in_list = target.list_context.is_some();
    let separator = opts.eol.repeat(if in_list { 1 } else { 2 });
    let chunk = parts.collect::<Vec<_>>().join(&separator);
    let (remaining, insert_at, seams) = remove_spans_from_body(body, &cuts, insert_at, opts);
    let (mut next, caret) = splice_chunk_into_body(
        &remaining,
        insert_at,
        &chunk,
        in_list,
        body.ends_with('\n'),
        opts,
    );
    let inserted_len = next.len().saturating_sub(remaining.len());
    let targets = seams
        .into_iter()
        .map(|seam| {
            if seam > insert_at {
                seam + inserted_len
            } else {
                seam
            }
        })
        .chain(in_list.then_some(caret))
        .collect::<Vec<_>>();
    let caret = renumber_ordered_lists(&mut next, &targets, caret);
    finish_plan(source, prefix, next, caret)
}

/// Plan an atomic single-edit byte replacement deleting `ranges` cleanly.
///
/// Returns `(replace_byte_range, replacement, new_caret_byte)`.
pub fn plan_delete_units(
    source: &str,
    parsed: &Markdown,
    ranges: &[Range<usize>],
    crlf: bool,
) -> Option<(Range<usize>, String, usize)> {
    let front_end = parsed.properties.as_ref().map_or(0, |(end, _)| *end);
    let cuts = body_ranges(source, front_end, &normalize_ranges(ranges))?;
    let (mut next, caret, seams) = remove_spans_from_body(
        &source[front_end..],
        &cuts,
        cuts.first()?.start,
        GuardOptions::new(front_end != 0, crlf),
    );
    let caret = renumber_ordered_lists(&mut next, &seams, caret);
    finish_plan(source, &source[..front_end], next, caret)
}

fn body_ranges(source: &str, start: usize, ranges: &[Range<usize>]) -> Option<Vec<Range<usize>>> {
    ranges
        .iter()
        .map(|range| {
            source.get(range.clone())?;
            Some(range.start.checked_sub(start)?..range.end - start)
        })
        .collect()
}

fn finish_plan(
    source: &str,
    prefix: &str,
    body: String,
    caret: usize,
) -> Option<(Range<usize>, String, usize)> {
    let caret = prefix.len() + caret.min(body.len());
    let mut rebuilt = String::with_capacity(prefix.len() + body.len());
    rebuilt.push_str(prefix);
    rebuilt.push_str(&body);
    (source != rebuilt).then(|| {
        let (range, replacement) = minimal_diff(source, &rebuilt);
        (range, replacement, caret)
    })
}

fn floor_char(source: &str, mut at: usize) -> usize {
    at = at.min(source.len());
    while at > 0 && !source.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn line_start(source: &str, at: usize) -> usize {
    let at = floor_char(source, at);
    source[..at].rfind('\n').map_or(0, |n| n + 1)
}

fn trim_end_eol(source: &str, end: usize) -> usize {
    let mut end = floor_char(source, end);
    while end > 0 && matches!(source.as_bytes()[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    end
}

fn first_line(s: &str) -> &str {
    s.split('\n').next().unwrap_or(s)
}

fn last_line(s: &str) -> &str {
    s.rsplit('\n').next().unwrap_or(s)
}

fn is_list_line(line: &str) -> bool {
    parse_list_line_allow_bare_no_quote(line.trim_end_matches('\r')).is_some()
}

struct ScannedLine<'a> {
    abs_start: usize,
    abs_end: usize,
    text: &'a str,
    item_end: Option<usize>,
}

// 解析器记录的子项范围相对顶层块起点，手柄范围则从整行（含缩进）开始。
// 同一行嵌套的第二个标记没有独立手柄，不能用它缩短外层项。
fn index_nested_items(lines: &mut [ScannedLine<'_>], base: usize, entries: &[super::Item]) {
    for entry in entries {
        for child in &entry.blocks {
            let Block::List(_, nested) = child else {
                continue;
            };
            for item in nested {
                let Some(meta) = &item.meta else { continue };
                let start = base + meta.range.start;
                let idx = lines.partition_point(|line| line.abs_end < start);
                if let Some(line) = lines.get_mut(idx)
                    && line
                        .text
                        .get(..start.saturating_sub(line.abs_start))
                        .is_some_and(|s| s.trim().is_empty())
                {
                    line.item_end = Some(base + meta.range.end);
                }
            }
            index_nested_items(lines, base, nested);
        }
    }
}

fn scan_list_items(
    source: &str,
    block_index: usize,
    span: Range<usize>,
    base: usize,
    entries: &[super::Item],
) -> Vec<BlockUnit> {
    let mut lines = Vec::new();
    let mut pos = span.start;
    for chunk in source[span].split_inclusive('\n') {
        let abs_start = pos;
        pos += chunk.len();
        let text = chunk.trim_end_matches(['\n', '\r']);
        lines.push(ScannedLine {
            abs_start,
            abs_end: abs_start + text.len(),
            text,
            item_end: None,
        });
    }
    if lines.is_empty() {
        return Vec::new();
    }

    index_nested_items(&mut lines, base, entries);
    let mut markers: Vec<(usize, usize, usize, ListMarker)> = Vec::new();
    let mut fence: Option<(char, usize, usize)> = None;
    let mut container_stack: Vec<usize> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let body = line.text.trim_start_matches([' ', '\t']);
        let line_indent = indent_cols(&line.text[..line.text.len() - body.len()]);
        if let Some((fch, flen, owner_col)) = fence {
            if !body.is_empty() && line_indent < owner_col {
                fence = None;
            } else {
                if line_indent.saturating_sub(owner_col) <= 3
                    && body.starts_with(fch)
                    && body.bytes().take_while(|&b| b == fch as u8).count() >= flen
                    && body.trim_start_matches(fch).trim().is_empty()
                {
                    fence = None;
                }
                continue;
            }
        }
        if !body.is_empty() {
            while container_stack
                .last()
                .is_some_and(|&parent_content_col| line_indent < parent_content_col)
            {
                container_stack.pop();
            }
        }
        let active_content_col = container_stack.last().copied().unwrap_or(0);
        if line_indent.saturating_sub(active_content_col) <= 3
            && let Some(fch) = body.chars().next().filter(|&c| c == '`' || c == '~')
        {
            let flen = body.bytes().take_while(|&b| b == fch as u8).count();
            if flen >= 3 && (fch != '`' || !body[flen..].contains('`')) {
                fence = Some((fch, flen, active_content_col));
                continue;
            }
        }
        if line_indent.saturating_sub(active_content_col) <= 3
            && let Some(parsed) = parse_list_line_allow_bare_no_quote(line.text)
        {
            let content_col = parsed.content_col();
            container_stack.push(content_col);
            markers.push((idx, parsed.indent_cols, content_col, list_marker(&parsed)));
            if !parsed.is_task() {
                let parsed_rest = parsed.rest;
                let rest_trimmed = parsed_rest.trim_start_matches([' ', '\t']);
                let rest_indent =
                    indent_cols(&parsed_rest[..parsed_rest.len() - rest_trimmed.len()]);
                if rest_indent <= 3
                    && let Some(fch) = rest_trimmed
                        .chars()
                        .next()
                        .filter(|&c| c == '`' || c == '~')
                {
                    let flen = rest_trimmed.bytes().take_while(|&b| b == fch as u8).count();
                    if flen >= 3 && (fch != '`' || !rest_trimmed[flen..].contains('`')) {
                        fence = Some((fch, flen, content_col));
                    }
                }
            }
        }
    }

    if markers.is_empty() {
        return Vec::new();
    }

    let mut stack: Vec<usize> = Vec::new();
    let mut units = Vec::with_capacity(markers.len());
    for (m_pos, &(line_idx, indent, content_col, marker)) in markers.iter().enumerate() {
        while stack
            .last()
            .is_some_and(|&parent_content_col| indent < parent_content_col)
        {
            stack.pop();
        }
        let list_depth = stack.len();
        stack.push(content_col);

        let next_boundary = markers[m_pos + 1..]
            .iter()
            .find(|&&(_, other_indent, _, _)| other_indent < content_col)
            .map_or(lines.len(), |&(next_line, _, _, _)| next_line);
        let first = &lines[line_idx];
        let mut end = first.abs_end;
        let mut after_blank = false;
        for line in &lines[line_idx + 1..next_boundary] {
            if line.text.trim().is_empty() {
                after_blank = true;
                continue;
            }
            // 优先遵守语法树的边界。实时输入的裸标记可能尚未被解析为子项，
            // 此时空行后退回父级的段落不属于子项，普通懒续行仍保留。
            if let Some(limit) = first.item_end {
                if line.abs_end > limit {
                    break;
                }
            } else if after_blank {
                let rest = line.text.trim_start_matches([' ', '\t']);
                if indent_cols(&line.text[..line.text.len() - rest.len()]) < content_col {
                    break;
                }
            }
            after_blank = false;
            end = line.abs_end;
        }
        units.push(BlockUnit {
            block_index,
            range: first.abs_start..end,
            kind: BlockUnitKind::ListItem { indent, marker },
            list_depth,
        });
    }
    units
}

/// 解析单行开头的列表记号，返回 `(缩进列数, 内容列数, 记号, 正文起点字节偏移)`。
pub fn parse_list_marker_line(line: &str) -> Option<(usize, usize, ListMarker, usize)> {
    let parsed = parse_list_line_no_quote(line)?;
    Some((
        parsed.indent_cols,
        parsed.content_col(),
        list_marker(&parsed),
        parsed.body_start(),
    ))
}

fn list_marker(parsed: &ParsedListLine<'_>) -> ListMarker {
    match (parsed.kind, parsed.task) {
        (ListMarkerKind::Bullet(bullet), Some(task)) => ListMarker::Task {
            bullet,
            checked: task.checked,
        },
        (ListMarkerKind::Bullet(bullet), None) => ListMarker::Bullet(bullet),
        (ListMarkerKind::Ordered { delimiter, .. }, Some(task)) => ListMarker::OrderedTask {
            delimiter,
            checked: task.checked,
        },
        (ListMarkerKind::Ordered { delimiter, .. }, None) => ListMarker::Ordered(delimiter),
    }
}

fn adapt_unit_text(
    chunk: &str,
    src_list: Option<(usize, ListMarker)>,
    dst_list: Option<(usize, ListMarker)>,
    eol: &str,
) -> String {
    let (prefix, first, delta) = match (src_list, dst_list) {
        (Some((_, src_marker)), Some((dst_indent, dst_marker))) => {
            let first = first_line(chunk).trim_end_matches('\r');
            let Some(parsed) = parse_list_line_allow_bare_no_quote(first) else {
                return chunk.to_owned();
            };
            let marker = format_adapted_marker(src_marker, dst_marker);
            let dest_cols = dst_indent + marker.find(' ').map_or(marker.len(), |i| i + 1);
            let marker = if parsed.gap.is_empty() {
                marker.trim_end()
            } else {
                &marker
            };
            (
                format!("{}{marker}{}", " ".repeat(dst_indent), parsed.rest),
                first,
                dest_cols as isize - parsed.content_col() as isize,
            )
        }
        (Some((indent, _)), None) if indent > 0 => {
            let first = first_line(chunk).trim_end_matches('\r');
            (
                shift_indent(first, -(indent as isize)),
                first,
                -(indent as isize),
            )
        }
        (None, Some((indent, marker))) if !is_non_list_block_syntax(chunk) => {
            let first = first_line(chunk).trim_end_matches('\r');
            let marker = format_new_marker(marker);
            let column = marker.find(' ').map_or(marker.len(), |at| at + 1);
            (
                format!("{}{marker}{first}", " ".repeat(indent)),
                first,
                (indent + column) as isize,
            )
        }
        _ => return chunk.to_owned(),
    };
    let mut result = prefix;
    let mut tail = &chunk[first.len()..];
    while !tail.is_empty() {
        if let Some(rest) = tail.strip_prefix("\r\n") {
            result.push_str("\r\n");
            tail = rest;
        } else if let Some(rest) = tail.strip_prefix('\n') {
            result.push('\n');
            tail = rest;
        } else if let Some(rest) = tail.strip_prefix('\r') {
            result.push('\r');
            tail = rest;
        } else {
            result.push_str(eol);
        }
        let line = first_line(tail).trim_end_matches('\r');
        result.push_str(&shift_indent(line, delta));
        tail = &tail[line.len()..];
    }
    result
}

fn shift_indent(line: &str, delta: isize) -> String {
    if delta == 0 || line.trim().is_empty() {
        return line.to_owned();
    }
    let rest = line.trim_start_matches([' ', '\t']);
    let cols = indent_cols(&line[..line.len() - rest.len()]);
    format!("{}{rest}", " ".repeat(cols.saturating_add_signed(delta)))
}

fn format_new_marker(dst: ListMarker) -> String {
    match dst {
        ListMarker::Bullet(c) => format!("{c} "),
        ListMarker::Ordered(d) => format!("1{d} "),
        ListMarker::Task { bullet, .. } => format!("{bullet} [ ] "),
        ListMarker::OrderedTask { delimiter, .. } => format!("1{delimiter} [ ] "),
    }
}

fn format_adapted_marker(src: ListMarker, dst: ListMarker) -> String {
    match (src, dst) {
        (
            ListMarker::Task { checked, .. } | ListMarker::OrderedTask { checked, .. },
            ListMarker::Bullet(b) | ListMarker::Task { bullet: b, .. },
        ) => {
            let check = if checked { 'x' } else { ' ' };
            format!("{b} [{check}] ")
        }
        (
            ListMarker::Task { checked, .. } | ListMarker::OrderedTask { checked, .. },
            ListMarker::Ordered(d) | ListMarker::OrderedTask { delimiter: d, .. },
        ) => {
            let check = if checked { 'x' } else { ' ' };
            format!("1{d} [{check}] ")
        }
        (_, other) => format_new_marker(other),
    }
}

fn first_eol(text: &str) -> usize {
    if text.starts_with("\r\n") {
        2
    } else {
        usize::from(text.starts_with('\n'))
    }
}

fn last_eol(text: &str) -> usize {
    if text.ends_with("\r\n") {
        2
    } else {
        usize::from(text.ends_with('\n'))
    }
}

fn line_endings(text: &str) -> usize {
    text.bytes().filter(|&byte| byte == b'\n').count()
}

fn remove_spans_from_body(
    body: &str,
    spans: &[Range<usize>],
    position: usize,
    opts: GuardOptions,
) -> (String, usize, Vec<usize>) {
    let mut out = String::with_capacity(body.len());
    let mut edits = Vec::new();
    let mut seams = Vec::new();
    let mut cursor = 0;
    let mut spans = spans.iter().peekable();
    while let Some(range) = spans.next() {
        let mut start = range.start.max(cursor);
        let mut end = range.end + first_eol(&body[range.end..]);
        let is_list = |range: &Range<usize>| is_list_line(first_line(&body[range.clone()]));
        let mut removed_list_item = is_list(range);
        let mut removed_other_block = !removed_list_item;
        while let Some(next) = spans
            .peek()
            .filter(|next| body[end..next.start.max(end)].trim().is_empty())
        {
            removed_list_item |= is_list(next);
            removed_other_block |= !is_list(next);
            end = next.end + first_eol(&body[next.end..]);
            spans.next();
        }
        let left = &body[cursor..start];
        if end == body.len() {
            let ending = last_eol(left);
            let double = ending > 0 && last_eol(&left[..left.len() - ending]) > 0;
            if double || !body.ends_with('\n') {
                start -= ending;
            }
        }
        out.push_str(&body[cursor..start]);
        let trailing = out.len() - out.trim_end_matches(['\r', '\n']).len();
        let existing = line_endings(&out[out.len() - trailing..]);
        let retain = if out.is_empty() {
            0
        } else {
            2usize.saturating_sub(existing)
        };
        let mut gap = 0;
        while gap < retain {
            let len = first_eol(&body[end..]);
            if len == 0 {
                break;
            }
            end += len;
            gap += 1;
        }
        // The retained separators stay in the replacement, so offset mapping accounts for
        // the full contiguous change even when the cut removes several adjacent units.
        let retained_start = end;
        while first_eol(&body[end..]) > 0 {
            end += first_eol(&body[end..]);
        }
        let retained = if gap == 0 {
            ""
        } else {
            let mut at = retained_start;
            for _ in 0..gap {
                at -= last_eol(&body[..at]);
            }
            &body[at..retained_start]
        };
        let seam = out.len();
        out.push_str(retained);
        let opts = GuardOptions {
            keep_separate_lists: opts.keep_separate_lists && removed_other_block,
            ..opts
        };
        let fixes = guard::guard_after_delete(&out, &body[end..], opts);
        // A structural fix belongs to the seam, after any original separation.
        if let Some(fix) = fixes {
            out.push_str(&fix.prefix_fix);
            if let Some((len, replacement)) = fix.after_prefix_replace {
                end += len;
                out.push_str(&replacement);
            }
        }
        edits.push((start..end, out.len() - seam));
        if removed_list_item {
            seams.push(seam);
        }
        cursor = end;
    }
    out.push_str(&body[cursor..]);
    let mut mapped = position;
    for (cut, inserted) in edits.into_iter().rev() {
        if position > cut.start {
            mapped -= position.min(cut.end) - cut.start;
            if position >= cut.end {
                mapped += inserted;
            }
        }
    }
    (out, mapped, seams)
}

fn is_non_list_block_syntax(chunk: &str) -> bool {
    let first = first_line(chunk).trim_start();
    if first.is_empty() {
        return false;
    }
    let bytes = first.as_bytes();
    if bytes[0] == b'#'
        && first
            .trim_start_matches('#')
            .as_bytes()
            .first()
            .is_some_and(|b| matches!(b, b' ' | b'\t'))
    {
        return true;
    }
    if first.starts_with("```")
        || first.starts_with("~~~")
        || first.starts_with('|')
        || first.starts_with("$$")
    {
        return true;
    }
    let no_ws: String = first.chars().filter(|c| !c.is_whitespace()).collect();
    if no_ws.len() >= 3
        && let Some(ch) = no_ws.chars().next()
        && matches!(ch, '-' | '*' | '_')
        && no_ws.chars().all(|c| c == ch)
    {
        return true;
    }
    false
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
fn splice_chunk_into_body(
    body: &str,
    ins: usize,
    chunk: &str,
    in_list: bool,
    had_trailing_nl: bool,
    opts: GuardOptions,
) -> (String, usize) {
    let before = &body[..ins];
    let after = &body[ins..];
    let opts = GuardOptions {
        keep_separate_lists: !in_list,
        ..opts
    };
    let guarded = guard_splice(before, chunk, after, opts);
    let mut out = String::with_capacity(body.len() + chunk.len());
    out.push_str(before);
    out.push_str(&guarded.prefix_fix);
    let caret = out.len();
    out.push_str(&guarded.body);
    if let Some((len, replacement)) = guarded.after_prefix_replace {
        out.push_str(&replacement);
        out.push_str(&after[len..]);
    } else if after.is_empty() && had_trailing_nl {
        out.push_str(opts.eol);
    } else {
        out.push_str(after);
    }
    (out, caret)
}

fn minimal_diff(old: &str, new: &str) -> (Range<usize>, String) {
    let prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let mut prefix = prefix;
    while prefix > 0 && (!old.is_char_boundary(prefix) || !new.is_char_boundary(prefix)) {
        prefix -= 1;
    }

    let old_tail = &old[prefix..];
    let new_tail = &new[prefix..];
    let suffix = old_tail
        .bytes()
        .rev()
        .zip(new_tail.bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut old_end = old.len() - suffix;
    let mut new_end = new.len() - suffix;
    while old_end < old.len() && (!old.is_char_boundary(old_end) || !new.is_char_boundary(new_end))
    {
        old_end += 1;
        new_end += 1;
    }
    (prefix..old_end, new[prefix..new_end].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn apply_plan(source: &str, range: Range<usize>, rep: &str) -> String {
        let mut out = source.to_owned();
        out.replace_range(range, rep);
        out
    }

    #[test]
    fn renumber_after_move_does_not_write_a_nested_number_over_its_parent() {
        let source = "1. 甲\n8. 1. 乙\n   2. 丙\n\n  ```python\n      save()\n  ```\n";
        let mut body = source.to_owned();
        let at = body.find("8.").unwrap();
        let nested = body.find("   2.").unwrap();
        let caret = renumber_ordered_lists(&mut body, &[at, nested], at);
        assert_eq!(caret, at);
        assert_eq!(body, source.replacen("8.", "2.", 1));
    }

    #[test]
    fn move_keeps_unrelated_mixed_line_endings_and_code_blank_rows() {
        let code = "```text\r\na\n\r\n\r\n\r\nb\r\n```";
        let doc = format!("first\r\n\r\n{code}\r\n\r\nlast\r\n");
        let parsed = parse(&doc);
        let units = scan_units(&doc, &parsed);
        let target = DropTarget {
            insert_at: 0,
            list_context: None,
        };
        let (range, replacement, _) =
            plan_move_units(&doc, &parsed, &[units[2].range.clone()], &target, true).unwrap();
        assert_eq!(
            apply_plan(&doc, range, &replacement),
            format!("last\r\n\r\nfirst\r\n\r\n{code}\r\n")
        );
    }

    #[test]
    fn deleting_the_first_paragraph_disambiguates_a_leading_rule() {
        let doc = "first\n\n---\n\nbody\n\n---\n";
        let parsed = parse(doc);
        let unit = &scan_units(doc, &parsed)[0];
        let (range, replacement, _) =
            plan_delete_units(doc, &parsed, std::slice::from_ref(&unit.range), false).unwrap();
        let next = apply_plan(doc, range, &replacement);
        assert_eq!(next, "----\n\nbody\n\n---\n");
        assert!(parse(&next).properties.is_none());
    }

    #[test]
    fn reorders_top_level_blocks_preserving_frontmatter_and_spacing() {
        let doc = "---\ntitle: Demo\n---\n\n# First\n\nSecond paragraph\n\n> [!TIP]\n> Callout\n";
        let parsed = parse(doc);
        let units = scan_units(doc, &parsed);
        assert_eq!(units.len(), 3);
        let target = DropTarget {
            insert_at: units[0].range.start,
            list_context: None,
        };
        let (r, rep, _) =
            plan_move_units(doc, &parsed, &[units[2].range.clone()], &target, false).unwrap();
        let next = apply_plan(doc, r, &rep);
        assert_eq!(
            next,
            "---\ntitle: Demo\n---\n\n> [!TIP]\n> Callout\n\n# First\n\nSecond paragraph\n"
        );
    }

    #[test]
    fn deletes_multiple_blocks_atomically_and_supports_crlf() {
        let doc = "First\r\n\r\nSecond\r\n\r\nThird\r\n";
        let parsed = parse(doc);
        let units = scan_units(doc, &parsed);
        let (r, rep, _) = plan_delete_units(
            doc,
            &parsed,
            &[units[0].range.clone(), units[1].range.clone()],
            true,
        )
        .unwrap();
        let next = apply_plan(doc, r, &rep);
        assert_eq!(next, "Third\r\n");
    }

    #[test]
    fn heading_section_handles_nesting_setext_childless_frontmatter_and_footnotes() {
        let doc = concat!(
            "---\ntitle: Demo\n---\n\n",
            "# Top\n\nIntro\n\n",
            "## Child A\n\nBody A\n\n",
            "### Grandchild\n\n- item 1\n- item 2\n\n",
            "Setext H2\n---------\n\n",
            "After setext [^fn]\n\n",
            "## Empty Heading\n\n",
            "## Sibling\n\nEnd\n\n",
            "[^fn]: Footnote body\n",
        );
        let parsed = parse(doc);
        let main_len = main_body_block_count(&parsed);
        assert!(main_len < parsed.blocks.len());
        assert!(!matches!(
            parsed.blocks[main_len - 1],
            Block::Footnote(..) | Block::Rule(None)
        ));

        let sections = heading_sections(doc, &parsed);
        assert_eq!(sections.len(), 6);
        assert_eq!(sections[0].level, 1);
        assert_eq!(sections[0].end_block, main_len);
        assert_eq!(sections[1].level, 2);
        assert_eq!(
            &doc[sections[1].range.clone()],
            "## Child A\n\nBody A\n\n### Grandchild\n\n- item 1\n- item 2"
        );
        assert_eq!(sections[3].level, 2);
        assert_eq!(
            &doc[sections[3].range.clone()],
            "Setext H2\n---------\n\nAfter setext [^fn]"
        );
        assert_eq!(sections[4].block_count, 1);
        assert_eq!(&doc[sections[4].range.clone()], "## Empty Heading");
        assert_eq!(&doc[sections[5].range.clone()], "## Sibling\n\nEnd");
    }

    #[test]
    fn moving_heading_section_preserves_internal_formatting_and_rejects_self_drop() {
        let doc = concat!(
            "# Title\r\n\r\n",
            "## Alpha\r\n\r\n",
            "Para A\r\n\r\n\r\n",
            "<!-- note -->\r\n\r\n",
            "### Sub\r\n\r\n",
            "```rust\r\nlet x = 1;\r\n```\r\n\r\n",
            "## Beta\r\n\r\n",
            "Para B\r\n",
        );
        let parsed = parse(doc);
        let sections = heading_sections(doc, &parsed);
        let alpha = &sections[1];
        assert_eq!(sections[2].level, 3);
        let beta = &sections[3];

        let inner = DropTarget {
            insert_at: alpha.range.start + 12,
            list_context: None,
        };
        assert!(
            plan_move_units(
                doc,
                &parsed,
                std::slice::from_ref(&alpha.range),
                &inner,
                true
            )
            .is_none()
        );

        let after_beta = DropTarget {
            insert_at: beta.range.end,
            list_context: None,
        };
        let (r, rep, _) = plan_move_units(
            doc,
            &parsed,
            std::slice::from_ref(&alpha.range),
            &after_beta,
            true,
        )
        .unwrap();
        let next = apply_plan(doc, r, &rep);
        assert!(next.contains(
            "Para A\r\n\r\n\r\n<!-- note -->\r\n\r\n### Sub\r\n\r\n```rust\r\nlet x = 1;\r\n```"
        ));
        assert!(next.find("## Beta").unwrap() < next.find("## Alpha").unwrap());
    }

    #[test]
    fn hidden_blocks_for_folds_supports_nesting_duplicates_and_ignores_childless() {
        let doc = concat!(
            "# One\n\n",
            "## Same\n\nChild 1\n\n",
            "### Deep\n\nDeep body\n\n",
            "## Same\n\nChild 2\n\n",
            "## Leaf\n\n",
            "## Tail\n\nTail body\n",
        );
        let parsed = parse(doc);
        let keys = heading_fold_keys(&parsed);
        assert_eq!(keys[1].2, "h2:0:Same");
        assert_eq!(keys[2].2, "h3:0:Deep");
        assert_eq!(keys[3].2, "h2:1:Same");
        assert_eq!(keys[4].2, "h2:0:Leaf");

        let mut folded = std::collections::HashSet::new();
        folded.insert("h2:0:Leaf".to_owned());
        assert!(hidden_blocks_for_folds(&parsed, &folded).is_empty());

        folded.insert("h2:0:Same".to_owned());
        folded.insert("h3:0:Deep".to_owned());
        let h_parent = hidden_blocks_for_folds(&parsed, &folded);
        assert!(!h_parent[keys[1].0]);
        assert!(h_parent[keys[1].0 + 1]);
        assert!(h_parent[keys[2].0]);
        assert!(h_parent[keys[2].0 + 1]);
        assert!(!h_parent[keys[3].0]);
        assert!(!h_parent[keys[3].0 + 1]);

        folded.remove("h2:0:Same");
        let h_child = hidden_blocks_for_folds(&parsed, &folded);
        assert!(!h_child[keys[1].0]);
        assert!(!h_child[keys[1].0 + 1]);
        assert!(!h_child[keys[2].0]);
        assert!(h_child[keys[2].0 + 1]);
        assert!(!h_child[keys[3].0]);
    }

    #[test]
    fn moving_or_deleting_a_child_leaves_its_parents_following_paragraph_intact() {
        for eol in ["\n", "\r\n"] {
            for child in ["  - 子项", "  -\n    子项", "  1. 子项\n     - 后代"] {
                let child = child.replace('\n', eol);
                let doc =
                    format!("前言{eol}{eol}- 父项{eol}{child}{eol}{eol}  父段{eol}- 末项{eol}");
                let parsed = parse(&doc);
                let units = scan_units(&doc, &parsed);
                let item = &units[2];
                assert_eq!(&doc[item.range.clone()], child);
                let selection = std::slice::from_ref(&item.range);
                assert_eq!(extract_units_markdown(&doc, selection), child);
                let (range, text, _) =
                    plan_delete_units(&doc, &parsed, selection, eol == "\r\n").unwrap();
                assert_eq!(
                    apply_plan(&doc, range, &text),
                    format!("前言{eol}{eol}- 父项{eol}{eol}  父段{eol}- 末项{eol}")
                );
                let target = DropTarget {
                    insert_at: units.last().unwrap().range.end,
                    list_context: Some((0, ListMarker::Bullet('-'))),
                };
                let (range, text, _) =
                    plan_move_units(&doc, &parsed, selection, &target, eol == "\r\n").unwrap();
                let moved = apply_plan(&doc, range, &text);
                assert!(
                    moved.contains(&format!("- 父项{eol}{eol}  父段{eol}- 末项")),
                    "{moved:?}"
                );
            }
        }
    }

    #[test]
    fn child_range_keeps_lazy_lines_but_stops_at_parent_heading_without_a_blank_line() {
        let doc = "intro\n\n- parent\n  - child\n  lazy\n  # heading\n- next\n";
        let units = scan_units(doc, &parse(doc));
        assert_eq!(&doc[units[2].range.clone()], "  - child\n  lazy");
    }

    #[test]
    fn moving_an_item_with_a_bare_marker_does_not_duplicate_its_marker() {
        for eol in ["\n", "\r\n"] {
            let doc = format!("-{eol}  body{eol}- dst{eol}");
            let parsed = parse(&doc);
            let units = scan_units(&doc, &parsed);
            let target = DropTarget {
                insert_at: units[1].range.end,
                list_context: Some((0, ListMarker::Bullet('-'))),
            };
            let (range, text, _) = plan_move_units(
                &doc,
                &parsed,
                std::slice::from_ref(&units[0].range),
                &target,
                eol == "\r\n",
            )
            .unwrap();
            assert_eq!(
                apply_plan(&doc, range, &text),
                format!("- dst{eol}-{eol}  body{eol}")
            );
        }
    }

    #[test]
    fn ordered_items_indented_below_parent_content_col_stay_siblings() {
        let doc = "1. first\n  2. second\n     3. nested\n";
        let parsed = parse(doc);
        let units = scan_block_units(doc, 0, 0, &parsed.blocks[0], &parsed.ranges[0]);
        assert_eq!(units.len(), 3);
        assert_eq!(units[0].list_depth, 0);
        assert_eq!(units[1].list_depth, 0);
        assert_eq!(units[2].list_depth, 1);
        assert_eq!(&doc[units[0].range.clone()], "1. first");

        let direct = "1. first\n   2. nested\n";
        let parsed = parse(direct);
        let units = scan_block_units(direct, 0, 0, &parsed.blocks[0], &parsed.ranges[0]);
        assert_eq!(units.len(), 2);
        assert_eq!(units[0].list_depth, 0);
        assert_eq!(units[1].list_depth, 1);
    }

    #[test]
    fn scan_list_items_and_adapt_unit_text_handle_review_edge_cases() {
        // Bare empty markers are kept.
        let bare = "-\n1.\n";
        let bare_units = scan_list_items(bare, 0, 0..bare.len(), 0, &[]);
        assert_eq!(bare_units.len(), 2);

        // Unclosed fence inside list item closes on dedent to next item.
        let unclosed = "- a\n  ```\n  code\n- b\n";
        let unclosed_units = scan_list_items(unclosed, 0, 0..unclosed.len(), 0, &[]);
        assert_eq!(unclosed_units.len(), 2);

        // Over-indented closing fence does not close fence; same-line fence protects interior.
        let same_line = "- ```rust\n  - not item\n      ```\n  - still code\n  ```\n- real\n";
        let same_line_units = scan_list_items(same_line, 0, 0..same_line.len(), 0, &[]);
        assert_eq!(same_line_units.len(), 2);

        // Indented code line inside list item is not parsed as nested item.
        let indented_code = "- a\n\n      - code\n\n- b\n";
        let code_units = scan_list_items(indented_code, 0, 0..indented_code.len(), 0, &[]);
        assert_eq!(code_units.len(), 2);

        // Bare \r / \r\r\n terminates without looping.
        let adapted = adapt_unit_text(
            "- a\r\r\n  - b\r",
            Some((0, ListMarker::Bullet('-'))),
            Some((0, ListMarker::Ordered('.'))),
            "\r\n",
        );
        assert!(adapted.starts_with("1. a"));
    }

    #[test]
    fn moving_ordered_task_into_task_list_preserves_single_checkbox() {
        let doc = "- [ ] target\n\n1. [x] done\n";
        let parsed = parse(doc);
        let task_units = scan_block_units(doc, 0, 0, &parsed.blocks[0], &parsed.ranges[0]);
        let ord_units = scan_block_units(doc, 0, 1, &parsed.blocks[1], &parsed.ranges[1]);
        assert!(matches!(
            ord_units[0].kind,
            BlockUnitKind::ListItem {
                marker: ListMarker::OrderedTask {
                    delimiter: '.',
                    checked: true
                },
                ..
            }
        ));
        let drop = DropTarget {
            insert_at: task_units[0].range.end,
            list_context: Some((
                0,
                ListMarker::Task {
                    bullet: '-',
                    checked: false,
                },
            )),
        };
        let (r, rep, _) = plan_move_units(
            doc,
            &parsed,
            std::slice::from_ref(&ord_units[0].range),
            &drop,
            false,
        )
        .unwrap();
        let next = apply_plan(doc, r, &rep);
        assert!(next.contains("- [x] done"), "got: {next:?}");
        assert!(!next.contains("[ ] [x]"), "duplicate checkbox in: {next:?}");
    }

    #[test]
    fn indented_code_backticks_inside_list_do_not_swallow_following_items() {
        let doc = "- one\n\n      ```\n\n- two\n";
        let parsed = parse(doc);
        let units = scan_block_units(doc, 0, 0, &parsed.blocks[0], &parsed.ranges[0]);
        assert_eq!(units.len(), 2);
        assert_eq!(&doc[units[1].range.clone()], "- two");
    }
}

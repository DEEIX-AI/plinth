//! Pure-text Markdown block & list-item scanning, extraction, atomic drag-reorder, and deletion.
//!
//! All transformations operate directly on UTF-8 source bytes and return minimal atomic byte diff
//! spans so undo/redo remains single-step and the `Rope` stays pure Markdown.

use std::cmp::Reverse;
use std::ops::Range;

use super::{Block, Markdown};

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
    if matches!(block, Block::List(..)) {
        let mut items = scan_list_items(slice, block_index, rel_start..rel_end);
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
    parse_list_marker_line(line.trim_end_matches('\r')).is_some()
}

struct ScannedLine<'a> {
    abs_start: usize,
    abs_end: usize,
    text: &'a str,
}

fn scan_list_items(source: &str, block_index: usize, span: Range<usize>) -> Vec<BlockUnit> {
    let mut lines = Vec::new();
    let mut pos = span.start;
    for chunk in source[span.clone()].split_inclusive('\n') {
        let abs_start = pos;
        pos += chunk.len();
        let text = chunk.trim_end_matches(['\n', '\r']);
        lines.push(ScannedLine {
            abs_start,
            abs_end: abs_start + text.len(),
            text,
        });
    }
    if lines.is_empty() {
        return Vec::new();
    }

    let mut markers: Vec<(usize, usize, ListMarker)> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for (idx, line) in lines.iter().enumerate() {
        if let Some((fch, flen)) = fence {
            let trimmed = line.text.trim();
            if trimmed.starts_with(fch)
                && trimmed.bytes().take_while(|&b| b == fch as u8).count() >= flen
                && trimmed.trim_start_matches(fch).trim().is_empty()
            {
                fence = None;
            }
            continue;
        }
        let body = line.text.trim_start_matches([' ', '\t']);
        if let Some(fch) = body.chars().next().filter(|&c| c == '`' || c == '~') {
            let flen = body.bytes().take_while(|&b| b == fch as u8).count();
            if flen >= 3 && (fch != '`' || !body[flen..].contains('`')) {
                fence = Some((fch, flen));
                continue;
            }
        }
        if let Some((indent, marker, _)) = parse_list_marker_line(line.text) {
            markers.push((idx, indent, marker));
        }
    }

    if markers.is_empty() {
        return Vec::new();
    }

    let mut stack: Vec<usize> = Vec::new();
    let mut units = Vec::with_capacity(markers.len());
    for (m_pos, &(line_idx, indent, marker)) in markers.iter().enumerate() {
        while stack.last().is_some_and(|&top| top >= indent) {
            stack.pop();
        }
        let list_depth = stack.len();
        stack.push(indent);

        let next_boundary = markers[m_pos + 1..]
            .iter()
            .find(|&&(_, other_indent, _)| other_indent <= indent)
            .map_or(lines.len(), |&(next_line, _, _)| next_line);
        let mut last_line = line_idx;
        for i in (line_idx..next_boundary).rev() {
            if !lines[i].text.trim().is_empty() {
                last_line = i;
                break;
            }
        }
        units.push(BlockUnit {
            block_index,
            range: lines[line_idx].abs_start..lines[last_line].abs_end,
            kind: BlockUnitKind::ListItem { indent, marker },
            list_depth,
        });
    }
    units
}

fn indent_cols(prefix: &str) -> usize {
    let mut cols = 0;
    for b in prefix.bytes() {
        match b {
            b'\t' => cols += 4 - (cols % 4),
            _ => cols += 1,
        }
    }
    cols
}

pub(super) fn parse_list_marker_line(line: &str) -> Option<(usize, ListMarker, usize)> {
    let indent_bytes = line.len() - line.trim_start_matches([' ', '\t']).len();
    let indent = indent_cols(&line[..indent_bytes]);
    let rest = &line[indent_bytes..];
    let bytes = rest.as_bytes();
    if let Some(&b) = bytes.first()
        && matches!(b, b'-' | b'*' | b'+')
        && bytes.get(1).is_some_and(|&ws| ws == b' ' || ws == b'\t')
    {
        let bullet = b as char;
        let after_ws = 2;
        if rest[after_ws..].starts_with("[ ] ") || rest[after_ws..].starts_with("[ ]\t") {
            return Some((
                indent,
                ListMarker::Task {
                    bullet,
                    checked: false,
                },
                indent_bytes + after_ws + 4,
            ));
        }
        if rest[after_ws..].starts_with("[x] ")
            || rest[after_ws..].starts_with("[X] ")
            || rest[after_ws..].starts_with("[x]\t")
            || rest[after_ws..].starts_with("[X]\t")
        {
            return Some((
                indent,
                ListMarker::Task {
                    bullet,
                    checked: true,
                },
                indent_bytes + after_ws + 4,
            ));
        }
        return Some((indent, ListMarker::Bullet(bullet), indent_bytes + after_ws));
    }

    let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if (1..=9).contains(&digits)
        && let Some(&delim) = bytes.get(digits)
        && matches!(delim, b'.' | b')')
        && bytes
            .get(digits + 1)
            .is_some_and(|&ws| ws == b' ' || ws == b'\t')
    {
        return Some((
            indent,
            ListMarker::Ordered(delim as char),
            indent_bytes + digits + 2,
        ));
    }
    None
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
            let content =
                parse_list_marker_line(first).map_or(first, |(_, _, start)| &first[start..]);
            let marker = format_adapted_marker(src_marker, dst_marker);
            let source_marker_cols = indent_cols(&first[..first.len() - content.len()]);
            // A checkbox is part of the paragraph, not the CommonMark container indent.
            let source_cols = source_marker_cols
                - if matches!(src_marker, ListMarker::Task { .. }) {
                    4
                } else {
                    0
                };
            let dest_cols = dst_indent
                + format_new_marker(dst_marker)
                    .split_once(' ')
                    .map_or(marker.len(), |(m, _)| m.len() + 1);
            (
                format!("{}{marker}{content}", " ".repeat(dst_indent)),
                first,
                dest_cols as isize - source_cols as isize,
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
    }
}

fn format_adapted_marker(src: ListMarker, dst: ListMarker) -> String {
    match (src, dst) {
        (
            ListMarker::Task { checked, .. },
            ListMarker::Bullet(b) | ListMarker::Task { bullet: b, .. },
        ) => {
            let check = if checked { 'x' } else { ' ' };
            format!("{b} [{check}] ")
        }
        (ListMarker::Task { checked, .. }, ListMarker::Ordered(d)) => {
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

fn renumber_ordered_lists(body: &mut String, targets: &[usize], mut caret: usize) -> usize {
    let line_ranges: Vec<(Range<usize>, &str)> = {
        let mut pos = 0usize;
        body.split_inclusive('\n')
            .map(|l| {
                let s = pos;
                pos += l.len();
                let txt = l.trim_end_matches(['\n', '\r']);
                (s..s + txt.len(), txt)
            })
            .collect()
    };

    #[derive(Clone)]
    struct OrdRun {
        indent: usize,
        delim: char,
        lines: Vec<(Range<usize>, usize, usize)>, // (full line text range, digit_start_rel, digit_end_rel)
    }

    let mut runs: Vec<OrdRun> = Vec::new();
    let mut active: Vec<OrdRun> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut saw_blank = false;

    let flush_all = |active: &mut Vec<OrdRun>, runs: &mut Vec<OrdRun>| {
        runs.append(active);
    };

    for (lr, txt) in &line_ranges {
        if let Some((fch, flen)) = fence {
            let trimmed = txt.trim();
            if trimmed.starts_with(fch)
                && trimmed.bytes().take_while(|&b| b == fch as u8).count() >= flen
                && trimmed.trim_start_matches(fch).trim().is_empty()
            {
                fence = None;
            }
            continue;
        }
        let body_trim = txt.trim_start_matches([' ', '\t']);
        if let Some(fch) = body_trim.chars().next().filter(|&c| c == '`' || c == '~') {
            let flen = body_trim.bytes().take_while(|&b| b == fch as u8).count();
            if flen >= 3 && (fch != '`' || !body_trim[flen..].contains('`')) {
                fence = Some((fch, flen));
                continue;
            }
        }
        if txt.trim().is_empty() {
            saw_blank = true;
            continue;
        }
        if let Some((indent, marker, _)) = parse_list_marker_line(txt) {
            saw_blank = false;
            while active.last().is_some_and(|r| r.indent > indent) {
                if let Some(done) = active.pop() {
                    runs.push(done);
                }
            }
            match marker {
                ListMarker::Ordered(delim) => {
                    let ws = txt.len() - txt.trim_start_matches([' ', '\t']).len();
                    let digits = txt[ws..].bytes().take_while(|b| b.is_ascii_digit()).count();
                    if let Some(top) = active
                        .last_mut()
                        .filter(|r| r.indent == indent && r.delim == delim)
                    {
                        top.lines.push((lr.clone(), ws, ws + digits));
                    } else {
                        if active.last().is_some_and(|r| r.indent == indent)
                            && let Some(done) = active.pop()
                        {
                            runs.push(done);
                        }
                        active.push(OrdRun {
                            indent,
                            delim,
                            lines: vec![(lr.clone(), ws, ws + digits)],
                        });
                    }
                }
                _ => {
                    if active.last().is_some_and(|r| r.indent == indent)
                        && let Some(done) = active.pop()
                    {
                        runs.push(done);
                    }
                }
            }
        } else {
            let indent = indent_cols(&txt[..txt.len() - body_trim.len()]);
            while active
                .last()
                .is_some_and(|r| r.indent >= indent || saw_blank && indent == 0)
            {
                if let Some(done) = active.pop() {
                    runs.push(done);
                }
            }
            if active.is_empty() || (saw_blank && indent == 0) {
                flush_all(&mut active, &mut runs);
            }
            saw_blank = false;
        }
    }
    flush_all(&mut active, &mut runs);

    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for run in runs {
        let min_s = run.lines.first().map_or(0, |l| l.0.start);
        let max_e = run.lines.last().map_or(0, |l| l.0.end);
        let touches = targets
            .iter()
            .any(|&t| t >= min_s.saturating_sub(2) && t <= max_e + 2);
        if !touches {
            continue;
        }
        for (idx, (lr, d_start, d_end)) in run.lines.into_iter().enumerate() {
            let expected = (idx + 1).to_string();
            let span = (lr.start + d_start)..(lr.start + d_end);
            if body[span.clone()] != expected {
                edits.push((span, expected));
            }
        }
    }
    for (span, rep) in edits.into_iter().rev() {
        if span.end <= caret {
            caret = caret + rep.len() - span.len();
        }
        body.replace_range(span, &rep);
    }
    caret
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
    use crate::markdown::parse;

    fn apply_plan(source: &str, range: Range<usize>, rep: &str) -> String {
        let mut out = source.to_owned();
        out.replace_range(range, rep);
        out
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
    fn deleting_a_separator_preserves_independent_ordered_list_starts() {
        let doc = "5. first\n\nseparator\n\n8. second\n";
        let parsed = parse(doc);
        let units = scan_units(doc, &parsed);
        let (range, replacement, _) =
            plan_delete_units(doc, &parsed, std::slice::from_ref(&units[1].range), false).unwrap();
        let next = apply_plan(doc, range, &replacement);
        let starts: Vec<_> = parse(&next)
            .blocks
            .iter()
            .filter_map(|block| {
                if let Block::List(start, _) = block {
                    *start
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(starts, [5, 8]);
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
    fn moves_list_item_with_children_and_adapts_target_marker() {
        let doc = "- parent\n  - child\n- second\n\n* target 1\n* target 2\n";
        let parsed = parse(doc);
        let units = scan_units(doc, &parsed);
        assert_eq!(units[0].list_depth, 0);
        assert_eq!(units[1].list_depth, 1);
        let target = DropTarget {
            insert_at: units[3].range.end,
            list_context: Some((0, ListMarker::Bullet('*'))),
        };
        let (r, rep, _) =
            plan_move_units(doc, &parsed, &[units[0].range.clone()], &target, false).unwrap();
        let next = apply_plan(doc, r, &rep);
        assert_eq!(
            next,
            "- second\n\n* target 1\n* parent\n  - child\n* target 2\n"
        );
    }

    #[test]
    fn renumbers_ordered_list_and_preserves_task_check_when_moving() {
        let doc = "- [x] Done task\n\n1. One\n2. Two\n";
        let parsed = parse(doc);
        let units = scan_units(doc, &parsed);
        let target = DropTarget {
            insert_at: units[1].range.start,
            list_context: Some((0, ListMarker::Ordered('.'))),
        };
        let (r, rep, _) =
            plan_move_units(doc, &parsed, &[units[0].range.clone()], &target, false).unwrap();
        let next = apply_plan(doc, r, &rep);
        assert_eq!(next, "1. [x] Done task\n2. One\n3. Two\n");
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
}

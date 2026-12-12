//! 块级增量 Markdown 重解析。
//!
//! 常规输入、换行、退格只影响当前顶层块及其相邻空行，不需要重新拼接和解析整篇文档。
//! [`reparse_local`] 仅切片重解析被改动覆盖的局部窗口，并把结果与原有块表、
//! 源码范围、行号、叶子表和空行表精确拼接，产出与全文 [`super::parse`] 逐字段一致的
//! [`Markdown`]；遇到可能影响跨块语义的场景（YAML 属性头、脚注、链接引用定义、围栏边界、
//! HTML 块、目录标题变更等）时安全返回 `None`，回退到全文解析。

use std::ops::Range;

#[cfg(test)]
use super::parse;
use super::{Block, LeafRange, Markdown};

/// 检查一段切片是否包含可能跨越局部窗口边界或影响全局结构的语法。
fn has_global_or_fence_syntax(text: &str) -> bool {
    text.contains("[^")
        || text.contains("```")
        || text.contains("~~~")
        || text.contains("$$")
        || text.contains("\\[")
        || text.contains("\\begin{")
        || text.contains('<')
        || text.contains("]:")
        || text.contains("[toc]")
        || text.contains("[TOC]")
        || text.contains("[[toc]]")
        || text.contains("[[TOC]]")
        || text
            .as_bytes()
            .windows(5)
            .any(|w| w.eq_ignore_ascii_case(b"[toc]"))
}

/// `bytes` 是否以至少一个完整空白行结尾（用于确认窗口与后一块之间仍由空行隔离）。
fn ends_with_blank_line(bytes: &[u8]) -> bool {
    let Some(last_nl) = bytes.len().checked_sub(1).filter(|&i| bytes[i] == b'\n') else {
        return false;
    };
    let mut i = last_nl;
    if i > 0 && bytes[i - 1] == b'\r' {
        i -= 1;
    }
    while i > 0 && matches!(bytes[i - 1], b' ' | b'\t') {
        i -= 1;
    }
    i > 0 && bytes[i - 1] == b'\n'
}

/// `bytes` 是否以至少一个完整空白行开头（用于确认窗口与前一块之间仍由空行隔离）。
fn starts_with_blank_line(bytes: &[u8]) -> bool {
    let mut i = 0;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'\r' {
        i += 1;
    }
    i < bytes.len() && bytes[i] == b'\n'
}

fn shift_byte(at: usize, delta: isize) -> usize {
    usize::try_from(at as isize + delta).unwrap_or(0)
}

fn shift_range(range: &Range<usize>, delta: isize) -> Range<usize> {
    shift_byte(range.start, delta)..shift_byte(range.end, delta)
}

fn is_toc_block(block: &Block) -> bool {
    match block {
        Block::Paragraph(inline) => matches!(
            inline.text.trim().to_ascii_lowercase().as_str(),
            "[toc]" | "[[toc]]"
        ),
        Block::List(None, items) => {
            !items.is_empty() && items.iter().all(|item| item.meta.is_none())
        }
        _ => false,
    }
}

fn block_may_affect_boundary(block: &Block) -> bool {
    matches!(
        block,
        Block::Code { .. }
            | Block::Math(..)
            | Block::Details { .. }
            | Block::Footnote(..)
            | Block::Rule(None)
    )
}

fn continues_or_merges_list(window: &str, prev_ordered: bool) -> bool {
    for line in window.split('\n') {
        let content = line.trim_end_matches('\r');
        if content.trim().is_empty() {
            continue;
        }
        let bytes = content.as_bytes();
        if matches!(bytes.first(), Some(b' ' | b'\t')) {
            return true;
        }
        if !prev_ordered {
            return matches!(bytes.first(), Some(b'-' | b'*' | b'+'))
                && bytes.get(1).is_none_or(|b| matches!(b, b' ' | b'\t'));
        }
        let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
        return (1..=9).contains(&digits)
            && matches!(bytes.get(digits), Some(b'.' | b')'))
            && bytes
                .get(digits + 1)
                .is_none_or(|b| matches!(b, b' ' | b'\t'));
    }
    false
}

struct LocalPlan {
    b0: usize,
    b1: usize,
    main: usize,
    old_start: usize,
    old_end: usize,
    byte_delta: isize,
    line_delta: isize,
    start_line: usize,
    prefix_leaves: usize,
    suffix_leaves: usize,
    local: Markdown,
}

fn plan_local(
    doc: &Markdown,
    old_edit: Range<usize>,
    new_edit: Range<usize>,
    new_len: usize,
    line_of_byte: &impl Fn(usize) -> usize,
    slice: &impl Fn(Range<usize>) -> String,
    max_window_bytes: usize,
) -> Option<LocalPlan> {
    if old_edit.start != new_edit.start || old_edit.end > doc.len || new_edit.end > new_len {
        return None;
    }
    let byte_delta = new_edit.end as isize - old_edit.end as isize;
    if doc.len as isize + byte_delta != new_len as isize {
        return None;
    }
    let main = doc.blank_rows.before_len();
    if main == 0 {
        return None;
    }
    let prop_end = doc.properties.as_ref().map_or(0, |(end, _)| *end);
    if doc.properties.is_some() && old_edit.start < prop_end {
        return None;
    }
    // 不允许编辑与文末脚注定义的原文范围重叠。
    if doc.ranges[main..]
        .iter()
        .any(|r| r.start < old_edit.end && r.end > old_edit.start)
    {
        return None;
    }

    // 确定被编辑覆盖的顶层正文块范围 b0..b1（均在 0..=main 内）。
    let mut b0 = doc.ranges[..main]
        .partition_point(|r| r.end < old_edit.start)
        .min(main);
    // 向前找到与前一块之间存在空行隔离的安全起点（含前一块为列表时先停在空行，稍后再校验首行是否续接列表）。
    while b0 > 0 {
        let gap = doc.blank_rows.before(b0);
        if !gap.is_empty() {
            let gap_start = doc.blank_rows.offsets()[gap.start];
            if gap_start < old_edit.start && gap_start >= prop_end {
                break;
            }
        }
        b0 -= 1;
    }
    if b0 == 0 && doc.properties.is_some() {
        return None;
    }
    let old_start = if b0 == 0 {
        0
    } else {
        doc.blank_rows.offsets()[doc.blank_rows.before(b0).start]
    };

    // 向后找到与后一块之间存在空行隔离的安全终点。
    let mut b1 = doc.ranges[..main]
        .partition_point(|r| r.start <= old_edit.end)
        .max(b0);
    while b1 < main {
        let gap = doc.blank_rows.before(b1);
        if !gap.is_empty() && doc.blank_rows.offsets()[gap.start] > old_edit.end {
            break;
        }
        b1 += 1;
    }
    // 若到达正文末尾且文末存在移位脚注，保守回退全文解析。
    if b1 == main && main < doc.blocks.len() {
        return None;
    }
    let old_end = if b1 < main {
        doc.ranges[b1].start
    } else {
        doc.len
    };
    if old_start > old_edit.start || old_end < old_edit.end {
        return None;
    }
    let new_end = shift_byte(old_end, byte_delta);
    if new_end < old_start
        || new_end > new_len
        || (old_end - old_start).max(new_end - old_start) > max_window_bytes
    {
        return None;
    }
    let editing_closed_fence =
        b1 == b0 + 1 && matches!(&doc.blocks[b0], Block::Code { fence: Some(_), .. });
    // 被替换的旧块若含代码块/公式/HTML/折叠块（已闭合围栏代码块内部编辑除外），保守回退全文解析。
    if !editing_closed_fence && doc.blocks[b0..b1].iter().any(block_may_affect_boundary) {
        return None;
    }
    let old_has_heading = doc.blocks[b0..b1]
        .iter()
        .any(|b| matches!(b, Block::Heading(..)));
    if doc.has_toc && (old_has_heading || doc.blocks[b0..b1].iter().any(is_toc_block)) {
        return None;
    }

    let window_text = slice(old_start..new_end);
    // 局部窗口边界校验：非首块窗口必须仍以空行起头，非尾块窗口必须仍以空行结尾。
    if b0 > 0 && !starts_with_blank_line(window_text.as_bytes()) {
        return None;
    }
    if b1 < main && !ends_with_blank_line(window_text.as_bytes()) {
        return None;
    }
    if b0 > 0
        && let Block::List(prev_start, _) = &doc.blocks[b0 - 1]
        && continues_or_merges_list(&window_text, prev_start.is_some())
    {
        return None;
    }
    if old_start == 0
        && window_text
            .trim_start_matches('\u{feff}')
            .starts_with("---")
    {
        return None;
    }
    if !editing_closed_fence && has_global_or_fence_syntax(&window_text) {
        return None;
    }
    if doc.has_link_defs
        && ((!editing_closed_fence && window_text.contains('['))
            || doc
                .link_def_ranges
                .iter()
                .any(|r| r.start < old_end && r.end > old_start))
    {
        return None;
    }

    let local = super::parse_with_options(&window_text, doc.parse_options);
    if local.blocks.is_empty()
        || local.properties.is_some()
        || local.has_link_defs
        || local.has_toc
        || local.blank_rows.before_len() != local.blocks.len()
    {
        return None;
    }
    if editing_closed_fence {
        if local.blocks.len() != 1
            || !matches!(
                local.blocks.first(),
                Some(Block::Code { fence: Some(_), .. })
            )
            || !local
                .ranges
                .first()
                .and_then(|r| window_text.get(r.clone()))
                .is_some_and(super::transient::is_closed_fence_block)
        {
            return None;
        }
    } else if local.blocks.iter().any(block_may_affect_boundary) {
        return None;
    }
    if b1 < main {
        let local_last_end = old_start + local.ranges.last().map_or(0, |r| r.end);
        let next_start = shift_byte(doc.ranges[b1].start, byte_delta);
        if local_last_end > next_start {
            return None;
        }
        // 当后继块与局部尾块为同类型列表（均有序或均无序），或后继块带前导缩进可能并入列表时回退全文解析。
        if let Block::List(a_start, _) = local.blocks.last().unwrap() {
            if let Block::List(b_start, _) = &doc.blocks[b1]
                && a_start.is_some() == b_start.is_some()
            {
                return None;
            }
            let next_end = shift_byte(doc.ranges[b1].end, byte_delta);
            if next_end <= new_len
                && next_end.saturating_sub(next_start) <= 4096
                && slice(next_start..next_end).starts_with([' ', '\t'])
            {
                return None;
            }
        }
    }
    if doc.has_toc && local.blocks.iter().any(|b| matches!(b, Block::Heading(..))) {
        return None;
    }

    // 检查旧叶子表没有跨过窗口边界的项（用二分定位窗口周边，避免线性扫整篇文档）。
    let prefix_leaves = if b0 == 0 {
        0
    } else {
        let split = doc.ranges[b0].start;
        let idx = doc
            .leaves
            .partition_point(|l| l.range.end <= split && l.range.start < split);
        if doc.leaves.get(idx).is_some_and(|l| l.range.start < split) {
            return None;
        }
        // 前块尾叶（见 `lib.rs` 行尾空白延伸）若跨过 `old_start` 或编辑落在其紧邻的首条空行上，
        // 局部窗口不会重排前块，需回退全文解析以保持 `leaves` 一致。
        let first_gap_row_end = doc
            .blank_rows
            .offsets()
            .get(doc.blank_rows.before(b0).start + 1)
            .copied()
            .unwrap_or(old_start);
        if idx
            .checked_sub(1)
            .and_then(|i| doc.leaves.get(i))
            .is_some_and(|l| {
                l.range.end > old_start
                    || (l.range.end == old_start && old_edit.start < first_gap_row_end)
            })
        {
            return None;
        }
        idx
    };
    let suffix_leaves = if b1 == main {
        doc.leaves.len()
    } else {
        let idx = doc.leaves.partition_point(|l| l.range.start < old_end);
        if let Some(last) = idx.checked_sub(1).and_then(|i| doc.leaves.get(i))
            && last.range.end > old_end
        {
            return None;
        }
        idx
    };

    let start_line = line_of_byte(old_start);
    let old_end_line = if b1 < main {
        doc.lines[b1]
    } else {
        doc.lines.last().copied().unwrap_or(0)
    };
    let new_end_line = line_of_byte(new_end);
    let line_delta = new_end_line as isize - old_end_line as isize;

    // 当后继块存在时，校验局部尾块与后继块之间只隔空行（`local_last_end <= new_end`），
    // 并确保窗口以换行收尾（`new_end == next_start`）。
    if b1 < main && !window_text.ends_with('\n') {
        return None;
    }

    Some(LocalPlan {
        b0,
        b1,
        main,
        old_start,
        old_end,
        byte_delta,
        line_delta,
        start_line,
        prefix_leaves,
        suffix_leaves,
        local,
    })
}

/// 就地执行块级局部增量重解析：直接复用未改动的所有顶层 [`Block`]（零深拷贝），
/// 返回是否成功完成增量更新；无法局部更新时保持 `doc` 不变并返回 `false`。
pub fn reparse_local_in_place(
    doc: &mut Markdown,
    old_edit: Range<usize>,
    new_edit: Range<usize>,
    new_len: usize,
    line_of_byte: impl Fn(usize) -> usize,
    slice: impl Fn(Range<usize>) -> String,
) -> bool {
    reparse_local_bounded(
        doc,
        old_edit,
        new_edit,
        new_len,
        line_of_byte,
        slice,
        usize::MAX,
    )
}

pub(super) fn plain_list_content(raw: &str) -> Option<usize> {
    let first = raw.trim_end_matches(['\r', '\n']);
    // Only single-line text can be proved independent of the other items without reading them.
    let (indent, _, content_at) = super::blocks::parse_list_marker_line(first)?;
    let text = first.get(content_at..)?;
    (indent == 0
        && !text.is_empty()
        && text == text.trim()
        && text.chars().all(|ch| {
            ch == ' '
                || ch.is_alphanumeric()
                || (!ch.is_ascii() && !ch.is_whitespace() && !ch.is_control())
        }))
    .then_some(content_at)
}

fn shift_item(item: &mut super::Item, delta: isize) {
    if let Some(meta) = &mut item.meta {
        meta.range = shift_range(&meta.range, delta);
    }
    if item.task.is_some() {
        item.task_source = shift_byte(item.task_source, delta);
    }
    for block in &mut item.blocks {
        shift_block(block, delta);
    }
}

fn shift_block(block: &mut Block, delta: isize) {
    let inline = |inline: &mut super::Inline| {
        inline.source = shift_byte(inline.source, delta);
    };
    match block {
        Block::Paragraph(text) | Block::Heading(_, text) => inline(text),
        Block::Code { map, fence, .. } => {
            map.shift_source(delta);
            if let Some(fence) = fence {
                *fence = shift_byte(*fence, delta);
            }
        }
        Block::Quote(_, children) | Block::Footnote(_, children) => {
            for child in children {
                shift_block(child, delta);
            }
        }
        Block::List(_, items) => {
            for item in items {
                shift_item(item, delta);
            }
        }
        Block::Table(_, rows, _) => rows.iter_mut().flatten().for_each(inline),
        Block::Details {
            summary, blocks, ..
        } => {
            inline(summary);
            for child in blocks {
                shift_block(child, delta);
            }
        }
        Block::Math(_, at) | Block::Rule(Some(at)) => *at = shift_byte(*at, delta),
        Block::Rule(None) => {}
    }
}

/// 尝试增量更新一个独立的顶层列表项。遇到结构编辑时保留原解析结果，交给外层重解析。
pub fn reparse_list_items_local(
    doc: &mut Markdown,
    old_edit: Range<usize>,
    new_edit: Range<usize>,
    new_len: usize,
    slice: impl Fn(Range<usize>) -> String,
    max_window_bytes: usize,
) -> bool {
    fn plan(
        doc: &Markdown,
        old: &Range<usize>,
        new: &Range<usize>,
        new_len: usize,
        slice: impl Fn(Range<usize>) -> String,
        max_window_bytes: usize,
    ) -> Option<(usize, usize, super::Item, LeafRange, usize, isize)> {
        let delta = new.end as isize - old.end as isize;
        if old.start != new.start
            || old.start > old.end
            || new.start > new.end
            || old.end > doc.len
            || new.end > new_len
            || doc.len.checked_add_signed(delta)? != new_len
            || doc.has_toc
            || doc.has_link_defs
        {
            return None;
        }
        let ranges = &doc.ranges[..doc.blank_rows.before_len()];
        let block_index = ranges.partition_point(|r| r.end <= old.start);
        let base = ranges.get(block_index)?.start;
        if old.start <= base || old.end >= ranges[block_index].end {
            return None;
        }
        let Block::List(_, items) = &doc.blocks[block_index] else {
            return None;
        };
        if items.len() < 3 || items.iter().any(|item| item.meta.is_none()) {
            return None;
        }
        let rel = old.start - base;
        let index = items
            .partition_point(|item| item.meta.as_ref().is_some_and(|meta| meta.range.end < rel));
        // Boundary items may also carry information about adjacent blocks or the list start.
        if index == 0 || index + 1 >= items.len() {
            return None;
        }
        let meta = items[index].meta.as_ref()?;
        let blank_lines_before = items[index].blank_lines_before;
        let start = base + meta.range.start;
        let leaf_index = doc.leaves.partition_point(|leaf| leaf.range.end <= start);
        let previous = doc.leaves.get(leaf_index)?;
        let end = base + meta.range.end;
        let read_end = end.max(previous.range.end);
        let new_end = end.checked_add_signed(delta)?;
        if !meta.plain_line
            || old.end > end
            || meta.range.len().max(new_end.checked_sub(start)?) > max_window_bytes
        {
            return None;
        }
        let raw = slice(start..read_end.checked_add_signed(delta)?);
        let content_at = plain_list_content(&raw)?;
        let text_end = start + raw.trim_end_matches(['\r', '\n']).len();
        if new.start < start + content_at
            || new.end > text_end
            || old.end > text_end.checked_add_signed(-delta)?
        {
            return None;
        }
        let local = super::parse_with_options(&raw, doc.parse_options);
        let [Block::List(_, items)] = local.blocks.as_slice() else {
            return None;
        };
        let [item] = items.as_slice() else {
            return None;
        };
        let [leaf] = local.leaves.as_slice() else {
            return None;
        };
        let mut item = item.clone();
        item.blank_lines_before = blank_lines_before;
        let shift = (start - base) as isize;
        shift_item(&mut item, shift);
        if new_end - start != raw.trim_end_matches(['\r', '\n']).len()
            || item.meta.as_ref()?.range != (meta.range.start..shift_byte(meta.range.end, delta))
        {
            return None;
        }
        if previous.range.start != start + leaf.range.start
            || previous.range.end > read_end
            || shift_byte(previous.range.end, delta) != start + leaf.range.end
        {
            return None;
        }
        let leaf = LeafRange {
            range: start + leaf.range.start..start + leaf.range.end,
            prose: leaf.prose,
            table: leaf.table,
        };
        Some((block_index, index, item, leaf, leaf_index, delta))
    }
    let Some((block_index, index, item, leaf, leaf_index, delta)) =
        plan(doc, &old_edit, &new_edit, new_len, slice, max_window_bytes)
    else {
        return false;
    };
    let block = &mut doc.blocks[block_index];
    let Block::List(_, items) = block else {
        return false;
    };
    items[index] = item;
    if delta != 0 {
        for item in &mut items[index + 1..] {
            shift_item(item, delta);
        }
        doc.ranges[block_index].end = shift_byte(doc.ranges[block_index].end, delta);
        for range in &mut doc.ranges[block_index + 1..] {
            *range = shift_range(range, delta);
        }
        for leaf in &mut doc.leaves[leaf_index + 1..] {
            leaf.range = shift_range(&leaf.range, delta);
        }
        doc.blank_rows.shift_after(old_edit.end, delta);
    }
    doc.leaves[leaf_index] = leaf;
    doc.hashes[block_index] = super::block_hash(block, None);
    doc.len = new_len;
    true
}

/// 在旧、新窗口均不超过 `max_window_bytes` 时尝试就地局部重解析。
/// 窗口超限时在读取切片前返回 `false`，文档保持原样。
pub fn reparse_local_bounded(
    doc: &mut Markdown,
    old_edit: Range<usize>,
    new_edit: Range<usize>,
    new_len: usize,
    line_of_byte: impl Fn(usize) -> usize,
    slice: impl Fn(Range<usize>) -> String,
    max_window_bytes: usize,
) -> bool {
    if reparse_list_items_local(
        doc,
        old_edit.clone(),
        new_edit.clone(),
        new_len,
        &slice,
        max_window_bytes,
    ) {
        return true;
    }
    let Some(plan) = plan_local(
        doc,
        old_edit,
        new_edit,
        new_len,
        &line_of_byte,
        &slice,
        max_window_bytes,
    ) else {
        return false;
    };
    let LocalPlan {
        b0,
        b1,
        main,
        old_start,
        old_end,
        byte_delta,
        line_delta,
        start_line,
        prefix_leaves,
        suffix_leaves,
        local,
    } = plan;
    let local_len = local.blocks.len();

    // 1. 就地替换 blocks 与 hashes（未改动的块零拷贝）。
    if local_len == b1 - b0 {
        for (dst, src) in doc.blocks[b0..b1].iter_mut().zip(local.blocks) {
            *dst = src;
        }
        for (dst, src) in doc.hashes[b0..b1].iter_mut().zip(local.hashes) {
            *dst = src;
        }
    } else {
        doc.blocks.splice(b0..b1, local.blocks);
        doc.hashes.splice(b0..b1, local.hashes);
    }

    // 2. 就地平移并替换 ranges。
    if byte_delta != 0 {
        for range in &mut doc.ranges[b1..main] {
            *range = shift_range(range, byte_delta);
        }
        for range in &mut doc.ranges[main..] {
            if range.start >= old_end {
                *range = shift_range(range, byte_delta);
            }
        }
        for range in &mut doc.link_def_ranges {
            if range.start >= old_end {
                *range = shift_range(range, byte_delta);
            }
        }
    }
    let local_ranges = local
        .ranges
        .into_iter()
        .map(|r| (r.start + old_start)..(r.end + old_start));
    if local_len == b1 - b0 {
        for (dst, src) in doc.ranges[b0..b1].iter_mut().zip(local_ranges) {
            *dst = src;
        }
    } else {
        doc.ranges.splice(b0..b1, local_ranges);
    }

    // 3. 就地平移并替换 lines。
    if line_delta != 0 {
        for l in &mut doc.lines[b1..] {
            *l = usize::try_from(*l as isize + line_delta).unwrap_or(0);
        }
    }
    let local_lines = local.lines.into_iter().map(|l| start_line + l);
    if local_len == b1 - b0 {
        for (dst, src) in doc.lines[b0..b1].iter_mut().zip(local_lines) {
            *dst = src;
        }
    } else {
        doc.lines.splice(b0..b1, local_lines);
    }

    // 4. 就地平移并替换 leaves。
    if byte_delta != 0 {
        for leaf in &mut doc.leaves[suffix_leaves..] {
            leaf.range = shift_range(&leaf.range, byte_delta);
        }
    }
    let local_leaves = local.leaves.into_iter().map(|l| LeafRange {
        range: (l.range.start + old_start)..(l.range.end + old_start),
        prose: l.prose,
        table: l.table,
    });
    if local_leaves.len() == suffix_leaves - prefix_leaves {
        for (dst, src) in doc.leaves[prefix_leaves..suffix_leaves]
            .iter_mut()
            .zip(local_leaves)
        {
            *dst = src;
        }
    } else {
        doc.leaves
            .splice(prefix_leaves..suffix_leaves, local_leaves);
    }

    // 5. 更新 blank_rows：块数和局部空行段长度不变时直接就地平移 offsets，否则重建紧凑表。
    doc.blank_rows.splice_local(
        &local.blank_rows,
        b0,
        b1,
        main,
        local_len,
        old_start,
        byte_delta,
    );

    doc.len = new_len;
    true
}

/// 尝试仅局部重解析本次单一连续编辑区间（`old_edit` -> `new_edit`），返回与全文
/// [`super::parse`] 逐字段一致的新 [`Markdown`]；若编辑可能影响跨块或全局结构则返回 `None`。
///
/// - `old_edit`：编辑前在旧文档中的字节范围。
/// - `new_edit`：编辑后在新文档中的字节范围（要求 `old_edit.start == new_edit.start`）。
/// - `new_len`：新文档总字节数。
/// - `line_of_byte`：返回新文档中任意字节偏移所在的行号（从 0 起）。
/// - `slice`：按字节范围读取新文档切片。
pub fn reparse_local(
    doc: &Markdown,
    old_edit: Range<usize>,
    new_edit: Range<usize>,
    new_len: usize,
    line_of_byte: impl Fn(usize) -> usize,
    slice: impl Fn(Range<usize>) -> String,
) -> Option<Markdown> {
    let mut next = doc.clone();
    reparse_local_in_place(&mut next, old_edit, new_edit, new_len, line_of_byte, slice)
        .then_some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_list_item_fast_path_matches_full_parse_under_a_small_window() {
        let mut source = String::from("intro\r\n\r\n");
        for item in 0..550 {
            use std::fmt::Write;
            write!(source, "{}. 第{item}条记录 🦀\r\n", item + 7).unwrap();
        }
        source.push_str("\r\nend\r\n\r\n");
        let mut doc = parse(&source);
        let mut seed = 10u32;
        for sample in 0..48 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let item = 1 + seed as usize % 548;
            let prefix = format!("{}. 第{item}", item + 7);
            let start = source.find(&prefix).unwrap() + prefix.len();
            let insert = if sample % 2 == 0 { "新" } else { "abc" };
            source.insert_str(start, insert);
            assert!(reparse_list_items_local(
                &mut doc,
                start..start,
                start..start + insert.len(),
                source.len(),
                |range| {
                    assert!(range.len() < 64);
                    source[range].to_owned()
                },
                64,
            ));
            assert_eq!(doc, parse(&source), "item {item}, sample {sample}");
        }
    }

    #[test]
    fn list_item_updates_preserve_nested_code_table_and_task_offsets() {
        use std::fmt::Write;
        let mut source = String::new();
        for index in 0..550 {
            writeln!(source, "- 第{index}条记录").unwrap();
            match index % 5 {
                1 => source.push_str("  - [x] child\n    - grandchild\n"),
                2 => source.push_str("  ```text\n  literal\n  ```\n"),
                3 => source.push_str("  | a | b |\n  | - | - |\n  | c | d |\n"),
                _ => {}
            }
        }
        let mut doc = parse(&source);
        let mut seed = 1234u32;
        for sample in 0..20 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let target = 5 + (seed as usize % 108) * 5;
            let prefix = format!("- 第{target}");
            let start = source.find(&prefix).unwrap() + prefix.len();
            let insert = if sample % 2 == 0 { "新" } else { "abc" };
            source.insert_str(start, insert);
            assert!(reparse_list_items_local(
                &mut doc,
                start..start,
                start..start + insert.len(),
                source.len(),
                |range| source[range].to_owned(),
                64,
            ));
            assert_eq!(doc, parse(&source), "sample {sample}, item {target}");
        }
        let start = source.find("literal").unwrap();
        source.insert(start, 'x');
        assert!(!reparse_list_items_local(
            &mut doc,
            start..start,
            start..start + 1,
            source.len(),
            |range| source[range].to_owned(),
            64,
        ));
        let updated = reparse_local(
            &doc,
            start..start,
            start..start + 1,
            source.len(),
            |byte| source[..byte].bytes().filter(|&b| b == b'\n').count(),
            |range| source[range].to_owned(),
        );
        if let Some(updated) = updated {
            assert_eq!(updated, parse(&source));
        }
    }

    #[test]
    fn item_fast_path_rejects_structure_and_scope_changes() {
        let old = "- first\n- second\n- third\n";
        let mut doc = parse(old);
        let start = old.find("second").unwrap() + 3;
        let mut new = old.to_owned();
        new.insert(start, '\n');
        assert!(!reparse_list_items_local(
            &mut doc,
            start..start,
            start..start + 1,
            new.len(),
            |range| new[range].to_owned(),
            64,
        ));
        assert_eq!(doc, parse(old));
    }

    #[test]
    fn oversized_list_window_is_rejected_before_reading_the_source() {
        let source = format!("# 标题\n\n{}\n结尾。\n", "- 列表条目\n".repeat(10_000));
        let mut parsed = parse(&source);
        let original = parsed.clone();
        let at = source.find("列表").unwrap();
        assert!(!reparse_local_bounded(
            &mut parsed,
            at..at,
            at..at + 1,
            source.len() + 1,
            |_| panic!("oversized window should not need line positions"),
            |_| panic!("oversized window should not read the source"),
            128 * 1024,
        ));
        assert_eq!(parsed, original);
    }

    fn apply_and_check(doc: &str, old_range: Range<usize>, insert: &str, expect_incremental: bool) {
        let prev = parse(doc);
        let mut next = String::with_capacity(doc.len() - old_range.len() + insert.len());
        next.push_str(&doc[..old_range.start]);
        next.push_str(insert);
        next.push_str(&doc[old_range.end..]);
        let new_range = old_range.start..(old_range.start + insert.len());
        let line_of_byte = |b: usize| memchr::memchr_iter(b'\n', &next.as_bytes()[..b]).count();
        let slice = |r: Range<usize>| next[r].to_owned();

        let inc = reparse_local(&prev, old_range, new_range, next.len(), line_of_byte, slice);
        if expect_incremental {
            let inc = inc.expect("expected incremental reparse to succeed");
            let full = parse(&next);
            assert_eq!(inc.blocks, full.blocks, "blocks mismatch for {next:?}");
            assert_eq!(inc.hashes, full.hashes, "hashes mismatch for {next:?}");
            assert_eq!(inc.lines, full.lines, "lines mismatch for {next:?}");
            assert_eq!(inc.ranges, full.ranges, "ranges mismatch for {next:?}");
            assert_eq!(inc.leaves, full.leaves, "leaves mismatch for {next:?}");
            assert_eq!(
                inc.blank_rows, full.blank_rows,
                "blank_rows mismatch for {next:?}"
            );
            assert_eq!(inc.properties, full.properties);
            assert_eq!(inc.len, full.len);
            assert_eq!(inc, full);
        } else {
            assert!(
                inc.is_none(),
                "expected fallback to full parse for {next:?}"
            );
        }
    }

    #[test]
    fn incremental_reparse_matches_full_parse_bit_for_bit() {
        let doc = concat!(
            "---\n",
            "title: 示例文档\n",
            "---\n\n",
            "# 一级标题\n\n",
            "第一段正文，包含 **加粗** 与 $R_0$。\n\n",
            "第二段第一行  \n",
            "第二段第二行\n\n",
            "- 列表甲\n",
            "- 列表乙\n\n",
            "> 引用第一行\n",
            "> 引用第二行\n\n",
            "| 列一 | 列二 |\n",
            "|---|---|\n",
            "| 甲 | 乙 |\n\n",
            "尾段正文。\n\n\n",
            "最后一段。\n",
        );

        // 1. 段中插入中文与空格
        let at = doc.find("包含").unwrap();
        apply_and_check(doc, at..at, "新插入的中文 ", true);

        // 2. 段尾输入空格
        let at = doc.find("。").unwrap() + "。".len();
        apply_and_check(doc, at..at, "   ", true);

        // 3. 段落中间按回车拆成两段
        let at = doc.find("与 $R_0$").unwrap();
        apply_and_check(doc, at..at, "\n\n", true);

        // 4. 在段间空行上输入空格
        let at = doc.find("\n\n\n").unwrap() + 2;
        apply_and_check(doc, at..at, "    ", true);

        // 5. 列表中插入文字与新项
        let at = doc.find("列表甲").unwrap() + "列表甲".len();
        apply_and_check(doc, at..at, "补充\n- 列表插项", true);

        // 6. 引用中修改文字
        let at = doc.find("引用第一行").unwrap() + "引用第一行".len();
        apply_and_check(doc, at..at, " 续写", true);

        // 7. 表格单元格中修改文字
        let at = doc.find("| 甲").unwrap() + "| 甲".len();
        apply_and_check(doc, at..at, "  测试中", true);

        // 8. 末段修改文字
        let at = doc.find("最后一段。").unwrap() + "最后一段".len();
        apply_and_check(doc, at..at, "新增尾部", true);

        // 9. 删除部分文字
        let from = doc.find("，包含").unwrap();
        let to = from + "，包含".len();
        apply_and_check(doc, from..to, "", true);

        // 10. 含 [TOC] 与脚注的文档：编辑普通段落仍走增量且逐字段一致！
        let toc_doc = concat!(
            "---\n",
            "title: 传染病动力学\n",
            "---\n\n",
            "# 标题一\n\n",
            "正文段落内容。\n\n",
            "[TOC]\n\n",
            "## 标题二\n\n",
            "带脚注引用[^km]的段落。\n\n",
            "另一段普通正文。\n\n",
            "[^km]: 脚注定义。\n",
        );
        let at = toc_doc.find("正文段落内容").unwrap() + "正文段落内容".len();
        apply_and_check(toc_doc, at..at, " 增量编辑中", true);

        // 编辑标题（在含 [TOC] 文档中）应安全回退全文解析以刷新目录。
        let at = toc_doc.find("标题一").unwrap() + "标题一".len();
        apply_and_check(toc_doc, at..at, "改名", false);

        // 删除或修改 [TOC] 本身也应安全回退全文解析，同步刷新 has_toc。
        let at_toc = toc_doc.find("[TOC]").unwrap();
        apply_and_check(toc_doc, at_toc..at_toc + "[TOC]".len(), "plain", false);

        // 已有 [TOC] 但尚无标题的文档中新增首个标题时，也应回退全文解析生成目录。
        let empty_toc_doc = "[TOC]\n\nbody text\n";
        let at_body = empty_toc_doc.find("body text").unwrap();
        apply_and_check(
            empty_toc_doc,
            at_body..at_body + "body text".len(),
            "# H1",
            false,
        );

        // 编辑 YAML 头应安全回退全文解析。
        let at = toc_doc.find("传染病").unwrap();
        apply_and_check(toc_doc, at..at, "新", false);

        // 引入代码围栏或脚注引用应安全回退全文解析。
        let at = toc_doc.find("正文段落内容").unwrap();
        apply_and_check(toc_doc, at..at, "```rust\n", false);
        apply_and_check(toc_doc, at..at, "[^new]", false);
    }

    #[test]
    fn incremental_reparse_handles_loose_lists_and_leading_space_blocks() {
        // Fuzz-1 回归 1：空列表项跨空行可能构成 CommonMark 宽松列表，编辑前一块时不得拆成两个独立列表。
        let loose = "前段\n\n*\n\n*  \n\n后段\n";
        let prev = parse(loose);
        let at = loose.find("前段").unwrap();
        let next = "前段加字\n\n*\n\n*  \n\n后段\n";
        let line_of = |b: usize| memchr::memchr_iter(b'\n', &next.as_bytes()[..b]).count();
        if let Some(inc) = reparse_local(
            &prev,
            at..at,
            at..at + "加字".len(),
            next.len(),
            line_of,
            |r| next[r].to_owned(),
        ) {
            assert_eq!(inc, parse(next));
        }

        // 编辑宽松列表本身跨空行后仍与全文解析逐字段一致（含回退）。
        let at_star = loose.find("*\n").unwrap() + 1;
        let next2 = "前段\n\n*  \n\n*  \n\n后段\n";
        let line_of2 = |b: usize| memchr::memchr_iter(b'\n', &next2.as_bytes()[..b]).count();
        if let Some(inc2) = reparse_local(
            &prev,
            at_star..at_star,
            at_star..at_star + 2,
            next2.len(),
            line_of2,
            |r| next2[r].to_owned(),
        ) {
            assert_eq!(inc2, parse(next2));
        }

        // Fuzz-1 回归 2：列表块之后紧跟带前导空格的普通段落时，不得因空行缝隙错位。
        let indented = "标题\n\n*\n*  \n *\n\n **\n尾段\n";
        let prev3 = parse(indented);
        let at_item = indented.find("*\n*").unwrap() + 1;
        let next3 = "标题\n\n*甲\n*  \n *\n\n **\n尾段\n";
        let line_of3 = |b: usize| memchr::memchr_iter(b'\n', &next3.as_bytes()[..b]).count();
        if let Some(inc3) = reparse_local(
            &prev3,
            at_item..at_item,
            at_item..at_item + "甲".len(),
            next3.len(),
            line_of3,
            |r| next3[r].to_owned(),
        ) {
            assert_eq!(inc3, parse(next3));
        }
    }

    #[test]
    fn incremental_reparse_works_with_link_ref_defs_unless_window_touches_links() {
        let doc = concat!(
            "# 标题\n\n",
            "- 第一项\n  - 子项\n\n",
            "普通段落内容。\n\n",
            "[commonmark]: https://commonmark.org\n",
        );
        // 编辑列表项（窗口不含 `[` 也不触碰定义行）应走同步增量重解析且与全文等价。
        let at_list = doc.find("子项").unwrap() + "子项".len();
        apply_and_check(doc, at_list..at_list, "\n    - 孙项", true);

        // 在普通段落里输入方括号语法或编辑定义行本身应安全回退全文解析。
        let at_para = doc.find("普通段落内容").unwrap();
        apply_and_check(doc, at_para..at_para, "[commonmark] ", false);
        let at_def = doc.find("https://commonmark.org").unwrap();
        apply_and_check(doc, at_def..at_def, "docs/", false);
    }

    #[test]
    fn incremental_reparse_handles_eof_empty_leaves_and_trailing_blank_in_prev_block() {
        let quote_eof = "- 一级\n\n> ";
        apply_and_check(quote_eof, quote_eof.len()..quote_eof.len(), "**", true);

        let list_eof = "- 一级\n\n- ";
        apply_and_check(list_eof, list_eof.len()..list_eof.len(), "**", true);

        let trailing_empty_item = "- 一级\n- \n\n段落\n";
        let at = trailing_empty_item.find("段落").unwrap();
        apply_and_check(trailing_empty_item, at..at, "**", true);
    }

    #[test]
    fn incremental_reparse_handles_paragraphs_adjacent_to_lists_and_closed_fences() {
        let doc = concat!(
            "---\n",
            "title: 测试\n",
            "---\n\n",
            "- 列表甲\n",
            "- 列表乙\n\n",
            "列表后的正文段落。\n\n",
            "```rust\n",
            "let x = 1;\n",
            "```\n\n",
            "- 无序一\n\n",
            "1. 有序二\n",
        );
        // 带 YAML 头 + 列表之后的段落仍走局部增量解析，不回退整篇。
        let at_para = doc.find("正文段落").unwrap();
        apply_and_check(doc, at_para..at_para, "新增", true);

        // 在紧跟列表的段落首字节插入 `- ` 时：包含前列表的窗口可直接得出与全文一致的结果。
        let at_para_start = doc.find("列表后的正文段落").unwrap();
        apply_and_check(doc, at_para_start..at_para_start, "- ", true);

        // 在隔空行列表之后修改为缩进续行（`b0` 未包含前列表）时，安全回退全文解析并保持一致。
        let indented_after_list = "- 列表甲\n\n前缀 正文段落。\n";
        let at_prefix = indented_after_list.find("前缀").unwrap();
        apply_and_check(indented_after_list, at_prefix..at_prefix, "    ", true);
        let after_second_blank = "- 列表甲\n\n正文一。\n\n正文二。\n";
        let at_first = after_second_blank.find("正文一").unwrap();
        apply_and_check(after_second_blank, at_first..at_first, "  ", true);

        // 编辑已闭合围栏代码块内部直接走局部增量解析；若把闭围栏删残则安全回退全文解析。
        let at_code = doc.find("let x = 1;").unwrap() + "let x = 1".len();
        apply_and_check(doc, at_code..at_code, "23", true);
        let at_close = doc.rfind("```").unwrap();
        apply_and_check(doc, at_close..at_close + 1, "", false);

        // 不同类型列表（无序 + 有序）相邻时互不合并，各自保持独立增量解析。
        let at_unordered = doc.find("无序一").unwrap();
        apply_and_check(doc, at_unordered..at_unordered, "补充", true);
        let at_ordered = doc.find("有序二").unwrap();
        apply_and_check(doc, at_ordered..at_ordered, "补充", true);

        // 带文末移位脚注与文末空行的文档编辑无全局语法的隔离段落时，incremental blank_rows 仍与全文解析一致。
        let with_footnote_tail =
            "ref[^1]\n\nmid paragraph\n\nthird paragraph\n\n[^1]: note\n\nlast paragraph\n\n";
        let at_mid = with_footnote_tail.find("mid").unwrap() + "mid".len();
        apply_and_check(with_footnote_tail, at_mid..at_mid, " updated", true);

        // 前块尾叶向空行延伸的空格上继续插入空格时，安全回退全文解析，leaves 与全文严格一致。
        let extended_leaf_gap = "第一段\n   \n **粗体** 文本。\n";
        let at_space = extended_leaf_gap.find("   ").unwrap() + 3;
        apply_and_check(extended_leaf_gap, at_space..at_space, " ", false);
    }
}

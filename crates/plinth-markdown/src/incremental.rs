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

/// 局部窗口仍以 LF 划定前后边界，含单独的 CR 时交给全文解析。
fn has_bare_cr(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .enumerate()
        .any(|(i, &b)| b == b'\r' && bytes.get(i + 1) != Some(&b'\n'))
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

fn block_has_footnote_ref(block: &Block) -> bool {
    let mut found = false;
    block.visit_inlines(&mut |inline| {
        if inline
            .runs
            .iter()
            .any(|r| r.style.flags & super::Style::NOTE != 0)
        {
            found = true;
        }
    });
    found
}

fn changes_previous_list(window: &str, prev_ordered: bool, old_gap: usize) -> bool {
    let mut gap = 0;
    for line in window.split_inclusive('\n') {
        let content = line.trim_end_matches(['\r', '\n']);
        if content.trim_matches([' ', '\t']).is_empty() {
            gap += line.len();
            continue;
        }
        // 顶层列表的范围还包括分隔空行。即使下一段仍然是同一个标题，
        // 空行的字节数变化也会使左侧缓存失效。
        if gap != old_gap || content.starts_with([' ', '\t']) {
            return true;
        }
        return crate::list_syntax::strip_list_prefix_allow_bare(content, Some(prev_ordered))
            .is_some();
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
    opening_updates: Vec<usize>,
    local: Markdown,
}

#[derive(Clone, Copy)]
struct Window {
    limit: usize,
    editing: bool,
}

fn plan_local(
    doc: &Markdown,
    old_edit: Range<usize>,
    new_edit: Range<usize>,
    new_len: usize,
    line_of_byte: &impl Fn(usize) -> usize,
    slice: &impl Fn(Range<usize>) -> String,
    window: Window,
) -> Option<LocalPlan> {
    let max_window_bytes = window.limit;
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
    if doc.properties.is_some()
        && (old_edit.start < prop_end || doc.ranges.first().is_none_or(|r| r.end > prop_end))
    {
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
    let mut b1 = doc.ranges[..main]
        .partition_point(|r| r.start <= old_edit.end)
        .max(b0);
    // 删空段落会让两侧重新相邻，甚至合成同一列表。把相邻块一并交给原有的
    // 窗口边界与预算检查，避免只重解析一段没有任何块的空白。
    if new_edit.is_empty()
        && !old_edit.is_empty()
        && let Some(i) = b1.checked_sub(1)
        && matches!(doc.blocks[i], Block::Paragraph(_))
        && let Some(range) = doc.ranges.get(i)
        && old_edit.start == range.start
        && range.len() <= max_window_bytes
        && (old_edit.end >= range.end
            || slice(new_edit.end..shift_byte(range.end, byte_delta))
                .trim()
                .is_empty())
    {
        // 列表的原文范围可能已包含分隔空行，此时 b0 本身就是前一块。
        b0 = b0.min(i.saturating_sub(1));
        b1 = (b1 + 1).min(main);
    }
    // 向前找到与前一块之间存在空行隔离的安全起点（含前一块为列表时先停在空行，稍后再校验首行是否续接列表）。
    while b0 > 0 {
        if b0 == 1 && doc.properties.is_some() {
            break;
        }
        let gap = doc.blank_rows.before(b0);
        if !gap.is_empty() {
            let gap_start = doc.blank_rows.offsets()[gap.start];
            if gap_start < old_edit.start && gap_start >= prop_end {
                break;
            }
        }
        b0 -= 1;
    }
    // 只剩属性头和空白时，正文起点恰等于 main，那里没有旧块也没有
    // 旧叶子可分割。插入首段交给完整解析，不能借用文末脚注的范围。
    if b0 >= main || (b0 == 0 && doc.properties.is_some()) {
        return None;
    }
    let after_front_matter = b0 == 1 && doc.properties.is_some();
    let old_start = if b0 == 0 {
        0
    } else if after_front_matter && doc.blank_rows.before(1).is_empty() {
        prop_end
    } else {
        doc.blank_rows.offsets()[doc.blank_rows.before(b0).start]
    };

    // 向后找到与后一块之间存在空行隔离的安全终点。
    while b1 < main {
        let gap = doc.blank_rows.before(b1);
        if !gap.is_empty() && doc.blank_rows.offsets()[gap.start] > old_edit.end {
            break;
        }
        b1 += 1;
    }
    let (old_end, next_footnote_end) = if b1 < main {
        (doc.ranges[b1].start, None)
    } else if main < doc.blocks.len() {
        doc.ranges[main + 1..]
            .iter()
            .filter(|r| !r.is_empty() && r.start > old_edit.end)
            .min_by_key(|r| r.start)
            .map_or((doc.len, None), |r| (r.start, Some(r.end)))
    } else {
        (doc.len, None)
    };
    if old_start > old_edit.start || old_end < old_edit.end {
        return None;
    }
    // 脚注统一移到语法树末尾，源码中的脚注后面却仍可能有正文。
    // 将要替换的每个正文块都必须在本次重解析窗口内，否则回退到全文解析。
    if doc.ranges[b0..b1]
        .iter()
        .any(|r| r.start < old_start || r.end > old_end)
    {
        return None;
    }
    // 窗口不得覆盖任何脚注定义，否则回退全文解析。
    if main < doc.blocks.len()
        && doc.ranges[main + 1..]
            .iter()
            .any(|r| !r.is_empty() && r.start < old_end && r.end > old_start)
    {
        return None;
    }
    let at_eof = old_end == doc.len;
    let new_end = shift_byte(old_end, byte_delta);
    if new_end < old_start
        || new_end > new_len
        || (old_end - old_start).max(new_end - old_start) > max_window_bytes
    {
        return None;
    }
    // 若含脚注的文档修改了已有脚注引用的块，回退全文解析以保持脚注编号与回跳一致。
    if main < doc.blocks.len() && doc.blocks[b0..b1].iter().any(block_has_footnote_ref) {
        return None;
    }
    let editing_closed_fence =
        b1 == b0 + 1 && matches!(&doc.blocks[b0], Block::Code { fence: Some(_), .. });
    let editing_closed_math = b1 == b0 + 1
        && matches!(&doc.blocks[b0], Block::Math(..))
        && doc.parse_options.effective().math_enabled;
    let editing_closed_block = editing_closed_fence || editing_closed_math;
    // 被替换的旧块若含代码块/公式/HTML/折叠块（已闭合围栏代码块或数学块内部编辑除外），保守回退全文解析。
    if !editing_closed_block && doc.blocks[b0..b1].iter().any(block_may_affect_boundary) {
        return None;
    }
    let old_has_heading = doc.blocks[b0..b1]
        .iter()
        .any(|b| matches!(b, Block::Heading(..)));
    if doc.has_toc && (old_has_heading || doc.blocks[b0..b1].iter().any(is_toc_block)) {
        return None;
    }

    let window_text = slice(old_start..new_end);
    if has_bare_cr(window_text.as_bytes())
        || (b0 > 0
            && doc.ranges[b0 - 1].end < old_start
            && has_bare_cr(slice(doc.ranges[b0 - 1].end..old_start).as_bytes()))
    {
        return None;
    }
    // 局部窗口边界校验：非首块窗口必须仍以空行起头（紧接 YAML 属性头后的首块除外），非文末窗口必须仍以空行结尾。
    if b0 > 0
        && !starts_with_blank_line(window_text.as_bytes())
        && !(after_front_matter
            && old_start == prop_end
            && !window_text
                .trim_start_matches([' ', '\t', '\u{feff}'])
                .starts_with("---"))
    {
        return None;
    }
    if !at_eof && !ends_with_blank_line(window_text.as_bytes()) {
        return None;
    }
    if b0 > 0
        && let Block::List(prev_start, _) = &doc.blocks[b0 - 1]
        // 自动目录只借用列表显示。它的原文仍是一段 [TOC]，不占用段间空行。
        && !(doc.has_toc && is_toc_block(&doc.blocks[b0 - 1]))
        && changes_previous_list(
            &window_text,
            prev_start.is_some(),
            doc.ranges[b0 - 1].end.saturating_sub(old_start),
        )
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
    if !editing_closed_block && has_global_or_fence_syntax(&window_text) {
        return None;
    }
    let mut opening_updates = Vec::new();
    let mut scope = None;
    if doc.has_link_defs {
        let index = doc.reference_index.as_ref()?;
        // 改动覆盖定义本身或其容器时，文档里任何一处引用都可能换目标。
        let first = doc.link_def_ranges.partition_point(|r| r.end <= old_start);
        if doc
            .link_def_ranges
            .get(first)
            .is_some_and(|r| r.start < old_end)
        {
            return None;
        }
        opening_updates = index.plan(old_start..old_end, &window_text)?;
        if !opening_updates.is_empty() {
            scope = Some(index.scope.clone());
        }
    }

    let mode = if window.editing {
        super::ParseMode::Editing(new_edit.end - old_start)
    } else {
        super::ParseMode::Document
    };
    let local = super::parse_with_scope(&window_text, doc.parse_options, mode, scope);
    if local.blocks.is_empty()
        || local.properties.is_some()
        || local.has_cross_block_html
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
    } else if editing_closed_math {
        if local.blocks.len() != 1
            || !matches!(local.blocks.first(), Some(Block::Math(..)))
            || !local
                .ranges
                .first()
                .and_then(|r| window_text.get(r.clone()))
                .is_some_and(super::transient::is_closed_math_block)
        {
            return None;
        }
    } else if local.blocks.iter().any(block_may_affect_boundary) {
        return None;
    }
    if !at_eof {
        let local_last_end = old_start + local.ranges.last().map_or(0, |r| r.end);
        if local_last_end > new_end {
            return None;
        }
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
            // 无法在预算内检查缩进时，不能假定后段仍在列表外。
            if next_end > new_len
                || next_end.saturating_sub(next_start) > 4096
                || slice(next_start..next_end).starts_with([' ', '\t'])
            {
                return None;
            }
        }
    } else if !at_eof {
        let next_old_end = next_footnote_end?;
        let next_end = shift_byte(next_old_end, byte_delta);
        if next_end > new_len
            || next_end.saturating_sub(new_end) > 4096
            || slice(new_end..next_end).starts_with([' ', '\t'])
        {
            return None;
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
    let suffix_leaves = if at_eof {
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
    let line_delta = if b1 < main {
        let old_end_line = doc.lines[b1];
        let new_end_line = line_of_byte(new_end);
        new_end_line as isize - old_end_line as isize
    } else if main < doc.blocks.len() {
        // `doc.lines[main..]` 记录整篇文档总换行数（`line_of_byte(doc.len)`）。
        let old_total_lines = doc.lines[main];
        let new_total_lines = line_of_byte(new_len);
        new_total_lines as isize - old_total_lines as isize
    } else {
        0
    };

    // 当后继块或文末脚注存在时，确保窗口以换行收尾（`new_end == next_start`）。
    if !at_eof && !window_text.ends_with('\n') {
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
        opening_updates,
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
    let parsed = crate::list_syntax::parse_list_line_no_quote(first)?;
    let content_at = parsed.body_start();
    let text = first.get(content_at..)?;
    // 单词末尾的句点不改变列表结构。数字后的句点可能是嵌套有序项的标记。
    let text = text
        .strip_suffix('.')
        .filter(|stem| stem.ends_with(char::is_alphabetic))
        .unwrap_or(text);
    (parsed.indent_cols == 0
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
        // 此处只移动被编辑项之后的内容，不可能有实际文字仍在整个列表的原点。
        // 自动补出的 Details 摘要没有原文，保留空映射与零偏移。
        if inline.source != 0 || inline.map.first().is_some() {
            inline.source = shift_byte(inline.source, delta);
        }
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
        let current = ranges.get(block_index)?;
        let base = current.start;
        // 未完成的 HTML 表格等可能将多个顶层块映射到同一段原文。
        // 只替换其中一项会把其余块的起点和内容哈希留在旧版本。
        if old.start <= base
            || old.end >= current.end
            || block_index > 0 && ranges[block_index - 1].end > base
            || ranges
                .get(block_index + 1)
                .is_some_and(|next| next.start < current.end)
        {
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
        // 编辑必须同时落在新旧正文内。删去标记后的空格会让原有的同级项
        // 成为子项。开启标记空格显示时，叶子的起点不一定随语法内容列移动。
        let old_content = start + usize::from(meta.plain_content_start?);
        if old.start < old_content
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
            kind: leaf.kind,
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
    // 两侧都通过 plain_list_content，不能增删图像、围栏和折叠块。
    items[index] = item;
    if delta != 0 {
        // 简单列表行只含普通文字，本行不会新增或移除公式候选。
        let start = doc.double_dollars.partition_point(|&i| i < old_edit.end);
        for offset in &mut doc.double_dollars[start..] {
            *offset = shift_byte(*offset, delta);
        }
        doc.render_index.shift_list_links(
            block_index,
            old_edit.end - doc.ranges[block_index].start,
            delta,
        );
        for item in &mut items[index + 1..] {
            shift_item(item, delta);
        }
        let main = doc.blank_rows.before_len();
        doc.ranges[block_index].end = shift_byte(doc.ranges[block_index].end, delta);
        for range in &mut doc.ranges[block_index + 1..main] {
            *range = shift_range(range, delta);
        }
        for range in &mut doc.ranges[main..] {
            if range.start >= old_edit.end {
                *range = shift_range(range, delta);
            }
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
    reparse_window(
        doc,
        old_edit,
        new_edit,
        new_len,
        line_of_byte,
        slice,
        Window {
            limit: max_window_bytes,
            editing: false,
        },
    )
}

/// 可编辑预览的局部解析。只在本次修改的末尾允许短暂的未完成标记。
pub fn reparse_for_editing(
    doc: &mut Markdown,
    old_edit: Range<usize>,
    new_edit: Range<usize>,
    new_len: usize,
    line_of_byte: impl Fn(usize) -> usize,
    slice: impl Fn(Range<usize>) -> String,
    max_window_bytes: usize,
) -> bool {
    reparse_window(
        doc,
        old_edit,
        new_edit,
        new_len,
        line_of_byte,
        slice,
        Window {
            limit: max_window_bytes,
            editing: true,
        },
    )
}

impl Markdown {
    /// Verify an untouched rule across one edit without cloning or publishing
    /// the shared tree. A byte map alone cannot prove ownership. Removing a
    /// blank line can turn a rule into a Setext heading.
    pub fn retained_rule(
        &self,
        block: usize,
        old_edit: Range<usize>,
        new_edit: Range<usize>,
        line_of_byte: impl Fn(usize) -> usize,
        slice: impl Fn(Range<usize>) -> String,
        limit: usize,
    ) -> Option<Range<usize>> {
        if self.has_transient_blocks
            || self.has_cross_block_html
            || block >= self.blank_rows.before_len()
            || !matches!(self.blocks.get(block), Some(Block::Rule(Some(_))))
            || old_edit.start > old_edit.end
            || new_edit.start > new_edit.end
            || old_edit.start != new_edit.start
            || old_edit.end > self.len
        {
            return None;
        }
        let len = self
            .len
            .checked_sub(old_edit.len())?
            .checked_add(new_edit.len())?;
        let original = &self.ranges[block];
        let mapped = if original.end <= old_edit.start {
            original.clone()
        } else if old_edit.end <= original.start {
            shift_range(original, new_edit.end as isize - old_edit.end as isize)
        } else {
            return None;
        };
        let plan = |a, b| {
            plan_local(
                self,
                a,
                b,
                len,
                &line_of_byte,
                &slice,
                Window {
                    limit,
                    editing: true,
                },
            )
        };
        let proof = plan(old_edit.clone(), new_edit.clone()).or_else(|| {
            // An indented rule just beyond the window would leave trailing
            // indentation after the last newline. Include the marker in the
            // proof instead, under the same bound and boundary checks.
            if original.start <= old_edit.end
                || original.start - old_edit.start > limit
                || mapped.start - new_edit.start > limit
                || slice(mapped.start - 1..mapped.start) != " "
            {
                return None;
            }
            plan(old_edit.start..original.start, new_edit.start..mapped.start)
        })?;
        if !(proof.b0..proof.b1).contains(&block) {
            return Some(mapped);
        }
        let local = &proof.local;
        let at = mapped.start.checked_sub(proof.old_start)?;
        let i = local.ranges.partition_point(|r| r.start < at);
        (local.ranges.get(i)?.start == at && matches!(local.blocks.get(i)?, Block::Rule(Some(_))))
            .then(|| shift_range(&local.ranges[i], proof.old_start as isize))
    }
}

fn reparse_window(
    doc: &mut Markdown,
    old_edit: Range<usize>,
    new_edit: Range<usize>,
    new_len: usize,
    line_of_byte: impl Fn(usize) -> usize,
    slice: impl Fn(Range<usize>) -> String,
    window: Window,
) -> bool {
    // 临时拆开的围栏可能一直延伸到文末，不能只替换新光标附近的块。
    if doc.has_transient_blocks || doc.has_cross_block_html {
        return false;
    }
    if reparse_list_items_local(
        doc,
        old_edit.clone(),
        new_edit.clone(),
        new_len,
        &slice,
        window.limit,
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
        window,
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
        opening_updates,
        local,
    } = plan;
    let local_len = local.blocks.len();
    doc.has_transient_blocks = local.has_transient_blocks;
    if let Some(index) = &mut doc.reference_index {
        index.update(old_start..old_end, opening_updates, byte_delta);
    }

    // 同一窗口一次性替换，保留首尾未受影响的候选。所有可能失败的检查均已完成。
    if !doc.double_dollars.is_empty() || !local.double_dollars.is_empty() {
        let from = doc.double_dollars.partition_point(|&i| i < old_start);
        let to = doc.double_dollars.partition_point(|&i| i < old_end);
        if byte_delta != 0 {
            for offset in &mut doc.double_dollars[to..] {
                *offset = shift_byte(*offset, byte_delta);
            }
        }
        doc.double_dollars.splice(
            from..to,
            local.double_dollars.into_iter().map(|i| i + old_start),
        );
    }

    doc.render_index
        .replace(b0, &doc.blocks[b0..b1], local_len, local.render_index);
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
        let first = doc.link_def_ranges.partition_point(|r| r.start < old_end);
        for range in &mut doc.link_def_ranges[first..] {
            *range = shift_range(range, byte_delta);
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
        kind: l.kind,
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
    let at_eof = old_end == doc.len;
    doc.blank_rows.splice_local(
        &local.blank_rows,
        b0,
        b1,
        main,
        local_len,
        old_start,
        byte_delta,
        at_eof,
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
    fn tab_after_closing_fence_cannot_take_the_following_heading() {
        for eol in ["\n", "\r\n"] {
            for fence in ["```", "~~~"] {
                let before = format!("{fence}txt{eol}内容{eol}  {fence} {eol}{eol}# 后文");
                let at = before.rfind(fence).unwrap() + fence.len() + 1;
                let mut after = before.clone();
                after.insert(at, '\t');
                let expected = parse(&after);
                assert!(
                    matches!(expected.blocks.as_slice(),
                        [Block::Code {text, ..}, Block::Heading(1, ..)] if text == "内容"
                    ),
                    "{after:?}"
                );
                let range = crate::code_fences(&after).next().unwrap();
                assert_eq!(range.source.end, at + 1);
                assert_eq!(range.info.as_ref(), "txt");
                let mut html = String::new();
                pulldown_cmark::html::push_html(
                    &mut html,
                    crate::source_events_with(&after, Default::default()).map(|(event, _)| event),
                );
                assert!(html.contains("</code></pre>\n<h1>后文</h1>"), "{html:?}");
                assert_eq!(
                    crate::parse_for_editing(&after, Default::default(), 2),
                    expected
                );
                apply_and_check(&before, at..at, "\t", true);
                apply_and_check(&after, at..at + 1, "", true);
            }
        }
    }

    #[test]
    fn only_tabs_on_actual_closing_fences_are_ignored() {
        let source = "````text\n```\t\n内文````\t\n    ````\t\n````\t \n\n> ~~~\n> 代码\n> ~~~\t\n> 后文\n\n- ```\n  代码\n  ```\t\n  后文";
        let fences: Vec<_> = crate::code_fences(source).collect();
        assert_eq!(fences.len(), 3);
        assert_eq!(
            &source[fences[0].content.clone().unwrap()],
            "```\t\n内文````\t\n    ````\t\n"
        );
        for fence in &fences {
            assert!(!source[fence.source.clone()].contains("后文"));
        }
        let doc = parse(source);
        assert!(matches!(&doc.blocks[0], Block::Code {text,..}
            if text == "```\t\n内文````\t\n    ````\t"));
        // 文件末尾没有真正闭合时，守住代码里的制表符。
        for raw in ["````\n```\t", "```\n内文```\t", "~~~\n    ~~~\t"] {
            let doc = parse(raw);
            assert!(
                matches!(&doc.blocks[0], Block::Code {text,..} if text.ends_with('\t')),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn editing_another_block_clears_the_previous_transient_fence() {
        let old = "```\n\nnext\n\nbody\n\nlast";
        let new = format!("{old}!");
        let opts = crate::ParseOptions::default();
        let mut doc = crate::parse_for_editing(old, opts, 3);
        assert_ne!(doc.blocks, crate::parse_with_options(old, opts).blocks);
        let local = reparse_for_editing(
            &mut doc,
            old.len()..old.len(),
            old.len()..new.len(),
            new.len(),
            |at| new[..at].matches('\n').count(),
            |range| new[range].to_owned(),
            65536,
        );
        if !local {
            doc = crate::parse_for_editing(&new, opts, new.len());
        }
        assert_eq!(doc, crate::parse_with_options(&new, opts));
    }

    #[test]
    fn list_item_updates_preserve_nested_code_table_and_task_offsets() {
        use std::fmt::Write;
        let mut source = String::new();
        for index in 0..550 {
            let suffix = if index % 2 == 0 { "." } else { "" };
            writeln!(source, "- 第{index}条记录{suffix}").unwrap();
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
    fn edits_between_list_items_never_slice_the_following_item() {
        for eol in ["\n", "\r\n"] {
            let old = "- 1\n\n\n\n- 2\n- ".replace('\n', eol);
            let at = 3 + 2 * eol.len();
            for insert in ["文", "🦀", "a", "两个字"] {
                let mut doc = parse(&old);
                let mut new = old.clone();
                new.insert_str(at, insert);
                let range = at..at + insert.len();
                assert!(!reparse_list_items_local(
                    &mut doc,
                    at..at,
                    range.clone(),
                    new.len(),
                    |r| panic!("reading an unrelated item at {r:?} for {insert:?}"),
                    64,
                ));
                assert_eq!(doc, parse(&old));
                if let Some(parsed) = reparse_local(
                    &doc,
                    at..at,
                    range,
                    new.len(),
                    |byte| new[..byte].bytes().filter(|&b| b == b'\n').count(),
                    |r| new[r].to_owned(),
                ) {
                    assert_eq!(parsed, parse(&new));
                }
            }
        }
    }

    #[test]
    fn editing_a_list_does_not_move_synthetic_text_or_ignore_overlapping_html() {
        for source in [
            "-\n- b\n- <details>",
            "- 前\n- b\n- <details>内容</details>",
        ] {
            let at = source.find('b').unwrap();
            apply_and_check(source, at..at + 1, "🐵", true);
        }
        let old = "<table>\n\n-\n- c\n-";
        let at = old.find('c').unwrap() + 1;
        let mut new = old.to_owned();
        new.insert(at, '中');
        let doc = parse(old);
        if let Some(updated) = reparse_local(
            &doc,
            at..at,
            at..at + 3,
            new.len(),
            |pos| new[..pos].matches('\n').count(),
            |r| new[r].to_owned(),
        ) {
            assert_eq!(updated, parse(&new));
        }
    }

    #[test]
    fn removing_or_editing_inside_cross_block_html_does_not_keep_stale_styles() {
        for open in ["<i>", "<div align=\"center\">", "<a id=\"target\">"] {
            let old = format!("前文\n\n{open}\n\n甲\n\n乙\n\n- a\n- b\n- c");
            for (at, n, insert) in [
                (old.find('<').unwrap(), 1, ""),
                (old.find('乙').unwrap(), 0, "新"),
                (old.rfind('b').unwrap(), 0, "新"),
            ] {
                let mut source = old.clone();
                source.replace_range(at..at + n, insert);
                if let Some(local) = reparse_local(
                    &parse(&old),
                    at..at + n,
                    at..at + insert.len(),
                    source.len(),
                    |pos| source[..pos].matches('\n').count(),
                    |r| source[r].to_owned(),
                ) {
                    assert_eq!(local, parse(&source), "{open} {at}");
                }
            }
        }
        for old in [
            "<i>第一段</i>\n\n第二段\n\n第三段",
            "<div>\n第一段\n\n第二段\n\n第三段",
        ] {
            let at = old.find("第三").unwrap();
            apply_and_check(old, at..at, "新", true);
        }
    }

    #[test]
    fn shrinking_a_list_prefix_can_adopt_the_following_sibling() {
        use crate::{ParseOptions, parse_for_editing};
        for eol in ["\n", "\r\n"] {
            for (marked, remove) in [
                ("- 一\n- | 二\n  - 子\n- 三", 1),
                ("- 一\n- |  二\n  - 子\n- 三", 2),
                ("1. 一\n2. | 二\n   1. 子\n3. 三", 1),
                ("- 一\n- | [x] 二\n  - 子\n- 三", 1),
                ("- 一\n-|\t 二\n  - 子\n- 三", 1),
            ] {
                let marked = marked.replace('\n', eol);
                let start = marked.find('|').unwrap();
                let old = marked.replace('|', "");
                let range = start..start + remove;
                let mut text = old.clone();
                text.replace_range(range.clone(), "");
                for show_marker_spaces in [true, false] {
                    let opts = ParseOptions {
                        show_marker_spaces,
                        ..Default::default()
                    };
                    let mut doc = parse_for_editing(&old, opts, range.end);
                    let slice = |r: Range<usize>| text[r].to_owned();
                    assert!(
                        !reparse_list_items_local(
                            &mut doc,
                            range.clone(),
                            start..start,
                            text.len(),
                            slice,
                            64
                        ),
                        "{marked:?} {show_marker_spaces}"
                    );
                    assert_eq!(doc, parse_for_editing(&old, opts, range.end));
                    // 只重算一个列表项不够，但整个列表仍能在预算内重算。
                    assert!(reparse_for_editing(
                        &mut doc,
                        range.clone(),
                        start..start,
                        text.len(),
                        |pos| text[..pos].matches('\n').count(),
                        slice,
                        1024
                    ));
                    assert_eq!(doc, parse_for_editing(&text, opts, start));
                    let Block::List(_, items) = &doc.blocks[0] else {
                        panic!("{text:?}")
                    };
                    assert_eq!(items.len(), 3, "{text:?}");
                    assert!(
                        matches!(items[1].blocks.last(), Some(Block::List(_, children)) if children.len() == 1),
                        "{text:?}"
                    );
                }
            }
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
    fn editing_prose_after_a_generated_toc_stays_local() {
        for eol in ["\n", "\r\n"] {
            for mark in ["[TOC]", "[[toc]]"] {
                let doc =
                    format!("# 目录\n\n{mark}\n\n第一段\n\n- 甲\n\n# 后文").replace('\n', eol);
                let at = doc.find("第一段").unwrap() + "第一段".len();
                let prev = parse(&doc);
                assert!(prev.has_toc && matches!(prev.blocks[1], Block::List(None, _)));
                apply_and_check(&doc, at..at, " 新", true);
                // The ordinary list after the generated one still owns its
                // trailing blank. A change to that gap must invalidate it.
                let gap = doc.rfind("# 后文").unwrap() - eol.len();
                apply_and_check(&doc, gap..gap, " ", false);
            }
        }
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
            assert_eq!(inc.double_dollars, full.double_dollars);
            assert_eq!(inc.properties, full.properties);
            assert_eq!(inc.len, full.len);
            let mut found = Vec::new();
            inc.visit_link_ranges(|i, r, t| {
                assert_eq!(i, found.len());
                found.push((r, t.clone()));
            });
            assert_eq!(found, full.links_with_ranges());
            assert_eq!(inc, full);
        } else {
            assert!(
                inc.is_none(),
                "expected fallback to full parse for {next:?}"
            );
        }
    }

    #[test]
    fn item_ranges_include_their_own_trailing_spaces_but_not_blank_rows() {
        for eol in ["\n", "\r\n"] {
            for line in ["-", "- ", "- 甲  ", "*  ", "1. ", "1. 甲\t", "- [ ] "] {
                let fragment = format!("{line}{eol} \t{eol}{eol}");
                let after = format!("{fragment}# 后文");
                let meta = |source: &str| {
                    let doc = parse(source);
                    let Block::List(_, items) = &doc.blocks[0] else {
                        panic!("{source:?}")
                    };
                    items[0].meta.clone().unwrap()
                };
                assert_eq!(meta(&fragment).range, 0..line.len(), "{fragment:?}");
                assert_eq!(meta(&fragment), meta(&after), "{after:?}");
            }
            let old = format!("- 乙{eol}{eol}# 后文");
            apply_and_check(&old, 2..5, &format!("{eol}  "), true);
        }
    }

    #[test]
    fn changes_to_the_gap_after_a_list_cannot_leave_a_stale_block_end() {
        for eol in ["\n", "\r\n"] {
            for first in ["-", "- 甲", "* ", "2. "] {
                let old = format!("{first}{eol}{eol} # 后文");
                let at = old.find('#').unwrap();
                let mut new = old.clone();
                new.insert_str(at, eol);
                for editing in [false, true] {
                    let mut doc = parse(&old);
                    let done = reparse_window(
                        &mut doc,
                        at..at,
                        at..at + eol.len(),
                        new.len(),
                        |pos| new[..pos].matches('\n').count(),
                        |r| new[r].to_owned(),
                        Window {
                            limit: 4096,
                            editing,
                        },
                    );
                    assert_eq!(
                        doc,
                        parse(if done { &new } else { &old }),
                        "{old:?} editing={editing}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_new_list_can_adopt_a_long_indented_paragraph() {
        for eol in ["\n", "\r\n"] {
            let source = format!(
                "标题{eol}{eol}正文{eol}{eol}  {}{eol}{eol}尾段",
                "长".repeat(1500)
            );
            let at = source.find("正文").unwrap();
            apply_and_check(&source, at..at, "- ", false);
        }
    }

    #[test]
    fn removing_a_paragraph_reconsiders_both_neighbors_within_the_budget() {
        for text in [
            "- 甲\n\n文\n\n- 乙\n\n分隔\n\n- 甲\n\n\n\n- 乙",
            "开头\n\n1. 甲\n\n文\n\n2. 乙\n\n尾段",
            "甲\n\n文\n\n乙",
            "甲\n\n文",
            "文\n\n乙",
        ] {
            for nl in ["\n", "\r\n"] {
                let source = text.replace('\n', nl);
                let at = source.find('文').unwrap();
                apply_and_check(&source, at..at + '文'.len_utf8(), "", true);
                let mut doc = parse(&source);
                let new = source.replace('文', "");
                assert!(!reparse_local_bounded(
                    &mut doc,
                    at..at + '文'.len_utf8(),
                    at..at,
                    new.len(),
                    |b| new[..b].matches('\n').count(),
                    |range| new[range].to_owned(),
                    3
                ));
                assert_eq!(doc, parse(&source));
            }
        }
    }

    #[test]
    fn math_candidates_move_with_edits_and_stay_bounded_by_line_count() {
        let source = "价格 $3\n\n- 开始\n- 中间\n- 结束\n\n段落\n\n$$\n公式\n$$\n\n正文";
        let at = source.find("中间").unwrap();
        let math = source.find("$$").unwrap();
        let parsed = parse(source);
        assert!(!parsed.may_have_math_fence_before(math));
        assert!(parsed.may_have_math_fence_before(math + 2));
        apply_and_check(source, at..at, "甲", true);
        apply_and_check(source, 0..0, "甲", true);
        let money = format!("{}\r\n{}", "$".repeat(100_000), "两次 $$ 后面 $$");
        assert_eq!(
            super::super::types::double_dollars(&money),
            vec![0, 100002 + "两次 ".len()]
        );
    }

    #[test]
    fn quoted_reference_survives_edits_outside_the_definition() {
        for eol in ["\n", "\r\n"] {
            let old = "[foo]\n\n> [foo]: /url\n".replace('\n', eol);
            for at in [0, 5] {
                let mut new = old.clone();
                new.insert(at, '中');
                let end = at + '中'.len_utf8();
                for editing in [false, true] {
                    let full = |text: &str, caret| {
                        if editing {
                            crate::parse_for_editing(text, Default::default(), caret)
                        } else {
                            parse(text)
                        }
                    };
                    let mut doc = full(&old, at);
                    let expected = full(&new, end);
                    let url = crate::LinkTarget::LocalPath("/url".into());
                    let label = if at == 0 { 4..7 } else { 1..4 };
                    assert_eq!(expected.links_with_text(), [(label, url, "foo")]);
                    let updated = reparse_window(
                        &mut doc,
                        at..at,
                        at..end,
                        new.len(),
                        |b| new[..b].matches('\n').count(),
                        |r| new[r].to_owned(),
                        Window {
                            limit: 65536,
                            editing,
                        },
                    );
                    if updated {
                        assert_eq!(doc.links_with_text(), expected.links_with_text());
                        assert_eq!(doc, expected);
                    } else {
                        assert_eq!(doc, full(&old, at));
                    }
                }
            }
            // 同一篇文档里无引用的段落仍可局部更新，定义行的位置随之平移。
            let plain = format!("text{eol}{eol}{old}");
            apply_and_check(&plain, 0..0, "中", true);
        }
    }

    #[test]
    fn quoted_reference_definitions_inside_lists_guard_local_updates() {
        for eol in ["\n", "\r\n"] {
            for prefix in [
                "> - ",
                "- ",
                "- > ",
                "> 10. ",
                "> > ",
                ">>",
                ">\t",
                "> 1) > + ",
            ] {
                let body = format!("[foo]{eol}{eol}");
                let source = format!("{body}{prefix}[foo]: /url{eol}");
                let doc = parse(&source);
                assert_eq!(
                    doc.links_with_text(),
                    [(1..4, crate::LinkTarget::LocalPath("/url".into()), "foo")],
                    "{source:?}"
                );
                assert_eq!(doc.link_def_ranges.len(), 1, "{source:?}");
                assert_eq!(
                    doc.link_def_ranges[0],
                    body.len()..source.len(),
                    "{source:?}"
                );
                // 正文窗口能从原解析取得已知定义。命中定义本身时仍须全文解析。
                apply_and_check(&source, 0..0, "中", true);
                apply_and_check(&source, 5..5, "中", true);
                apply_and_check(&source, body.len()..source.len(), "text", false);
            }
            let inline = format!("[foo](/url){eol}{eol}> - [bar](/other){eol}");
            apply_and_check(&inline, 0..0, "中", true);
        }
    }

    #[test]
    fn quoted_reference_ranges_follow_the_parser_across_metadata_math_and_code() {
        for eol in ["\n", "\r\n"] {
            let prefix = "---\ntitle: 笔记\n---\n\n[foo] [bar] \\(x\\)\n\n".replace('\n', eol);
            let first = "> [foo]:\n>   /url\n".replace('\n', eol);
            let second = "- > [bar]: /other\n".replace('\n', eol);
            let before = format!("{prefix}{first}{eol}");
            let source = format!("{before}{second}{eol}后文");
            let doc = parse(&source);
            assert_eq!(doc.links_with_text().len(), 2);
            assert_eq!(
                doc.link_def_ranges,
                [
                    prefix.len()..prefix.len() + first.len(),
                    before.len()..before.len() + second.len(),
                ]
            );

            let code = "[foo](/url)\n\n```\n[id]: /literal\n```\n".replace('\n', eol);
            assert!(!parse(&code).has_link_defs);
            apply_and_check(&code, 0..0, "中", true);
        }
    }

    #[test]
    fn changed_blocks_preserve_link_order_and_source_ranges() {
        let before = "[head](h)\n\nplain\n\n> [尾](t)\n";
        let at = before.find("plain").unwrap();
        for inserted in ["[一](a) [二](b)", "[一](a)\n\nnew\n\n[二](b)", "a\n\nb"] {
            let after = before.replace("plain", inserted);
            apply_and_check(before, at..at + 5, inserted, true);
            apply_and_check(&after, at..at + inserted.len(), "plain", true);
        }
        let list = "- first\n- [link](a)\n- last\n";
        apply_and_check(list, 2..2, "中文", true);
    }

    #[test]
    fn list_edits_shift_only_later_link_ranges_in_the_same_block() {
        let mut source = "- [前](a)\n- abcd\n- [后](b)\n\n[尾](c)\n".to_string();
        let mut doc = parse(&source);
        let at = source.find("bc").unwrap();
        for (removed, inserted) in [(2, "中文"), ("中文".len(), "bc")] {
            let old = at..at + removed;
            source.replace_range(old.clone(), inserted);
            assert!(reparse_list_items_local(
                &mut doc,
                old,
                at..at + inserted.len(),
                source.len(),
                |r| source[r].to_owned(),
                64,
            ));
            let mut links = Vec::new();
            doc.visit_link_ranges(|_, range, target| links.push((range, target.clone())));
            assert_eq!(links, parse(&source).links_with_ranges());
            assert_eq!(links.len(), 3);
            assert_eq!(doc, parse(&source));
        }
    }

    #[test]
    fn local_reparse_adds_and_removes_render_features() {
        for middle in ["![cover](image.png)", "![one](1) ![two](2)"] {
            let before = "top\n\nplain\n\nend\n";
            let after = before.replace("plain", middle);
            apply_and_check(before, 5..10, middle, true);
            apply_and_check(&after, 5..5 + middle.len(), "plain", true);
        }
    }

    #[test]
    fn list_paragraph_offsets_follow_local_and_earlier_edits() {
        let doc = "开头\n\n前文\n\n- 子\n\n  ## 甲\n\n  乙\n\n后文\n\n末段";
        for anchor in ["开头", "甲", "乙"] {
            let at = doc.find(anchor).unwrap();
            apply_and_check(doc, at..at, "新", true);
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
    fn body_rules_after_front_matter_survive_incremental_edits() {
        for nl in ["\n", "\r\n"] {
            let doc =
                "---\ntitle: 文件属性\n---\n\n开场\n\n---\n第一段\n\n第二段\n\n第三段\n\n---\n末尾"
                    .replace('\n', nl);
            let parsed = parse(&doc);
            assert!(parsed.properties.is_some());
            assert_eq!(
                parsed
                    .blocks
                    .iter()
                    .filter(|b| matches!(b, Block::Rule(_)))
                    .count(),
                2
            );
            let at = doc.find("第二段").unwrap();
            apply_and_check(&doc, at..at, "插入", true);
            let mut changed = doc.clone();
            changed.replace_range(at - nl.len()..at, "");
            let edit = at - nl.len()..at;
            let mut current = parsed;
            if !reparse_for_editing(
                &mut current,
                edit.clone(),
                edit.start..edit.start,
                changed.len(),
                |pos| changed[..pos].matches('\n').count(),
                |range| changed[range].to_owned(),
                65536,
            ) {
                current = crate::parse_for_editing(&changed, Default::default(), edit.start);
            }
            assert_eq!(current, parse(&changed));
        }
    }

    #[test]
    fn first_body_after_properties_does_not_require_an_old_body_range() {
        for nl in ["\n", "\r\n"] {
            for gap in [" ", "\n ", "\n\n", "\n\t"] {
                let text = format!("---\nname: 笔记\n---\n{gap}").replace('\n', nl);
                let at = text.len();
                let before = parse(&text);
                assert!(before.properties.is_some());
                assert_eq!(before.blank_rows.before_len(), 1);
                for insert in ["[]", "甲", "# 标题", "---"] {
                    let next = format!("{text}{insert}");
                    let mut changed = before.clone();
                    let accepted = reparse_for_editing(
                        &mut changed,
                        at..at,
                        at..next.len(),
                        next.len(),
                        |n| next[..n].matches('\n').count(),
                        |range| next[range].to_owned(),
                        16384,
                    );
                    if accepted {
                        assert_eq!(
                            changed,
                            crate::parse_for_editing(&next, Default::default(), next.len())
                        );
                    } else {
                        assert_eq!(changed, before);
                    }
                }
            }
        }
    }

    #[test]
    fn front_matter_without_blank_line_reparses_incrementally_and_guards_hr() {
        for nl in ["\n", "\r\n"] {
            let doc = "---\ntitle: Note\n---\n# Heading\n\nBody text.\n".replace('\n', nl);
            let at = doc.find("Heading").unwrap() + "Heading".len();
            apply_and_check(&doc, at..at, " updated", true);

            let at_start = doc.find("# Heading").unwrap();
            apply_and_check(&doc, at_start..at_start, &format!("---{nl}"), false);
        }
    }

    #[test]
    fn footnotes_last_body_block_and_mid_doc_reparses_incrementally() {
        let trailing = concat!(
            "---\n",
            "title: Note\n",
            "---\n\n",
            "# Title\n\n",
            "First[^1].\n\n",
            "Last paragraph.\n\n",
            "[^1]: Footnote body.\n",
        );
        let at = trailing.find("Last paragraph").unwrap() + "Last paragraph".len();
        apply_and_check(trailing, at..at, " extended", true);
        apply_and_check(trailing, at..at, "\n\nSplit tail.", true);

        // 删除包含脚注引用的块必须回退全文解析以重算编号。
        let ref_start = trailing.find("First[^1].").unwrap();
        apply_and_check(
            trailing,
            ref_start..ref_start + "First[^1].".len(),
            "",
            false,
        );

        // 编辑脚注定义自身必须回退全文解析。
        let fn_at = trailing.find("Footnote body").unwrap();
        apply_and_check(trailing, fn_at..fn_at, "edited ", false);

        // 文中脚注定义后的正文与列表修改保持增量且逐字段一致。
        let mid = concat!(
            "Intro[^n]\n\n",
            "[^n]: footnote\n\n",
            "First\n\n",
            "- one\n",
            "- two\n",
            "- three\n\n",
            "Last\n",
        );
        let last_at = mid.find("Last").unwrap() + "Last".len();
        apply_and_check(mid, last_at..last_at, " line", true);

        let mut list_doc = parse(mid);
        let item_at = mid.find("two").unwrap() + "two".len();
        let mut mid_next = mid.to_owned();
        mid_next.insert(item_at, 'x');
        assert!(reparse_list_items_local(
            &mut list_doc,
            item_at..item_at,
            item_at..item_at + 1,
            mid_next.len(),
            |r| mid_next[r].to_owned(),
            64,
        ));
        assert_eq!(list_doc, parse(&mid_next));
    }

    #[test]
    fn closed_math_blocks_reparse_incrementally_and_fallback_when_broken() {
        let multiline = "Intro\n\n$$\nx = 1\n$$\n\nAfter.\n";
        let at = multiline.find("x = 1").unwrap() + "x = 1".len();
        apply_and_check(multiline, at..at, " + y", true);

        let single = "Intro\n\n$$x = 1$$\n\nAfter.\n";
        let at = single.find("x = 1").unwrap() + "x = 1".len();
        apply_and_check(single, at..at, " + y", true);

        let fenced = "Intro\n\n```math\nx = 1\n```\n\nAfter.\n";
        let at = fenced.find("x = 1").unwrap() + "x = 1".len();
        apply_and_check(fenced, at..at, " + y", true);

        // 破坏闭合 `$$` 或清空单行公式内容时必须回退全文解析。
        let close_at = multiline.rfind("$$").unwrap();
        apply_and_check(multiline, close_at..close_at + 2, "", false);

        let inner_start = single.find("x = 1").unwrap();
        apply_and_check(single, inner_start..inner_start + "x = 1".len(), "", false);
    }

    #[test]
    fn editing_before_a_mid_document_footnote_keeps_the_body_after_it() {
        for eol in ["\n", "\r\n"] {
            for tail in ["suffix", "- [ ] task", "## 标题"] {
                let source =
                    format!("Intro[^中]{eol}{eol}xyz{eol}{eol}[^中]: note{eol}{eol}{tail}{eol}");
                let at = source.find("xyz").unwrap() + 3;
                let mut edited = source.clone();
                edited.insert(at, '!');
                let mut doc = parse(&source);
                let incremental = reparse_local_in_place(
                    &mut doc,
                    at..at,
                    at..at + 1,
                    edited.len(),
                    |b| memchr::memchr_iter(b'\n', &edited.as_bytes()[..b]).count(),
                    |r| edited[r].to_owned(),
                );
                if incremental {
                    assert_eq!(doc, parse(&edited), "{edited:?}");
                } else {
                    assert_eq!(doc, parse(&source), "fallback must preserve the old tree");
                }
            }
        }
    }

    #[test]
    fn editing_before_multibyte_footnote_definition_does_not_panic() {
        let doc = "Intro[^中]\n\nLast paragraph\n\n[^中]: note\n";
        let at = doc.find("paragraph").unwrap() + "paragraph".len();
        apply_and_check(doc, at..at, "!", true);
    }
}

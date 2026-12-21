//! 整篇文档的块级缓存排版构建（[`Laid::build`]）及共享行/空行区间辅助函数。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use plinth_render::Frame;
use plinth_typeset::{Env, LaidBlock, Raw, paragraph_spacing, themed_margins};

use crate::mapping::LiveLeaf;

use super::blanks::{BlankGaps, GapOwner};
use super::types::{
    Key, Later, LayoutInput, Near, SHED_BLOCKS, block_has_toggle, build_cx, build_live_raw,
    prepare_memo,
};
use super::widgets::{WidgetBuckets, WidgetPosition, WidgetSlots};
use super::{Laid, LaidWidget, block_table_hash};

/// 光标所在的空行在输入首字之后会如何排版。
#[derive(Clone, Copy)]
enum PendingLine {
    Continuation,
    Paragraph,
}

/// 正文行末尚无后文时，解析结果中还没有换行事件。只预测编辑光标的位置，
/// 保留换行选项、行末两个空格和未转义的反斜杠都会让下一字另起一行。
fn visible_break(before: &str, preserve: bool) -> bool {
    let line = before.trim_end_matches(['\r', '\n']);
    preserve
        || line.ends_with("  ")
        || line.bytes().rev().take_while(|&c| c == b'\\').count() % 2 == 1
}

/// 判断实时光标是否落在块间、段内或文末的可编辑空行槽位中。
pub(super) fn live_on_blank_gap(
    parsed: &plinth_markdown::Markdown,
    live: Option<&LiveLeaf>,
    checked: bool,
) -> bool {
    let blank = &parsed.blank_rows;
    let blank_before = |i: usize, offsets: std::ops::Range<usize>| {
        (checked && !offsets.is_empty() && parsed.collapsed_separator_before(i).is_none())
            .then_some(offsets)
    };
    let after = blank.after();
    // A single conventional final newline need not add a permanent row.
    let blank_after = checked && after.len() > 2;
    live.is_some_and(|live| {
        [
            blank_before(live.block, blank.before(live.block)).map(|r| (false, r)),
            blank_before(live.block + 1, blank.before(live.block + 1)).map(|r| (false, r)),
            blank_after.then(|| (false, after.clone())),
        ]
        .into_iter()
        .flatten()
        .chain(
            checked
                .then(|| blank.in_block(live.block).map(|r| (true, r)))
                .into_iter()
                .flatten(),
        )
        .any(|(in_blk, r)| {
            let slice = if in_blk {
                blank.in_offsets()
            } else {
                blank.offsets()
            };
            (slice[r.start]..slice[r.end - 1]).contains(&live.at)
        })
    })
}

/// 解析之后打的字都在光标所在的块里：将该块换成实时范围，并按原文长度差平移其后各块的字节区间。
pub(super) fn shift_ranges_for_live(
    ranges: &mut [std::ops::Range<usize>],
    parsed_len: usize,
    rope: Option<&ropey::Rope>,
    live: Option<&LiveLeaf>,
) {
    if let Some(live) = live
        && let Some(start) = ranges.get(live.block).map(|r| r.start)
    {
        let len = rope.map(ropey::Rope::len_bytes);
        let delta = len.map_or(0, |len| len as i64 - parsed_len as i64);
        if delta != 0 {
            let shift = |at: usize| usize::try_from(at as i64 + delta).unwrap_or(0);
            for range in ranges.iter_mut().filter(|r| r.start > start) {
                *range = shift(range.start)..shift(range.end);
            }
        }
        ranges[live.block] = live.range.clone();
    }
}

impl Laid {
    /// 编辑器核心 · 排版入口：把解析块变成带屏幕坐标的绘制项，由 `plinth-typeset` 排字、折行。
    /// `reuse` 里有同样内容的块直接沿用；长文只在需要的范围保留绘制项。
    ///
    /// 返回排好的 [`Laid`] 以及排版期间遇到、尚未读取的图片列表（本地路径与原地址）。
    /// 光标所在的叶子块（`live`）结合当前原文即时排版，不能当作普通块在不同光标位置复用。
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        input: LayoutInput<'_>,
        frame: &mut Frame<'_>,
        parsed: &plinth_markdown::Markdown,
        key: Key,
        source: usize,
        live: Option<&LiveLeaf>,
        reuse: Vec<(u64, Arc<LaidBlock>)>,
        later: Option<Later<'_>>,
        near: Option<Near>,
    ) -> (Laid, Vec<(PathBuf, String)>) {
        let reuse: HashMap<u64, Arc<LaidBlock>> = reuse.into_iter().collect();
        let rope = input.rope;
        let preedit = input.preedit;
        let editable = input.editable;
        let input_checked = input.checked;
        let decorations = input.decorations;
        let table_widths = input.table_widths;
        let table_widths_rev = input.table_widths_rev;
        let source_drawer = input.source_drawer.clone();
        let raw = build_live_raw(
            rope,
            preedit,
            live,
            parsed.len,
            parsed.parse_options,
            key.hide_syntax,
        );
        prepare_memo(input.memo, key);
        let space_width = frame
            .advance_faux(
                plinth_render::FontKind::Body,
                plinth_render::Faux::default(),
                key.base,
                ' ',
            )
            .max(1.0);
        let (mut cx, properties) = build_cx(input, frame, key);
        let env = Env {
            color: cx.colors.text,
            depth: 0,
            strike: false,
            allow_first_line_indent: true,
        };
        let mut blocks: Vec<(u64, Arc<LaidBlock>)> = Vec::with_capacity(parsed.blocks.len());
        let mut tops = Vec::with_capacity(parsed.blocks.len());
        let mut starts = Vec::with_capacity(parsed.blocks.len());
        // 预先算出当前文档下各顶层块的字节范围，便于在排版流中准确锚定块级虚拟挂件。
        let empty = if parsed.blocks.is_empty() && editable {
            rope.filter(|rope| rope.chars().all(char::is_whitespace))
                .map(|rope| 0..rope.len_bytes())
        } else {
            None
        };
        let ranges = {
            let mut ranges = empty
                .as_ref()
                .map_or_else(|| parsed.ranges.clone(), |range| vec![range.clone()]);
            shift_ranges_for_live(&mut ranges, parsed.len, rope, live);
            ranges
        };
        let widget_buckets = WidgetBuckets::collect(decorations, parsed.blocks.len(), &ranges);
        let mut widgets: Vec<LaidWidget> = Vec::new();
        let (mut y, mut below, mut chars) = (0.0, None, 0);
        let blank_row =
            plinth_typeset::blank_row_height_with(key.base, key.line_height, key.paragraph_gap);
        let (offset, height) = super::types::line_box(cx.body_baseline(), key.base);
        let indent = (key.base * cx.first_line_indent).min((key.width - key.base).max(0.0));
        let center = offset + height * 0.5;
        // During an asynchronous reparse, keep the raw editing fallback rather than attaching
        // old source offsets to the newly edited note.
        let checked = editable && input_checked;
        let blank = &parsed.blank_rows;
        let mut blanks = BlankGaps::new(
            Arc::clone(blank.offsets()),
            Arc::clone(blank.in_offsets()),
            space_width,
        );
        let after = blank.after();
        let mapped = live_on_blank_gap(parsed, live, checked);
        // 输入中的首行若已归入前一段、代码框或独立正文行，不再当作段落分隔符。
        let mut consumed = None;
        let mut pending = None;
        let raw = raw.and_then(|(i, mut raw)| {
            let block = parsed.blocks.get(i)?;
            let continuation = checked
                && live.is_some_and(|leaf| leaf.blank)
                && matches!(block, plinth_markdown::Block::Paragraph(_));
            if !continuation
                && !matches!(block, plinth_markdown::Block::Code { fence: Some(_), .. })
            {
                return (!mapped).then_some((i, raw));
            }
            let range = ranges.get(i)?;
            let at = range.start + raw.caret;
            let single_final_break = checked
                && after.len() == 2
                && at >= blank.offsets()[after.start]
                && matches!(raw.kind, plinth_typeset::RawKind::Prose);
            if !mapped && !single_final_break && !continuation {
                return Some((i, raw));
            }
            let Some(gap) = [blank.before(i + 1), after.clone()].into_iter().find(|r| {
                r.len() > 1 && (blank.offsets()[r.start]..blank.offsets()[r.end - 1]).contains(&at)
            }) else {
                return (!mapped).then_some((i, raw));
            };
            let first = at < blank.offsets()[gap.start + 1];
            if continuation {
                if !first {
                    return (!mapped).then_some((i, raw));
                }
                let start = blank.offsets()[gap.start].checked_sub(range.start)?;
                let before = raw.block.get(..start)?;
                consumed = Some(gap.start);
                // 合并软换行时沿用上一行末尾的文字坐标，无需额外的空行。
                if visible_break(before, raw.preserve_line_breaks) {
                    pending = Some((i, gap.start, PendingLine::Continuation));
                }
                return None;
            }
            let closed = crate::mapping::fenced_lines(rope?, range.clone())?.closed;
            if first {
                consumed = Some(gap.start);
                if closed {
                    pending = Some((i, gap.start, PendingLine::Paragraph));
                    return None;
                }
                // 输入首字后解析器仍保留后续换行，提前截短会让行号和代码框高度跳动。
                raw.kind = raw.guess();
            } else if !closed && gap == after {
                let start = blank.offsets()[gap.start].checked_sub(range.start)?;
                raw.leaf.end = raw.block.get(..start)?.trim_end_matches(['\r', '\n']).len();
            } else {
                return None;
            }
            Some((i, raw))
        });
        let remaining = |mut offsets: std::ops::Range<usize>| {
            if offsets.len() > 1 && consumed == Some(offsets.start) {
                offsets.start += 1;
            }
            offsets
        };
        let after = remaining(after);
        let mut stale = Vec::new();
        let near = near.filter(|_| parsed.blocks.len() > SHED_BLOCKS);
        let mut fresh = 0usize;
        // 仅含 `<details>` 的块按重复序号区分开合状态，避免对无折叠块的长文档构造整表 HashMap。
        let mut repeats: HashMap<u64, u32> = HashMap::new();
        let live_key_for_hash = live.map(|l| l.key(preedit));
        for (i, (block, &hash)) in parsed.blocks.iter().zip(&parsed.hashes).enumerate() {
            if key.hide_front_matter && i == 0 && parsed.properties.is_some() {
                starts.push(chars);
                tops.push(0.0);
                blocks.push((0, Arc::new(LaidBlock::default())));
                continue;
            }
            let custom_widths = table_widths.and_then(|m| m.get(&i)).map(Vec::as_slice);
            let (block, hash) = if let (0, Some(panel)) = (i, &properties) {
                (
                    panel,
                    plinth_typeset::memo_key(|h| std::hash::Hash::hash(&(hash, panel), h)),
                )
            } else {
                (block, block_table_hash(hash, custom_widths))
            };
            let repeat = if block_has_toggle(block) {
                *repeats.entry(hash).and_modify(|n| *n += 1).or_insert(0)
            } else {
                0
            };
            let hash = match repeat {
                0 => hash,
                n => plinth_typeset::memo_key(|h| std::hash::Hash::hash(&(hash, n), h)),
            };
            cx.repeat = repeat;
            cx.toggles.clear();
            let raw = raw
                .as_ref()
                .filter(|r| r.0 == i && !(i == 0 && properties.is_some()));
            let drawer_i = if !(i == 0 && properties.is_some())
                && let Some((dr, kind)) = &source_drawer
                && let Some(br) = ranges.get(i)
                && let Some(rope) = rope
                && dr.start >= br.start
                && dr.end <= br.end
                && br.start < br.end
                && br.end <= rope.len_bytes()
            {
                let s = rope.char_to_byte(rope.byte_to_char(br.start));
                let e = rope.char_to_byte(rope.byte_to_char(br.end));
                (s < e && dr.start >= s && dr.end <= e).then(|| {
                    let text: Arc<str> = rope.byte_slice(s..e).to_string().into();
                    plinth_typeset::SourceDrawerInput {
                        block_text: text,
                        rel_range: (dr.start - s)..(dr.end - s),
                        kind: *kind,
                        parse_options: parsed.parse_options,
                    }
                })
            } else {
                None
            };
            // 显示原文的块用 O(1) 的 `live_key` 区分缓存键，避免对超大块原文做全量哈希。
            let hash = match (raw, &live_key_for_hash) {
                (Some(_), Some(lk)) => plinth_typeset::memo_key(|h| {
                    use std::hash::Hash;
                    (hash, lk).hash(h);
                }),
                _ => hash,
            };
            let hash = match &drawer_i {
                Some(d) => plinth_typeset::memo_key(|h| {
                    use std::hash::Hash;
                    ("source_drawer", hash, &d.rel_range, d.kind, &*d.block_text).hash(h);
                }),
                None => hash,
            };
            let kept = later.as_ref().and_then(|later| {
                let (old, block) = later.old.get(i)?;
                let keep = *old == hash
                    && !later.window.contains(&i)
                    && !reuse.contains_key(&hash)
                    && web_time::Instant::now() >= later.deadline;
                keep.then(|| Arc::clone(block))
            });
            if kept.is_some() {
                stale.resize(parsed.blocks.len(), false);
                stale[i] = true;
            }
            // 沿用的结果已经释放了要画的项，而这一块在需要保留的范围内：重新排版。
            let (margin, margin_bottom) =
                themed_margins(block, key.base, key.paragraph_gap, false, cx.style);
            let already = blocks.last().map_or(0.0, |(_, b)| b.editing_blank_height());
            let offsets = remaining(blank.before(i));
            let margin = below.map_or(0.0, |below: f32| below.max(margin));
            let space = if editable && already == 0.0 && i != 0 {
                paragraph_spacing(margin, blank_row, offsets.len().saturating_sub(1))
            } else if editable {
                let extra_rows = offsets.len().saturating_sub(1 + usize::from(i != 0));
                margin + (extra_rows as f32 * blank_row - already).max(0.0)
            } else {
                margin
            };
            if already == 0.0
                && checked
                && offsets.len() > 1
                && parsed.collapsed_separator_before(i).is_none()
            {
                let gap = blanks.push(offsets, rope, y, space, 0.0, GapOwner::BeforeBlock(i));
                if let Some(below) = below {
                    gap.align_paragraphs(below, blank_row, center, indent);
                }
            }
            let top = widget_buckets.place(
                WidgetPosition::Before(i),
                key.width,
                y + space,
                &mut widgets,
            );
            let wanted = |laid: &LaidBlock| {
                let needed = near
                    .as_ref()
                    .is_none_or(|near| near.holds(i, top, laid.height));
                !(needed && laid.is_shed())
            };
            let reused = reuse.get(&hash).filter(|laid| wanted(laid)).cloned();
            let kept = kept.filter(|laid| wanted(laid));
            let laid = reused.or(kept).unwrap_or_else(|| {
                // 很长的文档每排完 [`SHED_BLOCKS`] 块清空一次排版缓存，排版期间缓存不随文档增长。
                fresh += 1;
                if near.is_some() && fresh.is_multiple_of(SHED_BLOCKS) {
                    cx.memo.keep_only(std::iter::empty());
                }
                cx.table_widths = custom_widths;
                cx.drawer = drawer_i.clone();
                let laid = Arc::new(cx.layout_block_with_options(
                    block,
                    key.width,
                    env,
                    raw.map(|(_, r)| r),
                    key.block_options(),
                ));
                cx.drawer = None;
                cx.table_widths = None;
                laid
            });
            // 不在需要保留的范围内的块释放要画的项；显示原文或打开抽屉的块总是保留。
            let far = near
                .as_ref()
                .is_some_and(|near| !near.holds(i, top, laid.height));
            let laid = if far && raw.is_none() && drawer_i.is_none() && !laid.is_shed() {
                Arc::new(laid.shed())
            } else {
                laid
            };
            starts.push(chars);
            chars += laid.chars;
            tops.push(top);
            if checked {
                let slots = laid.list_blank_slots();
                let in_gaps: Vec<_> = blank.in_block(i).collect();
                if slots.len() == in_gaps.len() {
                    for (offsets, &(slot_top, slot_h, indent_x)) in in_gaps.into_iter().zip(slots) {
                        blanks.push(
                            offsets,
                            rope,
                            top + slot_top,
                            slot_h,
                            indent_x,
                            GapOwner::InBlock(i),
                        );
                    }
                }
            }
            y = widget_buckets.place(
                WidgetPosition::After(i),
                key.width,
                top + laid.height,
                &mut widgets,
            );
            below = Some(margin_bottom);
            if let Some((owner, start, kind)) = pending
                && owner == i
            {
                let (margin, x, advance) = match kind {
                    PendingLine::Continuation => (0.0, 0.0, (key.base * key.line_height).round()),
                    PendingLine::Paragraph => (margin_bottom, indent, blank_row),
                };
                y += margin;
                blanks.push(
                    start..start + 2,
                    rope,
                    y + offset,
                    height,
                    x,
                    GapOwner::ActiveRow(i),
                );
                y += advance;
            }
            blocks.push((hash, laid));
        }
        if checked && after.len() > 2 && !blocks.is_empty() {
            let last_block = ranges
                .iter()
                .enumerate()
                .filter(|(_, r)| !r.is_empty())
                .max_by_key(|(_, r)| r.end)
                .map_or(blocks.len() - 1, |(i, _)| i);
            let already = blocks[last_block].1.editing_blank_height();
            // 将文末正在输入的行视作下一段。其前的分隔行、基线和首行缩进
            // 与输入首字后的段落共用相同几何，额外空行仍能逐行命中。
            let preceding = after.len() - 2;
            let space = paragraph_spacing(below.unwrap_or(0.0), blank_row, preceding);
            if already == 0.0 {
                if preceding > 1 {
                    blanks
                        .push(
                            after.start..after.end - 1,
                            rope,
                            y,
                            space,
                            0.0,
                            GapOwner::BeforeTail,
                        )
                        .align_paragraphs(below.unwrap_or_default(), blank_row, center, indent);
                }
                blanks.push(
                    after.end - 2..after.end,
                    rope,
                    y + space + offset,
                    height,
                    indent,
                    GapOwner::Trailing,
                );
            }
            y += (space + blank_row - already).max(0.0);
        }
        // A note with only blank lines has no Markdown blocks, but those rows still
        // need real source positions in the editable view.
        if let (Some(range), Some(rope)) = (&empty, rope) {
            let raw = Raw::new(
                rope.to_string().into(),
                range.clone(),
                range.end,
                0,
                true,
                None,
            )
            .with_parse_options(parsed.parse_options)
            .with_hide_syntax(key.hide_syntax);
            let laid = cx.layout_raw(raw, key.width, key.block_options());
            starts.push(0);
            tops.push(0.0);
            y = laid.height;
            blocks.push((0, Arc::new(laid)));
        }
        y = widget_buckets.place(WidgetPosition::Orphan, key.width, y, &mut widgets);
        cx.memo.sweep(blocks.iter().map(|(_, b)| &*b.memo));
        let wanted = std::mem::take(&mut cx.wanted);
        let laid = Laid {
            key,
            source,
            blocks,
            tops,
            starts,
            chars,
            lines: if empty.is_some() {
                vec![0]
            } else {
                parsed.lines.clone()
            },
            ranges,
            blanks,
            next_paragraph: (indent, below.unwrap_or_default() + offset),
            live: live.map(|l| l.key(preedit)),
            caret: std::cell::Cell::new(None),
            drawn_upstream: None,
            height: y,
            left: 0.0,
            pad: 0.0,
            bleed_left: 0.0,
            bleed_right: key.width,
            hscroll: HashMap::new(),
            followed: None,
            stale,
            near,
            widgets: WidgetSlots::new(widgets, widget_buckets.hash()),
            table_widths_rev,
        };
        (laid, wanted)
    }
}

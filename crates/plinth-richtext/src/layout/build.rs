//! 整篇文档的块级缓存排版构建（[`Laid::build`]）及共享行/空行区间辅助函数。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use plinth_render::Frame;
use plinth_typeset::{Env, LaidBlock, ParagraphGap, Raw, themed_margins};

use crate::mapping::LiveLeaf;

use super::blanks::{BlankGaps, GapOwner};
use super::types::{
    Key, Later, LayoutInput, Near, SHED_BLOCKS, block_has_toggle, build_cx, build_live_raw,
    prepare_memo,
};
use super::widgets::{WidgetBuckets, WidgetPosition, WidgetSlots};
use super::{Laid, LaidWidget, block_table_hash};

/// 将一组空行在光标处切开。和输入首字之后一样，前后的间距分别参与排版。
#[derive(Clone, Copy)]
struct ActiveLine {
    owner: usize,
    first: usize,
    row: usize,
    kind: PendingLine,
}

#[derive(Clone, Copy)]
enum PendingLine {
    Continuation,
    Paragraph,
    Joined,
    Code,
}

impl ActiveLine {
    fn locate(
        parsed: &plinth_markdown::Markdown,
        rope: &ropey::Rope,
        leaf: &LiveLeaf,
        raw: &mut Raw,
    ) -> Option<Self> {
        use plinth_markdown::Block;
        let owner = leaf.block;
        let block = parsed.blocks.get(owner)?;
        let blank = &parsed.blank_rows;
        let offsets = blank.offsets();
        let gap = [blank.before(owner + 1), blank.after()]
            .into_iter()
            .find(|r| r.len() > 1 && (offsets[r.start]..offsets[r.end - 1]).contains(&leaf.at))?;
        let first = gap.start;
        let row = first + offsets[gap].partition_point(|&offset| offset <= leaf.at) - 1;
        let kind = match block {
            Block::Paragraph(_) if leaf.blank && row == first => {
                let start = offsets[first].checked_sub(leaf.range.start)?;
                if visible_break(raw.block.get(..start)?, raw.preserve_line_breaks) {
                    PendingLine::Continuation
                } else {
                    PendingLine::Joined
                }
            }
            Block::Paragraph(_) | Block::Heading(..) if leaf.blank => PendingLine::Paragraph,
            Block::Code { fence: Some(_), .. } => {
                let closed = crate::mapping::fenced_lines(rope, leaf.range.clone())?.closed;
                if closed {
                    PendingLine::Paragraph
                } else {
                    if row == first {
                        raw.kind = raw.guess();
                    } else {
                        // 代码末行留给原文排版，其后的空行沿用文末段落。
                        let start = offsets[first].checked_sub(leaf.range.start)?;
                        raw.leaf.end = raw.block.get(..start)?.trim_end_matches(['\r', '\n']).len();
                    }
                    PendingLine::Code
                }
            }
            _ => return None,
        };
        Some(Self {
            owner,
            first,
            row,
            kind,
        })
    }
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
        let body_margin = key.base * key.paragraph_gap;
        let body_line = (key.base * key.line_height).round();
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
        let mut raw = raw;
        let active = if checked {
            raw.as_mut()
                .and_then(|(_, raw)| ActiveLine::locate(parsed, rope?, live?, raw))
        } else {
            None
        };
        let keep_raw = active.map_or_else(
            || !live_on_blank_gap(parsed, live, checked),
            |line| matches!(line.kind, PendingLine::Code),
        );
        let raw = raw.filter(|_| keep_raw);
        let remaining = |mut offsets: std::ops::Range<usize>| {
            if let Some(line) = active
                && offsets.len() > 1
                && offsets.start == line.first
                && (!matches!(line.kind, PendingLine::Code) || line.row == line.first)
            {
                offsets.start = line.row + 1;
            }
            offsets
        };
        let after = remaining(blank.after());
        let place_paragraph = |blanks: &mut BlankGaps,
                               first: usize,
                               row: usize,
                               top: f32,
                               margin: f32,
                               owner: GapOwner| {
            let gap = ParagraphGap::between(margin, 0.0, body_margin, body_line, row - first);
            if row > first + 1 {
                blanks
                    .push(
                        first..row + 1,
                        rope,
                        top,
                        gap.height(),
                        0.0,
                        GapOwner::BeforeTail,
                    )
                    .align_paragraphs(gap, center, indent);
            }
            blanks.push(
                row..row + 2,
                rope,
                top + gap.height() + offset,
                height,
                indent,
                owner,
            );
            gap.height() + body_line
        };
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
            let gap = ParagraphGap::between(
                below.unwrap_or(0.0),
                margin,
                body_margin,
                body_line,
                offsets.len().saturating_sub(1),
            );
            let margin = below.map_or(0.0, |below: f32| below.max(margin));
            let space = if editable && already == 0.0 && i != 0 {
                gap.height()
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
                let placed = blanks.push(offsets, rope, y, space, 0.0, GapOwner::BeforeBlock(i));
                if below.is_some() {
                    placed.align_paragraphs(gap, center, indent);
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
            if let Some(line) = active.filter(|line| line.owner == i) {
                match line.kind {
                    PendingLine::Continuation => {
                        blanks.push(
                            line.row..line.row + 2,
                            rope,
                            y + offset,
                            height,
                            0.0,
                            GapOwner::ActiveRow(i),
                        );
                        y += body_line;
                    }
                    PendingLine::Paragraph => {
                        y += place_paragraph(
                            &mut blanks,
                            line.first,
                            line.row,
                            y,
                            margin_bottom,
                            GapOwner::ActiveRow(i),
                        );
                        below = Some(body_margin);
                    }
                    PendingLine::Code | PendingLine::Joined => {}
                }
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
            let bottom = below.unwrap_or_default();
            if already == 0.0 {
                y += place_paragraph(
                    &mut blanks,
                    after.start,
                    after.end - 2,
                    y,
                    bottom,
                    GapOwner::Trailing,
                );
            } else {
                let gap =
                    ParagraphGap::between(bottom, 0.0, body_margin, body_line, after.len() - 2);
                y += (gap.height() + body_line - already).max(0.0);
            }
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

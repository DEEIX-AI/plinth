//! 整篇文档的块级缓存排版构建（[`Laid::build`]）及共享行/空行区间辅助函数。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use plinth_markdown::Block;
use plinth_render::Frame;
use plinth_typeset::{Env, LaidBlock, ParagraphGap, Raw, themed_margins};

use crate::mapping::LiveLeaf;

use super::blanks::{BlankGaps, Continuations, FirstLine, GapOwner, ParagraphRows};
use super::types::{
    Key, Later, LayoutInput, Near, SHED_BLOCKS, block_has_toggle, build_cx, build_live_raw,
    prepare_memo,
};
use super::widgets::{WidgetBuckets, WidgetPosition, WidgetSlots};
use super::{Laid, LaidWidget, block_layout_hash};

/// 判断实时光标是否落在块间、段内或文末的可编辑空行槽位中。
pub(super) fn live_on_blank_gap(
    parsed: &plinth_markdown::Markdown,
    live: Option<&LiveLeaf>,
) -> bool {
    let blank = &parsed.blank_rows;
    live.is_some_and(|live| {
        let contains = |range: std::ops::Range<usize>| {
            let offsets = &blank.offsets()[range];
            offsets.len() > 1 && (offsets[0]..offsets[offsets.len() - 1]).contains(&live.at)
        };
        contains(blank.before(live.block))
            || contains(blank.before(live.block + 1))
            || contains(blank.after())
            || blank.contains_in_block(live.at)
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

/// 为指定顶层块构造当前打开的源码抽屉输入（`Laid::build` 与 `Laid::patch_edited` 共用）。
pub(super) fn drawer_input_for_block(
    i: usize,
    has_properties_panel: bool,
    source_drawer: &Option<plinth_typeset::ActiveSourceDrawer>,
    ranges: &[std::ops::Range<usize>],
    rope: Option<&ropey::Rope>,
    parse_options: plinth_markdown::ParseOptions,
) -> Option<plinth_typeset::SourceDrawerInput> {
    if i == 0 && has_properties_panel {
        return None;
    }
    let active = source_drawer.as_ref()?;
    let br = ranges.get(i)?;
    let rope = rope?;
    if active.range.start < br.start
        || active.range.end > br.end
        || br.start >= br.end
        || br.end > rope.len_bytes()
    {
        return None;
    }
    let s = rope.char_to_byte(rope.byte_to_char(br.start));
    let e = rope.char_to_byte(rope.byte_to_char(br.end));
    (s < e && active.range.start >= s && active.range.end <= e).then(|| {
        let text: Arc<str> = rope.byte_slice(s..e).to_string().into();
        plinth_typeset::SourceDrawerInput {
            block_text: text,
            rel_range: (active.range.start - s)..(active.range.end - s),
            kind: active.kind,
            layout: active.layout,
            mermaid_toggle_id: active.mermaid_toggle_id,
            fallback_mermaid: active.fallback_mermaid.clone(),
            parse_options,
        }
    })
}

/// 混入实时原文键与源码抽屉键（`Laid::build` 与 `Laid::patch_edited` 共用，保证哈希严格一致）。
pub(super) fn mix_live_and_drawer_hash(
    hash: u64,
    has_raw: bool,
    live_key: Option<&crate::mapping::LiveKey>,
    drawer: Option<&plinth_typeset::SourceDrawerInput>,
) -> u64 {
    let hash = match (has_raw, live_key) {
        (true, Some(lk)) => plinth_typeset::memo_key(|h| {
            use std::hash::Hash;
            (hash, lk).hash(h);
        }),
        _ => hash,
    };
    match drawer {
        Some(d) => plinth_typeset::memo_key(|h| {
            use std::hash::Hash;
            (
                "source_drawer",
                hash,
                &d.rel_range,
                d.kind,
                d.layout,
                d.mermaid_toggle_id,
                d.fallback_mermaid.as_deref(),
                &*d.block_text,
            )
                .hash(h);
        }),
        None => hash,
    }
}

impl Laid {
    pub(super) fn ordered_prefix(ranges: &[std::ops::Range<usize>]) -> usize {
        ranges
            .windows(2)
            .position(|p| p[0].start > p[1].start || p[0].end > p[1].end)
            .map_or(ranges.len(), |i| i + 1)
    }

    /// 编辑器核心 · 排版入口：把解析块变成带屏幕坐标的绘制项，由 `plinth-typeset` 排字、折行。
    /// `reuse` 里有同样内容的块直接沿用；长文只在需要的范围保留绘制项。
    ///
    /// 返回排好的 [`Laid`] 以及排版期间遇到、尚未读取的图片列表（本地路径与原地址）。
    /// 光标所在的叶子块（`live`）结合当前原文即时排版，不能当作普通块在不同光标位置复用。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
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
        let paragraphs = input.paragraph_starts;
        let editable = input.editable;
        let checked = input.has_current_source(parsed);
        let decorations = input.decorations;
        let table_widths = input.table_widths;
        let table_widths_rev = input.table_widths_rev;
        let hidden_blocks = input.hidden_blocks;
        let hidden_blocks_rev = input.hidden_blocks_rev;
        let any_hidden = hidden_blocks.iter().any(|&h| h);
        let empty_hidden = any_hidden.then(|| Arc::new(LaidBlock::default()));
        let source_drawer = input.source_drawer.clone();
        let continuations = Continuations::collect(parsed, rope.filter(|_| checked), paragraphs);
        let on_gap = checked
            && (live_on_blank_gap(parsed, live)
                || live.is_some_and(|leaf| continuations.contains(leaf.at)));
        // 已有段间几何时无需为光标复制整段原文。围栏需要先确认末行的归属。
        let raw = build_live_raw(
            rope,
            preedit,
            live.filter(|l| {
                !on_gap
                    || matches!(
                        parsed.blocks.get(l.block),
                        Some(Block::Code { fence: Some(_), .. })
                    )
            }),
            parsed,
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
            in_list: false,
        };
        let mut blocks: Vec<(u64, Arc<LaidBlock>)> = Vec::with_capacity(parsed.blocks.len());
        let mut has_open_drawer = false;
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
        let ordered_ranges = Self::ordered_prefix(&ranges);
        let widget_buckets = WidgetBuckets::collect(
            decorations,
            &ranges[..parsed.blocks.len().min(ranges.len())],
            ordered_ranges,
        );
        let mut widgets: Vec<LaidWidget> = Vec::new();
        let (mut y, mut below, mut chars) = (0.0, None, 0);
        let body_margin = key.base * key.paragraph_gap;
        let body_line = cx.body_line();
        let (offset, height) = super::types::line_box(body_line.above, key.base);
        let indent = (key.base * cx.first_line_indent).min((key.width - key.base).max(0.0));
        let center = offset + height * 0.5;
        let blank = &parsed.blank_rows;
        let mut blanks = BlankGaps::new(
            Arc::clone(blank.offsets()),
            Arc::clone(blank.in_offsets()),
            space_width,
        );
        let mut raw = raw;
        if !checked
            && let Some((_, raw)) = raw.as_mut()
            && let Some(live) = live
        {
            // 后台解析期间只让实时叶子持有新增的空段，不能再套用旧文档的空行偏移。
            let first = live.leaf.start.min(live.at);
            raw.empty_paragraphs = paragraphs
                .partition_point(|&p| p < live.at)
                .saturating_sub(paragraphs.partition_point(|&p| p <= first));
        }
        let mut code_row = None;
        if on_gap {
            // 未闭合围栏的第一处换行仍由等宽代码行排版，不能再把同一行交给正文。
            if let (Some(leaf), Some((_, raw)), Some(rope)) = (live, raw.as_mut(), rope)
                && let Some(range) = [blank.before(leaf.block + 1), blank.after()]
                    .into_iter()
                    .find(|r| {
                        let s = &blank.offsets()[r.clone()];
                        s.len() > 1 && (s[0]..s[s.len() - 1]).contains(&leaf.at)
                    })
                && crate::mapping::fenced_lines(rope, leaf.range.clone()).is_some_and(|f| !f.closed)
            {
                if leaf.at < blank.offsets()[range.start + 1] {
                    raw.kind = raw.guess();
                    code_row = Some(range.start);
                } else {
                    let start = blank.offsets()[range.start].saturating_sub(leaf.range.start);
                    if let Some(prefix) = raw.block.get(..start) {
                        raw.leaf.end = prefix.trim_end_matches(['\r', '\n']).len();
                    }
                }
            } else {
                raw = None;
            }
        }
        let prose_rows = |mut range: std::ops::Range<usize>| {
            if !range.is_empty() && code_row == Some(range.start) {
                range.start += 1;
            }
            continuations.remaining(blank.offsets(), range)
        };
        let after = prose_rows(blank.after());
        let paragraph_gap =
            |prev, next| ParagraphGap::between(prev, next, body_margin, body_line.height());
        let rows = ParagraphRows {
            rope,
            paragraphs,
            indent,
            center,
        };
        let mut block_rows = rows.block_rows(
            parsed,
            paragraph_gap(body_margin, body_margin),
            checked && editable,
            &continuations,
        );
        let mut stale = Vec::new();
        let near = near.filter(|_| parsed.blocks.len() > SHED_BLOCKS);
        let mut fresh = 0usize;
        // 仅含 `<details>` 的块按重复序号区分开合状态，避免对无折叠块的长文档构造整表 HashMap。
        let mut repeats: HashMap<u64, u32> = HashMap::new();
        let live_key_for_hash = live.map(|l| l.key(preedit));
        for (i, (block, &hash)) in parsed.blocks.iter().zip(&parsed.hashes).enumerate() {
            if key.hide_front_matter && i == 0 && parsed.properties.is_some() {
                // Read-only review slots remain navigable when the editable panel is hidden.
                y = widget_buckets.place(WidgetPosition::Before(i), key.width, y, &mut widgets);
                y = widget_buckets.place(WidgetPosition::After(i), key.width, y, &mut widgets);
                starts.push(chars);
                tops.push(0.0);
                blocks.push((0, Arc::new(LaidBlock::default())));
                continue;
            }
            if hidden_blocks.get(i).copied().unwrap_or(false)
                && let Some(empty) = &empty_hidden
            {
                starts.push(chars);
                tops.push(y);
                blocks.push((0, Arc::clone(empty)));
                continue;
            }
            let custom_widths = table_widths.and_then(|m| m.get(&i)).map(Vec::as_slice);
            let continued = continuations.connects(i);
            let env = Env {
                allow_first_line_indent: !continued,
                ..env
            };
            let (block, hash) = if let (0, Some(panel)) = (i, &properties) {
                (
                    panel,
                    plinth_typeset::memo_key(|h| std::hash::Hash::hash(&(hash, panel), h)),
                )
            } else {
                (block, block_layout_hash(hash, custom_widths, continued))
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
            let drawer_i = drawer_input_for_block(
                i,
                i == 0 && properties.is_some(),
                &source_drawer,
                &ranges,
                rope,
                parsed.parse_options,
            );
            // 显示原文的块用 O(1) 的 `live_key` 区分缓存键，避免对超大块原文做全量哈希。
            let hash = mix_live_and_drawer_hash(
                hash,
                raw.is_some(),
                live_key_for_hash.as_ref(),
                drawer_i.as_ref(),
            );
            let (slots, projected) =
                block_rows(i, parsed.ranges.get(i).map_or(0, |range| range.start));
            let hash = plinth_typeset::BlockGap::layout_key(hash, &slots);
            // 沿用的结果已经释放了要画的项，而这一块在需要保留的范围内：重新排版。
            let (margin, margin_bottom) =
                themed_margins(block, key.base, key.paragraph_gap, false, cx.style);
            let offsets = prose_rows(blank.before(i));
            let collapsed = if continued {
                0.
            } else {
                below.map_or(0.0, |prev: f32| prev.max(margin))
            };
            // 同一行既可能是普通分隔符，也可能是清空结构前缀后保留的段首。
            let starts_row = offsets.len() > 1
                && (i == 0
                    || paragraphs
                        .binary_search(&blank.offsets()[offsets.start])
                        .is_ok());
            let space = if !editable
                || !checked
                || offsets.len() <= 1
                || (!starts_row && offsets.len() == 2)
            {
                collapsed
            } else {
                let first = FirstLine::for_gap(
                    parsed,
                    GapOwner::BeforeBlock(i),
                    rope,
                    &blank.offsets()[offsets.clone()],
                    starts_row,
                );
                let gap = paragraph_gap(below.unwrap_or_default(), margin);
                blanks.place(
                    rows.measure(
                        offsets,
                        blank.offsets(),
                        GapOwner::BeforeBlock(i),
                        gap,
                        first,
                    ),
                    y,
                )
            };
            let first_widget = widgets.len();
            let mut top = widget_buckets.place(
                WidgetPosition::Before(i),
                key.width,
                y + space,
                &mut widgets,
            );
            let gaps = super::widgets::list_gaps(
                &mut widgets[first_widget..],
                block,
                ranges.get(i).map_or(0, |r| r.start),
                &mut top,
            );
            let hash = if gaps.is_empty() {
                hash
            } else {
                plinth_typeset::memo_key(|h| {
                    use std::hash::Hash;
                    (hash, "list-gaps").hash(h);
                    for (index, height) in &gaps {
                        (index, height.to_bits()).hash(h);
                    }
                })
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
                let laid = Arc::new(cx.layout_block_with_list_gaps(
                    block,
                    key.width,
                    env,
                    raw.map(|(_, r)| r),
                    key.block_options(),
                    (slots, gaps),
                ));
                cx.drawer = None;
                cx.table_widths = None;
                laid
            });
            for (w, offset) in widgets[first_widget..]
                .iter_mut()
                .rev()
                .zip(laid.list_gap_tops().iter().rev())
            {
                w.rect.y = top + offset;
            }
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
            for (mut gap, slot) in projected.into_iter().zip(laid.blank_slots()) {
                if let Some((x, relative)) = slot.origin() {
                    gap.set_origin(x);
                    blanks.place(gap, top + relative);
                }
            }
            y = widget_buckets.place(
                WidgetPosition::After(i),
                key.width,
                top + laid.height,
                &mut widgets,
            );
            below = Some(margin_bottom);
            if !has_open_drawer && laid.source_targets().iter().any(|t| t.drawer_open) {
                has_open_drawer = true;
            }
            blocks.push((hash, laid));
        }
        if checked && after.len() > 1 && !blocks.is_empty() {
            let start = blank.offsets()[after.start];
            let marked = paragraphs.binary_search(&start).is_ok();
            let first = FirstLine::for_gap(
                parsed,
                GapOwner::Trailing,
                rope,
                &blank.offsets()[after.clone()],
                marked,
            );
            // 单个常规文件结束符没有常驻空行。显式进入该位置时，按续行或新段定位。
            if marked || after.len() > 2 || live.is_some_and(|l| l.at >= start) {
                let gap = paragraph_gap(below.unwrap_or_default(), 0.0);
                y += blanks.place(
                    rows.measure(after, blank.offsets(), GapOwner::Trailing, gap, first),
                    y,
                );
            }
        }
        drop(block_rows);
        blanks.continuations = continuations;
        // 全空文档没有解析块，首行仍是一个可编辑的正文位置。
        if let (Some(_), Some(rope)) = (&empty, rope) {
            let first = rope.line(0).to_string();
            let first = first.trim_end_matches(['\r', '\n']);
            let raw = Raw::new(first.into(), 0..first.len(), first.len(), 0, true, None)
                .with_parse_options(parsed.parse_options)
                .with_hide_syntax(key.hide_syntax);
            let mut laid = cx.layout_raw(raw, key.width, key.block_options());
            starts.push(0);
            tops.push(0.0);
            // 空文件也要用正文基线。否则第一次回车会从等宽占位行跳到正文行。
            let offsets: Arc<[usize]> = (0..rope.len_lines())
                .map(|i| rope.line_to_byte(i))
                .chain(std::iter::once(rope.len_bytes() + 1))
                .collect();
            blanks = BlankGaps::new(Arc::clone(&offsets), Arc::from([]), space_width);
            laid.height = blanks.place(
                rows.measure(
                    0..offsets.len(),
                    &offsets,
                    GapOwner::Trailing,
                    paragraph_gap(0.0, 0.0),
                    FirstLine::Paragraph,
                ),
                0.0,
            );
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
            ordered_ranges,
            ranges,
            blanks,
            body_line,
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
            has_open_drawer,
            hidden: if any_hidden {
                hidden_blocks.to_vec()
            } else {
                Vec::new()
            },
            hidden_blocks_rev,
        };
        (laid, wanted)
    }
}

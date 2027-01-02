//! 整篇文档的块级缓存排版构建（[`Laid::build`]）及共享行/空行区间辅助函数。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use plinth_markdown::Block;
use plinth_render::FontMeasurer;
use plinth_typeset::{Env, LaidBlock, ParagraphGap, Raw, themed_margins};

use crate::mapping::LiveLeaf;

use super::blanks::{BlankGaps, Continuations, FirstLine, GapOwner, ParagraphRows};
use super::types::{
    Key, Later, LayoutInput, Near, SHED_BLOCKS, ToggleOrder, build_cx, build_live_raw,
    prepare_memo, toggle_layout_hash,
};
use super::widgets::{WidgetBuckets, WidgetPosition, WidgetSlots};
use super::{Laid, LaidWidget, block_layout_hash};

/// 没有可供沿用的整篇布局时，按顶层块分帧排版。每帧至少排完一个新块。
pub struct LayoutBudget<'a> {
    /// 从本帧第一个需要排版或复用离屏几何信息的块开始计时。
    pub duration: std::time::Duration,
    /// 原文版本。后台解析可能落后于原文，此时检查解析代数还不够。
    pub revision: u64,
    /// 仅属于当前文档。宿主在切换文档或改变外部资源时清空。
    pub building: &'a mut Option<Building>,
}

/// 尚未发布的文档前缀。不能把不完整的文字、选区或坐标交给编辑器。
pub struct Building(Box<Prefix>);

impl Building {
    /// 已经排版的顶层块数。
    pub fn completed_blocks(&self) -> usize {
        self.0.blocks.len()
    }
}

#[derive(PartialEq)]
struct BuildKey {
    key: Key,
    source: usize,
    revision: u64,
    live: Option<crate::mapping::LayoutLiveKey>,
    near: Option<Near>,
    drawer: Option<plinth_typeset::ActiveSourceDrawer>,
    widgets: u64,
    table_widths_rev: u64,
    hidden_blocks_rev: u64,
    editable: bool,
    checked: bool,
}

/// 普通输入先核对原位置的排版键。块移动或需要随机查找时才创建索引。
/// 分帧时和已完成的前缀一起保留，避免每帧重建。
enum BlockReuse {
    Ordered(Vec<(u64, Arc<LaidBlock>)>),
    Indexed(HashMap<u64, Arc<LaidBlock>>),
}

impl BlockReuse {
    fn index(&mut self) -> &mut HashMap<u64, Arc<LaidBlock>> {
        if let Self::Ordered(blocks) = self {
            *self = Self::Indexed(std::mem::take(blocks).into_iter().collect());
        }
        let Self::Indexed(index) = self else {
            unreachable!()
        };
        index
    }

    // 首次排版时为重复正文和标题保留少量结果。编辑已有文档时保留按位置查找的路径。
    fn remember_shed(&mut self, hash: u64, laid: &Arc<LaidBlock>) {
        if matches!(self, Self::Ordered(blocks) if !blocks.is_empty()) {
            return;
        }
        let index = self.index();
        if index.len() < SHED_BLOCKS {
            index.entry(hash).or_insert_with(|| Arc::clone(laid));
        }
    }

    fn lookup(
        &mut self,
        i: usize,
        count: usize,
        hash: u64,
        editing: bool,
        wanted: impl Fn(&LaidBlock) -> bool,
    ) -> Option<Arc<LaidBlock>> {
        if let Self::Ordered(blocks) = self {
            // 块仍在原位，但刚进入保留范围时可能只剩几何信息。只重排该块，
            // 避免把绘制项缺失误判成块移动，为整篇文档建索引并丢掉重复块。
            let mut matched = false;
            let mut at = |j: usize| {
                let (key, laid) = blocks.get(j)?;
                if *key != hash {
                    return None;
                }
                matched = true;
                wanted(laid).then(|| Arc::clone(laid))
            };
            // 一次拆段或合段后，后缀从文末对齐。
            if blocks.len() != count
                && let Some(hit) = blocks.len().checked_sub(count - i).and_then(&mut at)
            {
                return Some(hit);
            }
            let hit = at(i);
            if matched || editing || blocks.is_empty() {
                return hit;
            }
        }
        self.index().get(&hash).filter(|laid| wanted(laid)).cloned()
    }
}

struct Prefix {
    stamp: Option<BuildKey>,
    reuse: BlockReuse,
    blocks: Vec<(u64, Arc<LaidBlock>)>,
    tops: Vec<f32>,
    starts: Vec<usize>,
    ranges: Vec<std::ops::Range<usize>>,
    ordered_ranges: usize,
    widgets: Vec<LaidWidget>,
    blanks: BlankGaps,
    order: ToggleOrder,
    has_open_drawer: bool,
    y: f32,
    below: Option<f32>,
    chars: usize,
    fresh: usize,
}

/// 判断实时光标是否落在块间、段内或文末的可编辑空行槽位中。
pub(super) fn live_on_blank_gap(
    parsed: &plinth_markdown::Markdown,
    live: Option<&LiveLeaf>,
    paragraphs: &[usize],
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
            || blank.has_list_row(live.at, paragraphs)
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
    live_key: Option<&crate::mapping::LayoutLiveKey>,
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
    ///
    /// # Panics
    ///
    /// 仅当内部排版器在未指定分帧预算时仍返回未完成状态。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub fn build(
        input: LayoutInput<'_>,
        fonts: &mut FontMeasurer<'_>,
        parsed: &plinth_markdown::Markdown,
        key: Key,
        source: usize,
        live: Option<&LiveLeaf>,
        reuse: Vec<(u64, Arc<LaidBlock>)>,
        later: Option<Later<'_>>,
        near: Option<Near>,
    ) -> (Laid, Vec<(PathBuf, String)>) {
        let (laid, wanted) = Self::build_frame(
            input, fonts, parsed, key, source, live, reuse, later, near, None,
        );
        (laid.expect("unbudgeted layout always completes"), wanted)
    }

    /// 没有旧布局时可传入预算，返回 `None` 表示还有块待排，下一帧继续传入同一个进度。
    /// 有旧布局可沿用时仍由 `later` 决定视口外的补排，不分割可见内容。
    #[allow(
        clippy::too_many_arguments,
        reason = "shares the inputs of Laid::build"
    )]
    pub fn build_frame(
        input: LayoutInput<'_>,
        fonts: &mut FontMeasurer<'_>,
        parsed: &plinth_markdown::Markdown,
        key: Key,
        source: usize,
        live: Option<&LiveLeaf>,
        reuse: Vec<(u64, Arc<LaidBlock>)>,
        later: Option<Later<'_>>,
        near: Option<Near>,
        budget: Option<LayoutBudget<'_>>,
    ) -> (Option<Laid>, Vec<(PathBuf, String)>) {
        // 收集续行或查找已排好的块可能花完时限。大文档从首次排版或复用离屏块开始计时，
        // 即使预算为零也能推进；普通文档仍按原有的视口外补排时限执行。
        let duration = budget.as_ref().map(|b| b.duration);
        let mut deadline = match duration {
            Some(_) => None,
            None => later.as_ref().map(|l| l.deadline),
        };
        let mut budget = budget.filter(|_| later.is_none());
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
            && (live_on_blank_gap(parsed, live, paragraphs)
                || live.is_some_and(|leaf| continuations.contains(leaf.at)));
        // 已有段间几何时无需为光标复制整段原文。围栏需要先确认末行的归属。
        let draft = super::types::DraftBlock::new(key, &input, parsed, live);
        let raw = build_live_raw(
            rope,
            preedit,
            live.filter(|l| !draft.at(l.block)).filter(|l| {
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
        let space_width = fonts
            .advance_faux(
                plinth_render::FontKind::Body,
                plinth_render::Faux::default(),
                key.base,
                ' ',
            )
            .max(1.0);
        let (mut cx, properties) = build_cx(input, fonts, key);
        let env = Env {
            color: cx.colors.text,
            depth: 0,
            strike: false,
            allow_first_line_indent: true,
            in_list: false,
        };
        // 预先算出当前文档下各顶层块的字节范围，便于在排版流中准确锚定块级虚拟挂件。
        let empty = if parsed.blocks.is_empty() && editable {
            rope.filter(|rope| rope.chars().all(char::is_whitespace))
                .map(|rope| 0..rope.len_bytes())
        } else {
            None
        };
        let count = parsed.blocks.len();
        // 分帧排版的大文档即使只有少数长段落，也不应常驻整篇绘制项。
        let near = near.filter(|_| duration.is_some() || count > SHED_BLOCKS);
        let live_key_for_hash = live.map(|l| l.key(preedit));
        let stamp = budget.as_ref().map(|b| BuildKey {
            key,
            source,
            revision: b.revision,
            live: live_key_for_hash.clone(),
            near: near.clone(),
            drawer: source_drawer.clone(),
            widgets: decorations.map_or(0, crate::DecorationSet::block_widget_fingerprint),
            table_widths_rev,
            hidden_blocks_rev,
            editable,
            checked,
        });
        let previous = budget
            .as_mut()
            .and_then(|b| b.building.take())
            .map(|b| *b.0);
        let blank = &parsed.blank_rows;
        let Prefix {
            stamp,
            mut reuse,
            mut blocks,
            mut tops,
            mut starts,
            ranges,
            ordered_ranges,
            mut widgets,
            mut blanks,
            mut order,
            mut has_open_drawer,
            mut y,
            mut below,
            mut chars,
            mut fresh,
        } = match previous {
            Some(prefix) if prefix.stamp == stamp => prefix,
            other => {
                let mut ranges = empty
                    .as_ref()
                    .map_or_else(|| parsed.ranges.clone(), |range| vec![range.clone()]);
                // 已按原文索引排好的空行有独立的命中位置。光标在这些行之间移动时，
                // 不能让上一段的范围跟着光标改变，否则复用和全量重建会得到两套坐标。
                if !on_gap || raw.is_some() {
                    shift_ranges_for_live(&mut ranges, parsed.len, rope, live);
                }
                let ordered_ranges = Self::ordered_prefix(&ranges);
                let mut reuse = BlockReuse::Ordered(reuse);
                if let Some(prefix) = other
                    && prefix.stamp.as_ref().is_some_and(|s| s.key == key)
                {
                    reuse.index().extend(prefix.blocks);
                }
                Prefix {
                    stamp,
                    reuse,
                    ranges,
                    ordered_ranges,
                    blocks: Vec::with_capacity(count),
                    tops: Vec::with_capacity(count),
                    starts: Vec::with_capacity(count),
                    widgets: Vec::new(),
                    blanks: BlankGaps::new(
                        Arc::clone(blank.offsets()),
                        Arc::clone(blank.in_offsets()),
                        space_width,
                    ),
                    order: ToggleOrder::default(),
                    has_open_drawer: false,
                    y: 0.0,
                    below: None,
                    chars: 0,
                    fresh: 0,
                }
            }
        };
        let widget_buckets = WidgetBuckets::collect(
            decorations,
            &ranges[..count.min(ranges.len())],
            ordered_ranges,
        );
        let body_margin = key.base * key.paragraph_gap;
        let body_line = cx.body_line();
        let (offset, height) = super::types::line_box(body_line.above, key.base);
        let indent = (key.base * cx.first_line_indent).min((key.width - key.base).max(0.0));
        let center = offset + height * 0.5;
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
        let mut code_rows = None;
        if on_gap {
            // 未闭合的文末围栏拥有全部尾行。编辑时隔离出来的后文则仍由正文排版。
            if let (Some(leaf), Some((_, raw)), Some(rope)) = (live, raw.as_mut(), rope)
                && let Some(range) = [blank.before(leaf.block + 1), blank.after()]
                    .into_iter()
                    .find(|r| {
                        let s = &blank.offsets()[r.clone()];
                        s.len() > 1 && (s[0]..s[s.len() - 1]).contains(&leaf.at)
                    })
                && crate::mapping::fenced_lines(rope, leaf.range.clone()).is_some_and(|f| !f.closed)
            {
                if range == blank.after() && leaf.block + 1 == blank.before_len() {
                    raw.kind = raw.guess();
                    code_rows = Some(range.start..range.end - 1);
                } else if leaf.at < blank.offsets()[range.start + 1] {
                    raw.kind = raw.guess();
                    code_rows = Some(range.start..range.start + 1);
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
            if let Some(code) = &code_rows
                && !range.is_empty()
                && code.start == range.start
            {
                range.start = code.end.min(range.end);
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
        for (i, (block, &hash)) in parsed
            .blocks
            .iter()
            .zip(&parsed.hashes)
            .enumerate()
            .skip(blocks.len())
        {
            if let Some(budget) = &mut budget
                && deadline.is_some_and(|end| web_time::Instant::now() >= end)
            {
                if near.is_some() && count <= SHED_BLOCKS {
                    cx.memo.keep_only(std::iter::empty());
                }
                *budget.building = Some(Building(Box::new(Prefix {
                    stamp,
                    reuse,
                    blocks,
                    tops,
                    starts,
                    ranges,
                    ordered_ranges,
                    widgets,
                    blanks,
                    order,
                    has_open_drawer,
                    y,
                    below,
                    chars,
                    fresh,
                })));
                return (None, std::mem::take(&mut cx.wanted));
            }
            let repeat = order.visit(parsed, i);
            if key.hide_front_matter && i == 0 && parsed.properties.is_some() {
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
            let block = draft.block(i, block);
            let hash = draft.hash(i, hash);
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
            let hash = toggle_layout_hash(hash, repeat);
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
            // 后台解析期间，实时叶子使用旧树的末端与原文长度差，还会代画新增
            // 的空段。解析追平时，纵使正文、选区和修订号都未变，也不能沿用它。
            // 只隔离这一块，其余数千个普通块仍可按内容复用。
            let hash = if raw.is_some() && !checked {
                plinth_typeset::memo_key(|h| {
                    std::hash::Hash::hash(&("pending-live", source, hash), h)
                })
            } else {
                hash
            };
            let (slots, projected) =
                block_rows(i, parsed.ranges.get(i).map_or(0, |range| range.start));
            let hash = plinth_typeset::BlockGap::layout_key(hash, &slots);
            let kept = later.as_ref().and_then(|later| {
                let (old, block) = later.old.get(i)?;
                let keep = *old == hash
                    && !later.window.contains(&i)
                    && !reuse.index().contains_key(&hash)
                    && deadline.is_some_and(|end| web_time::Instant::now() >= end);
                keep.then(|| Arc::clone(block))
            });
            if kept.is_some() {
                stale.resize(parsed.blocks.len(), false);
                stale[i] = true;
            }
            // 沿用的结果已经释放了要画的项，而这一块在需要保留的范围内：重新排版。
            let (margin, margin_bottom) =
                themed_margins(block, key.base, key.paragraph_gap, false, cx.style);
            let offsets = prose_rows(blank.before(i));
            let collapsed = if continued {
                0.
            } else {
                below.map_or(0.0, |prev: f32| prev.max(margin))
            };
            let space = if editable
                && checked
                && let Some(first) = FirstLine::before_block(
                    parsed,
                    i,
                    rope,
                    &blank.offsets()[offsets.clone()],
                    paragraphs,
                ) {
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
            } else {
                collapsed
            };
            let top = widget_buckets.place(
                WidgetPosition::Before(i),
                key.width,
                y + space,
                &mut widgets,
            );
            let far = |laid: &LaidBlock| {
                near.as_ref()
                    .is_some_and(|near| !near.holds(i, top, laid.height))
            };
            let wanted = |laid: &LaidBlock| !laid.is_shed() || far(laid);
            // 光标附近的正文和标题通常需要重排，不能仅因这里未命中就给整篇文档建索引。
            let editing = live.is_some_and(|l| l.block.abs_diff(i) <= 1)
                && matches!(block, Block::Paragraph(_) | Block::Heading(..));
            let reused = reuse.lookup(i, count, hash, editing, wanted);
            let reused = reused.or_else(|| kept.filter(|laid| wanted(laid)));
            // 连续命中离屏缓存仍要计算间距和位置。恢复分帧排版时也得启动计时，
            // 否则一长串重复块可能在一帧里处理完。仍让首块先完成，保证零预算也能推进。
            if let Some(duration) = duration
                && reused.as_ref().is_none_or(|laid| laid.is_shed())
            {
                deadline.get_or_insert_with(|| web_time::Instant::now() + duration);
            }
            let laid = reused.unwrap_or_else(|| {
                // 很长的文档每排完 [`SHED_BLOCKS`] 块清空一次排版缓存，排版期间缓存不随文档增长。
                fresh += 1;
                if near.is_some() && fresh.is_multiple_of(SHED_BLOCKS) {
                    cx.memo.keep_only(std::iter::empty());
                }
                // 块上缘已在保留区下方，且光标和选择都不在此块，才可省去绘制项。
                if raw.is_none()
                    && drawer_i.is_none()
                    && slots.is_empty()
                    && let Block::Paragraph(inline) = block
                    && near
                        .as_ref()
                        .is_some_and(|n| top >= n.rows.1 && !n.holds(i, top, 0.))
                    && let Some(laid) = cx.layout_shed_paragraph(inline, key.width, env)
                {
                    // 重复段落仍能命中缓存。限制首排时额外持有的索引数量。
                    let laid = Arc::new(laid);
                    if later.is_none() {
                        reuse.remember_shed(hash, &laid);
                    }
                    return laid;
                }
                cx.table_widths = custom_widths;
                cx.drawer = drawer_i.clone();
                let laid = Arc::new(cx.layout_block_with_gaps(
                    block,
                    key.width,
                    env,
                    raw.map(|(_, r)| r),
                    key.block_options(),
                    slots,
                ));
                cx.drawer = None;
                cx.table_widths = None;
                laid
            });
            // 不在需要保留的范围内的块释放要画的项；显示原文或打开抽屉的块总是保留。
            let laid = if !laid.is_shed() && raw.is_none() && drawer_i.is_none() && far(&laid) {
                let shed = Arc::new(laid.shed());
                // 带行内格式的段落和标题不走纯文本测高路径，也复用有上限的离屏缓存。
                if later.is_none() && matches!(block, Block::Paragraph(_) | Block::Heading(..)) {
                    reuse.remember_shed(hash, &shed);
                }
                shed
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
        if checked
            && editable
            && let Some(rope) = rope
        {
            blanks.align_list_rows(parsed, rope, &mut cx);
        }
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
            source_rows: checked,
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
            toggle_repeats: order.repeats,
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
        (Some(laid), wanted)
    }
}

#[cfg(test)]
#[test]
fn block_reuse_indexes_only_after_unexpected_displacement() {
    let blocks: Vec<_> = (0..5)
        .map(|i| (i, Arc::new(LaidBlock::default())))
        .collect();
    let mut reuse = BlockReuse::Ordered(blocks.clone());
    let wanted = |_: &LaidBlock| true;
    reuse.remember_shed(99, &blocks[0].1);
    let first = reuse.lookup(0, 5, 0, false, wanted).unwrap();
    assert!(Arc::ptr_eq(&first, &blocks[0].1));
    assert!(reuse.lookup(1, 5, 99, true, wanted).is_none());
    assert!(reuse.lookup(3, 5, 3, true, |_| false).is_none());
    let last = reuse.lookup(5, 6, 4, false, wanted).unwrap();
    assert!(Arc::ptr_eq(&last, &blocks[4].1));
    assert!(matches!(reuse, BlockReuse::Ordered(_)));
    let moved = reuse.lookup(0, 5, 4, false, wanted).unwrap();
    assert!(Arc::ptr_eq(&moved, &blocks[4].1));
    assert!(matches!(reuse, BlockReuse::Indexed(_)));
    assert!(reuse.lookup(1, 5, 4, false, |_| false).is_none());
}

#[cfg(test)]
#[test]
fn restoring_shed_blocks_keeps_positional_reuse() {
    let full = Arc::new(LaidBlock::default());
    let shed = Arc::new(full.shed());
    let tail = Arc::new(LaidBlock::default().shed());
    let blocks = vec![(1, Arc::clone(&full)), (2, shed), (1, Arc::clone(&tail))];
    let visible = |block: &LaidBlock| !block.is_shed();

    for (i, count) in [(1, 3), (2, 4)] {
        let mut reuse = BlockReuse::Ordered(blocks.clone());
        // 首次输入把原来在保留区外的块带进来。原位和拆段后从文末对齐都应只重排这一块。
        assert!(reuse.lookup(i, count, 2, false, visible).is_none());
        assert!(matches!(reuse, BlockReuse::Ordered(_)));
        let next = reuse.lookup(i + 1, count, 1, false, |_| true).unwrap();
        assert!(Arc::ptr_eq(&next, &tail));
        let first = reuse.lookup(0, count, 1, false, visible).unwrap();
        assert!(Arc::ptr_eq(&first, &full));
    }
}

#[cfg(test)]
#[test]
fn first_layout_bounds_the_cache_for_repeated_offscreen_paragraphs() {
    let mut reuse = BlockReuse::Ordered(Vec::new());
    let block = Arc::new(LaidBlock::default().shed());
    for key in 0..=SHED_BLOCKS {
        reuse.remember_shed(key as u64, &block);
    }
    assert_eq!(reuse.index().len(), SHED_BLOCKS);
    assert!(reuse.lookup(0, 1, 0, false, |b| !b.is_shed()).is_none());
    assert!(Arc::ptr_eq(
        &block,
        &reuse.lookup(0, 1, 0, false, |_| true).unwrap()
    ));
}

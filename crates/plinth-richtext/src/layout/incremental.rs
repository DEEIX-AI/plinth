//! 排版结果的局部增量更新：视口 `Near` 缓冲刷新（[`Laid::refresh_near`]）与单块快路径修补（[`Laid::patch_edited`]）。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use plinth_render::FontMeasurer;
use plinth_typeset::{Env, LaidBlock, ParagraphGap, themed_margins};

use crate::decorations::DecorationSet;
use crate::mapping::{LiveLeaf, source_candidates};

use super::blanks::FirstLine;
use super::build::{
    drawer_input_for_block, live_on_blank_gap, mix_live_and_drawer_hash, shift_ranges_for_live,
};
use super::types::{
    LayoutInput, Near, SHED_BLOCKS, block_has_toggle, build_cx, build_cx_mut, build_live_raw,
    line_box, prepare_memo,
};
use super::{Laid, block_layout_hash};

fn trailing_gap_height(
    gap: ParagraphGap,
    offset_count: usize,
    visible: usize,
    first: FirstLine,
) -> f32 {
    if visible > 0 {
        gap.row_bottom(visible - 1)
    } else if offset_count == 2 && first == FirstLine::Joined {
        0.0
    } else if offset_count == 2 && first == FirstLine::Continuation {
        gap.row_bottom(0) - gap.row_top(0)
    } else {
        gap.row_bottom(0)
    }
}

impl Laid {
    /// 收集 `near` 覆盖到的所有顶层块索引区间（按 `tops` 二分，O(log N)）。
    fn near_ranges(&self, near: &Near) -> Vec<std::ops::Range<usize>> {
        let len = self.blocks.len();
        let mut ranges = Vec::with_capacity(1 + near.blocks.len());
        let vis = self.blocks_in(near.rows.0, near.rows.1);
        if vis.start < vis.end {
            ranges.push(vis.start.min(len)..vis.end.min(len));
        }
        for r in &near.blocks {
            let s = r.start.min(len);
            let e = r.end.min(len);
            if s < e {
                ranges.push(s..e);
            }
        }
        ranges
    }

    /// 纯滚动或跳转跨出 [`Near`] 缓冲范围时的就地刷新：只释放离开范围的块、只重排新进入且已释放的块，
    /// 避免重建整篇文档的块表、哈希表与空行表。
    pub fn refresh_near(
        &mut self,
        input: LayoutInput<'_>,
        fonts: &mut FontMeasurer<'_>,
        parsed: &plinth_markdown::Markdown,
        live: Option<&LiveLeaf>,
        near: Near,
    ) -> Vec<(PathBuf, String)> {
        if (self.near.is_none() && self.blocks.len() <= SHED_BLOCKS)
            || self.blocks.len() != parsed.blocks.len()
        {
            return Vec::new();
        }
        let old_ranges = self
            .near
            .as_ref()
            .map(|n| self.near_ranges(n))
            .unwrap_or_default();
        let new_ranges = self.near_ranges(&near);
        let live_block = live.map(|l| l.block);
        let source_drawer = input.source_drawer.clone();

        // 1. 释放已离开新 `near` 范围的旧块。
        for range in old_ranges {
            for i in range {
                if live_block == Some(i)
                    || self.blocks[i]
                        .1
                        .source_targets()
                        .iter()
                        .any(|t| t.drawer_open)
                {
                    continue;
                }
                if !near.holds(i, self.tops[i], self.blocks[i].1.height)
                    && !self.blocks[i].1.is_shed()
                {
                    let shed = self.blocks[i].1.shed();
                    self.blocks[i].1 = Arc::new(shed);
                }
            }
        }

        // 2. 仅对新 `near` 范围内已释放的块执行局部排版。
        let needs_layout = new_ranges
            .iter()
            .any(|r| self.blocks[r.clone()].iter().any(|(_, b)| b.is_shed()));
        let mut wanted = Vec::new();
        let mut deltas: Vec<(usize, f32, isize)> = Vec::new();
        if needs_layout {
            let key = self.key;
            let draft = super::types::DraftHeading::new(key, &input, parsed, live);
            let raw = build_live_raw(
                input.rope,
                input.preedit,
                live.filter(|l| !draft.at(l.block)),
                parsed,
                key.hide_syntax,
            );
            let table_widths = input.table_widths;
            let rope = input.rope;
            prepare_memo(input.memo, key);
            let (mut cx, properties) = build_cx(input, fonts, key);
            let env = Env {
                color: cx.colors.text,
                depth: 0,
                strike: false,
                allow_first_line_indent: true,
                in_list: false,
            };
            for range in &new_ranges {
                for i in range.clone() {
                    if (key.hide_front_matter && i == 0 && parsed.properties.is_some())
                        || self.is_block_hidden(i)
                        || !self.blocks[i].1.is_shed()
                    {
                        continue;
                    }
                    let env = Env {
                        allow_first_line_indent: !self.blanks.continuations.connects(i),
                        ..env
                    };
                    let old_h = self.blocks[i].1.height;
                    let old_chars = self.blocks[i].1.chars;
                    let block = if let (0, Some(panel)) = (i, &properties) {
                        panel
                    } else {
                        &parsed.blocks[i]
                    };
                    let block = draft.block(i, block);
                    cx.repeat = if block_has_toggle(block) {
                        let h = parsed.hashes[i];
                        parsed.hashes[..i].iter().filter(|&&x| x == h).count() as u32
                    } else {
                        0
                    };
                    cx.toggles.clear();
                    let raw_i = raw
                        .as_ref()
                        .filter(|r| r.0 == i && !(i == 0 && properties.is_some()))
                        .map(|(_, r)| r);
                    cx.table_widths = table_widths.and_then(|m| m.get(&i)).map(Vec::as_slice);
                    cx.drawer = if !(i == 0 && properties.is_some())
                        && let Some(active) = &source_drawer
                        && let Some(br) = self.ranges.get(i)
                        && let Some(rope) = rope
                        && active.range.start >= br.start
                        && active.range.end <= br.end
                        && br.start < br.end
                        && br.end <= rope.len_bytes()
                    {
                        let s = rope.char_to_byte(rope.byte_to_char(br.start));
                        let e = rope.char_to_byte(rope.byte_to_char(br.end));
                        (s < e && active.range.start >= s && active.range.end <= e).then(|| {
                            plinth_typeset::SourceDrawerInput {
                                block_text: rope.byte_slice(s..e).to_string().into(),
                                rel_range: (active.range.start - s)..(active.range.end - s),
                                kind: active.kind,
                                layout: active.layout,
                                mermaid_toggle_id: active.mermaid_toggle_id,
                                fallback_mermaid: active.fallback_mermaid.clone(),
                                parse_options: parsed.parse_options,
                            }
                        })
                    } else {
                        None
                    };
                    // 滚动后只恢复绘制数据，保留离开视口前同一份空段几何。
                    let laid = cx.layout_block_with_gaps(
                        block,
                        key.width,
                        env,
                        raw_i,
                        key.block_options(),
                        self.blocks[i].1.blank_slots().to_vec(),
                    );
                    cx.drawer = None;
                    cx.table_widths = None;
                    let dy = laid.height - old_h;
                    let dc = laid.chars as isize - old_chars as isize;
                    if source_drawer.is_some()
                        && laid.source_targets().iter().any(|t| t.drawer_open)
                    {
                        self.has_open_drawer = true;
                    }
                    self.blocks[i].1 = Arc::new(laid);
                    if dy.abs() > 0.0 || dc != 0 {
                        deltas.push((i, dy, dc));
                    }
                }
            }
            wanted = std::mem::take(&mut cx.wanted);
            // 只遍历新 `near` 范围内的活跃块清理缓存，不扫描全篇 3 万块。
            cx.memo.keep_only(
                new_ranges
                    .iter()
                    .flat_map(|r| self.blocks[r.clone()].iter().map(|(_, b)| &*b.memo)),
            );
        } else {
            input.memo.keep_only(
                new_ranges
                    .iter()
                    .flat_map(|r| self.blocks[r.clone()].iter().map(|(_, b)| &*b.memo)),
            );
        }

        if !deltas.is_empty() {
            let mut blank_shifts = Vec::with_capacity(deltas.len());
            for (i, dy, dc) in deltas {
                self.apply_block_delta(i, dy, dc, &mut blank_shifts);
            }
            if !blank_shifts.is_empty() {
                self.blanks.shift_blocks(&blank_shifts);
                self.widgets.shift_blocks(&blank_shifts);
            }
        }

        self.near = Some(near);
        self.caret.set(None);
        wanted
    }

    fn apply_block_delta(
        &mut self,
        i: usize,
        dy: f32,
        dc: isize,
        blank_shifts: &mut Vec<(usize, f32)>,
    ) {
        if dy.abs() > 0.0 {
            for top in &mut self.tops[i + 1..] {
                *top += dy;
            }
            self.height += dy;
            blank_shifts.push((i, dy));
        }
        if dc != 0 {
            for s in &mut self.starts[i + 1..] {
                *s = usize::try_from(*s as isize + dc).unwrap_or(0);
            }
            self.chars = usize::try_from(self.chars as isize + dc).unwrap_or(0);
        }
    }

    /// 块数未变的常规单块实时输入快路径：仅重排改动的 1–2 个顶层块，就地平移后续块的 `tops`、
    /// `starts` 与 `gaps`，跳过全篇哈希表构建与空行表重建。不满足快路径前提时返回 `None` 交由
    /// [`Laid::build`] 完整重建。
    pub fn patch_edited(
        &mut self,
        mut input: LayoutInput<'_>,
        fonts: &mut FontMeasurer<'_>,
        parsed: &plinth_markdown::Markdown,
        source: usize,
        live: Option<&LiveLeaf>,
        near: Near,
    ) -> Option<Vec<(PathBuf, String)>> {
        let n = self.blocks.len();
        if n == 0
            || n != parsed.blocks.len()
            || self.pending()
            || self.hidden_blocks_rev != input.hidden_blocks_rev
            || self.hidden.as_slice() != input.hidden_blocks
            || live.is_some_and(|l| l.blank)
            // 临时预览跳过了空行。仅遍历已有槽位无法发现这些缺失的行。
            || self.source_rows != input.has_current_source(parsed)
            || (input.editable && (!self.source_rows || live_on_blank_gap(parsed, live)))
            || !self
                .blanks
                .matches_continuations(parsed, input.rope, input.paragraph_starts)
            || (input.editable
                && live.is_some_and(|leaf| self.blanks.continuations.contains(leaf.at)))
        {
            return None;
        }

        let front_matter_hidden = self.key.hide_front_matter && parsed.properties.is_some();
        let has_properties_panel = !front_matter_hidden && input.properties.is_some();
        let first_visible = usize::from(front_matter_hidden);
        if first_visible >= n {
            return None;
        }
        if front_matter_hidden
            && (self.blocks[0].0 != 0
                || self.blocks[0].1.height != 0.0
                || self.blocks[0].1.chars != 0
                || self.widgets.has_widget_on_block(0))
        {
            return None;
        }
        if (front_matter_hidden || has_properties_panel)
            && (self.live.as_ref().is_some_and(|k| k.block == 0)
                || live.is_some_and(|l| l.block == 0))
        {
            return None;
        }

        // 计算最新原文范围与有序前缀，供挂件归属检查与源码抽屉定位复用。
        let mut new_ranges = parsed.ranges.clone();
        shift_ranges_for_live(&mut new_ranges, parsed.len, input.rope, live);
        let new_ordered = Self::ordered_prefix(&new_ranges);

        let new_widgets_hash = input
            .decorations
            .map_or(0, DecorationSet::block_widget_fingerprint);
        if !self.widgets.can_patch_in_place(
            input.decorations,
            &new_ranges[..n.min(new_ranges.len())],
            new_ordered,
        ) {
            return None;
        }

        // 核对文末空行槽是否存在与 `Laid::build` 一致。
        let after = self
            .blanks
            .continuations
            .remaining(parsed.blank_rows.offsets(), parsed.blank_rows.after());
        let should_have_trailing = input.has_current_source(parsed) && after.len() > 1 && {
            let start = parsed.blank_rows.offsets()[after.start];
            input.paragraph_starts.binary_search(&start).is_ok()
                || after.len() > 2
                || live.is_some_and(|l| l.at >= start)
        };
        let trailing_info = self.blanks.trailing_gap_info();
        if trailing_info.is_some() != should_have_trailing {
            return None;
        }

        // 定位打开的源码抽屉所属顶层块（至多 1 块）。
        let mut drawer_target: Option<(usize, plinth_typeset::SourceDrawerInput)> = None;
        if let Some(active) = &input.source_drawer {
            for i in source_candidates(
                &new_ranges,
                new_ordered,
                active.range.start..=active.range.end,
            ) {
                if front_matter_hidden && i == 0 {
                    continue;
                }
                if let Some(d) = drawer_input_for_block(
                    i,
                    i == 0 && has_properties_panel,
                    &input.source_drawer,
                    &new_ranges,
                    input.rope,
                    parsed.parse_options,
                ) {
                    if drawer_target.is_some() {
                        return None;
                    }
                    drawer_target = Some((i, d));
                }
            }
        }

        let draft = super::types::DraftHeading::new(self.key, &input, parsed, live);
        let live_key = live.map(|l| l.key(input.preedit));
        let raw = build_live_raw(
            input.rope,
            input.preedit,
            live.filter(|l| !draft.at(l.block)),
            parsed,
            self.key.hide_syntax,
        );

        // 找出所有需要重排的顶层块：旧光标块、新光标块、旧/新抽屉块，以及内容哈希发生变化的块。
        let old_live_block = self.live.as_ref().map(|k| k.block).filter(|&i| i < n);
        let new_live_block = live.map(|l| l.block).filter(|&i| i < n);
        let mut dirty: Vec<usize> = Vec::with_capacity(4);
        let mut push_dirty = |idx: usize| -> bool {
            if !dirty.contains(&idx) {
                dirty.push(idx);
                if dirty.len() > 4 {
                    return false;
                }
            }
            true
        };
        if let Some(b) = old_live_block {
            let _ = push_dirty(b);
        }
        if let Some(b) = new_live_block {
            let _ = push_dirty(b);
        }

        let has_table_widths = input.table_widths.is_some_and(|m| !m.is_empty());
        let has_continuations = self.blanks.has_continuations();
        // 属性面板来自本次排版输入，不在解析器的统计中。
        let check_toggles = parsed.render_index.toggles > 0 || input.properties.is_some();
        let mut repeats: Option<HashMap<u64, u32>> = None;
        let mut block_repeats: Vec<(usize, u32)> = Vec::new();
        for i in 0..n {
            if self.is_block_hidden(i) || (front_matter_hidden && i == 0) {
                continue;
            }
            let eff_block = if let (0, Some(panel)) = (i, input.properties.as_ref()) {
                panel
            } else {
                &parsed.blocks[i]
            };
            let custom_widths = if has_table_widths {
                input
                    .table_widths
                    .and_then(|m| m.get(&i))
                    .map(Vec::as_slice)
            } else {
                None
            };
            let continued = has_continuations && self.blanks.continuations.connects(i);
            let base_hash = if let (0, Some(panel)) = (i, input.properties.as_ref()) {
                plinth_typeset::memo_key(|h| std::hash::Hash::hash(&(parsed.hashes[0], panel), h))
            } else {
                block_layout_hash(draft.hash(i, parsed.hashes[i]), custom_widths, continued)
            };
            let repeat = if check_toggles && block_has_toggle(eff_block) {
                *repeats
                    .get_or_insert_with(HashMap::new)
                    .entry(base_hash)
                    .and_modify(|cnt| *cnt += 1)
                    .or_insert(0)
            } else {
                0
            };
            if repeat != 0 {
                block_repeats.push((i, repeat));
            }
            let with_repeat = match repeat {
                0 => base_hash,
                cnt => plinth_typeset::memo_key(|h| std::hash::Hash::hash(&(base_hash, cnt), h)),
            };
            let drawer_i = drawer_target
                .as_ref()
                .filter(|(idx, _)| *idx == i)
                .map(|(_, d)| d);
            let raw_i_present = raw
                .as_ref()
                .is_some_and(|r| r.0 == i && !(i == 0 && has_properties_panel));
            let expected_hash =
                mix_live_and_drawer_hash(with_repeat, raw_i_present, live_key.as_ref(), drawer_i);
            let matches = if self.blocks[i].0 == expected_hash {
                true
            } else {
                let with_slots = plinth_typeset::BlockGap::layout_key(
                    expected_hash,
                    self.blocks[i].1.blank_slots(),
                );
                self.blocks[i].0 == with_slots
            };
            if !matches && !push_dirty(i) {
                return None;
            }
        }
        if dirty.is_empty()
            || !self.blanks.matches_layout(
                parsed,
                input.rope,
                input.paragraph_starts,
                &self.ranges,
                &dirty,
            )
        {
            return None;
        }
        dirty.sort_unstable();
        let main = parsed.blank_rows.before_len();
        for &i in &dirty {
            if i >= main
                || self.is_block_hidden(i)
                || (i == 0 && (front_matter_hidden || has_properties_panel))
                || self.blocks[i].1.editing_blank_height() > 0.0
                || !self.blocks[i].1.blank_slots().is_empty()
                || parsed.blank_rows.in_block(i).next().is_some()
            {
                return None;
            }
        }

        // 核对脏块前后块间距（`themed_margins`）与文末空行高度是否未变；
        // 若块类型变化导致折算边距变化（如 `#foo` 变成 `# foo`），安全回退 `Laid::build`。
        let body_margin = self.key.base * self.key.paragraph_gap;
        let body_h = self.body_line.height();
        let body_offset = line_box(self.body_line.above, self.key.base).0;
        let margins_of = |k: usize| {
            let b = if let (0, Some(panel)) = (k, input.properties.as_ref()) {
                panel
            } else {
                &parsed.blocks[k]
            };
            themed_margins(
                draft.block(k, b),
                self.key.base,
                self.key.paragraph_gap,
                false,
                input.style,
            )
        };
        // 长文普通段落只在高度不变时原位更新。挂件、折叠和结构块沿用原有校验。
        let long_paragraph_edit = self.near.is_some()
            && !self.widgets.has_any()
            && self.hidden.is_empty()
            && dirty
                .iter()
                .all(|&i| matches!(parsed.blocks[i], plinth_markdown::Block::Paragraph(_)));
        let verify_space_before = |k: usize| -> bool {
            let prev = (k > first_visible).then(|| k - 1);
            let prev_mb = prev.map(|p| margins_of(p).1);
            let (margin_k, _) = margins_of(k);
            let gap = self.blanks.gap_before_info(k);
            let expected = match gap {
                Some((_, visible_stops)) => ParagraphGap::between(
                    prev_mb.unwrap_or_default(),
                    margin_k,
                    body_margin,
                    body_h,
                )
                .height(visible_stops),
                None => {
                    if self.blanks.continuations.connects(k) {
                        0.0
                    } else {
                        prev_mb.map_or(0.0, |p| p.max(margin_k))
                    }
                }
            };
            let prev_end = prev.map_or(0.0, |p| {
                self.tops[p] + self.blocks[p].1.height + self.widgets.height_after(p)
            });
            if self.source_rows && gap.is_none() {
                // 旧槽位只能证明已有空行仍在。即使全文空行数没变，也可能有
                // 一行从普通的块间分隔变成需要排版的文首空行。
                let rows = &parsed.blank_rows;
                let range = self
                    .blanks
                    .continuations
                    .remaining(rows.offsets(), rows.before(k));
                if FirstLine::before_block(
                    parsed,
                    k,
                    input.rope,
                    &rows.offsets()[range],
                    input.paragraph_starts,
                )
                .is_some()
                {
                    return false;
                }
            }
            if long_paragraph_edit && gap.is_none() {
                // 大坐标相减会丢失段距的小数位。按初排的加法顺序核对顶部，不放宽容差。
                if self.tops[k] == prev_end + expected {
                    return true;
                }
            }
            let actual = (self.tops[k] - self.widgets.height_before(k)) - prev_end;
            (actual - expected).abs() <= 1e-3
        };
        for &i in &dirty {
            if !verify_space_before(i) {
                return None;
            }
            if i + 1 < n && !verify_space_before(i + 1) {
                return None;
            }
            if i + 1 == n {
                let mb = margins_of(i).1;
                if (self.next_paragraph.1 - (mb + body_offset)).abs() > 1e-3 {
                    return None;
                }
                if let Some((actual_h, offset_count, visible_stops, first)) = trailing_info {
                    let gap = ParagraphGap::between(mb, 0.0, body_margin, body_h);
                    let expected_h = trailing_gap_height(gap, offset_count, visible_stops, first);
                    if (actual_h - expected_h).abs() > 1e-3 {
                        return None;
                    }
                }
            }
        }

        let repeat_of = |i: usize| -> u32 {
            block_repeats
                .iter()
                .find(|&&(idx, _)| idx == i)
                .map_or(0, |&(_, cnt)| cnt)
        };

        let key = self.key;
        prepare_memo(input.memo, key);

        let mut new_blocks: Vec<(usize, u64, LaidBlock)> = Vec::with_capacity(dirty.len());
        let mut patched_in_place: Option<(usize, f32, isize)> = None;
        let same_parsed = self.source == source;
        let table_widths = input.table_widths;
        let wanted = {
            let mut cx = build_cx_mut(&mut input, fonts, key);
            let env = Env {
                color: cx.colors.text,
                depth: 0,
                strike: false,
                allow_first_line_indent: true,
                in_list: false,
            };
            // 超大单块（长代码/长列表/长表格）原位修补快路径：若当前独占该块且仅改动单个子项，
            // 直接原位修补 `LaidBlock`，跳过整块数万项的重建与空间索引排序。
            if dirty.len() == 1
                && !block_has_toggle(&parsed.blocks[dirty[0]])
                && drawer_target
                    .as_ref()
                    .is_none_or(|(idx, _)| *idx != dirty[0])
            {
                let i = dirty[0];
                let block = &parsed.blocks[i];
                let base_hash = parsed.hashes[i];
                let custom_widths = table_widths.and_then(|m| m.get(&i)).map(Vec::as_slice);
                let continued = self.blanks.continuations.connects(i);
                let env = Env {
                    allow_first_line_indent: !continued,
                    ..env
                };
                let effective_hash = block_layout_hash(base_hash, custom_widths, continued);
                let raw_i = raw.as_ref().filter(|r| r.0 == i).map(|(_, r)| r);
                if raw_i.is_some()
                    && let Some(laid_mut) = Arc::get_mut(&mut self.blocks[i].1)
                {
                    let old_h = laid_mut.height;
                    let old_chars = laid_mut.chars;
                    cx.repeat = repeat_of(i);
                    cx.toggles.clear();
                    cx.table_widths = custom_widths;
                    let patched =
                        cx.patch_block(laid_mut, block, same_parsed, key.width, env, raw_i);
                    cx.table_widths = None;
                    if patched {
                        let hash =
                            mix_live_and_drawer_hash(effective_hash, true, live_key.as_ref(), None);
                        let dy = laid_mut.height - old_h;
                        let dc = laid_mut.chars as isize - old_chars as isize;
                        self.blocks[i].0 = hash;
                        patched_in_place = Some((i, dy, dc));
                    }
                }
            }
            if patched_in_place.is_none() {
                for &i in &dirty {
                    let block = draft.block(i, &parsed.blocks[i]);
                    let base_hash = draft.hash(i, parsed.hashes[i]);
                    let custom_widths = table_widths.and_then(|m| m.get(&i)).map(Vec::as_slice);
                    let continued = self.blanks.continuations.connects(i);
                    let env = Env {
                        allow_first_line_indent: !continued,
                        ..env
                    };
                    let effective_hash = block_layout_hash(base_hash, custom_widths, continued);
                    let repeat = repeat_of(i);
                    let with_repeat = match repeat {
                        0 => effective_hash,
                        cnt => plinth_typeset::memo_key(|h| {
                            use std::hash::Hash;
                            (effective_hash, cnt).hash(h);
                        }),
                    };
                    let raw_i = raw.as_ref().filter(|r| r.0 == i).map(|(_, r)| r);
                    let drawer_i = drawer_target
                        .as_ref()
                        .filter(|(idx, _)| *idx == i)
                        .map(|(_, d)| d);
                    let hash = mix_live_and_drawer_hash(
                        with_repeat,
                        raw_i.is_some(),
                        live_key.as_ref(),
                        drawer_i,
                    );
                    cx.repeat = repeat;
                    cx.toggles.clear();
                    cx.table_widths = custom_widths;
                    cx.drawer = drawer_i.cloned();
                    // 滚动后只恢复绘制数据，保留离开视口前同一份空段几何。
                    let laid = cx.layout_block_with_gaps(
                        block,
                        key.width,
                        env,
                        raw_i,
                        key.block_options(),
                        self.blocks[i].1.blank_slots().to_vec(),
                    );
                    cx.drawer = None;
                    cx.table_widths = None;
                    // 新增空行或长文段落高度改变时，让 `Laid::build` 重新定位后文，
                    // 避免整体平移产生的舍入误差。此时尚未写回任何改动块。
                    if laid.editing_blank_height() > 0.0
                        || (long_paragraph_edit && laid.height != self.blocks[i].1.height)
                    {
                        return None;
                    }
                    new_blocks.push((i, hash, laid));
                }
            }
            std::mem::take(&mut cx.wanted)
        };

        let mut blank_shifts: Vec<(usize, f32)> = Vec::with_capacity(4);
        if let Some((i, dy, dc)) = patched_in_place {
            self.apply_block_delta(i, dy, dc, &mut blank_shifts);
        }

        // 就地替换改动的块并按高度差与字符数差平移后续块。
        for (i, hash, new_block) in new_blocks {
            let old_h = self.blocks[i].1.height;
            let old_chars = self.blocks[i].1.chars;
            let dy = new_block.height - old_h;
            let dc = new_block.chars as isize - old_chars as isize;
            let far = self
                .near
                .as_ref()
                .is_some_and(|kept| !kept.holds(i, self.tops[i], new_block.height));
            let is_live = new_live_block == Some(i);
            let has_drawer = drawer_target.as_ref().is_some_and(|(idx, _)| *idx == i);
            let stored = if far && !is_live && !has_drawer {
                Arc::new(new_block.shed())
            } else {
                Arc::new(new_block)
            };
            self.blocks[i] = (hash, stored);
            self.apply_block_delta(i, dy, dc, &mut blank_shifts);
        }

        // 就地更新原文范围、行号、挂件与空行偏移表。
        self.ranges = new_ranges;
        self.ordered_ranges = new_ordered;
        self.lines.clone_from(&parsed.lines);
        self.blanks.commit_edit(
            &blank_shifts,
            Arc::clone(parsed.blank_rows.offsets()),
            Arc::clone(parsed.blank_rows.in_offsets()),
        );
        self.widgets
            .commit_patch(input.decorations, new_widgets_hash, &blank_shifts);
        self.has_open_drawer = drawer_target.as_ref().is_some_and(|&(idx, _)| {
            self.blocks
                .get(idx)
                .is_some_and(|(_, b)| b.source_targets().iter().any(|t| t.drawer_open))
        });
        self.source = source;
        self.live = live_key;
        self.table_widths_rev = input.table_widths_rev;
        self.caret.set(None);

        // 清理缓存（大文档只保留活跃块对应缓存，避免长期键入导致缓存增长）。
        if let Some(kept) = self.near.clone() {
            let active = self.near_ranges(&kept);
            input.memo.sweep(
                active
                    .iter()
                    .flat_map(|r| self.blocks[r.clone()].iter().map(|(_, b)| &*b.memo)),
            );
            if !kept.covers(&near, key.tall) {
                let extra = self.refresh_near(input, fonts, parsed, live, near);
                let mut wanted = wanted;
                wanted.extend(extra);
                return Some(wanted);
            }
        } else {
            input.memo.sweep(self.blocks.iter().map(|(_, b)| &*b.memo));
        }

        Some(wanted)
    }
}

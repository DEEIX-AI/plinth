//! 排版结果的局部增量更新：视口 `Near` 缓冲刷新（[`Laid::refresh_near`]）与单块快路径修补（[`Laid::patch_edited`]）。

use std::path::PathBuf;
use std::sync::Arc;

use plinth_render::Frame;
use plinth_typeset::{Env, LaidBlock};

use crate::decorations::DecorationSet;
use crate::mapping::LiveLeaf;

use super::build::{live_on_blank_gap, shift_ranges_for_live};
use super::types::{
    LayoutInput, Near, SHED_BLOCKS, block_has_toggle, build_cx, build_cx_mut, build_live_raw,
    prepare_memo,
};
use super::{Laid, block_layout_hash};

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
        frame: &mut Frame<'_>,
        parsed: &plinth_markdown::Markdown,
        live: Option<&LiveLeaf>,
        near: Near,
    ) -> Vec<(PathBuf, String)> {
        if self.blocks.len() <= SHED_BLOCKS || self.blocks.len() != parsed.blocks.len() {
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
            let raw = build_live_raw(input.rope, input.preedit, live, parsed, key.hide_syntax);
            let table_widths = input.table_widths;
            let rope = input.rope;
            prepare_memo(input.memo, key);
            let (mut cx, properties) = build_cx(input, frame, key);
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
                    let laid = cx.layout_block_with_list_gaps(
                        block,
                        key.width,
                        env,
                        raw_i,
                        key.block_options(),
                        (
                            self.blocks[i].1.blank_slots().to_vec(),
                            self.blocks[i].1.list_gaps().to_vec(),
                        ),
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
        frame: &mut Frame<'_>,
        parsed: &plinth_markdown::Markdown,
        source: usize,
        live: Option<&LiveLeaf>,
        near: Near,
    ) -> Option<Vec<(PathBuf, String)>> {
        let n = self.blocks.len();
        if n == 0
            || n != parsed.blocks.len()
            || self.pending()
            || self.widgets.fingerprint() != 0
            || input
                .decorations
                .map_or(0, DecorationSet::block_widget_fingerprint)
                != 0
            || input.source_drawer.is_some()
            || self.has_open_drawer
            || self.hidden_blocks_rev != input.hidden_blocks_rev
            || self.hidden.as_slice() != input.hidden_blocks
            || input.properties.is_some()
            || (self.key.hide_front_matter && parsed.properties.is_some())
            || parsed.blank_rows.before_len() != n
            || live.is_some_and(|l| l.blank)
            || (input.editable
                && (!input.has_current_source(parsed) || live_on_blank_gap(parsed, live)))
            || !self
                .blanks
                .matches_continuations(parsed, input.rope, input.paragraph_starts)
        {
            return None;
        }

        // 找出所有需要重排的顶层块：旧光标块、新光标块，以及内容哈希发生变化的块。
        let old_live_block = self.live.as_ref().map(|k| k.0).filter(|&i| i < n);
        let new_live_block = live.map(|l| l.block).filter(|&i| i < n);
        let mut dirty: Vec<usize> = Vec::with_capacity(4);
        if let Some(b) = old_live_block {
            dirty.push(b);
        }
        if let Some(b) = new_live_block
            && !dirty.contains(&b)
        {
            dirty.push(b);
        }
        let has_table_widths = input.table_widths.is_some_and(|m| !m.is_empty());
        let has_continuations = self.blanks.has_continuations();
        for i in 0..n {
            if self.is_block_hidden(i) {
                continue;
            }
            let custom_widths = if has_table_widths {
                input
                    .table_widths
                    .and_then(|m| m.get(&i))
                    .map(Vec::as_slice)
            } else {
                None
            };
            let continued = has_continuations && self.blanks.continuations.connects(i);
            let expected_hash = block_layout_hash(parsed.hashes[i], custom_widths, continued);
            let matches = if self.blocks[i].0 == expected_hash {
                true
            } else {
                let expected_hash = plinth_typeset::BlockGap::layout_key(
                    expected_hash,
                    self.blocks[i].1.blank_slots(),
                );
                self.blocks[i].0 == expected_hash
            };
            if !matches && !dirty.contains(&i) {
                dirty.push(i);
                if dirty.len() > 4 {
                    return None;
                }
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
        for &i in &dirty {
            if self.is_block_hidden(i)
                || block_has_toggle(&parsed.blocks[i])
                || self.blocks[i].1.editing_blank_height() > 0.0
                || !self.blocks[i].1.blank_slots().is_empty()
                || parsed.blank_rows.in_block(i).next().is_some()
            {
                return None;
            }
        }

        let key = self.key;
        let live_key = live.map(|l| l.key(input.preedit));
        let raw = build_live_raw(input.rope, input.preedit, live, parsed, key.hide_syntax);
        prepare_memo(input.memo, key);

        let mut new_blocks: Vec<(usize, u64, LaidBlock)> = Vec::with_capacity(dirty.len());
        let mut patched_in_place: Option<(usize, f32, isize)> = None;
        let same_parsed = self.source == source;
        let table_widths = input.table_widths;
        let wanted = {
            let mut cx = build_cx_mut(&mut input, frame, key);
            let env = Env {
                color: cx.colors.text,
                depth: 0,
                strike: false,
                allow_first_line_indent: true,
                in_list: false,
            };
            // 超大单块（长代码/长列表/长表格）原位修补快路径：若当前独占该块且仅改动单个子项，
            // 直接原位修补 `LaidBlock`，跳过整块数万项的重建与空间索引排序。
            if dirty.len() == 1 {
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
                    cx.repeat = 0;
                    cx.toggles.clear();
                    cx.table_widths = custom_widths;
                    let patched =
                        cx.patch_block(laid_mut, block, same_parsed, key.width, env, raw_i);
                    cx.table_widths = None;
                    if patched {
                        let hash = match &live_key {
                            Some(lk) => plinth_typeset::memo_key(|h| {
                                use std::hash::Hash;
                                (effective_hash, lk).hash(h);
                            }),
                            None => effective_hash,
                        };
                        let dy = laid_mut.height - old_h;
                        let dc = laid_mut.chars as isize - old_chars as isize;
                        self.blocks[i].0 = hash;
                        patched_in_place = Some((i, dy, dc));
                    }
                }
            }
            if patched_in_place.is_none() {
                for &i in &dirty {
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
                    let hash = match (raw_i, &live_key) {
                        (Some(_), Some(lk)) => plinth_typeset::memo_key(|h| {
                            use std::hash::Hash;
                            (effective_hash, lk).hash(h);
                        }),
                        _ => effective_hash,
                    };
                    cx.repeat = 0;
                    cx.toggles.clear();
                    cx.table_widths = custom_widths;
                    // 滚动后只恢复绘制数据，保留离开视口前同一份空段几何。
                    let laid = cx.layout_block_with_list_gaps(
                        block,
                        key.width,
                        env,
                        raw_i,
                        key.block_options(),
                        (
                            self.blocks[i].1.blank_slots().to_vec(),
                            self.blocks[i].1.list_gaps().to_vec(),
                        ),
                    );
                    cx.table_widths = None;
                    // 若编辑产生额外空行高度（如段尾按回车），交给完整 `Laid::build` 精确处理块间距。
                    if laid.editing_blank_height() > 0.0 {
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
            let stored = if far && !is_live {
                Arc::new(new_block.shed())
            } else {
                Arc::new(new_block)
            };
            self.blocks[i] = (hash, stored);
            self.apply_block_delta(i, dy, dc, &mut blank_shifts);
        }

        // 就地更新原文范围、行号与空行偏移表。
        self.ranges.clone_from(&parsed.ranges);
        shift_ranges_for_live(&mut self.ranges, parsed.len, input.rope, live);
        self.ordered_ranges = Self::ordered_prefix(&self.ranges);
        self.lines.clone_from(&parsed.lines);
        self.blanks.commit_edit(
            &blank_shifts,
            Arc::clone(parsed.blank_rows.offsets()),
            Arc::clone(parsed.blank_rows.in_offsets()),
        );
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
                let extra = self.refresh_near(input, frame, parsed, live, near);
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

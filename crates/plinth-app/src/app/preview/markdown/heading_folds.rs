//! Collapsible Markdown headings (H1–H6) state, persistence, commands, and auto-unfold.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use plinth_config::MAX_FOLDED_HEADING_DOCS;
use plinth_core::Selection;
use plinth_editor::{DocumentId, FoldCommand, PreviewKind, PreviewMode};
use plinth_preview::markdown::{Block, Markdown, blocks};
use plinth_render::Rect;

use crate::app::{App, Focus};

/// Interactive hit-test entry for a collapsible heading row and trailing fold toggle/pill.
#[derive(Clone, Debug)]
pub(crate) struct HeadingFoldHit {
    pub(crate) block_index: usize,
    pub(crate) row_rect: Rect,
    pub(crate) toggle_rect: Rect,
    pub(crate) pill_rect: Option<Rect>,
    pub(crate) collapsed: bool,
}

impl App {
    /// Whether the user enabled collapsible Markdown headings (default ON).
    pub(crate) fn markdown_collapsible_headings_on(&self) -> bool {
        self.config.markdown_collapsible_headings != Some(false)
    }

    /// Per-block hidden mask for the currently active document (empty when disabled or nothing folded).
    pub(crate) fn active_hidden_blocks(&self, parsed: &Markdown) -> Vec<bool> {
        if !self.markdown_collapsible_headings_on() {
            return Vec::new();
        }
        let Some(doc_id) = self.editor.active().map(|d| d.id) else {
            return Vec::new();
        };
        let Some(folded) = self.preview.markdown.folded_headings.get(&doc_id) else {
            return Vec::new();
        };
        blocks::hidden_blocks_for_folds(parsed, folded)
    }

    /// Whether `block_index` is currently a collapsed heading with at least one hidden child block.
    pub(crate) fn is_heading_folded(
        &self,
        doc_id: DocumentId,
        parsed: &Markdown,
        block_index: usize,
    ) -> bool {
        if !self.markdown_collapsible_headings_on() {
            return false;
        }
        let Some(folded) = self.preview.markdown.folded_headings.get(&doc_id) else {
            return false;
        };
        if folded.is_empty() {
            return false;
        }
        let main_len = blocks::main_body_block_count(parsed);
        let Some(Block::Heading(level, _)) = parsed.blocks.get(block_index) else {
            return false;
        };
        let has_body = (block_index + 1..main_len).next().is_some_and(|next| {
            !matches!(parsed.blocks[next], Block::Heading(next_level, _) if next_level <= *level)
        });
        if !has_body {
            return false;
        }
        blocks::heading_fold_key(parsed, block_index).is_some_and(|k| folded.contains(&k))
    }

    /// Restore persisted folded heading keys for `path` onto `doc_id` if not already loaded.
    pub(crate) fn restore_doc_heading_folds(&mut self, doc_id: DocumentId, path: &Path) {
        if self.preview.markdown.folded_headings.contains_key(&doc_id) {
            return;
        }
        let Some(keys) = self.state.markdown_folded_headings.get(path) else {
            return;
        };
        if keys.is_empty() {
            return;
        }
        let set: HashSet<String> = keys.iter().cloned().collect();
        self.preview.markdown.folded_headings.insert(doc_id, set);
        self.preview.markdown.folded_headings_rev =
            self.preview.markdown.folded_headings_rev.wrapping_add(1);
    }

    /// Persist `doc_id`'s folded heading keys to `state.json` (keyed by document path).
    pub(crate) fn persist_doc_heading_folds(&mut self, doc_id: DocumentId) {
        let Some(path) = self
            .editor
            .documents
            .iter()
            .find(|d| d.id == doc_id)
            .and_then(|d| d.path.clone())
        else {
            return;
        };
        let mut keys: Vec<String> = self
            .preview
            .markdown
            .folded_headings
            .get(&doc_id)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        keys.sort();
        self.update_state(|state| {
            if keys.is_empty() {
                state.markdown_folded_headings.remove(&path);
            } else {
                if !state.markdown_folded_headings.contains_key(&path)
                    && state.markdown_folded_headings.len() >= MAX_FOLDED_HEADING_DOCS
                    && let Some(first_key) = state.markdown_folded_headings.keys().next().cloned()
                {
                    state.markdown_folded_headings.remove(&first_key);
                }
                state.markdown_folded_headings.insert(path, keys);
            }
        });
    }

    /// Hit-test collapsible heading chevrons or collapsed `⋯` pills.
    pub(crate) fn heading_fold_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.markdown_collapsible_headings_on()
            || !self.preview.markdown.area.contains(x, y)
            || self.layout.outline.contains(x, y)
            || self.layout.outline_rail.contains(x, y)
        {
            return None;
        }
        self.preview
            .markdown
            .heading_fold_hits
            .iter()
            .position(|hit| {
                hit.toggle_rect.contains(x, y) || hit.pill_rect.is_some_and(|r| r.contains(x, y))
            })
    }

    /// Hit-test collapsible heading rows (used to reveal the trailing fold button on hover).
    pub(crate) fn heading_row_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.markdown_collapsible_headings_on()
            || !self.preview.markdown.area.contains(x, y)
            || self.layout.outline.contains(x, y)
            || self.layout.outline_rail.contains(x, y)
        {
            return None;
        }
        self.preview
            .markdown
            .heading_fold_hits
            .iter()
            .position(|hit| hit.row_rect.contains(x, y) || hit.toggle_rect.contains(x, y))
    }

    /// Update hovered heading fold toggle and row indices on pointer movement.
    pub(crate) fn update_heading_fold_hover(&mut self, x: f32, y: f32) {
        let next_fold = self.heading_fold_at(x, y);
        let next_row = next_fold.or_else(|| self.heading_row_at(x, y));
        if next_fold != self.preview.markdown.hover_heading_fold
            || next_row != self.preview.markdown.hover_heading_row
        {
            self.preview.markdown.hover_heading_fold = next_fold;
            self.preview.markdown.hover_heading_row = next_row;
            self.request_redraw();
        }
    }

    /// Toggle heading fold state for hit index `hit_idx`.
    pub(in crate::app) fn toggle_heading_fold_hit(&mut self, hit_idx: usize) -> bool {
        let Some(block_index) = self
            .preview
            .markdown
            .heading_fold_hits
            .get(hit_idx)
            .map(|h| h.block_index)
        else {
            return false;
        };
        self.toggle_heading_fold_by_block(block_index)
    }

    /// Toggle fold state for heading block `block_index`.
    pub(crate) fn toggle_heading_fold_by_block(&mut self, block_index: usize) -> bool {
        if !self.markdown_collapsible_headings_on() {
            return false;
        }
        self.parse_markdown_inline();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let doc_id = doc.id;
        let Some(parsed) = self.preview.markdown.parsed_for(doc_id) else {
            return false;
        };
        let main_len = blocks::main_body_block_count(parsed);
        let Some(Block::Heading(level, _)) = parsed.blocks.get(block_index) else {
            return false;
        };
        let has_body = (block_index + 1..main_len).next().is_some_and(|next| {
            !matches!(parsed.blocks[next], Block::Heading(next_level, _) if next_level <= *level)
        });
        if !has_body {
            return false;
        }
        let Some(key) = blocks::heading_fold_key(parsed, block_index) else {
            return false;
        };
        let parsed = parsed.clone();
        let collapsed_now = {
            let entry = self
                .preview
                .markdown
                .folded_headings
                .entry(doc_id)
                .or_default();
            if entry.remove(&key) {
                false
            } else {
                entry.insert(key);
                true
            }
        };
        if self
            .preview
            .markdown
            .folded_headings
            .get(&doc_id)
            .is_some_and(HashSet::is_empty)
        {
            self.preview.markdown.folded_headings.remove(&doc_id);
        }
        self.after_heading_fold_changed(doc_id, &parsed, collapsed_now);
        true
    }

    fn after_heading_fold_changed(
        &mut self,
        doc_id: DocumentId,
        parsed: &Markdown,
        collapsed_any: bool,
    ) {
        self.preview.markdown.folded_headings_rev =
            self.preview.markdown.folded_headings_rev.wrapping_add(1);
        self.persist_doc_heading_folds(doc_id);

        if collapsed_any {
            let hidden = self
                .preview
                .markdown
                .folded_headings
                .get(&doc_id)
                .map(|set| blocks::hidden_blocks_for_folds(parsed, set))
                .unwrap_or_default();
            if !hidden.is_empty() {
                if let Some(doc) = self.editor.active_mut()
                    && doc.id == doc_id
                    && let Some(rope) = doc.text().rope()
                {
                    let caret_byte = rope.char_to_byte(doc.selection.head.min(rope.len_chars()));
                    if let Some((b_idx, _)) = parsed.ranges.iter().enumerate().find(|(i, r)| {
                        hidden.get(*i).copied().unwrap_or(false) && r.contains(&caret_byte)
                    }) {
                        // Walk backwards to the visible heading owning this hidden block.
                        let heading_end = (0..b_idx)
                            .rev()
                            .find(|&i| {
                                !hidden.get(i).copied().unwrap_or(false)
                                    && matches!(parsed.blocks.get(i), Some(Block::Heading(..)))
                            })
                            .and_then(|i| parsed.ranges.get(i))
                            .map(|r| r.end)
                            .unwrap_or(0);
                        let pos = rope.byte_to_char(heading_end.min(rope.len_bytes()));
                        doc.collapse_selections();
                        doc.selection = Selection::point(pos);
                    }
                }
                if self
                    .preview
                    .markdown
                    .blocks
                    .selection
                    .as_ref()
                    .is_some_and(|sel| {
                        sel.doc == doc_id
                            && sel.ranges.iter().any(|sr| {
                                parsed.ranges.iter().enumerate().any(|(i, br)| {
                                    hidden.get(i).copied().unwrap_or(false)
                                        && sr.start < br.end
                                        && br.start < sr.end
                                })
                            })
                    })
                {
                    self.preview.markdown.blocks.clear_selection();
                }
            }
        }
        self.preview.markdown.slide |= self.motion_on(plinth_config::Motion::Fold);
        self.focus = Focus::Editor;
        self.request_redraw();
    }

    /// Unfold any collapsed ancestor headings currently hiding `byte`. Returns `true` if state changed.
    pub(crate) fn reveal_markdown_source(&mut self, byte: usize) -> bool {
        if !self.markdown_collapsible_headings_on() {
            return false;
        }
        let Some(doc_id) = self.editor.active().map(|d| d.id) else {
            return false;
        };
        let Some(parsed) = self.preview.markdown.parsed_for(doc_id).cloned() else {
            return false;
        };
        let Some(folded) = self.preview.markdown.folded_headings.get(&doc_id) else {
            return false;
        };
        if folded.is_empty() {
            return false;
        }
        let main_len = blocks::main_body_block_count(&parsed);
        let target_block = parsed
            .ranges
            .iter()
            .take(main_len)
            .position(|r| r.start <= byte && byte < r.end)
            .or_else(|| {
                parsed
                    .ranges
                    .iter()
                    .take(main_len)
                    .position(|r| byte <= r.end)
            });
        let Some(target_block) = target_block else {
            return false;
        };
        let hidden = blocks::hidden_blocks_for_folds(&parsed, folded);
        if !hidden.get(target_block).copied().unwrap_or(false) {
            return false;
        }
        // Unfold every ancestor heading strictly above `target_block` whose level decreases monotonically.
        let keys: HashMap<usize, (u8, String)> = blocks::heading_fold_keys(&parsed)
            .into_iter()
            .map(|(idx, lvl, key)| (idx, (lvl, key)))
            .collect();
        let mut to_remove = Vec::new();
        let mut min_level = match parsed.blocks.get(target_block) {
            Some(Block::Heading(lvl, _)) => *lvl,
            _ => 7,
        };
        for i in (0..target_block).rev() {
            if let Some((lvl, key)) = keys.get(&i)
                && *lvl < min_level
            {
                min_level = *lvl;
                if folded.contains(key) {
                    to_remove.push(key.clone());
                }
            }
        }
        if to_remove.is_empty() {
            return false;
        }
        if let Some(set) = self.preview.markdown.folded_headings.get_mut(&doc_id) {
            for key in to_remove {
                set.remove(&key);
            }
            if set.is_empty() {
                self.preview.markdown.folded_headings.remove(&doc_id);
            }
        }
        self.preview.markdown.folded_headings_rev =
            self.preview.markdown.folded_headings_rev.wrapping_add(1);
        self.persist_doc_heading_folds(doc_id);
        self.preview.markdown.slide |= self.motion_on(plinth_config::Motion::Fold);
        self.request_redraw();
        true
    }

    /// Handle editor fold commands for collapsible Markdown headings when in Preview / Live Preview.
    pub(in crate::app) fn fold_markdown_headings(&mut self, command: FoldCommand) -> bool {
        if !self.markdown_collapsible_headings_on() {
            return false;
        }
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if doc.preview_kind() != Some(PreviewKind::Markdown)
            || doc.preview_mode() != PreviewMode::Preview
        {
            return false;
        }
        let doc_id = doc.id;
        self.parse_markdown_inline();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let caret_byte = rope.char_to_byte(doc.selection.head.min(rope.len_chars()));
        let Some(parsed) = self.preview.markdown.parsed_for(doc_id).cloned() else {
            return false;
        };
        let main_len = blocks::main_body_block_count(&parsed);
        let keys = blocks::heading_fold_keys(&parsed);
        if keys.is_empty() {
            return false;
        }
        let has_body = |idx: usize, level: u8| -> bool {
            (idx + 1..main_len).next().is_some_and(|next| {
                !matches!(parsed.blocks[next], Block::Heading(next_level, _) if next_level <= level)
            })
        };
        let section_end = |idx: usize, level: u8| -> usize {
            let mut end = idx + 1;
            while end < main_len {
                if let Block::Heading(next_level, _) = parsed.blocks[end]
                    && next_level <= level
                {
                    break;
                }
                end += 1;
            }
            end
        };
        let enclosing = || -> Option<(usize, u8, String)> {
            let current_block = parsed
                .ranges
                .iter()
                .take(main_len)
                .position(|r| r.start <= caret_byte && caret_byte <= r.end)
                .or_else(|| {
                    parsed
                        .ranges
                        .iter()
                        .take(main_len)
                        .rposition(|r| r.start <= caret_byte)
                })?;
            keys.iter()
                .rev()
                .find(|(idx, level, _)| {
                    *idx <= current_block && current_block < section_end(*idx, *level)
                })
                .cloned()
        };

        let mut next = self
            .preview
            .markdown
            .folded_headings
            .get(&doc_id)
            .cloned()
            .unwrap_or_default();
        let before = next.clone();
        let mut collapsed_any = false;

        match command {
            FoldCommand::FoldAll => {
                for (idx, level, key) in &keys {
                    if has_body(*idx, *level) {
                        next.insert(key.clone());
                    }
                }
                collapsed_any = true;
            }
            FoldCommand::UnfoldAll => {
                next.clear();
            }
            FoldCommand::FoldLevel(target_level) => {
                next.clear();
                for (idx, level, key) in &keys {
                    if usize::from(*level) >= target_level && has_body(*idx, *level) {
                        next.insert(key.clone());
                        collapsed_any = true;
                    }
                }
            }
            FoldCommand::Fold => {
                if let Some((idx, level, key)) = enclosing()
                    && has_body(idx, level)
                {
                    next.insert(key);
                    collapsed_any = true;
                }
            }
            FoldCommand::Unfold => {
                if let Some((_, _, key)) = enclosing() {
                    next.remove(&key);
                }
            }
            FoldCommand::Toggle => {
                if let Some((idx, level, key)) = enclosing()
                    && !next.remove(&key)
                    && has_body(idx, level)
                {
                    next.insert(key);
                    collapsed_any = true;
                }
            }
            FoldCommand::FoldRecursively => {
                if let Some((start_idx, start_level, _)) = enclosing() {
                    let end_idx = section_end(start_idx, start_level);
                    for (idx, level, key) in &keys {
                        if *idx >= start_idx && *idx < end_idx && has_body(*idx, *level) {
                            next.insert(key.clone());
                            collapsed_any = true;
                        }
                    }
                }
            }
            FoldCommand::UnfoldRecursively => {
                if let Some((start_idx, start_level, _)) = enclosing() {
                    let end_idx = section_end(start_idx, start_level);
                    for (idx, _, key) in &keys {
                        if *idx >= start_idx && *idx < end_idx {
                            next.remove(key);
                        }
                    }
                }
            }
        }

        if next != before {
            if next.is_empty() {
                self.preview.markdown.folded_headings.remove(&doc_id);
            } else {
                self.preview.markdown.folded_headings.insert(doc_id, next);
            }
            self.after_heading_fold_changed(doc_id, &parsed, collapsed_any);
        }
        true
    }

    /// Snapshot per-heading fold booleans before a block/section move so duplicate titles and
    /// nested collapsed subheadings migrate faithfully to their new positions.
    pub(crate) fn capture_heading_fold_order(
        &self,
        doc_id: DocumentId,
        parsed: &Markdown,
    ) -> Vec<(Range<usize>, bool)> {
        if !self.markdown_collapsible_headings_on() {
            return Vec::new();
        }
        let Some(folded) = self.preview.markdown.folded_headings.get(&doc_id) else {
            return Vec::new();
        };
        if folded.is_empty() {
            return Vec::new();
        }
        blocks::heading_fold_keys(parsed)
            .into_iter()
            .filter_map(|(idx, _, key)| {
                let r = parsed.ranges.get(idx)?.clone();
                Some((r, folded.contains(&key)))
            })
            .collect()
    }

    /// Restore heading fold states after a single contiguous move of `moved_src` to `moved_dst_start`.
    pub(crate) fn restore_heading_fold_order_after_move(
        &mut self,
        doc_id: DocumentId,
        before: &[(Range<usize>, bool)],
        moved_src: Range<usize>,
        moved_dst_start: usize,
        before_source_len: usize,
    ) {
        if before.is_empty() {
            return;
        }
        self.parse_markdown_inline();
        let Some(parsed) = self.preview.markdown.parsed_for(doc_id).cloned() else {
            return;
        };
        let keys = blocks::heading_fold_keys(&parsed);
        let moved_len = moved_src.len();
        let map_heading_start = |old_start: usize| -> usize {
            if old_start >= moved_src.start && old_start < moved_src.end {
                moved_dst_start + (old_start - moved_src.start)
            } else if old_start < moved_src.start && old_start >= moved_dst_start {
                old_start + moved_len
            } else if old_start >= moved_src.end && old_start < moved_dst_start + moved_len {
                old_start.saturating_sub(moved_len)
            } else {
                old_start
            }
        };
        let _ = before_source_len;

        let mut expected: Vec<(usize, bool)> = before
            .iter()
            .map(|(r, is_folded)| (map_heading_start(r.start), *is_folded))
            .collect();
        expected.sort_by_key(|(pos, _)| *pos);

        let mut next = HashSet::new();
        if expected.len() == keys.len() {
            for ((_, _, key), (_, is_folded)) in keys.iter().zip(expected.iter()) {
                if *is_folded {
                    next.insert(key.clone());
                }
            }
        } else {
            // Fallback: match each heading by closest mapped byte start.
            for (idx, _, key) in &keys {
                let Some(nr) = parsed.ranges.get(*idx) else {
                    continue;
                };
                if let Some((_, is_folded)) = expected
                    .iter()
                    .min_by_key(|(pos, _)| pos.abs_diff(nr.start))
                    && *is_folded
                {
                    next.insert(key.clone());
                }
            }
        }

        if next.is_empty() {
            self.preview.markdown.folded_headings.remove(&doc_id);
        } else {
            self.preview.markdown.folded_headings.insert(doc_id, next);
        }
        self.preview.markdown.folded_headings_rev =
            self.preview.markdown.folded_headings_rev.wrapping_add(1);
        self.persist_doc_heading_folds(doc_id);
    }
}

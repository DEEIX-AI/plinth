//! Collapsible Markdown headings (H1–H6) state, persistence, commands, and auto-unfold.

use std::ops::Range;
use std::path::Path;

use plinth_config::MAX_FOLDED_HEADING_DOCS;
use plinth_core::Selection;
use plinth_editor::{DocumentId, FoldCommand, PreviewKind, PreviewMode};
use plinth_preview::markdown::{Block, Markdown};
use plinth_render::Rect;
use plinth_richtext::{ByteOffset, HeadingFoldCommand};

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
        self.preview
            .markdown
            .session
            .folds
            .hidden_blocks(doc_id, parsed)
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
        self.preview
            .markdown
            .session
            .folds
            .is_folded(doc_id, parsed, block_index)
    }

    /// Restore persisted folded heading keys for `path` onto `doc_id` if not already loaded.
    pub(crate) fn restore_doc_heading_folds(&mut self, doc_id: DocumentId, path: &Path) {
        let Some(keys) = self.state.markdown_folded_headings.get(path) else {
            return;
        };
        self.preview
            .markdown
            .session
            .folds
            .restore(doc_id, keys.iter().cloned());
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
        let keys = self.preview.markdown.session.folds.sorted_keys(doc_id);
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
        let collapsed_now = {
            let session = &mut self.preview.markdown.session;
            let Some(parsed) = session
                .parsed
                .as_deref()
                .filter(|_| session.doc_id == Some(doc_id))
            else {
                return false;
            };
            let Some(collapsed_now) = session.folds.toggle_block(doc_id, parsed, block_index)
            else {
                return false;
            };
            collapsed_now
        };
        self.after_heading_fold_changed(doc_id, collapsed_now);
        true
    }

    fn after_heading_fold_changed(&mut self, doc_id: DocumentId, collapsed_any: bool) {
        self.persist_doc_heading_folds(doc_id);

        if collapsed_any {
            let (caret_target_byte, clear_block_selection) = {
                let session = &self.preview.markdown.session;
                let Some(parsed) = session
                    .parsed
                    .as_deref()
                    .filter(|_| session.doc_id == Some(doc_id))
                else {
                    self.preview.markdown.slide |= self.motion_on(plinth_config::Motion::Fold);
                    self.focus = Focus::Editor;
                    self.request_redraw();
                    return;
                };
                let hidden = session.folds.hidden_blocks(doc_id, parsed);
                if hidden.is_empty() {
                    (None, false)
                } else {
                    let caret_target = self
                        .editor
                        .active()
                        .filter(|doc| doc.id == doc_id)
                        .and_then(|doc| {
                            let rope = doc.text().rope()?;
                            let caret_byte =
                                rope.char_to_byte(doc.selection.head.min(rope.len_chars()));
                            let (b_idx, _) = parsed.ranges.iter().enumerate().find(|(i, r)| {
                                hidden.get(*i).copied().unwrap_or(false) && r.contains(&caret_byte)
                            })?;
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
                            Some(heading_end)
                        });
                    let clear_sel =
                        self.preview
                            .markdown
                            .blocks
                            .selection
                            .as_ref()
                            .is_some_and(|sel| {
                                sel.doc == doc_id
                                    && sel.ranges.iter().any(|sr| {
                                        parsed.ranges.iter().enumerate().any(|(i, br)| {
                                            hidden.get(i).copied().unwrap_or(false)
                                                && sr.start.0 < br.end
                                                && br.start < sr.end.0
                                        })
                                    })
                            });
                    (caret_target, clear_sel)
                }
            };
            if let Some(heading_end) = caret_target_byte
                && let Some(doc) = self.editor.active_mut()
                && doc.id == doc_id
                && let Some(rope) = doc.text().rope()
            {
                let pos = rope.byte_to_char(heading_end.min(rope.len_bytes()));
                doc.collapse_selections();
                doc.selection = Selection::point(pos);
            }
            if clear_block_selection {
                self.preview.markdown.blocks.clear_selection();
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
        if self
            .preview
            .markdown
            .session
            .folds
            .keys_for(doc_id)
            .is_none_or(std::collections::HashSet::is_empty)
        {
            return false;
        }
        let unfolded = {
            let session = &mut self.preview.markdown.session;
            let Some(parsed) = session
                .parsed
                .as_deref()
                .filter(|_| session.doc_id == Some(doc_id))
            else {
                return false;
            };
            session
                .folds
                .unfold_containing_byte(doc_id, parsed, ByteOffset(byte))
        };
        if !unfolded {
            return false;
        }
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
        let caret_byte = ByteOffset(rope.char_to_byte(doc.selection.head.min(rope.len_chars())));
        let cmd = match command {
            FoldCommand::FoldAll => HeadingFoldCommand::FoldAll,
            FoldCommand::UnfoldAll => HeadingFoldCommand::UnfoldAll,
            FoldCommand::FoldLevel(level) => HeadingFoldCommand::FoldLevel(level),
            FoldCommand::Fold => HeadingFoldCommand::Fold,
            FoldCommand::Unfold => HeadingFoldCommand::Unfold,
            FoldCommand::Toggle => HeadingFoldCommand::Toggle,
            FoldCommand::FoldRecursively => HeadingFoldCommand::FoldRecursively,
            FoldCommand::UnfoldRecursively => HeadingFoldCommand::UnfoldRecursively,
        };
        let collapsed_any = {
            let session = &mut self.preview.markdown.session;
            let Some(parsed) = session
                .parsed
                .as_deref()
                .filter(|_| session.doc_id == Some(doc_id))
            else {
                return false;
            };
            session.folds.apply_command(doc_id, parsed, caret_byte, cmd)
        };
        if let Some(collapsed_any) = collapsed_any {
            self.after_heading_fold_changed(doc_id, collapsed_any);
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
        self.preview
            .markdown
            .session
            .folds
            .capture_order(doc_id, parsed)
            .into_iter()
            .map(|(r, f)| (ByteOffset::raw_range(&r), f))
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
        let _ = before_source_len;
        self.parse_markdown_inline();
        let typed_before: Vec<_> = before
            .iter()
            .map(|(r, f)| (ByteOffset::range(r.clone()), *f))
            .collect();
        let restored = {
            let session = &mut self.preview.markdown.session;
            let Some(parsed) = session
                .parsed
                .as_deref()
                .filter(|_| session.doc_id == Some(doc_id))
            else {
                return;
            };
            session.folds.restore_order_after_move(
                doc_id,
                parsed,
                &typed_before,
                ByteOffset::range(moved_src),
                ByteOffset(moved_dst_start),
            );
            true
        };
        if restored {
            self.persist_doc_heading_folds(doc_id);
        }
    }
}

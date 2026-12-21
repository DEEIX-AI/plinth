//! Filename results are available immediately. A single pending request owns its
//! reply channel, so a late completion can never deliver another query's rows.
use super::grouped::Item;
use super::rank::Candidate;
use super::relevance::Scorer;
use super::*;
use crate::app::workspace::note_search::NoteIndex;
use plinth_editor::FileIndex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

struct Request {
    text: String,
    field: SearchField,
    kind: Option<SearchGroup>,
    folder: Option<String>,
    filter: PickerFilter,
    recent: Vec<usize>,
    notes: Arc<NoteIndex>,
    cancelled: AtomicBool,
}

struct Scheduled {
    due: Instant,
    files: FileIndex,
    send: mpsc::Sender<(FileIndex, Vec<Item>)>,
}

fn body_delay(text: &str) -> Duration {
    if text.len() <= 2 {
        Duration::from_millis(60)
    } else {
        Duration::ZERO
    }
}

pub(in crate::app::workspace::picker) struct PendingBody {
    scheduled: Option<Scheduled>,
    request: Arc<Request>,
    candidates: Vec<Candidate>,
    pub(in crate::app::workspace::picker) wanted: Option<QuickHit>,
    response: mpsc::Receiver<(FileIndex, Vec<Item>)>,
}

impl Drop for PendingBody {
    fn drop(&mut self) {
        self.request.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Request {
    fn current(&self, picker: &Picker, files: &FileIndex) -> bool {
        picker.input.text().trim() == self.text
            && picker.search_field == self.field
            && picker.search_type == self.kind
            && picker.scope_folder == self.folder
            && picker.filter == self.filter
            && !picker.notebook_cache.dirty
            && picker.index.same_search_snapshot(files)
            && picker
                .notebook_cache
                .index
                .as_ref()
                .is_some_and(|idx| Arc::ptr_eq(idx, &self.notes))
    }

    fn run(&self, files: &FileIndex) -> Option<Vec<Item>> {
        if self.cancelled.load(Ordering::Relaxed) {
            return None;
        }
        let lower = self.text.to_lowercase();
        let mut scorer = Scorer::new(&lower, &self.notes);
        let mut reader = self.notes.reader();
        let allow_name = self.field == SearchField::All;
        let recent_only = self.filter == PickerFilter::Recent;
        let mut hits = Vec::new();
        let limit = plinth_editor::PICKER_MAX_RESULTS;
        for (i, note) in self.notes.notes.iter().enumerate() {
            if self.cancelled.load(Ordering::Relaxed) {
                return None;
            }
            // Resolve before scanning only for restricted searches. FileIndex knows
            // the actual workspace labels, including disambiguated extra roots.
            let scoped = if self.folder.is_some() || recent_only {
                let Some(id) = files.position_of(&note.path) else {
                    continue;
                };
                let Some(file) = files.file(id) else { continue };
                if !Picker::file_in_picker_scope(file.path, self.folder.as_deref())
                    || (recent_only && !self.recent.contains(&id))
                {
                    continue;
                }
                Some(id)
            } else {
                None
            };
            if let Some(evidence) =
                scorer.observe(i, note, allow_name, &mut reader, hits.len() < limit)
                && let Some(id) = scoped.or_else(|| files.position_of(&note.path))
            {
                hits.push((id, note, evidence));
            }
        }
        let score = scorer.finish();
        let mut matcher = allow_name.then(|| QuickQuery::new(&self.text));
        let mut docs = Vec::with_capacity(hits.len());
        for (id, note, mut evidence) in hits {
            if self.cancelled.load(Ordering::Relaxed) {
                return None;
            }
            // A body hit may be outside the filename top 200. Recover its name
            // evidence before limiting results, including pinyin and typo matches.
            let name = matcher
                .as_mut()
                .and_then(|query| query.score_file(files.file(id)?, false));
            let recent = self
                .recent
                .iter()
                .position(|&file| file == id)
                .unwrap_or(usize::MAX);
            let window = evidence.window.take();
            docs.push(Item::article(
                id,
                name,
                recent,
                score(note, evidence),
                window,
            ));
        }
        // Keep at most one page of passages during ranking. For broad queries
        // fetch any later winners only after the result limit has been applied.
        if docs.len() > limit {
            Item::keep_best(&mut docs, limit);
            docs.retain_mut(|item| {
                !self.cancelled.load(Ordering::Relaxed)
                    && item.fill_window(files, &self.notes, &mut reader)
            });
        }
        Some(docs)
    }
}

impl App {
    pub(super) fn refresh_grouped(&mut self, text: &str) {
        let mut search = Search::new(text);
        let candidates = search.candidates(self);
        let rows = self.grouped_search(text, &mut search, &candidates, Vec::new());
        self.install_quick_rows(rows, text);
        let picker = &self.overlays.picker;
        if picker.search_field == SearchField::Name
            || picker.effective_type() == Some(SearchGroup::Attachments)
            || picker.index.is_empty()
        {
            return;
        }
        let Some(notes) = picker
            .notebook_cache
            .index
            .as_ref()
            .filter(|idx| !idx.notes.is_empty())
        else {
            return;
        };
        let files = picker.index.search_snapshot();
        let request = Arc::new(Request {
            text: text.to_owned(),
            field: picker.search_field,
            kind: picker.search_type,
            folder: picker.scope_folder.clone(),
            filter: picker.filter,
            recent: Search::recent_indices(self),
            notes: Arc::clone(notes),
            cancelled: AtomicBool::new(false),
        });
        let (send, response) = mpsc::channel();
        let now = Instant::now();
        let delay = if self.link.proxy.is_some() {
            body_delay(text)
        } else {
            Duration::ZERO
        };
        self.overlays.picker.body_search = Some(PendingBody {
            scheduled: Some(Scheduled {
                due: now + delay,
                files,
                send,
            }),
            request,
            candidates,
            wanted: None,
            response,
        });
        if delay.is_zero() {
            self.quick_body_tick(now);
        }
    }

    // Replacing the pending request also drops its timer. Never sleep on a
    // worker thread while the user may still be typing a more selective term.
    pub(in crate::app) fn quick_body_tick(&mut self, now: Instant) -> Option<Instant> {
        let pending = self.overlays.picker.body_search.as_mut()?;
        let due = pending.scheduled.as_ref()?.due;
        if now < due {
            return Some(due);
        }
        let Scheduled { files, send, .. } = pending.scheduled.take()?;
        let request = Arc::clone(&pending.request);
        self.spawn_then(UserEvent::QuickBodySearched, move || {
            if let Some(rows) = request.run(&files) {
                let _ = send.send((files, rows));
            }
        });
        None
    }

    pub(in crate::app) fn poll_quick_body(&mut self) {
        let Some(pending) = self.overlays.picker.body_search.take() else {
            return;
        };
        let (files, docs) = match pending.response.try_recv() {
            Ok(answer) => answer,
            Err(mpsc::TryRecvError::Empty) => {
                // A cancelled worker woke the event loop before this one finished.
                self.overlays.picker.body_search = Some(pending);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.request_redraw();
                return;
            }
        };
        let picker = &self.overlays.picker;
        if !self.product_search_shows_filters() || !pending.request.current(picker, &files) {
            return;
        }
        // Only explicit navigation pins a row. Leaving preview open across
        // queries must not pin the first filename ahead of a better body hit.
        let wanted = pending.wanted;
        let text = &pending.request.text;
        let rows = self.grouped_search(text, &mut Search::new(text), &pending.candidates, docs);
        self.install_quick_rows(rows, text);
        let picker = &mut self.overlays.picker;
        picker.selected = wanted
            .and_then(|hit| picker.quick_hits().position(|h| h == hit))
            .unwrap_or(0);
        picker.armed_confirm = None;
        if picker.selected == 0 {
            picker.scroll = 0.0;
        }
        self.picker_reveal();
        if self.picker_backdrop_eligible() {
            self.request_overlay_redraw();
        } else {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_wake_and_changed_scope_cannot_replace_newer_results() {
        let mut app = crate::app::snapshot::blank_app(false);
        let picker = &mut app.overlays.picker;
        picker.input.set_text("icon");
        let notes = Arc::new(NoteIndex::default());
        picker.notebook_cache.index = Some(Arc::clone(&notes));
        let files = picker.index.search_snapshot();
        let request = Arc::new(Request {
            text: "icon".into(),
            field: picker.search_field,
            kind: picker.search_type,
            folder: None,
            filter: picker.filter,
            recent: Vec::new(),
            notes,
            cancelled: AtomicBool::new(false),
        });
        assert!(request.current(picker, &files));
        let (send, response) = mpsc::channel();
        let now = Instant::now();
        let due = now + body_delay("ic");
        assert!(due > now);
        assert!(body_delay("icon").is_zero());
        assert!(body_delay("图").is_zero());
        picker.body_search = Some(PendingBody {
            scheduled: Some(Scheduled {
                due,
                send,
                files: picker.index.search_snapshot(),
            }),
            request: Arc::clone(&request),
            candidates: Vec::new(),
            wanted: None,
            response,
        });
        assert_eq!(app.quick_body_tick(now), Some(due));
        // A previous query sent a wake event, but this one's channel is empty.
        app.poll_quick_body();
        let picker = &mut app.overlays.picker;
        assert!(picker.body_search_pending());
        assert!(!request.cancelled.load(Ordering::Relaxed));
        picker.scope_folder = Some("archive".into());
        assert!(!request.current(picker, &files));
        picker.scope_folder = None;
        picker.input.set_text("icons");
        assert!(!request.current(picker, &files));
        picker.input.set_text("icon");
        picker.index.set_excludes(&["*.md".to_owned()]);
        assert!(!request.current(picker, &files));
        picker.index.set_excludes(&[]);
        assert!(request.current(picker, &files));
        picker.notebook_cache.index = Some(Arc::new(NoteIndex::default()));
        assert!(!request.current(picker, &files));
        picker.input.set_text("");
        app.picker_refresh();
        assert!(request.run(&files).is_none());
        assert_eq!(app.quick_body_tick(due), None);
    }
}

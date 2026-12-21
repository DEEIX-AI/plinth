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
    names: Vec<names::Evidence>,
    cancelled: AtomicBool,
}

struct Batch {
    files: FileIndex,
    rows: Vec<Item>,
    complete: bool,
}

struct Scheduled {
    due: Instant,
    files: FileIndex,
    send: mpsc::Sender<Batch>,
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
    response: mpsc::Receiver<Batch>,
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
            && picker.notebook_cache.response.is_none()
            && picker.index.same_search_snapshot(files)
            && picker
                .notebook_cache
                .index
                .as_ref()
                .is_some_and(|idx| Arc::ptr_eq(idx, &self.notes))
    }

    fn run(&self, files: &FileIndex, mut publish: impl FnMut(Vec<Item>)) -> Option<Vec<Item>> {
        if self.cancelled.load(Ordering::Relaxed) {
            return None;
        }
        let lower = self.text.to_lowercase();
        let mut scorer = Scorer::new(&lower, &self.notes);
        let mut reader = self.notes.reader().cancellable(&self.cancelled);
        let allow_name = self.field == SearchField::All;
        let recent_only = self.filter == PickerFilter::Recent;
        let mut hits = Vec::new();
        let mut matcher = allow_name.then(|| QuickQuery::new(&self.text));
        let mut first_batch = true;
        let started = Instant::now();
        let mut rank = |id, i: usize, window, content| {
            let file = matcher
                .as_mut()
                .and_then(|q| q.score_file(files.file(id)?, false));
            let name = self.names.get(i).copied().unwrap_or_default().best(file);
            let recent = self
                .recent
                .iter()
                .position(|&file| file == id)
                .unwrap_or(usize::MAX);
            Item::article(id, name, recent, content, window)
        };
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
            let covered = self.names.get(i).map_or(0, |e| e.covered);
            if let Some(evidence) =
                scorer.observe(i, note, covered, &mut reader, hits.len() < limit)
                && let Some(id) = scoped.or_else(|| files.position_of(&note.path))
            {
                hits.push((id, i, evidence));
            }
            // One early page bounds extra ranking and event traffic. Keep the
            // complete candidate set for corpus statistics and late winners.
            if first_batch
                && !hits.is_empty()
                && i + 1 < self.notes.notes.len()
                && (hits.len() >= 24 || started.elapsed() >= Duration::from_millis(16))
            {
                first_batch = false;
                let score = scorer.finish();
                publish(
                    hits.iter()
                        .map(|(id, i, hit)| {
                            rank(
                                *id,
                                *i,
                                hit.window.clone(),
                                score(&self.notes.notes[*i], hit),
                            )
                        })
                        .collect(),
                );
            }
        }
        let score = scorer.finish();
        let mut docs = Vec::with_capacity(hits.len());
        for (id, i, evidence) in hits {
            if self.cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let content = score(&self.notes.notes[i], &evidence);
            docs.push(rank(id, i, evidence.window, content));
        }
        // Keep at most one page of passages during ranking. For broad queries
        // fetch any later winners only after the result limit has been applied.
        if docs.len() > limit {
            Item::keep_best(&mut docs, limit, None);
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
        if self.quick_uses_notes() {
            self.ensure_notebook_search_cache();
        }
        let mut search = Search::new(text);
        let candidates = search.candidates(self);
        let rows = self.grouped_search(text, &mut search, &candidates, Vec::new());
        self.install_quick_rows(rows, text);
        let picker = &self.overlays.picker;
        if !self.quick_uses_notes()
            || picker.index.is_empty()
            || picker.notebook_cache.dirty
            || picker.notebook_cache.response.is_some()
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
            names: search.evidence,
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
        let proxy = self.link.proxy.clone();
        self.spawn_then(UserEvent::QuickBodySearched, move || {
            let publish = |rows| {
                if let Some(proxy) = &proxy
                    && !request.cancelled.load(Ordering::Relaxed)
                    && send
                        .send(Batch {
                            files: files.search_snapshot(),
                            rows,
                            complete: false,
                        })
                        .is_ok()
                {
                    let _ = proxy.send_event(UserEvent::QuickBodySearched);
                }
            };
            if let Some(rows) = request.run(&files, publish) {
                let _ = send.send(Batch {
                    files,
                    rows,
                    complete: true,
                });
            }
        });
        None
    }

    pub(in crate::app) fn poll_quick_body(&mut self) {
        let Some(pending) = self.overlays.picker.body_search.take() else {
            return;
        };
        let Batch {
            files,
            rows: docs,
            complete,
        } = match pending.response.try_recv() {
            Ok(answer) => pending.response.try_iter().last().unwrap_or(answer),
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
        let wanted = picker.quick_pin;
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
        if !complete {
            picker.body_search = Some(pending);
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
            names: Vec::new(),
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
        assert!(
            request
                .run(&files, |_| panic!("cancelled search sent a batch"))
                .is_none()
        );
        assert_eq!(app.quick_body_tick(due), None);
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated note fixtures")]
    fn names_are_available_before_any_body_work_and_preserve_their_own_marks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Tahoe icons.md");
        std::fs::write(
            &path,
            "---\naliases: [果园设计]\n---\n# Tahoe 的图标令人难评\n菜单",
        )
        .unwrap();
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(dir.path());
        app.panels.sidebar.legacy_chrome = false;
        app.open_picker();
        app.ensure_notebook_search_cache();
        for (text, label, expected) in [
            ("tb", "Tahoe 的图标令人难评", vec![7, 8]),
            ("果园设计", "果园设计", vec![0, 1, 2, 3]),
            ("图标", "Tahoe 的图标令人难评", vec![7, 8]),
        ] {
            let mut search = Search::new(text);
            let names = search.candidates(&mut app);
            let rows = app.grouped_search(text, &mut search, &names, vec![]);
            assert_eq!(
                rows.iter().filter_map(|r| r.hit.file()).count(),
                1,
                "{text}"
            );
            let preview = rows[0].preview.as_ref().unwrap();
            let heading = preview.heading.as_ref().unwrap();
            assert_eq!(heading.text, label);
            assert_eq!(heading.marks, expected);
            assert_eq!(preview.snippet.text, "Tahoe icons");
            assert!(!preview.jump);
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated note fixtures")]
    fn first_body_batch_does_not_truncate_the_scan_and_can_cancel_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..40 {
            std::fs::write(
                dir.path().join(format!("{i:02}.md")),
                format!("{} needle", "x".repeat(1400)),
            )
            .unwrap();
        }
        let notes = crate::app::workspace::note_search::index_notes(dir.path(), &[]);
        let files = FileIndex::collect_now(dir.path());
        let request = Request {
            text: "needle".into(),
            field: SearchField::Body,
            kind: None,
            folder: None,
            filter: PickerFilter::All,
            recent: Vec::new(),
            notes: Arc::new(notes),
            names: Vec::new(),
            cancelled: AtomicBool::new(false),
        };
        let mut sizes = Vec::new();
        let all = request.run(&files, |rows| sizes.push(rows.len())).unwrap();
        assert_eq!(all.len(), 40);
        assert_eq!(sizes.len(), 1);
        assert!((1..40).contains(&sizes[0]));
        let stopped = request.run(&files, |_| request.cancelled.store(true, Ordering::Relaxed));
        assert!(stopped.is_none());
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated note fixtures")]
    fn manual_first_row_stays_selected_across_a_late_mixed_section_cutoff() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c", "d"] {
            std::fs::write(dir.path().join(format!("{name}.md")), "# Needle\nBody").unwrap();
        }
        std::fs::write(dir.path().join("needle.svg"), "").unwrap();
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(dir.path());
        app.panels.sidebar.legacy_chrome = false;
        app.open_picker();
        app.ensure_notebook_search_cache();
        let picker = &mut app.overlays.picker;
        picker.input.set_text("needle");
        let files = picker.index.search_snapshot();
        let request = Arc::new(Request {
            text: "needle".into(),
            field: SearchField::All,
            kind: None,
            folder: None,
            filter: PickerFilter::All,
            recent: Vec::new(),
            notes: picker.notebook_cache.index.clone().unwrap(),
            names: Vec::new(),
            cancelled: AtomicBool::new(false),
        });
        let (send, response) = mpsc::channel();
        let asset = files
            .position_of(&request.notes.notes[0].path.with_file_name("needle.svg"))
            .unwrap();
        picker.body_search = Some(PendingBody {
            response,
            request,
            scheduled: None,
            candidates: vec![Candidate {
                hit: QuickHit::File(asset),
                rank: plinth_editor::MatchRank {
                    kind: plinth_editor::MatchKind::Exact,
                    cost: 0,
                },
                recency: 0,
                source: rank::Source::File,
            }],
        });
        let docs = (0..files.len()).filter(|i| *i != asset).collect::<Vec<_>>();
        let article = |id| {
            Item::article(
                id,
                (None, None),
                0,
                articles::ContentMatch {
                    score: 500 + id as u16,
                    at: 0,
                    heading: true,
                },
                None,
            )
        };
        send.send(Batch {
            files: files.search_snapshot(),
            rows: vec![article(docs[0])],
            complete: false,
        })
        .unwrap();
        app.poll_quick_body();
        assert!(app.overlays.picker.body_search_pending());
        app.overlays.picker.select_quick_row(0);
        send.send(Batch {
            files,
            rows: docs.iter().copied().map(article).collect(),
            complete: true,
        })
        .unwrap();
        app.poll_quick_body();
        let picker = &app.overlays.picker;
        assert!(!picker.body_search_pending());
        assert_eq!(picker.quick_file(picker.selected), Some(docs[0]));
        assert_ne!(picker.quick_file(0), Some(docs[0]));
    }
}

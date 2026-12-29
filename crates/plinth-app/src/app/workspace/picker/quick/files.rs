//! File names, recent files and the empty query share a file table. Only the
//! modification filter needs filesystem calls, so only that path leaves the UI.
use super::rank::{Candidate, Source};
use super::*;
use plinth_editor::{FileIndex, PICKER_MAX_RESULTS};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, OnceLock, mpsc};

// A slot holds a timestamp, zero for unavailable metadata, or a negative
// token while a worker is reading. A watcher can clear it without waiting for I/O.
const EMPTY: i64 = -1;

struct Times {
    slots: Vec<AtomicI64>,
    next_read: AtomicI64,
}

impl Times {
    fn new(len: usize) -> Self {
        Self {
            slots: (0..len).map(|_| AtomicI64::new(EMPTY)).collect(),
            next_read: AtomicI64::new(EMPTY - 1),
        }
    }

    fn get_or_read(&self, id: usize, read: impl FnOnce() -> i64) -> i64 {
        let slot = &self.slots[id];
        let mut state = slot.load(Ordering::Relaxed);
        if state == EMPTY {
            let token = self.next_read.fetch_sub(1, Ordering::Relaxed);
            state = match slot.compare_exchange(EMPTY, token, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => token,
                Err(current) => current,
            };
        }
        if state >= 0 {
            return state;
        }
        let time = read().max(0);
        // An edit may have invalidated this read and started another one.
        // Only the worker still holding the matching token can publish.
        match slot.compare_exchange(state, time, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => time,
            Err(current) => current.max(0),
        }
    }

    fn invalidate(&self, id: usize) -> bool {
        self.slots[id].swap(EMPTY, Ordering::Relaxed) != EMPTY
    }
}

#[derive(Clone)]
pub(in crate::app::workspace::picker) struct Modified {
    pub(super) filter: ModifiedFilter,
    cutoff: i64,
    // Allocate on the first worker lookup, never on picker open or plain input.
    times: Arc<OnceLock<Times>>,
}

impl Modified {
    fn new(filter: ModifiedFilter, previous: Option<Self>) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        Self {
            filter,
            cutoff: now.saturating_sub(filter.seconds()).max(1) as i64,
            times: previous.map(|m| m.times).unwrap_or_default(),
        }
    }

    pub(super) fn cached(&self, id: usize) -> Option<bool> {
        let time = self.times.get()?.slots.get(id)?.load(Ordering::Relaxed);
        (time >= 0).then_some(time >= self.cutoff)
    }

    pub(super) fn matches(&self, files: &FileIndex, id: usize) -> bool {
        let times = self.times.get_or_init(|| Times::new(files.len()));
        times.get_or_read(id, || {
            files
                .absolute(id)
                .and_then(|path| plinth_backend::fs::metadata(&path).ok())
                .and_then(|meta| meta.modified)
                .map_or(0, |stamp| stamp.secs)
        }) >= self.cutoff
    }
}

pub(super) struct FileQuery {
    recent: Vec<usize>,
    recent_only: bool,
    grouped: bool,
    field: SearchField,
    kind: Option<SearchGroup>,
    folder: Option<String>,
    modified: Option<Modified>,
}

enum Results {
    Recent(Vec<QuickRow>),
    Defaults(Vec<QuickRow>, usize),
    Ranked(QuickQuery, Vec<Candidate>),
}

impl FileQuery {
    pub(super) fn new(app: &App, text: &str) -> Self {
        let p = &app.overlays.picker;
        let recent_only =
            p.filter == PickerFilter::Recent && (text.is_empty() || !p.literal_body());
        let remember = app.config.remember_recent_files != Some(false);
        let recent = if recent_only {
            if remember {
                app.recent_file_paths()
                    .filter_map(|path| p.index.position_of(path))
                    .collect()
            } else {
                app.history
                    .files
                    .iter()
                    .filter_map(|path| p.index.position_of(path))
                    .collect()
            }
        } else if text.is_empty() && remember {
            let active = app.editor.active().and_then(|doc| doc.path.as_deref());
            app.recent_file_items_filtered()
                .into_iter()
                .filter(|path| Some(*path) != active)
                .filter_map(|path| p.index.position_of(path))
                .collect()
        } else if p.search_field == SearchField::Body || app.editor.root().is_none() {
            Vec::new()
        } else {
            Search::recent_indices(app)
        };
        Self {
            recent,
            recent_only,
            grouped: app.product_search_shows_filters(),
            field: p.search_field,
            kind: p.effective_type(),
            folder: p.scope_folder().map(str::to_owned),
            modified: p.modified.clone(),
        }
    }

    fn current(&self, p: &Picker, text: &str) -> bool {
        p.open
            && p.search_query(p.input.text()).0.trim() == text
            && p.search_field == self.field
            && p.effective_type() == self.kind
            && p.scope_folder() == self.folder.as_deref()
            && p.modified_filter == self.modified.as_ref().map(|m| m.filter)
            && (p.filter == PickerFilter::Recent) == self.recent_only
    }

    fn run(&self, files: &mut FileIndex, text: &str, cancelled: &AtomicBool) -> Results {
        let accepts = |i| {
            files.file(i).is_some_and(|file| {
                Picker::file_in_picker_scope(file.path, self.folder.as_deref())
                    && self
                        .kind
                        .is_none_or(|kind| kind == SearchGroup::file(file.name))
                    && self.modified.as_ref().is_none_or(|m| m.matches(files, i))
            })
        };
        if self.recent_only {
            let mut query = QuickQuery::new(text);
            let rows = self
                .recent
                .iter()
                .take_while(|_| !cancelled.load(Ordering::Relaxed))
                .filter_map(|&i| {
                    if !text.is_empty() {
                        query.score_file(files.file(i)?, self.field == SearchField::Name)?;
                    }
                    accepts(i)
                        .then(|| QuickRow::label(QuickHit::File(i), query.positions().to_vec()))
                })
                .collect();
            return Results::Recent(rows);
        }
        if text.is_empty() {
            let mut seen = HashSet::new();
            let mut rows: Vec<_> = self
                .recent
                .iter()
                .take_while(|_| !cancelled.load(Ordering::Relaxed))
                .filter(|&&i| seen.insert(i) && accepts(i))
                .map(|&i| QuickRow::plain(QuickHit::File(i)))
                .collect();
            let recent = rows.len();
            rows.extend(
                (0..files.len())
                    .take_while(|_| !cancelled.load(Ordering::Relaxed))
                    .filter(|&i| !seen.contains(&i) && files.is_allowed(i) && accepts(i))
                    .take(PICKER_MAX_RESULTS.saturating_sub(recent))
                    .map(|i| QuickRow::plain(QuickHit::File(i))),
            );
            return Results::Defaults(rows, recent);
        }
        let search = QuickQuery::new(text);
        let hits = self.ranked(files, &search, cancelled);
        Results::Ranked(search, hits)
    }

    pub(super) fn ranked(
        &self,
        files: &mut FileIndex,
        query: &QuickQuery,
        cancelled: &AtomicBool,
    ) -> Vec<Candidate> {
        if self.field == SearchField::Body || files.root().is_none() {
            return Vec::new();
        }
        #[cfg(test)]
        search::FILE_PASSES.set(search::FILE_PASSES.get() + 1);
        let title = self.field == SearchField::Name;
        let folder = self.folder.as_deref();
        let (mut hits, attachments) = files.ranked_partitions_matching(
            query,
            title,
            folder,
            &self.recent,
            |id, file| {
                // Exclude known misses before spending time sorting them again.
                if let Some(modified) = &self.modified
                    && (cancelled.load(Ordering::Relaxed) || modified.cached(id) == Some(false))
                {
                    return None;
                }
                let attachment =
                    self.grouped && SearchGroup::file(file.name) == SearchGroup::Attachments;
                match self.kind {
                    Some(SearchGroup::Attachments) if !attachment => None,
                    Some(SearchGroup::Documents) if attachment => None,
                    _ => Some(attachment),
                }
            },
            self.modified.as_ref().map(|m| {
                move |files: &FileIndex, id| {
                    !cancelled.load(Ordering::Relaxed) && m.matches(files, id)
                }
            }),
        );
        hits.extend(attachments);
        hits.into_iter()
            .map(|(rank, i)| Candidate {
                hit: QuickHit::File(i),
                rank,
                source: Source::File,
                recency: self
                    .recent
                    .iter()
                    .position(|&id| id == i)
                    .unwrap_or(usize::MAX),
            })
            .collect()
    }
}

pub(in crate::app::workspace::picker) struct PendingFiles {
    cancelled: Arc<AtomicBool>,
    reply: mpsc::Receiver<(FileIndex, String, FileQuery, Results)>,
}

impl Drop for PendingFiles {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl App {
    // A content-only change can leave the file table and every file ID intact.
    pub(in crate::app::workspace) fn picker_times_changed(&mut self, paths: &[PathBuf]) {
        let p = &self.overlays.picker;
        let Some(times) = p.modified.as_ref().and_then(|m| m.times.get()) else {
            return;
        };
        let mut changed = false;
        for path in paths {
            if let Some(id) = p.index.position_of(path) {
                changed |= times.invalidate(id);
            }
        }
        if changed && self.product_search_shows_filters() && p.modified_filter.is_some() {
            self.refresh_indexed_hits(p.pinned_hit());
            self.request_overlay_redraw();
        }
    }

    pub(in crate::app::workspace::picker) fn refresh_quick_open(&mut self, text: &str) {
        let text = text.trim();
        let p = &mut self.overlays.picker;
        p.modified = p
            .modified_filter
            .map(|filter| Modified::new(filter, p.modified.take()));
        if text.is_empty() && self.editor.root().is_none() && p.filter != PickerFilter::Recent {
            let rows = self.quick_defaults(Vec::new(), 0);
            self.install_quick_rows(rows, text);
            return;
        }
        let query = FileQuery::new(self, text);
        let p = &mut self.overlays.picker;
        if query.modified.is_none()
            || p.index.is_empty()
            || (!text.is_empty() && query.field == SearchField::Body && !query.recent_only)
        {
            let results = query.run(&mut p.index, text, &AtomicBool::new(false));
            self.install_file_results(text, results);
            return;
        }

        p.hits.clear();
        p.index.forget_query();
        let mut files = p.index.search_snapshot();
        let text = text.to_owned();
        let cancelled = Arc::new(AtomicBool::new(false));
        let (send, reply) = mpsc::channel();
        p.pending_files = Some(PendingFiles {
            cancelled: cancelled.clone(),
            reply,
        });
        self.spawn_then(BackgroundJob::QuickFilesSearched, move || {
            if !cancelled.load(Ordering::Relaxed) {
                let results = query.run(&mut files, &text, &cancelled);
                let _ = send.send((files, text, query, results));
            }
        });
    }

    pub(in crate::app) fn poll_quick_files(&mut self) {
        let p = &mut self.overlays.picker;
        let Some(pending) = p.pending_files.take() else {
            return;
        };
        let (files, text, query, results) = match pending.reply.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => {
                p.pending_files = Some(pending);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => return,
        };
        if !query.current(p, &text) || !p.index.same_search_snapshot(&files) {
            return;
        }
        self.install_file_results(&text, results);
        let p = &mut self.overlays.picker;
        if !p.body_search_pending() && p.notebook_cache.response.is_none() && p.pin_missing() {
            p.quick_pin = None;
        }
        self.picker_reveal();
        self.request_overlay_redraw();
    }

    fn install_file_results(&mut self, text: &str, results: Results) {
        let rows = match results {
            Results::Recent(rows) => rows,
            Results::Defaults(rows, recent) => self.quick_defaults(rows, recent),
            Results::Ranked(query, mut candidates) => {
                let mut search = Search::with_query(text, query);
                search.add_other(self, &mut candidates);
                if self.product_search_shows_filters() && self.overlays.picker.goto.is_none() {
                    self.refresh_grouped(text, search, candidates);
                    return;
                }
                self.quick_search(search, candidates)
            }
        };
        self.install_quick_rows(rows, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_modified_invalidates_only_the_changed_file_even_during_a_read() {
        let times = Times::new(3);
        assert_eq!(times.get_or_read(0, || 10), 10);
        assert!(!times.invalidate(2));
        let result = times.get_or_read(1, || {
            assert!(times.invalidate(1));
            assert_eq!(times.get_or_read(1, || 30), 30);
            20
        });
        assert_eq!(result, 30);
        assert_eq!(times.get_or_read(1, || unreachable!()), 30);
        assert_eq!(times.get_or_read(0, || unreachable!()), 10);
    }

    #[test]
    fn quick_modified_rejects_old_replies_and_cancels_replaced_queries() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_picker();
        let p = &mut app.overlays.picker;
        p.input.set_text("report:2");
        p.goto = Some("2".to_owned());
        p.modified_filter = Some(ModifiedFilter::Days7);
        p.modified = Some(Modified::new(ModifiedFilter::Days7, None));
        let query = FileQuery::new(&app, "report");
        let p = &mut app.overlays.picker;
        assert!(query.current(p, "report"));
        let files = p.index.search_snapshot();
        let cancelled = Arc::new(AtomicBool::new(false));
        let (send, reply) = mpsc::channel();
        p.pending_files = Some(PendingFiles {
            cancelled: cancelled.clone(),
            reply,
        });
        app.poll_quick_files();
        app.accept_quick_hit();
        assert_eq!(app.overlays.picker.goto.as_deref(), Some("2"));
        assert!(!cancelled.load(Ordering::Relaxed));

        app.overlays.picker.modified_filter = Some(ModifiedFilter::Days30);
        let stale = Results::Recent(vec![QuickRow::plain(QuickHit::File(0))]);
        send.send((files, "report".into(), query, stale)).unwrap();
        app.poll_quick_files();
        assert!(app.overlays.picker.quick.is_empty());
        assert!(cancelled.load(Ordering::Relaxed));

        let cancelled = Arc::new(AtomicBool::new(false));
        let (_send, reply) = mpsc::channel();
        app.overlays.picker.pending_files = Some(PendingFiles {
            cancelled: cancelled.clone(),
            reply,
        });
        app.overlays.picker.input.set_text("next");
        app.picker_refresh();
        assert!(cancelled.load(Ordering::Relaxed));
    }
}

//! Filename results are available immediately. A single pending request owns its
//! reply channel, so a late completion can never deliver another query's rows.
use super::grouped::Item;
use super::names::{Evidence, Names};
use super::rank::{Candidate, Source};
use super::relevance::Scorer;
use super::*;
use crate::app::workspace::note_search::{NoteIndex, Reader};
use plinth_editor::FileIndex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod bench;

struct Request {
    text: String,
    field: SearchField,
    kind: Option<SearchGroup>,
    folder: Option<String>,
    modified_filter: Option<ModifiedFilter>,
    filter: PickerFilter,
    recent: Vec<usize>,
    notes: Arc<NoteIndex>,
    // The file and note tables are immutable for the lifetime of this request.
    // Build the restricted pairs on the first worker that needs them.
    scope: std::sync::OnceLock<Vec<(usize, usize)>>,
    cancelled: AtomicBool,
}

struct Batch {
    rows: Vec<Item>,
    complete: bool,
}

enum Phase {
    Names(mpsc::Receiver<Matches>, Vec<Item>),
    Scheduled(Vec<(usize, Evidence)>),
    Reading(mpsc::Receiver<Batch>),
}

fn body_delay(text: &str) -> Duration {
    if text.len() <= 2 {
        Duration::from_millis(60)
    } else {
        Duration::ZERO
    }
}

// Only while the note scan is outstanding. Every input, filter or file
// refresh discards this shortlist before evaluating a new query.
pub(in crate::app::workspace::picker) struct WaitingForIndex {
    text: String,
    files: FileIndex,
    ranked: Vec<Candidate>,
    // At most one verified page from this scan. Its passage windows are
    // shared with the UI, not reread or rescored on the foreground thread.
    articles: Vec<Item>,
}

pub(in crate::app::workspace::picker) struct PendingBody {
    keep_rows: bool,
    phase: Phase,
    files: FileIndex,
    search: Search,
    request: Arc<Request>,
    candidates: Vec<Candidate>,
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
            && picker.scope_folder() == self.folder.as_deref()
            && picker.modified_filter == self.modified_filter
            && picker.filter == self.filter
            && picker.index.same_search_snapshot(files)
            && picker
                .notebook_cache
                .quick_index()
                .is_some_and(|idx| Arc::ptr_eq(idx, &self.notes))
    }

    fn matches_modified(&self, path: &Path) -> bool {
        let Some(filter) = self.modified_filter else {
            return true;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let cutoff = now.saturating_sub(filter.seconds());
        plinth_backend::fs::metadata(path)
            .ok()
            .and_then(|m| m.modified)
            .is_some_and(|stamp| stamp.secs >= 0 && stamp.secs as u64 >= cutoff)
    }

    fn recency(&self, id: usize) -> usize {
        self.recent
            .iter()
            .position(|&file| file == id)
            .unwrap_or(usize::MAX)
    }

    fn scope(&self, files: &FileIndex) -> Option<&[(usize, usize)]> {
        if self.folder.is_none() && self.filter != PickerFilter::Recent {
            return None;
        }
        Some(self.scope.get_or_init(|| {
            let mut pairs = Vec::new();
            let include = |id| {
                let file = files.file(id)?;
                if !Picker::file_in_picker_scope(file.path, self.folder.as_deref())
                    || !files.is_allowed(id)
                {
                    return None;
                }
                Some((self.notes.position_of(&files.absolute(id)?)?, id))
            };
            if self.filter == PickerFilter::Recent {
                pairs.extend(self.recent.iter().copied().filter_map(include));
            } else if let Some(folder) = self.folder.as_deref() {
                pairs.extend(
                    files
                        .folder_range(folder)
                        .take_while(|_| !self.cancelled.load(Ordering::Relaxed))
                        .filter_map(include),
                );
            }
            pairs.sort_unstable();
            pairs.dedup_by_key(|(i, _)| *i);
            pairs
        }))
    }

    fn run(
        &self,
        files: &FileIndex,
        mut names: &[(usize, Evidence)],
        limit: usize,
        visible: &[usize],
        mut publish: Option<&mut dyn FnMut(Vec<Item>)>,
    ) -> Option<Vec<Item>> {
        if self.cancelled.load(Ordering::Relaxed) {
            return None;
        }
        let lower = super::relevance::normalize(&self.text);
        let mut scorer = Scorer::new(&lower, &self.notes);
        let mut reader = self.notes.reader().cancellable(&self.cancelled);
        let allow_name = self.field == SearchField::All;
        let scope = self.scope(files);
        let count = scope.map_or(self.notes.notes.len(), <[_]>::len);
        let mut hits = Vec::new();
        let mut matcher = allow_name.then(|| QuickQuery::new(&self.text));
        let mut published = 0;
        let started = Instant::now();
        let mut rank = |id, ev: Evidence, window, content| {
            let file = matcher
                .as_mut()
                .and_then(|q| q.score_file(files.file(id)?, false));
            Item::article(id, ev.best(file), self.recency(id), content, window)
        };
        let pair =
            |pos: usize| scope.map_or((pos, None), |pairs| (pairs[pos].0, Some(pairs[pos].1)));
        let mut prefetched_until = 0;
        for pos in 0..count {
            if self.cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let (i, scoped) = pair(pos);
            let note = &self.notes.notes[i];
            // Look ahead only on a disk candidate. In-memory searches stay
            // single-pass and mixed title/body matches still use observe().
            if note.cold && pos >= prefetched_until && scorer.all_terms_possible(i) {
                prefetched_until = (pos + Reader::BATCH).min(count);
                reader.prefetch(
                    (pos..prefetched_until)
                        .map(|p| pair(p).0)
                        .filter(|&j| scorer.all_terms_possible(j)),
                );
            }
            let ev = if let Some(&(j, ev)) = names.first()
                && j == i
            {
                names = &names[1..];
                ev
            } else {
                Evidence::default()
            };
            let covered = ev.covered;
            if let Some(evidence) =
                scorer.observe(i, note, covered, &mut reader, hits.len() < limit)
                && self.matches_modified(&note.path)
                && let Some(id) = scoped.or_else(|| files.position_of(&note.path))
            {
                hits.push((id, i, ev, evidence));
            }
            // One early page bounds extra ranking and event traffic. Keep the
            // complete candidate set for corpus statistics and late winners.
            if let Some(publish) = &mut publish
                && published == 0
                && !hits.is_empty()
                && pos + 1 < count
                && (hits.len() >= limit.min(LIMIT)
                    || started.elapsed() >= Duration::from_millis(16))
            {
                published = hits.len();
                let mut score = scorer.finish();
                publish(
                    hits.iter()
                        .map(|(id, i, ev, hit)| {
                            rank(
                                *id,
                                *ev,
                                hit.window.clone(),
                                score(&self.notes.notes[*i], hit),
                            )
                        })
                        .collect(),
                );
            }
        }
        let mut score = scorer.finish();
        // Keep all evidence through corpus scoring. Only retain a bounded set of
        // ranked rows, plus anything the user could have selected in the meantime.
        // Without an early batch, one extra hit tells the UI there is more
        // and also triggers passage loading for any late winners.
        let keep = limit + usize::from(published == 0);
        let mut pinned = Vec::new();
        let mut docs = Vec::with_capacity(hits.len().min(2 * keep));
        for (pos, (id, i, ev, evidence)) in hits.into_iter().enumerate() {
            if self.cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let content = score(&self.notes.notes[i], &evidence);
            let row = rank(id, ev, evidence.window, content);
            if pos < published || visible.binary_search(&id).is_ok() {
                pinned.push(row);
            } else {
                docs.push(row);
                if docs.len() == 2 * keep {
                    Item::keep_best(&mut docs, keep, None);
                }
            }
        }
        Item::keep_best(&mut docs, keep, None);
        docs.extend(pinned);
        if docs.len() > limit {
            docs.retain_mut(|item| {
                !self.cancelled.load(Ordering::Relaxed)
                    && item.fill_window(files, &self.notes, &mut reader)
            });
        }
        Some(docs)
    }
}

/// The body pass consumes these in note-index order. Misses cost no slots.
#[derive(Default)]
struct Matches {
    evidence: Vec<(usize, Evidence)>,
    candidates: Vec<Candidate>,
}

impl Matches {
    fn collect(request: &Arc<Request>, files: &FileIndex, matcher: Names) -> Self {
        let count = request.notes.notes.len();
        let len = request.scope(files).map_or(count, <[_]>::len);
        let parts = len.div_ceil(1024).clamp(1, 8);
        let chunk = len.div_ceil(parts);
        let req = Arc::clone(request);
        let chunks = plinth_editor::background::split(parts, parts, move |part| {
            let mut found = Vec::new();
            let mut matcher = matcher.fork();
            let start = part * chunk;
            for pos in start..(start + chunk).min(len) {
                if req.cancelled.load(Ordering::Relaxed) {
                    break;
                }
                let (i, id) = req
                    .scope
                    .get()
                    .map_or((pos, None), |ids| (ids[pos].0, Some(ids[pos].1)));
                let ev = matcher.score(&req.notes.notes[i]);
                if ev.covered != 0 || ev.rank.is_some() {
                    found.push((i, id, ev));
                }
            }
            found
        });
        let mut result = Self::default();
        let mut cutoff = None;
        for (i, id, ev) in chunks.into_iter().flatten() {
            if request.cancelled.load(Ordering::Relaxed) {
                break;
            }
            result.evidence.push((i, ev));
            let (Some(rank), Some(label)) = (ev.rank, ev.label) else {
                continue;
            };
            // A weaker label can still win on body evidence. Only skip its
            // path lookup for this page, and always resolve ties for recency.
            if cutoff.is_some_and(|worst| rank.kind > worst) {
                continue;
            }
            let Some(id) = id.or_else(|| files.position_of(&request.notes.notes[i].path)) else {
                continue;
            };
            result.candidates.push(Candidate {
                hit: QuickHit::File(id),
                rank,
                source: Source::Metadata(label),
                recency: request.recency(id),
            });
            if result.candidates.len() >= 2 * plinth_editor::PICKER_MAX_RESULTS {
                cutoff = result.trim();
            }
        }
        result.trim();
        result
    }

    fn trim(&mut self) -> Option<plinth_editor::MatchKind> {
        let limit = plinth_editor::PICKER_MAX_RESULTS;
        if self.candidates.len() <= limit {
            return None;
        }
        let (_, last, _) = self.candidates.select_nth_unstable_by_key(limit - 1, |c| {
            (c.rank.kind, c.rank.tie_break(c.recency), c.hit.file())
        });
        let kind = last.rank.kind;
        self.candidates.truncate(limit);
        Some(kind)
    }

    fn merge(self, candidates: &mut Vec<Candidate>) -> (Vec<(usize, Evidence)>, bool) {
        let mut changed = false;
        if !self.candidates.is_empty() {
            let files: std::collections::HashMap<_, _> = candidates
                .iter()
                .enumerate()
                .filter_map(|(i, c)| Some((c.hit.file()?, i)))
                .collect();
            for candidate in self.candidates {
                match candidate.hit.file().and_then(|id| files.get(&id)) {
                    Some(&i) if candidate.rank < candidates[i].rank => candidates[i] = candidate,
                    Some(_) => continue,
                    None => candidates.push(candidate),
                }
                changed = true;
            }
        }
        (self.evidence, changed)
    }
}

impl App {
    pub(in crate::app::workspace::picker) fn reset_body_delay(&mut self) {
        let delay = body_delay(self.overlays.picker.input.text().trim());
        self.overlays.picker.body_due =
            (!delay.is_zero() && self.link.proxy.is_some() && self.quick_uses_notes())
                .then(|| Instant::now() + delay);
    }

    pub(super) fn refresh_grouped(&mut self, text: &str) {
        let uses_notes = self.quick_uses_notes();
        let mut search = Search::new(text);
        let candidates = search.candidates(self);
        let rows = self.grouped_search(text, &mut search, &candidates, Vec::new());
        self.install_quick_rows(rows, text);
        // Install this query's filename hits before choosing first-page reads.
        let picker = &self.overlays.picker;
        if uses_notes && (picker.body_due.is_none() || picker.notebook_cache.index.is_some()) {
            self.ensure_notebook_search_cache();
        }
        let picker = &self.overlays.picker;
        if !uses_notes || picker.index.is_empty() {
            return;
        }
        if picker.notebook_cache.response.is_some()
            || (picker.body_due.is_some() && picker.notebook_cache.index.is_none())
        {
            self.overlays.picker.waiting_for_index = Some(WaitingForIndex {
                text: text.to_owned(),
                files: picker.index.search_snapshot(),
                articles: Vec::new(),
                ranked: candidates
                    .iter()
                    .copied()
                    .filter(|c| c.source == Source::File)
                    .collect(),
            });
        }
        self.start_note_query(text, search, candidates, None);
    }

    pub(in crate::app::workspace) fn resume_quick_index(&mut self) {
        let picker = &mut self.overlays.picker;
        let pin = picker.pinned_hit();
        let Some(saved) = picker.waiting_for_index.take().filter(|saved| {
            saved.text == picker.input.text().trim()
                && picker.index.same_search_snapshot(&saved.files)
                && picker
                    .notebook_cache
                    .quick_index()
                    .is_some_and(|idx| !idx.notes.is_empty())
        }) else {
            self.refresh_indexed_hits(pin);
            return;
        };
        picker.quick_pin = pin;
        picker.body_search = None;
        // A filename-only hit outside the first page has no excerpt yet.
        // Refresh it on completion even if no new body results were found.
        let keep_rows = picker
            .sections
            .iter()
            .any(|s| s.group == SearchGroup::Documents);
        let (text, mut ranked, articles) = if picker.notebook_cache.response.is_some() {
            let copied = (saved.text.clone(), saved.ranked.clone(), None);
            picker.waiting_for_index = Some(saved);
            copied
        } else {
            (
                saved.text,
                saved.ranked,
                keep_rows.then_some(saved.articles),
            )
        };
        let mut search = Search::new(&text);
        search.add_other(self, &mut ranked);
        self.start_note_query(&text, search, ranked, articles);
    }

    fn start_note_query(
        &mut self,
        text: &str,
        search: Search,
        candidates: Vec<Candidate>,
        previous: Option<Vec<Item>>,
    ) {
        let picker = &self.overlays.picker;
        let Some(notes) = picker
            .notebook_cache
            .quick_index()
            .filter(|idx| !idx.notes.is_empty())
        else {
            return;
        };
        let files = picker.index.search_snapshot();
        let request = Arc::new(Request {
            text: text.to_owned(),
            field: picker.search_field,
            kind: picker.search_type,
            folder: picker.scope_folder().map(str::to_owned),
            modified_filter: picker.modified_filter,
            filter: picker.filter,
            recent: Search::recent_indices(self),
            notes: Arc::clone(notes),
            scope: Default::default(),
            cancelled: AtomicBool::new(false),
        });
        let mut pending = PendingBody {
            keep_rows: previous.is_some() || picker.notebook_cache.response.is_some(),
            request: Arc::clone(&request),
            files,
            search,
            candidates,
            phase: Phase::Scheduled(Vec::new()),
        };
        if request.field == SearchField::All
            && let Some(matcher) = pending.search.names.as_ref().map(Names::fork)
        {
            let (send, reply) = mpsc::channel();
            let files = pending.files.search_snapshot();
            pending.phase = Phase::Names(reply, previous.unwrap_or_default());
            self.overlays.picker.body_search = Some(pending);
            self.spawn_then(BackgroundJob::QuickBodySearched, move || {
                let matches = Matches::collect(&request, &files, matcher);
                let _ = send.send(matches);
            });
        } else {
            self.overlays.picker.body_search = Some(pending);
            self.quick_body_tick(Instant::now());
        }
    }

    // Replacing the request also drops its timer. Never sleep on a worker
    // while the user may still be typing a more selective term.
    pub(in crate::app) fn quick_body_tick(&mut self, now: Instant) -> Option<Instant> {
        if let Some(due) = self.overlays.picker.body_due {
            if now < due {
                return Some(due);
            }
            self.overlays.picker.body_due = None;
            if self.overlays.picker.body_search.is_none() && self.quick_uses_notes() {
                self.ensure_notebook_search_cache();
                self.request_overlay_redraw();
                return None;
            }
        }
        let picker = &mut self.overlays.picker;
        let pending = picker.body_search.as_mut()?;
        let Phase::Scheduled(evidence) = &mut pending.phase else {
            return None;
        };
        let names = std::mem::take(evidence);
        // An extension-only match can disappear when body hits arrive. Only
        // reduce the page when a real attachment will stay in the results.
        let mixed = pending.candidates.iter().any(|c| {
            c.rank.kind != plinth_editor::MatchKind::Extension
                && c.hit
                    .file()
                    .and_then(|id| pending.files.file(id))
                    .is_some_and(|file| SearchGroup::file(file.name) == SearchGroup::Attachments)
        });
        let request = &pending.request;
        let limit = SearchGroup::Documents.limit(grouped::LimitContext {
            explicit: grouped::explicit_file(&request.text),
            mixed,
            exact_action: false,
            filtered: request.field == SearchField::Body || request.kind.is_some(),
        });
        let mut visible: Vec<_> = picker
            .quick
            .iter()
            .map(|row| row.hit)
            .chain(picker.quick_pin)
            .filter_map(QuickHit::file)
            .collect();
        visible.sort_unstable();
        let files = pending.files.search_snapshot();
        let request = Arc::clone(&pending.request);
        let (send, response) = mpsc::channel();
        pending.phase = Phase::Reading(response);
        let proxy = self.link.proxy.clone().filter(|_| !pending.keep_rows);
        self.spawn_then(BackgroundJob::QuickBodySearched, move || {
            let mut publish = |rows| {
                if let Some(proxy) = &proxy
                    && !request.cancelled.load(Ordering::Relaxed)
                    && send
                        .send(Batch {
                            rows,
                            complete: false,
                        })
                        .is_ok()
                {
                    let _ =
                        proxy.send_event(UserEvent::Background(BackgroundJob::QuickBodySearched));
                }
            };
            let preview: Option<&mut dyn FnMut(Vec<Item>)> =
                proxy.as_ref().map(|_| &mut publish as _);
            if let Some(rows) = request.run(&files, &names, limit, &visible, preview) {
                let _ = send.send(Batch {
                    rows,
                    complete: true,
                });
            }
        });
        None
    }

    pub(in crate::app) fn poll_quick_body(&mut self) {
        let Some(mut pending) = self.overlays.picker.body_search.take() else {
            return;
        };
        let batch = match &mut pending.phase {
            Phase::Names(reply, previous) => match reply.try_recv() {
                Ok(matches) => {
                    let (evidence, changed) = matches.merge(&mut pending.candidates);
                    let rows = std::mem::take(previous);
                    pending.phase = Phase::Scheduled(evidence);
                    Ok(changed.then_some(Batch {
                        rows,
                        complete: false,
                    }))
                }
                Err(err) => Err(err),
            },
            Phase::Scheduled(_) => Err(mpsc::TryRecvError::Empty),
            Phase::Reading(response) => response
                .try_recv()
                .map(|first| Some(response.try_iter().last().unwrap_or(first))),
        };
        let batch = match batch {
            Ok(batch) => batch,
            Err(mpsc::TryRecvError::Empty) => {
                self.overlays.picker.body_search = Some(pending);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.request_redraw();
                return;
            }
        };
        let picker = &self.overlays.picker;
        if !self.product_search_shows_filters() || !pending.request.current(picker, &pending.files)
        {
            return;
        }
        let Some(Batch {
            rows: docs,
            complete,
        }) = batch
        else {
            // Covered terms still affect body matches, even without new rows.
            self.overlays.picker.body_search = Some(pending);
            self.quick_body_tick(Instant::now());
            return;
        };
        // While the full scan is pending, keep the verified body hits so
        // a new H1 or alias can be shown without dropping a selected passage.
        if complete
            && pending.request.field == SearchField::All
            && picker.notebook_cache.response.is_some()
            && let Some(saved) = &mut self.overlays.picker.waiting_for_index
        {
            saved.articles = docs.clone();
        }
        if pending.keep_rows || !complete || !docs.is_empty() {
            let text = &pending.request.text;
            let rows = self.grouped_search(text, &mut pending.search, &pending.candidates, docs);
            self.install_quick_rows(rows, text);
        }
        let picker = &mut self.overlays.picker;
        if complete && picker.notebook_cache.response.is_none() && picker.pin_missing() {
            picker.quick_pin = None;
        }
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
        self.quick_body_tick(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_page_is_searchable_until_the_full_index_replaces_it() {
        cold_page(SearchField::Body);
    }

    #[test]
    fn cold_page_reuses_the_file_ranking() {
        cold_page(SearchField::All);
    }

    #[allow(clippy::disallowed_methods, reason = "isolated search fixtures")]
    fn cold_page(field: SearchField) {
        use super::super::search::FILE_PASSES;
        let dir = tempfile::tempdir().unwrap();
        let root = plinth_config::files::canonicalize(dir.path()).unwrap();
        let early = root.join("early.md");
        let late = root.join("more/end/late.md");
        let large = root.join("large.md");
        // This visible text exceeds the per-article page budget in UTF-8 bytes.
        std::fs::write(&large, format!("{} needle", "中".repeat(12_000))).unwrap();
        std::fs::create_dir_all(root.join("more/end")).unwrap();
        std::fs::write(root.join("more/end/first.md"), "unrelated").unwrap();
        std::fs::write(&early, format!("{} needle", "text ".repeat(2400))).unwrap();
        for i in 0..80 {
            std::fs::write(root.join(format!("more/n{i}.md")), "unrelated").unwrap();
        }
        std::fs::write(&late, "needle needle needle").unwrap();
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        app.panels.sidebar.legacy_chrome = false;
        app.open_picker();
        let p = &mut app.overlays.picker;
        p.input.set_text("needle");
        p.search_field = field;
        let first = QuickHit::File(p.index.position_of(&early).unwrap());
        let last = QuickHit::File(p.index.position_of(&late).unwrap());
        let deferred = QuickHit::File(p.index.position_of(&large).unwrap());
        let (tx, rx) = mpsc::channel();
        p.notebook_cache.folders = vec![root.clone()];
        p.notebook_cache.response = Some(rx);
        FILE_PASSES.set(0);
        app.picker_refresh();
        let full = crate::app::workspace::note_search::index_with_first_page(
            &root,
            &app.overlays.picker.index.search_snapshot(),
            |page| {
                assert_eq!(page.notes.len(), 64);
                assert!(page.limited());
                assert!(page.position_of(&early).is_some());
                assert!(page.position_of(&late).is_none());
                tx.send(page).ok().unwrap();
                app.poll_notebook_search();
                let p = &mut app.overlays.picker;
                assert!(p.notebook_cache.response.is_some());
                assert_eq!(p.quick_hits().collect::<Vec<_>>(), [first]);
                assert!(p.quick_snippet(0).is_some());
                p.select_quick_row(0);
            },
        );
        assert_eq!(app.quick_open_selection(), Some(first));
        let due = Instant::now() + Duration::from_secs(30);
        app.overlays.picker.body_due = Some(due);
        tx.send(full).ok().unwrap();
        app.poll_notebook_search();
        assert_eq!(FILE_PASSES.get(), usize::from(field == SearchField::All));
        assert!(app.overlays.picker.quick_snippet(0).is_some());
        assert_eq!(app.quick_open_selection(), Some(first));
        app.quick_body_tick(due);
        let p = &app.overlays.picker;
        assert!(p.notebook_cache.response.is_none());
        let hits: Vec<_> = p.quick_hits().collect();
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0], last);
        assert!(hits.contains(&deferred));
        assert_eq!(app.quick_open_selection(), Some(first));
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated fixture")]
    fn late_heading_can_win_before_the_full_body_scan() {
        let dir = tempfile::tempdir().unwrap();
        let root = plinth_config::files::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join("deep")).unwrap();
        std::fs::write(root.join("deep/first.md"), "unrelated").unwrap();
        let path = root.join("deep/wanted.md");
        std::fs::write(&path, "# Needle\n\nMaster document").unwrap();
        std::fs::write(root.join("needle-draft.md"), "unrelated").unwrap();
        let story = root.join("000-story.md");
        std::fs::write(
            &story,
            format!("{} needle in the haystack", "filler ".repeat(800)),
        )
        .unwrap();
        for i in 0..70 {
            std::fs::write(root.join(format!("{i}.md")), "unrelated").unwrap();
        }
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        app.panels.sidebar.legacy_chrome = false;
        app.open_picker();
        let p = &mut app.overlays.picker;
        p.input.set_text("needle");
        let hit = QuickHit::File(p.index.position_of(&path).unwrap());
        let passage = QuickHit::File(p.index.position_of(&story).unwrap());
        let (tx, rx) = mpsc::channel();
        p.notebook_cache.folders = vec![root.clone()];
        p.notebook_cache.response = Some(rx);
        app.picker_refresh();
        let full = crate::app::workspace::note_search::index_with_first_page(
            &root,
            &app.overlays.picker.index.search_snapshot(),
            |page| {
                assert!(page.position_of(&path).is_none());
                tx.send(page).ok().unwrap();
                app.poll_notebook_search();
            },
        );
        let p = &mut app.overlays.picker;
        let row = p.quick_hits().position(|h| h == passage).unwrap();
        p.select_quick_row(row);
        let due = Instant::now() + Duration::from_secs(10);
        app.overlays.picker.body_due = Some(due);
        tx.send(full).ok().unwrap();
        app.poll_notebook_search();
        assert_eq!(app.overlays.picker.quick_hit(0), Some(hit));
        assert_eq!(app.quick_open_selection(), Some(passage));
        let p = &app.overlays.picker;
        assert!(
            p.quick_snippet(p.selected)
                .unwrap()
                .text
                .contains("haystack")
        );
        app.quick_body_tick(due);
        assert_eq!(app.overlays.picker.quick_hit(0), Some(hit));
        assert_eq!(app.quick_open_selection(), Some(passage));
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated search fixtures")]
    fn cold_page_adds_an_intro_for_a_late_filename_only_hit() {
        let dir = tempfile::tempdir().unwrap();
        let root = plinth_config::files::canonicalize(dir.path()).unwrap();
        std::fs::create_dir(root.join("deep")).unwrap();
        std::fs::write(root.join("deep/first.md"), "unrelated").unwrap();
        let path = root.join("deep/needle.md");
        std::fs::write(&path, "# 读书札记\n\n这是一段引言。").unwrap();
        for i in 0..64 {
            std::fs::write(root.join(format!("{i}.md")), "unrelated").unwrap();
        }
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        app.panels.sidebar.legacy_chrome = false;
        app.open_picker();
        let p = &mut app.overlays.picker;
        p.input.set_text("needle");
        let hit = QuickHit::File(p.index.position_of(&path).unwrap());
        let (tx, rx) = mpsc::channel();
        p.notebook_cache.folders = vec![root.clone()];
        p.notebook_cache.response = Some(rx);
        app.picker_refresh();
        let full = crate::app::workspace::note_search::index_with_first_page(
            &root,
            &app.overlays.picker.index.search_snapshot(),
            |page| {
                assert!(page.position_of(&path).is_none());
                tx.send(page).ok().unwrap();
                app.poll_notebook_search();
                assert_eq!(app.quick_open_selection(), Some(hit));
                assert!(app.overlays.picker.quick_snippet(0).is_none());
            },
        );
        tx.send(full).ok().unwrap();
        app.poll_notebook_search();
        assert_eq!(app.quick_open_selection(), Some(hit));
        assert!(
            app.overlays
                .picker
                .quick_snippet(0)
                .is_some_and(|s| s.text.contains("引言"))
        );
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated search fixtures")]
    fn changes_during_a_cold_scan_invalidate_the_page_and_final_results() {
        let dir = tempfile::tempdir().unwrap();
        let root = plinth_config::files::canonicalize(dir.path()).unwrap();
        for i in 0..65 {
            std::fs::write(root.join(format!("{i}.md")), "needle").unwrap();
        }
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        app.panels.sidebar.legacy_chrome = false;
        app.open_picker();
        let p = &mut app.overlays.picker;
        p.input.set_text("needle");
        p.search_field = SearchField::Body;
        let (tx, rx) = mpsc::channel();
        p.notebook_cache.folders = vec![root.clone()];
        p.notebook_cache.response = Some(rx);
        let mut edited = None;
        let full = crate::app::workspace::note_search::index_with_first_page(
            &root,
            &app.overlays.picker.index.search_snapshot(),
            |page| {
                let path = page.notes[0].path.clone();
                edited = app.overlays.picker.index.position_of(&path);
                tx.send(page).ok().unwrap();
                app.poll_notebook_search();
                assert_eq!(app.overlays.picker.quick_hits().len(), 64);
                std::fs::write(&path, "replaced").unwrap();
                app.notebook_search_changed(false, &[path]);
                assert!(app.overlays.picker.notebook_cache.quick_index().is_none());
            },
        );
        // If the panel closes during the scan, a later retry must not
        // mistake this prefix for part of the new scan.
        app.overlays.picker.open = false;
        tx.send(full).ok().unwrap();
        app.poll_notebook_search();
        assert!(app.overlays.picker.notebook_cache.index.is_none());
        app.overlays.picker.open = true;
        app.picker_refresh();
        let p = &app.overlays.picker;
        assert!(!p.notebook_cache.dirty && p.notebook_cache.response.is_none());
        assert_eq!(p.quick_hits().len(), 64);
        assert!(!p.quick_hits().any(|h| h == QuickHit::File(edited.unwrap())));
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated picker fixtures")]
    fn a_body_pin_survives_both_index_refreshes() {
        let dir = tempfile::tempdir().unwrap();
        let root = plinth_config::files::canonicalize(dir.path()).unwrap();
        std::fs::write(root.join("a-needle.md"), "irrelevant").unwrap();
        let target = root.join("target.md");
        std::fs::write(&target, "# A story\n\nneedle").unwrap();
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&root);
        app.panels.sidebar.legacy_chrome = false;
        app.open_picker();
        app.overlays.picker.input.set_text("needle");
        app.picker_refresh();
        let p = &mut app.overlays.picker;
        let wanted = QuickHit::File(p.index.position_of(&target).unwrap());
        let at = p.quick_hits().position(|hit| hit == wanted).unwrap();
        p.select_quick_row(at);
        let index = p.notebook_cache.index.clone().unwrap();
        let (tx, rx) = mpsc::channel();
        p.notebook_cache.response = Some(rx);
        app.refresh_indexed_hits(Some(wanted));
        assert!(app.overlays.picker.pin_missing());
        assert_eq!(app.quick_open_selection(), None);
        app.picker_accept();
        assert!(app.overlays.picker.open);
        tx.send((*index).clone()).ok().unwrap();
        app.poll_notebook_search();
        assert_eq!(app.quick_open_selection(), Some(wanted));
        app.picker_accept();
        assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&target));
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated search fixtures")]
    fn restricted_queries_use_file_ids_from_the_actual_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let roots = [dir.path().join("main"), dir.path().join("other")];
        for root in &roots {
            for folder in ["d", "d0", "d/deep"] {
                std::fs::create_dir_all(root.join(folder)).unwrap();
                std::fs::write(root.join(folder).join("a.md"), "# Apples\n\nneedle").unwrap();
            }
        }
        let files = FileIndex::collect_now_with(&roots[0], &roots[1..]);
        let notes = Arc::new(crate::app::workspace::note_search::index_notes_in(
            &roots,
            &[],
        ));
        let a = files.position_of(&roots[1].join("d/a.md")).unwrap();
        let deep = files.position_of(&roots[1].join("d/deep/a.md")).unwrap();
        let elsewhere = files.position_of(&roots[0].join("d/a.md")).unwrap();
        let folder = files
            .file(a)
            .unwrap()
            .path
            .trim_end_matches("/a.md")
            .to_owned();
        for filter in [PickerFilter::All, PickerFilter::Recent] {
            let req = Arc::new(Request {
                text: "needle".into(),
                field: SearchField::All,
                kind: None,
                folder: Some(folder.clone()),
                modified_filter: None,
                filter,
                recent: vec![deep, elsewhere, deep],
                notes: notes.clone(),
                scope: Default::default(),
                cancelled: AtomicBool::new(false),
            });
            let expected = if filter == PickerFilter::All {
                vec![a, deep]
            } else {
                vec![deep]
            };
            let names = Matches::collect(&req, &files, Search::new("needle").names.unwrap());
            let pairs = req.scope(&files).unwrap();
            assert_eq!(pairs.len(), expected.len());
            let rows = req.run(&files, &names.evidence, LIMIT, &[], None).unwrap();
            assert_eq!(rows.len(), expected.len());
            for id in expected {
                assert!(rows.iter().any(|r| r.hit == QuickHit::File(id)));
            }
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated cold-start fixture")]
    fn one_input_deadline_covers_both_the_index_and_body() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("article.md"), "tb").unwrap();
        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(dir.path());
        app.panels.sidebar.legacy_chrome = false;
        app.open_picker();
        let now = Instant::now();
        let due = now + body_delay("tb");
        let p = &mut app.overlays.picker;
        p.input.set_text("tb");
        p.search_field = SearchField::Body;
        p.body_due = Some(due);
        app.refresh_indexed_hits(None);
        assert_eq!(app.quick_body_tick(now), Some(due));
        assert!(app.overlays.picker.notebook_cache.index.is_none());
        assert_eq!(app.quick_body_tick(due), None);
        let p = &app.overlays.picker;
        assert!(!p.body_search_pending());
        assert_eq!(p.quick_hits().len(), 1);
        assert!(p.quick_snippet(0).unwrap().text.contains("tb"));
    }

    #[test]
    fn replacing_a_short_query_cancels_deferred_indexing() {
        let mut app = crate::app::snapshot::blank_app(false);
        let now = Instant::now();
        let due = now + body_delay("tb");
        app.overlays.picker.input.set_text("tb");
        app.overlays.picker.body_due = Some(due);
        assert_eq!(app.quick_body_tick(now), Some(due));
        app.overlays.picker.input.set_text("");
        app.picker_refresh();
        assert!(!app.overlays.picker.body_search_pending());
        assert_eq!(app.quick_body_tick(due), None);
        assert!(app.overlays.picker.notebook_cache.index.is_none());
    }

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
            modified_filter: None,
            filter: picker.filter,
            recent: Vec::new(),
            notes,
            scope: Default::default(),
            cancelled: AtomicBool::new(false),
        });
        assert!(request.current(picker, &files));
        let now = Instant::now();
        let due = now + body_delay("ic");
        assert!(due > now);
        assert!(body_delay("icon").is_zero());
        assert!(body_delay("图").is_zero());
        picker.body_due = Some(due);
        picker.body_search = Some(PendingBody {
            keep_rows: false,
            phase: Phase::Scheduled(vec![]),
            files: picker.index.search_snapshot(),
            search: Search::new("icon"),
            request: Arc::clone(&request),
            candidates: Vec::new(),
        });
        assert_eq!(app.quick_body_tick(now), Some(due));
        // A previous query sent a wake event, but this one's channel is empty.
        app.poll_quick_body();
        let picker = &mut app.overlays.picker;
        assert!(picker.body_search_pending());
        assert!(!request.cancelled.load(Ordering::Relaxed));
        picker.search_scope = SearchScope::Folder("archive".into());
        assert!(!request.current(picker, &files));
        picker.search_scope = SearchScope::CurrentWorkspace;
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
                .run(
                    &files,
                    &[],
                    LIMIT,
                    &[],
                    Some(&mut |_| panic!("cancelled search sent a batch"))
                )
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
            let mut names = search.candidates(&mut app);
            let p = &app.overlays.picker;
            let request = Arc::new(Request {
                text: text.into(),
                field: SearchField::All,
                kind: None,
                folder: None,
                modified_filter: None,
                filter: PickerFilter::All,
                recent: vec![],
                notes: p.notebook_cache.index.clone().unwrap(),
                scope: Default::default(),
                cancelled: AtomicBool::new(false),
            });
            Matches::collect(&request, &p.index, search.names.as_ref().unwrap().fork())
                .merge(&mut names);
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
            modified_filter: None,
            filter: PickerFilter::All,
            recent: Vec::new(),
            notes: Arc::new(notes),
            scope: Default::default(),
            cancelled: AtomicBool::new(false),
        };
        let mut sizes = Vec::new();
        let all = request
            .run(
                &files,
                &[],
                plinth_editor::PICKER_MAX_RESULTS,
                &[],
                Some(&mut |rows| sizes.push(rows.len())),
            )
            .unwrap();
        assert_eq!(all.len(), 40);
        assert_eq!(sizes.len(), 1);
        assert!((1..40).contains(&sizes[0]));
        let stopped = request.run(
            &files,
            &[],
            LIMIT,
            &[],
            Some(&mut |_| request.cancelled.store(true, Ordering::Relaxed)),
        );
        assert!(stopped.is_none());
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated note fixtures")]
    fn late_winners_leave_the_first_page_available_for_pinning() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("later")).unwrap();
        for i in 0..24 {
            std::fs::write(
                root.join(format!("weak{i}.md")),
                format!("{} needle", "intro ".repeat(200)),
            )
            .unwrap();
        }
        for i in 0..plinth_editor::PICKER_MAX_RESULTS {
            std::fs::write(root.join(format!("later/best{i}.md")), "# Needle\nneedle").unwrap();
        }
        let files = FileIndex::collect_now(root);
        let request = Request {
            text: "needle".into(),
            field: SearchField::Body,
            kind: None,
            folder: None,
            modified_filter: None,
            filter: PickerFilter::All,
            recent: Vec::new(),
            notes: Arc::new(crate::app::workspace::note_search::index_notes(root, &[])),
            scope: Default::default(),
            cancelled: AtomicBool::new(false),
        };
        let mut early = Vec::new();
        let mut docs = request
            .run(
                &files,
                &[],
                plinth_editor::PICKER_MAX_RESULTS,
                &[],
                Some(&mut |rows| early = rows.into_iter().map(|r| r.hit).collect()),
            )
            .unwrap();
        let chosen = early[0];
        Item::keep_best(&mut docs, plinth_editor::PICKER_MAX_RESULTS, Some(chosen));
        assert!(docs.iter().any(|row| row.hit == chosen));
        assert_eq!(docs.len(), plinth_editor::PICKER_MAX_RESULTS);
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "isolated note fixtures")]
    fn manual_first_row_stays_selected_across_a_late_mixed_section_cutoff() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a", "b", "c", "d", "e"] {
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
            modified_filter: None,
            filter: PickerFilter::All,
            recent: Vec::new(),
            notes: picker.notebook_cache.index.clone().unwrap(),
            scope: Default::default(),
            cancelled: AtomicBool::new(false),
        });
        let (send, response) = mpsc::channel();
        let asset = files
            .position_of(&request.notes.notes[0].path.with_file_name("needle.svg"))
            .unwrap();
        picker.body_search = Some(PendingBody {
            keep_rows: false,
            request,
            phase: Phase::Reading(response),
            files: files.search_snapshot(),
            search: Search::new("needle"),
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
                    infix: false,
                    score: 500 + id as u16,
                    at: 0,
                    heading: true,
                },
                None,
            )
        };
        send.send(Batch {
            rows: vec![article(docs[0])],
            complete: false,
        })
        .unwrap();
        app.poll_quick_body();
        assert!(app.overlays.picker.body_search_pending());
        app.overlays.picker.select_quick_row(0);
        send.send(Batch {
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

//! One running scan and one replaceable deadline per window, shared across views.
use super::{App, DocumentId, Selection, SourceSpellIssue, english, scan::Scan};
use crate::app::BackgroundJob;
use plinth_i18n::t;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use web_time::{Duration, Instant};

pub(crate) type Key = (DocumentId, u64, u64);
struct Running {
    key: Key,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<(english::Cache, Option<Scan>)>,
}

#[derive(Default)]
pub(crate) struct SourceSpellState {
    generation: u64,
    pub(crate) cache_key: Option<Key>,
    pub(crate) visible_doc: Option<DocumentId>,
    pub(crate) issues: Vec<SourceSpellIssue>,
    previous: Option<Scan>,
    cache: english::Cache,
    pending: Option<(Key, Instant, bool)>,
    running: Option<Running>,
    announce: bool,
    pub(crate) failed: bool,
    pub(crate) truncated: bool,
}

impl SourceSpellState {
    fn cancel(&mut self) {
        if let Some(job) = &self.running {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.pending = None;
        self.visible_doc = None;
        self.announce = false;
    }
    fn discard(&mut self) {
        self.cancel();
        self.cache_key = None;
        self.previous = None;
        self.issues = Vec::new();
        self.truncated = false;
    }
}

impl App {
    pub(crate) fn spell_key(&self) -> Option<Key> {
        if self.config.markdown_spell_check != Some(true) || !self.spell_checkable_document() {
            return None;
        }
        let doc = self.editor.active()?;
        Some((doc.id, doc.revision, self.source_spell.generation))
    }
    pub(crate) fn spell_ready(&self) -> bool {
        self.source_spell.visible_doc.is_some() && self.source_spell.cache_key == self.spell_key()
    }
    pub(in crate::app) fn invalidate_spelling(&mut self) {
        self.source_spell.discard();
        self.source_spell.generation += 1;
        self.source_spell.failed = false;
        self.preview.markdown.menu_spell = None;
        self.clear_spell_layer();
    }
    pub(in crate::app) fn check_spelling_now(&mut self) {
        if !self.spell_checkable_document() {
            return;
        }
        if self.config.markdown_spell_check != Some(true) {
            self.config.markdown_spell_check = Some(true);
            self.save_config();
        }
        self.source_spell.failed = false;
        self.refresh_source_spell_issues(true);
        self.request_redraw();
    }

    pub(crate) fn refresh_source_spell_issues(&mut self, manual: bool) {
        let now = Instant::now();
        let deadline = if manual || self.link.proxy.is_none() {
            now
        } else {
            now + Duration::from_millis(200)
        };
        let key = self.spell_key();
        let state = &mut self.source_spell;
        let Some(key) = key else {
            if state.cache_key.is_some() || state.pending.is_some() || state.running.is_some() {
                state.discard();
                self.clear_spell_layer();
            }
            return;
        };
        if state.cache_key.is_some_and(|k| k.0 != key.0) {
            state.discard();
            self.clear_spell_layer();
        }
        let state = &mut self.source_spell;
        if state.failed || !self.ime.preedit.is_empty() {
            if state.pending.is_some() || state.running.is_some() {
                state.cancel();
            }
            return;
        }
        if !manual
            && (state.visible_doc.is_some() && state.cache_key == Some(key)
                || state.pending.is_some_and(|p| p.0 == key)
                || state
                    .running
                    .as_ref()
                    .is_some_and(|r| r.key == key && !r.cancel.load(Ordering::Relaxed)))
        {
            return;
        }
        state.cancel();
        state.pending = Some((key, deadline, manual));
        self.clear_spell_layer();
        if deadline <= now {
            self.spell_tick(now);
        }
    }

    pub(in crate::app) fn spell_tick(&mut self, now: Instant) -> Option<Instant> {
        let (key, deadline, manual) = self.source_spell.pending?;
        if self.source_spell.running.is_some() {
            return None;
        }
        if now < deadline {
            return Some(deadline);
        }
        self.source_spell.pending = None;
        if self.spell_key() != Some(key) || !self.ime.preedit.is_empty() {
            return None;
        }
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?.clone();
        let state = &mut self.source_spell;
        let previous = state.previous.take().and_then(|mut prior| {
            let (id, rev, generation) = state.cache_key?;
            if manual || id != key.0 || generation != key.2 {
                return None;
            }
            let changes = doc.byte_changes_since(rev)?;
            prior.issues = std::mem::take(&mut state.issues);
            Some((prior, changes))
        });
        state.issues.clear();
        state.cache_key = None;
        state.announce = manual;
        let mut cache = std::mem::take(&mut state.cache);
        let custom = self
            .config
            .markdown_spell_check_dictionary
            .clone()
            .unwrap_or_default();
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        state.running = Some(Running {
            key,
            rx,
            cancel: cancel.clone(),
        });
        self.spawn_then(BackgroundJob::SpellScanned, move || {
            let result = cache
                .prepare(key.2, custom)
                .and_then(|d| Scan::run(previous, rope, &cancel, &mut cache, d));
            let _ = tx.send((cache, result));
        });
        None
    }

    pub(in crate::app) fn poll_spell_scan(&mut self) {
        let Some(job) = self.source_spell.running.take() else {
            return;
        };
        let (cache, result) = job.rx.try_recv().unwrap_or_default();
        self.source_spell.cache = cache;
        if job.cancel.load(Ordering::Relaxed)
            || self.spell_key() != Some(job.key)
            || !self.ime.preedit.is_empty()
        {
            self.refresh_source_spell_issues(false);
            self.spell_tick(Instant::now());
            return;
        }
        let Some(mut scan) = result else {
            self.source_spell.failed = true;
            self.flash(t!("spell-check-failed"));
            self.request_redraw();
            return;
        };
        let state = &mut self.source_spell;
        state.visible_doc = Some(job.key.0);
        state.cache_key = Some(job.key);
        state.issues = std::mem::take(&mut scan.issues);
        state.truncated = scan.truncated;
        state.previous = Some(scan);
        if std::mem::take(&mut state.announce) {
            let count = state.issues.len();
            if count == 0 {
                self.flash(t!("spell-check-clean"));
            } else {
                if let Some(doc) = self.editor.active_mut()
                    && let Some(issue) = state
                        .issues
                        .iter()
                        .find(|i| i.start_char > doc.selection.head)
                        .or_else(|| state.issues.first())
                {
                    doc.collapse_selections();
                    doc.goal_cell = None;
                    doc.selection = Selection::point(issue.start_char);
                }
                let message = if state.truncated {
                    t!("spell-check-truncated").to_owned()
                } else {
                    t!("spell-check-found", count = count)
                };
                self.ensure_caret_visible();
                self.flash(message);
            }
        }
        self.request_redraw();
    }
}

#[cfg(test)]
impl SourceSpellState {
    /// Leave a completed worker reply in flight until the test delivers its event.
    pub(in crate::app) fn delay_result(&mut self) {
        let (tx, rx) = mpsc::sync_channel(1);
        let key = self.cache_key.take().unwrap();
        let mut scan = self.previous.take().unwrap();
        scan.issues = std::mem::take(&mut self.issues);
        self.visible_doc = None;
        assert!(
            tx.send((std::mem::take(&mut self.cache), Some(scan)))
                .is_ok()
        );
        self.running = Some(Running {
            key,
            cancel: Arc::new(AtomicBool::new(false)),
            rx,
        });
    }

    pub(in crate::app) fn previous_doc(&self) -> Option<DocumentId> {
        self.previous.as_ref().and(self.cache_key).map(|k| k.0)
    }
}

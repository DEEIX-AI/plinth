use super::scan::{FileState, Tree};
use super::*;
use plinth_core::diff::{LineHunk, line_hunks, lines, try_advance_review};
use std::ops::Range;

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Baseline {
    pub accepted: Tree,
    pub observed: Tree,
    // Pending ranges in saved lines, after projecting only the author's edits.
    pub(super) mixed: BTreeMap<String, Vec<Range<usize>>>,
    // A local edit without a safe projection must never be reverted as an
    // external change, even if another watcher event arrives before review.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) protected: BTreeMap<String, ()>,
    pub(super) head: Option<String>,
    // Destination -> accepted source. Once matched, a later edit need not
    // reproduce the pre-rename hash to keep the identity of the document.
    #[serde(default)]
    pub(super) renames: BTreeMap<String, String>,
}

/// File identity change since the last accepted tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    /// Only present on disk.
    Added,
    /// Only present in the accepted tree.
    Deleted,
    /// The same path has changed contents.
    Modified,
    /// Unique content match across deleted and added paths.
    Renamed {
        /// Previously accepted workspace-relative path.
        from: String,
    },
}

/// A pending review token for exactly the observed state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalChange {
    /// Current relative POSIX path, or old path for deletions.
    pub path: String,
    /// Classification including any original name.
    pub kind: ChangeKind,
    /// Accepted object hash, if available.
    pub before: Option<String>,
    /// Observed object hash, if available.
    pub after: Option<String>,
    /// Binary and oversized files have no recoverable contents.
    pub metadata_only: bool,
    /// The saved document includes local edits that cannot be separated safely.
    pub protected: bool,
    /// Single-hunk operations are not supported for this change.
    pub whole_file: bool,
    // Include stamps in the approval token even for metadata-only files.
    disk: Option<FileState>,
}

/// Persisted comparison result and non-destructive reset hints.
#[derive(Debug, Default)]
pub struct ReviewReport {
    /// First scan of a workspace.
    pub initialized: bool,
    /// Pending decisions, ordered by path.
    pub changes: Vec<ExternalChange>,
    /// Branch or detached HEAD differs from the accepted tree.
    pub head_changed: bool,
    /// Batch is large enough to suggest a reset.
    pub bulk_change: bool,
}

impl Baseline {
    fn pair_renames(&mut self) {
        self.renames.retain(|to, from| {
            self.observed.contains_key(to)
                && !self.observed.contains_key(from)
                && self.accepted.contains_key(from)
                && !self.accepted.contains_key(to)
        });
        let sources = self
            .renames
            .values()
            .collect::<std::collections::BTreeSet<_>>();

        // Only pair a unique removed path with a unique new path. Identical templates
        // and empty files are otherwise indistinguishable.
        let mut removed = BTreeMap::<&str, Vec<&str>>::new();
        let mut added = BTreeMap::<&str, usize>::new();
        for (name, state) in &self.accepted {
            if !self.observed.contains_key(name)
                && !sources.contains(name)
                && let Some(hash) = state.hash.as_deref()
            {
                removed.entry(hash).or_default().push(name);
            }
        }
        for (name, state) in &self.observed {
            if !self.accepted.contains_key(name)
                && !self.renames.contains_key(name)
                && let Some(hash) = state.hash.as_deref()
            {
                *added.entry(hash).or_default() += 1;
            }
        }
        for (name, state) in &self.observed {
            if !self.accepted.contains_key(name)
                && !self.renames.contains_key(name)
                && let Some(hash) = state.hash.as_deref()
                && added.get(hash) == Some(&1)
                && let Some([from]) = removed.get(hash).map(Vec::as_slice)
            {
                self.renames.insert(name.clone(), (*from).to_owned());
            }
        }
    }

    fn changes(&self) -> Vec<ExternalChange> {
        let sources = self
            .renames
            .values()
            .collect::<std::collections::BTreeSet<_>>();
        let mut out = Vec::new();
        let mut push = |name: &str, kind, before: Option<&FileState>, after: Option<&FileState>| {
            let mut sides = before.into_iter().chain(after);
            let metadata_only = sides.clone().any(|s| s.hash.is_none());
            let owner = self.renames.get(name).map_or(name, String::as_str);
            let protected = self.protected.contains_key(owner);
            out.push(ExternalChange {
                path: name.to_owned(),
                kind,
                before: before.and_then(|s| s.hash.clone()),
                after: after.and_then(|s| s.hash.clone()),
                metadata_only,
                protected,
                whole_file: metadata_only || sides.any(|s| s.size > INLINE_LIMIT as u64),
                disk: after.cloned(),
            });
        };
        for (name, state) in &self.observed {
            if state.placeholder {
                continue;
            }
            if let Some(base) = self.accepted.get(name) {
                if !state.content_eq(base) {
                    push(name, ChangeKind::Modified, Some(base), Some(state));
                }
            } else if let Some(from) = self.renames.get(name) {
                push(
                    name,
                    ChangeKind::Renamed {
                        from: from.to_owned(),
                    },
                    self.accepted.get(from),
                    Some(state),
                );
            } else {
                push(name, ChangeKind::Added, None, Some(state));
            }
        }
        for (name, state) in &self.accepted {
            if !state.placeholder && !self.observed.contains_key(name) && !sources.contains(name) {
                push(name, ChangeKind::Deleted, Some(state), None);
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }
}

#[derive(Clone, Copy)]
enum SaveSource<'a> {
    New,
    Edited { prior: &'a str, saved: &'a str },
    Whole(&'a str),
}

impl ReviewStore {
    pub(super) fn baseline(&self) -> io::Result<Option<Baseline>> {
        load(&self.dir.join("baseline.json"))
    }

    pub(super) fn publish_baseline(&self, state: &Baseline) -> io::Result<()> {
        self.check_size(&state.observed)?;
        write(&self.dir.join("baseline.json"), state)
    }

    /// Whether this store has an established review baseline.
    pub fn tracking(&self) -> bool {
        self.dir.join("baseline.json").is_file()
    }

    /// Reopen or start tracking. A branch switch is a hint, never implicit approval.
    /// Pass the fingerprint of the repository's HEAD file, or None outside Git.
    ///
    /// # Errors
    /// Fails without replacing the previous baseline on incomplete scans or invalid indexes.
    pub fn reconcile(&self, head: Option<String>) -> io::Result<ReviewReport> {
        self.reconcile_paths(head, None)
    }

    /// Reconcile a settled watcher batch. Pass None for lost events or a cold scan.
    ///
    /// # Errors
    /// Returns the same errors as [`Self::reconcile`].
    pub fn reconcile_paths(
        &self,
        head: Option<String>,
        paths: Option<&[PathBuf]>,
    ) -> io::Result<ReviewReport> {
        let _lock = self.lock()?;
        let old = self.baseline()?;
        let initialized = old.is_none();
        if initialized && self.generation.is_some() {
            return Err(invalid("missing review baseline"));
        }
        let mut state = old.unwrap_or_default();
        let current = match paths {
            Some(paths) if !initialized => {
                self.changed_files(&state.observed, paths, state.head != head)?
            }
            // Offline changes can preserve both the timestamp and length.
            None if self.generation.is_some() => self.scan_cold(state.observed.clone())?,
            _ => self.scan(&state.observed)?,
        };
        // A new ignore rule or a nested repository must not turn into a
        // destructive "recover deleted file" suggestion.
        let prior_count = state.accepted.len();
        if let Some(mut scope) = self.scope() {
            state.accepted.retain(|key, state| {
                if state.placeholder {
                    let Some(now) = current.get(key) else {
                        return false;
                    };
                    state.clone_from(now);
                }
                current.contains_key(key) || scope.includes(self.workspace(), key)
            });
            for (key, file) in &current {
                if file.placeholder {
                    state
                        .accepted
                        .entry(key.clone())
                        .or_insert_with(|| file.clone());
                }
            }
        }
        let changed = prior_count != state.accepted.len() || current != state.observed;
        if initialized {
            self.manifest(&current, RevisionKind::Initial, None)?;
            state.accepted.clone_from(&current);
            state.head.clone_from(&head);
        }
        let previous_pairs = state.renames.clone();
        if initialized || changed {
            state
                .mixed
                .retain(|name, _| current.get(name) == state.observed.get(name));
            state.observed = current;
        }
        state.pair_renames();
        if initialized || changed || state.renames != previous_pairs {
            self.publish_baseline(&state)?;
        }
        let changes = state.changes();
        let bulk_change = changes.len() > BULK_THRESHOLD;
        Ok(ReviewReport {
            initialized,
            changes,
            head_changed: state.head != head,
            bulk_change,
        })
    }

    /// Explicitly accept the current tree. A full re-read bypasses stale timestamps.
    ///
    /// # Errors
    /// Returns scan or storage errors without advancing the baseline.
    pub fn reset(&self, head: Option<String>) -> io::Result<()> {
        self.reset_matching(head, None)
    }

    /// Reset only the exact set of changes shown in a confirmation dialog.
    ///
    /// # Errors
    /// Returns `WouldBlock` if another file changed while the dialog was open.
    pub fn reset_matching(
        &self,
        head: Option<String>,
        expected: Option<&[ExternalChange]>,
    ) -> io::Result<()> {
        let _lock = self.lock()?;
        let tree = self.scan(&Tree::new())?;
        let old = self.baseline()?;
        if let Some(expected) = expected {
            let state = old.as_ref().ok_or(ErrorKind::WouldBlock)?;
            if state.changes() != expected || state.observed != tree {
                return Err(ErrorKind::WouldBlock.into());
            }
        }
        let mut moves = Vec::new();
        if let Some(mut state) = old {
            state.observed.clone_from(&tree);
            state.pair_renames();
            moves.extend(state.renames.into_iter().map(|(to, from)| (from, to)));
        }
        self.finish_review(
            Baseline {
                accepted: tree.clone(),
                observed: tree,
                head,
                ..Default::default()
            },
            moves,
        )
    }

    /// Guard against stale decisions, including same-size rewrites and reused rename sources.
    ///
    /// # Errors
    /// Returns `WouldBlock` on a stale approval token.
    pub fn verify(&self, change: &ExternalChange) -> io::Result<()> {
        if !self.includes_document(Path::new(&change.path))
            || matches!(&change.kind, ChangeKind::Renamed { from } if !self.includes_document(Path::new(from)))
            || self.relative(Path::new(&change.path)).as_deref() != Some(change.path.as_str())
            || self.inspect(&change.path, None, false)? != change.disk
            || (change.disk.is_none()
                && !matches!(self.workspace().join(&change.path).symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound))
            || matches!(&change.kind, ChangeKind::Renamed{from} if self.relative(Path::new(from)).as_ref() != Some(from))
            || matches!(&change.kind, ChangeKind::Renamed{from}
                if self.workspace().join(from).try_exists()? && (self.exact_entry(from)? || !self.exact_entry(&change.path)?))
        {
            return Err(ErrorKind::WouldBlock.into());
        }
        Ok(())
    }

    /// Accept one reviewed file. Does not write workspace data.
    ///
    /// # Errors
    /// Rejects stale decisions and failed history writes.
    pub fn keep(&self, change: &ExternalChange) -> io::Result<()> {
        self.keep_many(std::slice::from_ref(change))
    }

    fn verified(&self, changes: &[ExternalChange]) -> io::Result<Baseline> {
        let state = self.baseline()?.ok_or(ErrorKind::NotFound)?;
        let pending = state.changes();
        let mut seen = std::collections::BTreeSet::new();
        for change in changes {
            if !seen.insert(&change.path)
                || pending
                    .binary_search_by(|c| c.path.cmp(&change.path))
                    .ok()
                    .is_none_or(|i| &pending[i] != change)
            {
                return Err(ErrorKind::WouldBlock.into());
            }
            self.verify(change)?;
        }
        Ok(state)
    }

    // The caller must hold the history lock and validate the scan token. Match both
    // ranges: repeated paragraphs can have the same text and identical context.
    fn reviewed_text(
        &self,
        change: &ExternalChange,
        target: &LineHunk,
        keep: bool,
    ) -> io::Result<String> {
        if change.whole_file
            || change.protected
            || !matches!(
                change.kind,
                ChangeKind::Modified | ChangeKind::Renamed { .. }
            )
        {
            return Err(ErrorKind::Unsupported.into());
        }
        let before = self.text(change.before.as_deref().ok_or(ErrorKind::InvalidData)?)?;
        let after = self.text(change.after.as_deref().ok_or(ErrorKind::InvalidData)?)?;
        let hunks = line_hunks(&before, &after);
        if !hunks.contains(target) {
            return Err(ErrorKind::WouldBlock.into());
        }
        // Line matching ignores CR/LF differences, but the store compares bytes.
        // Settle the final decision against the exact other side, including EOF.
        if hunks.len() == 1 {
            return Ok(if keep { after } else { before });
        }
        let old = lines(&before);
        let new = lines(&after);
        // Keep the disk's convention across partial decisions. Never normalize
        // a mixed file or invent a terminator for an unterminated final line.
        let mut endings = new.iter().filter_map(|line| {
            let suffix = &line[line.trim_end_matches(['\r', '\n']).len()..];
            (!suffix.is_empty()).then_some(suffix)
        });
        let ending = endings.next().filter(|first| endings.all(|e| e == *first));
        let mut result = String::with_capacity(before.len().max(after.len()));
        let append_old = |result: &mut String, span: Range<usize>| {
            for line in &old[span] {
                if let Some(ending) = ending
                    && line.ends_with(['\r', '\n'])
                {
                    result.push_str(line.trim_end_matches(['\r', '\n']));
                    result.push_str(ending);
                } else {
                    result.push_str(line);
                }
            }
        };
        if keep {
            append_old(&mut result, 0..target.old.start);
            result.extend(new[target.new.clone()].iter().copied());
            append_old(&mut result, target.old.end..old.len());
        } else {
            result.extend(new[..target.new.start].iter().copied());
            append_old(&mut result, target.old.clone());
            result.extend(new[target.new.end..].iter().copied());
        }
        Ok(result)
    }

    /// Advance one content hunk without accepting a pending path change or writing the document.
    ///
    /// # Errors
    /// Rejects stale disk or baseline tokens, non-text files and invalid hunks.
    pub fn keep_hunk(&self, change: &ExternalChange, target: &LineHunk) -> io::Result<()> {
        let _lock = self.lock()?;
        let mut state = self.verified(std::slice::from_ref(change))?;
        let accepted = self.reviewed_text(change, target, true)?;
        let key = state.renames.get(&change.path).unwrap_or(&change.path);
        let draft = FileState::draft(self.put(&accepted)?, accepted.len());
        self.verify(change)?;
        state.accepted.insert(key.clone(), draft);
        state.mixed.remove(&change.path);
        self.publish_baseline(&state)
    }

    /// Archive the version being reviewed and atomically revert just one hunk.
    /// The caller holds the workspace writer lock, then refreshes its buffer and scan.
    ///
    /// # Errors
    /// A stale decision, failed archive or publication error leaves the file untouched.
    pub fn restore_hunk(&self, change: &ExternalChange, target: &LineHunk) -> io::Result<()> {
        self.with_restore_guard(std::slice::from_ref(change), || {
            let restored = self.reviewed_text(change, target, false)?;
            let path = self.workspace().join(&change.path);
            if !files::write_atomic_bytes_if(&path, restored.as_bytes(), || {
                self.verify(change).is_ok()
            })? {
                return Err(ErrorKind::WouldBlock.into());
            }
            Ok(())
        })
    }

    /// Preflight the selection before publishing a single baseline update.
    ///
    /// # Errors
    /// A stale token or unreadable object aborts approval.
    pub fn keep_many(&self, changes: &[ExternalChange]) -> io::Result<()> {
        let _lock = self.lock()?;
        let mut state = self.verified(changes)?;
        let mut moves = Vec::new();
        for change in changes {
            if let ChangeKind::Renamed { from } = &change.kind {
                // The inverse action only changes the path. Keep any unreviewed
                // content (and the author's projected edits) independent of it.
                moves.push((from.clone(), change.path.clone()));
                state.renames.remove(&change.path);
                let base = state.accepted.remove(from).ok_or(ErrorKind::WouldBlock)?;
                state.accepted.insert(change.path.clone(), base);
                state.mixed.remove(from);
                if let Some(marker) = state.protected.remove(from) {
                    state.protected.insert(change.path.clone(), marker);
                }
                continue;
            }
            if let Some(disk) = &change.disk {
                state.accepted.insert(change.path.clone(), disk.clone());
            } else {
                state.accepted.remove(&change.path);
            }
            state.mixed.remove(&change.path);
            state.protected.remove(&change.path);
        }
        self.finish_review(state, moves)
    }

    fn finish_review(&self, state: Baseline, moves: Vec<(String, String)>) -> io::Result<()> {
        // Accepting a change updates the comparison point. Only the explicit
        // archive action should add a whole-workspace history entry.
        if !moves.is_empty() {
            return self.publish_moves(moves.clone(), moves, Some(state));
        }
        self.publish_baseline(&state)
    }

    /// Guard the selected paths and pin their observed objects before reverting.
    /// The caller must verify again immediately before each atomic publication.
    ///
    /// # Errors
    /// A stale token or failed protection archive leaves the workspace untouched.
    pub fn with_restore_guard<T>(
        &self,
        changes: &[ExternalChange],
        apply: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
        let _lock = self.lock()?;
        let state = self.verified(changes)?;
        if changes.iter().any(|c| c.metadata_only || c.protected) {
            return Err(ErrorKind::Unsupported.into());
        }
        // A manifest is only protective if its objects are readable. Check
        // both sides of the entire selection before touching the first file.
        let mut checked = std::collections::BTreeSet::new();
        for hash in changes.iter().flat_map(|c| c.before.iter().chain(&c.after)) {
            if checked.insert(hash) {
                self.text(hash)?;
            }
        }
        let selected: Tree = changes
            .iter()
            .filter_map(|change| {
                let file = state.observed.get(&change.path)?;
                Some((change.path.clone(), file.clone()))
            })
            .collect();
        if !selected.is_empty() {
            self.manifest(&selected, RevisionKind::BeforeRestore, None)?;
        }
        apply()
    }

    /// Called only after successful publication. The disk version loaded by the editor
    /// is the common ancestor, even if the watcher has not delivered the external edit yet.
    ///
    /// # Errors
    /// Returns `WouldBlock` if another writer has already replaced the saved text.
    pub fn saved(&self, file: &Path, prior_disk: Option<&str>, saved: &str) -> io::Result<()> {
        self.saved_with_checkpoint(file, prior_disk, saved, true)
    }

    /// Same as [`Self::saved`], allowing routine automatic saves to update the
    /// authorship baseline without appending a timeline checkpoint on every pause.
    ///
    /// # Errors
    /// Rejects concurrent changes or invalid paths just like [`Self::saved`].
    pub fn saved_with_checkpoint(
        &self,
        file: &Path,
        prior_disk: Option<&str>,
        saved: &str,
        record_checkpoint: bool,
    ) -> io::Result<()> {
        let source =
            prior_disk.map_or(SaveSource::New, |prior| SaveSource::Edited { prior, saved });
        self.publish_save(
            file,
            source,
            &sha256_hex(saved.as_bytes()),
            record_checkpoint,
        )
    }

    /// Checkpoint a streamed UTF-8 save. Reuse the observed prior object when
    /// available, otherwise protect unprojectable local edits from restoration.
    ///
    /// # Errors
    /// Rejects concurrent changes just like [`Self::saved`].
    pub fn saved_whole(&self, file: &Path, prior: Option<&str>, expected: &str) -> io::Result<()> {
        self.saved_whole_with_checkpoint(file, prior, expected, true)
    }

    /// Same as [`Self::saved_whole`], optionally suppressing routine timeline checkpoints.
    ///
    /// # Errors
    /// Rejects concurrent changes just like [`Self::saved_whole`].
    pub fn saved_whole_with_checkpoint(
        &self,
        file: &Path,
        prior: Option<&str>,
        expected: &str,
        record_checkpoint: bool,
    ) -> io::Result<()> {
        self.publish_save(
            file,
            prior.map_or(SaveSource::New, SaveSource::Whole),
            expected,
            record_checkpoint,
        )
    }

    fn publish_save(
        &self,
        file: &Path,
        source: SaveSource<'_>,
        expected: &str,
        record_checkpoint: bool,
    ) -> io::Result<()> {
        let name = self.relative(file).ok_or(ErrorKind::InvalidInput)?;
        if self
            .scope()
            .is_some_and(|mut s| !s.includes(self.workspace(), &name))
        {
            return Ok(());
        }
        let _lock = self.lock()?;
        if !record_checkpoint && !self.tracking() {
            return Ok(());
        }
        let disk = self
            .inspect(&name, None, true)?
            .ok_or(ErrorKind::NotFound)?;
        let hash = disk.hash.as_ref().ok_or(ErrorKind::Unsupported)?;
        if expected != hash {
            return Err(ErrorKind::WouldBlock.into());
        }
        let Some(mut state) = self.baseline()? else {
            if record_checkpoint {
                self.checkpoint(&name, hash, now(), RevisionKind::Save)?;
            }
            return Ok(());
        };
        // Save can beat the watcher. Reconstruct the pre-save candidate from
        // the editor's exact ancestor and verify that the old name disappeared.
        if !state.accepted.contains_key(&name) && !state.renames.contains_key(&name) {
            let prior = match source {
                SaveSource::Edited { prior, .. } => Some(sha256_hex(prior.as_bytes())),
                SaveSource::Whole(hash) => Some(hash.to_owned()),
                SaveSource::New => None,
            };
            if let Some(prior) = prior
                && state
                    .accepted
                    .values()
                    .any(|s| s.hash.as_ref() == Some(&prior))
            {
                state.observed = self.scan(&state.observed)?;
                state
                    .observed
                    .insert(name.clone(), FileState::draft(prior, 0));
                state.pair_renames();
            }
        }
        let owner = state.renames.get(&name).unwrap_or(&name).clone();
        if record_checkpoint {
            self.checkpoint(&owner, hash, now(), RevisionKind::Save)?;
        }
        let base = state.accepted.get(&owner);
        let base_hash = base.and_then(|v| v.hash.as_deref());
        let prior_text;
        let saved_text;
        let source = match source {
            SaveSource::Whole(old) if base_hash != Some(old) && hash != old => {
                prior_text = self.text(old);
                if let Ok(prior) = &prior_text {
                    saved_text = self.text(hash)?;
                    SaveSource::Edited {
                        prior,
                        saved: &saved_text,
                    }
                } else {
                    source
                }
            }
            other => other,
        };

        let accept_all = match source {
            SaveSource::New => base.is_none(),
            SaveSource::Whole(old) => base_hash == Some(old),
            SaveSource::Edited { prior, .. } => {
                base_hash.is_some_and(|h| sha256_hex(prior.as_bytes()) == h)
            }
        };
        if accept_all || base_hash == Some(hash) {
            state.protected.remove(&owner);
            state.mixed.remove(&name);
            state.accepted.insert(owner, disk.clone());
        } else {
            match source {
                SaveSource::Whole(old) if old == hash => {}
                SaveSource::Edited { prior, saved } if prior == saved => {}
                // An externally created empty file still needs a path decision.
                SaveSource::Edited { prior: "", .. } if base.is_none() => {
                    state.protected.insert(owner, ());
                }
                SaveSource::Edited { prior, saved } if base.is_none() || base_hash.is_some() => {
                    let text = base_hash
                        .map(|h| self.text(h))
                        .transpose()?
                        .unwrap_or_default();
                    let projected = project_edit(&text, prior, saved);
                    state.mixed.remove(&name);
                    if let Some(projected) = projected.filter(|t| t.len() <= TEXT_LIMIT) {
                        if projected != saved && projected.len().max(saved.len()) <= INLINE_LIMIT {
                            let pending = line_hunks(&projected, saved)
                                .into_iter()
                                .map(|h| h.new)
                                .collect();
                            state.mixed.insert(name.clone(), pending);
                        }
                        let accepted = FileState::draft(self.put(&projected)?, projected.len());
                        state.accepted.insert(owner, accepted);
                    } else {
                        state.protected.insert(owner, ());
                    }
                }
                _ => {
                    state.protected.insert(owner, ());
                }
            }
        }
        state.observed.insert(name, disk);
        state.pair_renames();
        self.publish_baseline(&state)
    }

    /// Register an exclusive creation performed by Plinth. An already replaced
    /// file stays pending, even if the first notification arrived before this call.
    ///
    /// # Errors
    /// Returns `WouldBlock` when the published bytes no longer match.
    pub fn created(&self, file: &Path, bytes: &[u8]) -> io::Result<()> {
        let name = self.relative(file).ok_or(ErrorKind::InvalidInput)?;
        if self
            .scope()
            .is_some_and(|mut s| !s.includes(self.workspace(), &name))
        {
            return Ok(());
        }
        let _lock = self.lock()?;
        let Some(mut state) = self.baseline()? else {
            return Ok(());
        };
        let disk = self
            .inspect(&name, None, true)?
            .ok_or(ErrorKind::WouldBlock)?;
        if disk.hash.as_ref() != Some(&sha256_hex(bytes)) {
            return Err(ErrorKind::WouldBlock.into());
        }
        state.mixed.remove(&name);
        state.protected.remove(&name);
        state.accepted.insert(name.clone(), disk.clone());
        state.observed.insert(name, disk);
        state.pair_renames();
        self.publish_baseline(&state)
    }

    /// A successful internal deletion also removes a directory's tracked subtree.
    ///
    /// # Errors
    /// Reject a path that has already been recreated.
    pub fn deleted(&self, file: &Path) -> io::Result<()> {
        let name = self.relative(file).ok_or(ErrorKind::InvalidInput)?;
        let _lock = self.lock()?;
        let Some(mut state) = self.baseline()? else {
            return Ok(());
        };
        match self.workspace().join(&name).symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(_) => return Err(ErrorKind::WouldBlock.into()),
        }
        let prefix = format!("{name}/");
        let keep = |p: &str| p != name && !p.starts_with(&prefix);
        state.accepted.retain(|p, _| keep(p));
        state.observed.retain(|p, _| keep(p));
        state.mixed.retain(|p, _| keep(p));
        state.protected.retain(|p, _| keep(p));
        state.pair_renames();
        self.publish_baseline(&state)
    }

    /// Internal moves follow the document, including any outstanding review.
    ///
    /// # Errors
    /// Returns a path or storage error if the move cannot be recorded.
    pub fn relocated(&self, from: &Path, to: &Path) -> io::Result<()> {
        let from = self.relative(from).ok_or(ErrorKind::InvalidInput)?;
        let to = self.relative(to).ok_or(ErrorKind::InvalidInput)?;
        if from == to {
            return Ok(());
        }
        let _lock = self.lock()?;
        let prefix = format!("{from}/");
        let mut transfers = Vec::new();
        for file in entries(&self.dir.join("checkpoints"))? {
            if file.extension().is_some_and(|e| e == "json")
                && let Some(index) = load::<revisions::Checkpoints>(&file)?
                && let Some(new) = moved(&index.path, &from, &prefix, &to)
            {
                transfers.push((index.path, new));
            }
        }
        let mut baseline = self.baseline()?;
        if let Some(state) = &mut baseline {
            relocate(&mut state.accepted, &from, &prefix, &to);
            relocate(&mut state.observed, &from, &prefix, &to);
            relocate(&mut state.mixed, &from, &prefix, &to);
            relocate(&mut state.protected, &from, &prefix, &to);
            relocate(&mut state.renames, &from, &prefix, &to);
            for source in state.renames.values_mut() {
                if let Some(new) = moved(source, &from, &prefix, &to) {
                    *source = new;
                }
            }
            state.pair_renames();
        }
        self.publish_moves(vec![(from, to)], transfers, baseline)
    }
}

pub(super) fn moved(name: &str, from: &str, prefix: &str, to: &str) -> Option<String> {
    if name == from {
        Some(to.to_owned())
    } else {
        name.strip_prefix(prefix)
            .map(|suffix| format!("{to}/{suffix}"))
    }
}

fn relocate<T>(tree: &mut BTreeMap<String, T>, from: &str, prefix: &str, to: &str) {
    let paths: Vec<_> = tree
        .keys()
        .filter_map(|k| Some((k.clone(), moved(k, from, prefix, to)?)))
        .collect();
    for (old, new) in paths {
        if let Some(state) = tree.remove(&old) {
            tree.insert(new, state);
        }
    }
}

// Large files must not allocate a character diff. A single replacement entirely
// in the common prefix or suffix maps exactly, including adjacent insertions.
fn project_edit(base: &str, prior: &str, saved: &str) -> Option<String> {
    if base == prior || base == saved {
        return Some(saved.to_owned());
    }
    if !base.is_empty() && base.len().max(prior.len()).max(saved.len()) <= INLINE_LIMIT {
        return try_advance_review(base, prior, saved);
    }
    let mut start = prior
        .bytes()
        .zip(saved.bytes())
        .take_while(|(x, y)| x == y)
        .count();
    while !prior.is_char_boundary(start) {
        start -= 1;
    }
    let mut tail = prior[start..]
        .bytes()
        .rev()
        .zip(saved[start..].bytes().rev())
        .take_while(|(x, y)| x == y)
        .count();
    while !prior.is_char_boundary(prior.len() - tail) {
        tail -= 1;
    }
    let end = prior.len() - tail;
    let inserted = &saved[start..saved.len() - tail];
    if base.starts_with(&prior[..end]) {
        return Some(format!("{}{inserted}{}", &base[..start], &base[end..]));
    }
    if let Some(prefix) = base.strip_suffix(&prior[start..]) {
        return Some(format!("{prefix}{inserted}{}", &prior[end..]));
    }
    // An external addition has no accepted lines. Keep only the author's
    // isolated insertions, even between two pending paragraphs.
    if base.is_empty() && prior.len().max(saved.len()) <= INLINE_LIMIT {
        let hunks = line_hunks(prior, saved);
        if !hunks.is_empty() && hunks.iter().all(|h| h.old.is_empty()) {
            let new = lines(saved);
            return Some(
                hunks
                    .into_iter()
                    .flat_map(|h| new[h.new].iter().copied())
                    .collect(),
            );
        }
    }
    None
}

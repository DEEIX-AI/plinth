use super::baseline::Baseline;
use super::scan::Tree;
use super::*;

/// Reason for a workspace manifest or single-file checkpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionKind {
    /// First accepted tree.
    Initial,
    /// Completed review or explicit reset.
    Reviewed,
    /// Workspace snapshot with optional note.
    Archive,
    /// First pause after writing.
    Idle,
    /// End of a workspace session.
    Closed,
    /// Mandatory protection of the current draft.
    BeforeRestore,
    /// Successful editor save.
    Save,
    /// Legacy local snapshot.
    Imported,
}

/// One lazy local timeline item.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalRevision {
    /// Unix milliseconds.
    pub timestamp_ms: u64,
    /// Reason for recording.
    pub kind: RevisionKind,
    /// Immutable SHA-256 text object.
    pub hash: String,
    /// Optional archive note.
    pub note: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Manifest {
    #[serde(default)]
    generation: usize,
    // Logical owner -> actual path for a snapshot taken before rename approval.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    aliases: BTreeMap<String, String>,
    pub timestamp_ms: u64,
    pub kind: RevisionKind,
    pub note: Option<String>,
    pub files: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Checkpoints {
    pub path: String,
    pub items: Vec<LocalRevision>,
}

// Manifests stay immutable. A monotonically increasing cursor, independent of
// wall clock ordering, identifies the paths that were live at each snapshot.
#[derive(Default, Serialize, Deserialize)]
struct Moves {
    entries: Vec<(String, String)>,
}

// The durable intent is published before changing any shard. Replaying the same
// final indexes after an interrupted write neither appends moves twice nor
// mistakes a transferred destination for the previous owner.
#[derive(Serialize, Deserialize)]
struct PendingMoves {
    moves: Moves,
    transfers: Vec<(String, Checkpoints)>,
    baseline: Option<Baseline>,
    reviewed: Option<Manifest>,
}

// GC may visit a workspace before it is reopened to replay its journal.
// Pin the intended objects as well as the indexes already on disk.
pub(super) fn pin_pending_moves(dir: &Path, mut retain: impl FnMut(&str)) -> io::Result<bool> {
    let Some(plan) = load::<PendingMoves>(&dir.join("pending-moves.json"))? else {
        return Ok(false);
    };
    for (_, index) in plan.transfers {
        for item in index.items {
            retain(&item.hash);
        }
    }
    if let Some(state) = plan.baseline {
        for hash in state
            .accepted
            .values()
            .chain(state.observed.values())
            .filter_map(|f| f.hash.as_deref())
        {
            retain(hash);
        }
    }
    if let Some(manifest) = plan.reviewed {
        for hash in manifest.files.values() {
            retain(hash);
        }
    }
    Ok(true)
}

impl Moves {
    fn previous_names(&self, name: &str) -> Vec<Option<String>> {
        let mut names = vec![Some(name.to_owned())];
        for (from, to) in self.entries.iter().rev() {
            let older = names.last().and_then(Option::as_deref).and_then(|current| {
                if let Some(old) = baseline::moved(current, to, &format!("{to}/"), from) {
                    Some(old)
                } else if current == from || current.starts_with(&format!("{from}/")) {
                    None // A new owner of the source path cannot inherit this history.
                } else {
                    Some(current.to_owned())
                }
            });
            names.push(older);
        }
        names.reverse();
        names
    }
}

impl Checkpoints {
    // Keep recent edits in full, then one per day for the last month.
    fn thin(&mut self) {
        const DAY: u64 = 86_400_000;
        let mut day = None;
        let mut count = 0;
        let cutoff = now().saturating_sub(30 * DAY);
        self.items.retain(|item| {
            count += 1;
            let bucket = item.timestamp_ms / DAY;
            let distinct = day.replace(bucket) != Some(bucket);
            count <= 50 || item.timestamp_ms >= cutoff && distinct
        });
    }
}

/// Verified pre-write history object and optional raw-encoding copy.
/// Call [`Self::verify`] immediately before atomic publication so tampered or
/// replaced backup files abort the write and preserve the original note.
pub struct PreWriteCopy {
    text: crate::recovery::RecoveryCopy,
    raw: Option<crate::recovery::RecoveryCopy>,
}

impl std::fmt::Debug for PreWriteCopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreWriteCopy")
            .field("text", &self.text.path())
            .field("raw", &self.raw_path())
            .finish()
    }
}

impl PreWriteCopy {
    /// Path to the verified UTF-8 text object in the history store.
    pub fn text_path(&self) -> &Path {
        self.text.path()
    }

    /// Path to the exact original disk bytes when distinct from the UTF-8 object.
    pub fn raw_path(&self) -> Option<&Path> {
        self.raw.as_ref().map(crate::recovery::RecoveryCopy::path)
    }

    /// Re-verify file identity and digest of both the text object and raw original.
    ///
    /// # Errors
    /// Fails if either backup file was modified, unlinked, hard-linked or replaced.
    pub fn verify(&self) -> io::Result<()> {
        self.text.verify()?;
        if let Some(raw) = &self.raw {
            raw.verify()?;
        }
        Ok(())
    }
}

/// A workspace milestone without its (potentially large) object map.
#[derive(Debug, Clone)]
pub struct ArchiveSummary {
    /// Stable manifest key.
    pub timestamp_ms: u64,
    /// Trigger for this milestone.
    pub kind: RevisionKind,
    /// Optional user description.
    pub note: Option<String>,
    /// Number of versioned text files.
    pub count: usize,
    /// First path matching the search, if the description did not match.
    pub matching_path: Option<String>,
}

impl ReviewStore {
    fn moves(&self) -> io::Result<Moves> {
        Ok(load(&self.dir.join("moves.json"))?.unwrap_or_default())
    }

    fn shard(&self, name: &str) -> PathBuf {
        self.dir
            .join("checkpoints")
            .join(format!("{}.json", WorkspaceLayout::doc_id(name)))
    }

    fn checkpoints(&self, name: &str) -> io::Result<Checkpoints> {
        let index = load(&self.shard(name))?.unwrap_or_else(|| Checkpoints {
            path: name.to_owned(),
            items: Vec::new(),
        });
        if index.path != name {
            return Err(invalid("document id collision"));
        }
        Ok(index)
    }

    /// Keep the decoded preimage before an internal bulk edit without accepting
    /// any pending external changes. The caller holds the workspace writer lock.
    ///
    /// # Errors
    /// Returns an error for invalid paths, oversized text or unavailable indexes.
    pub fn before_edit(&self, file: &Path, text: &str) -> io::Result<()> {
        self.before_edit_copy(file, text, None).map(drop)
    }

    /// Record the decoded preimage and optional raw legacy-encoding original,
    /// returning verified [`PreWriteCopy`] handles to recheck right before publish.
    ///
    /// # Errors
    /// Returns an error for invalid paths, oversized payloads, or corrupt objects.
    pub fn before_edit_copy(
        &self,
        file: &Path,
        text: &str,
        raw_original: Option<&[u8]>,
    ) -> io::Result<PreWriteCopy> {
        use crate::recovery::RecoveryCopy;

        let name = self.relative(file).ok_or(ErrorKind::InvalidInput)?;
        let _lock = self.lock()?;
        let owner = self
            .baseline()?
            .and_then(|b| b.renames.get(&name).cloned())
            .unwrap_or(name);
        let hash = self.put_object(text, true)?;
        let text_path = object_path(&self.root, &hash)?;
        let text_copy = RecoveryCopy::capture(&self.root, &text_path, text.as_bytes())?;
        let raw_copy = if let Some(raw) = raw_original.filter(|raw| *raw != text.as_bytes()) {
            if raw.len() > TEXT_LIMIT {
                return Err(ErrorKind::FileTooLarge.into());
            }
            let raw_hash = sha256_hex(raw);
            let raw_path = self
                .root
                .join("originals")
                .join(&raw_hash[..2])
                .join(&raw_hash[2..]);
            if !raw_path.try_exists()? {
                publish(&raw_path, raw)?;
            } else if fs::read(&raw_path)? != raw {
                return Err(invalid("history original checksum mismatch"));
            }
            Some(RecoveryCopy::capture(&self.root, &raw_path, raw)?)
        } else {
            None
        };
        self.checkpoint(&owner, &hash, now(), RevisionKind::Save)?;
        Ok(PreWriteCopy {
            text: text_copy,
            raw: raw_copy,
        })
    }

    pub(super) fn checkpoint(
        &self,
        name: &str,
        hash: &str,
        mut ts: u64,
        kind: RevisionKind,
    ) -> io::Result<()> {
        let mut index = self.checkpoints(name)?;
        if kind == RevisionKind::Save
            && let Some(prev) = index.items.first()
        {
            if prev.hash == hash {
                return Ok(());
            }
            ts = ts.max(prev.timestamp_ms.saturating_add(1));
        }
        let item = LocalRevision {
            timestamp_ms: ts,
            hash: hash.to_owned(),
            kind,
            note: None,
        };
        if !index.items.contains(&item) {
            index.items.insert(0, item);
            index
                .items
                .sort_by_key(|i| std::cmp::Reverse(i.timestamp_ms));
            index.thin();
            write(&self.shard(name), &index)?;
        }
        Ok(())
    }

    pub(super) fn publish_moves(
        &self,
        paths: Vec<(String, String)>,
        transfers: Vec<(String, String)>,
        baseline: Option<Baseline>,
    ) -> io::Result<()> {
        let mut moves = self.moves()?;
        moves.entries.extend(paths);
        let mut indexes = Vec::with_capacity(transfers.len());
        for (from, to) in transfers {
            let mut index = self.checkpoints(&from)?;
            self.checkpoints(&to)?;
            index.path = to;
            indexes.push((from, index));
        }
        let plan = PendingMoves {
            moves,
            transfers: indexes,
            baseline,
            // Older interrupted transactions may carry an automatic archive.
            // Finish those on recovery, but never enqueue one for a new review.
            reviewed: None,
        };
        write(&self.dir.join("pending-moves.json"), &plan)?;
        self.apply_moves(plan)
    }

    pub(super) fn recover_moves(&self) -> io::Result<()> {
        if let Some(plan) = load(&self.dir.join("pending-moves.json"))? {
            self.apply_moves(plan)?;
        }
        Ok(())
    }

    fn apply_moves(&self, plan: PendingMoves) -> io::Result<()> {
        for (from, index) in plan.transfers {
            let target = self.shard(&index.path);
            if target.try_exists()? && self.checkpoints(&index.path)?.items != index.items {
                let archive = self.dir.join("retired");
                directory(&archive)?;
                let id = WorkspaceLayout::doc_id(&index.path);
                let mut stamp = now();
                while archive.join(format!("{id}-{stamp}.json")).try_exists()? {
                    stamp += 1;
                }
                fs::rename(&target, archive.join(format!("{id}-{stamp}.json")))?;
            }
            if !index.items.is_empty() {
                write(&target, &index)?;
            }
            let source = self.shard(&from);
            if source.try_exists()? {
                fs::remove_file(source)?;
            }
        }
        write(&self.dir.join("moves.json"), &plan.moves)?;
        if let Some(manifest) = plan.reviewed {
            self.write_manifest(&manifest)?;
        }
        if let Some(state) = plan.baseline {
            write(&self.dir.join("baseline.json"), &state)?;
        }
        fs::remove_file(self.dir.join("pending-moves.json"))?;
        files::sync_dir(&self.dir);
        Ok(())
    }

    pub(super) fn manifest(
        &self,
        tree: &Tree,
        kind: RevisionKind,
        note: Option<String>,
    ) -> io::Result<()> {
        let m = self.make_manifest(tree, kind, note, self.moves()?.entries.len())?;
        self.write_manifest(&m)
    }

    fn write_manifest(&self, manifest: &Manifest) -> io::Result<()> {
        let file = self
            .dir
            .join("milestones")
            .join(format!("{}.json", manifest.timestamp_ms));
        write(&file, manifest)
    }

    fn make_manifest(
        &self,
        tree: &Tree,
        kind: RevisionKind,
        note: Option<String>,
        generation: usize,
    ) -> io::Result<Manifest> {
        let files = tree
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.hash.clone()?)))
            .collect();
        let mut aliases = BTreeMap::new();
        if !matches!(kind, RevisionKind::Initial | RevisionKind::Reviewed)
            && let Some(state) = self.baseline()?
        {
            for (to, from) in state.renames {
                if tree.contains_key(&to) && !tree.contains_key(&from) {
                    aliases.insert(from, to);
                }
            }
        }
        let dir = self.dir.join("milestones");
        let mut ts = now();
        while dir.join(format!("{ts}.json")).try_exists()? {
            ts += 1;
        }
        Ok(Manifest {
            generation,
            aliases,
            timestamp_ms: ts,
            kind,
            note,
            files,
        })
    }

    /// Protect just the draft about to be replaced, including its unsaved edits.
    ///
    /// # Errors
    /// Fails if the current draft cannot be stored and verified.
    pub fn protect_document(&self, file: &Path, draft: &str) -> io::Result<()> {
        self.archive(None, Some((file, draft)))
    }

    /// Record an immutable workspace manifest. The draft override is mandatory for a
    /// pre-restore archive and deliberately does not change the review baseline.
    ///
    /// # Errors
    /// If any read or write fails, callers must leave the editor untouched.
    pub fn archive(&self, note: Option<String>, draft: Option<(&Path, &str)>) -> io::Result<()> {
        let Some((file, text)) = draft else {
            return self
                .archive_workspace(RevisionKind::Archive, note, &[])
                .map(drop);
        };
        let _lock = self.lock()?;
        let name = self.relative(file).ok_or(ErrorKind::InvalidInput)?;
        if self
            .scope()
            .is_some_and(|mut scope| !scope.includes(self.workspace(), &name))
        {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let mut tree = Tree::new();
        let hash = self.put_object(text, true)?;
        tree.insert(name, scan::FileState::draft(hash, text.len()));
        self.manifest(&tree, RevisionKind::BeforeRestore, note)
    }

    /// Copy legacy snapshots for this exact canonical path. Keep the originals
    /// readable by earlier versions, including after a rollback and another save.
    ///
    /// # Errors
    /// Returns an error if the history store or its index cannot be updated.
    pub fn import_legacy(&self, root: &Path, file: &Path) -> io::Result<usize> {
        let name = self.relative(file).ok_or(ErrorKind::InvalidInput)?;
        let bucket = crate::local_history::snapshot_dir(root, &self.workspace().join(&name));
        if !bucket.try_exists()? || bucket.is_symlink() {
            return Ok(0);
        }
        let _lock = self.lock()?;
        let mut index = self.checkpoints(&name)?;
        let original = index.items.clone();
        for path in entries(&bucket)? {
            if !path.extension().is_some_and(|s| s == "snap") {
                continue;
            }
            let Some(ts) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u64>().ok())
            else {
                continue;
            };
            let Ok(text) = read_text(&path) else { continue };
            let item = LocalRevision {
                timestamp_ms: ts,
                hash: self.put_object(&text, true)?,
                kind: RevisionKind::Imported,
                note: None,
            };
            if !index.items.contains(&item) {
                index.items.push(item);
            }
        }
        index
            .items
            .sort_by_key(|i| std::cmp::Reverse(i.timestamp_ms));
        index.thin();
        if index.items == original {
            return Ok(0);
        }
        let count = index
            .items
            .iter()
            .filter(|item| !original.contains(item))
            .count();
        write(&self.shard(&name), &index)?;
        Ok(count)
    }

    /// Read file versions without consulting Git or modifying the document.
    ///
    /// # Errors
    /// Rejects invalid paths, corrupt indexes and unsupported schemas.
    pub fn revisions(&self, file: &Path) -> io::Result<Vec<LocalRevision>> {
        let name = self.relative(file).ok_or(ErrorKind::InvalidInput)?;
        let _lock = self.read_lock()?;
        let absolute = self.workspace().join(&name);
        let mut items = self.local_revisions(&name)?;
        // Standalone windows used to bind to the immediate parent. Read only
        // already-existing, identity-checked ancestors of this exact file.
        for other in self.ancestors_of(&absolute)? {
            if let Some(key) = other.relative(&absolute) {
                items.extend(other.local_revisions(&key)?);
            }
        }
        items.sort_by_key(|i| std::cmp::Reverse(i.timestamp_ms));
        items.dedup();
        Ok(items)
    }

    fn local_revisions(&self, name: &str) -> io::Result<Vec<LocalRevision>> {
        let pending = self.baseline()?.and_then(|b| b.renames.get(name).cloned());
        let owner = pending.as_deref().unwrap_or(name);
        let names = self.moves()?.previous_names(owner);
        let mut items = self.checkpoints(owner)?.items;
        for path in entries(&self.dir.join("milestones"))? {
            if path.extension().is_some_and(|s| s == "json")
                && let Some(mut m) = load::<Manifest>(&path)?
                && let Some(key) = names
                    .get(m.generation)
                    .ok_or_else(|| invalid("missing document move history"))?
                && let Some(hash) = m.files.remove(m.aliases.get(key).unwrap_or(key))
            {
                items.push(LocalRevision {
                    timestamp_ms: m.timestamp_ms,
                    kind: m.kind,
                    hash,
                    note: m.note,
                });
            }
        }
        Ok(items)
    }
}

impl ReviewStore {
    fn milestones(&self) -> io::Result<Vec<PathBuf>> {
        let mut paths = entries(&self.dir.join("milestones"))?;
        paths.retain(|p| p.extension().is_some_and(|s| s == "json"));
        paths.sort_by_cached_key(|p| {
            std::cmp::Reverse(
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<u64>().ok()),
            )
        });
        Ok(paths)
    }

    /// Save the tracked workspace with any open drafts overlaid. Never advance
    /// either the accepted or observed tree. Repeated idle/exit events without
    /// content changes should not add milestones.
    ///
    /// # Errors
    /// Fails for an untracked workspace, invalid drafts or unavailable storage.
    pub fn archive_workspace(
        &self,
        kind: RevisionKind,
        note: Option<String>,
        drafts: &[(PathBuf, String)],
    ) -> io::Result<bool> {
        if !matches!(
            kind,
            RevisionKind::Archive | RevisionKind::Idle | RevisionKind::Closed
        ) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let _lock = self.lock()?;
        let state = self.baseline()?.ok_or(ErrorKind::NotFound)?;
        // An explicit archive may race ahead of the watcher. An external tool
        // can preserve both length and mtime while replacing the contents.
        let mut tree = if kind == RevisionKind::Archive {
            self.scan(&Tree::new())?
        } else {
            self.scan(&state.observed)?
        };
        for (path, text) in drafts {
            let name = self.relative(path).ok_or(ErrorKind::InvalidInput)?;
            tree.insert(name, scan::FileState::draft(self.put(text)?, text.len()));
        }
        let m = self.make_manifest(&tree, kind, note, self.moves()?.entries.len())?;
        if kind != RevisionKind::Archive
            && let Some(last) = self.milestones()?.first()
            && let Some(prev) = load::<Manifest>(last)?
            && prev.files == m.files
            && prev.generation == m.generation
            && prev.aliases == m.aliases
        {
            return Ok(false);
        }
        self.write_manifest(&m)?;
        Ok(true)
    }

    /// Search descriptions and historical paths without opening any text objects.
    ///
    /// # Errors
    /// Returns I/O or index errors.
    pub fn archives(&self, query: &str) -> io::Result<Vec<ArchiveSummary>> {
        let _lock = self.read_lock()?;
        let query = query.trim().to_lowercase();
        let mut result = Vec::new();
        for path in self.milestones()? {
            let Some(m) = load::<Manifest>(&path)? else {
                continue;
            };
            let mut matching_path = None;
            if !query.is_empty()
                && !m
                    .note
                    .as_ref()
                    .is_some_and(|n| n.to_lowercase().contains(&query))
            {
                let Some(name) = m
                    .files
                    .keys()
                    .find(|name| name.to_lowercase().contains(&query))
                else {
                    continue;
                };
                matching_path = Some(name.clone());
            }
            result.push(ArchiveSummary {
                timestamp_ms: m.timestamp_ms,
                kind: m.kind,
                note: m.note,
                count: m.files.len(),
                matching_path,
            });
        }
        Ok(result)
    }

    /// Paths and immutable object references for a single selected milestone.
    ///
    /// # Errors
    /// Missing or malformed manifests are rejected.
    pub fn archive_files(&self, timestamp_ms: u64) -> io::Result<Vec<(String, String)>> {
        let _lock = self.read_lock()?;
        let path = self
            .dir
            .join("milestones")
            .join(format!("{timestamp_ms}.json"));
        let m = load::<Manifest>(&path)?.ok_or(ErrorKind::NotFound)?;
        if m.timestamp_ms != timestamp_ms {
            return Err(invalid("manifest timestamp mismatch"));
        }
        Ok(m.files
            .into_iter()
            .filter(|(key, _)| {
                self.layout.normalize_relative(Path::new(key)).as_ref() == Some(key)
                    && !key.split('/').any(scan::excluded)
            })
            .collect())
    }
}

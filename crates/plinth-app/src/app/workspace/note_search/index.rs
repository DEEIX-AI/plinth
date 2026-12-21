//! Workers build immutable snapshots. Ordinary file notifications touch only
//! the named files. A directory or ignore-rule change requires a new enumeration.
use super::*;
use std::fs::{self, File};
use std::io::Read;
use std::path::Component;
use store::Store;

pub(super) struct Record {
    pub(super) heading: String,
    pub(super) aliases: String,
    pub(super) preview: String,
    pub(super) intro: String,
    pub(super) chars: usize,
    pub(super) grams: Vec<u8>,
    pub(super) bytes: usize,
    pub(super) partial: bool,
}

struct Source {
    file: File,
    stamp: String,
    size: u64,
}

#[allow(
    clippy::disallowed_methods,
    reason = "local, read-only notebook scan with placeholder and link checks"
)]
impl Source {
    fn open(path: &Path) -> Option<Self> {
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.is_file() || crate::system::is_dataless(&meta) {
            return None;
        }
        let mut opts = File::options();
        opts.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        // Check read access even on a cache hit.
        let file = opts.open(path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || crate::system::is_dataless(&meta) {
            return None;
        }
        Some(Self {
            stamp: stamp(&meta)?,
            size: meta.len(),
            file,
        })
    }

    fn read<T>(mut self, path: &Path, consume: impl FnOnce(&str) -> T) -> Option<T> {
        #[cfg(test)]
        READS.with(|n| n.set(n.get() + 1));
        let mut bytes = Vec::new();
        (&mut self.file)
            .take(PER_NOTE)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 != self.size.min(PER_NOTE)
            || stamp(&self.file.metadata().ok()?)? != self.stamp
            || stamp(&fs::symlink_metadata(path).ok()?)? != self.stamp
        {
            return None;
        }
        let partial = self.size > PER_NOTE;
        Some(consume(&plinth_editor::encoding::decode_prefix(
            &bytes, partial,
        )))
    }

    fn index(self, path: &Path) -> Option<(Record, SearchNote)> {
        let partial = self.size > PER_NOTE;
        self.read(path, |text| {
            let plain = plinth_preview::markdown::search_text(text);
            let mut content = SearchNote::default();
            content.set_text(plain.text);
            let record = Record {
                heading: prefix(&plain.heading, 1024),
                aliases: plinth_preview::markdown::properties::search_aliases(text),
                preview: prefix(text, 512),
                intro: prefix(content.original(), 1024),
                chars: content.original().chars().count(),
                grams: grams::signature(&content.body),
                bytes: content.original().len(),
                partial,
            };
            (record, content)
        })
    }
}

fn stamp(meta: &fs::Metadata) -> Option<String> {
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(format!(
            "{}:{}:{}:{}:{}:{}:{}",
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
            meta.ctime(),
            meta.ctime_nsec()
        ))
    }
    #[cfg(not(unix))]
    {
        Some(format!(
            "{}:{:?}:{:?}",
            meta.len(),
            meta.created().ok(),
            meta.modified().ok()?
        ))
    }
}

fn prefix(s: &str, max: usize) -> String {
    s.get(..max)
        .unwrap_or_else(|| {
            let mut end = max.min(s.len());
            while !s.is_char_boundary(end) {
                end -= 1;
            }
            &s[..end]
        })
        .to_owned()
}

impl SearchNote {
    pub(super) fn set_text(&mut self, visible: String) {
        self.body = visible.to_lowercase();
        self.original = (self.body != visible).then_some(visible);
    }

    /// Keep only the matching passage alive after a worker releases a large
    /// article. Preserve the absolute offset for ranking, localize it for UI.
    pub(in crate::app::workspace) fn window(&self, at: usize) -> (usize, Box<Self>) {
        let start = self.body[..at]
            .char_indices()
            .rev()
            .nth(128)
            .map_or(0, |(n, _)| n);
        let end = self.body[at..]
            .char_indices()
            .nth(512)
            .map_or(self.body.len(), |(n, _)| at + n);
        let part = &self.body[start..end];
        let original = self
            .original
            .as_ref()
            .and_then(|s| s.get(start..end))
            .filter(|s| s.to_lowercase() == part)
            .map(str::to_owned);
        let window = Self {
            title: self.title.clone(),
            heading: self.heading.clone(),
            body: part.to_owned(),
            original,
            ..Default::default()
        };
        (start, Box::new(window))
    }
}

impl NoteIndex {
    fn remove(&mut self, path: &Path) {
        if let Some(i) = self.by_path.remove(path) {
            self.grams.swap_remove(i, self.notes.len() - 1);
            let old = self.notes.swap_remove(i);
            self.resident -= old.cost();
            if let Some(moved) = self.notes.get(i) {
                self.by_path.insert(moved.path.clone(), i);
            }
        }
    }

    fn upsert(&mut self, db: &Store, path: &Path, root: usize, force: bool) {
        // A forced refresh can have the same filesystem stamp (coarse clocks).
        // Never let it share a full-body cache key with the previous snapshot.
        static REVISION: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        let slot = self.by_path.get(path).copied();
        let source = Source::open(path);
        let mut note = SearchNote {
            revision: REVISION.fetch_add(1, Ordering::Relaxed),
            path: path.to_owned(),
            title: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            folder: note_folder_label(
                root,
                &self.folders[root],
                path.parent().unwrap_or(&self.folders[root]),
            ),
            ..Default::default()
        };
        note.title_key = note.title.to_lowercase();
        if let Some(i) = slot {
            self.resident -= self.notes[i].cost();
        }
        let bits;
        let record = source.and_then(|s| {
            note.stamp = s.stamp.clone();
            if !force && let Some(r) = db.get(path, &note.stamp) {
                return Some(r);
            }
            let (r, content) = s.index(path)?;
            db.put(path, &note.stamp, &r, &content);
            Some(r)
        });
        if let Some(r) = record {
            note.chars = r.chars;
            note.heading = r.heading;
            note.aliases = r.aliases;
            note.preview = r.preview;
            bits = r.grams;
            note.partial = r.partial;
            note.cold = r.intro.len() != r.bytes;
            note.set_text(r.intro);
        } else {
            // Keep a title for a placeholder, but never use old text for it.
            note.partial = true;
            bits = vec![0; grams::BYTES];
            db.forget(path);
        }
        self.resident += note.cost();
        let i = slot.unwrap_or(self.notes.len());
        self.grams.set(i, &bits, slot.is_some());
        if slot.is_some() {
            self.notes[i] = Arc::new(note);
        } else {
            self.by_path.insert(path.to_owned(), i);
            self.notes.push(Arc::new(note));
        }
    }

    pub(in crate::app::workspace) fn reader(&self) -> Reader<'_> {
        Reader {
            index: self,
            db: None,
            filters: HashMap::new(),
            cancel: None,
            seen_bytes: 0,
        }
    }
}

type Filter = Box<dyn FnMut(&Path, bool) -> bool>;

/// One lazy connection and one ignore matcher per root for this query only.
pub(in crate::app::workspace) struct Reader<'a> {
    index: &'a NoteIndex,
    db: Option<Store>,
    filters: HashMap<usize, Filter>,
    cancel: Option<&'a AtomicBool>,
    seen_bytes: usize,
}

impl<'a> Reader<'a> {
    pub(in crate::app::workspace) fn cancellable(mut self, cancel: &'a AtomicBool) -> Self {
        self.cancel = Some(cancel);
        self
    }

    pub(in crate::app::workspace) fn expand(
        &mut self,
        note: &SearchNote,
    ) -> Option<Arc<SearchNote>> {
        let active = || (!self.cancel.is_some_and(|c| c.load(Ordering::Relaxed))).then_some(());
        active()?;
        if let Ok(mut bodies) = self.index.bodies.lock()
            && let Some(hit) = bodies.get(note.revision)
        {
            self.seen_bytes = self.seen_bytes.saturating_add(cache::Bodies::charge(&hit));
            return Some(hit);
        }
        let db = self
            .db
            .get_or_insert_with(|| Store::open(&self.index.folders, false));
        let mut loaded = db.content(&note.path, &note.stamp).or_else(|| {
            // The cache can be evicted or unwritable. Only read the same source
            // revision, inside the original workspace, without traversing links.
            active()?;
            let (root, rel) = relative(&self.index.folders, &note.path)?;
            let folder = &self.index.folders[root];
            let include = self.filters.entry(root).or_insert_with(|| {
                Box::new(plinth_editor::search_filter(folder, &self.index.excludes))
            });
            if !allowed(folder, rel, include) {
                return None;
            }
            let source = Source::open(&note.path)?;
            if source.stamp != note.stamp {
                return None;
            }
            // Verification never creates an index record or writes a cache row.
            active()?;
            source.read(&note.path, |text| {
                active()?;
                let mut content = SearchNote::default();
                content.set_text(plinth_preview::markdown::search_text(text).text);
                Some(content)
            })?
        })?;
        active()?;
        loaded.title = note.title.clone();
        loaded.heading = note.heading.clone();
        loaded.title_key = note.title_key.clone();
        let loaded = Arc::new(loaded);
        if let Ok(mut bodies) = self.index.bodies.lock() {
            let first = self.seen_bytes == 0;
            self.seen_bytes = self
                .seen_bytes
                .saturating_add(cache::Bodies::charge(&loaded));
            if first || self.seen_bytes <= bodies.admission_limit() {
                bodies.insert(note.revision, Arc::clone(&loaded));
            }
        }
        Some(loaded)
    }
}

fn relative<'a>(roots: &[PathBuf], path: &'a Path) -> Option<(usize, &'a Path)> {
    roots
        .iter()
        .enumerate()
        .find_map(|(i, root)| Some((i, path.strip_prefix(root).ok()?)))
}

#[allow(
    clippy::disallowed_methods,
    reason = "do not traverse symlinked parents of watcher paths"
)]
fn allowed(root: &Path, rel: &Path, include: &mut impl FnMut(&Path, bool) -> bool) -> bool {
    if !plinth_preview::markdown::is_markdown(rel) {
        return false;
    }
    let mut current = PathBuf::new();
    for component in rel.components() {
        let Component::Normal(name) = component else {
            return false;
        };
        if name.to_string_lossy().starts_with('.') {
            return false;
        }
        current.push(name);
        let dir = current != rel;
        if !include(&current, dir) {
            return false;
        }
        if dir && !fs::symlink_metadata(root.join(&current)).is_ok_and(|meta| meta.is_dir()) {
            return false;
        }
    }
    true
}

#[cfg(test)]
pub(super) fn build(
    folders: &[PathBuf],
    excludes: &[String],
    previous: Option<&NoteIndex>,
    changes: &HashSet<PathBuf>,
) -> NoteIndex {
    scan(
        folders,
        excludes,
        previous,
        changes,
        &AtomicBool::new(false),
    )
    .unwrap()
}

#[allow(
    clippy::disallowed_methods,
    reason = "check incremental watcher paths on the indexing worker"
)]
pub(super) fn scan(
    folders: &[PathBuf],
    excludes: &[String],
    previous: Option<&NoteIndex>,
    changes: &HashSet<PathBuf>,
    cancel: &AtomicBool,
) -> Option<NoteIndex> {
    let active = || (!cancel.load(Ordering::Relaxed)).then_some(());
    active()?;
    let db = Store::open(folders, true);
    if let Some(old) =
        previous.filter(|idx| idx.folders == folders && idx.excludes == excludes && !idx.incomplete)
    {
        let mut jobs = Vec::new();
        let mut enumerate = false;
        for path in changes {
            active()?;
            let Some((i, rel)) = relative(folders, path) else {
                continue;
            };
            let markdown = plinth_preview::markdown::is_markdown(rel);
            let was_dir = old.directories.contains(path);
            if rel.as_os_str().is_empty()
                || matches!(
                    rel.file_name().and_then(|s| s.to_str()),
                    Some(".ignore" | ".gitignore")
                )
                || was_dir
                || fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
            {
                enumerate = true;
                break;
            }
            // Temporary save files, icons and other unrelated file changes
            // must not turn a single-note edit into a library scan.
            if markdown {
                jobs.push((i, rel, path));
            }
        }
        if !enumerate && old.notes.len() + jobs.len() <= NOTE_LIMIT {
            let mut out = old.clone();
            let mut filters: Vec<_> = folders
                .iter()
                .map(|r| plinth_editor::search_filter(r, excludes))
                .collect();
            for (i, rel, path) in jobs {
                active()?;
                if allowed(&folders[i], rel, &mut filters[i])
                    && fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
                {
                    out.upsert(&db, path, i, true);
                } else {
                    out.remove(path);
                    db.forget(path);
                }
            }
            out.limited = out.notes.iter().any(|n| n.partial);
            active()?;
            out.balance_cache();
            db.finish(&out, false);
            return Some(out);
        }
    }
    let mut out = NoteIndex {
        folders: folders.to_vec(),
        excludes: excludes.to_vec(),
        ..Default::default()
    };
    let mut directories = 0;
    'roots: for (i, root) in folders.iter().enumerate() {
        let mut include = plinth_editor::search_filter(root, excludes);
        let mut pending = VecDeque::from([root.clone()]);
        while let Some(dir) = pending.pop_front() {
            active()?;
            directories += 1;
            if directories > DIRECTORY_LIMIT {
                out.incomplete = true;
                break 'roots;
            }
            let Ok(entries) = super::super::notes::entries(&dir) else {
                out.incomplete = true;
                continue;
            };
            for entry in entries {
                active()?;
                let directory = entry.kind == plinth_editor::EntryKind::Dir;
                let Ok(rel) = entry.path.strip_prefix(root) else {
                    continue;
                };
                if !include(rel, directory) {
                    continue;
                }
                if directory {
                    out.directories.insert(entry.path.clone());
                    pending.push_back(entry.path);
                    continue;
                }
                if out.notes.len() >= NOTE_LIMIT {
                    out.incomplete = true;
                    break 'roots;
                }
                if !out.by_path.contains_key(&entry.path) {
                    out.upsert(&db, &entry.path, i, changes.contains(&entry.path));
                }
            }
        }
    }
    out.limited = out.incomplete || out.notes.iter().any(|n| n.partial);
    active()?;
    out.balance_cache();
    db.finish(&out, !out.incomplete);
    Some(out)
}

#[cfg(test)]
thread_local! {
    static READS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[allow(
    clippy::disallowed_methods,
    reason = "isolated temporary test notebook and cache"
)]
mod tests {
    use super::*;
    #[test]
    fn reopening_reuses_records_and_rechecks_versions_and_excludes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let one = root.join("first.md");
        let two = root.join("second.md");
        fs::write(&one, "first version").unwrap();
        fs::write(&two, "second version").unwrap();
        READS.with(|n| n.set(0));
        let old = index_notes(root, &[]);
        assert_eq!(READS.with(|n| n.get()), 2);
        let reopened = index_notes(root, &[]);
        assert_eq!(
            READS.with(|n| n.get()),
            2,
            "warm open must not parse unchanged files"
        );
        assert_eq!(
            reopened.note(&one).unwrap().body,
            old.note(&one).unwrap().body
        );
        let original_stamp = old.note(&two).unwrap().stamp.clone();
        fs::write(&one, "third version!").unwrap();
        let fresh = index_notes(root, &["second.md".into()]);
        assert_eq!(READS.with(|n| n.get()), 3);
        assert_eq!(fresh.note(&one).unwrap().body, "third version!\n");
        assert!(fresh.note(&two).is_none());
        let persisted = Store::open(&fresh.folders, false);
        assert!(persisted.get(&two, &original_stamp).is_none());
        assert!(persisted.content(&two, &original_stamp).is_none());
        assert_eq!(fs::read_to_string(two).unwrap(), "second version");
    }

    #[test]
    fn warm_headers_load_bodies_once_and_edits_do_not_reuse_old_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        let write = |suffix| fs::write(&path, format!("{} {suffix}", "文".repeat(5000))).unwrap();
        write("Needle");
        let first = index_notes(dir.path(), &[]);
        let warm = index_notes(dir.path(), &[]);
        let note = warm.note(&path).unwrap();
        assert!(note.cold && !note.body.contains("needle"));
        assert_eq!(note.body, first.note(&path).unwrap().body);
        assert!(note.preview.len() <= 512);
        let old = warm.reader().expand(note).unwrap();
        assert!(old.original().contains("Needle"));
        assert!(Arc::ptr_eq(&old, &warm.reader().expand(note).unwrap()));
        write("Changed");
        let updated = build(
            &warm.folders,
            &[],
            Some(&warm),
            &HashSet::from([path.clone()]),
        );
        let new = updated
            .reader()
            .expand(updated.note(&path).unwrap())
            .unwrap();
        assert!(new.body.contains("changed"));
        assert!(!new.body.contains("needle"));
        assert!(warm.reader().expand(note).unwrap().body.contains("needle"));
        let reopened = index_notes(dir.path(), &[]);
        assert!(
            reopened
                .reader()
                .expand(reopened.note(&path).unwrap())
                .unwrap()
                .original()
                .contains("Changed")
        );
    }

    #[test]
    fn missing_cache_falls_back_to_same_source_revision() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.md");
        fs::write(&path, format!("{}\nLate **passage**", "文".repeat(1000))).unwrap();
        let mut idx = NoteIndex {
            folders: vec![dir.path().to_owned()],
            ..Default::default()
        };
        let db = Store::open(&idx.folders, true);
        idx.upsert(&db, &path, 0, false);
        db.finish(&idx, true);
        let note = idx.note(&path).unwrap();
        assert!(note.cold && !note.body.contains("late"));
        let count = READS.with(|n| n.get());
        let cancelled = std::sync::atomic::AtomicBool::new(false);
        assert_eq!(idx.notebook_hits("late passage", Some(&cancelled)), [0]);
        assert_eq!(READS.with(|n| n.get()), count);
        let db = Store::open(&idx.folders, true);
        db.forget(&path);
        db.finish(&idx, false);
        assert!(
            idx.reader()
                .expand(note)
                .unwrap()
                .body
                .contains("late passage")
        );
        fs::write(&path, "unexpected replacement").unwrap();
        assert!(idx.reader().expand(note).is_none());
    }

    #[test]
    fn folder_rename_and_ignore_changes_invalidate_old_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let folder = root.join("drafts");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("chapter.md"), "chapter").unwrap();
        let idx = index_notes(root, &[]);
        let next = root.join("published");
        fs::rename(&folder, &next).unwrap();
        let moved = build(
            &idx.folders,
            &[],
            Some(&idx),
            &HashSet::from([folder.clone(), next.clone()]),
        );
        assert!(moved.note(&folder.join("chapter.md")).is_none());
        assert!(moved.note(&next.join("chapter.md")).is_some());
        let ignore = root.join(".gitignore");
        fs::write(&ignore, "published/\n").unwrap();
        let ignored = build(&idx.folders, &[], Some(&moved), &HashSet::from([ignore]));
        assert!(ignored.notes.is_empty());
    }

    #[test]
    fn aliases_survive_reopening_and_are_replaced_on_update() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(
            &path,
            format!(
                "---\ndescription: {}\naliases: [Orchard, 花园]\n---\n# Garden",
                "x".repeat(600)
            ),
        )
        .unwrap();
        let idx = index_notes(dir.path(), &[]);
        let reads = READS.with(|n| n.get());
        let warm = index_notes(dir.path(), &[]);
        assert_eq!(warm.note(&path).unwrap().aliases, "Orchard\n花园");
        assert_eq!(READS.with(|n| n.get()), reads);
        fs::write(&path, "# Only heading").unwrap();
        let changed = build(
            &idx.folders,
            &[],
            Some(&warm),
            &HashSet::from([path.clone()]),
        );
        assert!(changed.note(&path).unwrap().aliases.is_empty());
        assert_eq!(warm.note(&path).unwrap().aliases, "Orchard\n花园");
        assert!(
            index_notes(dir.path(), &[])
                .note(&path)
                .unwrap()
                .aliases
                .is_empty()
        );
    }
}

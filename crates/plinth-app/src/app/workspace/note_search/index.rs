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

// A pre-folding signature can exclude real width/quote matches. Refresh
// those records in place on the first scan after the change.
fn stamp(meta: &fs::Metadata) -> Option<String> {
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(format!(
            "f1:{}:{}:{}:{}:{}:{}:{}",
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
            "f1:{}:{:?}:{:?}",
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

// Keep the standard Unicode conversion for mixed paragraphs. A non-ASCII
// heading shouldn't put a long ASCII paragraph on the Unicode slow path.
// Newlines break the context for Greek final sigma, unlike arbitrary offsets.
fn fold_body(text: &str) -> String {
    if text.len() < 1024 || text.is_ascii() {
        return text.to_lowercase();
    }
    let mut folded = String::new();
    let mut start = 0;
    let mut end = 0;
    for line in text.split_inclusive('\n') {
        end += line.len();
        if line.len() < 256 || !line.is_ascii() {
            continue;
        }
        if start == 0 {
            folded.reserve(text.len());
        }
        folded.push_str(&text[start..end - line.len()].to_lowercase());
        let at = folded.len();
        folded.push_str(line);
        folded[at..].make_ascii_lowercase();
        start = end;
    }
    if start == 0 {
        return text.to_lowercase();
    }
    folded.push_str(&text[start..].to_lowercase());
    folded
}

impl SearchNote {
    pub(super) fn set_text(&mut self, visible: String) {
        if visible.is_ascii() && !visible.bytes().any(|b| b.is_ascii_uppercase()) {
            self.body = visible;
            self.original = None;
        } else {
            self.body = fold_body(&visible);
            self.original = (self.body != visible).then_some(visible);
        }
    }

    fn cached((visible, needs_fold): (String, bool)) -> Self {
        let mut content = Self::default();
        if needs_fold {
            content.set_text(visible);
        } else {
            content.body = visible;
        }
        content
    }

    fn for_article(mut self, note: &Self) -> Arc<Self> {
        self.title.clone_from(&note.title);
        self.heading.clone_from(&note.heading);
        Arc::new(self)
    }

    #[cfg(test)]
    pub(in crate::app) fn take_window_count() -> usize {
        WINDOWS.replace(0)
    }

    /// Keep only the matching passage alive after a worker releases a large
    /// article. Preserve the absolute offset for ranking, localize it for UI.
    pub(in crate::app::workspace) fn window(&self, at: usize) -> (usize, Arc<Self>) {
        #[cfg(test)]
        WINDOWS.set(WINDOWS.get() + 1);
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
        (start, Arc::new(window))
    }
}

impl NoteIndex {
    fn remove(&mut self, path: &Path) {
        if let Some(i) = Arc::make_mut(&mut self.by_path).remove(path) {
            self.grams.swap_remove(i, self.notes.len() - 1);
            let old = self.notes.swap_remove(i);
            self.snippet_bytes -= old.snippet_bytes();
            self.partial_notes -= usize::from(old.partial);
            if let Some(moved) = self.notes.get(i) {
                Arc::make_mut(&mut self.by_path).insert(moved.path.clone(), i);
            }
        }
    }

    fn upsert(
        &mut self,
        db: &Store,
        path: &Path,
        root: usize,
        force: bool,
        page: Option<&mut cache::Bodies>,
    ) {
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
            self.snippet_bytes -= self.notes[i].snippet_bytes();
            self.partial_notes -= usize::from(self.notes[i].partial);
        }
        let bits;
        let mut prepared = None;
        let record = source.and_then(|s| {
            // Long Markdown URLs and image paths don't consume passage space.
            // Apply the same visible-byte limit on cold and cached records.
            let keep = |r: &Record| {
                page.is_some() && r.intro.len() < r.bytes && r.bytes <= Reader::MAX_BATCH_ENTRY
            };
            note.stamp = s.stamp.clone();
            if !force && let Some(r) = db.get(path, &note.stamp) {
                if keep(&r) {
                    prepared = db.content(path, &note.stamp).map(SearchNote::cached);
                }
                return Some(r);
            }
            let (r, content) = s.index(path)?;
            db.put(path, &note.stamp, &r, &content);
            if keep(&r) {
                // Markdown rendering can leave room for another full line in
                // each String. Only retain actual text in the bounded page.
                let mut content = content;
                content.body.shrink_to_fit();
                if let Some(original) = &mut content.original {
                    original.shrink_to_fit();
                }
                prepared = Some(content);
            }
            Some(r)
        });
        if let Some(r) = record {
            note.chars = r.chars;
            note.heading = r.heading;
            note.aliases = r.aliases;
            note.admit(r.intro, r.preview, r.bytes, self.snippet_bytes);
            if let (Some(page), Some(body)) = (page, prepared) {
                page.keep_for_page(note.revision, body.for_article(&note));
            }
            bits = r.grams;
            note.partial = r.partial;
        } else {
            // Keep a title for a placeholder, but never use old text for it.
            note.partial = true;
            bits = vec![0; grams::BYTES];
            db.forget(path);
        }
        // Built once per revision, including when opening a warm v2 cache.
        note.title_letters = plinth_editor::QuickLetters::new(&note.title);
        note.heading_letters = plinth_editor::QuickLetters::new(&note.heading);
        note.alias_letters = plinth_editor::QuickLetters::new(&note.aliases);
        self.snippet_bytes += note.snippet_bytes();
        self.partial_notes += usize::from(note.partial);
        let i = slot.unwrap_or(self.notes.len());
        self.grams.set(i, &bits, slot.is_some());
        if slot.is_some() {
            self.notes[i] = Arc::new(note);
        } else {
            Arc::make_mut(&mut self.by_path).insert(path.to_owned(), i);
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
            batch: HashMap::new(),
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
    batch: HashMap<usize, (String, bool)>,
}

impl<'a> Reader<'a> {
    pub(in crate::app::workspace) const BATCH: usize = 24;
    pub(super) const MAX_BATCH_ENTRY: usize = 32 * 1024;

    // Only fetch cold, eligible misses. Keep at most 768 KiB of visible text
    // per worker and fold each row on demand, outside the SQLite read lock.
    pub(in crate::app::workspace) fn prefetch(&mut self, ids: impl Iterator<Item = usize>) {
        if self.index.coverage == Coverage::Building {
            return;
        }
        self.batch.clear();
        let mut notes: Vec<_> = ids
            .take(Self::BATCH)
            .map(|i| &*self.index.notes[i])
            .filter(|n| n.cold && n.chars <= Self::MAX_BATCH_ENTRY)
            .collect();
        if notes.len() < 2 {
            return;
        }
        if let Ok(bodies) = self.index.bodies.lock() {
            notes.retain(|n| !bodies.contains(n.revision));
        }
        if notes.len() < 2 || self.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return;
        }
        let db = self
            .db
            .get_or_insert_with(|| Store::open(&self.index.folders, false));
        // Each missing or invalid row still follows the single-note fallback.
        let _ = db.prefetch(&notes, &mut self.batch, self.cancel);
    }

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
        // The first page is memory-only. Never contend with its writer or
        // re-open sources for each keystroke.
        if self.index.coverage == Coverage::Building {
            return None;
        }
        let db = self
            .db
            .get_or_insert_with(|| Store::open(&self.index.folders, false));
        let loaded = self
            .batch
            .remove(&note.revision)
            .or_else(|| db.content(&note.path, &note.stamp))
            .map(SearchNote::cached)
            .or_else(|| {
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
        let loaded = loaded.for_article(note);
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
        NOTE_LIMIT,
        &AtomicBool::new(false),
        None,
    )
    .unwrap()
}

const PAGE_SIZE: usize = 64;

/// File IDs only suggest a read order. The scan rechecks each path before
/// opening it, then skips it during ordinary enumeration.
pub(super) struct FirstPage<'a> {
    pub files: &'a plinth_editor::FileIndex,
    pub preferred: &'a [usize],
    pub folder: Option<&'a str>,
    pub publish: &'a mut dyn FnMut(NoteIndex),
}

impl FirstPage<'_> {
    fn paths<'a>(&'a self, cancel: &'a AtomicBool) -> impl Iterator<Item = PathBuf> + 'a {
        let files = self.files;
        let range = self
            .folder
            .map_or_else(|| 0..files.len(), |dir| files.folder_range(dir));
        let mut seen = HashSet::new();
        let mut dirs = HashSet::new();
        // Give each directory a turn before filling from a dense one. Only
        // repeat the range for an explicit scope. Otherwise the normal scan
        // already fills any remaining slots in workspace order.
        let preferred = self.preferred.iter().copied();
        let representatives = range.clone().map(|id| (id, true));
        let scoped = self.folder.into_iter().flat_map(move |_| range.clone());
        preferred
            .map(|id| (id, false))
            .chain(representatives)
            .chain(scoped.map(|id| (id, false)))
            .take_while(move |_| !cancel.load(Ordering::Relaxed))
            .filter_map(move |(id, one_per_dir)| {
                let file = files.file(id)?;
                if !plinth_preview::markdown::is_markdown(Path::new(file.name))
                    || !files.is_allowed(id)
                    || self
                        .folder
                        .is_some_and(|dir| !Path::new(file.path).starts_with(dir))
                {
                    return None;
                }
                let folder = file.path.rsplit_once('/').map(|(dir, _)| dir);
                if (!dirs.insert(folder) && one_per_dir) || !seen.insert(id) {
                    return None;
                }
                files.absolute(id)
            })
    }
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
    note_limit: usize,
    cancel: &AtomicBool,
    mut first_page: Option<FirstPage<'_>>,
) -> Option<NoteIndex> {
    let active = || (!cancel.load(Ordering::Relaxed)).then_some(());
    active()?;
    let db = Store::open(folders, true);
    if let Some(old) = previous.filter(|idx| {
        idx.folders == folders
            && idx.excludes == excludes
            && matches!(idx.coverage, Coverage::Complete | Coverage::NoteLimit)
            && (idx.coverage != Coverage::NoteLimit || idx.notes.len() == note_limit)
    }) {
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
        if !enumerate {
            let mut out = old.clone();
            let mut filters: Vec<_> = folders
                .iter()
                .map(|r| plinth_editor::search_filter(r, excludes))
                .collect();
            // Apply removals first. Only new, eligible files consume a slot,
            // even for a rename in a library exactly at capacity.
            let mut writes = Vec::new();
            for (i, rel, path) in jobs {
                active()?;
                let eligible = allowed(&folders[i], rel, &mut filters[i])
                    && fs::symlink_metadata(path).is_ok_and(|m| m.is_file());
                // A truncated scan can reuse its known subset for content edits
                // only. Even deleting an omitted file can clear the warning.
                if old.coverage == Coverage::NoteLimit
                    && (!eligible || !old.by_path.contains_key(path))
                {
                    enumerate = true;
                    break;
                }
                if eligible {
                    writes.push((i, path));
                } else {
                    out.remove(path);
                    db.forget(path);
                }
            }
            let additions = writes
                .iter()
                .filter(|(_, path)| !out.by_path.contains_key(*path))
                .count();
            if !enumerate && out.notes.len() + additions <= note_limit {
                for (i, path) in writes {
                    active()?;
                    out.upsert(&db, path, i, true, None);
                }
                active()?;
                out.bodies = old.fork_bodies(changes);
                out.balance_cache();
                db.finish(&out, false);
                return Some(out);
            }
        }
    }
    let mut out = NoteIndex {
        folders: folders.to_vec(),
        excludes: excludes.to_vec(),
        ..Default::default()
    };
    let mut page_bodies = cache::Bodies::default();
    let mut filters: Vec<_> = folders
        .iter()
        .map(|root| plinth_editor::search_filter(root, excludes))
        .collect();
    if let Some(page) = &first_page
        && page.files.len() > PAGE_SIZE
        && page.files.len() < note_limit
        && !folders.iter().any(|p| plinth_backend::is_remote(p))
    {
        for path in page.paths(cancel) {
            active()?;
            let Some((i, rel)) = relative(folders, &path) else {
                continue;
            };
            if !out.by_path.contains_key(&path)
                && allowed(&folders[i], rel, &mut filters[i])
                && plinth_backend::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file())
            {
                out.upsert(
                    &db,
                    &path,
                    i,
                    changes.contains(&path),
                    Some(&mut page_bodies),
                );
                // A stale or excluded hint must not consume a slot.
                if out.notes.len() == PAGE_SIZE {
                    break;
                }
            }
        }
    }
    let mut directories = 0;
    'roots: for (i, root) in folders.iter().enumerate() {
        let include = &mut filters[i];
        let mut pending = VecDeque::from([root.clone()]);
        while let Some(dir) = pending.pop_front() {
            active()?;
            directories += 1;
            if directories > DIRECTORY_LIMIT {
                out.coverage = Coverage::Incomplete;
                break 'roots;
            }
            let Ok(entries) = super::super::notes::entries(&dir) else {
                out.coverage = Coverage::Incomplete;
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
                if out.by_path.contains_key(&entry.path) {
                    continue;
                }
                if out.notes.len() >= note_limit {
                    if out.coverage == Coverage::Complete {
                        out.coverage = Coverage::NoteLimit;
                    }
                    break 'roots;
                }
                // One block ends on a posting boundary. The next insert does
                // not need to copy the signature block shared with the reader.
                if out.notes.len() == PAGE_SIZE
                    && let Some(FirstPage { publish, .. }) = first_page.take()
                {
                    publish(NoteIndex {
                        coverage: Coverage::Building,
                        folders: out.folders.clone(),
                        excludes: out.excludes.clone(),
                        notes: out.notes.clone(),
                        bodies: Arc::new(std::sync::Mutex::new(std::mem::take(&mut page_bodies))),
                        by_path: Arc::clone(&out.by_path),
                        grams: out.grams.clone(),
                        snippet_bytes: out.snippet_bytes,
                        partial_notes: out.partial_notes,
                        ..Default::default()
                    });
                    active()?;
                }
                out.upsert(
                    &db,
                    &entry.path,
                    i,
                    changes.contains(&entry.path),
                    first_page.is_some().then_some(&mut page_bodies),
                );
            }
        }
    }
    active()?;
    out.balance_cache();
    db.finish(&out, out.coverage == Coverage::Complete);
    Some(out)
}

#[cfg(test)]
thread_local! {
    static WINDOWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[allow(
    clippy::disallowed_methods,
    reason = "isolated temporary test notebook and cache"
)]
mod tests {
    use super::*;
    #[test]
    fn folding_mixed_paragraphs_preserves_unicode_and_offsets() {
        let paragraph = "Hello World! ".repeat(100);
        for text in [
            format!("标题 İ ΟΣ\n{paragraph}\n{paragraph}\nΣΣ"),
            format!("{paragraph}\nΣ\nİß\n{paragraph}"),
            format!("{paragraph}ΣΣ"),
        ] {
            assert_eq!(fold_body(&text), text.to_lowercase());
        }
    }

    #[test]
    fn first_page_reaches_nested_folders_with_long_markdown_links() {
        let dir = tempfile::tempdir().unwrap();
        let root = plinth_config::files::canonicalize(dir.path()).unwrap();
        for i in 0..120 {
            fs::write(root.join(format!("{i}.md")), "generic").unwrap();
        }
        let deep = root.join("archive/old/article.md");
        fs::create_dir_all(deep.parent().unwrap()).unwrap();
        fs::write(
            &deep,
            format!(
                "{}\n{} winter constellations",
                "[link](https://example.org/hidden-url) ".repeat(1000),
                "intro ".repeat(1000)
            ),
        )
        .unwrap();
        let files = plinth_editor::FileIndex::collect_now(&root);
        assert!(fs::metadata(&deep).unwrap().len() > Reader::MAX_BATCH_ENTRY as u64);
        for _ in 0..2 {
            let full = super::super::index_with_first_page(&root, &files, |page| {
                let note = page.note(&deep).expect("a dense root starved the archive");
                assert!(
                    page.reader()
                        .expand(note)
                        .unwrap()
                        .body
                        .contains("winter constellations")
                );
            });
            assert_eq!(full.notes.len(), 121);
        }
    }

    #[test]
    fn first_page_fills_the_selected_folder_before_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let root = plinth_config::files::canonicalize(dir.path()).unwrap();
        let archive = root.join("archive");
        fs::create_dir_all(archive.join("nested")).unwrap();
        for i in 0..100 {
            fs::write(root.join(format!("{i}.md")), "unrelated").unwrap();
            fs::write(archive.join(format!("{i:03}.md")), "text").unwrap();
        }
        let nested = archive.join("nested/article.md");
        fs::write(&nested, "needle").unwrap();
        let files = plinth_editor::FileIndex::collect_now(&root);
        let preferred = files.position_of(&archive.join("099.md")).unwrap();
        let mut count = 0;
        READS.set(0);
        let full = scan(
            std::slice::from_ref(&root),
            &[],
            None,
            &HashSet::new(),
            NOTE_LIMIT,
            &AtomicBool::new(false),
            Some(FirstPage {
                files: &files,
                preferred: &[preferred],
                folder: Some("archive"),
                publish: &mut |page| {
                    count = page
                        .notes
                        .iter()
                        .filter(|n| n.path.starts_with(&archive))
                        .count();
                    assert!(page.note(&nested).is_some());
                    assert!(page.note(&archive.join("099.md")).is_some());
                },
            }),
        )
        .unwrap();
        assert_eq!(count, PAGE_SIZE);
        assert_eq!(full.notes.len(), 201);
        assert_eq!(READS.get(), 201);
    }

    #[test]
    fn first_page_rechecks_hints_and_limits_them_to_the_requested_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = plinth_config::files::canonicalize(dir.path()).unwrap();
        for i in 0..70 {
            fs::write(root.join(format!("{i}.md")), "other").unwrap();
        }
        fs::create_dir(root.join("archive")).unwrap();
        for name in ["a.md", "recent.md", "skip.md", "gone.md"] {
            fs::write(root.join("archive").join(name), "text").unwrap();
        }
        fs::create_dir(root.join("outside")).unwrap();
        fs::write(root.join("outside/note.md"), "other").unwrap();
        let files = plinth_editor::FileIndex::collect_now(&root);
        let preferred = [
            "archive/skip.md",
            "archive/gone.md",
            "outside/note.md",
            "archive/recent.md",
            "archive/recent.md",
        ]
        .map(|path| files.position_of(&root.join(path)).unwrap());
        fs::remove_file(root.join("archive/gone.md")).unwrap();
        let mut published = 0;
        READS.set(0);
        let full = scan(
            std::slice::from_ref(&root),
            &["**/skip.md".into()],
            None,
            &HashSet::new(),
            NOTE_LIMIT,
            &AtomicBool::new(false),
            Some(FirstPage {
                files: &files,
                preferred: &preferred,
                folder: Some("archive"),
                publish: &mut |page| {
                    published += 1;
                    assert_eq!(page.notes.len(), PAGE_SIZE);
                    assert!(page.note(&root.join("archive/recent.md")).is_some());
                    assert!(page.note(&root.join("archive/a.md")).is_some());
                    assert!(page.note(&root.join("outside/note.md")).is_none());
                },
            }),
        )
        .unwrap();
        assert_eq!(published, 1);
        assert!(full.note(&root.join("archive/skip.md")).is_none());
        assert!(full.note(&root.join("archive/gone.md")).is_none());
        assert!(full.note(&root.join("outside/note.md")).is_some());
        assert_eq!(full.notes.len(), 73);
        assert_eq!(READS.get(), 73);
    }

    #[test]
    fn inline_article_page_never_reopens_source_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = plinth_config::files::canonicalize(dir.path()).unwrap();
        for i in 0..65 {
            fs::write(
                root.join(format!("{i}.md")),
                format!("{} needle", "测试 ".repeat(1500)),
            )
            .unwrap();
        }
        for expected in [65, 0] {
            READS.set(0);
            let mut seen = 0;
            let index = super::super::index_with_first_page(
                &root,
                &plinth_editor::FileIndex::collect_now(&root),
                |page| {
                    seen += 1;
                    let before = READS.get();
                    for _ in 0..2 {
                        let mut reader = page.reader();
                        for n in &page.notes {
                            assert!(
                                reader
                                    .expand(n)
                                    .unwrap()
                                    .body
                                    .trim_end()
                                    .ends_with("needle")
                            );
                        }
                    }
                    assert_eq!(READS.get(), before, "page caused extra source reads");
                },
            );
            assert_eq!(seen, 1);
            assert_eq!(index.notes.len(), 65);
            assert_eq!(READS.get(), expected);
        }
    }

    #[test]
    fn edits_and_renames_at_capacity_keep_other_revisions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let one = root.join("one.md");
        let two = root.join("two.md");
        let three = root.join("three.md");
        fs::write(&one, "one").unwrap();
        fs::write(&two, "two").unwrap();
        let refresh = |old: Option<&NoteIndex>, paths: HashSet<PathBuf>| {
            scan(
                &[root.to_owned()],
                &[],
                old,
                &paths,
                2,
                &AtomicBool::new(false),
                None,
            )
            .unwrap()
        };
        let old = refresh(None, HashSet::new());
        let rev = old.note(&two).unwrap().revision;
        fs::write(&one, "edited").unwrap();
        let edited = refresh(Some(&old), HashSet::from([one.clone()]));
        assert!(Arc::ptr_eq(&old.by_path, &edited.by_path));
        assert_eq!(edited.note(&two).unwrap().revision, rev);
        assert_eq!(edited.note(&one).unwrap().body, "edited\n");
        fs::rename(&one, &three).unwrap();
        let renamed = refresh(Some(&edited), HashSet::from([one.clone(), three.clone()]));
        assert!(renamed.coverage == Coverage::Complete);
        assert!(renamed.note(&one).is_none());
        assert_eq!(renamed.note(&three).unwrap().body, "edited\n");
        assert_eq!(renamed.note(&two).unwrap().revision, rev);
        fs::write(&one, "new").unwrap();
        let full = refresh(Some(&renamed), HashSet::from([one]));
        assert_eq!(full.notes.len(), 2);
        assert!(full.coverage == Coverage::NoteLimit && full.limited());
        let edited = full.notes[0].path.clone();
        fs::write(&edited, "edit when over capacity").unwrap();
        let next = refresh(Some(&full), HashSet::from([edited.clone()]));
        assert!(next.limited());
        assert!(Arc::ptr_eq(&full.notes[1], &next.notes[1]));
        assert_eq!(
            next.note(&edited).unwrap().body,
            "edit when over capacity\n"
        );
        fs::remove_file(&edited).unwrap();
        let refilled = refresh(Some(&next), HashSet::from([edited.clone()]));
        assert!(!refilled.limited());
        assert!(refilled.note(&edited).is_none());
        assert_eq!(refilled.notes.len(), 2);
    }

    #[test]
    fn snippets_are_bounded_before_finishing_the_scan() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.md");
        fs::write(&path, format!("{} Tail", "Mixed 文 ".repeat(200))).unwrap();
        let mut idx = NoteIndex {
            folders: vec![dir.path().to_owned()],
            snippet_bytes: BODY_BUDGET * 4 / 5,
            ..Default::default()
        };
        let db = Store::open(&idx.folders, true);
        idx.upsert(&db, &path, 0, false, None);
        assert_eq!(idx.snippet_bytes, BODY_BUDGET * 4 / 5);
        assert!(idx.notes[0].cold);
        db.finish(&idx, false);
        assert!(
            idx.reader()
                .expand(&idx.notes[0])
                .unwrap()
                .body
                .contains("tail")
        );
    }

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
        assert!(updated.bodies.lock().unwrap().get(note.revision).is_none());
        let reopened = index_notes(dir.path(), &[]);
        assert!(
            reopened
                .reader()
                .expand(reopened.note(&path).unwrap())
                .unwrap()
                .original()
                .contains("Changed")
        );
        let current = updated.note(&path).unwrap().revision;
        fs::remove_file(&path).unwrap();
        let deleted = build(
            &updated.folders,
            &[],
            Some(&updated),
            &HashSet::from([path.clone()]),
        );
        assert!(deleted.bodies.lock().unwrap().get(current).is_none());
    }

    #[test]
    fn batches_respect_revisions_size_cancellation_and_the_lru() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |name: &str, count| {
            let path = root.join(name);
            fs::write(&path, format!("{} {name}", "文".repeat(count))).unwrap();
            path
        };
        let a = write("Mixed.md", 1200);
        let b = write("other.md", 1200);
        let big = write("big.md", 12000);
        let stale = write("old.md", 1200);
        let idx = index_notes(root, &[]);
        write("old.md", 1300);
        let _ = index_notes(root, &[]);
        let cancel = AtomicBool::new(false);
        let mut reader = idx.reader().cancellable(&cancel);
        reader.prefetch(0..idx.notes.len());
        assert_eq!(reader.batch.len(), 2);
        let note = idx.note(&a).unwrap();
        let hit = reader.expand(note).unwrap();
        assert!(hit.original().contains("Mixed.md"));
        assert!(hit.body.contains("mixed.md"));
        assert!(reader.expand(idx.note(&stale).unwrap()).is_none());
        assert!(
            reader
                .expand(idx.note(&big).unwrap())
                .unwrap()
                .body
                .contains("big.md")
        );
        reader.prefetch(0..idx.notes.len());
        assert_eq!(reader.batch.len(), 1);
        assert!(Arc::ptr_eq(&hit, &reader.expand(note).unwrap()));
        cancel.store(true, Ordering::Relaxed);
        assert!(reader.expand(idx.note(&b).unwrap()).is_none());
        reader.prefetch(0..idx.notes.len());
        assert!(reader.batch.is_empty());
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
        idx.upsert(&db, &path, 0, false, None);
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

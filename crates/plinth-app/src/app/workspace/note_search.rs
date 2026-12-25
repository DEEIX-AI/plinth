//! The notebook dialog and quick search share an immutable Markdown index.
//! Only quick search adds project files and command/symbol prefixes.

mod cache;
mod grams;
mod index;
mod store;
pub(super) use index::Reader;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use super::*;
use crate::layout::PickerParts;

pub(super) const PER_NOTE: u64 = 16 * 1024 * 1024;
// Only evictable snippets and the full-text LRU share this budget.
const BODY_BUDGET: usize = 24 * 1024 * 1024;
const NOTE_LIMIT: usize = 50_000;
const DIRECTORY_LIMIT: usize = 50_000;
const RESULT_LIMIT: usize = 200;
const PREVIEW_MIN: f32 = 580.0;

#[derive(Clone, Default)]
pub(crate) struct SearchNote {
    revision: usize,
    stamp: String,
    partial: bool,
    pub(super) cold: bool,
    pub(crate) path: PathBuf,
    pub(crate) title: String,
    pub(crate) folder: String,
    pub(crate) preview: String,
    pub(super) title_key: String,
    // Cold entries keep just the original introduction. Ranking always
    // expands them first, so a second, folded introduction would be redundant.
    pub(super) body: String,
    pub(super) heading: String,
    pub(super) aliases: String,
    pub(super) title_letters: plinth_editor::QuickLetters,
    pub(super) heading_letters: plinth_editor::QuickLetters,
    pub(super) alias_letters: plinth_editor::QuickLetters,
    pub(super) chars: usize,
    original: Option<String>,
}

impl SearchNote {
    pub(crate) fn preview_text(&self) -> &str {
        if self.preview.is_empty() {
            self.original()
        } else {
            &self.preview
        }
    }

    pub(super) fn original(&self) -> &str {
        self.original.as_deref().unwrap_or(&self.body)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Coverage {
    #[default]
    Complete,
    // A single read-only prefix for quick search while the worker finishes.
    Building,
    NoteLimit,
    // A failed enumeration or directory limit leaves unknown gaps.
    Incomplete,
}

#[derive(Clone, Default)]
pub(crate) struct NoteIndex {
    folders: Vec<PathBuf>,
    excludes: Vec<String>,
    snippet_bytes: usize,
    bodies: Arc<std::sync::Mutex<cache::Bodies>>,
    coverage: Coverage,
    directories: HashSet<PathBuf>,
    pub(crate) notes: Vec<Arc<SearchNote>>,
    // Editing text does not change the path table. Copy it only for membership changes.
    by_path: Arc<HashMap<PathBuf, usize>>,
    pub(super) grams: grams::Postings,
    partial_notes: usize,
}

impl NoteIndex {
    pub(crate) fn limited(&self) -> bool {
        self.coverage != Coverage::Complete || self.partial_notes != 0
    }

    pub(super) fn position_of(&self, path: &Path) -> Option<usize> {
        self.by_path.get(path).copied()
    }

    // Title-only matches are immediate. Additional body hits are appended in
    // the worker, keeping title ordering identical while it is running.
    fn notebook_hits(&self, query: &str, cancel: Option<&AtomicBool>) -> Vec<usize> {
        let terms: Vec<_> = query.split_whitespace().collect();
        let mut reader = self.reader();
        let mut ranked = Vec::new();
        let masks: Vec<_> = terms
            .iter()
            .take(16)
            .filter(|_| cancel.is_some())
            .map(|t| self.grams.candidates(t))
            .collect();
        for (i, note) in self.notes.iter().enumerate() {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return Vec::new();
            }
            let rank =
                if terms.iter().all(|t| note.title_key.contains(t)) {
                    u8::from(!note.title_key.starts_with(query))
                } else if cancel.is_some() {
                    if masks.iter().zip(&terms).any(|(m, t)| {
                        m[i / 64] & (1 << (i % 64)) == 0 && !note.title_key.contains(t)
                    }) {
                        continue;
                    }
                    let loaded = if note.cold { reader.expand(note) } else { None };
                    let fallback;
                    let body = match &loaded {
                        Some(full) => &full.body,
                        None if note.cold => {
                            fallback = note.body.to_lowercase();
                            &fallback
                        }
                        None => &note.body,
                    };
                    if !terms
                        .iter()
                        .all(|t| note.title_key.contains(t) || body.contains(t))
                    {
                        continue;
                    }
                    2
                } else {
                    continue;
                };
            ranked.push((rank, note.title_key.as_str(), &note.path, i));
        }
        ranked.sort_unstable();
        ranked
            .into_iter()
            .take(RESULT_LIMIT)
            .map(|(_, _, _, i)| i)
            .collect()
    }

    pub(super) fn note(&self, path: &Path) -> Option<&SearchNote> {
        self.notes.get(*self.by_path.get(path)?).map(Arc::as_ref)
    }
}

#[derive(Clone)]
pub(crate) enum Purpose {
    Open,
    FollowLink(Option<String>),
}

#[derive(Default)]
struct Cancellation(Arc<AtomicBool>);
impl Drop for Cancellation {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(crate) struct CachedNoteIndex {
    changes: HashSet<PathBuf>,
    new_directory: Arc<AtomicBool>,
    rescan: bool,
    scanning_filters: Option<Vec<String>>,
    scan: Cancellation,
    staged: Option<Arc<NoteIndex>>,
    pub(in crate::app) folders: Vec<PathBuf>,
    pub(crate) index: Option<Arc<NoteIndex>>,
    pub(in crate::app) dirty: bool,
    pub(crate) response: Option<mpsc::Receiver<NoteIndex>>,
}

impl CachedNoteIndex {
    pub(super) fn quick_index(&self) -> Option<&Arc<NoteIndex>> {
        // A normal snapshot is stale while refreshing. A prefix is valid
        // only while its own scan is still running.
        self.index.as_ref().filter(|idx| {
            !self.dirty && (self.response.is_none() || idx.coverage == Coverage::Building)
        })
    }
}

struct PendingQuery {
    reply: mpsc::Receiver<Vec<usize>>,
    _cancel: Cancellation,
}

pub(crate) struct NoteSearch {
    pending: Option<PendingQuery>,
    pub(crate) index: Arc<NoteIndex>,
    loading: bool,
    pub(crate) titles_only: bool,
    pub(crate) purpose: Purpose,
    pub(crate) preview: bool,
    pub(crate) keyboard_mouse: (f32, f32),
}

impl NoteSearch {
    pub(crate) fn loading(&self) -> bool {
        self.loading || self.pending.is_some()
    }

    pub(crate) fn title_picker(&self) -> bool {
        !matches!(self.purpose, Purpose::Open)
    }
}

fn note_folder_label(folder_idx: usize, root: &Path, dir: &Path) -> String {
    let rel = dir
        .strip_prefix(root)
        .unwrap_or(Path::new(""))
        .to_string_lossy();
    if folder_idx == 0 {
        return rel.into_owned();
    }
    let prefix = plinth_editor::display_name(root);
    if rel.is_empty() {
        prefix.into_owned()
    } else {
        format!("{prefix}/{rel}")
    }
}

#[cfg(test)]
pub(in crate::app) fn index_notes_in(folders: &[PathBuf], excludes: &[String]) -> NoteIndex {
    index::build(folders, excludes, None, &HashSet::new())
}

#[cfg(test)]
pub(in crate::app) fn index_notes(root: &Path, excludes: &[String]) -> NoteIndex {
    index_notes_in(&[root.to_owned()], excludes)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) fn index_with_first_page(
    root: &Path,
    files: &plinth_editor::FileIndex,
    mut page: impl FnMut(NoteIndex),
) -> NoteIndex {
    index::scan(
        &[root.to_path_buf()],
        &[],
        None,
        &HashSet::new(),
        NOTE_LIMIT,
        &AtomicBool::new(false),
        Some(index::FirstPage {
            files,
            preferred: &[],
            folder: None,
            publish: &mut page,
        }),
    )
    .unwrap()
}

pub(crate) fn search_parts(card: Rect, preview: bool) -> PickerParts {
    let mut parts = PickerParts::menu(card, 37.0, 33.0);
    parts.row_height = 34.0;
    parts.bar = Rect::new(card.x, card.y, card.w, 48.0_f32.min(card.h));
    parts.actions.y = parts.bar.bottom();
    let top = parts.actions.bottom() + 25.0;
    let width = if preview && card.w >= PREVIEW_MIN {
        card.w * 0.60
    } else {
        card.w
    };
    parts.list = Rect::new(
        card.x + 10.0,
        top,
        (width - 20.0).max(0.0),
        (parts.footer.y - top - 8.0).max(0.0),
    );
    parts
}

pub(crate) fn preview_rect(card: Rect, parts: PickerParts) -> Rect {
    let x = parts.list.right() + 10.0;
    Rect::new(
        x,
        parts.list.y - 22.0,
        (card.right() - x - 12.0).max(0.0),
        parts.list.h + 22.0,
    )
}

impl App {
    fn notebook_search_folders(&self) -> Vec<PathBuf> {
        self.sidebar_tree()
            .map(|ws| ws.folders().map(Path::to_path_buf).collect())
            .unwrap_or_default()
    }

    pub(in crate::app) fn sync_notebook_search_folders(&mut self) {
        if self.notebook_search_open() || self.quick_uses_notes() {
            self.ensure_notebook_search_cache();
        } else {
            self.overlays.picker.notebook_cache = CachedNoteIndex::default();
        }
    }

    pub(in crate::app) fn notebook_search_changed(&mut self, rescan: bool, paths: &[PathBuf]) {
        let folders = self.notebook_search_folders();
        if folders.is_empty() {
            return;
        }
        let cache = &mut self.overlays.picker.notebook_cache;
        if cache.folders != folders {
            return;
        }
        if rescan {
            cache.rescan = true;
        }
        for path in paths {
            if !folders.iter().any(|root| {
                path.strip_prefix(root).is_ok_and(|rel| {
                    matches!(
                        rel.file_name().and_then(|s| s.to_str()),
                        Some(".gitignore" | ".ignore")
                    ) || rel
                        .components()
                        .all(|part| !part.as_os_str().to_string_lossy().starts_with('.'))
                })
            }) {
                continue;
            }
            if cache.changes.len() >= 4096 {
                cache.rescan = true;
                cache.changes.clear();
                break;
            }
            cache.changes.insert(path.clone());
        }
        if !cache.rescan
            && !cache.changes.is_empty()
            && let Some(index) = cache.index.as_ref()
            && cache.response.is_none()
            && !cache.dirty
            && cache.changes.iter().all(|p| {
                !plinth_preview::markdown::is_markdown(p)
                    && !index.directories.contains(p)
                    && !folders.contains(p)
                    && !matches!(
                        p.file_name().and_then(|s| s.to_str()),
                        Some(".ignore" | ".gitignore")
                    )
            })
        {
            // Watchers also report a directory moved in with all its children
            // as a single path. Check unknown paths off the UI thread.
            let paths = std::mem::take(&mut cache.changes);
            let changed = Arc::clone(&cache.new_directory);
            self.spawn_then(BackgroundJob::NotebookSearchScanned, move || {
                if paths
                    .iter()
                    .any(|p| plinth_backend::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()))
                {
                    changed.store(true, Ordering::Release);
                }
            });
            return;
        }
        if cache.rescan || !cache.changes.is_empty() {
            cache.dirty = true;
            self.overlays.picker.cancel_body_search();
            if self.notebook_search_open() || self.quick_uses_notes() {
                self.start_notebook_scan();
            }
        }
    }

    pub(in crate::app) fn ensure_notebook_search_cache(&mut self) {
        let folders = self.notebook_search_folders();
        if folders.is_empty() {
            return;
        }
        let excludes = self.effective_file_filters().1.to_vec();
        let cache = &mut self.overlays.picker.notebook_cache;
        if cache.folders != folders
            || cache
                .scanning_filters
                .as_ref()
                .is_some_and(|f| *f != excludes)
            || cache
                .index
                .as_ref()
                .is_some_and(|idx| idx.excludes != excludes)
        {
            *cache = CachedNoteIndex {
                folders,
                dirty: true,
                ..Default::default()
            };
        }
        self.start_notebook_scan();
    }

    pub(in crate::app) fn open_notebook_search(&mut self) {
        self.ensure_notebook_search_cache();
        let index = self
            .overlays
            .picker
            .notebook_cache
            .index
            .as_ref()
            .filter(|idx| idx.coverage != Coverage::Building)
            .cloned()
            .unwrap_or_default();
        let cache = &self.overlays.picker.notebook_cache;
        let loading = cache.dirty || cache.response.is_some();
        self.open_picker_mode(Some(NoteSearch {
            pending: None,
            index,
            loading,
            titles_only: false,
            purpose: Purpose::Open,
            preview: true,
            keyboard_mouse: self.pointer.mouse,
        }));
    }

    fn notebook_search_open(&self) -> bool {
        self.overlays.picker.open
            && self
                .overlays
                .picker
                .notebook
                .as_ref()
                .is_some_and(|search| !search.title_picker())
    }

    fn start_notebook_scan(&mut self) {
        let cache = &self.overlays.picker.notebook_cache;
        if !cache.dirty || cache.response.is_some() || cache.folders.is_empty() {
            return;
        }
        let preview = cache.index.is_none() && cache.staged.is_none() && self.quick_uses_notes();
        let proxy = self.link.proxy.clone().filter(|_| preview);
        let hints = proxy.as_ref().map(|_| {
            let picker = &self.overlays.picker;
            let files = picker.index.search_snapshot();
            let mut ids: Vec<_> = (0..picker.hits.len())
                .filter_map(|row| picker.quick_file(row))
                .take(12)
                .collect();
            if self.config.remember_recent_files != Some(false) {
                ids.extend(
                    self.recent_file_paths()
                        .filter_map(|path| files.position_of(path))
                        .take(12),
                );
            }
            (files, ids, picker.scope_folder.clone())
        });
        let cache = &mut self.overlays.picker.notebook_cache;
        let folders = cache.folders.clone();
        let changes = std::mem::take(&mut cache.changes);
        let staged = cache.staged.take();
        let previous = if std::mem::take(&mut cache.rescan) || changes.is_empty() {
            None
        } else {
            staged.or_else(|| cache.index.clone())
        };
        cache.scan = Cancellation::default();
        let cancel = Arc::clone(&cache.scan.0);
        let (send, receive) = mpsc::channel();
        cache.response = Some(receive);
        cache.dirty = false;
        if let Some(search) = self.overlays.picker.notebook.as_mut() {
            search.loading = true;
        }
        let excludes = self.effective_file_filters().1.to_vec();
        self.overlays.picker.notebook_cache.scanning_filters = Some(excludes.clone());
        self.spawn_then(BackgroundJob::NotebookSearchScanned, move || {
            let mut publish = |page| {
                if let Some(proxy) = &proxy
                    && send.send(page).is_ok()
                {
                    let _ = proxy
                        .send_event(UserEvent::Background(BackgroundJob::NotebookSearchScanned));
                }
            };
            if let Some(result) = index::scan(
                &folders,
                &excludes,
                previous.as_deref(),
                &changes,
                NOTE_LIMIT,
                &cancel,
                hints.as_ref().map(|(files, ids, folder)| index::FirstPage {
                    files,
                    preferred: ids,
                    folder: folder.as_deref(),
                    publish: &mut publish,
                }),
            ) {
                let _ = send.send(result);
            }
        });
    }

    pub(in crate::app) fn choose_wiki_note(&mut self, paths: &[PathBuf], anchor: Option<String>) {
        self.open_title_picker(paths, Purpose::FollowLink(anchor));
    }

    fn open_title_picker(&mut self, paths: &[PathBuf], purpose: Purpose) {
        let folders = self.notebook_search_folders();
        if folders.is_empty() {
            return;
        }
        let notes = paths
            .iter()
            .map(|path| {
                let title = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let dir = path.parent().unwrap_or(Path::new(""));
                let folder = folders
                    .iter()
                    .enumerate()
                    .find(|(_, root)| dir.starts_with(root))
                    .map(|(idx, root)| note_folder_label(idx, root, dir))
                    .unwrap_or_default();
                Arc::new(SearchNote {
                    title_key: title.to_lowercase(),
                    path: path.clone(),
                    title,
                    folder,
                    ..Default::default()
                })
            })
            .collect();
        self.open_picker_mode(Some(NoteSearch {
            pending: None,
            index: Arc::new(NoteIndex {
                notes,
                ..Default::default()
            }),
            loading: false,
            titles_only: true,
            purpose,
            preview: false,
            keyboard_mouse: self.pointer.mouse,
        }));
    }

    pub(in crate::app) fn poll_notebook_search(&mut self) {
        let open = self.notebook_search_open() || self.quick_uses_notes();
        let folders = self.notebook_search_folders();
        let cache = &mut self.overlays.picker.notebook_cache;
        if cache.folders != folders {
            return;
        }
        if cache.new_directory.swap(false, Ordering::Acquire) {
            cache.rescan = true;
            cache.dirty = true;
        }
        if cache.response.is_none() && cache.dirty && open {
            self.start_notebook_scan();
            return;
        }
        // Skip a prefix already superseded by the final index.
        let Some(received) = cache.response.as_ref().map(|rx| {
            rx.try_recv()
                .map(|first| rx.try_iter().last().unwrap_or(first))
        }) else {
            return;
        };
        let next = match received {
            Ok(index) if index.coverage == Coverage::Building => {
                if !cache.dirty
                    && cache.index.is_none()
                    && self.quick_uses_notes()
                    && index.excludes == self.effective_file_filters().1
                {
                    self.overlays.picker.notebook_cache.index = Some(Arc::new(index));
                    self.resume_quick_index();
                    self.request_overlay_redraw();
                }
                return;
            }
            Ok(index) => Some(Arc::new(index)),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        cache.response = None;
        // A dirty scan can be staged for later repair. Never carry its prefix
        // over to the next request, even if the panel is already closed.
        cache
            .index
            .take_if(|idx| idx.coverage == Coverage::Building);
        let filters = cache.scanning_filters.take();
        if filters
            .as_ref()
            .is_some_and(|f| f != self.effective_file_filters().1)
        {
            self.overlays.picker.notebook_cache = CachedNoteIndex {
                folders,
                dirty: true,
                ..Default::default()
            };
            if open {
                self.start_notebook_scan();
            }
            return;
        }
        let cache = &mut self.overlays.picker.notebook_cache;
        if cache.dirty && next.is_some() {
            // A newer watcher batch arrived. Do not publish these stale rows.
            // Feed this snapshot to the next job so a save during the initial scan
            // only costs another single-file update, not a second enumeration.
            cache.staged = next;
            if open {
                self.start_notebook_scan();
            }
            return;
        }
        let index = next;
        if let Some(index) = &index {
            cache.index = Some(Arc::clone(index));
        } else {
            cache.dirty = true;
            cache.rescan = true;
        }
        if !open {
            return;
        }
        if let Some(search) = self.overlays.picker.notebook.as_mut() {
            if let Some(index) = index {
                search.index = index;
            }
            search.loading = false;
            self.picker_refresh();
        } else if self.product_search_shows_filters() {
            self.resume_quick_index();
        }
        if self.picker_backdrop_eligible() {
            self.request_overlay_redraw();
        } else {
            self.request_redraw();
        }
    }

    pub(in crate::app) fn place_notebook_search(&mut self, (w, h): (f32, f32)) {
        if self.overlays.picker.open && self.overlays.picker.notebook.is_some() {
            let width = (w - 48.0).clamp(0.0, 920.0);
            let height = (h - 104.0).clamp(0.0, 594.0);
            self.layout.picker = Rect::new(
                (w - width) / 2.0,
                ((h - height) * 0.39).max(32.0),
                width,
                height,
            );
        }
    }

    pub(in crate::app) fn refresh_notebook_search(&mut self) {
        let picker = &mut self.overlays.picker;
        let Some(search) = &mut picker.notebook else {
            return;
        };
        search.keyboard_mouse = self.pointer.mouse;
        let query = picker.input.text().trim().to_lowercase();
        search.pending = None;
        picker.goto = None;
        picker.hits = search.index.notebook_hits(&query, None);
        if query.is_empty() || search.titles_only {
            return;
        }
        let (send, reply) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        search.pending = Some(PendingQuery {
            reply,
            _cancel: Cancellation(Arc::clone(&cancel)),
        });
        let index = Arc::clone(&search.index);
        self.spawn_then(BackgroundJob::NotebookQueryDone, move || {
            let _ = send.send(index.notebook_hits(&query, Some(&cancel)));
        });
    }

    pub(in crate::app) fn poll_notebook_query(&mut self) {
        let picker = &mut self.overlays.picker;
        let Some(search) = picker.notebook.as_mut() else {
            return;
        };
        let Some(pending) = search.pending.take() else {
            return;
        };
        match pending.reply.try_recv() {
            Ok(hits) => {
                picker.hits = hits;
                picker.selected = picker.selected.min(picker.hits.len().saturating_sub(1));
            }
            Err(mpsc::TryRecvError::Empty) => {
                search.pending = Some(pending);
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
        self.request_redraw();
    }

    pub(crate) fn notebook_search_selection(&self) -> usize {
        let picker = &self.overlays.picker;
        match self.pointer.hover {
            Hover::Overlay(OverlayHover::PickerRow(i))
                if picker
                    .notebook
                    .as_ref()
                    .is_some_and(|search| search.keyboard_mouse != self.pointer.mouse) =>
            {
                i
            }
            _ => picker.selected,
        }
    }

    pub(in crate::app) fn accept_notebook_search(&mut self) {
        let picker = &self.overlays.picker;
        let chosen = picker.notebook.as_ref().and_then(|search| {
            picker
                .hits
                .get(picker.selected)
                .and_then(|&i| search.index.notes.get(i))
        });
        let Some(path) = chosen.map(|note| note.path.clone()) else {
            return;
        };
        let purpose = picker
            .notebook
            .as_ref()
            .map(|search| search.purpose.clone());
        self.close_picker();
        if !self.note_in_library(&path) {
            return;
        }
        match purpose {
            Some(Purpose::FollowLink(anchor)) => {
                self.open_markdown_file(&path, anchor.as_deref().unwrap_or_default())
            }
            Some(Purpose::Open) => self.open_path(&path),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::disallowed_methods, reason = "temporary notebook fixtures")]
    fn changes_during_initial_scan_and_rescan_are_applied() {
        let dir = std::env::temp_dir().join(format!("plinth-note-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::new(
            Editor::default(),
            None,
            Bench::from_env(),
            Config::default(),
        );
        app.open_path(&dir);
        let root = app.editor.root().unwrap().to_path_buf();
        let note = root.join("original.md");
        std::fs::write(&note, "original").unwrap();

        #[cfg(not(target_arch = "wasm32"))]
        {
            std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
            std::fs::create_dir(root.join("target")).unwrap();
            std::fs::write(root.join("target/out.md"), "build output").unwrap();
            std::fs::write(root.join("scratch.md"), "scratch").unwrap();
            app.config.files_exclude = vec!["scratch.md".into()];
            app.config.files_visibility = Some(plinth_config::FileTreeVisibility::Custom);
        }
        for replacement in ["second.md", "third.md"] {
            let (send, receive) = mpsc::channel();
            let cache = &mut app.overlays.picker.notebook_cache;
            cache.folders = vec![root.clone()];
            cache.response = Some(receive);
            app.open_notebook_search();
            assert!(app.overlays.picker.notebook.as_ref().unwrap().loading());

            let index = index_notes(&root, app.effective_file_filters().1);
            assert_eq!(index.notes.len(), 1);
            send.send(index).ok().unwrap();
            let previous = if replacement == "second.md" {
                "original.md"
            } else {
                "second.md"
            };
            let next = root.join(replacement);
            let previous = root.join(previous);
            std::fs::rename(&previous, &next).unwrap();
            app.notebook_search_changed(false, &[previous, next.clone()]);
            app.poll_notebook_search();

            let search = app.overlays.picker.notebook.as_ref().unwrap();
            assert!(!search.loading());
            assert_eq!(search.index.notes.len(), 1);
            assert_eq!(search.index.notes[0].path, next);
            app.close_picker();
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

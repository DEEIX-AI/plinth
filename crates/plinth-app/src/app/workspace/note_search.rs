//! Notebook-only search. Use the existing picker for keyboard, IME and scrolling,
//! but never expose project files or command/symbol prefixes in this dialog.

use std::collections::VecDeque;
use std::io::Read as _;
use std::path::Path;
use std::sync::{Arc, mpsc};
use unicode_segmentation::UnicodeSegmentation;

use super::*;
use crate::layout::PickerParts;

const PER_NOTE: u64 = 128 * 1024;
const BODY_BUDGET: u64 = 24 * 1024 * 1024;
const NOTE_LIMIT: usize = 10_000;
const DIRECTORY_LIMIT: usize = 4_000;
const RESULT_LIMIT: usize = 200;
const PREVIEW_MIN: f32 = 580.0;

pub(crate) struct SearchNote {
    pub(crate) path: PathBuf,
    pub(crate) title: String,
    pub(crate) folder: String,
    pub(crate) preview: String,
    pub(super) title_key: String,
    pub(super) body: String,
}

#[derive(Default)]
pub(crate) struct NoteIndex {
    pub(crate) notes: Vec<SearchNote>,
    pub(crate) limited: bool,
}

#[derive(Clone)]
pub(crate) enum Purpose {
    Open,
    FollowLink(Option<String>),
}

#[derive(Default)]
pub(crate) struct CachedNoteIndex {
    pub(in crate::app) root: Option<PathBuf>,
    pub(in crate::app) index: Option<Arc<NoteIndex>>,
    pub(in crate::app) dirty: bool,
    pub(in crate::app) response: Option<mpsc::Receiver<NoteIndex>>,
}

pub(crate) struct NoteSearch {
    pub(crate) index: Arc<NoteIndex>,
    loading: bool,
    pub(crate) titles_only: bool,
    pub(crate) purpose: Purpose,
    pub(crate) preview: bool,
    pub(crate) keyboard_mouse: (f32, f32),
}

impl NoteSearch {
    pub(crate) fn loading(&self) -> bool {
        self.loading
    }

    pub(crate) fn title_picker(&self) -> bool {
        !matches!(self.purpose, Purpose::Open)
    }
}

pub(in crate::app) fn index_notes(root: &Path, excludes: &[String]) -> NoteIndex {
    let mut include = plinth_editor::search_filter(root, excludes);
    let mut out = NoteIndex::default();
    let mut pending = VecDeque::from([root.to_path_buf()]);
    let (mut directories, mut budget) = (0, BODY_BUDGET);
    while let Some(dir) = pending.pop_front() {
        directories += 1;
        if directories > DIRECTORY_LIMIT {
            out.limited = true;
            break;
        }
        for entry in super::library::entries(&dir).unwrap_or_default() {
            let directory = entry.kind == plinth_editor::EntryKind::Dir;
            let Ok(relative) = entry.path.strip_prefix(root) else {
                continue;
            };
            if !include(relative, directory) {
                continue;
            }
            if directory {
                pending.push_back(entry.path);
                continue;
            }
            if out.notes.len() == NOTE_LIMIT {
                out.limited = true;
                return out;
            }
            let title = entry
                .path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&entry.name)
                .to_owned();
            let folder = dir
                .strip_prefix(root)
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .into_owned();
            let limit = budget.min(PER_NOTE);
            let bytes = read_start(&entry.path, limit + 1);
            let truncated = bytes.len() as u64 > limit;
            out.limited |= truncated;
            let valid = &bytes[..bytes.len().min(limit as usize)];
            budget -= valid.len() as u64;
            let text = plinth_editor::encoding::decode_prefix(valid, truncated);
            let end = text
                .grapheme_indices(true)
                .nth(3000)
                .map_or(text.len(), |(end, _)| end);
            let preview = text[..end].to_owned();
            out.notes.push(SearchNote {
                title_key: title.to_lowercase(),
                title,
                folder,
                path: entry.path,
                body: text.to_lowercase(),
                preview,
            });
        }
    }
    out
}

#[allow(
    clippy::disallowed_methods,
    reason = "bounded reads of local notebook files"
)]
fn read_start(path: &Path, limit: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !crate::system::is_dataless(&m))
        && let Ok(file) = std::fs::File::open(path)
    {
        let _ = file.take(limit).read_to_end(&mut bytes);
    }
    bytes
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
    pub(in crate::app) fn notebook_search_changed(&mut self, rescan: bool, paths: &[PathBuf]) {
        let Some(root) = self.library_root().map(Path::to_path_buf) else {
            return;
        };
        let cache = &mut self.overlays.picker.notebook_cache;
        if cache.root.as_deref() != Some(root.as_path()) {
            return;
        }
        if rescan
            || paths.iter().any(|path| {
                path.strip_prefix(&root).is_ok_and(|rel| {
                    matches!(
                        rel.file_name().and_then(|s| s.to_str()),
                        Some(".gitignore" | ".ignore")
                    ) || rel
                        .components()
                        .all(|part| !part.as_os_str().to_string_lossy().starts_with('.'))
                })
            })
        {
            cache.dirty = true;
            if self.notebook_search_open() || self.product_search_dialog() {
                self.start_notebook_scan();
            }
        }
    }

    pub(in crate::app) fn ensure_notebook_search_cache(&mut self) {
        let Some(root) = self.library_root().map(Path::to_path_buf) else {
            return;
        };
        let cache = &mut self.overlays.picker.notebook_cache;
        if cache.root.as_deref() != Some(root.as_path()) {
            *cache = CachedNoteIndex {
                root: Some(root),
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
            .clone()
            .unwrap_or_default();
        let cache = &self.overlays.picker.notebook_cache;
        let loading = cache.dirty || cache.response.is_some();
        self.open_picker_mode(Some(NoteSearch {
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
        let cache = &mut self.overlays.picker.notebook_cache;
        if !cache.dirty || cache.response.is_some() {
            return;
        }
        let Some(root) = cache.root.clone() else {
            return;
        };
        let (send, receive) = mpsc::channel();
        cache.response = Some(receive);
        cache.dirty = false;
        if let Some(search) = self.overlays.picker.notebook.as_mut() {
            search.loading = true;
        }
        let excludes = self.effective_file_filters().1.to_vec();
        self.spawn_then(UserEvent::NotebookSearchScanned, move || {
            let _ = send.send(index_notes(&root, &excludes));
        });
    }

    pub(in crate::app) fn choose_wiki_note(&mut self, paths: &[PathBuf], anchor: Option<String>) {
        self.open_title_picker(paths, Purpose::FollowLink(anchor));
    }

    fn open_title_picker(&mut self, paths: &[PathBuf], purpose: Purpose) {
        let Some(root) = self.library_root() else {
            return;
        };
        let notes = paths
            .iter()
            .map(|path| {
                let title = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let folder = path
                    .parent()
                    .and_then(|p| p.strip_prefix(root).ok())
                    .unwrap_or(Path::new(""))
                    .to_string_lossy()
                    .into_owned();
                SearchNote {
                    title_key: title.to_lowercase(),
                    path: path.clone(),
                    title,
                    folder,
                    body: String::new(),
                    preview: String::new(),
                }
            })
            .collect();
        self.open_picker_mode(Some(NoteSearch {
            index: Arc::new(NoteIndex {
                notes,
                limited: false,
            }),
            loading: false,
            titles_only: true,
            purpose,
            preview: false,
            keyboard_mouse: self.pointer.mouse,
        }));
    }

    pub(in crate::app) fn poll_notebook_search(&mut self) {
        let open = self.notebook_search_open() || self.product_search_dialog();
        let root = self.library_root().map(Path::to_path_buf);
        let cache = &mut self.overlays.picker.notebook_cache;
        if cache.root != root {
            return;
        }
        let Some(received) = cache.response.as_ref().map(mpsc::Receiver::try_recv) else {
            return;
        };
        let index = match received {
            Ok(index) => {
                let index = Arc::new(index);
                cache.index = Some(Arc::clone(&index));
                Some(index)
            }
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                cache.dirty = true;
                None
            }
        };
        cache.response = None;
        let follow_up = cache.dirty && index.is_some();
        if !open {
            return;
        }
        if let Some(search) = self.overlays.picker.notebook.as_mut() {
            if let Some(index) = index {
                search.index = index;
            }
            search.loading = follow_up;
        }
        self.picker_refresh();
        if self.picker_backdrop_eligible() {
            self.request_overlay_redraw();
        } else {
            self.request_redraw();
        }
        if follow_up {
            self.start_notebook_scan();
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
        let terms: Vec<_> = query.split_whitespace().collect();
        let mut ranked = Vec::new();
        for (i, note) in search.index.notes.iter().enumerate() {
            let rank = if terms.is_empty() || terms.iter().all(|t| note.title_key.contains(t)) {
                if note.title_key.starts_with(&query) {
                    0
                } else {
                    1
                }
            } else if !search.titles_only
                && terms
                    .iter()
                    .all(|t| note.title_key.contains(t) || note.body.contains(t))
            {
                2
            } else {
                continue;
            };
            ranked.push((rank, note.title_key.as_str(), &note.path, i));
        }
        ranked.sort_unstable();
        picker.hits = ranked
            .into_iter()
            .take(RESULT_LIMIT)
            .map(|(_, _, _, i)| i)
            .collect();
        picker.goto = None;
    }

    pub(crate) fn notebook_search_selection(&self) -> usize {
        let picker = &self.overlays.picker;
        match self.pointer.hover {
            Hover::PickerRow(i)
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
        let root = app.library_root().unwrap().to_path_buf();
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
            cache.root = Some(root.clone());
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

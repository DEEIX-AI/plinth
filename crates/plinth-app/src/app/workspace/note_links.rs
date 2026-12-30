//! Saved note links for the current local library. Preview navigation and backlinks share the resolved targets.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use super::note_io::{NoteReadError, read_complete_note};
use super::scan::{ScanReport, visible_note_paths};
use plinth_preview::links::{WikiNames, WikiResult, local_target, normalize_path};
use plinth_preview::note_links::{LinkSyntax, ReferenceKind, Wiki, extract_with_tags, wiki_target};

use super::*;

#[cfg(test)]
mod tests;

/// One parsed note link citation.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Citation {
    pub(crate) label: String,
    pub(crate) syntax: LinkSyntax,
    pub(crate) target: String,
}

pub(crate) type Backlinks = BTreeMap<PathBuf, Vec<Citation>>;

#[derive(Default)]
pub(crate) struct Index {
    report: ScanReport,
    notes: BTreeMap<PathBuf, Arc<Note>>,
    pub(super) tags: BTreeMap<String, usize>,
    pub(super) tree_tags: BTreeMap<String, usize>,
    pub(super) keys: BTreeMap<String, usize>,
    names: WikiNames,
    incoming: BTreeMap<PathBuf, Backlinks>,
}

impl Index {
    pub(crate) fn has_note(&self, path: &Path) -> bool {
        self.notes.contains_key(path)
    }

    pub(crate) fn is_unique_wiki_stem(&self, stem: &str) -> bool {
        self.notes
            .keys()
            .filter(|path| path.file_stem().and_then(|s| s.to_str()) == Some(stem))
            .take(2)
            .count()
            <= 1
    }

    pub(crate) fn backlinks(&self, path: &Path) -> Option<&Backlinks> {
        self.incoming.get(path)
    }

    fn matching_notes(
        &self,
        root: &Path,
        matches: impl Fn(&Note) -> bool,
    ) -> Vec<(PathBuf, String)> {
        // The index is already ordered by path.
        self.notes
            .iter()
            .filter(|(_, note)| matches(note))
            .map(|(path, _)| {
                let folder = path
                    .strip_prefix(root)
                    .ok()
                    .and_then(Path::parent)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (path.clone(), folder)
            })
            .collect()
    }

    pub(super) fn notes_with_tag(
        &self,
        root: &Path,
        tag: &str,
        descendants: bool,
    ) -> Vec<(PathBuf, String)> {
        self.matching_notes(root, |note| {
            note.tags.iter().any(|t| {
                t == tag
                    || (descendants
                        && t.strip_prefix(tag)
                            .is_some_and(|suffix| suffix.starts_with('/')))
            })
        })
    }

    pub(super) fn notes_with_key(&self, root: &Path, key: &str) -> Vec<(PathBuf, String)> {
        self.matching_notes(root, |note| note.keys.iter().any(|k| k == key))
    }

    pub(crate) fn resolve_embed(&self, root: &Path, from: &Path, name: &str) -> WikiResult<'_> {
        self.names.resolve_reference(
            root,
            from.parent().unwrap_or(root),
            name,
            ReferenceKind::Image,
        )
    }

    pub(crate) fn resolve_wiki(&self, root: &Path, from: &Path, name: &str) -> WikiResult<'_> {
        self.names.resolve_reference(
            root,
            from.parent().unwrap_or(root),
            name,
            ReferenceKind::Link,
        )
    }
}

#[derive(Default, PartialEq, Eq)]
struct Note {
    links: Vec<Citation>,
    tags: BTreeSet<String>,
    keys: Vec<String>,
}

fn read_fields(text: &str) -> Note {
    use plinth_preview::markdown::properties::{self, Header, YamlNode};
    let mut note = Note::default();
    if let Header::Valid { fields, .. } = properties::header(text) {
        for field in fields {
            if matches!(field.name.as_str(), "tags" | "tag") {
                let mut add = |raw: &str| {
                    for name in raw
                        .split([',', ' '])
                        .map(|s| s.trim().trim_start_matches('#'))
                        .filter(|s| !s.is_empty())
                    {
                        note.tags.insert(name.to_owned());
                    }
                };
                match field.value {
                    YamlNode::Text(v) => add(&v),
                    YamlNode::Seq { items, .. } => {
                        for item in items {
                            if let YamlNode::Text(v) = item {
                                add(&v)
                            }
                        }
                    }
                    _ => {}
                }
            }
            note.keys.push(field.name);
        }
    }
    note.links = extract_with_tags(text, |name| {
        note.tags.insert(name.to_owned());
    })
    .map(|link| {
        let label = if link.label.is_empty() {
            &link.target
        } else {
            &link.label
        };
        Citation {
            label: label.chars().take(100).collect(),
            syntax: link.syntax,
            target: link.target,
        }
    })
    .collect();
    note
}

impl Index {
    fn scan(&mut self, start: &Path) {
        for path in visible_note_paths(start, &mut self.report) {
            self.read_note(path);
        }
    }

    fn read_note(&mut self, path: PathBuf) {
        let note = match read_complete_note(&path) {
            Ok(note) => read_fields(&note.text),
            Err(error) => {
                // 保留名称用于定位文件，引用数在内容读全前不可用。
                self.report.record(&path, error);
                Note::default()
            }
        };
        self.notes.insert(path, Arc::new(note));
    }

    // A watcher can describe a moved directory with a single path (even
    // "assets.png"). Check both the old subtree and the new entry on the worker.
    fn affected(&self, root: &Path, path: &Path) -> bool {
        if !path.starts_with(root) {
            return false;
        }
        if path == root
            || notebook::note_in(root, path)
            || self.report.omitted_under(path)
            || self
                .notes
                .range(path.to_owned()..)
                .next()
                .is_some_and(|(p, _)| p.starts_with(path))
        {
            return true;
        }
        match plinth_backend::fs::symlink_metadata(path) {
            Ok(meta) => meta.is_dir(),
            Err(err) => err.kind() != std::io::ErrorKind::NotFound,
        }
    }

    fn refresh(&mut self, root: &Path, path: PathBuf) {
        if !path.starts_with(root) {
            return;
        }
        self.report.forget(&path);
        for parent in path.ancestors().take_while(|p| *p != root) {
            if parent
                .file_name()
                .is_none_or(|name| name.to_string_lossy().starts_with('.'))
            {
                return;
            }
            match plinth_backend::fs::symlink_metadata(parent) {
                Ok(meta) if meta.is_symlink() => return,
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
                Err(error) => {
                    self.report.record(&path, NoteReadError::Io(error));
                    return;
                }
            }
        }
        if plinth_backend::fs::is_dir(&path) {
            self.scan(&path);
        } else if notebook::note_in(root, &path) {
            self.read_note(path);
        }
    }
}

fn update(root: &Path, previous: Option<&Arc<Index>>, changes: Changes) -> Arc<Index> {
    let mut index = Index::default();
    match (previous, changes) {
        (Some(previous), Changes::Paths(mut paths)) => {
            paths.retain(|path| previous.affected(root, path));
            if paths.is_empty() {
                return Arc::clone(previous);
            }
            // Read the touched paths once, before copying any of the old graph.
            // Only existing files can take the fast path. A directory event
            // may add or remove names that change unrelated wiki resolutions.
            index.report.clone_from(&previous.report);
            for path in &paths {
                index.refresh(root, path.clone());
            }
            if index.report == previous.report
                && paths.iter().all(|path| {
                    previous
                        .notes
                        .get(path)
                        .is_some_and(|old| index.notes.get(path) == Some(old))
                })
            {
                return Arc::clone(previous);
            }
            let changed = std::mem::take(&mut index.notes);
            index.notes.clone_from(&previous.notes);
            for path in paths {
                if index.notes.remove(&path).is_none() {
                    index
                        .notes
                        .retain(|existing, _| !existing.starts_with(&path));
                }
            }
            index.notes.extend(changed);
        }
        _ => index.scan(root),
    }
    for path in index.notes.keys() {
        index.names.insert(path);
    }
    for (source, note) in &index.notes {
        for key in &note.keys {
            *index.keys.entry(key.clone()).or_default() += 1;
        }
        let mut paths = BTreeSet::new();
        for tag in &note.tags {
            paths.insert(tag.as_str());
            for (i, _) in tag.match_indices('/').take(5) {
                paths.insert(&tag[..i]);
            }
            *index.tags.entry(tag.clone()).or_default() += 1;
        }
        for path in paths {
            *index.tree_tags.entry(path.to_owned()).or_default() += 1;
        }
        for link in &note.links {
            let target = match link.syntax {
                LinkSyntax::Markdown => local_target(Some(source), &link.target)
                    .as_deref()
                    .and_then(normalize_path)
                    .filter(|target| index.notes.contains_key(target)),
                LinkSyntax::Wiki => match wiki_target(&link.target) {
                    Wiki::Note(name, _) => match index.resolve_wiki(root, source, name) {
                        WikiResult::Found(path) => Some(path.to_path_buf()),
                        _ => None,
                    },
                    _ => None,
                },
            };
            if let Some(target) = target.filter(|target| target != source) {
                index
                    .incoming
                    .entry(target)
                    .or_default()
                    .entry(source.clone())
                    .or_default()
                    .push(link.clone());
            }
        }
    }
    Arc::new(index)
}

enum Changes {
    All,
    Paths(BTreeSet<PathBuf>),
}

#[derive(Default)]
pub(crate) struct State {
    pub(in crate::app) root: Option<PathBuf>,
    pub(crate) index: Option<Arc<Index>>,
    queued: Option<Changes>,
    response: Option<mpsc::Receiver<Arc<Index>>>,
}

impl App {
    /// 笔记库链接索引已就绪时，用内存表快速确认库内 `.md` 路径存在，避免首帧绘制时主线程同步 `stat`。
    /// 索引中未命中、索引尚未就绪或路径不在索引覆盖范围内时返回 `None`，由调用方回退到文件系统检查，
    /// 保证新建文件尚未完成增量扫描时不会误报断链。
    pub(crate) fn indexed_note_exists(&self, target: &Path) -> Option<bool> {
        let root = self.active_folder()?;
        if self.note_links.root.as_deref() != Some(root)
            || self.note_links.response.is_some()
            || self.note_links.queued.is_some()
        {
            return None;
        }
        let index = self.note_links.index.as_ref()?;
        let normalized = normalize_path(target)?;
        let rel = normalized.strip_prefix(root).ok()?;
        if rel
            .components()
            .any(|part| part.as_os_str().to_string_lossy().starts_with('.'))
        {
            return None;
        }
        let is_md = normalized
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
        (is_md && index.has_note(&normalized)).then_some(true)
    }

    pub(crate) fn ensure_note_links(&mut self) {
        let Some(root) = self.active_folder() else {
            return;
        };
        if self.note_links.root.as_deref() != Some(root) {
            self.note_links = State {
                root: Some(root.to_path_buf()),
                queued: Some(Changes::All),
                ..State::default()
            };
            self.start_note_links();
        }
    }

    pub(in crate::app) fn note_links_changed(&mut self, rescan: bool, paths: &[PathBuf]) {
        let Some(root) = self.note_links.root.as_deref() else {
            return;
        };
        if self.active_folder() != Some(root) {
            return;
        }
        if rescan {
            self.note_links.queued = Some(Changes::All);
        } else if !matches!(self.note_links.queued, Some(Changes::All)) {
            let paths: BTreeSet<_> = paths
                .iter()
                .filter(|p| {
                    p.strip_prefix(root).is_ok_and(|path| {
                        path.components()
                            .all(|part| !part.as_os_str().to_string_lossy().starts_with('.'))
                    })
                })
                .cloned()
                .collect();
            if paths.is_empty() {
                return;
            }
            match &mut self.note_links.queued {
                Some(Changes::Paths(pending)) => pending.extend(paths),
                _ => self.note_links.queued = Some(Changes::Paths(paths)),
            }
        }
        self.start_note_links();
    }

    fn start_note_links(&mut self) {
        if self.note_links.response.is_some() {
            return;
        }
        let Some(root) = self.note_links.root.clone() else {
            return;
        };
        let Some(changes) = self.note_links.queued.take() else {
            return;
        };
        let previous = self.note_links.index.clone();
        let (send, receive) = mpsc::channel();
        self.note_links.response = Some(receive);
        self.spawn_then(BackgroundJob::NoteLinksScanned, move || {
            let _ = send.send(update(&root, previous.as_ref(), changes));
        });
    }

    pub(crate) fn poll_note_links(&mut self) {
        if let Some(index) = self
            .note_links
            .response
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.note_links.response = None;
            if self.note_links.queued.is_none()
                && self
                    .note_links
                    .index
                    .as_ref()
                    .is_none_or(|prev| prev.report != index.report)
                && let Some(message) = index
                    .report
                    .warning(plinth_i18n::t!("workspace-backlinks-incomplete"))
            {
                self.notify(NoticeKind::Warning, message);
            }
            if self
                .note_links
                .index
                .as_ref()
                .is_some_and(|old| Arc::ptr_eq(old, &index))
            {
                self.start_note_links();
                return;
            }
            self.note_links.index = Some(index);
            // 只有嵌入解析结果发生改变时，预探测才会使旧排版失效。
            self.preview.markdown.preprobed_key = None;
            self.preview.markdown.links.clear();
            self.request_redraw();
            self.start_note_links();
        }
    }

    pub(super) fn sidebar_index(&self) -> Option<&Arc<Index>> {
        let state = &self.note_links;
        if state.root.as_deref() != Some(self.active_folder()?)
            || state.response.is_some()
            || state.queued.is_some()
        {
            return None;
        }
        state.index.as_ref()
    }

    fn note_links_target_path(&self) -> Option<(PathBuf, PathBuf)> {
        let root = self.active_folder()?;
        if self.note_links.root.as_deref() != Some(root)
            || self.note_links.response.is_some()
            || self.note_links.queued.is_some()
            || !self.note_links.index.as_ref()?.report.complete()
        {
            return None;
        }
        let path = self
            .editor
            .active()
            .filter(|d| !d.is_pending())
            .and_then(|d| d.path.as_deref())?;
        if !plinth_preview::markdown::is_markdown(path) {
            return None;
        }
        let normalized = normalize_path(path).and_then(|norm| {
            if norm.starts_with(root) {
                Some(norm)
            } else if let (Ok(canon_root), Ok(canon_path)) = (
                plinth_config::files::canonicalize(root),
                plinth_config::files::canonicalize(&norm),
            ) {
                canon_path
                    .strip_prefix(&canon_root)
                    .ok()
                    .map(|rel| root.join(rel))
            } else {
                None
            }
        })?;
        Some((root.to_path_buf(), normalized))
    }

    /// Returns the indexed incoming backlinks to the active Markdown note, or `None` while unavailable.
    pub(crate) fn active_backlinks(&self) -> Option<Vec<BacklinkEntry>> {
        let (root, target) = self.note_links_target_path()?;
        let index = self.note_links.index.as_ref()?;
        let Some(incoming) = index.backlinks(&target) else {
            return Some(Vec::new());
        };
        let mut entries: Vec<BacklinkEntry> = incoming
            .iter()
            .map(|(source, citations)| {
                let raw_name = plinth_editor::display_name(source);
                let title = self.note_display_name(&raw_name).to_owned();
                let folder = source
                    .strip_prefix(&root)
                    .ok()
                    .and_then(Path::parent)
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                BacklinkEntry {
                    path: source.clone(),
                    title,
                    folder,
                    count: citations.len(),
                }
            })
            .collect();
        entries.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });
        Some(entries)
    }

    /// Returns the number of incoming backlinks to the active Markdown note, if the index is ready.
    pub(crate) fn active_backlink_count(&self) -> Option<usize> {
        let (_, target) = self.note_links_target_path()?;
        let index = self.note_links.index.as_ref()?;
        Some(index.backlinks(&target).map_or(0, BTreeMap::len))
    }
}

/// Summary row for one linking note in the sidebar backlinks list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BacklinkEntry {
    pub(crate) path: PathBuf,
    pub(crate) title: String,
    pub(crate) folder: String,
    pub(crate) count: usize,
}

impl App {
    pub(super) fn saved_outlinks(&self) -> Option<&[Citation]> {
        let (_, path) = self.note_links_target_path()?;
        Some(&self.sidebar_index()?.notes.get(&path)?.links)
    }
}

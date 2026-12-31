//! Keep the source token for every occurrence, but authorize and read each file once.
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use plinth_backend::fs::{self, Metadata};
use plinth_config::files::canonicalize;
use plinth_core::{Change, EditKind, Transaction, edit::shift_selection};
use plinth_editor::{Document, DocumentId};
use plinth_preview::links::{local_target, normalize_path};
use plinth_preview::markdown::convert;
use plinth_preview::note_links::{
    Destination, DestinationSyntax, ReferenceKind, RewriteScope, rewrite_targets,
};

use super::{App, Book, Failure, Profile};

pub(super) const DOCUMENT_LIMIT: usize = 8 * 1024 * 1024;
const FILE_LIMIT: u64 = 20 * 1024 * 1024;
const TOTAL_LIMIT: u64 = 128 * 1024 * 1024;
pub(super) const COUNT_LIMIT: usize = 100;
const REFERENCE_LIMIT: usize = 1000;

#[derive(Clone, PartialEq)]
pub(super) struct Scope {
    pub profile: Arc<Profile>,
    id: DocumentId,
    pub path: PathBuf,
    root: Option<PathBuf>,
    custom_folder: Option<PathBuf>,
    revision: u64,
    excludes: Arc<[String]>,
    pub origin_version: Option<u64>,
    pub keep_local: bool,
}

impl Scope {
    pub(super) fn capture(app: &App) -> Option<Self> {
        let doc = app.editor.active()?;
        let path = doc.path.as_ref()?;
        if !app.markdown_writing()
            || plinth_backend::is_remote(path)
            || doc
                .edit_blocked(&plinth_editor::Command::Paste(String::new()))
                .is_some()
            || doc.text().rope()?.len_bytes() > DOCUMENT_LIMIT
        {
            return None;
        }
        Some(Self {
            profile: Arc::new(Book::load().ok()?.current().clone()),
            id: doc.id,
            path: path.clone(),
            root: app.workspace_folder_of(path),
            custom_folder: (!app.image_workspace_override()
                && app.image_destination().0 == plinth_editor::paste::ImageLocation::Custom)
                .then(|| app.markdown_image_folder())
                .flatten(),
            revision: doc.revision,
            excludes: Arc::from(app.config.files_exclude.as_slice()),
            origin_version: None,
            keep_local: true,
        })
    }

    pub(super) fn boundary(&self) -> Option<&Path> {
        self.root.as_deref().or_else(|| self.path.parent())
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Plan {
    pub scope: Scope,
    pub port: u16,
    pub files: Vec<Image>,
    pub skipped: Skipped,
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Skipped {
    pub outside: usize,
    pub ignored: usize,
    pub unavailable: usize,
    pub unsupported: usize,
    pub oversized: usize,
}

#[derive(Clone, PartialEq)]
pub(super) struct Image {
    pub path: PathBuf,
    boundary: PathBuf,
    excludes: Arc<[String]>,
    stamp: Metadata,
    pub occurrences_len: usize,
    occurrences: Vec<Token>,
    external_copy: bool,
    pub ephemeral: bool,
    pub referenced_elsewhere: bool,
}

#[derive(Clone, PartialEq)]
struct Token {
    range: Range<usize>,
    raw: String,
    syntax: DestinationSyntax,
    original: PathBuf,
}

fn supported(text: &str, d: &Destination) -> bool {
    // A file URL with an authority must not be interpreted as a path on this machine.
    if d.kind != ReferenceKind::Image
        || (d
            .target
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case("file://"))
            && !d.target[7..].starts_with('/'))
    {
        return false;
    }
    match d.syntax {
        DestinationSyntax::Markdown => true,
        DestinationSyntax::Html => {
            matches!(
                text.as_bytes().get(d.source.start.wrapping_sub(1)),
                Some(b'"' | b'\'')
            ) && text.as_bytes().get(d.source.end)
                == text.as_bytes().get(d.source.start.wrapping_sub(1))
        }
        DestinationSyntax::Wiki => false,
    }
}

pub(super) fn local_image(text: &str, document: &Path) -> bool {
    rewrite_targets(text, RewriteScope::DirectImages)
        .iter()
        .any(|d| {
            supported(text, d)
                && local_target(Some(document), &d.target)
                    .is_some_and(|path| plinth_preview::image::inline_subtype(&path).is_some())
        })
}

fn local_path(path: &Path) -> Option<PathBuf> {
    // Never resolve a UNC path through the network or interpret a remote path locally.
    let raw = path.to_string_lossy();
    if !path.is_absolute()
        || plinth_backend::is_remote(path)
        || raw.starts_with("//")
        || raw.starts_with(r"\\")
        || path.components().any(|part| {
            matches!(part, std::path::Component::Normal(n) if n.to_string_lossy().contains(':'))
        })
    {
        return None;
    }
    canonicalize(path).ok()
}

fn resolve(path: &Path, boundary: &Path) -> Option<PathBuf> {
    let resolved = local_path(path)?;
    let rel = resolved.strip_prefix(boundary).ok()?;
    if rel
        .components()
        .any(|part| part.as_os_str().to_string_lossy().starts_with('.'))
        || plinth_preview::image::inline_subtype(&resolved).is_none()
    {
        return None;
    }
    Some(resolved)
}

// Apply the same rules as a workspace walk, including excluded parent directories.
// Build one matcher per scan, and a fresh one just before reading a file.
fn allowed_source<'a>(root: &'a Path, excludes: &[String]) -> impl FnMut(&Path) -> bool + 'a {
    let mut filter = plinth_editor::search_filter(root, excludes);
    move |path| {
        let Some(normalized) = normalize_path(path) else {
            return false;
        };
        let Ok(relative) = normalized.strip_prefix(root) else {
            return false;
        };
        let mut prefix = PathBuf::new();
        for part in relative.components() {
            prefix.push(part);
            if part.as_os_str().to_string_lossy().starts_with('.')
                || !filter(&prefix, prefix != relative)
            {
                return false;
            }
        }
        true
    }
}

pub(super) struct Refresh {
    scope: Scope,
    rope: ropey::Rope,
    changes: Vec<(usize, usize, usize)>,
}

impl Plan {
    pub(super) fn scan(
        scope: Scope,
        port: u16,
        text: &str,
        only: Option<Range<usize>>,
        inserted: Option<&super::InsertedScan>,
    ) -> Option<Self> {
        let boundary = canonicalize(scope.boundary()?).ok()?;
        if boundary.parent().is_none() || !canonicalize(&scope.path).ok()?.starts_with(&boundary) {
            return None;
        }
        // Only this insertion can grant access to its new copies. A saved path in a
        // document or a project preference never grants directory-wide access.
        let external = inserted
            .filter(|ins| {
                ins.profile.auto
                    && ins.profile == *scope.profile
                    && !ins.created_copies.is_empty()
                    && only.is_some()
            })
            .and(scope.custom_folder.as_deref())
            .and_then(local_path)
            .filter(|dir| dir.parent().is_some() && !dir.starts_with(&boundary));
        let mut external_allowed = external
            .as_ref()
            .map(|folder| allowed_source(folder, &scope.excludes));
        let mut allowed = allowed_source(&boundary, &scope.excludes);
        let mut files: Vec<Image> = Vec::new();
        let mut indices = HashMap::new();
        let mut skipped = Skipped::default();
        let mut bytes = 0;
        let mut count = 0;
        for dest in rewrite_targets(text, RewriteScope::DirectImages) {
            if dest.kind != ReferenceKind::Image
                || only
                    .as_ref()
                    .is_some_and(|r| !r.contains(&dest.source.start) || dest.source.end > r.end)
            {
                continue;
            }
            let Some(original) = local_target(Some(&scope.path), &dest.target) else {
                continue;
            };
            count += 1;
            if count > REFERENCE_LIMIT {
                return None;
            }
            if !supported(text, &dest) || plinth_preview::image::inline_subtype(&original).is_none()
            {
                skipped.unsupported += 1;
                continue;
            }
            let Some(path) = local_path(&original) else {
                skipped.unavailable += 1;
                continue;
            };
            let (source_root, expected) = if path.starts_with(&boundary) {
                // Check both names so an ignored symlink cannot expose a visible file.
                if !allowed(&path) || (path != original && !allowed(&original)) {
                    skipped.ignored += 1;
                    continue;
                }
                (&boundary, None)
            } else if let Some(folder) = &external
                && let Some(allow_copy) = &mut external_allowed
                && path.parent() == Some(folder)
                && let Some(normal) = normalize_path(&original)
                && let Some(stamp) = inserted.and_then(|ins| ins.created_copies.get(&normal))
                && normal.file_name() == path.file_name()
            {
                if !allow_copy(&path) {
                    skipped.ignored += 1;
                    continue;
                }
                (folder, Some(stamp))
            } else {
                skipped.outside += 1;
                continue;
            };
            if plinth_preview::image::inline_subtype(&path).is_none() {
                skipped.unsupported += 1;
                continue;
            }
            let index = if let Some(&index) = indices.get(&path) {
                index
            } else {
                let Some(stamp) = fs::symlink_metadata(&path).ok().filter(|m| {
                    m.is_file()
                        && expected.is_none_or(|stamp| stamp == m)
                        && !m.cloud_placeholder
                        && m.unix.is_none_or(|unix| unix.nlink == 1)
                        && m.len > 0
                }) else {
                    skipped.unavailable += 1;
                    continue;
                };
                if stamp.len > FILE_LIMIT {
                    skipped.oversized += 1;
                    continue;
                }
                bytes += stamp.len;
                if files.len() == COUNT_LIMIT || bytes > TOTAL_LIMIT {
                    return None;
                }
                let index = files.len();
                indices.insert(path.clone(), index);
                files.push(Image {
                    path,
                    boundary: source_root.clone(),
                    excludes: scope.excludes.clone(),
                    stamp,
                    occurrences_len: 0,
                    occurrences: Vec::new(),
                    external_copy: expected.is_some(),
                    ephemeral: false,
                    referenced_elsewhere: false,
                });
                index
            };
            files[index].occurrences_len += 1;
            files[index].occurrences.push(Token {
                raw: text[dest.source.clone()].to_owned(),
                range: dest.source,
                syntax: dest.syntax,
                original,
            });
        }
        Some(Self {
            scope,
            port,
            files,
            skipped,
        })
    }

    pub(super) fn retain_inserted(
        &mut self,
        profile: &Profile,
        targets: &[PathBuf],
        created_copies: &HashMap<PathBuf, Metadata>,
    ) {
        if !profile.auto || self.scope.profile.as_ref() != profile || targets.len() > COUNT_LIMIT {
            self.files.clear();
            return;
        }
        let allowed = targets
            .iter()
            .filter_map(|p| canonicalize(p).ok())
            .collect::<std::collections::HashSet<_>>();
        let created = if self.scope.keep_local {
            std::collections::HashSet::new()
        } else {
            created_copies
                .keys()
                .filter_map(|p| canonicalize(p).ok())
                .collect()
        };
        self.files.retain(|file| allowed.contains(&file.path));
        for file in &mut self.files {
            // Other workspaces may share a custom folder. Their references cannot
            // be checked by this workspace's cleanup scan, so preserve those copies.
            file.ephemeral = !file.external_copy && created.contains(&file.path);
        }
    }

    pub(super) fn size(&self) -> String {
        plinth_preview::image::size_label(self.files.iter().map(|file| file.stamp.len).sum())
    }

    pub(super) fn references(&self) -> usize {
        self.files.iter().map(|f| f.occurrences.len()).sum()
    }

    // A switch to another document, lost revision history, or changed authorization invalidates
    // the entire batch. Within the same note, drop just the references the user edited.
    pub(super) fn check(&self, app: &App) -> Result<Option<Refresh>, Failure> {
        if app.upload_port() != Some(self.port) {
            return Err(Failure::Cancelled);
        }
        let mut now = Scope::capture(app).ok_or(Failure::Source)?;
        now.origin_version = self.scope.origin_version;
        now.keep_local = self.scope.keep_local;
        if self.scope.id != now.id
            || self.scope.path != now.path
            || self.scope.root != now.root
            || self.scope.custom_folder != now.custom_folder
            || self.scope.profile != now.profile
            || self.scope.excludes != now.excludes
        {
            return Err(Failure::Source);
        }
        if self.scope.revision == now.revision {
            return Ok(None);
        }
        let doc = app.editor.active().ok_or(Failure::Source)?;
        let changes = doc
            .byte_changes_since(self.scope.revision)
            .ok_or(Failure::Source)?;
        let rope = doc.text().rope().cloned().ok_or(Failure::Source)?;
        Ok(Some(Refresh {
            scope: now,
            rope,
            changes,
        }))
    }

    // Parsing and mapping belong on the worker. The UI checks the resulting
    // revision again when this returns, coalescing edits made during the parse.
    pub(super) fn refresh(
        &mut self,
        Refresh {
            scope: now,
            rope,
            changes,
        }: Refresh,
    ) {
        let source = rope.to_string();
        // Raw text can survive while the user turns a paragraph into a fenced code block.
        let live = rewrite_targets(&source, RewriteScope::DirectImages)
            .into_iter()
            .filter(|d| supported(&source, d))
            .map(|d| (d.source.start, d))
            .collect::<HashMap<_, _>>();
        for file in &mut self.files {
            file.occurrences.retain_mut(|token| {
                for &(at, removed, added) in &changes {
                    if at + removed <= token.range.start {
                        token.range = (token.range.start - removed + added)
                            ..(token.range.end - removed + added);
                    } else if at < token.range.end {
                        return false;
                    }
                }
                live.get(&token.range.start).is_some_and(|d| {
                    d.source == token.range
                        && d.syntax == token.syntax
                        && source.get(token.range.clone()) == Some(token.raw.as_str())
                        && local_target(Some(&now.path), &d.target).as_ref()
                            == Some(&token.original)
                })
            });
        }
        self.scope = now;
    }
}

impl Image {
    pub(super) fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
            .take(72)
            .collect()
    }

    pub(super) fn referenced(&self) -> bool {
        !self.occurrences.is_empty()
    }

    pub(super) fn matches_file(&self) -> bool {
        fs::symlink_metadata(&self.path).ok() == Some(self.stamp)
            && resolve(&self.path, &self.boundary).as_ref() == Some(&self.path)
    }

    fn authorized(&self) -> bool {
        let mut allowed = allowed_source(&self.boundary, &self.excludes);
        self.matches_file()
            && allowed(&self.path)
            && self.occurrences.iter().any(|t| {
                if self.external_copy {
                    // The user-selected folder can itself be an alias. Recheck the exact
                    // copied file through both names, never a symlink at the leaf.
                    return fs::symlink_metadata(&t.original).ok() == Some(self.stamp)
                        && resolve(&t.original, &self.boundary).as_ref() == Some(&self.path);
                }
                t.original == self.path
                    || (allowed(&t.original)
                        && resolve(&t.original, &self.boundary).as_ref() == Some(&self.path))
            })
    }

    pub(super) fn allowed_to_remove(&self) -> bool {
        !self.external_copy && self.authorized()
    }

    pub(super) fn occurrence_count(&self) -> usize {
        self.occurrences.len()
    }

    pub(super) fn read(&self) -> Result<(Vec<u8>, &'static str), Failure> {
        if !self.authorized() {
            return Err(Failure::Source);
        }
        let subtype = plinth_preview::image::inline_subtype(&self.path).ok_or(Failure::Source)?;
        let mut bytes = Vec::with_capacity(self.stamp.len as usize);
        fs::read_checked(&self.path, self.stamp, &mut bytes).map_err(|_| Failure::Source)?;
        if !self.matches_file() || plinth_preview::image::probe_inline(&bytes, subtype).is_none() {
            return Err(Failure::Source);
        }
        Ok((bytes, subtype))
    }

    pub(super) fn replacements(
        &self,
        doc: &Document,
        url: &str,
        changes: &mut Vec<Change>,
    ) -> usize {
        let Some(rope) = doc.text().rope() else {
            return 0;
        };
        if !self.matches_file() {
            return 0;
        }
        let before = changes.len();
        for token in &self.occurrences {
            if (token.original != self.path
                && resolve(&token.original, &self.boundary).as_ref() != Some(&self.path))
                || rope
                    .get_byte_slice(token.range.clone())
                    .is_none_or(|s| s != token.raw.as_str())
            {
                continue;
            }
            let inserted = match token.syntax {
                DestinationSyntax::Html => convert::html_attr(url),
                DestinationSyntax::Markdown if token.raw.starts_with('<') => format!("<{url}>"),
                DestinationSyntax::Markdown => convert::destination(url),
                DestinationSyntax::Wiki => continue,
            };
            changes.push(Change {
                start: rope.byte_to_char(token.range.start),
                removed: token.raw.clone(),
                inserted,
            });
        }
        changes.len() - before
    }
}

pub(super) fn text_references_any(
    text: &str,
    document: Option<&Path>,
    boundary: &Path,
    targets: &std::collections::HashSet<PathBuf>,
) -> bool {
    if targets.is_empty() {
        return false;
    }
    let names: std::collections::HashSet<String> = targets
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    for dest in rewrite_targets(text, RewriteScope::Fragment) {
        if dest.syntax == DestinationSyntax::Wiki {
            let candidate = dest.target.split('#').next().unwrap_or_default().trim();
            if candidate.is_empty() {
                continue;
            }
            if let Some(doc) = document
                && let Some(resolved) =
                    local_target(Some(doc), candidate).and_then(|p| canonicalize(&p).ok())
                && targets.contains(&resolved)
            {
                return true;
            }
            let by_root = canonicalize(boundary.join(candidate)).ok();
            if by_root.is_some_and(|p| targets.contains(&p)) {
                return true;
            }
            let file_part = Path::new(candidate)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| candidate.to_owned());
            if names.contains(&file_part) {
                return true;
            }
            continue;
        }
        if let Some(resolved) = local_target(document, &dest.target)
            && let Ok(canon) = canonicalize(&resolved)
            && targets.contains(&canon)
        {
            return true;
        }
    }
    false
}

pub(super) fn mark_referenced_in_closed_notes(
    plan: &mut Plan,
    results: &[Result<String, Failure>],
) {
    if plan.scope.keep_local {
        return;
    }
    let candidates: std::collections::HashSet<PathBuf> = plan
        .files
        .iter()
        .zip(results)
        .filter(|(file, res)| file.ephemeral && res.is_ok())
        .map(|(file, _)| file.path.clone())
        .collect();
    if candidates.is_empty() {
        return;
    }
    let Some(boundary) = plan.scope.boundary().and_then(|b| canonicalize(b).ok()) else {
        for file in &mut plan.files {
            file.referenced_elsewhere = true;
        }
        return;
    };
    let active_canon = canonicalize(&plan.scope.path).ok();
    let mut report = crate::app::workspace::scan::ScanReport::default();
    let notes = crate::app::workspace::scan::visible_note_paths(&boundary, &mut report);
    if !report.complete() {
        for file in &mut plan.files {
            if candidates.contains(&file.path) {
                file.referenced_elsewhere = true;
            }
        }
        return;
    }
    for note_path in notes {
        if active_canon
            .as_ref()
            .is_some_and(|active| canonicalize(&note_path).ok().as_ref() == Some(active))
        {
            continue;
        }
        let Ok(loaded) = crate::app::workspace::note_io::read_complete_note(&note_path) else {
            // Fail closed: an unreadable note might reference the file.
            for file in &mut plan.files {
                if candidates.contains(&file.path) {
                    file.referenced_elsewhere = true;
                }
            }
            return;
        };
        let note_canon = canonicalize(&note_path).unwrap_or(note_path);
        for dest in rewrite_targets(&loaded.text, RewriteScope::Fragment) {
            if dest.syntax == DestinationSyntax::Wiki {
                let candidate = dest.target.split('#').next().unwrap_or_default().trim();
                if candidate.is_empty() {
                    continue;
                }
                let file_part = Path::new(candidate)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| candidate.to_owned());
                for file in &mut plan.files {
                    if !candidates.contains(&file.path) {
                        continue;
                    }
                    let matched_name = file
                        .path
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy() == file_part);
                    let matched_path = local_target(Some(&note_canon), candidate)
                        .and_then(|p| canonicalize(&p).ok())
                        .is_some_and(|p| p == file.path)
                        || canonicalize(boundary.join(candidate))
                            .ok()
                            .is_some_and(|p| p == file.path);
                    if matched_name || matched_path {
                        file.referenced_elsewhere = true;
                    }
                }
            } else if let Some(resolved) = local_target(Some(&note_canon), &dest.target)
                && let Ok(canon) = canonicalize(&resolved)
                && candidates.contains(&canon)
            {
                for file in &mut plan.files {
                    if file.path == canon {
                        file.referenced_elsewhere = true;
                    }
                }
            }
        }
    }
}

pub(super) fn commit(doc: &mut Document, mut changes: Vec<Change>) {
    if changes.is_empty() {
        return;
    }
    changes.sort_unstable_by_key(|c| std::cmp::Reverse(c.start));
    let after = shift_selection(doc.selection, &changes);
    let mut tx = Transaction::new(changes, doc.selection, after, EditKind::Other);
    tx.extra_before = doc.extra_selections().to_vec();
    tx.extra_after = tx
        .extra_before
        .iter()
        .map(|&s| shift_selection(s, &tx.changes))
        .collect();
    doc.apply(tx);
}

/// Amend `origin_version` with `changes` so Undo never reverts to a deleted
/// local attachment copy. Falls back to `commit` and returns `false` when the
/// origin transaction cannot be amended safely.
pub(super) fn commit_amending(
    doc: &mut Document,
    mut changes: Vec<Change>,
    origin_version: u64,
) -> bool {
    if changes.is_empty() {
        return false;
    }
    changes.sort_unstable_by_key(|c| std::cmp::Reverse(c.start));
    let after = shift_selection(doc.selection, &changes);
    let mut tx = Transaction::new(changes, doc.selection, after, EditKind::Other);
    tx.extra_before = doc.extra_selections().to_vec();
    tx.extra_after = tx
        .extra_before
        .iter()
        .map(|&s| shift_selection(s, &tx.changes))
        .collect();
    if doc.amend_since(origin_version, tx.clone()) {
        true
    } else {
        doc.apply(tx);
        false
    }
}

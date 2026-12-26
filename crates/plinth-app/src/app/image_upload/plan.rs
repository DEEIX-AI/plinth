//! Keep the source token for every occurrence, but authorize and read each file once.
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use plinth_backend::fs::{self, Metadata};
use plinth_config::files::canonicalize;
use plinth_core::{Change, EditKind, Transaction, edit::shift_selection};
use plinth_editor::{Document, DocumentId};
use plinth_preview::links::local_target;
use plinth_preview::markdown::convert;
use plinth_preview::note_links::{
    Destination, DestinationSyntax, ReferenceKind, RewriteScope, rewrite_targets,
};

use super::{App, Failure};

pub(super) const DOCUMENT_LIMIT: usize = 8 * 1024 * 1024;
const FILE_LIMIT: u64 = 20 * 1024 * 1024;
const TOTAL_LIMIT: u64 = 128 * 1024 * 1024;
const COUNT_LIMIT: usize = 100;
const REFERENCE_LIMIT: usize = 1000;

#[derive(Clone, PartialEq)]
pub(super) struct Scope {
    id: DocumentId,
    path: PathBuf,
    root: Option<PathBuf>,
    revision: u64,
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
            id: doc.id,
            path: path.clone(),
            root: app.workspace_folder_of(path),
            revision: doc.revision,
        })
    }

    fn boundary(&self) -> Option<&Path> {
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
    pub unavailable: usize,
    pub unsupported: usize,
    pub oversized: usize,
}

#[derive(Clone, PartialEq)]
pub(super) struct Image {
    pub path: PathBuf,
    boundary: PathBuf,
    stamp: Metadata,
    occurrences: Vec<Token>,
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

fn resolve(path: &Path, boundary: &Path) -> Option<PathBuf> {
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
    let resolved = canonicalize(path).ok()?;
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

impl Plan {
    pub(super) fn scan(
        scope: Scope,
        port: u16,
        text: &str,
        only: Option<Range<usize>>,
    ) -> Option<Self> {
        let boundary = canonicalize(scope.boundary()?).ok()?;
        if boundary.parent().is_none() || !canonicalize(&scope.path).ok()?.starts_with(&boundary) {
            return None;
        }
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
            let Some(path) = resolve(&original, &boundary) else {
                skipped.unavailable += 1;
                continue;
            };
            let index = if let Some(&index) = indices.get(&path) {
                index
            } else {
                let Some(stamp) = fs::symlink_metadata(&path).ok().filter(|m| {
                    m.is_file()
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
                    boundary: boundary.clone(),
                    stamp,
                    occurrences: Vec::new(),
                });
                index
            };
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

    pub(super) fn size(&self) -> String {
        plinth_preview::image::size_label(self.files.iter().map(|file| file.stamp.len).sum())
    }

    pub(super) fn references(&self) -> usize {
        self.files.iter().map(|f| f.occurrences.len()).sum()
    }

    // A switch to another document, lost revision history, or changed authorization invalidates
    // the entire batch. Within the same note, drop just the references the user edited.
    pub(super) fn refresh(&mut self, app: &App) -> bool {
        if app.upload_port() != Some(self.port) {
            return false;
        }
        let Some(now) = Scope::capture(app) else {
            return false;
        };
        if self.scope.id != now.id || self.scope.path != now.path || self.scope.root != now.root {
            return false;
        }
        if self.scope.revision == now.revision {
            return true;
        }
        let Some(doc) = app.editor.active() else {
            return false;
        };
        let Some(changes) = doc.byte_changes_since(self.scope.revision) else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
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
        true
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

    fn matches_file(&self) -> bool {
        fs::symlink_metadata(&self.path).ok() == Some(self.stamp)
            && resolve(&self.path, &self.boundary).as_ref() == Some(&self.path)
    }

    pub(super) fn read(&self) -> Result<(Vec<u8>, &'static str), Failure> {
        if !self.referenced()
            || !self.matches_file()
            || !self.occurrences.iter().any(|t| {
                t.original == self.path
                    || resolve(&t.original, &self.boundary).as_ref() == Some(&self.path)
            })
        {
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

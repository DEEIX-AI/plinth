//! Download one distinct image at a time. Only the editor can authorize the next
//! request or publish the bytes into a workspace.
use std::ops::Range;
use std::sync::mpsc;

use plinth_core::{Change, EditKind, Transaction, edit::shift_selection};
use plinth_editor::Document;
use plinth_preview::note_links::{DestinationSyntax, ReferenceKind, RewriteScope, rewrite_targets};

use super::*;

type Fetch = fn(&str) -> Result<Vec<u8>, String>;

struct Target {
    url: String,
    source: Range<usize>,
}

struct RemotePaste {
    doc_id: DocumentId,
    document: PathBuf,
    root: Option<PathBuf>,
    folder: PathBuf,
    owner: Option<PathBuf>,
    boundary: Option<PathBuf>,
    revision: u64,
    start_byte: usize,
    text: String,
    targets: Vec<Target>,
    fetch: Fetch,
}

pub(crate) struct PasteLocalizeResult {
    paste: RemotePaste,
    bytes: Option<Vec<u8>>,
}

impl RemotePaste {
    fn capture(app: &App, (doc_id, start): (DocumentId, usize), fetch: Fetch) -> Option<Self> {
        if !app.effective_image_localize_remote() {
            return None;
        }
        let doc = app.editor.active()?;
        let end = doc.selection.from();
        if doc.id != doc_id || end <= start || doc.highlighter.language().id != "markdown" {
            return None;
        }
        let text = doc.text().substring(start, end);
        if !text
            .as_bytes()
            .windows(7)
            .any(|w| w.eq_ignore_ascii_case(b"http://"))
            && !text
                .as_bytes()
                .windows(8)
                .any(|w| w.eq_ignore_ascii_case(b"https://"))
        {
            return None;
        }
        let folder = app.markdown_image_folder()?;
        Some(Self {
            doc_id,
            document: doc.path.clone()?,
            root: app.active_folder().map(Path::to_owned),
            owner: app.workspace_folder_of(&folder),
            folder,
            boundary: app.image_boundary().map(Path::to_owned),
            revision: doc.revision,
            start_byte: doc.text().rope()?.char_to_byte(start),
            text,
            targets: Vec::new(),
            fetch,
        })
    }

    fn download(mut self) -> Option<PasteLocalizeResult> {
        if self.targets.is_empty() {
            // Use the same source spans as cross-document paste. Skip definitions
            // (possibly shared with ordinary links), code, HTML and wiki links.
            self.targets = rewrite_targets(&self.text, RewriteScope::Document)
                .into_iter()
                .filter(|d| {
                    d.syntax == DestinationSyntax::Markdown
                        && d.kind == ReferenceKind::Image
                        && self.text[..d.source.start].trim_end().ends_with("](")
                })
                .filter_map(|d| {
                    Some(Target {
                        url: normalize_http_scheme(&d.target)?,
                        source: d.source,
                    })
                })
                .collect();
        }
        let bytes = (self.fetch)(&self.targets.first()?.url).ok();
        Some(PasteLocalizeResult { paste: self, bytes })
    }

    /// Move the original span through unrelated edits. An overlapping edit,
    /// reload or a gap in the log invalidates the result, even after undo.
    fn revalidate(&mut self, app: &App) -> Option<()> {
        let doc = app.editor.active()?;
        if doc.id != self.doc_id
            || doc.path.as_ref() != Some(&self.document)
            || !doc.edits_text()
            || doc.edit_blocked(&Command::Paste(String::new())).is_some()
            || !app.effective_image_localize_remote()
            || app.active_folder() != self.root.as_deref()
            || app.markdown_image_folder().as_ref() != Some(&self.folder)
            || app.workspace_folder_of(&self.folder) != self.owner
            || app.image_boundary() != self.boundary.as_deref()
        {
            return None;
        }
        if doc.revision != self.revision {
            for (at, removed, added) in doc.byte_changes_since(self.revision)? {
                if at + removed <= self.start_byte {
                    self.start_byte = self.start_byte - removed + added;
                } else if at < self.start_byte + self.text.len() {
                    return None;
                }
            }
        }
        let rope = doc.text().rope()?;
        (rope.get_byte_slice(self.start_byte..self.start_byte + self.text.len())?
            == self.text.as_str())
        .then_some(())
    }

    /// Replace only the URL tokens. Keep titles, unrelated cursors, and the
    /// byte offsets of later downloads in this same paste intact.
    fn replace(&mut self, doc: &mut Document, url: &str, link: &str) {
        let mut changes = Vec::new();
        let mut updated = String::with_capacity(self.text.len());
        let mut cursor = 0;
        let Some(rope) = doc.text().rope() else {
            return;
        };
        self.targets.retain_mut(|target| {
            let span = &mut target.source;
            updated.push_str(&self.text[cursor..span.start]);
            cursor = span.end;
            let raw = &self.text[span.clone()];
            if target.url != url {
                let start = updated.len();
                updated.push_str(raw);
                *span = start..updated.len();
                return true;
            }
            updated.push_str(link);
            changes.push(Change {
                start: rope.byte_to_char(self.start_byte + span.start),
                removed: raw.to_owned(),
                inserted: link.to_owned(),
            });
            false
        });
        updated.push_str(&self.text[cursor..]);
        self.text = updated;
        changes.reverse();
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
}

impl App {
    #[cfg(not(test))]
    pub(super) fn maybe_schedule_remote_image_localization(
        &mut self,
        before: Option<(DocumentId, usize)>,
    ) {
        let Some(job) = before
            .and_then(|pos| RemotePaste::capture(self, pos, crate::app::import::curl_fetch_image))
        else {
            return;
        };
        if !self.image_folder_allowed(&job.folder) {
            self.notify(
                NoticeKind::Warning,
                t!("editor-image-folder-unsafe").to_owned(),
            );
            return;
        }
        self.queue_remote_image(job);
    }

    fn queue_remote_image(&mut self, job: RemotePaste) {
        let (tx, rx) = mpsc::channel();
        self.tasks.paste_localize_rxs.push(rx);
        self.spawn_blocking_then(BackgroundJob::PasteImagesLocalized, move || {
            if let Some(result) = job.download() {
                let _ = tx.send(result);
            }
        });
    }

    pub(in crate::app) fn poll_paste_localized(&mut self) {
        let mut finished = Vec::new();
        self.tasks
            .paste_localize_rxs
            .retain(|rx| match rx.try_recv() {
                Ok(result) => {
                    finished.push(result);
                    false
                }
                Err(mpsc::TryRecvError::Empty) => true,
                Err(mpsc::TryRecvError::Disconnected) => false,
            });
        for result in finished {
            if let Some(next) = self.apply_remote_image(result) {
                self.queue_remote_image(next);
            }
        }
    }

    fn apply_remote_image(&mut self, result: PasteLocalizeResult) -> Option<RemotePaste> {
        let PasteLocalizeResult { mut paste, bytes } = result;
        paste.revalidate(self)?;
        let url = paste.targets.first()?.url.clone();
        if let Some(bytes) = bytes {
            let dir = paste.document.parent()?;
            let mut filename = inferred_remote_image_name(&url, &bytes);
            if let Some(template) = self.effective_image_name().filter(|n| !n.trim().is_empty())
                && let Some((_, extension)) = filename.rsplit_once('.')
            {
                let name = paste::image_name(&paste.document, Some(template), local_stamp);
                filename = format!("{}.{extension}", name.strip_suffix(".png").unwrap_or(&name));
            }
            let lock = match self.lock_image_folder(&paste.folder) {
                Ok(lock) => lock,
                Err(error) => {
                    self.notify(NoticeKind::Warning, error);
                    return None;
                }
            };
            let options = self.image_link_options();
            let doc = self.editor.active_mut()?;
            let saved = match paste::save_image(&paste.folder, &filename, &bytes) {
                Ok(path) => path,
                Err(error) => {
                    self.notify(
                        NoticeKind::Error,
                        t!("editor-paste-image-save-failed", error = error.to_string()),
                    );
                    return None;
                }
            };
            let link = paste::format_link_target_escaped(
                Some(dir),
                paste.root.as_deref(),
                &saved,
                options.style,
                options.escape_url,
            );
            let mut created = vec![saved];
            created.extend((paste.folder != dir).then(|| paste.folder.clone()));
            paste.replace(doc, &url, &link);
            drop(lock);
            self.files_created(created);
            self.request_redraw();
        } else {
            paste.targets.retain(|target| target.url != url);
        }
        paste.revision = self.editor.active()?.revision;
        (!paste.targets.is_empty()).then_some(paste)
    }
}

const MAX_REMOTE_IMAGE_STEM_BYTES: usize = 64;

fn normalize_http_scheme(url: &str) -> Option<String> {
    if url
        .get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case("http://"))
    {
        Some(format!("http://{}", &url[7..]))
    } else if url
        .get(..8)
        .is_some_and(|head| head.eq_ignore_ascii_case("https://"))
    {
        Some(format!("https://{}", &url[8..]))
    } else {
        None
    }
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for &b in bytes {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    &s[..end]
}

fn inferred_remote_image_name(url: &str, bytes: &[u8]) -> String {
    let no_frag = url.split('#').next().unwrap_or(url);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    let last_seg = no_query.rsplit('/').next().unwrap_or("");
    let raw_stem = Path::new(last_seg)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let stem: String = raw_stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = stem.trim_matches('-');
    let stem = if trimmed.is_empty() {
        "remote-image".to_owned()
    } else if trimmed.len() > MAX_REMOTE_IMAGE_STEM_BYTES {
        let prefix =
            truncate_utf8_bytes(trimmed, MAX_REMOTE_IMAGE_STEM_BYTES).trim_end_matches('-');
        let prefix = if prefix.is_empty() {
            "remote-image"
        } else {
            prefix
        };
        format!("{prefix}-{:08x}", fnv1a_32(url.as_bytes()))
    } else {
        trimmed.to_owned()
    };

    let url_ext = Path::new(last_seg)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|ext| {
            matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif"
            )
        });
    let ext = url_ext.unwrap_or_else(|| sniff_image_ext(bytes).to_owned());
    format!("{stem}.{ext}")
}

fn sniff_image_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "gif"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        let head = std::str::from_utf8(&bytes[..bytes.len().min(256)])
            .unwrap_or("")
            .to_ascii_lowercase();
        if head.contains("<svg") { "svg" } else { "png" }
    }
}

#[cfg(test)]
mod tests;

use super::load::{Response, git};
use super::*;
use crate::app::workspace::local_history::protect_snapshot;
use plinth_config::review::{INLINE_LIMIT, TEXT_LIMIT};
use plinth_editor::diff_view::{DiffSide, DiffView, RIGHT};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Intent {
    Preview,
    Compare,
    Restore,
}

/// Git objects and review-store objects already have content addresses.
/// Plain snapshots must still match the exact text the user previewed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Immutable,
    Snapshot(plinth_editor::FileRevision),
}

pub(super) struct Read {
    selected: usize,
    target: Option<Target>,
    title: String,
    source: Option<(DocumentId, u64)>,
    value: Prepared,
    name: String,
}

use plinth_editor::RevisionView;

enum Prepared {
    Preview(RevisionView),
    Restore { draft: String, text: String },
}

fn label(entry: &RevisionEntry) -> String {
    format!(
        "{} · {}",
        source_label(&entry.source),
        format_timestamp(entry.timestamp_ms)
    )
}

fn editable(doc: &plinth_editor::Document) -> bool {
    doc.edits_text()
        && doc.text_editable()
        && doc.readonly_reason().is_none()
        && !doc.is_pending()
        && !doc.in_conflict()
}

impl App {
    pub(super) fn history_return(&mut self) {
        let p = &self.history.inspector.panel;
        if let Some((id, _)) = p.binding.as_ref().and_then(|b| b.doc.as_ref())
            && let Some(index) = self.editor.index_of(*id)
            && self.editor.active != Some(index)
        {
            self.activate_tab(index);
        }
    }

    pub(super) fn history_read(&mut self, intent: Intent) {
        let p = &self.history.inspector.panel;
        let Some(selected) = p.selected else { return };
        if intent != Intent::Preview
            && (p.loading()
                || p.preview.is_none()
                || p.preview != self.editor.active().map(|d| d.id))
        {
            return;
        }
        if intent == Intent::Restore && !p.can_restore() {
            return;
        }
        let store = p.store.clone();
        let expected = p.preview_target;
        let (entry, name) = match p.scope {
            Scope::File => {
                let Some(e) = p.entries.get(selected) else {
                    return;
                };
                let Some(path) = p.file() else { return };
                (e.clone(), plinth_editor::display_name(path).into_owned())
            }
            Scope::Files(ts) if intent == Intent::Preview => {
                let Some((name, hash)) = p.files.get(selected) else {
                    return;
                };
                (
                    RevisionEntry {
                        timestamp_ms: ts,
                        source: Source::Local(RevisionKind::Archive, hash.clone()),
                        note: None,
                        author: None,
                    },
                    name.clone(),
                )
            }
            _ => return,
        };
        let anchor = p
            .anchor
            .filter(|&i| i != selected)
            .and_then(|i| p.entries.get(i))
            .filter(|_| intent == Intent::Compare)
            .cloned();
        let title = label(&entry);
        let mut current = None;
        let mut source = None;
        let mut disk = None;
        if intent == Intent::Restore || (intent == Intent::Compare && anchor.is_none()) {
            let Some((id, path)) = p.binding.as_ref().and_then(|b| b.doc.as_ref()) else {
                return;
            };
            let Some(doc) = self
                .editor
                .document(*id)
                .filter(|d| d.path.as_ref() == Some(path))
            else {
                return;
            };
            if intent == Intent::Restore && (!editable(doc) || self.saving(*id)) {
                self.notify(NoticeKind::Warning, t!("history-busy"));
                return;
            }
            let compare = intent == Intent::Compare;
            let limit = if compare { INLINE_LIMIT } else { TEXT_LIMIT };
            let draft = match archive::capture(doc.text(), limit) {
                Ok(Some(content)) => content,
                Ok(None) if compare => {
                    self.notify(NoticeKind::Warning, t!("workspace-review-whole"));
                    return;
                }
                _ => {
                    self.notify(NoticeKind::Warning, t!("history-unavailable"));
                    return;
                }
            };
            source = Some((*id, doc.revision));
            current = Some((path.clone(), draft));
            disk = doc.disk_revision();
        }
        let restoring = p.file().filter(|_| intent == Intent::Restore);
        let authorized = restoring
            .and_then(|path| self.review_document_store(path))
            .cloned();
        let workspace = restoring.and_then(|path| self.workspace_folder_of(path));
        let snapshots = self.local_history_root();
        self.history_job(move |cancel| {
            let git = (matches!(entry.source, Source::Git(..))
                || anchor
                    .as_ref()
                    .is_some_and(|e| matches!(e.source, Source::Git(..))))
            .then(git)
            .flatten();
            let read = |e: &RevisionEntry| -> Result<Option<String>, String> {
                let mut text = e.preview(store.as_ref(), git.as_ref(), cancel)?;
                if let Some(body) = &mut text
                    && body.starts_with('\u{feff}')
                {
                    body.remove(0);
                }
                Ok(text)
            };
            let text = read(&entry)?;
            let target = text.as_ref().map(|body| match entry.source {
                Source::Snapshot(..) => {
                    Target::Snapshot(plinth_editor::FileRevision::of(body.as_bytes()))
                }
                _ => Target::Immutable,
            });
            if intent != Intent::Preview && target != expected {
                return Err(t!("history-unavailable").to_owned());
            }
            let current = match current {
                Some((path, content)) => Some((
                    path,
                    Self::history_draft(&content).ok_or(t!("history-unavailable"))?,
                )),
                None => None,
            };
            let value = match intent {
                Intent::Preview => Prepared::Preview(RevisionView::Text(ropey::Rope::from_str(
                    text.as_deref().unwrap_or(t!("history-missing")),
                ))),
                Intent::Compare => {
                    let base = anchor.is_some();
                    let pair = if let Some(anchor) = anchor {
                        (label(&anchor), read(&anchor)?)
                    } else {
                        (
                            t!("history-current").to_owned(),
                            current.map(|(_, draft)| draft),
                        )
                    };
                    if text
                        .iter()
                        .chain(pair.1.iter())
                        .any(|s| s.len() > INLINE_LIMIT)
                    {
                        return Err(t!("workspace-review-whole").to_owned());
                    }
                    let lang = plinth_syntax::detect(&name);
                    let side = |title: String, text: &Option<String>| {
                        DiffSide::new(title, text.as_deref().unwrap_or_default(), None, lang)
                            .with_missing(text.is_none())
                    };
                    let selected = side(title.clone(), &text);
                    let other = side(pair.0, &pair.1);
                    let (left, right) = if base {
                        (other, selected)
                    } else {
                        (selected, other)
                    };
                    Prepared::Preview(RevisionView::Compare(Box::new(DiffView::new(left, right))))
                }
                Intent::Restore => {
                    let (path, draft) = current.ok_or(t!("history-busy"))?;
                    if text.as_ref().is_none_or(|s| s.len() > TEXT_LIMIT) || cancel.is_cancelled() {
                        return Err(t!("history-unavailable").to_owned());
                    }
                    // Never write through the read-only handle used to browse existing versions.
                    // Only protect the document that is about to be replaced.
                    if let Some(store) = authorized {
                        store.protect_document(&path, &draft)
                    } else {
                        let root = snapshots.as_deref().ok_or(t!("history-unavailable"))?;
                        protect_snapshot(root, workspace.as_deref(), &path, &draft)
                    }
                    .map_err(|e| e.to_string())?;
                    if let Some(expected) = disk
                        && plinth_editor::FileRevision::read(&path, TEXT_LIMIT as u64).ok()
                            != Some(expected)
                    {
                        return Err(t!("history-busy").to_owned());
                    }
                    Prepared::Restore {
                        draft,
                        text: text.ok_or(t!("history-unavailable"))?,
                    }
                }
            };
            Ok(Response::Read(Read {
                selected,
                target,
                title,
                source,
                value,
                name,
            }))
        });
    }

    pub(super) fn finish_history_read(&mut self, r: Read) {
        let p = &self.history.inspector.panel;
        if p.selected != Some(r.selected) {
            return;
        }
        if let Some((id, rev)) = r.source
            && self.editor.document(id).is_none_or(|d| d.revision != rev)
        {
            self.notify(NoticeKind::Warning, t!("history-busy"));
            return;
        }
        let view = match r.value {
            Prepared::Preview(view) => view,
            Prepared::Restore { draft, text } => {
                if p.preview.is_none()
                    || p.preview != self.editor.active().map(|d| d.id)
                    || p.preview_target != r.target
                {
                    return;
                }
                let Some((id, rev)) = r.source else {
                    return;
                };
                self.history_return();
                if self
                    .editor
                    .active()
                    .is_none_or(|d| d.id != id || d.revision != rev || !editable(d))
                    || self.saving(id)
                {
                    self.notify(NoticeKind::Warning, t!("history-busy"));
                    return;
                }
                self.focus = Focus::Editor;
                self.apply_history_restore(draft, text, r.title);
                self.load_history();
                return;
            }
        };
        let temporary = p.scope == Scope::File
            && p.temporary()
            && (r.selected == 0
                || (p.anchor == Some(0) && matches!(view, RevisionView::Compare(_))));
        let slot = p.preview;
        let title = format!("{} · {} · {}", t!("history-readonly"), r.name, r.title);
        let index = self.editor.show_revision(slot, &title, view);
        let doc = &mut self.editor.documents[index];
        if let Some(line) = doc
            .diff
            .as_ref()
            .and_then(|v| v.hunk_rows[RIGHT].first())
            .map(|r| r.start)
        {
            crate::app::scroll::set_scroll_line(doc, line.saturating_sub(3) as f64);
        }
        // Other tabs can change the visible timeline while this preview
        // remains open. Its source stays fixed until the slot is reused.
        let panel = &mut self.history.inspector.panel;
        panel.preview = Some(doc.id);
        panel.preview_target = r.target;
        panel.preview_source = panel.binding.as_ref().and_then(|b| b.doc.clone());
        self.history.inspector.temporary_preview = panel
            .preview_source
            .as_ref()
            .filter(|_| temporary)
            .map(|(source, _)| (*source, doc.id));
        self.focus = Focus::Editor;
        self.relayout();
        self.clamp_scroll();
        self.request_redraw();
    }
}

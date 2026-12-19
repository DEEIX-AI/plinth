//! 工作区文件或目录重命名/移动后的缓存和笔记链接同步。

use std::path::{Path, PathBuf};

use plinth_i18n::t;
use plinth_preview::relocate::Relocation;

use super::link_rewrite::{LinkRewriteFile, LinkRewritePlan};
use super::note_io::{LoadedNote, MAX_NOTE_SCAN_BYTES, read_note_file};
use super::*;

impl App {
    /// 本机快照按绝对路径存放。
    pub(super) fn relocate_history(&mut self, from: &Path, to: &Path) {
        if from == to || plinth_backend::fs::is_symlink(to) {
            return;
        }
        let dest = plinth_editor::canonical_path(to);
        let source = plinth_editor::canonical_source(from, &dest);
        let local = self
            .local_history_root()
            .map(|root| plinth_config::local_history::relocate(&root, &source, &dest))
            .transpose();
        if let Err(error) = local {
            self.notify(
                NoticeKind::Warning,
                t!(
                    "workspace-local-history-move-failed",
                    error = error.to_string()
                ),
            );
        }
    }

    /// 同步重命名/移动后的预览缓存、断链索引，以及受影响的
    /// `[[双链]]` 与相对 Markdown 链接/图片路径（遵循 `files.autoUpdateLinks` 策略）。
    pub(super) fn relocate_workspace_references(&mut self, from: &Path, to: &Path) {
        self.preview.markdown.relocate_paths(from, to);
        let touched = [from.to_path_buf(), to.to_path_buf()];
        let dir_move = plinth_backend::fs::is_dir(to);
        self.note_links_changed(dir_move, &touched);

        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };
        let root_canon = plinth_editor::canonical_path(&root);
        let to_canon = plinth_editor::canonical_path(to);
        let from_canon = plinth_editor::canonical_source(from, &to_canon);

        let policy = self.auto_update_links_policy();
        if policy == plinth_config::LinkUpdatePolicy::Never {
            return;
        }
        let Some((_from_rel, _to_rel)) =
            relative_pair(&root, &root_canon, from, &from_canon, to, &to_canon)
        else {
            return;
        };

        let plan =
            self.plan_relocated_links(from, to, &root_canon, &from_canon, &to_canon, dir_move);
        if plan.edits.is_empty() {
            return;
        }

        if policy == plinth_config::LinkUpdatePolicy::Ask && self.window.handle.is_some() {
            let files = plan.edits.len();
            let links: usize = plan.edits.iter().map(|e| e.replacements).sum();
            let name = plinth_editor::display_name(&plan.new_path);
            let message = t!("workspace-links-confirm-title", name = name);
            let detail = t!(
                "workspace-links-confirm-detail",
                files = files,
                links = links
            );
            let confirm = t!("workspace-links-confirm-button");
            self.show_confirm(&message, &detail, confirm, move |ok| {
                ok.then(|| UserEvent::ApplyLinkRewrites(Box::new(plan.clone())))
            });
            return;
        }

        self.apply_link_rewrites(plan);
    }

    /// 扫描工作区笔记，构造重命名/移动 `from -> to` 的链接改写计划。
    fn plan_relocated_links(
        &mut self,
        from: &Path,
        to: &Path,
        root_canon: &Path,
        from_canon: &Path,
        to_canon: &Path,
        dir_move: bool,
    ) -> LinkRewritePlan {
        let (edits, warning) = plan_links(
            root_canon,
            from_canon,
            to_canon,
            dir_move,
            |_| true,
            |path| self.note_for_relocate(path),
        );
        if let Some(message) = warning {
            self.notify(NoticeKind::Warning, message);
        }
        LinkRewritePlan {
            old_path: from.to_path_buf(),
            new_path: to.to_path_buf(),
            edits,
        }
    }

    fn note_for_relocate(&self, note_path: &Path) -> Option<LoadedNote> {
        if let Some(doc) = self.editor.documents.iter().find(|doc| {
            doc.holds_file_text()
                && doc.path.as_deref().is_some_and(|p| {
                    p == note_path || plinth_editor::canonical_path(p) == note_path
                })
        }) {
            let text = doc.text().rope()?.to_string();
            let revision = plinth_editor::encoding::encode(&text, doc.encoding)
                .map(|bytes| plinth_editor::FileRevision::of(&bytes))
                .unwrap_or_else(|_| plinth_editor::FileRevision::of(text.as_bytes()));
            return Some(LoadedNote {
                text,
                encoding: doc.encoding,
                revision,
            });
        }
        disk_note(note_path)
    }
}

pub(crate) fn disk_note(path: &Path) -> Option<LoadedNote> {
    let note = read_note_file(path, MAX_NOTE_SCAN_BYTES).ok()?;
    (!note.is_lossy()).then_some(note)
}

/// GUI 在移动后扫描，命令行在移动前扫描。相对链接都按移动后的位置计算。
pub(crate) fn plan_links(
    root: &Path,
    from: &Path,
    to: &Path,
    dir_move: bool,
    mut include: impl FnMut(&Path) -> bool,
    mut read: impl FnMut(&Path) -> Option<LoadedNote>,
) -> (Vec<LinkRewriteFile>, Option<String>) {
    let moving_markdown = !dir_move && is_markdown_file(to);
    let mut skipped = Vec::new();
    let paths = collect_markdown_notes(root, &mut skipped);
    let mut relocation = Relocation::new(root, from, to, moving_markdown);
    for path in &paths {
        relocation.add_note(path);
    }
    let mut edits = Vec::new();
    for path in paths {
        if !include(&path) {
            continue;
        }
        let Some(note) = read(&path) else {
            skipped.push(path);
            continue;
        };
        let dest = if path == from { to } else { &path };
        if let Some((next_text, replacements)) = relocation.rewrite(&note.text, dest) {
            edits.push(LinkRewriteFile {
                path: dest.to_owned(),
                original: note.revision,
                original_text: note.text,
                encoding: note.encoding,
                next_text,
                replacements,
            });
        }
    }
    let warning = skipped.first().map(|path| {
        t!(
            "workspace-links-incomplete",
            count = skipped.len(),
            path = path.display().to_string()
        )
    });
    (edits, warning)
}

fn relative_pair(
    root: &Path,
    root_canon: &Path,
    from: &Path,
    from_canon: &Path,
    to: &Path,
    to_canon: &Path,
) -> Option<(PathBuf, PathBuf)> {
    let strip = |raw: &Path, canon: &Path| {
        canon
            .strip_prefix(root_canon)
            .ok()
            .or_else(|| raw.strip_prefix(root).ok())
            .map(Path::to_path_buf)
    };
    Some((strip(from, from_canon)?, strip(to, to_canon)?))
}

fn collect_markdown_notes(root: &Path, skipped: &mut Vec<PathBuf>) -> Vec<PathBuf> {
    let mut notes = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = plinth_backend::fs::read_dir(&dir) else {
            skipped.push(dir);
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                skipped.push(dir.clone());
                continue;
            };
            let name = entry.name.to_str().unwrap_or_default();
            if name.starts_with('.') || matches!(name, "node_modules" | "target") {
                continue;
            }
            let path = entry.path();
            if entry.kind == plinth_backend::fs::Kind::Dir {
                stack.push(path);
            } else if entry.kind == plinth_backend::fs::Kind::File && is_markdown_file(&path) {
                notes.push(path);
            }
        }
    }
    notes.sort();
    notes
}

fn is_markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

#[test]
fn delayed_link_rewrites_skip_changed_notes_and_still_update_unchanged_ones() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("plinth-delayed-links-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let dir = plinth_config::files::canonicalize(dir).unwrap();
    let old = dir.join("Old.md");
    let new = dir.join("New.md");
    let open = dir.join("open.md");
    let closed = dir.join("closed.md");
    let stable = dir.join("stable.md");
    fs::write(&new, "New\n").unwrap();
    for path in [&open, &closed, &stable] {
        fs::write(path, "See [[Old]]\n").unwrap();
    }
    let mut app = crate::app::snapshot::blank_app(false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.open_path(&dir);
    app.open_path(&open);
    let plan = app.plan_relocated_links(&old, &new, &dir, &old, &new, false);
    assert_eq!(plan.edits.len(), 3);
    fs::write(&closed, "See [[Old]]\nexternal\n").unwrap();
    app.run(plinth_editor::Command::Insert("local\n".into()));
    app.apply_link_rewrites(plan);
    let doc = app.editor.active().unwrap();
    assert!(doc.is_dirty());
    assert_eq!(doc.text().rope().unwrap(), "local\nSee [[Old]]\n");
    assert_eq!(fs::read_to_string(open).unwrap(), "See [[Old]]\n");
    assert_eq!(
        fs::read_to_string(closed).unwrap(),
        "See [[Old]]\nexternal\n"
    );
    assert_eq!(fs::read_to_string(stable).unwrap(), "See [[New]]\n");
    drop(app);
    fs::remove_dir_all(dir).unwrap();
}

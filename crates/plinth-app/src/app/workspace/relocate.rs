//! 工作区文件或目录重命名/移动后的缓存和笔记链接同步。

use std::path::{Path, PathBuf};

use plinth_i18n::t;
use plinth_preview::markdown::is_markdown;
use plinth_preview::relocate::Relocation;

use super::link_rewrite::{LinkRewriteFile, LinkRewritePlan};
use super::note_io::{LoadedNote, NoteReadError};
use super::scan::{ScanReport, visible_note_paths};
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
    pub(in crate::app) fn relocate_workspace_references(&mut self, from: &Path, to: &Path) {
        self.preview.markdown.relocate_paths(from, to);
        let to_canon = plinth_editor::canonical_path(to);
        let from_canon = plinth_editor::canonical_source(from, &to_canon);
        let rebase_one = |path: &Path| -> Option<PathBuf> {
            for (src, dst) in [(from, to), (&from_canon, &to_canon)] {
                if let Ok(rest) = path.strip_prefix(src) {
                    return Some(if rest.as_os_str().is_empty() {
                        dst.to_path_buf()
                    } else {
                        dst.join(rest)
                    });
                }
            }
            None
        };
        let migrated_folds: Vec<(PathBuf, PathBuf)> = self
            .state
            .markdown_folded_headings
            .keys()
            .filter_map(|old| {
                let next = rebase_one(old)?;
                (next != *old).then(|| (old.clone(), next))
            })
            .collect();
        if !migrated_folds.is_empty()
            || self
                .state
                .readonly_files
                .iter()
                .any(|p| rebase_one(p).is_some())
        {
            self.update_state(|state| {
                let moved: Vec<_> = state
                    .readonly_files
                    .iter()
                    .filter_map(|old| rebase_one(old).map(|new| (old.clone(), new)))
                    .collect();
                for (old, new) in moved {
                    state.set_file_readonly(old, false);
                    state.set_file_readonly(new, true);
                }
                for (old, next) in migrated_folds {
                    if let Some(keys) = state.markdown_folded_headings.remove(&old) {
                        state.markdown_folded_headings.insert(next, keys);
                    }
                }
            });
        }
        let touched = [from.to_path_buf(), to.to_path_buf()];
        let dir_move = plinth_backend::fs::is_dir(to);
        self.note_links_changed(dir_move, &touched);

        let Some(root) = self.workspace_folder_of(to) else {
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
            let buttons = vec![
                crate::app::AlertButton::new(confirm),
                crate::app::AlertButton::cancel(t!("workspace-links-skip-button")),
            ];
            self.show_alert(&message, &detail, buttons, None, move |index, _| {
                (index == 0)
                    .then(|| WorkspaceEvent::ApplyLinkRewrites(Box::new(plan.clone())).into())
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
        let destination = plinth_backend::fs::symlink_metadata(to).ok();
        let (edits, report, index) = indexed_links(
            root_canon,
            from_canon,
            to_canon,
            dir_move,
            |_| true,
            |path| self.note_for_relocate(path),
        );
        if let Some(message) = report.warning(t!("workspace-links-incomplete")) {
            self.notify(NoticeKind::Warning, message);
        }
        LinkRewritePlan {
            root: root_canon.to_path_buf(),
            old_path: from.to_path_buf(),
            new_path: to.to_path_buf(),
            destination,
            index,
            edits,
        }
    }

    fn note_for_relocate(&self, note_path: &Path) -> Result<LoadedNote, NoteReadError> {
        if let Some(doc) = self.editor.documents.iter().find(|doc| {
            doc.holds_file_text()
                && doc.path.as_deref().is_some_and(|p| {
                    p == note_path || plinth_editor::canonical_path(p) == note_path
                })
        }) {
            if doc.is_pending() {
                return disk_note(note_path);
            }
            if matches!(
                doc.encoding,
                plinth_editor::Encoding::Lossy | plinth_editor::Encoding::Binary
            ) {
                return Err(NoteReadError::Lossy);
            }
            let text = doc.text().rope().ok_or(NoteReadError::NotFile)?.to_string();
            let revision = plinth_editor::encoding::encode(&text, doc.encoding)
                .map(|bytes| plinth_editor::FileRevision::of(&bytes))
                .unwrap_or_else(|_| plinth_editor::FileRevision::of(text.as_bytes()));
            return Ok(LoadedNote {
                text,
                encoding: doc.encoding,
                revision,
                source: None,
            });
        }
        disk_note(note_path)
    }
}

pub(crate) use super::note_io::read_complete_note as disk_note;

/// GUI 在移动后扫描，命令行在移动前扫描。相对链接都按移动后的位置计算。
pub(crate) fn plan_links(
    root: &Path,
    from: &Path,
    to: &Path,
    dir_move: bool,
    include: impl FnMut(&Path) -> bool,
    read: impl FnMut(&Path) -> Result<LoadedNote, NoteReadError>,
) -> (Vec<LinkRewriteFile>, ScanReport) {
    let (edits, report, _) = indexed_links(root, from, to, dir_move, include, read);
    (edits, report)
}

fn indexed_links(
    root: &Path,
    from: &Path,
    to: &Path,
    dir_move: bool,
    mut include: impl FnMut(&Path) -> bool,
    mut read: impl FnMut(&Path) -> Result<LoadedNote, NoteReadError>,
) -> (Vec<LinkRewriteFile>, ScanReport, Vec<PathBuf>) {
    let moving_markdown = !dir_move && is_markdown(to);
    let mut report = ScanReport::default();
    let paths = visible_note_paths(root, &mut report);
    let mut relocation = Relocation::new(root, from, to, moving_markdown);
    for path in &paths {
        relocation.add_note(path);
    }
    let mut edits = Vec::new();
    // 所有预览可见的笔记名参与消歧。正文扫描和写回仍限于工作区约定的两种后缀。
    for path in &paths {
        if !is_rewrite_source(root, path) || !include(path) {
            report.ignored += 1;
            continue;
        }
        let note = match read(path) {
            Ok(note) => note,
            Err(error) => {
                report.record(path, error);
                continue;
            }
        };
        let dest = relocation.destination(path);
        if let Some((next_text, replacements)) = relocation.rewrite(&note.text, &dest) {
            edits.push(LinkRewriteFile {
                path: dest,
                original: note,
                next_text,
                replacements,
            });
        }
    }
    (edits, report, paths)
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

fn is_rewrite_source(root: &Path, path: &Path) -> bool {
    // 依赖和构建目录中的同名笔记参与消歧，但不读取或改写它们的正文。
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    if relative
        .iter()
        .any(|part| part == "node_modules" || part == "target")
    {
        return false;
    }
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

#[test]
fn incomplete_relocation_distinguishes_ignored_unavailable_and_unaffected_notes() {
    let dir = crate::app::snapshot::sample_folder("scan-redirect").join("vault");
    std::fs::create_dir_all(&dir).unwrap();
    for name in [
        "skip.md",
        "cloud.md",
        "plain.md",
        "ref.mdown",
        "ref.markdown",
    ] {
        std::fs::write(
            dir.join(name),
            if name == "plain.md" {
                "plain"
            } else {
                "[[Old]]"
            },
        )
        .unwrap();
    }
    let (edits, report) = plan_links(
        &dir,
        &dir.join("Old.md"),
        &dir.join("New.md"),
        false,
        |path| !path.ends_with("skip.md"),
        |path| {
            assert!(!path.ends_with("skip.md"));
            assert!(!path.ends_with("ref.mdown"));
            if path.ends_with("cloud.md") {
                Err(NoteReadError::CloudPlaceholder)
            } else {
                disk_note(path)
            }
        },
    );
    assert_eq!(edits.len(), 1);
    assert!(edits[0].path.ends_with("ref.markdown"));
    assert_eq!(report.ignored, 2);
    let warning = report.warning("scan").unwrap();
    assert!(
        warning.contains("cloud.md")
            && !warning.contains("skip.md")
            && !warning.contains("plain.md")
    );
}

#[test]
fn attached_relocation_rejects_plans_after_the_folder_is_detached() {
    let dir = crate::app::snapshot::sample_folder("detach-rewrite");
    let root = dir.join("A");
    let extra = dir.join("B");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&extra).unwrap();
    let mut app = crate::app::snapshot::blank_app(false);
    app.open_path(&root);
    let ws = app.editor.workspace.as_mut().unwrap();
    let b = ws.add_folder(&extra).unwrap();
    let old = b.join("Old.md");
    let new = b.join("New.md");
    let note = b.join("ref.md");
    std::fs::write(&new, "new").unwrap();
    std::fs::write(&note, "[[Old]]").unwrap();
    let plan = app.plan_relocated_links(&old, &new, &b, &old, &new, false);
    assert_eq!(plan.edits.len(), 1);
    assert!(app.editor.workspace.as_mut().unwrap().remove_folder(&b));
    app.apply_link_rewrites(plan);
    assert_eq!(std::fs::read_to_string(note).unwrap(), "[[Old]]");
}

#[test]
fn consistency_delayed_rewrite_expires_if_the_destination_is_moved_again() {
    use std::fs;
    let root = crate::app::snapshot::sample_folder("rename-again");
    let root = plinth_editor::canonical_path(&root);
    let old = root.join("Old.md");
    let new = root.join("New.md");
    let source = root.join("ref.md");
    fs::write(&source, "[[Old]]").unwrap();
    fs::write(&new, "target").unwrap();
    let mut app = crate::app::snapshot::blank_app(false);
    app.open_path(&root);
    let plan = app.plan_relocated_links(&old, &new, &root, &old, &new, false);
    assert_eq!(plan.edits.len(), 1);
    fs::rename(&new, root.join("Later.md")).unwrap();
    app.apply_link_rewrites(plan);
    assert_eq!(fs::read(&source).unwrap(), b"[[Old]]");
    assert!(app.notice.text.is_some());
}

#[test]
fn consistency_delayed_rewrite_rechecks_the_disambiguation_index() {
    use std::fs;
    let root = crate::app::snapshot::sample_folder("rename-ambiguous");
    let root = plinth_editor::canonical_path(&root);
    let old = root.join("Old.md");
    let new = root.join("New.md");
    let source = root.join("ref.md");
    fs::write(&source, "[[Old]]").unwrap();
    fs::write(&new, "target").unwrap();
    let mut app = crate::app::snapshot::blank_app(false);
    app.open_path(&root);
    let plan = app.plan_relocated_links(&old, &new, &root, &old, &new, false);
    assert_eq!(plan.edits.len(), 1);
    fs::create_dir_all(root.join("others")).unwrap();
    fs::write(root.join("others/Old.md"), "new ambiguity").unwrap();
    app.apply_link_rewrites(plan);
    assert_eq!(fs::read(&source).unwrap(), b"[[Old]]");
}

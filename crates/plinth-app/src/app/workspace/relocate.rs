//! 工作区文件或目录重命名/移动后的缓存、归属元数据和笔记链接同步。

use std::path::{Path, PathBuf};

use plinth_i18n::t;
use plinth_preview::relocate::{path_to_posix, rewrite_relocated_note_text};

use super::link_rewrite::{LinkRewriteFile, LinkRewritePlan};
use super::*;

const MAX_LINK_REWRITE_BYTES: u64 = 4 << 20;

impl App {
    /// 本机快照按绝对路径存放。工作区日志只追加路径事件，保留原事件 ID 及作者。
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
        let workspace = self
            .editor
            .root()
            .and_then(|root| {
                let layout = plinth_config::WorkspaceLayout::new(root);
                if !self.attribution_enabled()
                    || !plinth_backend::fs::is_dir(layout.history_events_dir())
                {
                    return None;
                }
                let old = layout.normalize_relative(&source)?;
                let new = layout.normalize_relative(&dest)?;
                Some(plinth_config::WorkspaceHistory::record_rename(
                    &layout,
                    &old,
                    &new,
                    None,
                    plinth_config::HistoryMeta::human(),
                ))
            })
            .transpose();
        if let Err(error) = local.and(workspace) {
            self.notify(
                NoticeKind::Warning,
                t!(
                    "workspace-local-history-move-failed",
                    error = error.to_string()
                ),
            );
        }
    }

    /// 同步重命名/移动后的预览缓存、`.plinth/attribution/` 元数据、断链索引，以及受影响的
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

        self.relocate_attribution(&root, &root_canon, from, &from_canon, to, &to_canon);

        let policy = self.auto_update_links_policy();
        if policy == plinth_config::LinkUpdatePolicy::Never {
            return;
        }
        let Some((_from_rel, _to_rel)) =
            relative_pair(&root, &root_canon, from, &from_canon, to, &to_canon)
        else {
            return;
        };

        let Some(plan) =
            self.plan_relocated_links(from, to, &root_canon, &from_canon, &to_canon, dir_move)
        else {
            return;
        };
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
        &self,
        from: &Path,
        to: &Path,
        root_canon: &Path,
        from_canon: &Path,
        to_canon: &Path,
        dir_move: bool,
    ) -> Option<LinkRewritePlan> {
        let md_files = collect_markdown_notes(root_canon);
        if md_files.is_empty() {
            return None;
        }
        let moving_markdown = !dir_move && is_markdown_file(to_canon);
        let mut edits = Vec::new();

        for note_path in md_files {
            let Some(text) = self.note_text_for_relocate(&note_path) else {
                continue;
            };
            let Some((next_text, replacements)) = rewrite_relocated_note_text(
                &text,
                root_canon,
                &note_path,
                from_canon,
                to_canon,
                moving_markdown,
                dir_move,
            ) else {
                continue;
            };
            edits.push(LinkRewriteFile {
                path: note_path,
                original: plinth_editor::FileRevision::of(text.as_bytes()),
                next_text,
                replacements,
            });
        }

        Some(LinkRewritePlan {
            old_path: from.to_path_buf(),
            new_path: to.to_path_buf(),
            edits,
        })
    }

    fn relocate_attribution(
        &self,
        root: &Path,
        root_canon: &Path,
        from: &Path,
        from_canon: &Path,
        to: &Path,
        to_canon: &Path,
    ) {
        let Some((from_rel, to_rel)) =
            relative_pair(root, root_canon, from, from_canon, to, to_canon)
        else {
            return;
        };
        let layout = plinth_config::WorkspaceLayout::new(root_canon);
        let _ = plinth_config::AttributionDocument::relocate_path(
            &layout,
            &path_to_posix(&from_rel),
            &path_to_posix(&to_rel),
        );
    }

    fn note_text_for_relocate(&self, note_path: &Path) -> Option<String> {
        if let Some(doc) = self.editor.documents.iter().find(|doc| {
            doc.holds_file_text()
                && doc.path.as_deref().is_some_and(|p| {
                    p == note_path || plinth_editor::canonical_path(p) == note_path
                })
        }) {
            return doc.text().rope().map(ToString::to_string);
        }
        let meta = plinth_backend::fs::metadata(note_path).ok()?;
        if !meta.is_file() || meta.len > MAX_LINK_REWRITE_BYTES {
            return None;
        }
        plinth_backend::fs::read_to_string(note_path).ok()
    }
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

fn collect_markdown_notes(root: &Path) -> Vec<PathBuf> {
    let mut notes = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = plinth_backend::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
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
    let dir = fs::canonicalize(dir).unwrap();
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
    let plan = app
        .plan_relocated_links(&old, &new, &dir, &old, &new, false)
        .unwrap();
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

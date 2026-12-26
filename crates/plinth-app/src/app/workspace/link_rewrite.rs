//! 工作区链接改写计划执行与 `.trash/` 回收站移动逻辑。

use std::path::{Component, Path, PathBuf};

use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_i18n::t;

use super::super::*;

const TRASH_DIR_NAME: &str = ".trash";

/// 待应用的工作区链接改写计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRewritePlan {
    pub(crate) root: PathBuf,
    pub(crate) old_path: PathBuf,
    pub(crate) new_path: PathBuf,
    pub(crate) destination: Option<plinth_backend::fs::Metadata>,
    pub(crate) index: Vec<PathBuf>,
    pub(crate) edits: Vec<LinkRewriteFile>,
}

/// 单个文档中的链路改写结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkRewriteFile {
    pub(crate) path: PathBuf,
    pub(crate) original: super::note_io::LoadedNote,
    pub(crate) next_text: String,
    pub(crate) replacements: usize,
}

/// 将工作区内的 `path` 移入 `<root>/.trash/`（保留相对目录结构并在重名时追加 `-2` 等后缀）。
///
/// 这里只允许可恢复的移动，永久删除由确认流程单独处理。
pub(in crate::app) fn move_to_workspace_trash(root: &Path, path: &Path) -> std::io::Result<()> {
    use plinth_backend::fs;
    use std::io::ErrorKind;
    let rel = path
        .strip_prefix(root)
        .map_err(|_| ErrorKind::InvalidInput)?;
    if rel.as_os_str().is_empty()
        || rel.starts_with(TRASH_DIR_NAME)
        || !rel.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    let name = rel.file_name().ok_or(ErrorKind::InvalidInput)?;
    let mut parent = root.to_path_buf();
    for component in Path::new(TRASH_DIR_NAME)
        .iter()
        .chain(rel.parent().unwrap_or(Path::new("")).iter())
    {
        parent.push(component);
        if let Err(error) = fs::create_dir(&parent)
            && (error.kind() != ErrorKind::AlreadyExists
                || !fs::symlink_metadata(&parent)?.is_dir())
        {
            return Err(error);
        }
    }
    let is_dir = fs::symlink_metadata(path)?.is_dir();
    let mut dest = parent.join(name);
    for n in 2_u64.. {
        match fs::rename_no_replace(path, &dest) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let mut candidate = if is_dir {
                    name
                } else {
                    path.file_stem().unwrap_or(name)
                }
                .to_owned();
                candidate.push(format!("-{n}"));
                if !is_dir && let Some(ext) = path.extension() {
                    candidate.push(".");
                    candidate.push(ext);
                }
                dest = parent.join(candidate);
            }
            result => return result,
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.push(comp);
                } else {
                    out.pop();
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn minimal_char_diff(old_text: &str, new_text: &str) -> Option<(usize, String, String)> {
    if old_text == new_text {
        return None;
    }
    let old_chars: Vec<char> = old_text.chars().collect();
    let new_chars: Vec<char> = new_text.chars().collect();
    let mut prefix = 0usize;
    let min_len = old_chars.len().min(new_chars.len());
    while prefix < min_len && old_chars[prefix] == new_chars[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while prefix + suffix < min_len
        && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let removed: String = old_chars[prefix..old_chars.len() - suffix].iter().collect();
    let inserted: String = new_chars[prefix..new_chars.len() - suffix].iter().collect();
    Some((prefix, removed, inserted))
}

impl App {
    /// 执行跨笔记双链与相对链接改写计划：已打开文档写入撤销历史，未打开文件写回磁盘。
    pub(in crate::app) fn apply_link_rewrites(&mut self, plan: LinkRewritePlan) {
        if plan.edits.is_empty() {
            return;
        }
        let total = plan.edits.len();
        if self.workspace_folder_of(&plan.new_path).as_ref() != Some(&plan.root)
            || plan
                .edits
                .iter()
                .any(|edit| self.workspace_folder_of(&edit.path).as_ref() != Some(&plan.root))
        {
            self.notify(
                NoticeKind::Warning,
                t!("workspace-links-skipped", files = total),
            );
            return;
        }
        let lock = match super::note_io::acquire_workspace_write_lock(Some(&plan.root)) {
            Ok(lock) => lock,
            Err(error) => {
                self.notify(NoticeKind::Warning, error);
                return;
            }
        };
        // 确认期间即使原文未变，移动目标或用于消歧的其他笔记也可能已变。
        let mut report = super::scan::ScanReport::default();
        let destination = plinth_backend::fs::symlink_metadata(&plan.new_path).ok();
        if destination.is_none_or(|meta| meta.is_symlink() || meta.cloud_placeholder)
            || destination != plan.destination
            || super::scan::visible_note_paths(&plan.root, &mut report) != plan.index
            || !report.complete()
        {
            self.notify(
                NoticeKind::Warning,
                t!("workspace-links-skipped", files = total),
            );
            return;
        }
        let mut updated_files = 0usize;
        let mut updated_links = 0usize;

        let mut open_edits = Vec::new();
        let mut closed_edits = Vec::new();
        for edit in plan.edits {
            let norm_edit = normalize_lexical(&edit.path);
            let doc_id = self
                .editor
                .documents
                .iter()
                .find(|d| {
                    d.path.as_deref().is_some_and(|p| {
                        p == edit.path
                            || normalize_lexical(p) == norm_edit
                            || plinth_editor::canonical_path(p) == edit.path
                    })
                })
                .map(|d| d.id);
            if let Some(id) = doc_id {
                open_edits.push((id, edit));
            } else {
                closed_edits.push(edit);
            }
        }

        for (id, edit) in open_edits {
            let Some(doc) = self.editor.document_mut(id) else {
                continue;
            };
            if doc.is_pending()
                || doc.readonly
                || !doc.text_editable()
                || doc.deleted_on_disk()
                || doc.check_overwrite()
            {
                continue;
            }
            let was_dirty = doc.is_dirty();
            let Some(current_text) = doc.text().rope().map(ToString::to_string) else {
                continue;
            };
            if current_text != edit.original.text {
                continue;
            }
            if let Some((start, removed, inserted)) =
                minimal_char_diff(&current_text, &edit.next_text)
            {
                let inserted_chars = inserted.chars().count();
                let end = start + removed.chars().count();
                let map = |pos| {
                    if pos >= end {
                        pos + inserted_chars - (end - start)
                    } else if pos >= start {
                        start + inserted_chars
                    } else {
                        pos
                    }
                };
                let before = doc.selection;
                let after = Selection::new(map(before.anchor), map(before.head));
                let change = Change {
                    start,
                    removed,
                    inserted,
                };
                doc.collapse_selections();
                doc.apply(Transaction::new(
                    vec![change],
                    before,
                    after,
                    EditKind::Other,
                ));
                if !was_dirty && !self.save_edited_note(id, lock.as_ref()) {
                    continue;
                }
                updated_files += 1;
                updated_links += edit.replacements;
            }
        }

        let mut first_error = None;
        if !closed_edits.is_empty() {
            let history = self.batch_history(Some(&plan.root));
            for edit in closed_edits {
                match edit.write_if_unchanged(&history, |_| Ok(())) {
                    Ok(()) => {
                        updated_files += 1;
                        updated_links += edit.replacements;
                    }
                    Err(error) => {
                        first_error.get_or_insert_with(|| {
                            t!(
                                "workspace-replace-failed-file",
                                name = plinth_editor::display_name(&edit.path),
                                error = error.to_string()
                            )
                        });
                    }
                }
            }
        }
        drop(lock);
        if updated_files > 0 {
            self.note_links_changed(true, &[plan.old_path, plan.new_path]);
            self.flash_done(t!(
                "workspace-links-updated",
                files = updated_files,
                links = updated_links
            ));
            if !self.panels.global.query.text().is_empty() {
                self.run_global_search();
            }
            self.request_redraw();
        }
        if updated_files < total {
            let mut message = t!("workspace-links-skipped", files = total - updated_files);
            if let Some(reason) = first_error {
                message.push('\n');
                message.push_str(&reason);
            }
            self.notify(NoticeKind::Warning, message);
        }
    }
}

impl LinkRewriteFile {
    pub(crate) fn write_if_unchanged(
        &self,
        history: &super::note_io::BatchHistory,
        check_path: impl Fn(&Path) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        self.original
            .write_if_unchanged(&self.path, &self.next_text, history, check_path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_preview::relocate::rewrite_relocated_note_text;

    #[test]
    fn rewrites_wikilinks_embeds_and_relative_md_links_preserving_fences_and_aliases() {
        let root = std::env::temp_dir().join("plinth-link-rewrite-unit");
        let old_path = root.join("notes/Old Name.md");
        let new_path = root.join("notes/New Name.md");
        let source_path = root.join("journal/Today.md");

        let source = concat!(
            "See [[Old Name#Heading|Alias]] and ![[Old Name]] and [[notes/Old Name]].\n",
            "Also [link](../notes/Old%20Name.md#sec) and [rel](<../notes/Old Name.md> \"Title\").\n",
            "Inline code `[[Old Name]]` stays intact.\n",
            "```markdown\n",
            "[[Old Name]] and [x](../notes/Old Name.md)\n",
            "```\n",
        );

        let (rewritten, count) = rewrite_relocated_note_text(
            source,
            &root,
            &source_path,
            &old_path,
            &new_path,
            true,
            false,
        )
        .unwrap();
        assert_eq!(count, 5);
        assert!(rewritten.contains("[[New Name#Heading|Alias]]"));
        assert!(rewritten.contains("![[New Name]]"));
        assert!(rewritten.contains("[[notes/New Name]]"));
        assert!(rewritten.contains("[link](../notes/New%20Name.md#sec)"));
        assert!(rewritten.contains("[rel](<../notes/New Name.md> \"Title\")"));
        assert!(rewritten.contains("`[[Old Name]]`"));
        assert!(rewritten.contains("```markdown\n[[Old Name]] and [x](../notes/Old Name.md)\n```"));
    }

    #[test]
    fn workspace_trash_moves_under_dot_trash_with_dedup_suffix() {
        let dir = std::env::temp_dir().join(format!("plinth-ws-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file1 = dir.join("sub/note.md");
        std::fs::write(&file1, "first").unwrap();
        move_to_workspace_trash(&dir, &file1).unwrap();
        assert!(!file1.exists());
        assert_eq!(
            std::fs::read_to_string(dir.join(".trash/sub/note.md")).unwrap(),
            "first"
        );

        std::fs::write(&file1, "second").unwrap();
        move_to_workspace_trash(&dir, &file1).unwrap();
        assert!(!file1.exists());
        assert_eq!(
            std::fs::read_to_string(dir.join(".trash/sub/note-2.md")).unwrap(),
            "second"
        );
        let inside = dir.join(".trash/sub/note.md");
        assert!(move_to_workspace_trash(&dir, &inside).is_err());
        assert!(move_to_workspace_trash(&dir, &dir.join("sub/../.trash/sub/note.md")).is_err());
        assert_eq!(std::fs::read_to_string(inside).unwrap(), "first");
        #[cfg(unix)]
        {
            std::fs::create_dir(dir.join("other")).unwrap();
            std::os::unix::fs::symlink(dir.join("sub"), dir.join(".trash/other")).unwrap();
            let item = dir.join("other/file");
            std::fs::write(&item, "safe").unwrap();
            assert!(move_to_workspace_trash(&dir, &item).is_err());
            assert!(item.exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closed_link_rewrites_keep_external_edits_pending_and_preserve_bom() {
        let parent =
            std::env::temp_dir().join(format!("plinth-review-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        let root = parent.join("notes");
        std::fs::create_dir_all(&root).unwrap();
        let root = plinth_config::files::canonicalize(&root).unwrap();
        let history = parent.join("history");
        let old = root.join("Old.md");
        let new = root.join("New.md");
        let note = root.join("Ref.md");
        std::fs::write(&new, "target\n").unwrap();
        std::fs::write(&note, "\u{feff}See [[Old]]\n\nOriginal\n").unwrap();
        let mut app = crate::app::snapshot::blank_app(false);
        app.history.local_history_root = Some(history);
        app.open_path(&root);
        app.enable_review_for_test(&root);
        let store = app.review_tracking_store(&note).unwrap().clone();
        store.reconcile(None).unwrap();
        std::fs::write(&note, "\u{feff}See [[Old]]\n\nExternal\n").unwrap();
        app.config.auto_update_links_on_rename = Some(plinth_config::LinkUpdatePolicy::Always);
        app.relocate_workspace_references(&old, &new);
        let pending = store.reconcile(None).unwrap().changes;
        assert_eq!(pending.len(), 1);
        assert_eq!(
            store.text(pending[0].before.as_ref().unwrap()).unwrap(),
            "\u{feff}See [[New]]\n\nOriginal\n"
        );
        assert_eq!(
            std::fs::read_to_string(&note).unwrap(),
            "\u{feff}See [[New]]\n\nExternal\n"
        );
        let _ = std::fs::remove_dir_all(parent);
    }

    #[test]
    fn relocate_respects_auto_update_links_policy() {
        let dir = std::env::temp_dir().join(format!("plinth-link-policy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let old_note = dir.join("Old.md");
        let new_note = dir.join("New.md");
        let ref_note = dir.join("Ref.md");
        std::fs::write(&new_note, "# New\n").unwrap();
        std::fs::write(&ref_note, "See [[Old]] and [link](Old.md).\n").unwrap();

        let mut app = crate::app::snapshot::blank_app(false);
        app.open_path(&dir);
        app.config.auto_update_links_on_rename = Some(plinth_config::LinkUpdatePolicy::Never);
        app.relocate_workspace_references(&old_note, &new_note);
        assert_eq!(
            std::fs::read_to_string(&ref_note).unwrap(),
            "See [[Old]] and [link](Old.md).\n"
        );

        app.config.auto_update_links_on_rename = Some(plinth_config::LinkUpdatePolicy::Always);
        app.relocate_workspace_references(&old_note, &new_note);
        assert_eq!(
            std::fs::read_to_string(&ref_note).unwrap(),
            "See [[New]] and [link](New.md).\n"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn relocate_preserves_gbk_and_utf16_encoding_records_history_and_respects_lock() {
        let root =
            std::env::temp_dir().join(format!("plinth-link-encoding-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("ws");
        let history = root.join("history");
        std::fs::create_dir_all(&dir).unwrap();
        let dir = plinth_config::files::canonicalize(&dir).unwrap();
        let old_note = dir.join("Old.md");
        let new_note = dir.join("New.md");
        let gbk_note = dir.join("gbk.md");
        let utf16_note = dir.join("utf16.md");
        std::fs::write(&new_note, "# New\n").unwrap();

        let gbk = plinth_editor::encoding::CHOICES[5].0;
        let gbk_before = "中文正文引用 [[Old]] 与上下文，确保编码探测器准确识别中文编码\n";
        let gbk_bytes = plinth_editor::encoding::encode(gbk_before, gbk).unwrap();
        std::fs::write(&gbk_note, &gbk_bytes).unwrap();

        let utf16_before = "# 标题\nSee [[Old]]\n";
        let utf16_bytes =
            plinth_editor::encoding::encode(utf16_before, plinth_editor::Encoding::Utf16Le)
                .unwrap();
        std::fs::write(&utf16_note, &utf16_bytes).unwrap();

        let mut app = crate::app::snapshot::blank_app(false);
        app.history.local_history_root = Some(history.clone());
        app.open_path(&dir);
        app.config.auto_update_links_on_rename = Some(plinth_config::LinkUpdatePolicy::Always);

        let layout = plinth_config::WorkspaceLayout::new(&dir);
        let held = layout.try_acquire_lock().unwrap().unwrap();
        app.relocate_workspace_references(&old_note, &new_note);
        assert_eq!(std::fs::read(&gbk_note).unwrap(), gbk_bytes);
        assert_eq!(std::fs::read(&utf16_note).unwrap(), utf16_bytes);
        drop(held);

        // 单篇历史目录不可用时保留其原始编码字节，其他可恢复的笔记仍能更新。
        let blocked = plinth_config::local_history::snapshot_dir(&history, &gbk_note);
        std::fs::create_dir_all(&history).unwrap();
        std::fs::write(&blocked, "blocked").unwrap();
        app.notice.text = None;
        app.relocate_workspace_references(&old_note, &new_note);
        assert_eq!(std::fs::read(&gbk_note).unwrap(), gbk_bytes);
        assert_ne!(std::fs::read(&utf16_note).unwrap(), utf16_bytes);
        assert!(
            app.notice
                .text
                .as_deref()
                .is_some_and(|text| text.contains("gbk.md"))
        );
        std::fs::remove_file(blocked).unwrap();
        app.relocate_workspace_references(&old_note, &new_note);

        let gbk_after_bytes = std::fs::read(&gbk_note).unwrap();
        let (gbk_after, gbk_enc) = plinth_editor::encoding::decode_unknown(&gbk_after_bytes);
        assert!(matches!(gbk_enc, plinth_editor::Encoding::Legacy(_)));
        assert!(gbk_after.contains("[[New]]"));
        assert!(!gbk_after.contains("[[Old]]"));

        let utf16_after_bytes = std::fs::read(&utf16_note).unwrap();
        assert!(utf16_after_bytes.starts_with(&[0xFF, 0xFE]));
        let (utf16_after, utf16_enc) = plinth_editor::encoding::decode_unknown(&utf16_after_bytes);
        assert_eq!(utf16_enc, plinth_editor::Encoding::Utf16Le);
        assert_eq!(utf16_after, "# 标题\nSee [[New]]\n");

        for (file, before, bytes) in [
            (&gbk_note, gbk_before, gbk_bytes),
            (&utf16_note, utf16_before, utf16_bytes),
        ] {
            let snaps = crate::app::workspace::local_history::list_snapshots(&history, file);
            assert_eq!(snaps.len(), 1);
            assert_eq!(std::fs::read_to_string(&snaps[0].path).unwrap(), before);
            let digest = plinth_editor::FileRevision::of(&bytes).hex();
            let original = snaps[0].path.with_extension(format!("{digest}.original"));
            assert_eq!(std::fs::read(original).unwrap(), bytes);
        }
        assert!(!history.join("workspaces").exists());
        assert!(!history.join("objects").exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}

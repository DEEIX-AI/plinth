//! 工作区链接改写计划执行与 `.trash/` 回收站移动逻辑。

use std::path::{Component, Path, PathBuf};

use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_editor::FileRevision;
use plinth_i18n::t;

use super::super::*;

const TRASH_DIR_NAME: &str = ".trash";

/// 待应用的工作区链接改写计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRewritePlan {
    pub(crate) old_path: PathBuf,
    pub(crate) new_path: PathBuf,
    pub(crate) edits: Vec<LinkRewriteFile>,
}

/// 单个文档中的链路改写结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkRewriteFile {
    pub(crate) path: PathBuf,
    pub(crate) original: FileRevision,
    pub(crate) original_text: String,
    pub(crate) encoding: plinth_editor::Encoding,
    pub(crate) next_text: String,
    pub(crate) replacements: usize,
}

/// 将工作区内的 `path` 移入 `<root>/.trash/`（保留相对目录结构并在重名时追加 `-2` 等后缀）。
///
/// 这里只允许可恢复的移动，永久删除由确认流程单独处理。
pub(in crate::app) fn move_to_workspace_trash(root: &Path, path: &Path) -> std::io::Result<()> {
    let rel = path.strip_prefix(root).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path is outside workspace root",
        )
    })?;
    if rel.as_os_str().is_empty()
        || rel.starts_with(TRASH_DIR_NAME)
        || !rel.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }

    let trash_root = root.join(TRASH_DIR_NAME);
    plinth_backend::fs::create_dir_all(&trash_root)?;

    let mut dest = trash_root.join(rel);
    if plinth_backend::fs::symlink_metadata(&dest).is_ok() {
        let parent = dest.parent().unwrap_or(&trash_root).to_path_buf();
        let is_dir = plinth_backend::fs::is_dir(path);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("deleted");
        let ext = path.extension().and_then(|e| e.to_str());
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("deleted");

        let mut counter = 2usize;
        loop {
            let candidate_name = if !is_dir {
                match ext {
                    Some(e) if !e.is_empty() => format!("{stem}-{counter}.{e}"),
                    _ => format!("{name}-{counter}"),
                }
            } else {
                format!("{name}-{counter}")
            };
            let candidate = parent.join(candidate_name);
            if plinth_backend::fs::symlink_metadata(&candidate).is_err() {
                dest = candidate;
                break;
            }
            counter += 1;
        }
    }

    if let Some(parent) = dest.parent() {
        plinth_backend::fs::create_dir_all(parent)?;
    }
    plinth_backend::fs::rename(path, &dest)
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
            if current_text != edit.original_text {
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
                if !was_dirty && !self.save_document(id, None) {
                    continue;
                }
                updated_files += 1;
                updated_links += edit.replacements;
            }
        }

        let mut locked_out = false;
        if !closed_edits.is_empty() {
            let history_root = self.local_history_root();
            match super::note_io::acquire_workspace_write_lock(self.editor.root()) {
                Ok(_lock) => {
                    for edit in closed_edits {
                        if edit
                            .write_if_unchanged(history_root.as_deref(), |_| Ok(()))
                            .is_ok()
                        {
                            updated_files += 1;
                            updated_links += edit.replacements;
                        }
                    }
                }
                Err(error) => {
                    locked_out = true;
                    self.notify(NoticeKind::Warning, error);
                }
            }
        }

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
        if !locked_out && updated_files < total {
            self.notify(
                NoticeKind::Warning,
                t!("workspace-links-skipped", files = total - updated_files),
            );
        }
    }
}

impl LinkRewriteFile {
    pub(crate) fn write_if_unchanged(
        &self,
        history_root: Option<&Path>,
        check_path: impl Fn(&Path) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        use plinth_backend::fs::{self, SaveOptions};
        if matches!(
            self.encoding,
            plinth_editor::Encoding::Lossy | plinth_editor::Encoding::Binary
        ) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        let encoded =
            plinth_editor::encoding::encode(&self.next_text, self.encoding).map_err(|ch| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("encoding cannot represent {ch:?}"),
                )
            })?;
        let validate = |path: &Path| {
            check_path(path)?;
            if FileRevision::read(path, plinth_editor::LARGE_FILE)? != self.original {
                return Err(std::io::Error::other(t!("editor-original-changed")));
            }
            Ok(())
        };
        validate(&self.path)?;
        super::note_io::record_pre_write_snapshot(history_root, &self.path, &self.original_text);
        let options = SaveOptions {
            before_publish: Some(&validate),
            ..SaveOptions::default()
        };
        fs::save(&self.path, &options, |out| out.write_all(&encoded))
            .map(drop)
            .map_err(std::io::Error::other)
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
        // 再次移入回收站不能绕过永久删除的确认流程。
        let trashed = dir.join(".trash/sub/note.md");
        assert!(move_to_workspace_trash(&dir, &trashed).is_err());
        assert_eq!(std::fs::read_to_string(trashed).unwrap(), "first");
        let _ = std::fs::remove_dir_all(&dir);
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

        let gbk_snaps = crate::app::workspace::local_history::list_snapshots(&history, &gbk_note);
        assert_eq!(gbk_snaps.len(), 1);
        assert_eq!(
            crate::app::workspace::local_history::read_snapshot(&gbk_snaps[0]).as_deref(),
            Some(gbk_before)
        );
        let utf16_snaps =
            crate::app::workspace::local_history::list_snapshots(&history, &utf16_note);
        assert_eq!(utf16_snaps.len(), 1);
        assert_eq!(
            crate::app::workspace::local_history::read_snapshot(&utf16_snaps[0]).as_deref(),
            Some(utf16_before)
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}

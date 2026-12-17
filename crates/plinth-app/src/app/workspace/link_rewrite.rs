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
    pub(crate) next_text: String,
    pub(crate) replacements: usize,
}

/// 将工作区内的 `path` 移入 `<root>/.trash/`（保留相对目录结构并在重名时追加 `-2` 等后缀）。
///
/// 若 `path` 本身已处于 `.trash/` 内，则直接永久移除；若 `path` 不属于 `root` 下方则返回错误。
pub(in crate::app) fn move_to_workspace_trash(root: &Path, path: &Path) -> std::io::Result<()> {
    let rel = path.strip_prefix(root).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path is outside workspace root",
        )
    })?;
    if rel.starts_with(TRASH_DIR_NAME) {
        return plinth_backend::fs::remove_all(path);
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
                if FileRevision::of(current_text.as_bytes()) != edit.original {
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
            } else if edit.write_if_unchanged(|_| Ok(())).is_ok() {
                updated_files += 1;
                updated_links += edit.replacements;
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
        if updated_files < total {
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
        check_path: impl Fn(&Path) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        use plinth_backend::fs::{self, SaveOptions};
        let validate = |path: &Path| {
            check_path(path)?;
            if FileRevision::read(path, plinth_editor::LARGE_FILE)? != self.original {
                return Err(std::io::Error::other(t!("editor-original-changed")));
            }
            Ok(())
        };
        validate(&self.path)?;
        let options = SaveOptions {
            before_publish: Some(&validate),
            ..SaveOptions::default()
        };
        fs::save(&self.path, &options, |out| {
            out.write_all(self.next_text.as_bytes())
        })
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
}

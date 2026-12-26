//! 不依赖 Git 的只读比较。文件树比较读取两份磁盘文件，外部合并比较保留合入前后的编辑快照。

use std::path::Path;

use plinth_editor::diff_view::{DiffSide, DiffView};
use plinth_editor::encoding::decode_unknown;
use plinth_editor::{LARGE_FILE, SaveConfirmation, display_name, looks_binary};
use plinth_i18n::t;

use super::*;

use crate::app::diff::ReviewTab;
use crate::app::scroll::set_scroll_line;

/// 点击提示时用户可能已经继续输入。只比较合入当时的两份快照，不重读磁盘。
#[derive(Debug, Clone, PartialEq)]
pub struct MergeReview {
    pub(super) source: SaveConfirmation,
    pub(super) before: ropey::Rope,
    pub(super) after: ropey::Rope,
}

/// 返回 `path` 的文本内容用于比较；文件过大、是二进制文件或读取失败时返回提示文字。
fn read_for_compare(path: &Path) -> Result<String, String> {
    let name = display_name(path);
    let bytes = plinth_backend::fs::read(path).map_err(|e| {
        t!(
            "workspace-compare-read-failed",
            name = &*name,
            error = e.to_string()
        )
    })?;
    if bytes.len() as u64 > LARGE_FILE {
        return Err(t!("workspace-compare-too-large", name = name));
    }
    if looks_binary(&bytes) {
        return Err(t!("workspace-compare-binary", name = name));
    }
    Ok(decode_unknown(&bytes).0)
}

/// 返回比较两个文件时标签的标题，形式为「左 ↔ 右」。
pub(crate) fn compare_title(left: &Path, right: &Path) -> String {
    format!("{} ↔ {}", display_name(left), display_name(right))
}

impl App {
    /// 按磁盘上的内容比较文件 `left` 与 `right`，在并排差异标签中打开。
    ///
    /// 内容相同或读取失败时只显示提示，不打开标签。
    pub(in crate::app) fn compare_files(&mut self, left: &Path, right: &Path) {
        let (old, new) = match (read_for_compare(left), read_for_compare(right)) {
            (Ok(old), Ok(new)) => (old, new),
            (Err(e), _) | (_, Err(e)) => {
                self.flash(e);
                return;
            }
        };
        let language = plinth_syntax::detect(&display_name(right));
        let relative = |path: &Path| {
            self.relative_path(path)
                .unwrap_or_else(|| path.to_string_lossy().into_owned())
        };
        let view = DiffView::new(
            DiffSide::new(relative(left), &old, None, language),
            DiffSide::new(relative(right), &new, None, language),
        );
        if view.is_identical() {
            self.flash(t!(
                "workspace-compare-identical",
                left = display_name(left),
                right = display_name(right)
            ));
            return;
        }

        self.show_comparison(&compare_title(left, right), view);
    }

    pub(in crate::app) fn review_merge(&mut self, review: MergeReview) {
        let Some(doc) = self.editor.document(review.source.id) else {
            self.flash(t!("editor-merge-stale"));
            return;
        };
        let language = doc.highlighter.language();
        let title = t!("editor-merge-title", name = doc.name());
        let view = DiffView::new(
            DiffSide::from_rope(t!("editor-merge-before"), review.before, None, language),
            DiffSide::from_rope(t!("editor-merge-after"), review.after, None, language),
        );
        let tab = self.show_comparison(&title, view);
        if self.can_undo_merge(&review.source) {
            self.notify_with(
                NoticeKind::Info,
                t!("editor-merge-undo-detail"),
                NoticeAction::UndoMerge(tab, Box::new(review.source)),
            );
        }
    }

    fn can_undo_merge(&self, source: &SaveConfirmation) -> bool {
        !self.saving(source.id)
            && self.editor.document(source.id).is_some_and(|doc| {
                source.matches(doc) && doc.is_dirty() && doc.can_undo_disk_edit()
            })
    }

    pub(in crate::app) fn undo_merge(&mut self, tab: ReviewTab, source: &SaveConfirmation) {
        if !self.editor.active().is_some_and(|doc| {
            doc.id == tab.id && doc.revision == tab.revision && doc.diff.is_some()
        }) || !self.can_undo_merge(source)
        {
            self.flash(t!("editor-merge-stale"));
            return;
        }
        // 从只读比较页直接切回原稿，避免中途激活其他文稿并触发它的切换保存。
        if let Some(index) = self.editor.index_of(source.id) {
            self.activate_tab(index);
        }
        // 切换标签可能触发重新检查。绝不把“撤销合并”转成对其他编辑的普通撤销。
        if self.editor.active().is_some_and(|doc| doc.id == source.id)
            && self.can_undo_merge(source)
        {
            self.run(plinth_editor::Command::Undo);
            self.remove_tabs(&[tab.id]);
        } else {
            self.flash(t!("editor-merge-stale"));
        }
    }

    fn show_comparison(&mut self, title: &str, view: DiffView) -> ReviewTab {
        let index = self.editor.show_diff(title, view);
        // 打开时定位到第一处改动。
        let doc = &mut self.editor.documents[index];
        if let Some(row) = doc.diff.as_deref().and_then(|v| {
            v.hunk_rows[plinth_editor::diff_view::RIGHT]
                .first()
                .map(|r| r.start)
        }) {
            set_scroll_line(doc, row.saturating_sub(3) as f64);
        }
        let tab = ReviewTab {
            id: doc.id,
            revision: doc.revision,
        };
        self.focus = Focus::Editor;
        self.relayout();
        self.clamp_scroll();
        self.request_redraw();
        tab
    }
}

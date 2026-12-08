//! 侧栏文件行悬停预览卡片数据构造与缓存。

use plinth_i18n::t;
use plinth_render::Rect;

use crate::app::{App, Hover};

/// 返回侧栏文件树中普通文件的悬停预览卡片数据（含标题、清洗后的正文摘要、修改时间与字数）。
pub(in crate::view) fn file_preview_tooltip(
    app: &App,
) -> Option<(Rect, crate::app::animation::FilePreviewTip)> {
    const PREVIEW_MAX_BYTES: usize = 512 << 10;
    const EXCERPT_CHARS: usize = 4096;

    let Hover::TreeRow(row) = app.pointer.hover else {
        return None;
    };
    let entry = app.editor.workspace.as_ref()?.rows().get(row)?;
    let info = entry.metadata()?;
    if !info.is_file() {
        return None;
    }

    let open_doc = app.editor.documents.iter().find(|doc| {
        doc.path.as_deref() == Some(entry.path.as_path())
            && doc.holds_file_text()
            && !doc.is_large()
    });
    let key = crate::app::animation::FilePreviewKey {
        path: entry.path.clone(),
        modified: info.modified.map(|stamp| (stamp.secs, stamp.nanos)),
        len: info.len,
        open_doc: open_doc.map(|doc| (doc.id, doc.revision)),
        locale: plinth_i18n::locale(),
    };
    if let Some((cached_key, cached_tip)) = app.overlays.tooltip.file_cache.borrow().as_ref()
        && *cached_key == key
    {
        return Some((app.tree_row_geometry(row).0, cached_tip.clone()));
    }

    let (paragraphs, truncated, metric) = if let Some(rope) =
        open_doc.and_then(|doc| doc.text().rope())
    {
        let len_chars = rope.len_chars();
        let head: String = rope
            .slice(0..len_chars.min(EXCERPT_CHARS))
            .chunks()
            .collect();
        let (paragraphs, truncated) = crate::app::workspace::flat_list::extract_preview_paragraphs(
            &head,
            len_chars > EXCERPT_CHARS,
        );
        let words = plinth_preview::markdown::words::count(rope.chunks());
        (
            paragraphs,
            truncated,
            t!("workspace-status-words", count = words),
        )
    } else {
        match plinth_backend::fs::open(&entry.path, PREVIEW_MAX_BYTES) {
            Ok(opened) if plinth_editor::looks_binary(&opened.head) => {
                (Vec::new(), false, plinth_editor::size_text(info.len))
            }
            Ok(opened) => {
                let source_truncated = opened.metadata.len > opened.head.len() as u64;
                let text = plinth_editor::encoding::decode_prefix(&opened.head, source_truncated);
                let (paragraphs, truncated) =
                    crate::app::workspace::flat_list::extract_preview_paragraphs(
                        &text,
                        source_truncated,
                    );
                let metric = if source_truncated {
                    plinth_editor::size_text(info.len)
                } else {
                    let words = plinth_preview::markdown::words::count([text.as_ref()]);
                    t!("workspace-status-words", count = words)
                };
                (paragraphs, truncated, metric)
            }
            Err(_) => (Vec::new(), false, plinth_editor::size_text(info.len)),
        }
    };

    let modified = info
        .modified
        .map(|stamp| crate::app::workspace::flat_list::format_modified_datetime(stamp.secs))
        .unwrap_or_default();

    let tip = crate::app::animation::FilePreviewTip {
        title: entry.name.clone(),
        paragraphs,
        truncated,
        modified,
        metric,
    };
    *app.overlays.tooltip.file_cache.borrow_mut() = Some((key, tip.clone()));
    Some((app.tree_row_geometry(row).0, tip))
}

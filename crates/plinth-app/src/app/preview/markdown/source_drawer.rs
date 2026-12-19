//! 顶部源码抽屉状态管理与悬停操作（`[</>]` 展开/收起、`[放大预览]`、`[复制]`、`[×]`）。

use plinth_editor::DocumentId;
use plinth_render::Rect;
use plinth_typeset::SourceBlockKind;

use crate::app::hits::{SourceButtonKind, SourceTargetHit};
use crate::app::preview::markdown::viewer::DiagramView;
use crate::app::{App, Focus, NoticeKind};

/// 当前打开的顶部源码抽屉（锚定在文档 UTF-8 字节范围）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenSourceDrawer {
    pub(crate) doc: DocumentId,
    pub(crate) range: std::ops::Range<usize>,
    pub(crate) kind: SourceBlockKind,
}

impl App {
    /// 返回窗口坐标 `(x, y)` 命中的顶部源码抽屉/悬停按钮。
    pub(crate) fn source_button_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<crate::app::hits::SourceButtonHit> {
        let area = self.preview.markdown.area;
        if !area.contains(x, y) {
            return None;
        }
        self.hits
            .markdown_source_buttons
            .iter()
            .rev()
            .find(|b| b.rect.contains(x, y))
            .cloned()
    }

    /// 计算当前鼠标在哪个闭合/展开的 `SourceTargetHit` 上（优先返回面积最小的嵌套目标）。
    pub(crate) fn source_target_hovered(&self, x: f32, y: f32) -> Option<SourceTargetHit> {
        let area = self.preview.markdown.area;
        if !area.contains(x, y) {
            return None;
        }
        // 已命中的按钮所属目标优先保留悬停态。
        if let Some(btn) = self.source_button_at(x, y) {
            return Some(btn.target);
        }
        self.hits
            .markdown_source_targets
            .iter()
            .filter(|t| {
                t.rect.inset(-4.0, -4.0).contains(x, y)
                    || t.preview_rect
                        .is_some_and(|pr| pr.inset(-4.0, -4.0).contains(x, y))
            })
            .min_by(|a, b| {
                let aa = a.rect.w * a.rect.h;
                let bb = b.rect.w * b.rect.h;
                aa.total_cmp(&bb)
            })
            .cloned()
    }

    /// 执行悬停或展开抽屉上的操作按钮。
    pub(crate) fn run_source_button(&mut self, btn: crate::app::hits::SourceButtonHit) {
        match btn.button {
            SourceButtonKind::Zoom => match btn.target.kind {
                SourceBlockKind::Mermaid => {
                    if let Some(doc) = self.editor.active().map(|d| d.id) {
                        self.preview.markdown.diagram =
                            Some(DiagramView::mermaid(doc, btn.target.text));
                        self.request_redraw();
                    }
                }
                SourceBlockKind::Image => {
                    if let Some(img) = btn.target.image {
                        self.open_image_view(img);
                    }
                }
                _ => {}
            },
            SourceButtonKind::ToggleSource => {
                let active_doc_id = self.editor.active().map(|doc| doc.id);
                let block_range = self
                    .preview
                    .markdown
                    .session
                    .layout
                    .as_ref()
                    .and_then(|l| l.block_range(btn.target.block).cloned());
                let rope = self.editor.active().and_then(|d| d.text().rope());
                let drawer_range = match (block_range, rope) {
                    (Some(br), Some(rope)) if br.start < br.end && br.end <= rope.len_bytes() => {
                        let s = rope.char_to_byte(rope.byte_to_char(br.start));
                        let e = rope.char_to_byte(rope.byte_to_char(br.end));
                        let trimmed_end = if s < e {
                            let text = rope.byte_slice(s..e).to_string();
                            s + text.trim_end_matches(['\r', '\n']).len()
                        } else {
                            e
                        };
                        if btn.target.range.start > s || btn.target.range.end < trimmed_end {
                            s..e
                        } else {
                            btn.target.range.clone()
                        }
                    }
                    _ => btn.target.range.clone(),
                };
                let already_open = self
                    .preview
                    .markdown
                    .source_drawer
                    .as_ref()
                    .is_some_and(|d| {
                        active_doc_id == Some(d.doc)
                            && (d.range == drawer_range
                                || (d.range.start <= btn.target.range.start
                                    && btn.target.range.end <= d.range.end))
                    });
                if already_open {
                    self.close_source_drawer();
                } else {
                    self.open_source_drawer(drawer_range, btn.target.kind, Some(btn.target.range));
                }
            }
            SourceButtonKind::Copy => {
                let source = btn.target.range.start;
                let text = self
                    .editor
                    .active()
                    .and_then(|d| d.text().rope())
                    .filter(|r| {
                        btn.target.range.end <= r.len_bytes()
                            && btn.target.range.start < btn.target.range.end
                    })
                    .map(|r| r.byte_slice(btn.target.range.clone()).to_string())
                    .unwrap_or_else(|| btn.target.text.to_string());
                let text = text.trim_end_matches(['\r', '\n']).to_owned();
                if self.clipboard.set_text(text, false) {
                    self.preview.markdown.copied_code = Some((
                        source,
                        web_time::Instant::now() + std::time::Duration::from_millis(1200),
                    ));
                    self.request_redraw();
                } else {
                    self.notify(
                        NoticeKind::Error,
                        plinth_i18n::t!("editor-paste-clipboard-unavailable"),
                    );
                }
            }
            SourceButtonKind::Close => {
                self.close_source_drawer();
            }
        }
    }

    /// 打开指定范围与类型的顶部源码抽屉，并将光标放入 `focus_range`（或 `range`）内部。
    pub(crate) fn open_source_drawer(
        &mut self,
        range: std::ops::Range<usize>,
        kind: SourceBlockKind,
        focus_range: Option<std::ops::Range<usize>>,
    ) {
        let Some((doc_id, doc_rev, byte_pos, char_pos)) = ({
            let Some(doc) = self.editor.active() else {
                return;
            };
            let Some(rope) = doc.text().rope() else {
                return;
            };
            let len = rope.len_bytes();
            let s = range.start.min(len);
            let e = range.end.min(len);
            if s >= e {
                return;
            }
            let focus = focus_range.unwrap_or(s..e);
            let fs = focus.start.clamp(s, e);
            let fe = focus.end.clamp(fs, e);
            let (fs, fe) = if fs < fe { (fs, fe) } else { (s, e) };
            let fs = rope.char_to_byte(rope.byte_to_char(fs));
            let fe = rope.char_to_byte(rope.byte_to_char(fe)).max(fs);
            let slice = rope.byte_slice(fs..fe).to_string();
            let offset = match kind {
                SourceBlockKind::Image if slice.starts_with("![") => 2.min(slice.len()),
                SourceBlockKind::Math | SourceBlockKind::Mermaid | SourceBlockKind::Base => {
                    let first = slice.lines().next().unwrap_or_default();
                    if first.starts_with("```")
                        || first.starts_with("~~~")
                        || first.starts_with("$$")
                        || first.starts_with("\\[")
                    {
                        slice.find('\n').map_or(0, |nl| (nl + 1).min(slice.len()))
                    } else {
                        0
                    }
                }
                _ => 0,
            };
            let bp = rope.char_to_byte(rope.byte_to_char((fs + offset).min(fe)));
            Some((doc.id, doc.revision, bp, rope.byte_to_char(bp)))
        }) else {
            return;
        };

        self.preview.markdown.source_drawer = Some(OpenSourceDrawer {
            doc: doc_id,
            range,
            kind,
        });
        self.preview.markdown.property_layout_dirty = true;
        self.preview.markdown.slide = true;
        self.preview.markdown.suppress_caret_scroll_once = true;
        self.preview.markdown.image_hover = None;
        self.preview.markdown.selection = None;
        self.preview.markdown.blocks.clear_selection();
        self.preview.markdown.session.live.clear_navigation();
        self.focus = Focus::Editor;
        if let Some(doc) = self.editor.active_mut() {
            doc.goal_cell = None;
            doc.record_cursors();
            doc.collapse_selections();
            doc.selection = plinth_core::Selection::point(char_pos);
        }
        self.preview
            .markdown
            .session
            .live
            .record_click(doc_id, byte_pos, false, char_pos, doc_rev);
        self.start_live_editing();
        self.reset_blink();
        self.request_redraw();
    }

    /// 关闭当前打开的顶部源码抽屉；若光标仍停留在闭合后不可见的非正文块内，收回实时光标。
    pub(crate) fn close_source_drawer(&mut self) {
        let Some(drawer) = self.preview.markdown.source_drawer.take() else {
            return;
        };
        self.preview.markdown.property_layout_dirty = true;
        self.preview.markdown.slide = true;
        self.preview.markdown.suppress_caret_scroll_once = true;
        if matches!(
            drawer.kind,
            SourceBlockKind::Math
                | SourceBlockKind::Mermaid
                | SourceBlockKind::Html
                | SourceBlockKind::Base
                | SourceBlockKind::Image
        ) {
            self.preview.markdown.session.live.clear_navigation();
        }
        self.request_redraw();
    }

    /// 当光标位于已打开的源码抽屉内按 `Escape` 时关闭抽屉。
    pub(crate) fn escape_source_drawer(&mut self) -> bool {
        let Some(drawer) = self.preview.markdown.source_drawer.as_ref() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if doc.id != drawer.doc {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let caret = rope.char_to_byte(doc.selection.head.min(rope.len_chars()));
        if drawer.range.start <= caret && caret <= drawer.range.end {
            self.close_source_drawer();
            return true;
        }
        false
    }

    /// 计算供 `LayoutInput::source_drawer` 使用的活动抽屉信息（仅实时可编辑模式且非纯净模式生效）。
    pub(crate) fn active_source_drawer_input(
        &self,
    ) -> Option<(std::ops::Range<usize>, SourceBlockKind)> {
        if !self.markdown_live() || self.markdown_hide_syntax() {
            return None;
        }
        let drawer = self.preview.markdown.source_drawer.as_ref()?;
        let doc = self.editor.active()?;
        if doc.id != drawer.doc || drawer.range.is_empty() {
            return None;
        }
        Some((drawer.range.clone(), drawer.kind))
    }

    /// 根据当前按钮矩形供 tooltip 查询。
    pub(crate) fn source_button_tooltip_rect(
        &self,
        button: SourceButtonKind,
    ) -> Option<(Rect, &'static str)> {
        let (mx, my) = self.pointer.mouse;
        let hit = self
            .hits
            .markdown_source_buttons
            .iter()
            .rev()
            .find(|b| b.button == button && b.rect.contains(mx, my))?;
        let label = match button {
            SourceButtonKind::Zoom => plinth_i18n::t!("preview-image-preview"),
            SourceButtonKind::ToggleSource => plinth_i18n::t!("preview-source-show"),
            SourceButtonKind::Copy => plinth_i18n::t!("preview-source-copy"),
            SourceButtonKind::Close => plinth_i18n::t!("preview-source-hide"),
        };
        Some((hit.rect, label))
    }
}

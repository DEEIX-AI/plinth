//! 源码抽屉状态管理与悬停操作（`[</>]` 展开/收起、`[放大预览]`、`[复制]`、`[×]`）。

use plinth_editor::DocumentId;
use plinth_render::Rect;
use plinth_typeset::SourceBlockKind;

use crate::app::hits::{SourceButtonKind, SourceTargetHit};
use crate::app::preview::markdown::viewer::DiagramView;
use crate::app::{App, Focus, NoticeKind};

/// 图片源码框内的删除命令裁剪结果。
pub(in crate::app) enum ImageSourceDelete {
    PassThrough,
    Consume,
    Apply(plinth_core::Transaction),
}

/// 当前打开的源码抽屉（锚定在文档 UTF-8 字节范围）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenSourceDrawer {
    pub(crate) doc: DocumentId,
    pub(crate) range: std::ops::Range<usize>,
    pub(crate) kind: SourceBlockKind,
    /// 展开 Mermaid 抽屉期间固定的长图开合标识。
    pub(crate) mermaid_toggle_id: Option<u64>,
    /// 当前源码内容对应的规范长图开合标识，关闭抽屉时用于迁移展开状态。
    pub(crate) canonical_mermaid_toggle_id: Option<u64>,
    /// 最近一次成功解析的有效 Mermaid 源码（用于编辑出错时保留预览提示）。
    pub(crate) last_valid_mermaid: Option<std::sync::Arc<str>>,
}

impl crate::app::preview::markdown::MarkdownPreview {
    /// 返回指定块类型的生效源码抽屉分栏模式（不支持分栏切换的块始终保持上下分栏）。
    pub(crate) fn effective_source_drawer_layout(
        &self,
        kind: SourceBlockKind,
    ) -> plinth_typeset::SourceDrawerLayout {
        if kind.supports_split_layout() {
            self.source_drawer_layout
        } else {
            plinth_typeset::SourceDrawerLayout::Stacked
        }
    }

    /// 取出当前打开的源码抽屉，并在其为展开的长 Mermaid 图时迁移展开标识至规范哈希。
    pub(crate) fn take_source_drawer(&mut self) -> Option<OpenSourceDrawer> {
        let drawer = self.source_drawer.take()?;
        if let Some(old_id) = drawer.mermaid_toggle_id
            && self.toggled.remove(&old_id)
            && let Some(canon_id) = drawer.canonical_mermaid_toggle_id
        {
            self.toggled.insert(canon_id);
        }
        Some(drawer)
    }
}

impl App {
    /// 返回窗口坐标 `(x, y)` 命中的源码抽屉/悬停按钮。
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
            .find(|b| {
                // 指针离开又返回时，上一帧的悬停按钮可能还没被重绘清除。
                b.rect.contains(x, y)
                    && (b.target.drawer_open
                        || b.target
                            .image
                            .is_none_or(|img| self.preview.markdown.image_hover == Some(img.rect)))
            })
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
        // 命中区来自上次排版，输入或切换文档后可能还没有重绘。
        if !self.markdown_version_matches(btn.target.version) {
            self.request_redraw();
            return;
        }
        match btn.button {
            SourceButtonKind::Zoom => match btn.target.kind {
                SourceBlockKind::Mermaid => {
                    if let Some(doc) = self.editor.active().map(|d| d.id) {
                        self.panels.outline.dock_hovered = false;
                        self.dismiss_outline_popover();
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
                self.toggle_source_drawer_for_target(&btn.target);
            }
            SourceButtonKind::ToggleSplit => {
                self.toggle_source_drawer_layout();
            }
            SourceButtonKind::Copy => {
                let source = btn.target.range.start;
                let Some(slice) = self
                    .editor
                    .active()
                    .and_then(|d| d.text().rope())
                    .and_then(|r| r.get_byte_slice(btn.target.range.clone()))
                else {
                    return;
                };
                let text = slice.to_string().trim_end_matches(['\r', '\n']).to_owned();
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
                if self
                    .preview
                    .markdown
                    .source_drawer
                    .as_ref()
                    .is_some_and(|drawer| {
                        drawer.kind == btn.target.kind && drawer.range == btn.target.range
                    })
                {
                    self.close_source_drawer();
                }
            }
        }
    }

    /// 打开指定范围与类型的源码抽屉，并将光标放入 `focus_range`（或 `range`）内部。
    pub(crate) fn open_source_drawer(
        &mut self,
        range: std::ops::Range<usize>,
        kind: SourceBlockKind,
        focus_range: Option<std::ops::Range<usize>>,
    ) {
        if !self.markdown_live() || self.markdown_hide_syntax() {
            return;
        }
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
                SourceBlockKind::Image if slice.starts_with("![[") => 3,
                SourceBlockKind::Image if slice.starts_with("![") => 2,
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
            mermaid_toggle_id: None,
            canonical_mermaid_toggle_id: None,
            last_valid_mermaid: None,
        });
        self.preview.markdown.property_layout_dirty = true;
        self.preview.markdown.slide = true;
        self.preview.markdown.suppress_caret_scroll_once = true;
        self.preview.markdown.image_hover = None;
        self.preview.markdown.selection = None;
        self.clear_block_selection_overlay();
        self.clear_table_selection_overlay();
        self.clear_virtual_tail();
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

    /// 关闭抽屉时，仍停在原文内的光标移到相邻的可见正文。只有嵌入块的文档使用文末虚拟行。
    pub(crate) fn close_source_drawer(&mut self) {
        let inside = self.caret_in_source_drawer();
        let Some(drawer) = self.preview.markdown.take_source_drawer() else {
            return;
        };
        self.preview.markdown.property_layout_dirty = true;
        self.preview.markdown.slide = true;
        self.preview.markdown.suppress_caret_scroll_once = true;
        if inside {
            self.preview.markdown.session.live.clear_navigation();
            let body_start = self.property_body_start().unwrap_or(0);
            let session = &self.preview.markdown.session;
            if let Some(doc) = self.editor.active_mut()
                && let Some(rope) = doc.text().rope()
            {
                let next = session
                    .layout
                    .as_ref()
                    .zip(session.parsed.as_deref())
                    .and_then(|(laid, parsed)| {
                        // 段内和容器中的图片关闭后回到图后，不能跳到另一项或文末虚拟行。
                        if drawer.kind == SourceBlockKind::Image
                            && let Some(br) = laid
                                .block_at_source(drawer.range.start)
                                .and_then(|i| laid.block_range(i))
                            && (drawer.range.start > br.start
                                || rope
                                    .get_byte_slice(drawer.range.end..br.end)
                                    .is_some_and(|s| s.chars().any(|c| !c.is_whitespace())))
                        {
                            return rope.try_byte_to_char(drawer.range.end).ok();
                        }
                        let bridge = plinth_richtext::SourceBridge::current(rope, parsed)
                            .with_paragraph_starts(doc.paragraph_starts());
                        plinth_richtext::session::caret_outside_block(
                            &bridge,
                            laid,
                            drawer.range,
                            false,
                            body_start,
                        )
                    });
                doc.selection = plinth_core::Selection::point(next.unwrap_or(rope.len_chars()));
                doc.goal_cell = None;
                if next.is_none() {
                    self.open_paragraph_below_body();
                }
            }
            self.reset_blink();
        }
        self.request_redraw();
    }

    /// 打开或收起目标块对应的源码抽屉（供 `[</>]` 按钮与单击 Mermaid 预览共用）。
    pub(in crate::app) fn toggle_source_drawer_for_target(&mut self, target: &SourceTargetHit) {
        let active_doc_id = self.editor.active().map(|doc| doc.id);
        let block_range = self
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .and_then(|l| l.block_range(target.block).cloned());
        let rope = self.editor.active().and_then(|d| d.text().rope());
        let drawer_range = match (block_range, rope) {
            // 图片的命中范围已经是单张图片的完整原文。即使是列表或表格的一部分，
            // 也只编辑、复制这一段，保留容器和相邻内容的正常排版。
            _ if target.kind == SourceBlockKind::Image => target.range.clone(),
            (Some(br), Some(rope)) if br.start < br.end && br.end <= rope.len_bytes() => {
                let s = rope.char_to_byte(rope.byte_to_char(br.start));
                let e = rope.char_to_byte(rope.byte_to_char(br.end));
                let trimmed_end = if s < e {
                    let text = rope.byte_slice(s..e).to_string();
                    s + text.trim_end_matches(['\r', '\n']).len()
                } else {
                    e
                };
                if target.range.start > s || target.range.end < trimmed_end {
                    s..e
                } else {
                    target.range.clone()
                }
            }
            _ => target.range.clone(),
        };
        let already_open = self
            .preview
            .markdown
            .source_drawer
            .as_ref()
            .is_some_and(|d| {
                active_doc_id == Some(d.doc)
                    && (d.range == drawer_range
                        || (d.range.start <= target.range.start && target.range.end <= d.range.end))
            });
        if already_open {
            self.close_source_drawer();
        } else {
            self.open_source_drawer(drawer_range, target.kind, Some(target.range.clone()));
            if target.kind == SourceBlockKind::Mermaid
                && let Some(drawer) = self.preview.markdown.source_drawer.as_mut()
            {
                drawer.mermaid_toggle_id = target.toggle_id;
                drawer.canonical_mermaid_toggle_id = target.toggle_id;
                drawer.last_valid_mermaid = plinth_typeset::is_supported_mermaid(&target.text)
                    .then(|| std::sync::Arc::clone(&target.text));
            }
        }
    }

    /// 切换源码抽屉的排布模式（上下分栏 / 左右分栏）。
    pub(in crate::app) fn toggle_source_drawer_layout(&mut self) {
        use plinth_typeset::SourceDrawerLayout;
        self.preview.markdown.source_drawer_layout =
            match self.preview.markdown.source_drawer_layout {
                SourceDrawerLayout::Stacked => SourceDrawerLayout::SideBySide,
                SourceDrawerLayout::SideBySide => SourceDrawerLayout::Stacked,
            };
        self.preview.markdown.property_layout_dirty = true;
        self.preview.markdown.slide = false;
        self.preview.markdown.suppress_caret_scroll_once = true;
        self.request_redraw();
    }

    /// 窗口坐标 `(x, y)` 是否位于 Mermaid 图表预览区域（闭合态整块或展开态预览侧）。
    pub(in crate::app) fn over_mermaid_preview(&self, x: f32, y: f32) -> bool {
        if !self.preview.markdown.area.contains(x, y) {
            return false;
        }
        self.hits.markdown_source_targets.iter().any(|t| {
            t.kind == SourceBlockKind::Mermaid
                && if t.drawer_open {
                    t.preview_rect.is_some_and(|pr| pr.contains(x, y)) && !t.rect.contains(x, y)
                } else {
                    t.rect.contains(x, y)
                }
        })
    }

    /// 下方源码不沿用正文的光标居中策略，以免预览上下漂移。
    pub(crate) fn editing_below_preview(&self) -> bool {
        let md = &self.preview.markdown;
        md.source_drawer.as_ref().is_some_and(|drawer| {
            drawer.kind == SourceBlockKind::Image
                || (drawer.kind.preview_first()
                    && md.effective_source_drawer_layout(drawer.kind)
                        == plinth_typeset::SourceDrawerLayout::Stacked)
        }) && self.caret_in_source_drawer()
    }

    pub(in crate::app) fn caret_in_source_drawer(&self) -> bool {
        self.preview
            .markdown
            .source_drawer
            .as_ref()
            .is_some_and(|drawer| {
                self.editor.active().is_some_and(|doc| doc.id == drawer.doc)
                    && self
                        .live_caret_source()
                        .is_some_and(|at| drawer.range.start <= at && at <= drawer.range.end)
            })
    }

    /// 当光标位于已打开的源码抽屉内按 Escape 时关闭抽屉。
    pub(crate) fn escape_source_drawer(&mut self) -> bool {
        if !self.caret_in_source_drawer() {
            return false;
        }
        self.close_source_drawer();
        true
    }

    /// 为本次排版准备活动源码抽屉状态；退出实时可编辑模式或进入纯净模式时同步收尾并迁移展开态。
    pub(crate) fn prepare_source_drawer_for_layout(
        &mut self,
    ) -> Option<plinth_typeset::ActiveSourceDrawer> {
        if !self.markdown_live() || self.markdown_hide_syntax() {
            self.preview.markdown.take_source_drawer();
            return None;
        }
        self.active_source_drawer_input()
    }

    /// 排版完成后回填 Mermaid 规范展开标识，并在抽屉不再命中任何块时安全清理。
    pub(crate) fn sync_source_drawer_after_layout(
        &mut self,
        laid: &crate::app::preview::markdown::laid::Laid,
    ) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let doc_id = doc.id;
        let is_checked = self.preview.markdown.is_checked(doc);
        if self
            .preview
            .markdown
            .source_drawer
            .as_ref()
            .is_none_or(|d| d.doc != doc_id)
        {
            return;
        }
        let open_target = laid
            .iter_blocks()
            .find_map(|(_, _, b)| b.source_targets().iter().find(|t| t.drawer_open));
        if let Some(st) = open_target {
            if st.kind == SourceBlockKind::Mermaid
                && let Some(drawer) = self
                    .preview
                    .markdown
                    .source_drawer
                    .as_mut()
                    .filter(|d| d.doc == doc_id)
            {
                drawer.canonical_mermaid_toggle_id = st
                    .canonical_toggle_id
                    .or(drawer.canonical_mermaid_toggle_id);
                if let Some(valid) = &st.valid_mermaid {
                    drawer.last_valid_mermaid = Some(std::sync::Arc::clone(valid));
                } else if st.clear_fallback_mermaid {
                    drawer.last_valid_mermaid = None;
                }
            }
        } else if is_checked {
            self.preview.markdown.take_source_drawer();
        }
    }

    /// 计算供 `LayoutInput::source_drawer` 使用的活动抽屉信息（仅实时可编辑模式且非纯净模式生效）。
    pub(crate) fn active_source_drawer_input(&self) -> Option<plinth_typeset::ActiveSourceDrawer> {
        if !self.markdown_live() || self.markdown_hide_syntax() {
            return None;
        }
        let drawer = self.preview.markdown.source_drawer.as_ref()?;
        let doc = self.editor.active()?;
        if doc.id != drawer.doc || drawer.range.is_empty() {
            return None;
        }
        Some(plinth_typeset::ActiveSourceDrawer {
            range: drawer.range.clone(),
            kind: drawer.kind,
            layout: self
                .preview
                .markdown
                .effective_source_drawer_layout(drawer.kind),
            mermaid_toggle_id: drawer.mermaid_toggle_id,
            fallback_mermaid: drawer.last_valid_mermaid.clone(),
        })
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
            SourceButtonKind::Zoom if hit.target.kind == SourceBlockKind::Mermaid => {
                plinth_i18n::t!("preview-mermaid-preview")
            }
            SourceButtonKind::Zoom => plinth_i18n::t!("preview-image-preview"),
            SourceButtonKind::ToggleSource => plinth_i18n::t!("preview-source-show"),
            SourceButtonKind::ToggleSplit => match self.preview.markdown.source_drawer_layout {
                plinth_typeset::SourceDrawerLayout::Stacked => {
                    plinth_i18n::t!("preview-source-split-side")
                }
                plinth_typeset::SourceDrawerLayout::SideBySide => {
                    plinth_i18n::t!("preview-source-split-stack")
                }
            },
            SourceButtonKind::Copy => plinth_i18n::t!("preview-source-copy"),
            SourceButtonKind::Close => plinth_i18n::t!("preview-source-hide"),
        };
        Some((hit.rect, label))
    }
}

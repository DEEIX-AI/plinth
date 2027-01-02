//! Markdown 预览的滚动：锚点跳转、表格的横向滚动，以及与源代码一侧的同步。

use web_time::{Duration, Instant};

use super::*;

/// 分帧排版的状态，见 [`Later`](super::laid::Later)。
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct CatchUp {
    /// 一帧中排版视口之外的块的时限；`None` 时取
    /// [`LAYOUT_BUDGET`](super::laid::LAYOUT_BUDGET)，测试中不设时限。
    budget: Option<Duration>,
    /// 本帧绘制后是否仍有沿用旧结果的块；为真时逐帧重绘，直到全部排完。
    pending: bool,
}

impl CatchUp {
    /// 返回本帧排版视口之外的块的截止时刻。
    fn deadline(&self) -> Instant {
        let default = if cfg!(test) {
            Duration::from_secs(3600)
        } else {
            super::laid::LAYOUT_BUDGET
        };
        Instant::now() + self.budget.unwrap_or(default)
    }
}

impl MarkdownPreview {
    /// 开始新的一帧绘制前，清除上一帧遗留的分帧补排标记。
    pub(crate) fn begin_frame(&mut self) {
        self.catch_up.pending = false;
    }

    /// 返回本帧分帧排版视口外块的截止时刻。
    pub(crate) fn catch_up_deadline(&self) -> Instant {
        self.catch_up.deadline()
    }

    /// 本帧排版完成后记录是否仍有未补排的块。
    pub(crate) fn finish_catch_up(&mut self, pending: bool) {
        self.catch_up.pending = pending;
    }

    /// 预览是否有正在进行的过渡动画或分帧补排任务。
    pub(crate) fn animating(&self) -> bool {
        self.toc.animating() || self.catch_up.pending || self.anchor_flash.is_some()
    }

    /// 清除已经播放完成的预览过渡时钟。
    pub(crate) fn settle_animations(&mut self) {
        self.toc.settle();
        if self.anchor_flash.is_some_and(|(_, clock)| clock.done()) {
            self.anchor_flash = None;
        }
        if self.motion.as_ref().is_some_and(|m| m.clock.done()) {
            self.motion = None;
        }
    }

    /// 窗口坐标 `(x, y)` 是否落在预览正文栏内，或落在可横向展开的宽表格可视区域内。
    pub(crate) fn in_content_at(&self, x: f32, y: f32) -> bool {
        let (area_y, scroll) = (self.drawn.clip().y, self.drawn.visual_offset());
        self.session
            .layout
            .as_ref()
            .is_none_or(|laid| laid.in_content_at(area_y, scroll, x, y))
    }

    /// 预览上窗口坐标 `(x, y)` 处是整份文字里的第几个字符。
    pub(crate) fn offset_at(&self, x: f32, y: f32) -> Option<VisualOffset> {
        if let Some(hits) = self.presented.as_ref().and_then(|f| f.saved.as_deref()) {
            return hits.offset_at(x, y);
        }
        self.session.layout.as_ref()?.offset_at(
            self.drawn.clip().y,
            self.drawn.visual_offset(),
            x,
            y,
        )
    }

    /// 预览上窗口坐标 `(x, y)` 处的字在原文中的字节偏移。
    pub(crate) fn source_at(&self, x: f32, y: f32) -> Option<usize> {
        if let Some(hits) = self.presented.as_ref().and_then(|f| f.saved.as_deref()) {
            return hits.source_at(x, y);
        }
        self.session.layout.as_ref()?.source_at(
            self.drawn.clip().y,
            self.drawn.visual_offset(),
            x,
            y,
        )
    }

    /// 把窗口坐标 `(x, y)` 处可横向滚动的表格横向滚动 `dx`，返回是否滚动了。
    pub(crate) fn scroll_table(&mut self, x: f32, y: f32, dx: f32) -> bool {
        self.preserve_source_frame();
        let (area_y, scroll) = (self.drawn.clip().y, self.drawn.visual_offset());
        let Some(key) = self
            .session
            .layout
            .as_mut()
            .and_then(|laid| laid.scroll_table(area_y, scroll, x, y, dx))
        else {
            return false;
        };
        self.link_hover = None;
        self.last_table = Some(key);
        true
    }

    /// 整份文字里第 `offset` 个字符所在那一行的上边缘。
    pub(crate) fn offset_top(&self, offset: usize) -> Option<f32> {
        self.session.layout.as_ref()?.offset_top(offset)
    }

    /// 整份排版文字（各块文字拼起来）。
    pub(crate) fn full_text(&self) -> Option<String> {
        self.session.layout.as_ref().map(laid::Laid::full_text)
    }

    /// 锚点 `anchor`（标题、显式 id、唯一 `<summary>`、脚注、脚注引用）的上边缘和高度。
    pub(crate) fn anchor_box(&self, anchor: &str) -> Option<(f32, f32)> {
        let anchor = percent_decode(anchor).to_lowercase();
        if let Some(found) = self.session.layout.as_ref()?.anchor_box(&anchor) {
            return Some(found);
        }
        let parsed = self.session.parsed.as_deref()?;
        let resolved = plinth_richtext::resolve_markdown_anchor(parsed, &anchor)?;
        self.session
            .layout
            .as_ref()?
            .anchor_box(&resolved.anchor_key)
    }

    /// 锚点 `anchor` 在内容里的高度。
    #[cfg(test)]
    pub(crate) fn anchor_top(&self, anchor: &str) -> Option<f32> {
        let anchor = percent_decode(anchor).to_lowercase();
        self.session.layout.as_ref()?.anchor_top(&anchor)
    }
}

impl App {
    /// 计算全文 Markdown 预览中跳转目标的纵向滚动偏移（逻辑像素）。
    ///
    /// 返回值减去了文档顶部内边距 `pad` 并下限夹紧到 `0.0`：文档顶部的第一个标题停在 `0.0`，
    /// 后续标题滚动到视口顶部下方留有 `pad` 高度的位置，避免标题贴边显示。
    fn markdown_heading_scroll_target(
        &self,
        byte: Option<usize>,
        line: usize,
        line_count: usize,
    ) -> Option<f32> {
        let laid = self.preview.markdown.session.layout.as_ref()?;
        let y = byte
            .and_then(|b| laid.source_top(b))
            .unwrap_or_else(|| laid.y_of_line(line as f32, line_count));
        Some(laid.content_y(y).max(0.0))
    }

    /// 展开包含 `anchor` 的折叠标题和 `<details>` 祖先块；若发生了展开则返回 `true` 等待重排。
    fn reveal_markdown_anchor(&mut self, id: DocumentId, anchor: &str) -> bool {
        let decoded = percent_decode(anchor).to_lowercase();
        let (details_ancestors, top_block_byte) = {
            let Some(parsed) = self.preview.markdown.parsed_for(id) else {
                return false;
            };
            let resolved = plinth_richtext::resolve_markdown_anchor(parsed, &decoded);
            let ancestors = resolved
                .as_ref()
                .map(|r| r.ancestors.clone())
                .unwrap_or_default();
            let top_byte = if let Some(r) = resolved {
                parsed.ranges.get(r.top_block).map(|range| range.start)
            } else {
                let target_slug = plinth_preview::markdown::slug(&decoded);
                let main_len = plinth_preview::markdown::blocks::main_body_block_count(parsed);
                (0..main_len).find_map(|i| {
                    if let plinth_preview::markdown::Block::Heading(_, inline) = &parsed.blocks[i]
                        && (inline
                            .ids
                            .iter()
                            .any(|hid| hid.eq_ignore_ascii_case(&decoded))
                            || inline.text.trim().to_lowercase() == decoded
                            || plinth_preview::markdown::slug(&inline.text) == target_slug)
                    {
                        parsed.ranges.get(i).map(|r| r.start)
                    } else {
                        None
                    }
                })
            };
            (ancestors, top_byte)
        };
        let mut expanded = false;
        if let Some(byte) = top_block_byte
            && self.markdown_collapsible_headings_on()
        {
            expanded |= self.reveal_markdown_source(byte);
        }
        let mut first_toggled = None;
        for (toggle_id, default_open) in details_ancestors {
            let currently_open = default_open != self.preview.markdown.toggled.contains(&toggle_id);
            if !currently_open {
                if default_open {
                    self.preview.markdown.toggled.remove(&toggle_id);
                } else {
                    self.preview.markdown.toggled.insert(toggle_id);
                }
                first_toggled.get_or_insert(toggle_id);
            }
        }
        if let Some(id) = first_toggled {
            self.preview.markdown.toggled_now = Some(id);
            self.preview.markdown.property_layout_dirty = true;
            self.request_redraw();
            expanded = true;
        }
        expanded
    }

    /// 排版完成后，若有属于该文档的待跳转标题（见 [`App::open_markdown_file`]），滚动到该标题。
    pub(crate) fn scroll_to_pending_anchor(&mut self) {
        let md = &mut self.preview.markdown;
        let Some((id, anchor)) = md
            .pending_anchor
            .take_if(|(id, _)| md.session.doc_id == Some(*id))
        else {
            return;
        };
        if self.reveal_markdown_anchor(id, &anchor) {
            self.preview.markdown.pending_anchor = Some((id, anchor));
            return;
        }
        match self.preview.markdown.anchor_box(&anchor) {
            Some(bounds) => {
                self.scroll_markdown_to(bounds.0);
                self.mark_anchor(bounds);
            }
            None => self.flash(t!("preview-markdown-heading-not-found")),
        }
    }

    /// 计算原文目标位置在 Markdown 预览内容区中的纵向范围并点亮淡出的强调色脉冲。
    fn flash_markdown_source_line(&mut self, byte: Option<usize>, line: usize, line_count: usize) {
        let Some(y) = self.markdown_heading_scroll_target(byte, line, line_count) else {
            return;
        };
        let h = (self.markdown_base_size() * 1.9).max(28.0);
        self.preview.markdown.anchor_flash = self
            .clock(crate::app::animation::JUMP_PULSE)
            .map(|clock| ((y, h), clock));
    }

    /// 退出实时语法展开或首次排版完成后，执行大纲/符号面板或外部 `open` 发起的 Markdown 平滑跳转。
    pub(crate) fn scroll_to_pending_source_jump(&mut self) {
        let Some((id, byte, line, flash)) = self
            .preview
            .markdown
            .pending_source_jump
            .take_if(|(id, _, _, _)| self.preview.markdown.session.doc_id == Some(*id))
        else {
            return;
        };
        if let Some(b) = byte
            && self.reveal_markdown_source(b)
        {
            self.preview.markdown.pending_source_jump = Some((id, byte, line, flash));
            return;
        }
        let Some(doc) = self.editor.active().filter(|doc| doc.id == id) else {
            return;
        };
        let line_count = doc.text().line_count();
        if let Some(target) = self.markdown_heading_scroll_target(byte, line, line_count) {
            self.glide_pane_to_with(
                ScrollTarget::Markdown,
                target,
                crate::app::animation::OUTLINE_GLIDE,
                1.0,
            );
            if flash {
                self.flash_markdown_source_line(byte, line, line_count);
            }
        }
    }

    /// 在全文 Markdown 预览中跳转到大纲/符号位置：选中符号名称、收起实时源码语法展开，
    /// 并平滑滚动到目标标题上方（保留顶部留白，文首一级标题保留完整上边距）。
    pub(in crate::app) fn jump_to_markdown_heading(&mut self, line: usize, col: usize, len: usize) {
        self.jump_to_markdown_line(line, col, len, false);
    }

    /// 在 Markdown 预览中跳转到原文第 `line` 行、第 `col` 列；`flash` 为真时触发 `JUMP_PULSE` 脉冲底纹。
    pub(in crate::app) fn jump_to_markdown_line(
        &mut self,
        line: usize,
        col: usize,
        len: usize,
        flash: bool,
    ) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let doc_id = doc.id;
        let revision = doc.revision;
        let line_count = doc.text().line_count();
        let start = doc.text().line_col_to_pos(line, col);
        let end = start + len;
        let byte = doc
            .text()
            .rope()
            .map(|r| r.char_to_byte(start.min(r.len_chars())));
        let head_byte = doc
            .text()
            .rope()
            .map(|r| r.char_to_byte(end.min(r.len_chars())));

        let before = self.markdown_point();
        self.track_navigation();
        if let Some(doc) = self.editor.active_mut() {
            doc.selection = plinth_core::Selection::new(start, end);
            doc.goal_cell = None;
        }
        self.finish_document_navigation(before);
        let was_live_editing = self.live_editing();
        self.preview.markdown.session.live.leave_mode();
        let _ = self
            .preview
            .markdown
            .session
            .live
            .advance_followed(head_byte.map(|b| (doc_id, b, revision)));
        let unfolded = byte.is_some_and(|b| self.reveal_markdown_source(b));
        self.preview.markdown.pending_anchor = None;

        let layout_ready = !was_live_editing
            && !unfolded
            && self.preview.markdown.session.doc_id == Some(doc_id)
            && self.preview.markdown.pending.is_none()
            && self
                .preview
                .markdown
                .session
                .layout
                .as_ref()
                .is_some_and(|l| !l.pending());
        if layout_ready
            && let Some(target) = self.markdown_heading_scroll_target(byte, line, line_count)
        {
            self.preview.markdown.pending_source_jump = None;
            self.glide_pane_to_with(
                ScrollTarget::Markdown,
                target,
                crate::app::animation::OUTLINE_GLIDE,
                1.0,
            );
            if flash {
                self.flash_markdown_source_line(byte, line, line_count);
            }
        } else {
            self.settle_glide_of(ScrollTarget::Markdown);
            self.preview.markdown.pending_source_jump = Some((doc_id, byte, line, flash));
        }

        self.reset_blink();
        self.request_redraw();
    }

    /// 可横向滚动的表格 `key`（见 [`TableBar::key`]）当前的横向滚动位置（逻辑像素）。
    pub(crate) fn markdown_table_scroll(&self, key: (usize, usize)) -> f32 {
        (self.preview.markdown.session.layout.as_ref())
            .map_or(0.0, |laid| laid.hscroll_of(key.0, key.1))
    }

    /// 拖动表格的水平滚动条：按鼠标横坐标 `x` 和按下时在滑块上的位置 `grab` 设置滚动位置。
    pub(in crate::app) fn drag_markdown_table_scrollbar(&mut self, x: f32, grab: f32) {
        let Some(bar) = self.hits.markdown_table_bar else {
            return;
        };
        let scroll = self.markdown_table_scroll(bar.key);
        let Some(thumb) = crate::layout::hscrollbar_thumb(bar.track, scroll, bar.content) else {
            return;
        };
        let max = bar.content - bar.track.w;
        let to = crate::layout::scroll_for_thumb(bar.track.x, bar.track.w, thumb.w, x, grab, max);
        self.preview.markdown.preserve_source_frame();
        if let Some(laid) = self.preview.markdown.session.layout.as_mut() {
            laid.set_hscroll(bar.key, to.clamp(0.0, max));
            self.preview.markdown.link_hover = None;
        }
        self.preview.markdown.last_table = Some(bar.key);
        self.request_redraw();
    }

    pub(crate) fn scroll_markdown(&mut self, dy: f32) {
        let y = self.preview.markdown.scroll() - dy;
        self.scroll_markdown_to(y);
    }

    fn mark_anchor(&mut self, bounds: (f32, f32)) {
        // Landing feedback also works without a scroll animation.
        self.preview.markdown.anchor_flash = Some((
            bounds,
            crate::app::animation::Clock::new(crate::app::animation::TOC_FLASH),
        ));
        self.preview.markdown.toc.clear_flash();
    }

    /// 跳转到预览中的锚点 `anchor`（标题、脚注、脚注引用）；找不到时提示。
    ///
    /// 标题滚动到预览顶部。脚注和脚注引用滚动到预览上部三分之一处，上方保留一段上下文，并像
    /// 点击标题列表一样铺一层逐渐淡出的底色，标示跳转的目标：脚注集中在文末，滚动到底之后
    /// 仅凭位置看不出是哪一条。
    pub(in crate::app) fn jump_to_anchor(&mut self, anchor: &str) {
        self.cancel_pending_text_jump();
        if let Some(id) = self.editor.active().map(|d| d.id)
            && self.reveal_markdown_anchor(id, anchor)
        {
            self.preview.markdown.pending_anchor = Some((id, anchor.to_owned()));
            return;
        }
        let Some((top, height)) = self.preview.markdown.anchor_box(anchor) else {
            self.flash(t!("preview-markdown-heading-not-found"));
            return;
        };
        self.mark_anchor((top, height));
        let lower = anchor.to_lowercase();
        if !(lower.starts_with("fn-") || lower.starts_with("fnref-")) {
            // 书中不用过渡：过渡中的滚动会被当成用户滚动，不再对齐。
            if self.hold_book_at(top) {
                self.settle_glide_of(ScrollTarget::Markdown);
                self.scroll_markdown_to(top);
                return;
            }
            self.glide_pane_to_with(
                ScrollTarget::Markdown,
                top,
                crate::app::animation::OUTLINE_GLIDE,
                1.0,
            );
            return;
        }
        self.glide_pane_to(
            ScrollTarget::Markdown,
            top - self.preview.markdown.area.h / 3.0,
        );
    }

    /// 先跟随编辑光标，再处理明确的阅读跳转，最后固定绘制与命中共用的视口。
    pub(crate) fn position_markdown_frame(
        &mut self,
        laid: super::laid::Laid,
        still: Option<(usize, f32)>,
        split: bool,
    ) -> super::laid::Laid {
        let suppress_scroll = std::mem::take(&mut self.preview.markdown.suppress_caret_scroll_once);
        if !suppress_scroll {
            self.keep_markdown_caret_still(still, &laid);
        }
        self.preview.markdown.session.mount_view(laid);
        self.follow_live_caret(suppress_scroll);
        // 分栏时右边跟着左边滚；刚换成只看预览时对齐一次。
        if split {
            self.sync_markdown_scroll();
        } else {
            self.align_markdown_once();
        }
        self.scroll_to_pending_anchor();
        self.scroll_to_pending_toc_jump();
        self.scroll_to_pending_source_jump();
        self.apply_pending_image_return();
        self.hold_book_place();
        // `layout` 刚在上面放进去，取出时一定存在。
        let laid = self
            .preview
            .markdown
            .session
            .unmount_view()
            .expect("刚放进去");

        // 临时帧可以裁到可见范围，但不能用尚未计入空行的高度截短阅读位置。
        self.prepare_markdown_viewport(
            laid.pending() || (self.markdown_live() && !laid.has_source_rows()),
        );
        laid
    }

    /// 固定本帧的绘制与命中坐标。补排或跳转尚未完成时保留逻辑目标。
    pub(crate) fn prepare_markdown_viewport(&mut self, pending: bool) {
        let view = self.markdown_viewport();
        self.preview.markdown.drawn = view;
        let clamped = view.metrics().offset;
        if !pending
            && self.preview.markdown.scroll() > clamped
            && !self.is_pane_gliding(ScrollTarget::Markdown)
        {
            self.preview.markdown.set_scroll(clamped);
        }
    }

    /// 若本次切换收起了位于视口上方的折叠图按钮，立即回退滚动偏移并返回 `true`。
    pub(crate) fn maybe_anchor_collapsed_diagram_scroll(
        &mut self,
        laid: &super::laid::Laid,
        toggled: Option<u64>,
        old_toggle: Option<(f32, f32)>,
        prev_scroll: f32,
    ) -> bool {
        let Some((id, (old_y, old_h))) = toggled.zip(old_toggle) else {
            return false;
        };
        let Some((_, new_y, new_h)) = laid.details_box(id) else {
            return false;
        };
        let dy = (new_y + new_h * 0.5) - (old_y + old_h * 0.5);
        if dy >= -0.5 {
            return false;
        }
        self.anchor_collapsed_diagram_scroll(laid, (prev_scroll + dy).max(0.0));
        self.preview.markdown.motion = None;
        true
    }

    /// 收起很高的折叠图后立即把滚动位置回退到对应偏移，让触发按钮和下一节停在原处。
    pub(crate) fn anchor_collapsed_diagram_scroll(
        &mut self,
        laid: &super::laid::Laid,
        target_y: f32,
    ) {
        self.settle_glide_of(ScrollTarget::Markdown);
        let before = self.preview.markdown.scroll();
        self.preview.markdown.scroll_to(target_y);
        if (self.preview.markdown.scroll() - before).abs() > 0.01 {
            self.cancel_pending_text_jump();
            self.preview.markdown.code_hover = None;
            self.preview.markdown.source_hover = None;
            self.preview.markdown.image_hover = None;
            self.preview.markdown.link_hover = None;
            self.preview.markdown.table_hover = None;
            self.preview.markdown.blocks.hover_unit = None;
            self.preview.markdown.blocks.hover_on_handle = false;
            self.preview.markdown.blocks.hover_since = None;
            self.preview.markdown.blocks.hover_shown = false;
            self.preview.markdown.hover_heading_fold = None;
            self.preview.markdown.hover_heading_row = None;
        }
        if self.markdown_shown_area() != Some(self.layout.split) {
            return;
        }
        let max = self.max_scroll_line();
        let y = self.preview.markdown.scroll();
        if let Some(doc) = self.editor.active_mut() {
            let line = laid.line_of_y(y, doc.text().line_count());
            set_scroll_line(doc, text_row(doc, line).clamp(0.0, max.max(0.0)));
            self.preview.markdown.synced = Some((doc.id, doc.scroll_line, laid.height()));
        }
    }

    /// 将预览滚动到 `y`；分栏时左侧的文字随之滚动到对应位置。
    pub(crate) fn scroll_markdown_to(&mut self, y: f32) {
        let before = self.preview.markdown.scroll();
        // 用户在提交到首帧之间滚开时，也要消费这一笔移动。只清掉临时偏移的话，
        // 下一帧仍会把刚才的输入当成新落点，抢回阅读位置。
        if let Some(pending) = self.preview.markdown.preview_follow.as_ref()
            && let Some(doc) = self.editor.active().filter(|doc| pending.matches(doc))
            && let Some(source) = self.live_caret_source()
        {
            self.preview.markdown.session.live.advance_followed(Some((
                doc.id,
                source,
                doc.revision,
            )));
        }
        self.preview.markdown.scroll_to(y);
        if (self.preview.markdown.scroll() - before).abs() > 0.01 {
            self.cancel_pending_text_jump();
            self.preview.markdown.code_hover = None;
            self.preview.markdown.source_hover = None;
            self.preview.markdown.image_hover = None;
            self.preview.markdown.link_hover = None;
            self.preview.markdown.table_hover = None;
            self.preview.markdown.blocks.hover_unit = None;
            self.preview.markdown.blocks.hover_on_handle = false;
            self.preview.markdown.blocks.hover_since = None;
            self.preview.markdown.blocks.hover_shown = false;
            self.preview.markdown.hover_heading_fold = None;
            self.preview.markdown.hover_heading_row = None;
        }
        self.request_redraw();
        if self.markdown_shown_area() != Some(self.layout.split) {
            return;
        }
        let max = self.max_scroll_line();
        let y = self.preview.markdown.scroll();
        let (Some(laid), Some(doc)) = (
            self.preview.markdown.session.layout.as_ref(),
            self.editor.active_mut(),
        ) else {
            return;
        };
        let line = laid.line_of_y(y, doc.text().line_count());
        set_scroll_line(doc, text_row(doc, line).clamp(0.0, max.max(0.0)));
        self.preview.markdown.synced = Some((doc.id, doc.scroll_line, laid.height()));
    }

    /// 滚动文字，使原文第 `line` 行（小数）位于顶部。
    pub(in crate::app) fn scroll_text_to(&mut self, line: f32) {
        let max = self.max_scroll_line();
        if let Some(doc) = self.editor.active_mut() {
            set_scroll_line(doc, text_row(doc, line).clamp(0.0, max.max(0.0)));
        }
    }

    /// 将预览滚动到文字顶端那一行对应的位置；仅在刚切换为只显示预览后执行一次。
    ///
    /// 位置的计算使用分栏同步滚动的映射。
    ///
    /// 排版完成之后、绘制之前调用。
    pub(crate) fn align_markdown_once(&mut self) {
        let (Some(laid), Some(doc)) = (
            self.preview.markdown.session.layout.as_ref(),
            self.editor.active(),
        ) else {
            return;
        };
        if self.preview.markdown.align != Some(doc.id) {
            return;
        }
        self.preview.markdown.align = None;
        if self.markdown_typewriter() {
            return;
        }
        let y = laid.y_of_line(text_line(doc), doc.text().line_count());
        self.preview.markdown.scroll_to(y);
    }

    /// 分栏时左侧文字滚动或预览重排后，将右侧滚动到对应位置。
    ///
    /// 绘制预览之前调用。
    pub(crate) fn sync_markdown_scroll(&mut self) {
        let (Some(laid), Some(doc)) = (
            self.preview.markdown.session.layout.as_ref(),
            self.editor.active(),
        ) else {
            return;
        };
        let now = (doc.id, doc.scroll_line, laid.height());
        if self.preview.markdown.synced == Some(now) {
            return;
        }
        let y = laid.y_of_line(text_line(doc), doc.text().line_count());
        self.preview.markdown.scroll_to(y);
        self.preview.markdown.synced = Some(now);
    }

    /// 横向滚动窗口坐标 `(x, y)` 处的可横向滚动表格，返回是否消费了该滚轮事件。
    pub(in crate::app) fn scroll_markdown_table(&mut self, x: f32, y: f32, dx: f32) -> bool {
        if self.preview.markdown.scroll_table(x, y, dx) {
            self.request_redraw();
            return true;
        }
        false
    }

    /// 在切换显示方式之前调用：返回只看预览时预览顶部对应的原文行号（小数）。
    ///
    /// 切换为源代码或分栏后，文字滚动到该行（[`App::scroll_text_to`]）；不是只看预览或尚未
    /// 排版时为 `None`。切换为只看预览时，记录在排版完成后对齐一次（见
    /// [`App::align_markdown_once`]）；光标所在的块在预览上开始编辑后才显示原文。
    pub(in crate::app) fn leave_markdown_mode(&mut self, mode: PreviewMode) -> Option<f32> {
        let doc = self.editor.active()?;
        let old = doc.preview_mode();
        if old == mode || doc.preview_kind() != Some(PreviewKind::Markdown) {
            return None;
        }
        self.preview.markdown.session.live.leave_doc_mode(doc.id);
        self.cancel_pending_text_jump();
        self.preview.markdown.editing.leave();
        self.cancel_document_composition();
        let doc = self.editor.active_mut()?;
        doc.history.seal();
        if mode == PreviewMode::Preview {
            self.preview.markdown.align = Some(doc.id);
            return None;
        }
        let laid = self.preview.markdown.session.layout.as_ref()?;
        (old == PreviewMode::Preview && self.preview.markdown.session.doc_id == Some(doc.id))
            .then(|| laid.line_of_y(self.preview.markdown.scroll(), doc.text().line_count()))
    }
}

/// 返回文字滚动位置的第一个显示行 `doc.scroll_line` 对应的原文行号（小数：自动换行折成
/// 多段的行按段数等分）。
fn text_line(doc: &plinth_editor::Document) -> f32 {
    let row = doc.scroll_line.max(0.0);
    let (line, part) = doc.line_and_part(row as usize);
    let rows = doc.rows_of(line).max(1) as f64;
    line as f32 + ((part as f64 + row.fract()) / rows) as f32
}

/// [`text_line`] 的逆运算：返回原文第 `line` 行（小数）对应的显示行。
fn text_row(doc: &plinth_editor::Document, line: f32) -> f64 {
    let last = doc.text().line_count().saturating_sub(1);
    let whole = (line.max(0.0) as usize).min(last);
    let rows = doc.rows_of(whole).max(1) as f64;
    doc.row_of(whole) as f64 + f64::from((line - whole as f32).clamp(0.0, 1.0)) * rows
}

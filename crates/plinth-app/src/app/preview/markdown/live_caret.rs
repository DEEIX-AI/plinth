//! 可编辑 Markdown 的光标移动、折行归属和视口跟随适配器。
//!
//! 纯状态与导航算法位于 `plinth_richtext::session`，本模块负责对接活动文档与滚动视图。

use plinth_richtext::{
    horizontal_move_target, resolve_vertical_position, row_affinity, settle_caret_target,
    vertical_move_target,
};

use crate::app::{App, ScrollTarget};

impl App {
    /// 结束一次可编辑 Markdown 的编辑操作：清除竖直目标列并保持实时编辑态。
    pub(in crate::app) fn finish_live_edit(&mut self) {
        let doc = self.editor.active().map(|d| d.id);
        self.preview.markdown.session.live.finish_edit(doc, false);
    }

    /// 重排之前光标所在的那一行的高度（相对内容顶部，不含留白），重排后据此保持它在屏幕上不动。
    pub(crate) fn old_markdown_caret(
        &mut self,
        old: Option<&super::laid::Laid>,
        source: usize,
        live: Option<&super::laid::LayoutLiveKey>,
        caret: usize,
    ) -> Option<(usize, f32)> {
        let source_changed = old.is_some_and(|laid| laid.source != source);
        let doc = self.editor.active().map(|d| (d.id, d.revision));
        let allow = self.preview.markdown.session.live.allow_caret_anchor(
            caret,
            self.scroll.keyed,
            source_changed,
            doc,
        );
        let old = old?;
        // 未核对原文的帧可能省略整批空行。用它的高度做锚会把省略的
        // 高度全部补到滚动位置上，即便光标本来就在屏幕内。
        // 收起选区可能显露另一片原文，即使活动端的字节位置没变。
        // 这次高度变化来自用户操作，不能当作前文重排来补偿。
        if !allow || !old.has_source_rows() || (!source_changed && !old.matches_live(live)) {
            return None;
        }
        // 折行处一个字节位置对应上下两行。总是比较同一侧，避免依赖
        // 上一次按键之后是否已经把新归属画到了屏幕上。
        let (_, y, h) =
            old.caret_point_with_affinity(caret, self.live_upstream() == Some(caret))?;
        // 只保持原先可见的光标。主动滚离后，同一版的布局变化也不能追回旧段落。
        let scroll = self.preview.markdown.scroll();
        if y + h <= scroll || y >= scroll + self.preview.markdown.area.h {
            return None;
        }
        Some((caret, old.content_y(y)))
    }

    /// 光标未移动，前文重排时，按同一落点的新旧高度之差补偿滚动。
    pub(crate) fn keep_markdown_caret_still(
        &mut self,
        still: Option<(usize, f32)>,
        laid: &super::laid::Laid,
    ) {
        if !laid.has_source_rows() || self.is_pane_gliding(ScrollTarget::Markdown) {
            return;
        }
        let Some((source, before)) = still else {
            return;
        };
        let Some((_, y, _)) = laid.caret_point(source) else {
            return;
        };
        let dy = laid.content_y(y) - before;
        if dy.abs() >= 0.5 {
            let scroll = self.preview.markdown.scroll();
            self.preview.markdown.scroll_to(scroll + dy);
        }
    }

    /// 当前是否处于文末虚拟新增空行态（尚未写入原文与撤销栈）。
    pub(crate) fn virtual_tail_active(&self) -> bool {
        self.editor.active().is_some_and(|doc| {
            self.preview
                .markdown
                .session
                .live
                .is_virtual_tail(doc.id, doc.revision)
        })
    }

    /// 退出文末虚拟新增空行态（不修改原文，不影响脏标记）。
    pub(in crate::app) fn clear_virtual_tail(&mut self) {
        if self.virtual_tail_active() {
            self.preview.markdown.session.live.clear_virtual_tail();
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 返回可编辑预览光标当前是否停留在空行上（含段间空行与显式空行），用于专注模式弱化正文。
    pub(crate) fn live_caret_on_blank_line(&self) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        plinth_richtext::caret_on_blank_line(rope, doc.selection)
    }

    /// 计算文末虚拟空行的光标绘制与滚动位置 `(x, y, h)`（相对预览内容顶部，含上留白）。
    pub(crate) fn virtual_tail_caret_point(laid: &super::laid::Laid) -> (f32, f32, f32) {
        plinth_richtext::virtual_tail_caret_point(laid)
    }

    /// 单击正文下方时在文末进入虚拟空行态；未写入前不修改原文，也不污染脏状态。
    pub(super) fn open_paragraph_below_body(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        if !doc.edits_text() || doc.readonly_reason().is_some() {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        if plinth_richtext::commands::plan_open_paragraph_below_body(rope, doc.selection).is_some()
        {
            self.preview
                .markdown
                .session
                .live
                .enter_virtual_tail(doc.id, doc.revision);
            // 收起文档中唯一的块时，旧排版还包含整段源码，不能据此滚向虚拟空行。
            if !self.preview.markdown.suppress_caret_scroll_once {
                self.follow_live_caret(false);
            }
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 文档的最后一行属于代码块、表格、分隔线等不是正文的块时，在文末另起一段并把光标移到
    /// 该段，返回是否已处理。
    ///
    /// 文档以换行符结束时光标可以直接移到末尾的空行，不需要处理。
    pub(super) fn live_append_paragraph(&mut self) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let end_prose = self.live_prose_at(rope.len_bytes());
        let open_fence = self.live_fenced().is_some_and(|fence| !fence.closed);
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let Some(plan) =
            plinth_richtext::commands::plan_append_paragraph(rope, end_prose, open_fence, crlf)
        else {
            return false;
        };
        if !self.apply_enter_plan(plan) {
            return false;
        }
        let doc = self.editor.active().map(|d| d.id);
        self.preview.markdown.session.live.finish_edit(doc, true);
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// ←→ 略过不显示的块标记和块间分隔行。普通文字和可编辑的空行交给编辑区处理。
    pub(super) fn live_horizontal(&mut self, right: bool) -> bool {
        self.preview.markdown.session.live.set_line_end(false, 0, 0);
        self.prepare_navigation_layout();
        if self.in_visible_prefix(right) {
            return false;
        }
        if self.seamless_horizontal(right) {
            return true;
        }
        let extend = self.pointer.modifiers.shift_key();
        let body_start = self.property_body_start().unwrap_or(0);
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(bridge) = self.live_source() else {
            return false;
        };
        let Some(target) = horizontal_move_target(
            &bridge,
            self.preview.markdown.session.layout.as_ref(),
            doc.selection,
            right,
            extend,
            body_start,
        ) else {
            return false;
        };
        if let Some(doc) = self.editor.active_mut() {
            doc.goal_cell = None;
            doc.collapse_selections();
            doc.selection = doc.selection.moved_to(target, extend);
        }
        self.finish_live_edit();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 编辑区的命令移动光标之后调用：光标落在不显示的块标记中时移到可见位置。
    pub(in crate::app) fn live_settle_caret(&mut self, before: usize) {
        if !self.markdown_live() {
            return;
        }
        if self.in_visible_prefix(true) || self.in_visible_prefix(false) {
            return;
        }
        if self.seamless_settle_caret(before) {
            return;
        }
        self.parse_markdown_inline();
        let body_start = self.property_body_start().unwrap_or(0);
        let Some(doc) = self.editor.active() else {
            return;
        };
        if !doc.extra_selections().is_empty() {
            return;
        }
        let Some(bridge) = self.live_source() else {
            return;
        };
        let Some(settled) = settle_caret_target(
            &bridge,
            self.preview.markdown.session.layout.as_ref(),
            before,
            doc.selection,
            body_start,
        ) else {
            return;
        };
        if let Some(doc) = self.editor.active_mut() {
            doc.selection = settled;
        }
        self.request_redraw();
    }

    /// 输入后还没画下一帧时，行首尾和上下移动需要新几何。借用窗口的字体缓存
    /// 量字，不提交画面，也不等待后台线程。
    fn prepare_navigation_layout(&mut self) {
        let md = &self.preview.markdown;
        let (Some(doc), Some(laid), Some(renderer)) = (
            self.editor.active(),
            md.session.layout.as_ref(),
            self.frame.renderer.as_ref(),
        ) else {
            return;
        };
        if md.session.doc_id != Some(doc.id) {
            return;
        }
        let fonts = renderer.font_system();
        if laid.source == md.session.parse_serial
            && laid.has_source_rows() == md.is_checked(doc)
            && (md.is_checked(doc) || laid.live_revision() == Some(doc.revision))
        {
            // 即使原文没变，上一键也可能跨到另一个叶子，改变语法显露和行高。
            let leaf = self.live_layout_leaf();
            let key = leaf
                .as_ref()
                .map(|l| l.key(self.preedit_at(crate::app::Focus::Editor)));
            if laid.matches_live(key.as_ref()) {
                self.follow_navigation_origin();
                return;
            }
        }
        self.layout_markdown_for_navigation(&fonts);
        self.follow_navigation_origin();
    }

    /// 撤销或退回前只补上尚未显示的那一笔跟随。普通连续输入不在这里排版。
    pub(super) fn prepare_return_origin(&mut self) {
        let md = &self.preview.markdown;
        let Some(pending) = &md.preview_follow else {
            return;
        };
        if !self.markdown_live()
            || self.focus != crate::app::Focus::Editor
            || self.markdown_typewriter()
            || self.caret_in_source_drawer()
            || !self.editor.active().is_some_and(|d| pending.matches(d))
        {
            return;
        }
        if self.editor.active().is_some_and(|doc| md.is_checked(doc)) {
            self.prepare_navigation_layout();
        }
    }

    /// 菜单、输入法与连续编辑也可能覆盖上一笔落点。只核对能在命令预算
    /// 内取得的结构，不等待后台任务，不将未核对的估高写入滚动位置。
    pub(in crate::app) fn prepare_previous_follow(&mut self) {
        let md = &self.preview.markdown;
        let Some(pending) = &md.preview_follow else {
            return;
        };
        let Some(doc) = self.editor.active().filter(|d| pending.matches(d)) else {
            return;
        };
        if !md.is_checked(doc) {
            self.prepare_markdown_command();
        }
        self.prepare_return_origin();
    }

    /// 上一笔输入可能刚越过屏幕下沿，下一键已要求从那里往回走。先用经核对的
    /// 导航排版完成上次跟随，随后只需判断新落点是否可见。不要把估高写进阅读进度。
    fn follow_navigation_origin(&mut self) {
        let md = &self.preview.markdown;
        if md.suppress_caret_scroll_once
            || self.markdown_typewriter()
            || self.is_pane_gliding(ScrollTarget::Markdown)
            || !self.editor.active().is_some_and(|doc| md.is_checked(doc))
            || !md.session.layout.as_ref().is_some_and(|laid| {
                laid.source == md.session.parse_serial && laid.has_source_rows() && !laid.pending()
            })
        {
            return;
        }
        self.follow_live_caret(false);
    }

    /// 将光标移到所在显示行的开头或末尾（`end`），按住 ⇧ 时扩展选区。
    pub(super) fn live_line_edge(&mut self, edge: plinth_richtext::LineEdge) -> bool {
        self.prepare_navigation_layout();
        let extend = self.pointer.modifiers.shift_key();
        let Some(source) = self.live_caret_source() else {
            return false;
        };
        let upstream = self.live_upstream() == Some(source);
        let Some(bridge) = self.live_source() else {
            return false;
        };
        let md = &self.preview.markdown;
        let Some(laid) = md.session.layout.as_ref() else {
            return false;
        };
        let Some((pos, wrapped)) = bridge.line_edge_target(laid, md.area.w, source, upstream, edge)
        else {
            return false;
        };
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let revision = doc.revision;
        doc.goal_cell = None;
        doc.collapse_selections();
        let doc_id = doc.id;
        doc.selection = doc.selection.moved_to(pos, extend);
        self.preview.markdown.session.live.finish_line_end_move(
            Some(doc_id),
            wrapped,
            pos,
            revision,
        );
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 原文位置 `source` 位于折行处时，判断窗口纵坐标 `y` 是否更接近上一显示行。
    pub(super) fn live_row_affinity(&self, source: usize, y: f32) -> bool {
        let Some(laid) = self.preview.markdown.session.layout.as_ref() else {
            return false;
        };
        let content_y = self.preview.markdown.drawn.content_y(y);
        row_affinity(laid, source, content_y)
    }

    /// 可编辑的预览中光标应画在上一显示行末尾时，返回光标的原文位置（字节偏移）。
    pub(crate) fn live_upstream(&self) -> Option<usize> {
        let doc = self.editor.active()?;
        self.preview
            .markdown
            .session
            .live
            .is_upstream(doc.selection.head, doc.revision)
            .then(|| self.live_caret_source())
            .flatten()
    }

    /// 将光标向下（`down`）或向上移动一个显示行，或 `by` 逻辑像素；移出第一行、最后一行时
    /// 移到文档的开头、末尾。
    pub(super) fn live_vertical(&mut self, down: bool, by: Option<f32>) {
        if by.is_none() && self.pointer.modifiers.is_empty() {
            self.prepare_rule_navigation();
        }
        self.prepare_navigation_layout();
        let extend = self.pointer.modifiers.shift_key();
        let Some(source) = self.live_caret_source() else {
            return;
        };
        let Some(laid) = self.preview.markdown.session.layout.as_ref() else {
            return;
        };
        let Some((x, y, h)) =
            laid.caret_point_with_affinity(source, self.live_upstream() == Some(source))
        else {
            return;
        };
        let (head, doc_rev) = self
            .editor
            .active()
            .map_or((0, 0), |d| (d.selection.head, d.revision));
        let goal = self
            .preview
            .markdown
            .session
            .live
            .goal_x_for(head, doc_rev, x);
        let moved = vertical_move_target(
            laid,
            self.preview.markdown.area.y,
            self.preview.markdown.scroll(),
            y,
            h,
            goal,
            down,
            by,
        );
        // 文档以代码块、表格、分隔线等结束：再向下时在其后另起一段，光标有处可去。
        if moved.is_none() && down && !extend && self.live_append_paragraph() {
            return;
        }
        // 仍在原来的行上（已是第一行或最后一行）时，移到可编辑正文的开头、末尾。
        let body_start = self.property_body_start().unwrap_or(0);
        let parsed = self.preview.markdown.session.parsed.clone();
        let fresh = self
            .editor
            .active()
            .is_some_and(|doc| self.preview.markdown.is_checked(doc));
        let (pos, upstream) = {
            let Some(doc) = self.editor.active() else {
                return;
            };
            let Some(rope) = doc.text().rope() else {
                return;
            };
            let laid = self.preview.markdown.session.layout.as_ref();
            let moved = match (moved, laid) {
                (Some((target_source, false)), Some(laid)) => Some((
                    self.live_source().map_or(target_source, |bridge| {
                        bridge.snap_folded_trailing_syntax(laid, target_source)
                    }),
                    false,
                )),
                (other, _) => other,
            };
            resolve_vertical_position(
                rope,
                parsed.as_deref(),
                laid,
                fresh,
                moved,
                down,
                body_start,
            )
        };
        let rule = if by.is_none() && self.pointer.modifiers.is_empty() {
            self.rule_move(pos, down)
        } else {
            None
        };
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        doc.goal_cell = None;
        doc.collapse_selections();
        doc.selection = doc.selection.moved_to(pos, extend);
        let (pos, upstream) = if let Some(selection) = rule {
            doc.selection = selection;
            (selection.head, false)
        } else {
            (pos, upstream)
        };
        let (doc_id, revision) = (doc.id, doc.revision);
        self.preview.markdown.session.live.finish_vertical_move(
            Some(doc_id),
            upstream,
            pos,
            revision,
            goal,
        );
        self.preview.markdown.selection = None;
        self.reset_blink();
        self.request_redraw();
    }

    /// 根据已完成的操作决定标记显隐。读取或测量布局不能进入编辑态。
    pub(crate) fn live_editing(&self) -> bool {
        self.markdown_live() && self.live_caret_shown()
    }

    /// 可编辑的预览中是否显示文字光标。
    pub(crate) fn live_caret_shown(&self) -> bool {
        let doc = self.editor.active().map(|d| d.id);
        self.preview.markdown.session.live.caret_shown_for(doc)
    }

    /// 在可编辑的预览中开始编辑（点击、移动光标、组字）：光标所在的块显示原文。
    pub(in crate::app) fn start_live_editing(&mut self) {
        let doc = self.editor.active().map(|d| d.id);
        self.preview.markdown.session.live.begin_editing(doc);
    }

    /// 结束一次会重置折行归属的编辑操作：清除导航记忆并保持实时编辑态。
    pub(super) fn finish_live_edit_reset_line(&mut self) {
        let doc = self.editor.active().map(|d| d.id);
        self.preview.markdown.session.live.finish_edit(doc, true);
    }

    /// 光标未动的事务只更新跟随记录，避免新版本触发滚动或唤醒阅读中的光标。
    pub(super) fn sync_unchanged_markdown_caret(&mut self, previous: u64) {
        let (Some(doc), Some(source)) = (self.editor.active(), self.live_caret_source()) else {
            return;
        };
        let md = &mut self.preview.markdown;
        md.editing.revisit.keep_selection(doc, previous);
        if let Some((id, rev, _)) = &mut md.editing.typed_rule
            && (*id, *rev) == (doc.id, previous)
        {
            *rev = doc.revision;
        }
        let live = &mut md.session.live;
        if live.is_virtual_tail(doc.id, previous) {
            live.enter_virtual_tail(doc.id, doc.revision);
        }
        if let Some(sel) = &mut md.table_selection
            && sel.matches(doc.id, previous)
        {
            sel.revision = doc.revision;
        }
        live.advance_followed(Some((doc.id, source, doc.revision)));
    }

    /// 跟随正在编辑的对象。返回相对预览顶部（含上留白）的纵坐标和高度。
    fn follow_bounds(&self, laid: &super::laid::Laid, source: usize) -> Option<(f32, f32)> {
        if self.virtual_tail_active() {
            let (_, y, h) = Self::virtual_tail_caret_point(laid);
            return Some((y, h));
        }
        if self.preedit_at(crate::app::Focus::Editor).is_empty()
            && let Some(center) = self.selected_rule_y(laid)
        {
            // 导航可能为找邻行临时量出原文。仍跟随高亮，与可见帧一致。
            let h = laid.body_line_height();
            return Some((center - h * 0.5, h));
        }
        let (_, y, h) =
            laid.caret_point_with_affinity(source, self.live_upstream() == Some(source))?;
        Some((y, h))
    }

    /// 可编辑的预览中光标位置改变（输入、点击、移动、查找）后，滚动使光标可见并与边缘保留
    /// 一行的距离；光标未移动、仅滚动时不处理。
    pub(crate) fn follow_live_caret(&mut self, drawer_changed: bool) {
        let source = self
            .markdown_live()
            .then(|| self.live_caret_source())
            .flatten();
        let current = source
            .zip(self.editor.active())
            .map(|(source, doc)| (doc.id, source, doc.revision));
        let md = &mut self.preview.markdown;
        let pending = md
            .preview_follow
            .take()
            .filter(|p| source.is_some() && self.editor.active().is_some_and(|doc| p.matches(doc)));
        let moved = md.session.live.advance_followed(current)
            || pending.as_ref().is_some_and(|p| p.provisional.is_some());
        let below = self.editing_below_preview();
        // 开关时也记住新的光标，下一帧不再追赶关闭后移到相邻段落的光标。
        let reposition = std::mem::take(&mut self.scroll.reposition_live_caret);
        if !reposition && ((drawer_changed && !below) || (!drawer_changed && !moved)) {
            return;
        }
        let (Some(source), Some(doc)) = (source, self.editor.active()) else {
            return;
        };
        // 全选不滚动：选区的终点在文末，滚动过去会离开正在阅读的位置。
        let chars = doc.text().rope().map_or(0, ropey::Rope::len_chars);
        if !reposition && doc.selection.from() == 0 && doc.selection.to() >= chars && chars > 0 {
            return;
        }
        let Some(laid) = self.preview.markdown.session.layout.as_ref() else {
            return;
        };
        let from = pending.map_or_else(|| super::FollowFrom::input(self.scroll.keyed), |p| p.from);
        let keyed = reposition || (from != super::FollowFrom::Other && !below);
        let action = self.follow_bounds(laid, source).and_then(|(y, h)| {
            plinth_richtext::follow_caret_scroll(
                y,
                h,
                self.preview.markdown.scroll(),
                self.preview.markdown.area.h,
                self.markdown_typewriter(),
                keyed,
            )
        });
        if !laid.has_source_rows() || laid.pending() {
            // 估高时可能找不到刚刚出现的选区末端。即使暂时没有文字光标或
            // 无需滚动，也要等本次排版完成后再跟随一次，不写入阅读进度。
            let md = &mut self.preview.markdown;
            let offset = match action {
                Some(
                    plinth_richtext::ScrollFollow::Glide(to)
                    | plinth_richtext::ScrollFollow::Jump(to),
                ) => to,
                None => md.scroll(),
            };
            md.preview_follow = Some(super::PreviewFollow {
                document: doc.id,
                revision: doc.revision,
                head: plinth_richtext::CharOffset(doc.selection.head),
                from: if reposition {
                    super::FollowFrom::input(true)
                } else {
                    from
                },
                provisional: Some(offset.clamp(0.0, md.max_scroll())),
            });
            return;
        }
        let Some(action) = action else {
            return;
        };
        match action {
            plinth_richtext::ScrollFollow::Glide(to) if reposition => {
                self.preview.markdown.scroll_to(to);
            }
            plinth_richtext::ScrollFollow::Glide(to) => {
                self.glide_pane_to(ScrollTarget::Markdown, to);
            }
            plinth_richtext::ScrollFollow::Jump(to) => {
                self.preview.markdown.scroll_to(to);
            }
        }
    }

    /// 打开或切入空白 Markdown 文档时默认聚焦到可编辑预览并点亮光标。
    ///
    /// 每次绘制前都会调用；同一篇文档（且可编辑状态不变）只在切入时判断一次，否则空白笔记会
    /// 在每一帧把焦点从文件树的命名输入框、搜索框等处抢回编辑区。
    pub(in crate::app) fn auto_focus_empty_markdown(&mut self) {
        let live = self.markdown_live();
        let seen = self.editor.active().map(|doc| (doc.id, live));
        if self.preview.markdown.auto_focus_seen == seen {
            return;
        }
        self.preview.markdown.auto_focus_seen = seen;
        if !live || self.focus != crate::app::Focus::Editor {
            return;
        }
        let body_start = self.property_body_start().unwrap_or(0);
        let Some(doc) = self.editor.active() else {
            return;
        };
        if doc.reading.is_some() {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let start = body_start.min(rope.len_chars());
        if !rope.slice(start..).chars().all(char::is_whitespace) {
            return;
        }
        let caret = rope.len_chars().max(start);
        if let Some(doc) = self.editor.active_mut() {
            doc.goal_cell = None;
            doc.collapse_selections();
            doc.selection = plinth_core::Selection::point(caret);
        }
        self.focus = crate::app::Focus::Editor;
        self.start_live_editing();
        self.reset_blink();
    }
}

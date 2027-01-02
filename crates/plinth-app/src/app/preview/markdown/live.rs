//! Markdown 预览中的实时编辑适配器：将窗口按键与菜单操作转发至 `plinth_richtext`。

use plinth_richtext::{
    BlockSelectionKeyAction, LiveKey, LiveKeyAction, LiveKeyModifiers, TableSelectionKeyAction,
    TableStep,
    commands::{DeleteOptions, KeyContext, KeyPlan, ParagraphRetraction},
    route_block_selection_key, route_table_selection_key, table_cell_caret_byte,
};

use super::*;

use super::source_drawer::ImageSourceDelete;

/// 将 `winit` 按键转换为内核平台无关按键表示。
pub(super) fn to_live_key(key: &Key) -> Option<LiveKey> {
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(LiveKey::ArrowLeft),
        Key::Named(NamedKey::ArrowRight) => Some(LiveKey::ArrowRight),
        Key::Named(NamedKey::ArrowUp) => Some(LiveKey::ArrowUp),
        Key::Named(NamedKey::ArrowDown) => Some(LiveKey::ArrowDown),
        Key::Named(NamedKey::PageUp) => Some(LiveKey::PageUp),
        Key::Named(NamedKey::PageDown) => Some(LiveKey::PageDown),
        Key::Named(NamedKey::Home) => Some(LiveKey::Home),
        Key::Named(NamedKey::End) => Some(LiveKey::End),
        Key::Named(NamedKey::Enter) => Some(LiveKey::Enter),
        Key::Named(NamedKey::Backspace) => Some(LiveKey::Backspace),
        Key::Named(NamedKey::Delete) => Some(LiveKey::Delete),
        Key::Named(NamedKey::Tab) => Some(LiveKey::Tab),
        Key::Named(NamedKey::Escape) => Some(LiveKey::Escape),
        Key::Named(NamedKey::Space) => Some(LiveKey::Space),
        Key::Character(s) => {
            let mut chars = s.chars();
            let ch = chars.next()?;
            chars.next().is_none().then_some(LiveKey::Char(ch))
        }
        _ => None,
    }
}

impl App {
    /// 候选仍可见时，文字、导航和编辑键都属于输入法。清空后下一次
    /// 真正的按键立刻恢复正常，迟到的提交另按原输入位置校验。
    pub(in crate::app) fn markdown_candidate_key(&self, key: &Key) -> bool {
        self.focus == Focus::Editor
            && (!self.ime.preedit.is_empty()
                || (!self.ime.field_preedit.is_empty() && self.has_seamless_popover()))
            && self.active_is_markdown()
            && (matches!(key, Key::Character(_)) || to_live_key(key).is_some())
    }

    pub(in crate::app) fn set_table_selection_overlay(&mut self, sel: super::TableSelection) {
        let doc_id = sel.doc;
        self.preview.markdown.table_selection = Some(sel);
        self.preview.markdown.session.overlays.activate(
            plinth_richtext::overlay::ActiveOverlay::TableSelection(doc_id),
        );
    }

    pub(in crate::app) fn clear_table_selection_overlay(&mut self) {
        let md = &mut self.preview.markdown;
        md.table_selection = None;
        if matches!(
            md.session.overlays.active,
            plinth_richtext::overlay::ActiveOverlay::TableSelection(_)
        ) {
            md.session
                .dispatch(plinth_richtext::SessionInput::DismissOverlay);
        }
    }

    pub(in crate::app) fn clear_block_selection_overlay(&mut self) {
        let md = &mut self.preview.markdown;
        md.blocks.clear_selection();
        if matches!(
            md.session.overlays.active,
            plinth_richtext::overlay::ActiveOverlay::BlockSelection(_)
        ) {
            md.session
                .dispatch(plinth_richtext::SessionInput::DismissOverlay);
        }
    }

    /// 光标在图片源码框中时，局部编辑范围只包含这张图的标记。
    fn focused_image_source(&self) -> Option<plinth_core::Selection> {
        let drawer = self.preview.markdown.session.drawer.as_ref()?;
        if drawer.kind != plinth_typeset::SourceBlockKind::Image || !self.caret_in_source_drawer() {
            return None;
        }
        let rope = self.editor.active()?.text().rope()?;
        Some(plinth_core::Selection::new(
            rope.try_byte_to_char(drawer.range.start.0).ok()?,
            rope.try_byte_to_char(drawer.range.end.0).ok()?,
        ))
    }

    /// 光标在图片源码框中时，将单字符、按词和删至行首等删除命令限制在当前图片标记内，
    /// 避免越界删掉列表前缀或紧邻正文。
    pub(in crate::app) fn image_source_delete(
        &self,
        command: &plinth_editor::Command,
        tab_width: usize,
    ) -> ImageSourceDelete {
        use plinth_core::Lines as _;
        use plinth_editor::Command;
        if !matches!(
            command,
            Command::Backspace { .. } | Command::Delete { .. } | Command::DeleteToLineStart
        ) {
            return ImageSourceDelete::PassThrough;
        }
        let Some(image) = self.focused_image_source() else {
            return ImageSourceDelete::PassThrough;
        };
        let Some(doc) = self.editor.active() else {
            return ImageSourceDelete::PassThrough;
        };
        if doc.has_cursors() || !doc.selection.is_empty() {
            return ImageSourceDelete::PassThrough;
        }
        let head = doc.selection.head;
        let text = doc.text();
        let clamped_range = match *command {
            Command::Backspace { word: false } => {
                if head <= image.from() {
                    return ImageSourceDelete::Consume;
                }
                if head == image.to() {
                    // 避免 `delete_pair` 在右边界越过图片源码删到后续正文。
                    let from = plinth_core::movement::prev_grapheme(text, head).max(image.from());
                    if from >= head {
                        return ImageSourceDelete::Consume;
                    }
                    from..head
                } else {
                    return ImageSourceDelete::PassThrough;
                }
            }
            Command::Backspace { word: true } => {
                if head <= image.from() {
                    return ImageSourceDelete::Consume;
                }
                let from = plinth_core::movement::prev_word(text, head).max(image.from());
                if from >= head {
                    return ImageSourceDelete::Consume;
                }
                from..head
            }
            Command::Delete { word: false } => {
                if head >= image.to() {
                    return ImageSourceDelete::Consume;
                }
                return ImageSourceDelete::PassThrough;
            }
            Command::Delete { word: true } => {
                if head >= image.to() {
                    return ImageSourceDelete::Consume;
                }
                let to = plinth_core::movement::next_word(text, head).min(image.to());
                if to <= head {
                    return ImageSourceDelete::Consume;
                }
                head..to
            }
            Command::DeleteToLineStart => {
                if head <= image.from() {
                    return ImageSourceDelete::Consume;
                }
                let line_start = text.line_start(text.line_of(head));
                let from = if head == line_start {
                    plinth_core::movement::prev_grapheme(text, head)
                } else {
                    line_start
                }
                .max(image.from());
                if from >= head {
                    return ImageSourceDelete::Consume;
                }
                from..head
            }
            _ => return ImageSourceDelete::PassThrough,
        };
        match doc.transaction_with_range(command, tab_width, clamped_range) {
            Some(tx) => ImageSourceDelete::Apply(tx),
            None => ImageSourceDelete::Consume,
        }
    }

    /// 实时 Markdown 模式下的两段式全选：首次选中当前块（图片源码、段落、单元格或代码块正文），
    /// 再次触发或无局部选区时选中整篇正文（跳过隐藏的属性头）。
    pub(crate) fn live_select_all(&mut self) -> bool {
        if !self.markdown_live() {
            return false;
        }
        self.prepare_markdown_command();
        let body_start_char = self.property_body_start().unwrap_or(0);
        let image = self.focused_image_source();
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let next = match image {
            Some(range) if doc.selection.range() != range.range() => range,
            Some(_) => plinth_richtext::plan_select_all(rope, None, doc.selection, body_start_char),
            None => plinth_richtext::plan_select_all(
                rope,
                leaf.as_ref(),
                doc.selection,
                body_start_char,
            ),
        };
        doc.goal_cell = None;
        doc.collapse_selections();
        doc.selection = next;
        self.clear_rule_target();
        self.clear_table_selection_overlay();
        self.preview.markdown.selection = None;
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 可编辑的预览中 ↑↓ 按显示行移动光标（加 ⇧ 扩展选区），`PageUp` / `PageDown` 移动一屏；
    /// 正文里的结构编辑见 [`KeyContext`]。
    pub(super) fn live_key(&mut self, key: &Key, cmd: bool, area: plinth_render::Rect) -> bool {
        let live_key = to_live_key(key);
        let is_character = matches!(key, Key::Character(_));
        // 单独调用 Markdown 规则时，候选文字仍按原约定返回“没有触发规则”。
        // 桌面按键入口会在补全、浮层和通用编辑器之前把这一键交回输入法。
        if !cmd && self.markdown_candidate_key(key) {
            return !is_character && live_key != Some(LiveKey::Space);
        }
        if self.selected_rule().is_some()
            && let Some(handled) = self.selected_rule_key(live_key, cmd)
        {
            return handled;
        }
        let alt = self.pointer.modifiers.alt_key();
        let ctrl = self.pointer.modifiers.control_key();
        // 表格没有绑定 Alt+Enter。交还普通编辑器会在单元格中插入源码换行。
        if !cmd && alt && live_key == Some(LiveKey::Enter) && !self.caret_in_source_drawer() {
            self.prepare_markdown_command();
            if self.editable_table_leaf().is_some() {
                return true;
            }
        }
        if let Some(sel) = self.active_table_selection() {
            if !cmd && let Some(cell) = self.selected_missing_cell() {
                let shift = self.pointer.modifiers.shift_key();
                let step = match live_key {
                    Some(LiveKey::Tab) => Some(if shift {
                        TableStep::Previous
                    } else {
                        TableStep::Next
                    }),
                    Some(LiveKey::Enter) if shift => return self.fill_missing_cell("\n"),
                    Some(LiveKey::Enter) => Some(TableStep::Down),
                    Some(LiveKey::Backspace | LiveKey::Delete) => return true,
                    _ if is_character || live_key == Some(LiveKey::Space) => return false,
                    _ => None,
                };
                if let Some(step) = step {
                    let plan = self
                        .live_key_context()
                        .and_then(|ctx| ctx.table_step(step, Some(cell.position.1)));
                    return self.apply_key_plan(plan);
                }
            }
            match route_table_selection_key(live_key, is_character, cmd, alt, ctrl) {
                Some(TableSelectionKeyAction::Dismiss) => {
                    self.clear_table_selection_overlay();
                    self.request_redraw();
                    return true;
                }
                Some(TableSelectionKeyAction::ClearCells) => {
                    return self.clear_table_selection(sel);
                }
                Some(TableSelectionKeyAction::MoveToCell { start }) => {
                    let (r, c) = if start {
                        (*sel.rows().start(), *sel.cols().start())
                    } else {
                        sel.focus
                    };
                    self.clear_table_selection_overlay();
                    if let Some(doc) = self.editor.active()
                        && let Some(rope) = doc.text().rope()
                    {
                        let end = sel.range.end.min(rope.len_bytes());
                        let text = rope.byte_slice(sel.range.start..end).to_string();
                        if let Some(rel) =
                            table_cell_caret_byte(self.markdown_parse_options(), &text, r, c)
                        {
                            let pos = rope.byte_to_char((sel.range.start + rel).min(end));
                            if let Some(doc) = self.editor.active_mut() {
                                doc.goal_cell = None;
                                doc.collapse_selections();
                                doc.selection = plinth_core::Selection::point(pos);
                            }
                        }
                    }
                    self.focus = Focus::Editor;
                    self.start_live_editing();
                    self.reset_blink();
                    self.request_redraw();
                    return true;
                }
                Some(TableSelectionKeyAction::ClearAndPassThrough) => {
                    let _ = self.clear_table_selection(sel);
                    return false;
                }
                None => {}
            }
        }
        if let Some(sel) = self.active_block_selection() {
            match route_block_selection_key(live_key, is_character, cmd, alt, ctrl) {
                Some(BlockSelectionKeyAction::Dismiss) => {
                    self.clear_block_selection_overlay();
                    self.request_redraw();
                    return true;
                }
                Some(BlockSelectionKeyAction::DeleteBlocks) => {
                    return self.delete_block_selection();
                }
                Some(BlockSelectionKeyAction::MoveToEdge { end }) => {
                    let target_byte = if end {
                        sel.ranges.last().map_or(0, |r| r.end.0)
                    } else {
                        sel.ranges.first().map_or(0, |r| r.start.0)
                    };
                    self.clear_block_selection_overlay();
                    if let Some(doc) = self.editor.active_mut()
                        && let Some(rope) = doc.text().rope()
                    {
                        let pos = rope.byte_to_char(target_byte.min(rope.len_bytes()));
                        doc.goal_cell = None;
                        doc.collapse_selections();
                        doc.selection = plinth_core::Selection::point(pos);
                    }
                    self.focus = Focus::Editor;
                    self.reset_blink();
                    self.request_redraw();
                    return true;
                }
                Some(BlockSelectionKeyAction::ShiftBlocks) => {
                    return self.shift_block_selection(self.pointer.modifiers.shift_key());
                }
                Some(BlockSelectionKeyAction::ClearAndPassThrough) => {
                    self.clear_block_selection_overlay();
                    return false;
                }
                None => {}
            }
        }
        let Some(live_key) = live_key else {
            self.parse_markdown_inline();
            return false;
        };
        // 命令键需要先定位表格。其他按键先路由，确定会使用结构时才准备窗口。
        if cmd {
            self.prepare_markdown_command();
        }
        if live_key == LiveKey::Escape && self.escape_source_drawer() {
            return true;
        }
        if live_key == LiveKey::Escape && self.escape_fenced_code_block() {
            return true;
        }
        let in_drawer = self.caret_in_source_drawer();
        let mods = LiveKeyModifiers {
            cmd,
            shift: self.pointer.modifiers.shift_key(),
            alt: self.pointer.modifiers.alt_key(),
            macos: cfg!(target_os = "macos"),
        };
        // 只有命令修饰键需要提前区分表格，其余编辑在规划时定位一次。
        let in_table = mods.cmd && !in_drawer && self.editable_table_leaf().is_some();
        let Some(plinth_richtext::SessionEffect::LiveKey(action)) = self
            .preview
            .markdown
            .session
            .dispatch(plinth_richtext::SessionInput::Key {
                key: live_key,
                modifiers: mods,
                in_table,
            })
        else {
            if !cmd {
                self.parse_markdown_inline();
            }
            return false;
        };
        if !cmd {
            self.prepare_markdown_command();
        }
        // 抽屉内只保留显示行导航，编辑交给普通文本路径。
        if !matches!(
            action,
            LiveKeyAction::LineEdge(_)
                | LiveKeyAction::Horizontal { .. }
                | LiveKeyAction::Vertical { .. }
        ) {
            if in_drawer {
                return false;
            }
            self.prepare_body_input();
        }
        if matches!(
            action,
            LiveKeyAction::Backspace
                | LiveKeyAction::Delete
                | LiveKeyAction::TabOrListShift { reverse: true }
                | LiveKeyAction::Horizontal { .. }
        ) {
            self.prepare_return_origin();
        }
        if self.virtual_tail_active() {
            use plinth_richtext::VirtualTailKeyAction;
            match plinth_richtext::route_virtual_tail_key(action) {
                VirtualTailKeyAction::ClearAndConsume => {
                    self.clear_virtual_tail();
                    return true;
                }
                VirtualTailKeyAction::ClearAndPageUp => {
                    self.clear_virtual_tail();
                    self.live_vertical(false, Some((area.h * 0.9).max(self.fonts.line_height)));
                    return true;
                }
                VirtualTailKeyAction::Consume => return true,
                VirtualTailKeyAction::PassThrough => return false,
                VirtualTailKeyAction::InsertNewline => {
                    let plan = self.editor.active().and_then(|doc| {
                        plinth_richtext::commands::plan_virtual_tail_enter(
                            doc.text().rope()?,
                            doc.selection,
                            doc.line_ending == plinth_core::LineEnding::CrLf,
                        )
                    });
                    self.clear_virtual_tail();
                    return plan.is_some_and(|plan| self.apply_enter_plan(plan));
                }
                VirtualTailKeyAction::ClearAndFallback => self.clear_virtual_tail(),
            }
        }
        let plan = match action {
            LiveKeyAction::LineEdge(edge) => return self.live_line_edge(edge),
            LiveKeyAction::TableTool(op) => return self.live_table_tool(op),
            LiveKeyAction::Horizontal { right } => return self.live_horizontal(right),
            LiveKeyAction::Vertical { down, page } => {
                let step = page.then(|| (area.h * 0.9).max(self.fonts.line_height));
                self.live_vertical(down, step);
                return true;
            }
            LiveKeyAction::Backspace | LiveKeyAction::Delete => {
                self.plan_live_delete(matches!(action, LiveKeyAction::Delete))
            }
            LiveKeyAction::LeaveFenced => {
                self.live_key_context().and_then(|ctx| ctx.leave_fenced())
            }
            LiveKeyAction::LeaveTable => self.live_key_context().and_then(|ctx| ctx.leave_table()),
            LiveKeyAction::TabOrListShift { reverse } => self.live_key_context().and_then(|ctx| {
                let doc = self.editor.active()?;
                if reverse
                    && !doc.has_cursors()
                    && let Some(plan) = self.preview.markdown.session.live.nested_empty_outdent(
                        doc.id,
                        doc.revision,
                        doc.selection,
                    )
                {
                    return Some(KeyPlan::Edit(plan));
                }
                ctx.with_ascii_prose_tab(self.config.markdown_prose_tab_ascii == Some(true))
                    .tab(
                        reverse,
                        doc.indent().unit(),
                        self.editor.active_tab_width(),
                        self.config.markdown_tab_escape != Some(false),
                    )
            }),
            LiveKeyAction::Enter { shift } => self.live_key_context().and_then(|ctx| {
                ctx.enter_after(
                    shift,
                    self.markdown_operation_range(),
                    self.live_empty_paragraph().as_ref(),
                )
            }),
            LiveKeyAction::SpaceRule if self.inside_list_brackets() => return false,
            LiveKeyAction::SpaceRule => self
                .live_key_context()
                .and_then(|ctx| ctx.space(self.config.markdown_cjk_shortcuts != Some(false))),
            LiveKeyAction::FenceChar(ch) | LiveKeyAction::InlinePair(ch) => {
                self.live_key_context().and_then(|ctx| {
                    ctx.delimiter(
                        ch,
                        !self.markdown_hide_syntax() && self.markdown_auto_pair(),
                    )
                })
            }
        };
        self.apply_key_plan(plan)
    }

    /// 单光标结构命令不能把多选区折叠到主光标。
    fn live_key_context(&self) -> Option<KeyContext<'_>> {
        let doc = self.editor.active()?;
        if doc.has_cursors() {
            return None;
        }
        Some(match self.live_source() {
            Some(source) => KeyContext::new(source, doc.selection, doc.line_ending),
            None => KeyContext::unparsed(doc.text().rope()?, doc.selection, doc.line_ending),
        })
    }

    fn live_empty_paragraph(&self) -> Option<ParagraphRetraction> {
        let doc = self.editor.active()?;
        self.preview.markdown.session.live.matching_empty_paragraph(
            doc.id,
            doc.revision,
            doc.selection,
            doc.has_cursors(),
        )
    }

    fn plan_live_delete(&mut self, forward: bool) -> Option<KeyPlan> {
        if !forward
            && let Some(doc) = self.editor.active().filter(|d| !d.has_cursors())
            && let Some(plan) = self
                .preview
                .markdown
                .session
                .live
                .prose_indent_backspace(crate::app::editor::edit_point(doc, false))
        {
            return Some(plan);
        }
        if !forward && let Some(edit) = self.retract_just_confirmed_task() {
            return Some(KeyPlan::Edit(edit));
        }
        if self.in_visible_prefix(forward)
            && self.editor.active().is_some_and(|d| d.selection.is_empty())
        {
            return None;
        }
        let ctx = self.live_key_context()?;
        let decision = ctx.delete(
            forward,
            DeleteOptions {
                body_start: self.property_body_start(),
                empty_paragraph: self.live_empty_paragraph(),
                seamless: self
                    .markdown_hide_syntax()
                    .then(|| self.markdown_parse_options()),
                markdown_pair: self.markdown_auto_pair(),
                cjk_pair: self.config.markdown_auto_pair_cjk != Some(false),
            },
        );
        if decision.clear_inline {
            self.close_seamless_popovers();
            self.preview.markdown.seamless.clear();
        }
        decision.plan
    }

    /// 在普通已闭合围栏代码块内按 `Esc` 时，先收起多光标或选区，再退出编辑态收起围栏。
    ///
    /// 若光标位于开/闭围栏行上，先落回代码正文首/末行（空块留在闭围栏前），避免下次键入误改围栏或邻段。
    fn escape_fenced_code_block(&mut self) -> bool {
        if self.bars.find.open
            || !self.markdown_live()
            || !self.live_editing()
            || self.caret_in_source_drawer()
            || !self.ime.preedit.is_empty()
        {
            return false;
        }
        let Some(fence) = self.live_fenced() else {
            return false;
        };
        if !fence.closed {
            return false;
        }
        let (doc_id, is_code_fence, has_selection_or_extra, target_char) = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            let open_line = rope.line(fence.first).to_string();
            let stripped = open_line
                .trim_start_matches([' ', '\t', '>'])
                .trim_start_matches([' ', '\t']);
            let is_code_fence = stripped.starts_with("```") || stripped.starts_with("~~~");
            if !is_code_fence {
                return false;
            }
            let has_selection_or_extra = doc.has_cursors() || !doc.selection.is_empty();
            let head = doc.selection.head.min(rope.len_chars());
            let head_line = rope.char_to_line(head);
            let target = if head_line == fence.first {
                if !fence.content.is_empty() {
                    rope.line_to_char(fence.content.start)
                } else {
                    rope.line_to_char(fence.last)
                }
            } else if head_line == fence.last {
                if !fence.content.is_empty() {
                    let last_body = fence.content.end - 1;
                    let start = rope.line_to_char(last_body);
                    let mut end = rope.line_to_char(last_body + 1);
                    while end > start && matches!(rope.get_char(end - 1), Some('\n' | '\r')) {
                        end -= 1;
                    }
                    end
                } else {
                    rope.line_to_char(fence.last)
                }
            } else {
                head
            };
            (doc.id, is_code_fence, has_selection_or_extra, target)
        };
        if !is_code_fence {
            return false;
        }
        if has_selection_or_extra {
            if let Some(doc) = self.editor.active_mut() {
                doc.goal_cell = None;
                doc.collapse_selections();
                doc.selection = plinth_core::Selection::point(doc.selection.head);
            }
            self.reset_blink();
            self.request_redraw();
            return true;
        }
        if let Some(doc) = self.editor.active_mut() {
            doc.goal_cell = None;
            doc.selection = plinth_core::Selection::point(target_char);
        }
        self.preview.markdown.session.live.leave_editing(doc_id);
        self.preview.markdown.editing.leave();
        self.preview.markdown.suppress_caret_scroll_once = true;
        self.request_redraw();
        true
    }
}

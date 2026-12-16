//! Markdown 预览中的实时编辑适配器：将窗口按键与菜单操作转发至 `plinth_richtext`。

use plinth_richtext::{
    BlockSelectionKeyAction, InputRulePlan, LiveKey, LiveKeyAction, LiveKeyModifiers,
    TableSelectionKeyAction, TableStep, route_block_selection_key, route_table_selection_key,
    table_cell_caret_byte,
};

use super::*;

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

    pub(super) fn apply_live_transactions(
        &mut self,
        txs: impl IntoIterator<Item = plinth_core::Transaction>,
        record_table: bool,
    ) {
        let previous = self.editor.active().map(|d| (d.id, d.revision));
        if let Some(doc) = self.editor.active_mut() {
            doc.collapse_selections();
            doc.goal_cell = None;
            for tx in txs {
                doc.apply(tx);
            }
            if record_table
                && let Some((id, prev_rev)) = previous
                && doc.id == id
                && doc.revision != prev_rev
            {
                self.preview
                    .markdown
                    .session
                    .live
                    .record_table_edit(id, doc.revision);
            }
        }
        self.relayout();
        self.ensure_caret_visible();
    }

    pub(super) fn commit_live_transaction(
        &mut self,
        tx: plinth_core::Transaction,
        record_table: bool,
    ) {
        self.apply_live_transactions([tx], record_table);
    }

    /// 实时 Markdown 模式下的两段式全选：首次选中当前块（段落、单元格或代码块正文），
    /// 再次触发或无局部选区时选中整篇正文（跳过隐藏的属性头）。
    pub(crate) fn live_select_all(&mut self) -> bool {
        if !self.markdown_live() {
            return false;
        }
        self.parse_markdown_inline();
        let body_start_char = self.property_body_start().unwrap_or(0);
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let next =
            plinth_richtext::plan_select_all(rope, leaf.as_ref(), doc.selection, body_start_char);
        doc.goal_cell = None;
        doc.collapse_selections();
        doc.selection = next;
        self.clear_table_selection_overlay();
        self.preview.markdown.selection = None;
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 可编辑的预览中 ↑↓ 按显示行移动光标（加 ⇧ 扩展选区），`PageUp` / `PageDown` 移动一屏；
    /// 正文里的回车、⇧ 回车见 [`App::live_enter`]。
    pub(super) fn live_key(&mut self, key: &Key, cmd: bool, area: plinth_render::Rect) -> bool {
        let live_key = to_live_key(key);
        let is_character = matches!(key, Key::Character(_));
        let alt = self.pointer.modifiers.alt_key();
        let ctrl = self.pointer.modifiers.control_key();
        if let Some(sel) = self.active_table_selection() {
            if !cmd && self.selected_missing_cell().is_some() {
                match live_key {
                    Some(LiveKey::Tab) => {
                        return self.live_table_step(if self.pointer.modifiers.shift_key() {
                            TableStep::Previous
                        } else {
                            TableStep::Next
                        });
                    }
                    Some(LiveKey::Enter) if self.pointer.modifiers.shift_key() => {
                        return self.fill_missing_cell("\n");
                    }
                    Some(LiveKey::Enter) => return self.live_table_step(TableStep::Down),
                    Some(LiveKey::Backspace | LiveKey::Delete) => return true,
                    _ if is_character || live_key == Some(LiveKey::Space) => return false,
                    _ => {}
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
                        sel.ranges.last().map_or(0, |r| r.end)
                    } else {
                        sel.ranges.first().map_or(0, |r| r.start)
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
                Some(BlockSelectionKeyAction::ClearAndPassThrough) => {
                    self.clear_block_selection_overlay();
                    return false;
                }
                None => {}
            }
        }
        self.parse_markdown_inline();
        let Some(live_key) = live_key else {
            return false;
        };
        let mods = LiveKeyModifiers {
            cmd,
            shift: self.pointer.modifiers.shift_key(),
            alt: self.pointer.modifiers.alt_key(),
            macos: cfg!(target_os = "macos"),
        };
        let in_table = self.live_leaf().is_some_and(|l| l.table);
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
            return false;
        };
        use TableStep as Step;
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
                    self.run(plinth_editor::Command::Insert("\n".to_owned()));
                    return true;
                }
                VirtualTailKeyAction::ClearAndFallback => self.clear_virtual_tail(),
            }
        }
        match action {
            LiveKeyAction::LineEdge { end } => self.live_line_edge(end),
            LiveKeyAction::LeaveFenced => self.live_leave_fenced(),
            LiveKeyAction::LeaveTable => self.live_leave_table(),
            LiveKeyAction::TableTool(op) => self.live_table_tool(op),
            LiveKeyAction::TabOrListShift { reverse } => {
                self.live_table_step(if reverse { Step::Previous } else { Step::Next })
                    || self.live_fenced_indent(reverse)
                    || self.live_list_shift(reverse)
                    || self.live_inline_tab_escape(reverse)
            }
            LiveKeyAction::Enter { shift } => {
                if shift {
                    self.live_table_line_break() || self.live_enter(true)
                } else {
                    self.live_table_step(Step::Down) || self.live_enter(false)
                }
            }
            LiveKeyAction::Backspace => self.live_backspace(),
            LiveKeyAction::Delete => self.live_delete(),
            LiveKeyAction::Horizontal { right } => self.live_horizontal(right),
            LiveKeyAction::SpaceRule => self.live_space(),
            LiveKeyAction::FenceChar(ch) => {
                let mut buf = [0u8; 4];
                self.live_fence_char(ch.encode_utf8(&mut buf)) || self.live_inline_pair(ch)
            }
            LiveKeyAction::InlinePair(ch) => self.live_inline_pair(ch),
            LiveKeyAction::Vertical { down, page } => {
                let step = page.then(|| (area.h * 0.9).max(self.fonts.line_height));
                self.live_vertical(down, step);
                true
            }
        }
    }

    /// 按两段式事务应用可单步撤销的输入规则（先原输入，再独立的自动结构转换事务）。
    pub(in crate::app) fn apply_input_rule(&mut self, rule: InputRulePlan) -> bool {
        let Some((start, end)) = rule.raw_range() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.fits_edit(start, end) {
            return true;
        }
        self.apply_live_transactions([rule.raw, rule.transform], false);
        self.finish_live_edit();
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 在行内格式标记（`**`、`*`、`` ` ``、`$…$`、`[label](url)`）或配对符号边缘按 Tab / Shift+Tab 跳出。
    pub(super) fn live_inline_tab_escape(&mut self, reverse: bool) -> bool {
        const PAIRS: &[(&str, &str)] = &[
            ("**", "**"),
            ("__", "__"),
            ("~~", "~~"),
            ("==", "=="),
            ("$$", "$$"),
            ("*", "*"),
            ("_", "_"),
            ("`", "`"),
            ("$", "$"),
            ("(", ")"),
            ("[", "]"),
            ("{", "}"),
            ("\"", "\""),
            ("'", "'"),
            ("“", "”"),
            ("‘", "’"),
            ("「", "」"),
            ("『", "』"),
            ("（", "）"),
            ("【", "】"),
            ("《", "》"),
            ("〈", "〉"),
        ];

        if self.config.markdown_tab_escape == Some(false) {
            return false;
        }
        let next_caret = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            if !doc.selection.is_empty() {
                return false;
            }
            let Some(rope) = doc.text().rope() else {
                return false;
            };
            let caret = doc.selection.head;
            let line_idx = rope.line_of(caret);
            let line_start = rope.line_to_char(line_idx);
            let raw_line = rope.line(line_idx).to_string();
            let line = raw_line.trim_end_matches(['\r', '\n']);
            let col_chars = caret.saturating_sub(line_start);
            let col_byte = line
                .char_indices()
                .nth(col_chars)
                .map_or(line.len(), |(b, _)| b);
            let (before, after) = line.split_at(col_byte);

            if !reverse {
                if let Some(rest) = after.strip_prefix("](")
                    && before.contains('[')
                    && let Some(close) = rest.find(')')
                {
                    Some(caret + 2 + rest[..=close].chars().count())
                } else {
                    PAIRS
                        .iter()
                        .find(|&&(open, close)| after.starts_with(close) && before.contains(open))
                        .map(|&(_, close)| caret + close.chars().count())
                }
            } else {
                PAIRS
                    .iter()
                    .find(|&&(open, close)| before.ends_with(open) && after.contains(close))
                    .map(|&(open, _)| caret.saturating_sub(open.chars().count()))
            }
        };

        let Some(target) = next_caret else {
            return false;
        };
        if let Some(doc) = self.editor.active_mut() {
            doc.goal_cell = None;
            doc.collapse_selections();
            doc.selection = plinth_core::Selection::point(target);
        }
        self.finish_live_edit();
        self.reset_blink();
        self.request_redraw();
        true
    }
}

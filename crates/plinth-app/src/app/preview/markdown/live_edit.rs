//! 把 Markdown 规划结果提交给活动文档。历史记录中的选区与第一次显示的落点一致。

use std::ops::Range;

use plinth_core::{EditKind, Lines, Selection, Transaction};
use plinth_editor::Command;
use plinth_richtext::{
    ByteOffset, CharOffset, CharRange, EditPlan, InputRulePlan,
    commands::{EnterPlan, KeyPlan, ParagraphRetraction},
};

use crate::app::App;

/// 只收回上次回车自动补出的引用空行。文件中原有的同形空行没有此记录。
pub(super) struct QuoteGap {
    doc: plinth_editor::DocumentId,
    version: u64,
    start: CharOffset,
    caret: CharOffset,
}

impl QuoteGap {
    fn inserted(plan: &EnterPlan) -> Option<CharOffset> {
        use plinth_preview::markdown::line_prefix::quote_prefix_bytes;
        let (before, prefix) = plan.text.rsplit_once('\n')?;
        let before = before.trim_end_matches('\r');
        let marker = prefix.trim_end();
        if marker.is_empty()
            || quote_prefix_bytes(prefix, usize::MAX) != prefix.len()
            || before.rsplit('\n').next()? != marker
            || plan.replace.start.0 + plan.text.chars().count() != plan.caret.0
        {
            return None;
        }
        // 续写时插入「换行 > 换行 > 」，退一层时插入「> 换行 > 」。
        let offset = before.rfind('\n').map_or(0, |i| i + 1);
        Some(CharOffset(
            plan.replace.start.0 + before[..offset].chars().count(),
        ))
    }

    fn reuse(&self, doc: &plinth_editor::Document, plan: &mut EnterPlan) {
        if self.doc != doc.id
            || self.version != doc.history.version()
            || doc.selection != Selection::point(self.caret.0)
            || plan.replace.end != self.caret
            || plan.replace.start >= self.caret
            || self.start >= plan.replace.start
            || plan.remove_before.is_some()
        {
            return;
        }
        let gap = plan.replace.start.0 - self.start.0;
        plan.replace.start = self.start;
        plan.caret.0 -= gap;
        for start in &mut plan.paragraph_starts {
            start.0 -= gap;
        }
    }
}

#[derive(Default)]
struct EditEffects<'a> {
    paragraph_starts: &'a [CharOffset],
    retract: Option<CharRange>,
    table: bool,
    slide: bool,
}

impl App {
    /// 先提交原文、选区及段首，再同步依赖新版本的交互状态，最后才允许布局读取文档。
    fn commit_live<const N: usize>(
        &mut self,
        steps: [Transaction; N],
        effects: EditEffects<'_>,
    ) -> bool {
        #[cfg(test)]
        let rule_before = self.rule_edit_origin();
        let draft = self.heading_before_edit(None);
        let Some(doc) = self.editor.active_mut().filter(|doc| doc.edits_text()) else {
            return false;
        };
        let restore = doc.selection;
        let lines = doc.text().line_count();
        let changed =
            match doc.apply_planned_edit(steps, effects.paragraph_starts.iter().map(|at| at.0)) {
                Ok(changed) => changed,
                Err(reason) => {
                    self.flash(reason);
                    return false;
                }
            };
        if changed {
            let md = &mut self.preview.markdown;
            #[cfg(test)]
            if let (Some(state), Some(before)) = (&mut md.editing.revisit, rule_before) {
                state.record_edit(before, doc.history.version());
            }
            md.slide |= effects.slide;
            if effects.table {
                md.session.live.record_table_edit(doc.id, doc.revision);
            }
            if let Some(range) = effects.retract {
                md.session.live.remember_empty(
                    doc.id,
                    doc.revision,
                    ParagraphRetraction {
                        inserted: range,
                        restore,
                    },
                    doc.selection.head,
                );
            }
        }
        let relayout = doc.text().line_count() != lines;
        if changed {
            self.heading_after_edit(draft);
        }
        if relayout {
            self.relayout();
        }
        self.ensure_caret_visible();
        self.reset_blink();
        self.request_redraw();
        true
    }

    pub(super) fn commit_live_transaction(&mut self, tx: Transaction, table: bool) -> bool {
        self.commit_live(
            [tx],
            EditEffects {
                table,
                ..Default::default()
            },
        )
    }

    /// 已经规划好的原文片段只需统一行尾，不再触发配对或粘贴缩进。
    pub(super) fn replace_markdown_source(
        &mut self,
        range: CharRange,
        text: &str,
        selection: Option<Selection>,
        slide: bool,
    ) -> bool {
        self.replace_with_effects(
            range,
            text,
            selection,
            EditEffects {
                slide,
                ..Default::default()
            },
        )
    }

    fn replace_with_effects(
        &mut self,
        range: CharRange,
        text: &str,
        selection: Option<Selection>,
        effects: EditEffects<'_>,
    ) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let mut tx = match doc.literal_replacement(CharOffset::raw_range(&range), text) {
            Ok(tx) => tx,
            Err(reason) => {
                self.flash(reason);
                return false;
            }
        };
        if let Some(after) = selection {
            tx.after = after;
        }
        self.commit_live([tx], effects)
    }

    /// 粘贴目标可能包含输入光标之前的语法标记。保留编辑器的换行和缩进规则。
    pub(in crate::app) fn paste_markdown_range(
        &mut self,
        range: Range<usize>,
        text: String,
    ) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(tx) = doc.transaction_with_range(
            &Command::Paste(text),
            self.editor.active_tab_width(),
            range.clone(),
        ) else {
            return false;
        };
        // 空有序项被多项替换时，复用选区替换的重编逻辑。输入已按文档行尾归一化，
        // 插入与后续编号只占一个撤销步骤，光标停在粘贴内容末尾。
        if doc.selection.is_empty()
            && let [change] = tx.changes.as_slice()
            && plinth_preview::markdown::list_syntax::parse_list_line(&change.removed)
                .is_some_and(|m| m.is_ordered() && m.rest.is_empty())
            && let Some(renumbered) =
                self.plan_markdown_selection_replace(doc, range, &change.inserted)
        {
            return self.commit_live_transaction(renumbered, false);
        }
        self.commit_live_transaction(tx, false)
    }

    /// 替换范围可能包含不可见的标记。把范围交给命令规划器，始终保留真实的原选区。
    pub(super) fn apply_edit_plan(&mut self, plan: EditPlan, table: bool) -> bool {
        let tab_width = self.editor.active_tab_width();
        let auto_pair = self.auto_pair_options();
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let tx = if plan.replace.is_empty() && plan.insert.is_empty() {
            Transaction::new(Vec::new(), doc.selection, plan.selection, EditKind::Other)
        } else {
            doc.auto_pair = auto_pair;
            let command = if plan.paste {
                Command::Paste(plan.insert)
            } else {
                Command::Insert(plan.insert)
            };
            let Some(mut tx) = doc.transaction_with_range(&command, tab_width, plan.replace) else {
                return false;
            };
            tx.after = plan.selection;
            tx
        };
        self.commit_live(
            [tx],
            EditEffects {
                table,
                slide: plan.slide,
                ..Default::default()
            },
        )
    }

    /// 行内命令完成后立即按新解析恢复光标的折行归属。
    pub(super) fn apply_inline_plan(&mut self, plan: EditPlan) {
        if self.apply_edit_plan(plan, false) {
            self.parse_markdown_inline();
            self.finish_live_edit_reset_line();
        }
    }

    /// 段首随历史保留。紧接着按退格可收回的范围只对本次提交的版本有效。
    pub(super) fn apply_enter_plan(&mut self, plan: EnterPlan) -> bool {
        self.commit_enter(plan, false)
    }

    fn commit_enter(&mut self, mut plan: EnterPlan, table_changed: bool) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if let Some(gap) = &self.preview.markdown.editing.quote_gap {
            gap.reuse(doc, &mut plan);
        }
        let inserted = QuoteGap::inserted(&plan);
        let caret = plan.caret;
        if !doc.fits_edit(plan.replace.start.0, plan.replace.end.0)
            || plan
                .remove_before
                .as_ref()
                .is_some_and(|r| !doc.fits_edit(r.start.0, r.end.0))
        {
            return true;
        }
        let retract = plan.retract.take();
        let starts = std::mem::take(&mut plan.paragraph_starts);
        let tx = plan.into_transaction(rope, doc.selection);
        if self.commit_live(
            [tx],
            EditEffects {
                paragraph_starts: &starts,
                retract,
                table: table_changed,
                slide: table_changed,
            },
        ) {
            if let (Some(start), Some(doc)) = (inserted, self.editor.active()) {
                self.preview.markdown.editing.quote_gap = Some(QuoteGap {
                    doc: doc.id,
                    version: doc.history.version(),
                    start,
                    caret,
                });
            }
            self.finish_live_edit();
        }
        true
    }

    pub(in crate::app) fn apply_input_rule(&mut self, rule: InputRulePlan) -> bool {
        self.apply_input_rule_with_starts(rule, &[])
    }

    /// 自动转换和原始按键仍可分两次撤销，新增段首属于转换后的文档。
    pub(super) fn apply_input_rule_with_starts(
        &mut self,
        rule: InputRulePlan,
        paragraph_starts: &[CharOffset],
    ) -> bool {
        if rule.raw.changes.is_empty() {
            return false;
        }
        let fullwidth_task = matches!(rule.transform.changes.as_slice(), [change]
            if change.removed == "【 】 " && change.inserted == "[ ] ");
        if self.commit_live(
            [rule.raw, rule.transform],
            EditEffects {
                paragraph_starts,
                ..Default::default()
            },
        ) {
            if fullwidth_task {
                self.confirm_fullwidth_task();
            }
            self.finish_live_edit();
        }
        true
    }

    /// 只执行已选操作。未命中时才将按键交还普通编辑器。
    pub(super) fn apply_key_plan(&mut self, plan: Option<KeyPlan>) -> bool {
        let Some(plan) = plan else {
            return false;
        };
        match plan {
            KeyPlan::Consume => {}
            KeyPlan::Move(selection) => {
                if let Some(doc) = self.editor.active_mut() {
                    doc.goal_cell = None;
                    doc.selection = selection;
                }
                self.finish_live_edit();
                self.reset_blink();
                self.request_redraw();
            }
            KeyPlan::Enter(plan) => {
                self.apply_enter_plan(plan);
            }
            KeyPlan::NestEmpty { plan, restore } => {
                if self.apply_edit_plan(plan, false) {
                    self.finish_live_edit();
                    if let Some(doc) = self.editor.active() {
                        self.preview.markdown.session.live.remember_nested_empty(
                            doc.id,
                            doc.revision,
                            doc.selection,
                            restore,
                        );
                    }
                }
            }
            KeyPlan::Edit(plan) => {
                if self.apply_edit_plan(plan, false) {
                    self.finish_live_edit();
                }
            }
            KeyPlan::Replace {
                range,
                insert,
                caret,
                paragraph_start,
            } => {
                if self.replace_with_effects(
                    range,
                    &insert,
                    caret.map(|at| Selection::point(at.0)),
                    EditEffects {
                        paragraph_starts: paragraph_start.as_slice(),
                        ..Default::default()
                    },
                ) {
                    self.finish_live_edit();
                }
            }
            KeyPlan::Retract(retract) => {
                let id = self.editor.active().map(|doc| doc.id);
                if self.replace_markdown_source(retract.inserted, "", Some(retract.restore), false)
                {
                    self.preview
                        .markdown
                        .session
                        .live
                        .finish_empty_paragraph_backspace(id);
                }
            }
            KeyPlan::Inline(plan) => self.apply_inline_plan(plan),
            KeyPlan::Pair(tx) | KeyPlan::Indent(tx) => {
                if self.commit_live_transaction(tx, false) {
                    self.finish_live_edit();
                }
            }
            KeyPlan::TableExit(plan) => {
                self.commit_enter(plan, true);
            }
            KeyPlan::TableEdit(plan) => {
                self.apply_table_plan(plan);
            }
            KeyPlan::TableStep { plan, block, range } => {
                self.apply_table_step(plan, block, ByteOffset::raw_range(&range));
            }
            KeyPlan::Rule(rule, start) => {
                self.apply_input_rule_with_starts(*rule, start.as_slice());
            }
        }
        true
    }
}

impl App {
    /// 只有从普通文字打成横线时才沿用正文高度。编辑已有横线不改变它的占位。
    pub(in crate::app) fn typing_rule(&self, command: &Command) -> bool {
        use plinth_preview::markdown::list_syntax::is_thematic_break;
        let mark = matches!(command, Command::Insert(s) if matches!(s.as_str(), "-" | "*" | "_"));
        if !mark && !matches!(command, Command::Backspace { .. }) {
            return false;
        }
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !self.markdown_live() || !doc.selection.is_empty() || doc.has_cursors() {
            return false;
        }
        let head = doc.selection.head;
        if self.preview.markdown.editing.typed_rule == Some((doc.id, doc.revision, head)) {
            return true;
        }
        if !mark {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let line = std::borrow::Cow::<str>::from(rope.line(rope.char_to_line(head)));
        !is_thematic_break(line.trim_start_matches([' ', '\t', '>']))
    }
}

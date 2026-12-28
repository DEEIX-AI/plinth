//! 仅用于对照不同调度下的编辑经历。记录与下一键和历史有关的证据，
//! 不比较活动文档编号、异步队列、排版缓存和仍在等待更新的装饰。
use super::{App, live_edit::QuoteGap, task_draft::TaskDraft};
use plinth_richtext::commands::ParagraphRetraction;
use std::ops::Range;

/// 分别统计确实进入收尾的提交和移动。被拒绝的操作、守卫提前返回、
/// 一个计划里面的多笔底层事务都不会额外计数。仅测试构建持有。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) struct Settlements {
    pub(in crate::app) commits: u32,
    pub(in crate::app) movement: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) struct EditEvidence {
    settlements: Settlements,
    preedit_bytes: usize,
    preedit_cursor: Option<usize>,
    ime_target: Option<bool>,
    revision: u64,
    history: u64,
    redo_origin: Option<plinth_core::Selection>,
    heading: Option<usize>,
    heading_record: Option<(usize, u64, u64)>,
    task: Option<TaskDraft>,
    task_backspace: Option<Range<usize>>,
    quote: Option<QuoteGap>,
    rule: Option<Range<usize>>,
    typing: Option<usize>,
    empty: Option<ParagraphRetraction>,
    outdent: Option<(Range<usize>, plinth_core::Selection)>,
    active: bool,
    tail: bool,
}

#[derive(Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::app) enum TaskStage {
    None,
    Pending,
    Confirmed,
}

impl EditEvidence {
    pub(in crate::app) fn task_stage(&self) -> TaskStage {
        match self.task {
            Some(TaskDraft::Pending(_)) => TaskStage::Pending,
            Some(TaskDraft::Confirmed(_)) => TaskStage::Confirmed,
            None => TaskStage::None,
        }
    }

    pub(in crate::app) fn rule_selected(&self) -> bool {
        self.rule.is_some()
    }

    pub(in crate::app) fn composing(&self) -> bool {
        self.preedit_bytes > 0
    }

    pub(in crate::app) fn drafting_heading(&self) -> bool {
        self.heading.is_some()
    }
}

impl App {
    pub(in crate::app) fn settlements(&self) -> Settlements {
        self.preview.markdown.editing.settlements
    }

    pub(in crate::app) fn edit_evidence(&self) -> EditEvidence {
        let doc = self.editor.active().expect("回放需要活动文档");
        let md = &self.preview.markdown;
        let live = &md.session.live;
        let history = doc.history.version();
        EditEvidence {
            settlements: self.settlements(),
            preedit_bytes: self.preedit_at(crate::app::Focus::Editor).len(),
            preedit_cursor: self.ime.preedit_cursor,
            ime_target: self.ime.pending_for(doc, self.virtual_tail_active()),
            revision: doc.revision,
            history,
            redo_origin: doc.history.redo_origin(),
            heading: self.draft_heading_start(),
            heading_record: md.editing.heading_draft.and_then(|draft| draft.record(doc)),
            task: md.editing.tasks.at(doc.id, history).copied(),
            task_backspace: self.retract_just_confirmed_task().map(|p| p.replace),
            quote: md.editing.quote_gaps.at(doc.id, history).copied(),
            rule: self.selected_rule(),
            typing: md
                .editing
                .typed_rule
                .filter(|(id, rev, _)| (*id, *rev) == (doc.id, doc.revision))
                .map(|(_, _, at)| at),
            empty: live.matching_empty_paragraph(
                doc.id,
                doc.revision,
                doc.selection,
                doc.has_cursors(),
            ),
            outdent: live
                .nested_empty_outdent(doc.id, doc.revision, doc.selection)
                .map(|p| (p.replace, p.selection)),
            active: self.live_caret_shown(),
            tail: self.virtual_tail_active(),
        }
    }
}

impl std::fmt::Display for EditEvidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "修订 {}　历史 {}", self.revision, self.history)?;
        if self.composing() {
            write!(f, "　组字中")?;
        }
        if let Some(here) = self.ime_target {
            write!(
                f,
                "　{}",
                if here {
                    "候选属于此处"
                } else {
                    "旧候选不可写入此处"
                }
            )?;
        }
        if self.redo_origin.is_some() {
            write!(f, "　可重做")?;
        }
        if self.heading.is_some() {
            write!(f, "　标题起草")?;
        } else if self.heading_record.is_some() {
            write!(f, "　标题候选记录")?;
        }
        if let Some(task) = self.task {
            write!(
                f,
                "　{}",
                match task {
                    TaskDraft::Pending(_) => "任务待确认",
                    TaskDraft::Confirmed(_) => "任务已确认",
                }
            )?;
        }
        if self.task_backspace.is_some() {
            write!(f, "　任务可退回普通项")?;
        }
        if self.quote.is_some() {
            write!(f, "　引用间隔记录")?;
        }
        if self.rule.is_some() {
            write!(f, "　整线选中")?;
        }
        if self.typing.is_some() {
            write!(f, "　手写横线记录")?;
        }
        if self.empty.is_some() {
            write!(f, "　空段可收回")?;
        }
        if self.outdent.is_some() {
            write!(f, "　子项可退层")?;
        }
        if self.tail {
            write!(f, "　虚拟尾段")?;
        }
        if !self.active {
            write!(f, "　阅读")?;
        }
        Ok(())
    }
}

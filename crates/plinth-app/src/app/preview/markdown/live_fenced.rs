//! 可编辑 Markdown 预览中的围栏代码块与公式块交互适配器。

use plinth_richtext::{FenceEnterRule, commands, input_rules};

use super::*;

impl App {
    /// 补全闭围栏：在围栏行末尾按回车时，先提交换行再提交可独立撤销的闭围栏事务。
    pub(super) fn live_fence(&mut self) -> Option<bool> {
        let leaf = self.live_leaf();
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return None;
        }
        match input_rules::plan_fence_enter_rule(
            rope,
            leaf.as_ref(),
            doc.selection,
            doc.line_ending,
        )? {
            FenceEnterRule::Closed => Some(false),
            FenceEnterRule::AutoClose(rule) => Some(self.apply_input_rule(*rule)),
        }
    }

    /// 处理正文中输入的 `` ` ``、`~`：自动补全闭围栏（自动补全可单步撤销）。
    pub(super) fn live_fence_char(&mut self, mark: &str) -> bool {
        if !self.preedit_at(Focus::Editor).is_empty() {
            return false;
        }
        let leaf = self.live_leaf();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.extra_selections().is_empty() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(rule) = input_rules::plan_fence_char_rule(
            rope,
            doc.selection,
            leaf.as_ref(),
            mark,
            doc.line_ending,
        ) else {
            return false;
        };
        self.apply_input_rule(rule)
    }

    /// 围栏代码块/公式块内容区内的 `Tab` / `⇧Tab` 缩进调整。
    pub(super) fn live_fenced_indent(&mut self, outdent: bool) -> bool {
        let Some(fenced) = self.live_fenced() else {
            return false;
        };
        let tab_width = self.editor.active_tab_width();
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.extra_selections().is_empty() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let indent_unit = doc.indent().unit();
        let Some(plan) = commands::plan_fenced_indent(
            rope,
            &fenced,
            doc.selection,
            outdent,
            indent_unit,
            tab_width,
            crlf,
        ) else {
            return false;
        };
        if let Some(plan) = plan {
            self.apply_edit_plan(plan, false);
            self.finish_live_edit();
        }
        true
    }

    /// 围栏代码块/公式块内容区内的回车自动继承当前行缩进。
    pub(super) fn live_fenced_enter(&mut self) -> bool {
        let Some(fenced) = self.live_fenced() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if !doc.extra_selections().is_empty() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let Some(plan) = commands::plan_fenced_enter(rope, &fenced, doc.selection, crlf) else {
            return false;
        };
        self.apply_edit_plan(plan, false);
        self.finish_live_edit();
        true
    }

    /// 处理围栏代码块、公式中的删除键。
    pub(super) fn live_fenced_backspace(&mut self) -> Option<bool> {
        let fenced = self.live_fenced()?;
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return None;
        }
        let action = commands::plan_fenced_backspace(rope, &fenced, doc.selection.head)?;
        self.apply_backspace_action(action);
        Some(true)
    }

    /// 处理围栏代码块、公式中的向前删除键。
    pub(super) fn live_fenced_delete(&mut self) -> bool {
        let Some(fenced) = self.live_fenced() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if !doc.selection.is_empty() || !doc.extra_selections().is_empty() {
            return false;
        }
        commands::fenced_delete_blocked(rope, &fenced, doc.selection.head)
    }

    /// 在光标所在的围栏代码块、公式之后另起一段。
    pub(super) fn live_leave_fenced(&mut self) -> bool {
        let Some(fenced) = self.live_fenced() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let Some(plan) = commands::plan_leave_fenced(rope, &fenced, crlf) else {
            return false;
        };
        self.apply_edit_plan(plan, false);
        self.finish_live_edit();
        true
    }
}

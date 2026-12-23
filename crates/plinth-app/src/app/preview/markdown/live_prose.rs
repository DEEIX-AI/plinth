//! 可编辑 Markdown 预览中的行内格式切换适配器。

use plinth_richtext::commands;

use super::*;

impl App {
    /// 行内格式只作用于正文或表格的单个单元格内，不改动代码块等非正文块。
    pub(in crate::app) fn inline_format_available(&self) -> bool {
        let Some(doc) = self
            .editor
            .active()
            .filter(|d| !d.has_cursors() && d.readonly_reason().is_none())
        else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let leaf = self.markdown_live().then(|| self.live_leaf()).flatten();
        let parsed = self.preview.markdown.parsed_for(doc.id);
        commands::inline_format_available_in(rope, doc.selection, parsed, leaf.as_ref())
    }

    /// 对选区切换行内格式的标记 `mark`（`**`、`*`、`` ` ``、`~~`、`==`、`$`）。
    pub(in crate::app) fn live_format(&mut self, mark: &str) {
        self.parse_markdown_inline();
        if !self.inline_format_available() || self.seamless_format(mark) {
            return;
        }
        self.live_format_with(|rope, selection, parsed, leaf, crlf| {
            commands::plan_inline_format_in(rope, selection, parsed, leaf, mark, crlf)
        });
    }

    /// 对选区切换非对称成对标签（如 `<u>` 与 `</u>`）。
    pub(in crate::app) fn live_format_pair(&mut self, open: &str, close: &str) {
        self.live_format_with(|rope, selection, parsed, leaf, crlf| {
            commands::plan_inline_format_pair_in(rope, selection, parsed, leaf, open, close, crlf)
        });
    }

    fn live_format_with(
        &mut self,
        plan_fn: impl FnOnce(
            &ropey::Rope,
            plinth_core::Selection,
            Option<&markdown::Markdown>,
            Option<&LiveLeaf>,
            bool,
        ) -> Option<plinth_richtext::EditPlan>,
    ) {
        self.parse_markdown_inline();
        if !self.inline_format_available() {
            return;
        }
        let leaf = self.markdown_live().then(|| self.live_leaf()).flatten();
        let Some(doc) = self.editor.active() else {
            return;
        };
        if !doc.extra_selections().is_empty() {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        let crlf = doc.line_ending == plinth_core::LineEnding::CrLf;
        let parsed = self.preview.markdown.parsed_for(doc.id);
        let Some(plan) = plan_fn(rope, doc.selection, parsed, leaf.as_ref(), crlf) else {
            return;
        };
        self.apply_inline_plan(plan);
    }
}

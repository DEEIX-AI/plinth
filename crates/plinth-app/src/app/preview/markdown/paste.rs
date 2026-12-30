//! Markdown 中粘贴与复制适配器：智能改写、隐藏语法修复与复制载荷均由 `plinth_richtext::clipboard` 计算。

use plinth_richtext::{CopyPayload, PasteSpot, clipboard};

use super::*;

/// 粘贴处上下文（转调 `plinth_richtext::PasteSpot`）。
pub(super) type Spot = PasteSpot;

impl App {
    pub(in crate::app) fn fenced_paste_text(&self, text: &str) -> Option<String> {
        if !text.contains(['\r', '\n']) || !self.markdown_live() || self.caret_in_source_drawer() {
            return None;
        }
        let doc = self.editor.active().filter(|d| !d.has_cursors())?;
        plinth_richtext::commands::plan_fenced_paste(
            doc.text().rope()?,
            &self.live_fenced()?,
            doc.selection,
            text,
        )
    }

    /// 单行开围栏需要把光标留在语言名后，自动闭合与粘贴共用一次撤销。
    pub(in crate::app) fn paste_fence_opener(&mut self, content: &str) -> bool {
        if !(content.starts_with("```") || content.starts_with("~~~"))
            || !self.markdown_live()
            || self.clipboard.holds_line(content)
            || self.active_table_selection().is_some()
        {
            return false;
        }
        let Some(spot) = self.prose_spot() else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(plan) = clipboard::plan_paste_fence_opener(rope, doc.selection, &spot, content)
        else {
            return false;
        };
        if self.apply_edit_plan(plan, false) {
            self.finish_live_edit();
        }
        true
    }

    /// 普通文本返回 Ok(None)。单元格拒绝后不能回退到普通粘贴，否则会拆列。
    pub(in crate::app) fn markdown_paste_plan(
        &self,
        content: &str,
    ) -> Result<Option<clipboard::PastePlan>, &'static str> {
        use plinth_richtext::commands::{TablePaste, check_table_paste};
        if self.caret_in_source_drawer() {
            return Ok(None);
        }
        if self.markdown_shown_area().is_some()
            && let Some(doc) = self.editor.active()
            && !doc.has_cursors()
            && let Some(rope) = doc.text().rope()
            && let Some(source) = self.live_source()
            && let Some(at) = self.live_caret_source()
            && let Some(leaf) = source
                .table_for_insertion(at)
                .map_err(|_| plinth_i18n::t!("workspace-paste-table-pending"))?
        {
            match check_table_paste(rope, &leaf, doc.selection, content, content.len()) {
                TablePaste::Outside => {}
                TablePaste::WouldReshape => {
                    return Err(plinth_i18n::t!("workspace-paste-table-boundary"));
                }
                TablePaste::Insert { text, .. } => {
                    return Ok(Some(clipboard::PastePlan {
                        replace_before: 0,
                        text,
                    }));
                }
            }
        }
        Ok(self.prose_paste_plan(content))
    }

    fn prose_paste_plan(&self, content: &str) -> Option<clipboard::PastePlan> {
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        let spot = self.prose_spot()?;
        if let Some(plan) = clipboard::plan_paste_list(doc.selection, &spot, content) {
            return Some(plan);
        }
        clipboard::plan_paste_text(rope, doc.selection, &spot, content, self.markdown_live()).map(
            |text| clipboard::PastePlan {
                replace_before: 0,
                text,
            },
        )
    }

    /// 原样粘贴列表时保留目标说明段的层级。
    pub(in crate::app) fn markdown_raw_list_paste_plan(
        &self,
        content: &str,
    ) -> Option<clipboard::PastePlan> {
        let doc = self.editor.active()?;
        let spot = self.prose_spot()?;
        clipboard::plan_paste_list(doc.selection, &spot, content)
    }

    /// 返回 Markdown 中粘贴 `content` 时改写成的文字；按普通方式粘贴时为 `None`。
    #[cfg(test)]
    pub(in crate::app) fn markdown_paste(&self, content: &str) -> Option<String> {
        self.markdown_paste_plan(content)
            .ok()
            .flatten()
            .map(|plan| plan.text)
    }

    /// 选中文字后粘贴裸网址时将选中文字作为链接标签。
    pub(in crate::app) fn markdown_url_paste(&self, content: &str) -> Option<String> {
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        let rewritten = clipboard::plan_paste_url(rope, doc.selection, content)?;
        self.prose_spot()?;
        Some(rewritten)
    }

    /// 返回 Markdown 中粘贴剪贴板 HTML 的替换计划；HTML 没有结构时为 `None`。
    pub(in crate::app) fn markdown_html_paste_plan(
        &mut self,
        has_plain: bool,
    ) -> Option<clipboard::PastePlan> {
        let spot = self.prose_spot()?;
        let html = self.clipboard.html()?;
        clipboard::plan_paste_html_action(&spot, &html, has_plain, self.markdown_live())
    }

    /// 编辑可见选区及其完整覆盖的隐藏 Markdown 语法。
    pub(in crate::app) fn markdown_selection_replacement(
        &self,
        command: &plinth_editor::Command,
        tab_width: usize,
    ) -> Option<plinth_core::Transaction> {
        use plinth_editor::Command;
        let replace = match command {
            Command::Insert(text) | Command::Paste(text) => text,
            Command::Backspace { .. } | Command::Delete { .. } => "",
            _ => return None,
        };
        let (context, range) = self.markdown_operation()?;
        let doc = self.editor.active()?;
        let range = if matches!(command, Command::Insert(_) | Command::Paste(_))
            && let Some(rope) = doc.text().rope()
        {
            clipboard::preserve_single_line_list_prefix(rope, doc.selection, range, replace)
        } else {
            range
        };
        if let Some(repair) =
            Self::plan_markdown_selection_replace(doc, &context, range.clone(), replace)
        {
            return Some(repair);
        }
        (range != doc.selection.range())
            .then(|| doc.transaction_with_range(command, tab_width, range))
            .flatten()
    }

    /// 跨结构或跨行替换选区时配平两端强调标记，并重编后继同层有序列表编号。
    pub(super) fn plan_markdown_selection_replace(
        doc: &plinth_editor::Document,
        context: &clipboard::SelectionContext<'_>,
        range: std::ops::Range<usize>,
        replace: &str,
    ) -> Option<plinth_core::Transaction> {
        let tx = context.plan_replace(range, replace)?;
        let change = tx.changes.first()?;
        let end = change.start + change.removed.chars().count();
        doc.fits_edit(change.start, end).then_some(tx)
    }

    /// 复制笔记中的单选区（不修改原文或光标）。
    pub(in crate::app) fn copy_note_selection(&mut self, markdown: bool) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let sel = doc.selection;
        if doc.preview_kind() != Some(PreviewKind::Markdown) || sel.is_empty() || doc.has_cursors()
        {
            return false;
        }
        let (context, operation) = match self.markdown_operation() {
            Some((context, range)) => (context, Some(range)),
            None => {
                let Some(context) = self.markdown_selection_context() else {
                    return false;
                };
                (context, None)
            }
        };
        let Some(payload) = context.plan_copy(operation, markdown, plinth_editor::COPY_LIMIT)
        else {
            self.flash(plinth_i18n::t!(
                "editor-selection-too-large-to-copy",
                size = plinth_editor::COPY_LIMIT >> 20
            ));
            return true;
        };
        let (written, copy_keys) = match payload {
            CopyPayload::Plain(text) => {
                let keys = vec![text.clone()];
                (self.clipboard.set_text(text, false), keys)
            }
            CopyPayload::Formatted { html, plain } => {
                let keys = vec![plain.clone(), html.clone()];
                let ok = self.clipboard.set_formatted(html, plain.clone())
                    || self.clipboard.set_text(plain, false);
                (ok, keys)
            }
        };
        if written {
            let refs: Vec<&str> = copy_keys.iter().map(String::as_str).collect();
            self.sync_markdown_copy_source(&refs);
            self.flash(plinth_i18n::t!("editor-selection-copied"));
        } else {
            self.flash(plinth_i18n::t!("editor-paste-clipboard-unavailable"));
        }
        true
    }

    /// 原样插入剪贴板中的文字，并对 Markdown 正文语法字符进行转义以保持字面排版。
    pub(in crate::app) fn paste_plain(&mut self) {
        if let Some(text) = self.clipboard_text().filter(|t| !t.is_empty()) {
            self.prepare_markdown_command();
            self.prepare_body_input();
            let text = if let Some(code) = self.fenced_paste_text(&text) {
                code
            } else if self.prose_spot().is_some() {
                clipboard::escape_markdown_plain(&text)
            } else {
                text
            };
            self.run(plinth_editor::Command::Paste(text));
        }
    }

    /// 返回光标处的粘贴处；不是 Markdown 文档、有多个选区，或光标在代码块、公式、HTML 块、
    /// 行内代码中时为 `None`。
    pub(super) fn prose_spot(&self) -> Option<Spot> {
        if self.caret_in_source_drawer() {
            return None;
        }
        let doc = self.editor.active()?;
        if doc.preview_kind() != Some(PreviewKind::Markdown) || !doc.extra_selections().is_empty() {
            return None;
        }
        let rope = doc.text().rope()?;
        let fresh = self.preview.markdown.is_checked(doc);
        clipboard::prose_spot(
            rope,
            doc.selection,
            self.preview.markdown.session.parsed.as_deref(),
            fresh,
        )
    }
}

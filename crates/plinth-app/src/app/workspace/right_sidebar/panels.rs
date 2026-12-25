//! 右侧边栏内置面板的数据计算与交互动作（「信息」字符数缓存、「大纲」定位/折叠/跳转）。

use plinth_editor::symbols::Symbol;

use crate::app::{App, Focus};

impl App {
    /// 返回当前文档的缓存字符数（不含空白，按 `(doc.id, doc.revision)` 缓存）。
    pub(crate) fn right_sidebar_char_count(&mut self) -> Option<usize> {
        let doc = self.editor.active()?;
        if doc.is_large() || !doc.holds_file_text() {
            return None;
        }
        let key = (doc.id, doc.revision);
        if let Some((id, rev, chars)) = self.panels.right_sidebar.info_chars
            && (id, rev) == key
        {
            return Some(chars);
        }
        let chars = doc.text().rope().map(|rope| {
            plinth_preview::markdown::words::count_unit(
                rope.chunks(),
                plinth_preview::markdown::words::Unit::Characters,
            )
        })?;
        self.panels.right_sidebar.info_chars = Some((key.0, key.1, chars));
        Some(chars)
    }

    /// 返回当前文档在给定标题列表中正在阅读/光标所在的标题下标。
    pub(crate) fn right_sidebar_outline_current(&self, items: &[Symbol]) -> Option<usize> {
        self.active_heading_index(items)
    }

    /// 切换右侧大纲面板中某个标题的折叠状态。
    pub(in crate::app) fn toggle_right_outline_heading(&mut self, index: usize) {
        let doc_id = self.editor.active().map(|d| d.id);
        let rs = &mut self.panels.right_sidebar;
        if rs.outline_collapsed_doc != doc_id {
            rs.outline_collapsed_doc = doc_id;
            rs.outline_collapsed.clear();
        }
        if !rs.outline_collapsed.remove(&index) {
            rs.outline_collapsed.insert(index);
        }
        self.request_redraw();
    }

    /// 点击右侧大纲中的标题跳转到对应位置。
    pub(in crate::app) fn jump_to_right_outline(&mut self, index: usize) {
        let headings = self.active_document_headings();
        let Some(symbol) = headings.get(index) else {
            return;
        };
        let (line, col, len) = (symbol.line, symbol.col, symbol.name.chars().count());
        if self.markdown_shown_area().is_some()
            && self
                .editor
                .active()
                .is_some_and(|d| d.preview_mode() != plinth_editor::PreviewMode::Source)
        {
            self.focus = Focus::Editor;
            self.when_loaded(move |app| app.jump_to_markdown_heading(line, col, len));
        } else {
            self.jump_to(line, col, len);
        }
        if self.panels.right_sidebar.peek {
            self.close_right_sidebar_sheet();
        }
    }
}

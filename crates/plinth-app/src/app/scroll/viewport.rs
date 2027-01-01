//! 把应用的滚动位置与当前手势合成只读视口，绘制和命中使用同一套坐标。
use super::*;
use crate::ui::ScrollViewport;
use plinth_editor::Document;

impl App {
    pub(in crate::app) fn scroll_viewport(
        &self,
        target: ScrollTarget,
        clip: Rect,
        content: f32,
        position: f32,
    ) -> ScrollViewport {
        ScrollViewport::new(clip, content, position).with_overscroll(self.edge_offset(target))
    }

    pub(crate) fn markdown_viewport(&self) -> ScrollViewport {
        let md = &self.preview.markdown;
        self.scroll_viewport(ScrollTarget::Markdown, md.area, md.height, md.scroll())
    }

    pub(in crate::app) fn sidebar_viewport(&self) -> ScrollViewport {
        if self.sidebar_flat_list() {
            self.flat_viewport()
        } else if self.sidebar_left_outline() {
            self.left_outline_viewport()
        } else {
            self.tree_rows().view
        }
    }

    pub(in crate::app) fn editor_row_at(&self, doc: &Document, y: f32) -> usize {
        let within = f64::from(y - self.layout.text.y) / f64::from(self.editor_line_height());
        (within + self.editor_view_line(doc)).floor().max(0.0) as usize
    }

    /// 超大文档用双精度行号，不能先把整篇文档的位置压成单精度像素。
    pub(crate) fn editor_view_line(&self, doc: &Document) -> f64 {
        let height = self.editor_line_height();
        crate::layout::drawn_scroll_line(doc.scroll_line - self.typewriter_inset(), height)
            - f64::from(self.edge_offset(ScrollTarget::Editor(doc.id))) / f64::from(height)
    }
}

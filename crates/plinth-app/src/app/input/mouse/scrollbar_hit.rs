//! 各类滚动条的命中范围、滑块抓取偏移计算及激活状态判断。

use super::*;
use crate::app::diff::DIFF_HSCROLL;

/// 计算在滑块范围 `[start, start + len)` 内点击 `pos` 时的抓取偏移；落在滑块外时取滑块中点。
pub(super) fn thumb_grab(pos: f32, start: f32, len: f32) -> f32 {
    if (start..start + len).contains(&pos) {
        pos - start
    } else {
        len / 2.0
    }
}

impl App {
    /// 返回鼠标所在的可点击滚动条，以及此时按下后抓住滑块的位置。
    ///
    /// 抓取位置为到滑块起点的距离（逻辑像素）；点在滑块之外时抓住滑块中点，滑块跳到鼠标处。
    ///
    /// 滚动条紧贴区域的右边和下边，可点击范围为从该边向内 `SCROLLBAR_HIT`，宽于绘制的滑块。
    /// 只在区域内判断，区域外的标签和状态栏不受影响。内容无需滚动、没有滑块时返回 `None`。
    pub(super) fn scrollbar_at(&self, x: f32, y: f32) -> Option<(Scrollbar, f32)> {
        // 搜索视图的结果列表与文件树占用侧栏中的同一区域，先判断结果列表。
        if self.panel_shown() {
            let results = self.panel_parts().results;
            if results.contains(x, y) && x >= results.right() - SCROLLBAR_HIT {
                let content = (self.panels.global.rows().len() as f32 + 1.0) * TREE_ROW;
                let thumb = scrollbar_thumb(results, self.panels.global.scroll, content)?;
                return Some((Scrollbar::Panel, thumb_grab(y, thumb.y, thumb.h)));
            }
        }
        // 大纲的符号列表。
        if self.outline_shown() {
            let list = self.outline_list();
            if list.contains(x, y) && x >= list.right() - SCROLLBAR_HIT {
                let content = self.outline_max_scroll() + list.h;
                let thumb = scrollbar_thumb(list, self.panels.outline.scroll, content)?;
                return Some((Scrollbar::Outline, thumb_grab(y, thumb.y, thumb.h)));
            }
        }

        let tree = self.layout.tree;
        if (self.panels.sidebar.visible || self.panels.sidebar.peek) && tree.contains(x, y) {
            if self.sidebar_flat_list() {
                let content = self.panels.sidebar.flat_notes.content_height();
                if x >= tree.right() - SCROLLBAR_HIT
                    && let Some(thumb) =
                        scrollbar_thumb(tree, self.panels.sidebar.flat_notes.scroll, content)
                {
                    return Some((Scrollbar::Tree, thumb_grab(y, thumb.y, thumb.h)));
                }
                return None;
            }
            let rows = self.editor.workspace.as_ref().map_or(0, |w| w.rows().len());
            let content = self.tree_content_height(rows);

            if x >= tree.right() - SCROLLBAR_HIT
                && let Some(thumb) = scrollbar_thumb(tree, self.panels.tree.scroll, content)
            {
                return Some((Scrollbar::Tree, thumb_grab(y, thumb.y, thumb.h)));
            }
            return None;
        }

        if let Some((track, scroll, content)) = self.terminal_scrollbar()
            && track.contains(x, y)
            && x >= track.right() - SCROLLBAR_HIT
        {
            let thumb = scrollbar_thumb(track, scroll, content)?;
            return Some((Scrollbar::Terminal, thumb_grab(y, thumb.y, thumb.h)));
        }

        if let Some((_, track, scroll, content)) = self.card_grid_scrollbar()
            && track.contains(x, y)
            && x >= track.right() - SCROLLBAR_HIT
            && let Some(thumb) = scrollbar_thumb(track, scroll, content)
        {
            return Some((Scrollbar::CardGrid, thumb_grab(y, thumb.y, thumb.h)));
        }

        // 预览（分栏时位于右侧，仅预览时占满编辑区）先于编辑区判断，仅预览时两者重叠。
        let preview = self.preview.markdown.area;
        if preview.contains(x, y) {
            // 比正文宽的表格的水平滚动条：位于表格显示区域的底边。
            if let Some(bar) = self.hits.markdown_table_bar
                && bar.track.contains(x, y)
                && y >= bar.track.bottom() - SCROLLBAR_HIT
                && let Some(thumb) =
                    hscrollbar_thumb(bar.track, self.markdown_table_scroll(bar.key), bar.content)
            {
                return Some((Scrollbar::MarkdownTable, thumb_grab(x, thumb.x, thumb.w)));
            }
            if x < preview.right() - SCROLLBAR_HIT {
                return None;
            }
            let scroll = self.preview.markdown.scroll();
            let thumb = scrollbar_thumb(preview, scroll, self.preview.markdown.height)?;
            return Some((Scrollbar::Markdown, thumb_grab(y, thumb.y, thumb.h)));
        }

        // 表格预览的滚动条位于单元格区域的右边和下边。
        if self.table_at(x, y) {
            let layout = &self.preview.table_layout;
            let (body, scroll) = (layout.body, self.table_scroll());
            if !body.contains(x, y) {
                return None;
            }
            let content = (
                body.w + layout.max_scroll.0,
                body.h + layout.max_scroll.1 as f32,
            );
            if x >= body.right() - SCROLLBAR_HIT {
                let thumb = scrollbar_thumb(body, scroll.1 as f32, content.1)?;
                return Some((Scrollbar::Table, thumb_grab(y, thumb.y, thumb.h)));
            }
            if y >= body.bottom() - SCROLLBAR_HIT {
                let thumb = hscrollbar_thumb(body, scroll.0, content.0)?;
                return Some((Scrollbar::TableHorizontal, thumb_grab(x, thumb.x, thumb.w)));
            }
            return None;
        }

        if let Some(hit) = self.base_scrollbar_at(x, y) {
            return Some(hit);
        }

        let strip = self.preview.pdf.strip;
        if strip.contains(x, y) {
            if x < strip.right() - SCROLLBAR_HIT {
                return None;
            }
            let (scroll, content) = (self.preview.pdf.strip_scroll, self.preview.pdf.strip_height);
            let thumb = scrollbar_thumb(strip, scroll, content)?;
            return Some((Scrollbar::PdfStrip, thumb_grab(y, thumb.y, thumb.h)));
        }
        let pdf = self.preview.pdf.area;
        if pdf.contains(x, y) {
            if x < pdf.right() - SCROLLBAR_HIT {
                return None;
            }
            let thumb = scrollbar_thumb(pdf, self.preview.pdf.scroll, self.preview.pdf.height)?;
            return Some((Scrollbar::Pdf, thumb_grab(y, thumb.y, thumb.h)));
        }

        let editor = self.scroll_track();
        let doc = self.editor.active()?;
        if editor.contains(x, y) && x >= editor.right() - SCROLLBAR_HIT {
            let scroll = (doc.scroll_line * f64::from(self.fonts.line_height)) as f32;
            let thumb = scrollbar_thumb(editor, scroll, self.content_height())?;
            return Some((Scrollbar::Editor, thumb_grab(y, thumb.y, thumb.h)));
        }

        if let Some(bars) = self.diff_hscroll() {
            return DIFF_HSCROLL
                .iter()
                .enumerate()
                .find_map(|(side, &(_, bar))| {
                    let (track, thumb) = bars.thumb(side, doc.scroll_x)?;
                    (track.contains(x, y) && y >= track.bottom() - SCROLLBAR_HIT)
                        .then(|| (bar, thumb_grab(x, thumb.x, thumb.w)))
                });
        }

        let track = self.text_hscroll_track();
        if track.contains(x, y)
            && y >= track.bottom() - SCROLLBAR_HIT
            && let Some(thumb) = hscrollbar_thumb(track, doc.scroll_x, self.text_content_w)
        {
            return Some((Scrollbar::EditorHorizontal, thumb_grab(x, thumb.x, thumb.w)));
        }

        None
    }

    /// 滚动条滑块是否以加深的颜色绘制：鼠标位于滑块上，或正在拖动滑块。
    pub(crate) fn scrollbar_active(&self, bar: Scrollbar) -> bool {
        self.pointer.hover == Hover::Scrollbar(bar)
            || matches!(self.pointer.drag, Drag::Scrollbar { bar: dragged, .. } if dragged == bar)
    }

    /// 返回在设置页滚动条上 (`x`, `y`) 处按下时抓住滑块的位置（相对滑块上沿）；点在轨道上滑块
    /// 以外时为滑块长度的一半，使滑块跳到鼠标处。不在滚动条上或内容放得下时返回 `None`。
    ///
    /// 可点击的范围与唤出滚动条的范围相同：滚动区域右边 [`SCROLLBAR_HIT`] 以内。
    pub(super) fn settings_scrollbar_at(&self, x: f32, y: f32) -> Option<f32> {
        let (area, max) = self.settings_scroll_area();
        let thumb = settings_thumb(area, self.settings.scroll, max)?;
        if !area.contains(x, y) || x < area.right() - SCROLLBAR_HIT {
            return None;
        }
        Some(thumb_grab(y, thumb.y, thumb.h))
    }
}

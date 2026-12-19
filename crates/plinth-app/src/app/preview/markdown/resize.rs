//! Markdown 预览中的图片基础定位与右键菜单「图片大小」。
//! 旧版底部操作胶囊、右上角删除按钮与右侧拖拽调宽把手已由源码抽屉统一替代。

use plinth_preview::markdown::resize::{self, Width};
use plinth_render::Rect;

use crate::app::App;

/// 右键菜单「图片大小」中的比例（百分数），0 表示去掉写明的大小。
pub(crate) const PRESETS: [u32; 5] = [25, 50, 75, 100, 0];

/// 上一帧绘制的图片及其原文索引。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ImageAt {
    pub(crate) version: Option<super::MarkdownVersion>,
    /// 在窗口中的范围。
    pub(crate) rect: Rect,
    /// 所在的顶层块。
    pub(crate) block: usize,
    /// 重排会改变显示项序号。有源码的图片按块内字节偏移定位。
    pub(crate) source: Option<u32>,
    pub(crate) item: usize,
    /// 原文是否可改写（实时可编辑预览且非只读图片块）。
    pub(crate) editable: bool,
}

impl ImageAt {
    /// `(x, y)` 是否停留在图片或其小范围外扩热区上。
    pub(crate) fn hover_contains(&self, x: f32, y: f32) -> bool {
        self.rect.inset(-4.0, -4.0).contains(x, y)
    }
}

impl App {
    /// 返回 Markdown 预览中 `(x, y)` 处的图片。
    pub(crate) fn image_at(&self, x: f32, y: f32) -> Option<ImageAt> {
        let area = self.preview.markdown.area;
        area.contains(x, y)
            .then(|| {
                self.hits
                    .markdown_images
                    .iter()
                    .rev()
                    .find(|i| i.rect.contains(x, y))
            })
            .flatten()
            .copied()
    }

    /// 返回 `(x, y)` 所在或靠近的图片。
    pub(crate) fn image_hovered(&self, x: f32, y: f32) -> Option<ImageAt> {
        let area = self.preview.markdown.area;
        let images = &self.hits.markdown_images;
        area.contains(x, y)
            .then(|| images.iter().rev().find(|i| i.hover_contains(x, y)))
            .flatten()
            .copied()
    }

    /// 执行右键菜单「图片大小」中的一项；`percent` 为 0 时去掉写明的大小。
    pub(crate) fn resize_image_to(&mut self, percent: u32) {
        if let Some(image) = self.preview.markdown.menu_image.take() {
            let width = (percent > 0).then_some(Width::Percent(percent));
            self.resize_image(image, width);
        }
    }

    /// 把图片 `image` 的宽度改为 `width`（`None` 为去掉写明的大小），返回是否修改了原文。
    fn resize_image(&mut self, image: ImageAt, width: Option<Width>) -> bool {
        let Some((start, end, standalone)) = self.image_source(image) else {
            return false;
        };
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let Some(text) = rope.get_byte_slice(start..end) else {
            return false;
        };
        let text = std::borrow::Cow::<str>::from(text);
        let column = self.markdown_column(self.preview.markdown.area);
        let Some((range, new)) =
            resize::resize_in_column(&text, width, standalone, Some(column.width))
        else {
            return false;
        };
        self.apply_image_source_patch((start + range.start)..(start + range.end), new)
    }

    /// 以单步撤销原子替换活动文档中指定字节区间 `range`，并保持光标与预览状态不被拉进源码。
    fn apply_image_source_patch(
        &mut self,
        range: std::ops::Range<usize>,
        replacement: String,
    ) -> bool {
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let (a, b) = (
            rope.byte_to_char(range.start.min(rope.len_bytes())),
            rope.byte_to_char(range.end.min(rope.len_bytes())),
        );
        let delta = replacement.chars().count() as isize - (b - a) as isize;
        let keep = |pos: usize| match pos {
            pos if pos <= a => pos,
            pos if pos >= b => pos.saturating_add_signed(delta),
            _ => a,
        };
        let old = doc.selection;
        let editing = self
            .preview
            .markdown
            .session
            .live
            .caret_shown_for(Some(doc.id));
        doc.collapse_selections();
        doc.selection = plinth_core::Selection::new(a, b);
        self.preview.markdown.slide = true;
        let cmd = if replacement.is_empty() {
            plinth_editor::Command::Delete { word: false }
        } else {
            plinth_editor::Command::Insert(replacement)
        };
        self.run_source_edit(cmd);
        if let Some(doc) = self.editor.active_mut() {
            doc.selection = plinth_core::Selection::new(keep(old.anchor), keep(old.head));
        }
        let current = self
            .live_caret_source()
            .zip(self.editor.active())
            .map(|(source, doc)| (doc.id, source, doc.revision));
        self.preview
            .markdown
            .session
            .live
            .sync_after_programmatic_edit(editing, false, current);
        true
    }

    /// 从点击时记录的源码锚点取图片开头、块结尾，以及图片是否位于块开头。
    fn image_source(&self, image: ImageAt) -> Option<(usize, usize, bool)> {
        let md = &self.preview.markdown;
        if !image.editable || !self.markdown_live() || !self.markdown_version_matches(image.version)
        {
            return None;
        }
        let offset = image.source? as usize;
        let range = md.session.parsed.as_ref()?.ranges.get(image.block)?;
        Some((range.start + offset, range.end, offset == 0))
    }
}

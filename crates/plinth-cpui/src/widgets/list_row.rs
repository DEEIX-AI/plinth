//! 直接在宿主提供的可见行上绘制。布局与命中由列表持有，滚动时无需逐行构建节点。
use super::UiCtx;
use plinth_render::{Color, Faux, FontKind, Frame, Rect};

/// 列表空状态。长说明按字素折行。
pub struct EmptyState<'a> {
    /// 标题。
    pub title: &'a str,
    /// 标题下方的补充说明。
    pub detail: Option<&'a str>,
}

impl EmptyState<'_> {
    /// 在 area 内绘制，按 span 居中。返回底部坐标，供下方按钮定位。
    pub fn paint(self, frame: &mut Frame<'_>, ctx: UiCtx<'_>, area: Rect, span: Rect) -> f32 {
        const TITLE_H: f32 = 22.0;
        const TITLE_DETAIL_GAP: f32 = 8.0;
        const DETAIL_ROW: f32 = 19.0;
        let Self { title, detail } = self;
        let room = (area.w - 32.0).max(40.0);
        let title_size = (ctx.font_size + 1.0).round();
        let title_faux = Faux {
            bold: false,
            italic: false,
            weight: Some(500),
        };
        let detail_size = ctx.font_small;
        let detail_lines: Vec<&str> = detail.map_or_else(Vec::new, |d| {
            crate::wrap_balanced_text(d, room, |s| frame.measure(FontKind::Ui, detail_size, s))
        });
        let detail_h = if detail_lines.is_empty() {
            0.0
        } else {
            TITLE_DETAIL_GAP + detail_lines.len() as f32 * DETAIL_ROW
        };
        let block = TITLE_H + detail_h;
        let top = (span.y + span.h * 0.45 - block / 2.0).max(area.y + 16.0);

        let tw = frame.measure_faux(FontKind::Ui, title_faux, title_size, title);
        let tx = area.x + ((area.w - tw) / 2.0).max(16.0);
        let title_row = Rect::new(area.x, top, area.w, TITLE_H);
        let baseline = ctx.basis.baseline(title_row, title_size);
        frame.text_faux(
            FontKind::Ui,
            title_faux,
            title_size,
            tx,
            baseline,
            title,
            ctx.theme.title_color(),
            area,
        );

        let mut y = top + TITLE_H + TITLE_DETAIL_GAP;
        for line in detail_lines {
            let row = Rect::new(area.x, y, area.w, DETAIL_ROW);
            let w = frame.measure(FontKind::Ui, detail_size, line);
            let x = area.x + ((area.w - w) / 2.0).max(16.0);
            frame.text(
                FontKind::Ui,
                detail_size,
                x,
                ctx.basis.baseline(row, detail_size),
                line,
                ctx.theme.text_muted,
                area,
            );
            y += DETAIL_ROW;
        }
        top + block
    }
}

/// 列表尾部的计数，区分紧凑的条目计数和搜索结果胶囊。
#[derive(Clone, Copy)]
pub enum CountBadge {
    /// 侧栏条目。
    Compact,
    /// 搜索结果。
    Pill,
}

/// 已确定左右边界的一行。先排尾部内容，再截断标题。
#[derive(Clone, Copy)]
pub struct ListRow<'a> {
    ctx: UiCtx<'a>,
    bounds: Rect,
    clip: Rect,
}

impl<'a> ListRow<'a> {
    /// bounds 为可供文字和计数使用的区域，clip 是滚动视口。
    pub fn new(ctx: UiCtx<'a>, bounds: Rect, clip: Rect) -> Self {
        Self {
            ctx,
            bounds,
            clip: clip.intersect(bounds),
        }
    }

    /// 留给标签或附加信息的右边界。
    pub fn right(self) -> f32 {
        self.bounds.right()
    }

    /// 预留右侧附加内容的空间，同时限制文字的裁剪区域。
    pub fn ending_at(mut self, right: f32) -> Self {
        self.bounds.w = (right.min(self.right()) - self.bounds.x).max(0.);
        self.clip = self.clip.intersect(self.bounds);
        self
    }

    /// 绘制右端计数，返回可继续绘制的剩余区域。底色可为透明。
    pub fn badge(
        self,
        frame: &mut Frame<'_>,
        text: &str,
        style: CountBadge,
        fill: Color,
        ink: Color,
    ) -> Self {
        let r = self.bounds;
        let size = self.ctx.font_small;
        let w = frame.measure(FontKind::Ui, size, text);
        let width = (w + 10.).max(20.);
        // 宽度不足时保留标签，避免只露出计数的后几位。
        if width > r.w {
            return self;
        }
        let (h, radius) = match style {
            CountBadge::Compact => (18., (self.ctx.theme.row_radius - 1.).max(0.)),
            CountBadge::Pill => (16., 8.),
        };
        let rect = Rect::new(r.right() - width, r.y + (r.h - h) / 2., width, h);
        if fill.a > 0. {
            frame.rect_clipped(rect, fill, radius, self.clip);
        }
        let baseline = match style {
            CountBadge::Compact => self.ctx.basis.baseline(rect, size),
            CountBadge::Pill => self.ctx.basis.caps_baseline(rect, size, text),
        };
        frame.text(
            FontKind::Ui,
            size,
            rect.x + (width - w) / 2.,
            baseline,
            text,
            ink,
            self.clip,
        );
        self.ending_at(rect.x - 6.)
    }

    /// 绘制分组标题与可选的右对齐计数，返回标题末端以定位折叠箭头。
    pub fn heading(
        mut self,
        frame: &mut Frame<'_>,
        title: &str,
        size: f32,
        ink: Color,
        count: Option<(&str, Color)>,
    ) -> f32 {
        if let Some((count, muted)) = count {
            let small = self.ctx.font_small;
            let w = frame.measure(FontKind::Ui, small, count);
            if w > self.bounds.w {
                return self.text(frame, title, size, ink, Some(600)).0;
            }
            let x = self.bounds.right() - w;
            frame.text(
                FontKind::Ui,
                small,
                x,
                self.ctx.basis.baseline(self.bounds, small),
                count,
                muted,
                self.clip,
            );
            self = self.ending_at(x - 8.);
        }
        self.text(frame, title, size, ink, Some(600)).0
    }

    /// 一般行和当前大纲项使用同样的截断规则。返回是否需要完整名称提示。
    pub fn label(self, frame: &mut Frame<'_>, text: &str, ink: Color, emphasized: bool) -> bool {
        self.text(
            frame,
            text,
            self.ctx.font_size,
            ink,
            emphasized.then_some(500),
        )
        .1
    }

    /// 小字号的第二行使用与主标签相同的裁剪和省略规则。
    pub fn detail(self, frame: &mut Frame<'_>, text: &str, ink: Color) {
        self.text(frame, text, self.ctx.font_small, ink, None);
    }

    fn text(
        self,
        frame: &mut Frame<'_>,
        text: &str,
        size: f32,
        ink: Color,
        weight: Option<u16>,
    ) -> (f32, bool) {
        let r = self.bounds;
        if r.w <= 0. || self.clip.w <= 0. || self.clip.h <= 0. {
            return (r.x, !text.is_empty());
        }
        let faux = Faux {
            weight,
            ..Default::default()
        };
        let shown = crate::fit_text(text, r.w, true, |s| {
            frame.measure_faux(FontKind::Ui, faux, size, s)
        });
        let end = frame.text_faux(
            FontKind::Ui,
            faux,
            size,
            r.x,
            self.ctx.basis.baseline(r, size),
            &shown,
            ink,
            self.clip,
        );
        (end.min(r.right()), shown != text)
    }
}

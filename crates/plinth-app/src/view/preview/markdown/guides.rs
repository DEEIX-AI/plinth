//! 开发者模式的排版标尺。只采集指针或插入点所在块的可见项，不参与排版或命中。
mod readout;

use super::items::BlockDrawCtx;
use crate::ui::{FrameInput, InputModality};
use plinth_i18n::t;
use plinth_preview::markdown::{Block, Markdown};
use plinth_render::{Color, FontKind, Frame, Rect};
use plinth_typeset::Item;
use readout::{Info, px};

const BLUE: Color = Color::hex(0x197af3);
const SPACE: Color = Color::hex(0xe33967);
const INNER: Color = Color::hex(0x9161eb);

struct Run {
    bounds: Rect,
    baseline: f32,
    clip: Rect,
}

pub(super) struct BoxGuide {
    index: usize,
    bounds: Rect,
    clip: Rect,
    point: (f32, f32),
    runs: Vec<Run>,
    object: Option<Rect>,
    cell: Option<Rect>,
}

pub(super) struct Guides {
    point: (f32, f32),
    detail: bool,
    target: Option<BoxGuide>,
}

fn tag(block: &Block) -> &'static str {
    match block {
        Block::Heading(n, _) => {
            ["H1", "H2", "H3", "H4", "H5", "H6"][usize::from((*n).clamp(1, 6)) - 1]
        }
        Block::Paragraph(_) => "P",
        Block::Code { lang, .. } if lang == "mermaid" => "Mermaid",
        Block::Code { .. } => "pre",
        Block::Table(..) => "table",
        Block::List(Some(_), _) => "ol",
        Block::List(None, _) => "ul",
        Block::Quote(Some(_), _) => "alert",
        Block::Quote(None, _) => "quote",
        Block::Details { .. } => "details",
        Block::Footnote(..) => "note",
        Block::Rule(_) => "hr",
        Block::Math(..) => "math",
    }
}

fn outline(frame: &mut Frame<'_>, r: Rect, color: Color, clip: Rect) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    for edge in [
        Rect::new(r.x, r.y, r.w, 1.0),
        Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0),
        Rect::new(r.x, r.y, 1.0, r.h),
        Rect::new(r.right() - 1.0, r.y, 1.0, r.h),
    ] {
        frame.rect_clipped(edge, color, 0.0, clip);
    }
}

fn segment(mut start: f32, sizes: &[f32], target: f32) -> Option<(f32, f32)> {
    for &size in sizes {
        if (start..start + size).contains(&target) {
            return Some((start, size));
        }
        start += size;
    }
    None
}

impl Guides {
    pub(super) fn new(
        ctx: &BlockDrawCtx<'_>,
        input: FrameInput<'_, ()>,
        caret: Option<(f32, f32, f32)>,
        detail: bool,
    ) -> Option<Self> {
        // 与插入点共用组字、折行亲和性和动画偏移。鼠标移出时不回退到文首。
        let (x, y) = if input.modality == InputModality::Keyboard {
            let (x, y, h) = caret?;
            (
                ctx.left + x.min(ctx.key_width - 0.01),
                ctx.origin_y + ctx.laid.content_y(y) + h * 0.5,
            )
        } else {
            input.pointer?
        };
        if !ctx.area.contains(x, y) || !(ctx.left..ctx.left + ctx.key_width).contains(&x) {
            return None;
        }
        Some(Self {
            point: (x, y),
            detail,
            target: None,
        })
    }

    pub(super) fn block(
        &mut self,
        index: usize,
        bounds: Rect,
        clip: Rect,
    ) -> Option<&mut BoxGuide> {
        let (x, y) = self.point;
        if !bounds.contains(x, y) || !clip.contains(x, y) {
            return None;
        }
        Some(self.target.insert(BoxGuide {
            index,
            bounds,
            clip,
            point: self.point,
            runs: Vec::new(),
            object: None,
            cell: None,
        }))
    }

    pub(super) fn paint(
        self,
        frame: &mut Frame<'_>,
        ctx: &BlockDrawCtx<'_>,
        parsed: &Markdown,
        style: &plinth_theme::TypesetStyle,
    ) {
        let laid = ctx.laid;
        let body = laid.body_line.height();
        let y = self.point.1 - ctx.origin_y;
        // 空段既可能在块之间也可能在列表内，优先于下方的间隔和容器。
        if let Some(top) = laid
            .blank_row_tops(y..y + 0.1)
            .find(|&top| (top..top + body).contains(&y))
        {
            let r = Rect::new(ctx.left, ctx.origin_y + top, ctx.key_width, body);
            let mut info = Info::new(t!("markdown-guide-blank"), r, BLUE, body, self.detail);
            outline(frame, r, BLUE, ctx.area);
            info.line(frame, r, laid.body_line.above, ctx.area);
            info.draw(frame, ctx, self.point.1);
            return;
        }
        let Some(b) = self.target else {
            // 即使上一块刚滚出屏幕，仍能量到两块之间的留白。
            let (from, to) = match laid.block_at_y(y) {
                Some(i) => (
                    laid.top(i) + laid.block_at(i).map_or(0.0, |b| b.height),
                    laid.tops().get(i + 1).copied().unwrap_or(laid.height),
                ),
                None => (0.0, laid.tops().first().copied().unwrap_or(laid.height)),
            };
            if (from..to).contains(&y) {
                let r = Rect::new(ctx.left, ctx.origin_y + from, ctx.key_width, to - from);
                spacing(frame, r, ctx.area);
                Info::new(t!("markdown-guide-space"), r, SPACE, body, self.detail).draw(
                    frame,
                    ctx,
                    self.point.1,
                );
            }
            return;
        };
        let i = b.index;
        let Some(kind) = parsed.blocks.get(i) else {
            return;
        };
        let r = b.bounds;
        if matches!(kind, Block::List(..))
            && let Some(gap) = b.list_gap()
        {
            spacing(frame, gap, b.clip);
            Info::new(t!("markdown-guide-list-gap"), gap, SPACE, body, self.detail).draw(
                frame,
                ctx,
                self.point.1,
            );
            return;
        }

        let mut info = Info::new(tag(kind), r, BLUE, body, self.detail);
        if self.detail {
            // 外边距会折叠，实际间隔还可能包括可编辑空段和挂件。
            let start = laid.top(i);
            let before = i
                .checked_sub(1)
                .and_then(|p| laid.block_at(p).map(|prev| laid.top(p) + prev.height))
                .unwrap_or(0.0);
            let after = laid.tops().get(i + 1).copied().unwrap_or(laid.height);
            let gaps = ((start - before).max(0.0), (after - start - r.h).max(0.0));
            let (mt, mb) = plinth_typeset::themed_margins(
                kind,
                laid.key.base,
                laid.key.paragraph_gap,
                false,
                style,
            );
            info.pair(SPACE, t!("markdown-guide-gap"), gaps.0, gaps.1);
            info.pair(SPACE, t!("markdown-guide-margin"), mt, mb);
            for (top, height) in [(r.y - gaps.0, gaps.0), (r.bottom(), gaps.1)] {
                let gap = Rect::new(r.x, top, r.w, height);
                spacing(frame, gap, ctx.area);
                if height > 0.0 && r.h + (gaps.0 + gaps.1) * 0.5 >= 18.0 {
                    dimension(frame, gap, ctx.area, ctx.palette.editor_bg);
                }
            }
        }
        b.inspect(frame, &mut info);
        outline(
            frame,
            r,
            BLUE.alpha(if b.cell.is_some() { 0.42 } else { 0.9 }),
            b.clip,
        );
        info.draw(frame, ctx, self.point.1);
    }
}

impl BoxGuide {
    pub(super) fn item(&mut self, item: &Item, left: f32, top: f32, clip: Rect) {
        let screen = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
        match item.unwrapped() {
            Item::Text {
                x,
                baseline,
                span: Some(span),
                ..
            } => {
                let baseline = top + baseline;
                let bounds = Rect::new(
                    left + x,
                    baseline - span.line.above,
                    span.advances.iter().sum::<f32>().max(2.0),
                    span.line.height(),
                );
                self.runs.push(Run {
                    bounds,
                    baseline,
                    clip,
                });
            }
            Item::Table {
                rect, cols, rows, ..
            } => {
                let r = screen(rect);
                let (x, y) = self.point;
                if r.contains(x, y)
                    && clip.contains(x, y)
                    && let Some((x, w)) = segment(r.x, cols, x)
                    && let Some((y, h)) = segment(r.y, rows, y)
                {
                    self.cell = Some(Rect::new(x, y, w, h));
                }
            }
            Item::Image { rect, .. }
            | Item::RemoteImage { rect, .. }
            | Item::Check { rect, .. }
            | Item::Spot { rect, .. }
            | Item::Link { rect, .. }
            | Item::Action { rect, .. } => {
                let rect = screen(rect).intersect(clip);
                if rect.contains(self.point.0, self.point.1) {
                    self.object = Some(rect);
                }
            }
            _ => {}
        }
    }

    // 只量当前两行之间的空隙，不在所有列表项上重复标数。
    fn list_gap(&self) -> Option<Rect> {
        let y = self.point.1;
        let mut before = f32::NEG_INFINITY;
        let mut after = f32::INFINITY;
        for run in &self.runs {
            let r = run.bounds;
            if r.bottom() <= y {
                before = before.max(r.bottom());
            } else if r.y > y {
                after = after.min(r.y);
            } else {
                return None;
            }
        }
        (self.object.is_none()
            && self.cell.is_none()
            && before.is_finite()
            && after.is_finite()
            && after - before > 0.5)
            .then(|| Rect::new(self.bounds.x, before, self.bounds.w, after - before))
    }

    fn inspect(&self, frame: &mut Frame<'_>, info: &mut Info) {
        let bounds = self.cell.unwrap_or(self.bounds);
        let clip = self.clip.intersect(self.bounds);
        if self.cell.is_some() {
            outline(frame, bounds, BLUE, clip);
            info.metric(BLUE, t!("markdown-guide-row"), bounds.h);
        }
        let runs = self.runs.iter().filter(|run| {
            let l = run.bounds;
            self.cell.is_none()
                || (l.y >= bounds.y - 0.1
                    && l.bottom() <= bounds.bottom() + 0.1
                    && l.x >= bounds.x - 0.1
                    && l.x < bounds.right())
        });
        // 不能把裁剪掉的行误算成内部留白。
        if info.detail && bounds.y >= clip.y && bounds.bottom() <= clip.bottom() {
            let (top, bottom) = runs
                .clone()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), run| {
                    (a.min(run.bounds.y), b.max(run.bounds.bottom()))
                });
            if top.is_finite() {
                let above = (top - bounds.y).max(0.0);
                let below = (bounds.bottom() - bottom).max(0.0);
                info.pair(
                    INNER,
                    if self.cell.is_some() {
                        t!("markdown-guide-cell")
                    } else {
                        t!("markdown-guide-inner")
                    },
                    above,
                    below,
                );
                for (pos, h) in [(bounds.y, above), (bottom, below)] {
                    frame.rect_clipped(
                        Rect::new(bounds.x, pos, bounds.w, h),
                        INNER.alpha(0.12),
                        0.0,
                        clip,
                    );
                }
            }
        }
        let y = self.point.1;
        let distance = |run: &Run| (run.bounds.y - y).max(y - run.bounds.bottom()).max(0.0);
        if let Some(run) = runs
            .clone()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        {
            // 粗体、链接和高亮 token 都是碎片。只为当前视觉行绘制一个连续色带。
            let mut line = run.bounds;
            for other in runs.filter(|p| (p.bounds.y - line.y).abs() < 0.1) {
                let right = line.right().max(other.bounds.right());
                line.x = line.x.min(other.bounds.x);
                line.w = right - line.x;
            }
            info.line(
                frame,
                line,
                run.baseline - line.y,
                run.clip.intersect(bounds),
            );
            if info.detail {
                info.metric(BLUE, t!("markdown-guide-indent"), line.x - bounds.x);
            }
        }
        if info.detail
            && let Some(object) = self.object
        {
            outline(frame, object, INNER, clip);
        }
    }
}

// 在左页边就地标出两个相邻块之间的实际距离，避开拖动手柄和源码行号。
fn dimension(frame: &mut Frame<'_>, gap: Rect, area: Rect, paper: Color) {
    let x = gap.x - 58.0;
    let value = px(gap.h);
    let w = frame.measure(FontKind::Ui, 11.5, &value);
    if x - w - 14.0 < area.x + 22.0 || gap.y < area.y || gap.bottom() > area.bottom() {
        return;
    }
    let color = SPACE.readable(paper, 4.5);
    for y in [gap.y, gap.bottom()] {
        frame.rect_clipped(Rect::new(x - 3.0, y, 6.0, 1.0), SPACE, 0.0, area);
    }
    frame.rect_clipped(Rect::new(x, gap.y, 1.0, gap.h), SPACE, 0.0, area);
    frame.text(
        FontKind::Ui,
        11.5,
        x - 9.0 - w,
        gap.y + gap.h * 0.5 + 4.0,
        &value,
        color,
        area,
    );
}

fn spacing(frame: &mut Frame<'_>, r: Rect, clip: Rect) {
    if r.h > 0.0 {
        frame.rect_clipped(r, SPACE.alpha(0.11), 0.0, clip);
        frame.rect_clipped(Rect::new(r.x, r.y, 2.0, r.h), SPACE, 0.0, clip);
    }
}

//! 多段胶囊选择器（Segmented Control）与段槽背景组件。

use std::borrow::Cow;

use plinth_render::{Color, FontKind, Frame, Rect};

use super::Theme;
use super::traits::{Disableable, Sizable, Size, UiCtx, Widget};
use crate::layout::TextBasis;
use crate::node::{Node, TextAlign, custom_tinted, hstack, text};
use crate::wrap::truncate_end;

/// 声明式多段胶囊选择器 Builder（零 `hovered: Option<usize>` 参数）。
///
/// 未选中段自动通过容器的状态配色 实现背景和文字悬停联动。
pub struct Segmented<'a, A> {
    items: Vec<(Cow<'a, str>, A)>,
    active: usize,
    size: Size,
    disabled: bool,
}

impl<'a, A> Segmented<'a, A> {
    /// 根据固定切片标签与动作工厂创建分段选择器。
    pub fn new(labels: &[&'a str], active: usize, mut make_action: impl FnMut(usize) -> A) -> Self {
        let items = labels
            .iter()
            .enumerate()
            .map(|(i, &label)| (Cow::Borrowed(label), make_action(i)))
            .collect();
        Self {
            items,
            active,
            size: Size::Medium,
            disabled: false,
        }
    }

    /// 创建一个空分段选择器（配合 `.item(label, action)` 逐段追加）。
    pub fn empty(active: usize) -> Self {
        Self {
            items: Vec::new(),
            active,
            size: Size::Medium,
            disabled: false,
        }
    }

    /// 追加一个分段条目。
    pub fn item(mut self, label: impl Into<Cow<'a, str>>, action: A) -> Self {
        self.items.push((label.into(), action));
        self
    }

    /// 设置当前激活段的下标。
    pub fn active(mut self, active: usize) -> Self {
        self.active = active;
        self
    }
}

impl<A> Disableable for Segmented<'_, A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Sizable for Segmented<'_, A> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<'a, A> Widget<'a, A> for Segmented<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let h = self.size.control_height(theme);
        let font_size = match self.size {
            Size::Small => ctx.font_small,
            Size::Medium | Size::Large => ctx.font_size,
        };
        let track_tint = theme.controls.secondary.normal.background;
        let track_bg = Theme::over(theme.surface, track_tint);
        let (raised, edge) = theme.segment_colors(track_bg);
        let radius = theme.row_radius;
        let hover = theme.controls.ghost.hover;
        let focus_border = theme.border_focused;
        let ctx_basis = ctx.basis;

        let mut row = hstack()
            .h(h)
            .p(2.0)
            .gap(2.0)
            .bg(track_tint)
            .rounded(radius + 2.0)
            .items_center();

        for (i, (label, action)) in self.items.into_iter().enumerate() {
            let selected = i == self.active;
            let color = if self.disabled {
                theme.text_dim
            } else if selected {
                theme.text
            } else {
                theme.text_muted
            };
            let cell_label = label.into_owned();
            let cell = hstack()
                .flex_1()
                .min_w(0.0)
                .h_full()
                .px(4.0)
                .items_center()
                .justify_center()
                .rounded(radius)
                .overflow_hidden()
                .when(selected, |n| n.bg(raised).border(1.0, edge))
                .when(!self.disabled && !selected, |n| {
                    n.hover(|s| s.colors(hover))
                })
                .when(!self.disabled, |n| {
                    n.focus_visible(move |s| s.border(1.5, focus_border))
                        .hit(action)
                })
                .child(
                    custom_tinted((0.0, h - 4.0), color, move |frame, rect, clip, ink| {
                        let shown = truncate_end(cell_label.as_ref(), rect.w.max(0.0), |s| {
                            frame.measure(FontKind::Ui, font_size, s)
                        });
                        let w = frame.measure(FontKind::Ui, font_size, &shown);
                        let x = (rect.x + (rect.w - w).max(0.0) / 2.0).round();
                        let baseline = ctx_basis.baseline(rect, font_size);
                        frame.text(FontKind::Ui, font_size, x, baseline, &shown, ink, clip);
                    })
                    .flex_1()
                    .min_w(0.0)
                    .h_full(),
                );
            row = row.child(cell);
        }
        row
    }
}

/// 绘制分段控件底槽 `track` 与凸起当前段 `slot`；`under` 为底槽下面已存在的不透明背景色。
pub fn paint_segment_track(
    frame: &mut Frame<'_>,
    theme: &Theme,
    track: Rect,
    under: Color,
    slot: Option<Rect>,
    clip: Rect,
) {
    if track.w <= 0.0 || track.h <= 0.0 {
        return;
    }
    frame.rect_clipped(
        track,
        theme.controls.secondary.normal.background,
        theme.row_radius + 2.0,
        clip,
    );
    let Some(slot) = slot else {
        return;
    };
    // 先对齐滑块四条外边，再向内缩一个物理像素，避免分数缩放和滑动时两侧分别取整。
    let scale = frame.scale();
    let pixel = scale.recip();
    let snap = |v: f32| (v * scale).round() / scale;
    let (x, y) = (snap(slot.x), snap(slot.y));
    let slot = Rect::new(x, y, snap(slot.right()) - x, snap(slot.bottom()) - y);
    if slot.w <= 0.0 || slot.h <= 0.0 {
        return;
    }

    let radius = theme.row_radius;
    let track_bg = Theme::over(under, theme.controls.secondary.normal.background);
    let (raised, edge) = theme.segment_colors(track_bg);
    let shadow = Color::hex(0).alpha(if theme.dark { 0.12 } else { 0.04 });
    frame.within(clip.intersect(track), |frame| {
        let covered = frame.covered(slot, radius);
        frame.shadow(slot, radius, pixel, pixel, shadow, Some(covered));
    });
    frame.rect_clipped(slot, edge, radius, clip);
    frame.rect_clipped(
        slot.inset(pixel, pixel),
        raised,
        (radius - pixel).max(0.0),
        clip,
    );
}

/// 在 `track` 与各段矩形 `segs` 上绘制完整的胶囊分段控件（含动画滑块覆写、悬停高亮与截断居中标签）。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
pub fn paint_segmented(
    frame: &mut Frame<'_>,
    theme: &Theme,
    basis: TextBasis,
    track: Rect,
    segs: &[Rect],
    labels: &[&str],
    active: usize,
    hovered_idx: Option<usize>,
    slot_override: Option<Rect>,
    font_size: f32,
    clip: Rect,
) {
    if segs.is_empty() {
        return;
    }
    let slot = slot_override.or_else(|| segs.get(active).copied());
    paint_segment_track(frame, theme, track, theme.surface, slot, clip);

    for (i, (&label_text, &segment)) in labels.iter().zip(segs.iter()).enumerate() {
        let selected = i == active;
        let hovered = hovered_idx == Some(i);
        if hovered && !selected {
            frame.rect_clipped(
                segment,
                theme.controls.ghost.hover.background,
                theme.row_radius,
                clip,
            );
        }
        let color = if selected {
            theme.text
        } else if hovered {
            theme.controls.ghost.hover.foreground
        } else {
            theme.text_muted
        };
        let label = truncate_end(label_text, (segment.w - 8.0).max(0.0), |s| {
            frame.measure(FontKind::Ui, font_size, s)
        });
        let w = frame.measure(FontKind::Ui, font_size, &label);
        let x = (segment.x + (segment.w - w) / 2.0).round();
        let baseline = basis.baseline(segment, font_size);
        frame.text(FontKind::Ui, font_size, x, baseline, &label, color, clip);
    }
}

/// 构造声明式胶囊分段选择器，每段均带独立的点击命中标识。
pub fn segmented<'a, A>(
    theme: &Theme,
    font_size: f32,
    labels: &[&'a str],
    active: usize,
    hovered_idx: Option<usize>,
    mut make_action: impl FnMut(usize) -> A,
) -> Node<'a, A> {
    let track_tint = theme.controls.secondary.normal.background;
    let track_bg = Theme::over(theme.surface, track_tint);
    let (raised, edge) = theme.segment_colors(track_bg);
    let radius = theme.row_radius;

    let mut row = hstack()
        .h(theme.control_height)
        .p(2.0)
        .gap(2.0)
        .bg(track_tint)
        .rounded(radius + 2.0)
        .items_center();

    for (i, &label) in labels.iter().enumerate() {
        let selected = i == active;
        let hovered = hovered_idx == Some(i);
        let color = if selected {
            theme.text
        } else if hovered {
            theme.controls.ghost.hover.foreground
        } else {
            theme.text_muted
        };
        let mut cell = hstack()
            .flex_1()
            .h_full()
            .px(8.0)
            .items_center()
            .justify_center()
            .rounded(radius)
            .hit(make_action(i));
        if selected {
            cell = cell.bg(raised).border(1.0, edge);
        } else if hovered {
            cell = cell.bg(theme.controls.ghost.hover.background);
        }
        cell = cell.child(
            text(Cow::Borrowed(label))
                .text_size(font_size)
                .line_height(theme.control_height - 4.0)
                .color(color)
                .text_align(TextAlign::Center),
        );
        row = row.child(cell);
    }
    row
}

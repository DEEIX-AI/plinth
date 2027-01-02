//! 多段胶囊选择器（Segmented Control）与段槽背景组件。

use std::borrow::Cow;

use plinth_render::{Color, FontKind, Frame, Rect};

use plinth_theme::ColorPair;

use super::Theme;
use super::traits::{Disableable, Sizable, Size, UiCtx, Widget};
use crate::layout::TextBasis;
use crate::node::{Node, custom_tinted, hstack};
use crate::wrap::truncate_end;

fn track_radius(theme: &Theme) -> f32 {
    if theme.row_radius == 0.0 {
        0.0
    } else {
        theme.row_radius + 2.0
    }
}

/// 声明式多段胶囊选择器 Builder（零 `hovered: Option<usize>` 参数）。
///
/// 悬停只加深文字，选中底色在原位交叉淡化。
pub struct Segmented<'a, A> {
    items: Vec<(Cow<'a, str>, A, f32)>,
    active: usize,
    fade: Option<SegmentFade>,
    hovered: Option<usize>,
    size: Size,
    disabled: bool,
}

impl<'a, A> Segmented<'a, A> {
    /// 根据固定切片标签与动作工厂创建分段选择器。
    pub fn new(labels: &[&'a str], active: usize, mut make_action: impl FnMut(usize) -> A) -> Self {
        let items = labels
            .iter()
            .enumerate()
            .map(|(i, &label)| (Cow::Borrowed(label), make_action(i), 1.0))
            .collect();
        Self {
            items,
            active,
            fade: None,
            hovered: None,
            size: Size::Medium,
            disabled: false,
        }
    }

    /// 创建一个空分段选择器（配合 `.item(label, action)` 逐段追加）。
    pub fn empty(active: usize) -> Self {
        Self {
            items: Vec::new(),
            active,
            fade: None,
            hovered: None,
            size: Size::Medium,
            disabled: false,
        }
    }

    /// 追加一个分段条目。
    pub fn item(self, label: impl Into<Cow<'a, str>>, action: A) -> Self {
        self.weighted_item(label, action, 1.0)
    }

    /// 按给定权重分配剩余宽度，适合长短不同的本地化标签。
    pub fn weighted_item(mut self, label: impl Into<Cow<'a, str>>, action: A, weight: f32) -> Self {
        self.items.push((label.into(), action, weight.max(1.0)));
        self
    }

    /// 从上一项原地淡入当前项，不改变点击位置。
    pub fn fade(mut self, fade: Option<SegmentFade>) -> Self {
        self.fade = fade;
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
        let font_size = match self.size {
            Size::Small => ctx.font_small,
            Size::Medium | Size::Large => ctx.font_size,
        };
        self.node(theme, font_size, Some(ctx.basis))
    }
}

impl<'a, A> Segmented<'a, A> {
    fn node(self, theme: &Theme, font_size: f32, basis: Option<TextBasis>) -> Node<'a, A> {
        let h = self.size.control_height(theme);
        let style = SegmentStyle::new(theme, theme.surface);
        let mut row = hstack()
            .h(h)
            .p(0.5)
            .gap(0.)
            .bg(style.tint)
            .rounded(track_radius(theme))
            .items_center()
            .overflow_hidden();
        for (i, (label, action, weight)) in self.items.into_iter().enumerate() {
            let opacity = SegmentFade::opacity(self.fade, self.active, i);
            let ink = if self.disabled {
                theme.text_dim
            } else {
                style.ink(opacity, self.hovered == Some(i))
            };
            let cell = custom_tinted((0., h - 1.), ink, move |frame, r, clip, ink| {
                let slot = r.inset(1.5, 1.5);
                style.paint_slot(frame, slot, opacity, clip);
                let basis = basis.unwrap_or_else(|| {
                    let metrics = frame.metrics(FontKind::Ui, font_size);
                    TextBasis {
                        ui_size: font_size,
                        x_height: metrics.x_height,
                        cap_height: metrics.cap_height,
                    }
                });
                paint_label(frame, basis, slot, &label, font_size, ink, clip);
            })
            .flex_weight(weight)
            .min_w(0.)
            .h_full()
            .rounded(track_radius(theme))
            .when(!self.disabled, |n| {
                n.hover(|s| s.text_color(style.selected))
                    .active(|s| s.text_color(style.selected))
                    .focus_visible(|s| s.border(1.5, theme.border_focused))
                    .hit(action)
            });
            row = row.child(cell);
        }
        row
    }
}

/// 上一项和动画进度。宿主提供时钟，未启用动画时传 None。
#[derive(Debug, Clone, Copy)]
pub struct SegmentFade {
    /// 上一次选中的序号。
    pub from: usize,
    /// 从 0 到 1 的缓动进度。
    pub progress: f32,
}
impl SegmentFade {
    /// 只有起点和终点出现选中底色。
    pub fn opacity(fade: Option<Self>, active: usize, index: usize) -> f32 {
        let Some(fade) = fade.filter(|f| f.from != active) else {
            return if active == index { 1. } else { 0. };
        };
        let t = fade.progress.clamp(0., 1.);
        if active == index {
            t
        } else if index == fade.from {
            1. - t
        } else {
            0.
        }
    }
}

/// 文本、图标页签和声明式节点共用底槽与轻投影。
#[derive(Clone, Copy)]
pub struct SegmentStyle {
    tint: Color,
    raised: Color,
    edge: Color,
    shadow: Color,
    radius: f32,
    track_radius: f32,
    selected: Color,
    muted: Color,
}
impl SegmentStyle {
    /// under 是控件所在的不透明背景色。
    pub fn new(theme: &Theme, under: Color) -> Self {
        let tint = theme.controls.secondary.normal.background;
        let track = Theme::over(under, tint);
        let (raised, edge) = theme.segment_colors(track);
        Self {
            tint,
            raised,
            edge,
            shadow: Color::hex(0).alpha(if theme.dark { 0.26 } else { 0.16 }),
            radius: theme.row_radius,
            track_radius: track_radius(theme),
            selected: ColorPair::on(track, raised, theme.text).foreground,
            muted: ColorPair::on(track, Color::hex(0).alpha(0.), theme.text_muted).foreground,
        }
    }
    /// 悬停直接使用高对比度前景。
    pub fn ink(self, opacity: f32, hovered: bool) -> Color {
        if hovered || opacity >= 1. {
            self.selected
        } else if opacity <= 0. {
            self.muted
        } else {
            Theme::over(self.muted, self.selected.alpha(opacity))
        }
    }
    /// 绘制底槽。
    pub fn paint_track(self, frame: &mut Frame<'_>, track: Rect, clip: Rect) {
        frame.rect_clipped(track, self.tint, self.track_radius, clip);
    }
    /// 先对齐物理像素，再在淡入淡出期间保持位置和宽度固定。
    pub fn paint_slot(self, frame: &mut Frame<'_>, slot: Rect, opacity: f32, clip: Rect) {
        if opacity <= 0. || slot.w <= 0. || slot.h <= 0. {
            return;
        }
        let scale = frame.scale();
        let pixel = scale.recip();
        let snap = |v: f32| (v * scale).round() / scale;
        let (x, y) = (snap(slot.x), snap(slot.y));
        let slot = Rect::new(x, y, snap(slot.right()) - x, snap(slot.bottom()) - y);
        let radius = self.radius;
        frame.within(clip, |frame| {
            let covered = frame.covered(slot, radius);
            frame.shadow(
                slot,
                radius,
                2.5,
                1.,
                self.shadow.alpha(self.shadow.a * opacity),
                Some(covered),
            );
            // 淡化时只叠一次底色，避免描边与填充叠加导致中间帧闪白。
            if opacity >= 1. && slot.w > 2. * pixel && slot.h > 2. * pixel {
                frame.rect_clipped(slot, self.edge, radius, clip);
                frame.rect_clipped(
                    slot.inset(pixel, pixel),
                    self.raised,
                    (radius - pixel).max(0.),
                    clip,
                );
            } else {
                frame.rect_clipped(slot, self.raised.alpha(opacity), radius, clip);
            }
        });
    }
}

fn paint_label(
    frame: &mut Frame<'_>,
    basis: TextBasis,
    r: Rect,
    label: &str,
    size: f32,
    ink: Color,
    clip: Rect,
) {
    if label.is_empty() || r.w <= 0. {
        return;
    }
    let shown = truncate_end(label, (r.w - 8.).max(0.), |s| {
        frame.measure(FontKind::Ui, size, s)
    });
    let w = frame.measure(FontKind::Ui, size, &shown);
    let x = (r.x + (r.w - w) / 2.).round();
    frame.text(
        FontKind::Ui,
        size,
        x,
        basis.baseline(r, size),
        &shown,
        ink,
        clip.intersect(r),
    );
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
    let style = SegmentStyle::new(theme, under);
    style.paint_track(frame, track, clip);
    if let Some(slot) = slot {
        style.paint_slot(frame, slot, 1., clip.intersect(track));
    }
}

/// 在页面已经计算好的分区中绘制分段标签，命中测试仍使用同一组矩形。
pub struct SegmentLabels<'a> {
    /// 各页签的矩形。
    pub segments: &'a [Rect],
    /// 页签文字，图标页签可传空切片。
    pub labels: &'a [&'a str],
    /// 当前选中项。
    pub active: usize,
    /// 悬停项。
    pub hovered: Option<usize>,
    /// 上次选中项的淡出进度。
    pub fade: Option<SegmentFade>,
}
impl SegmentLabels<'_> {
    /// 使用辅助字号，匹配紧凑工具栏。
    pub fn paint(&self, frame: &mut Frame<'_>, ctx: UiCtx<'_>, track: Rect, clip: Rect) {
        let style = SegmentStyle::new(ctx.theme, ctx.theme.surface);
        style.paint_track(frame, track, clip);
        let clip = clip.intersect(track);
        for (i, &r) in self.segments.iter().enumerate() {
            let opacity = SegmentFade::opacity(self.fade, self.active, i);
            style.paint_slot(frame, r, opacity, clip);
            if let Some(label) = self.labels.get(i) {
                paint_label(
                    frame,
                    ctx.basis,
                    r,
                    label,
                    ctx.font_small,
                    style.ink(opacity, self.hovered == Some(i)),
                    clip,
                );
            }
        }
    }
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

    let style = SegmentStyle::new(theme, theme.surface);
    for (i, (&label, &r)) in labels.iter().zip(segs).enumerate() {
        paint_label(
            frame,
            basis,
            r,
            label,
            font_size,
            style.ink(if i == active { 1. } else { 0. }, hovered_idx == Some(i)),
            clip,
        );
    }
}

/// 构造声明式胶囊分段选择器，每段均带独立的点击命中标识。
pub fn segmented<'a, A>(
    theme: &Theme,
    font_size: f32,
    labels: &[&'a str],
    active: usize,
    hovered_idx: Option<usize>,
    make_action: impl FnMut(usize) -> A,
) -> Node<'a, A> {
    let mut control = Segmented::new(labels, active, make_action);
    control.hovered = hovered_idx;
    control.node(theme, font_size, None)
}

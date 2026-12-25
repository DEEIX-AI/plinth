//! 卡片底面、内嵌底面与圆角状态徽标组件。

use std::borrow::Cow;

use plinth_render::{Color, FontKind, Frame, Rect, rounded_outline};

use super::Theme;
use super::traits::{Elevation, Sizable, Size, UiCtx, Widget};
use crate::layout::TextBasis;
use crate::node::{Node, hstack, text, vstack};
use crate::wrap::truncate_end;

/// 徽标（Pill / Badge）色调分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    /// 中性辅助色（用于次要标签或信息计数）。
    Neutral,
    /// 强调色（用于推荐、当前状态或高亮提示）。
    Accent,
    /// 成功色（用于已完成或健康状态）。
    Success,
    /// 警告色（用于注意或待核实状态）。
    Warning,
    /// 危险 / 错误色（用于失败或破坏性标识）。
    Danger,
}

/// 声明式胶囊状态徽标 Builder。
pub struct Badge<'a> {
    label: Cow<'a, str>,
    tone: BadgeTone,
    size: Size,
    height: Option<f32>,
}

impl<'a> Badge<'a> {
    /// 创建一个胶囊徽标。
    pub fn new(label: impl Into<Cow<'a, str>>) -> Self {
        Self {
            label: label.into(),
            tone: BadgeTone::Neutral,
            size: Size::Medium,
            height: None,
        }
    }

    /// 设置徽标语义色调。
    pub fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }

    /// 覆盖徽标高度（逻辑像素）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }
}

impl Sizable for Badge<'_> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<'a, A> Widget<'a, A> for Badge<'a> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let height = self.height.unwrap_or(match self.size {
            Size::Small => 18.0,
            Size::Medium => 20.0,
            Size::Large => 24.0,
        });
        let font_size = match self.size {
            Size::Small => (ctx.font_small - 1.0).max(9.0),
            Size::Medium => ctx.font_small,
            Size::Large => ctx.font_size,
        };
        badge(ctx.theme, font_size, height, self.label, self.tone)
    }
}

/// 声明式快捷键键帽（`⌘P`、`↑↓`、`↵`）Builder。
pub struct Keycap<'a> {
    label: Cow<'a, str>,
    size: Size,
    height: Option<f32>,
    px: f32,
    radius: f32,
    bg: Option<Color>,
    text_color: Option<Color>,
    text_size: Option<f32>,
}

impl<'a> Keycap<'a> {
    /// 创建一个紧凑的键帽标签。
    pub fn new(label: impl Into<Cow<'a, str>>) -> Self {
        Self {
            label: label.into(),
            size: Size::Medium,
            height: None,
            px: 4.5,
            radius: 4.0,
            bg: None,
            text_color: None,
            text_size: None,
        }
    }

    /// 覆盖键帽高度（逻辑像素）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// 设置水平内边距（逻辑像素，默认 `4.5`）。
    pub fn px(mut self, px: f32) -> Self {
        self.px = px;
        self
    }

    /// 覆盖圆角半径（逻辑像素，默认 `4.0`）。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    /// 覆盖键帽填充底色。
    pub fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    /// 覆盖键帽文字前景色。
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self
    }

    /// 覆盖键帽文字字号（逻辑像素）。
    pub fn text_size(mut self, size: f32) -> Self {
        self.text_size = Some(size);
        self
    }
}

impl Sizable for Keycap<'_> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<'a, A> Widget<'a, A> for Keycap<'a> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let height = self.height.unwrap_or(match self.size {
            Size::Small => 17.0,
            Size::Medium => 18.0,
            Size::Large => 20.0,
        });
        let font_size = self.text_size.unwrap_or_else(|| match self.size {
            Size::Small => (ctx.font_small - 1.5).max(9.5),
            Size::Medium => (ctx.font_small - 1.0).max(10.0),
            Size::Large => ctx.font_small,
        });
        let bg = self
            .bg
            .unwrap_or(theme.controls.secondary.normal.background);
        let raw_fg = self.text_color.unwrap_or(theme.text_muted);
        let fg = plinth_theme::ColorPair::on(theme.surface, bg, raw_fg).foreground;
        hstack()
            .h(height)
            .min_w(height)
            .px(self.px)
            .items_center()
            .justify_center()
            .flex_shrink(0.0)
            .bg(bg)
            .rounded(self.radius)
            .child(
                text(self.label)
                    .text_size(font_size)
                    .line_height(height)
                    .color(fg)
                    .flex_shrink(0.0),
            )
    }
}

/// 直接在 `rect` 内绘制圆角快捷键键帽（供自管理几何视图复用）。
pub fn paint_keycap(
    frame: &mut Frame<'_>,
    theme: &Theme,
    basis: TextBasis,
    rect: Rect,
    label: &str,
    font_size: f32,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let bg = theme.controls.secondary.normal.background;
    frame.rect_clipped(rect, bg, 4.0, clip);
    let fg = plinth_theme::ColorPair::on(theme.surface, bg, theme.text_muted).foreground;
    let w = frame.measure(FontKind::Ui, font_size, label);
    let x = rect.x + ((rect.w - w) / 2.0).max(0.0);
    let baseline = basis.caps_baseline(rect, font_size, label);
    frame.text(FontKind::Ui, font_size, x, baseline, label, fg, clip);
}

/// 声明式通用卡片容器 Builder，支持视觉海拔（[`Elevation`]）、内边距与遮挡阻断。
pub struct Card<'a, A> {
    child: Node<'a, A>,
    elevation: Elevation,
    padding: Option<f32>,
    gap: Option<f32>,
    occlude: bool,
}

impl<'a, A> Card<'a, A> {
    /// 创建一个包纳 `child` 的卡片容器。
    pub fn new(child: Node<'a, A>) -> Self {
        Self {
            child,
            elevation: Elevation::Surface,
            padding: None,
            gap: None,
            occlude: false,
        }
    }

    /// 设置卡片表面海拔层级。
    pub fn elevation(mut self, elevation: Elevation) -> Self {
        self.elevation = elevation;
        self
    }

    /// 设置卡片统一四边内边距（逻辑像素）。
    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = Some(padding);
        self
    }

    /// 设置子项垂直间距（逻辑像素）。
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = Some(gap);
        self
    }

    /// 启用或关闭悬停遮挡拦截（`.occlude()`）。
    pub fn occlude(mut self, occlude: bool) -> Self {
        self.occlude = occlude;
        self
    }
}

impl<'a, A> Widget<'a, A> for Card<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        vstack()
            .bg(theme.elevation_bg(self.elevation))
            .rounded(theme.card_radius)
            .border(1.0, theme.surface_border)
            .when_some(self.padding, Node::p)
            .when_some(self.gap, Node::gap)
            .when(self.occlude, Node::occlude)
            .child(self.child)
    }
}

/// 在 `rect` 内绘制圆角分组卡片底面、1 像素发丝轮廓线与浅色底缘轻投影线。
pub fn paint_card_surface(frame: &mut Frame<'_>, theme: &Theme, rect: Rect, clip: Rect) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    if !theme.dark {
        let lift = Rect::new(rect.x + 2.0, rect.bottom(), (rect.w - 4.0).max(0.0), 1.0);
        frame.rect_clipped(lift, Color::hex(0x000000).alpha(0.025), 0.5, clip);
    }
    frame.rect_clipped(rect, theme.surface, theme.card_radius, clip);
    let outline = rounded_outline(rect.x, rect.y, rect.w, rect.h, theme.card_radius);
    frame.stroke(&outline, 1.0, theme.surface_border, clip);
}

/// 构造卡片底面装饰容器节点：按 [`Theme::surface`]、[`Theme::card_radius`] 与 [`Theme::surface_border`]
/// 绘制卡片外框并容纳 `child`。
pub fn card_surface<'a, A>(theme: &Theme, child: Node<'a, A>) -> Node<'a, A> {
    crate::node::vstack()
        .bg(theme.surface)
        .rounded(theme.card_radius)
        .border(1.0, theme.surface_border)
        .child(child)
}

/// 绘制卡片内部嵌入底面（如分组内的块级底槽与代码块轮廓）。
pub fn paint_inset_surface(
    frame: &mut Frame<'_>,
    theme: &Theme,
    rect: Rect,
    radius: f32,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    frame.rect_clipped(rect, theme.pill_bg(false), radius, clip);
    let outline = rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
    frame.stroke(&outline, 1.0, theme.surface_border, clip);
}

fn badge_colors(theme: &Theme, tone: BadgeTone) -> (Color, Option<Color>, Color) {
    let fg_on =
        |bg: Color, fg: Color| plinth_theme::ColorPair::on(theme.surface, bg, fg).foreground;
    match tone {
        BadgeTone::Neutral => {
            let bg = theme.controls.secondary.normal.background;
            (bg, None, fg_on(bg, theme.text_muted))
        }
        BadgeTone::Accent => {
            let bg = theme.accent.alpha(if theme.dark { 0.18 } else { 0.11 });
            (bg, None, fg_on(bg, theme.accent))
        }
        BadgeTone::Success => {
            let bg = theme.success.alpha(if theme.dark { 0.18 } else { 0.12 });
            (bg, None, fg_on(bg, theme.success))
        }
        BadgeTone::Warning => {
            let bg = theme.warning.alpha(if theme.dark { 0.18 } else { 0.12 });
            (bg, None, fg_on(bg, theme.warning))
        }
        BadgeTone::Danger => {
            let bg = theme.error.alpha(if theme.dark { 0.18 } else { 0.11 });
            (bg, None, fg_on(bg, theme.error))
        }
    }
}

/// 直接在 `rect` 内绘制胶囊形状的圆角徽标。
#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
pub fn paint_badge(
    frame: &mut Frame<'_>,
    theme: &Theme,
    basis: TextBasis,
    rect: Rect,
    label: &str,
    font_size: f32,
    tone: BadgeTone,
    clip: Rect,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let (bg, border, text_color) = badge_colors(theme, tone);
    let radius = rect.h / 2.0;
    frame.rect_clipped(rect, bg, radius, clip);
    if let Some(border) = border {
        let inset = rect.inset(0.5, 0.5);
        let outline = rounded_outline(inset.x, inset.y, inset.w, inset.h, (radius - 0.5).max(0.0));
        frame.stroke(&outline, 1.0, border, clip);
    }
    let max_text_w = (rect.w - 10.0).max(0.0);
    let shown: Cow<'_, str> = if frame.measure(FontKind::Ui, font_size, label) > rect.w - 4.0 {
        truncate_end(label, max_text_w, |s| {
            frame.measure(FontKind::Ui, font_size, s)
        })
    } else {
        Cow::Borrowed(label)
    };
    let w = frame.measure(FontKind::Ui, font_size, shown.as_ref());
    let x = rect.x + ((rect.w - w) / 2.0).max(0.0);
    let baseline = basis.baseline(rect, font_size);
    frame.text(
        FontKind::Ui,
        font_size,
        x,
        baseline,
        shown.as_ref(),
        text_color,
        clip,
    );
}

/// 构造声明式胶囊状态徽标节点。
pub fn badge<'a, A>(
    theme: &Theme,
    font_size: f32,
    height: f32,
    label: impl Into<Cow<'a, str>>,
    tone: BadgeTone,
) -> Node<'a, A> {
    let (bg, border, text_color) = badge_colors(theme, tone);
    let radius = height / 2.0;
    let label: Cow<'a, str> = label.into();
    hstack()
        .h(height)
        .min_w(0.0)
        .flex_shrink(0.0)
        .px(8.0)
        .items_center()
        .justify_center()
        .bg(bg)
        .rounded(radius)
        .overflow_hidden()
        .when(border.is_some(), |n| {
            n.border(1.0, border.unwrap_or(Color::hex(0)))
        })
        .child(
            text(label)
                .min_w(0.0)
                .truncate()
                .text_size(font_size)
                .line_height(height)
                .color(text_color),
        )
}

/// 构造圆角彩色标签徽章（Chip），常用于属性选项、状态标记和工具标签。
///
/// 内部文本超出可用宽度时自动裁剪，不会撑破所在行或遮挡右侧操作图标。
pub fn chip<'a, A>(
    label: impl Into<Cow<'a, str>>,
    fg: Color,
    bg: Color,
    size: f32,
    height: f32,
) -> Node<'a, A> {
    hstack()
        .h(height)
        .min_w(0.0)
        .flex_shrink(1.0)
        .px(7.0)
        .items_center()
        .bg(bg)
        .rounded((height * 0.22).round().clamp(4.0, 6.0))
        .overflow_hidden()
        .child(
            text(label)
                .min_w(0.0)
                .truncate()
                .text_size(size)
                .line_height(height)
                .color(fg),
        )
}

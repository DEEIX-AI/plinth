//! 浮层容器组件：带遮挡拦截与标准阴影描边的 [`Dialog`] 与 [`Popover`]。

use std::borrow::Cow;

use super::button::dialog_header;
use super::traits::{Elevation, UiCtx, Widget};
use crate::node::{Node, box_, divider, hstack, text, vstack};

impl<A> Node<'_, A> {
    /// 给已有布局应用浮层外观。是否拦截下层输入仍由容器决定。
    pub fn floating(self, theme: &super::Theme, radius: f32) -> Self {
        self.floating_on(theme, radius, Elevation::Elevated)
    }

    fn floating_on(self, theme: &super::Theme, radius: f32, elevation: Elevation) -> Self {
        let bg = theme.elevation_bg(elevation);
        let mut card = theme.card_frame();
        if bg.a >= 0.999 {
            card.border_base = bg;
        }
        self.bg(bg).rounded(radius).card_frame(card)
    }
}

/// 声明式模态对话框外壳 Builder：内置 [`Node::occlude`] 遮挡拦截、浮动卡片阴影、
/// 标准标题栏、正文插槽与可选底部操作栏。
pub struct Dialog<'a, A> {
    title: Cow<'a, str>,
    on_close: Option<A>,
    show_close: bool,
    width: f32,
    max_width: Option<f32>,
    radius: Option<f32>,
    body: Option<Node<'a, A>>,
    footer: Option<Node<'a, A>>,
}

impl<'a, A> Dialog<'a, A> {
    /// 创建一个带标题与关闭动作的模态对话框外壳（默认宽 `420.0`、圆角跟随 `theme.card_radius`）。
    pub fn new(title: impl Into<Cow<'a, str>>, on_close: A) -> Self {
        Self {
            title: title.into(),
            on_close: Some(on_close),
            show_close: true,
            width: 420.0,
            max_width: None,
            radius: None,
            body: None,
            footer: None,
        }
    }

    /// 设置对话框宽度（逻辑像素，默认 `420.0`）。
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// 设置最大宽度（逻辑像素）。
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    /// 覆盖卡片圆角半径（逻辑像素，默认跟随 `theme.card_radius`）。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    /// 控制是否在右上角显示关闭（×）按钮（默认显示）。
    pub fn close_button(mut self, show: bool) -> Self {
        self.show_close = show;
        self
    }

    /// 设置对话框主体内容节点。
    pub fn body(mut self, body: Node<'a, A>) -> Self {
        self.body = Some(body);
        self
    }

    /// 设置对话框底部操作栏节点（上方会自动插入分隔线）。
    pub fn footer(mut self, footer: Node<'a, A>) -> Self {
        self.footer = Some(footer);
        self
    }
}

impl<'a, A> Widget<'a, A> for Dialog<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let header_content = match (self.show_close, self.on_close) {
            (true, Some(action)) => dialog_header(theme, ctx.font_size, self.title, action),
            _ => hstack()
                .w_full()
                .h_full()
                .pl(theme.panel_pad)
                .pr(12.0)
                .items_center()
                .child(
                    text(self.title)
                        .min_w(0.0)
                        .text_size(ctx.font_size)
                        .color(theme.text),
                ),
        };

        vstack()
            .w(self.width)
            .when_some(self.max_width, Node::max_w)
            .floating(theme, self.radius.unwrap_or(theme.card_radius))
            .occlude()
            .child(box_().w_full().h(44.0).child(header_content))
            .when_some(self.body, |n, body| {
                n.child(divider(theme.divider)).child(body)
            })
            .when_some(self.footer, |n, footer| {
                n.child(divider(theme.divider))
                    .child(box_().w_full().h(48.0).px(theme.panel_pad).child(footer))
            })
    }
}

/// 声明式浮动弹出层卡片 Builder：自带 [`Node::occlude`] 遮挡阻断与浮动阴影，
/// 适合菜单、下拉选项、气泡提示等内容容器。
pub struct Popover<'a, A> {
    elevation: Elevation,
    width: Option<f32>,
    min_width: Option<f32>,
    max_width: Option<f32>,
    pad: f32,
    gap: f32,
    radius: Option<f32>,
    children: Vec<Node<'a, A>>,
}

impl<'a, A> Default for Popover<'a, A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, A> Popover<'a, A> {
    /// 创建一个默认采用 [`Elevation::Elevated`] 海拔层级的弹出层容器（默认外圆角按同心规则取 `row_radius + pad`）。
    pub fn new() -> Self {
        Self {
            elevation: Elevation::Elevated,
            width: None,
            min_width: None,
            max_width: None,
            pad: super::space::XS,
            gap: super::space::HAIRLINE,
            radius: None,
            children: Vec::new(),
        }
    }

    /// 设置弹出层表面海拔层级。
    pub fn elevation(mut self, elevation: Elevation) -> Self {
        self.elevation = elevation;
        self
    }

    /// 设置固定宽度（逻辑像素）。
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// 设置最小宽度（逻辑像素）。
    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = Some(width);
        self
    }

    /// 设置最大宽度（逻辑像素）。
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    /// 设置四边内边距（逻辑像素，默认 `4.0`）。
    pub fn p(mut self, pad: f32) -> Self {
        self.pad = pad;
        self
    }

    /// 设置子项垂直间距（逻辑像素，默认 `2.0`）。
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// 覆盖卡片圆角半径（逻辑像素，默认按同心规则取 `theme.row_radius + pad`）。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    /// 追加一个子节点。
    pub fn child(mut self, child: Node<'a, A>) -> Self {
        self.children.push(child);
        self
    }

    /// 批量追加一组子节点。
    pub fn children(mut self, children: impl IntoIterator<Item = Node<'a, A>>) -> Self {
        self.children.extend(children);
        self
    }
}

impl<'a, A> Widget<'a, A> for Popover<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let radius = self.radius.unwrap_or(theme.row_radius + self.pad);
        vstack()
            .p(self.pad)
            .gap(self.gap)
            .floating_on(theme, radius, self.elevation)
            .occlude()
            .when_some(self.width, Node::w)
            .when_some(self.min_width, Node::min_w)
            .when_some(self.max_width, Node::max_w)
            .children(self.children)
    }
}

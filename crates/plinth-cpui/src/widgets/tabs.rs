//! 标签页条目与水平标签栏组件（[`TabItem`]、[`TabBar`]）。

use std::borrow::Cow;

use plinth_render::Color;

use super::traits::{Disableable, Selectable, Sizable, Size, UiCtx, Widget};
use crate::node::{Node, divider, hstack, spacer, text, vstack};

/// 声明式单个标签页条目 Builder（零 `hovered: bool` 参数）。
///
/// 支持前导图标/修改标记、尾部关闭按钮、`.group(...)` 悬停揭露、选中态与禁用态。
pub struct TabItem<'a, A> {
    label: Cow<'a, str>,
    action: A,
    leading: Option<Node<'a, A>>,
    close: Option<Node<'a, A>>,
    group: Option<&'static str>,
    size: Size,
    selected: bool,
    disabled: bool,
    height: Option<f32>,
    min_width: Option<f32>,
    max_width: Option<f32>,
    px: f32,
    radius: Option<f32>,
}

impl<'a, A> TabItem<'a, A> {
    /// 创建一个默认标签页条目。
    pub fn new(label: impl Into<Cow<'a, str>>, action: A) -> Self {
        Self {
            label: label.into(),
            action,
            leading: None,
            close: None,
            group: None,
            size: Size::Medium,
            selected: false,
            disabled: false,
            height: None,
            min_width: None,
            max_width: None,
            px: 10.0,
            radius: None,
        }
    }

    /// 设置标题左侧前导节点（如文件图标）。
    pub fn leading(mut self, node: Node<'a, A>) -> Self {
        self.leading = Some(node);
        self
    }

    /// 设置标签右侧关闭或状态节点（可配合 `.visible_on_hover(group)` 实现悬停显现关闭叉号）。
    pub fn close(mut self, node: Node<'a, A>) -> Self {
        self.close = Some(node);
        self
    }

    /// 声明交互分组名，便于内部关闭按钮响应整个标签的悬停。
    pub fn group(mut self, group: &'static str) -> Self {
        self.group = Some(group);
        self
    }

    /// 覆盖标签高度（逻辑像素）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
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

    /// 设置水平内边距（逻辑像素，默认 `10.0`）。
    pub fn px(mut self, px: f32) -> Self {
        self.px = px;
        self
    }

    /// 覆盖圆角半径（逻辑像素）。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }
}

impl<A> Disableable for TabItem<'_, A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Sizable for TabItem<'_, A> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<A> Selectable for TabItem<'_, A> {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl<'a, A> Widget<'a, A> for TabItem<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let h = self
            .height
            .unwrap_or_else(|| self.size.control_height(theme));
        let font_size = self.size.font_size(ctx);
        let radius = self.radius.unwrap_or(theme.row_radius);
        let disabled = self.disabled;
        let selected = self.selected && !disabled;

        let colors = &theme.controls.tab;
        let rest = colors.resolve(selected, false);
        let text_color = if disabled {
            theme.text_dim
        } else {
            rest.foreground
        };
        hstack()
            .h(h)
            .min_w(self.min_width.unwrap_or(48.0))
            .when_some(self.max_width, Node::max_w)
            .px(self.px)
            .gap(6.0)
            .items_center()
            .rounded(radius)
            .overflow_hidden()
            .when(selected, |n| n.bg(rest.background))
            .when(!disabled, |n| {
                n.when_some(self.group, Node::group)
                    .when(!selected, |m| {
                        m.hover(move |s| s.colors(colors.hover))
                            .active(move |s| s.colors(theme.controls.ghost.pressed))
                    })
                    .focus_visible(|s| s.border(1.5, theme.border_focused))
                    .hit(self.action)
            })
            .child_opt(self.leading)
            .child(
                text(self.label)
                    .flex_1()
                    .min_w(0.0)
                    .truncate()
                    .text_size(font_size)
                    .line_height(h)
                    .color(text_color)
                    // 悬停和选中底色相近时，仍可通过字重识别当前标签。
                    .when(selected, |n| {
                        n.faux(plinth_render::Faux {
                            bold: false,
                            italic: false,
                            weight: Some(500),
                        })
                    }),
            )
            .child_opt(self.close)
    }
}

/// 水平标签栏容器 Builder：排布一组标签页、可选右侧操作区与底部分隔线。
pub struct TabBar<'a, A> {
    tabs: Vec<Node<'a, A>>,
    trailing: Option<Node<'a, A>>,
    height: f32,
    px: f32,
    gap: f32,
    bg: Option<Color>,
    bottom_border: bool,
}

impl<'a, A> Default for TabBar<'a, A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, A> TabBar<'a, A> {
    /// 创建一个空的水平标签栏（默认高度 `34.0`，带底部分隔线）。
    pub fn new() -> Self {
        Self {
            tabs: Vec::new(),
            trailing: None,
            height: 34.0,
            px: 8.0,
            gap: 4.0,
            bg: None,
            bottom_border: true,
        }
    }

    /// 追加单个标签节点。
    pub fn tab(mut self, tab: Node<'a, A>) -> Self {
        self.tabs.push(tab);
        self
    }

    /// 批量追加多个标签节点。
    pub fn tabs(mut self, tabs: impl IntoIterator<Item = Node<'a, A>>) -> Self {
        self.tabs.extend(tabs);
        self
    }

    /// 设置靠右停靠的尾部操作区（如新建标签、视图切换按钮组）。
    pub fn trailing(mut self, node: Node<'a, A>) -> Self {
        self.trailing = Some(node);
        self
    }

    /// 设置标签栏总高度（逻辑像素，默认 `34.0`）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// 设置水平内边距（逻辑像素，默认 `8.0`）。
    pub fn px(mut self, px: f32) -> Self {
        self.px = px;
        self
    }

    /// 设置标签之间的水平间距（逻辑像素，默认 `4.0`）。
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// 覆盖标签栏背景底色（默认使用表面底色 `theme.surface`）。
    pub fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    /// 控制是否绘制底部 1px 分隔线（默认开启）。
    pub fn bottom_border(mut self, show: bool) -> Self {
        self.bottom_border = show;
        self
    }
}

impl<'a, A> Widget<'a, A> for TabBar<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let bg = self.bg.unwrap_or(theme.surface);
        let strip = hstack()
            .w_full()
            .px(self.px)
            .gap(self.gap)
            .items_center()
            .overflow_hidden()
            .bg(bg)
            .children(self.tabs)
            .when_some(self.trailing, |n, tr| n.child(spacer()).child(tr));

        if self.bottom_border {
            vstack()
                .w_full()
                .h(self.height)
                .flex_shrink(0.0)
                .child(strip.flex_1().min_h(0.0))
                .child(divider(theme.divider))
        } else {
            strip.h(self.height).flex_shrink(0.0)
        }
    }
}

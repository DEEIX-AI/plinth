//! 可开关与带清除/展开槽位的声明式筛选胶囊组件（[`FilterPill`]）。

use std::borrow::Cow;

use super::traits::{Disableable, Selectable, Sizable, Size, UiCtx, Widget};
use crate::node::{Node, hstack, text};

const GROUP_NAME: &str = "filter-pill";

/// 声明式筛选胶囊 Builder（零 `hovered: bool` 参数）：
/// 支持激活高亮态（`selected` / `active`）、下拉展开提示态（`opened`）、
/// 前导图标与尾随动作插槽（如内嵌清除按钮）。
pub struct FilterPill<'a, A> {
    label: Cow<'a, str>,
    action: A,
    leading: Option<Node<'a, A>>,
    trailing: Option<Node<'a, A>>,
    size: Size,
    height: Option<f32>,
    max_width: Option<f32>,
    px: f32,
    gap: f32,
    radius: Option<f32>,
    text_size: Option<f32>,
    selected: bool,
    opened: bool,
    disabled: bool,
}

impl<'a, A> FilterPill<'a, A> {
    /// 创建一个可点击切换的筛选胶囊。
    pub fn new(label: impl Into<Cow<'a, str>>, action: A) -> Self {
        Self {
            label: label.into(),
            action,
            leading: None,
            trailing: None,
            size: Size::Medium,
            height: None,
            max_width: None,
            px: 10.0,
            gap: super::space::SM,
            radius: None,
            text_size: None,
            selected: false,
            opened: false,
            disabled: false,
        }
    }

    /// 设置前导节点（如图标或「Aa」前缀）。
    pub fn leading(mut self, node: Node<'a, A>) -> Self {
        self.leading = Some(node);
        self
    }

    /// 设置尾随节点（如展开箭头或内嵌清除按钮）。
    pub fn trailing(mut self, node: Node<'a, A>) -> Self {
        self.trailing = Some(node);
        self
    }

    /// 设置激活态（[`Selectable::selected`] 的语义别名）。
    pub fn active(self, active: bool) -> Self {
        self.selected(active)
    }

    /// 设置下拉展开态：未处于激活色时以轻量中性底色标记已打开状态。
    pub fn opened(mut self, opened: bool) -> Self {
        self.opened = opened;
        self
    }

    /// 覆盖胶囊高度（逻辑像素，默认 `26.0`）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// 设置胶囊最大宽度（逻辑像素）。
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    /// 设置水平内边距（逻辑像素，默认 `10.0`）。
    pub fn px(mut self, px: f32) -> Self {
        self.px = px;
        self
    }

    /// 设置前导、正文与尾随区之间的间距（逻辑像素，默认 `6.0`）。
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// 覆盖胶囊圆角半径（逻辑像素，默认 `height / 2.0`）。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    /// 覆盖文字字号（逻辑像素）。
    pub fn text_size(mut self, size: f32) -> Self {
        self.text_size = Some(size);
        self
    }
}

impl<A> Disableable for FilterPill<'_, A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Sizable for FilterPill<'_, A> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self.height = None;
        self
    }
}

impl<A> Selectable for FilterPill<'_, A> {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl<'a, A> Widget<'a, A> for FilterPill<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let h = self
            .height
            .unwrap_or_else(|| match self.size {
                Size::Small => (theme.control_height - 6.0).max(20.0),
                Size::Medium => (theme.control_height - 2.0).max(24.0),
                Size::Large => (theme.control_height + 2.0).max(28.0),
            })
            .max(16.0);
        let radius = self.radius.unwrap_or(h * 0.5);
        let font_size = self.text_size.unwrap_or(match self.size {
            Size::Small => (ctx.font_small - 1.0).max(9.0),
            Size::Medium | Size::Large => ctx.font_small,
        });
        let disabled = self.disabled;
        let active = self.selected && !disabled;
        let opened = self.opened && !active && !disabled;

        let states = if active {
            &theme.controls.toggle
        } else {
            &theme.controls.secondary
        };
        let rest = states.resolve(!disabled, opened, false);
        let rest_text = if disabled || active || opened {
            rest.foreground
        } else {
            theme.text_muted
        };
        let label_node = text(self.label)
            .min_w(0.0)
            .truncate()
            .text_size(font_size)
            .line_height(h)
            .color(rest_text);

        hstack()
            .h(h)
            .when_some(self.max_width, Node::max_w)
            .px(self.px)
            .gap(self.gap)
            .items_center()
            .flex_shrink(0.0)
            .rounded(radius)
            .overflow_hidden()
            .bg(rest.background)
            .when(!disabled, |n| {
                n.group(GROUP_NAME)
                    .hover(|s| s.colors(states.hover))
                    .active(|s| s.colors(states.pressed))
                    .focus_visible(|s| s.border(1.5, theme.border_focused))
                    .hit(self.action)
            })
            .child_opt(self.leading)
            .child(label_node)
            .child_opt(self.trailing)
    }
}

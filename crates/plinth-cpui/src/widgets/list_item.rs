//! 通用交互列表行组件（[`ListItem`]）：支持前导图标、主/副标题、尾随动作插槽与悬停分组联动。

use std::borrow::Cow;

use plinth_render::Color;

use super::traits::{Disableable, Selectable, Sizable, Size, UiCtx, Widget};
use crate::node::{Node, hstack, text, vstack};

/// 声明式可交互列表行 Builder（零 `hovered: bool` 参数）。
///
/// 通过 `.group(name)` 可与尾随子节点的 `.visible_on_hover(name)` / `.group_hover(name, ...)`
/// 联动；禁用态自动屏蔽悬停、焦点环、组悬停揭露与点击命中。
pub struct ListItem<'a, A> {
    label: Cow<'a, str>,
    subtitle: Option<Cow<'a, str>>,
    leading: Option<Node<'a, A>>,
    trailing: Option<Node<'a, A>>,
    action: A,
    size: Size,
    height: Option<f32>,
    px: f32,
    gap: f32,
    radius: Option<f32>,
    group: Option<&'static str>,
    selected: bool,
    disabled: bool,
    hover_bg: Option<Color>,
    selected_bg: Option<Color>,
    text_color: Option<Color>,
}

impl<'a, A> ListItem<'a, A> {
    /// 创建一个带主标签与点击动作的列表行。
    pub fn new(label: impl Into<Cow<'a, str>>, action: A) -> Self {
        Self {
            label: label.into(),
            subtitle: None,
            leading: None,
            trailing: None,
            action,
            size: Size::Medium,
            height: None,
            px: 10.0,
            gap: 8.0,
            radius: None,
            group: None,
            selected: false,
            disabled: false,
            hover_bg: None,
            selected_bg: None,
            text_color: None,
        }
    }

    /// 设置主标签下方的弱化副标题。
    pub fn subtitle(mut self, subtitle: impl Into<Cow<'a, str>>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// 设置行首前导节点（如图标、圆点或复选标记）。
    pub fn leading(mut self, node: Node<'a, A>) -> Self {
        self.leading = Some(node);
        self
    }

    /// 设置行尾动作或徽标节点（可结合 `.visible_on_hover(group)` 实现悬停显现按钮）。
    pub fn trailing(mut self, node: Node<'a, A>) -> Self {
        self.trailing = Some(node);
        self
    }

    /// 覆盖行高（逻辑像素）。
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// 设置水平内边距（逻辑像素，默认 `10.0`）。
    pub fn px(mut self, px: f32) -> Self {
        self.px = px;
        self
    }

    /// 设置前导、正文与尾随区之间的间距（逻辑像素，默认 `8.0`）。
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// 覆盖圆角半径（逻辑像素）。
    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = Some(radius);
        self
    }

    /// 声明列表行悬停分组名，供子节点使用 `.group_hover(group, ...)` 或 `.visible_on_hover(group)`。
    pub fn group(mut self, group: &'static str) -> Self {
        self.group = Some(group);
        self
    }

    /// 覆盖悬停态背景色。
    pub fn hover_bg(mut self, color: Color) -> Self {
        self.hover_bg = Some(color);
        self
    }

    /// 覆盖选中态背景色。
    pub fn selected_bg(mut self, color: Color) -> Self {
        self.selected_bg = Some(color);
        self
    }

    /// 覆盖主标签文字颜色（启用态生效）。
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self
    }
}

impl<A> Disableable for ListItem<'_, A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Sizable for ListItem<'_, A> {
    fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }
}

impl<A> Selectable for ListItem<'_, A> {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl<'a, A> Widget<'a, A> for ListItem<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let base_h = self.size.control_height(theme);
        let h = self.height.unwrap_or_else(|| {
            if self.subtitle.is_some() {
                (base_h + ctx.font_small + 6.0).max(40.0)
            } else {
                base_h
            }
        });
        let font_size = self.size.font_size(ctx);
        let radius = self.radius.unwrap_or(theme.row_radius);
        let disabled = self.disabled;
        let selected = self.selected && !disabled;

        let selected_bg = self.selected_bg.unwrap_or(theme.selected_inactive);
        let rest_bg = selected.then_some(selected_bg);
        let states = &theme.controls.ghost;
        let hover_bg = self.hover_bg.unwrap_or(if selected {
            selected_bg
        } else {
            states.hover.background
        });
        let hover = if let Some(custom_fg) = self.text_color {
            plinth_theme::ColorPair::on(theme.surface, hover_bg, custom_fg)
        } else if let Some(bg) = self.hover_bg {
            plinth_theme::ColorPair::on(theme.surface, bg, states.hover.foreground)
        } else if selected {
            plinth_theme::ColorPair::on(theme.surface, selected_bg, theme.text)
        } else {
            states.hover
        };
        let pressed = if let Some(custom_fg) = self.text_color {
            plinth_theme::ColorPair::on(theme.surface, states.pressed.background, custom_fg)
        } else {
            states.pressed
        };
        let title_color = if disabled {
            theme.text_dim
        } else {
            self.text_color.unwrap_or(theme.text)
        };
        let subtitle_color = if disabled {
            theme.text_dim
        } else {
            theme.text_muted
        };

        let content = match self.subtitle {
            Some(sub) => vstack()
                .flex_1()
                .min_w(0.0)
                .justify_center()
                .gap(1.0)
                .overflow_hidden()
                .child(
                    text(self.label)
                        .min_w(0.0)
                        .truncate()
                        .text_size(font_size)
                        .line_height(font_size + 4.0)
                        .color(title_color),
                )
                .child(
                    text(sub)
                        .min_w(0.0)
                        .truncate()
                        .text_size(ctx.font_small)
                        .line_height(ctx.font_small + 3.0)
                        .color(subtitle_color),
                ),
            None => text(self.label)
                .flex_1()
                .min_w(0.0)
                .truncate()
                .text_size(font_size)
                .line_height(h)
                .color(title_color),
        };

        hstack()
            .w_full()
            .h(h)
            .px(self.px)
            .gap(self.gap)
            .items_center()
            .flex_shrink(0.0)
            .rounded(radius)
            .overflow_hidden()
            .when_some(rest_bg, Node::bg)
            .when(!disabled, |n| {
                n.when_some(self.group, Node::group)
                    .hover(|s| s.colors(hover))
                    .active(|s| s.colors(pressed))
                    .focus_visible(|s| s.border(1.5, theme.border_focused))
                    .hit(self.action)
            })
            .child_opt(self.leading)
            .child(content)
            .child_opt(self.trailing)
    }
}

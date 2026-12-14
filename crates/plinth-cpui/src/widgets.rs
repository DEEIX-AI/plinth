//! 声明式与直接绘制双层通用组件库：按钮、卡片/徽标、勾选框、开关、分段控件、下拉选择、
//! 数值步进器、搜索框及输入框槽位。
//!
//! 全部控件仅依赖注入的语义化 [`Theme`] 与底层 `plinth_render`，不内置具体主题色，也不依赖宿主
//! 图标表；既有声明式 [`Node`] 构建器（供 CPUI 布局树使用），也提供 [`paint_button`]、
//! [`paint_switch`] 等直接绘制原语（供已自行布局的命令式视图无缝复用）。
//!
//! # 示例
//!
//! ```
//! use plinth_cpui::widgets::{ButtonKind, Theme, action_button};
//! use plinth_cpui::{TextBasis, render};
//! use plinth_render::{Color, FontKind, Rect, Renderer};
//!
//! let theme = Theme::default_light();
//!
//! let mut renderer = Renderer::offscreen(200.0, 60.0, 1.0, Color::hex(0xffffff), None, None)
//!     .expect("offscreen renderer initializes");
//! let m = renderer.metrics(FontKind::Ui, 13.0);
//! let basis = TextBasis { ui_size: 13.0, x_height: m.x_height, cap_height: m.cap_height };
//! let mut hits = plinth_cpui::HitMap::new();
//! renderer.draw(|frame| {
//!     let btn = action_button(&theme, 13.0, "保存", ButtonKind::Primary, "save");
//!     hits = render(frame, basis, Rect::new(0.0, 0.0, 200.0, 60.0), btn);
//! });
//! assert!(hits.rect_of(&"save").is_some());
//! ```

mod button;
mod filter_pill;
mod list_item;
mod overlay;
mod search;
mod segmented;
mod select;
mod stepper;
mod surface;
mod switch;
mod tabs;
mod traits;

use std::borrow::Cow;

use plinth_render::{Color, Frame, Rect, Stroke, rounded_outline};

use crate::node::{Node, custom, custom_measured, hstack, text};

pub use button::{
    Button, ButtonKind, ButtonSpec, IconButton, action_button, action_button_with, dialog_footer,
    dialog_header, paint_button,
};
pub use filter_pill::FilterPill;
pub use list_item::ListItem;
pub use overlay::{Dialog, Popover};
pub use search::{SearchBox, SearchChromeState, paint_search_chrome, search_box};
pub use segmented::{Segmented, paint_segment_track, paint_segmented, segmented};
pub use select::{Select, SelectState, paint_select, select};
pub use stepper::{Stepper, StepperParts, StepperState, paint_stepper_chrome, stepper};
pub use surface::{
    Badge, BadgeTone, Card, Keycap, badge, card_surface, chip, paint_badge, paint_card_surface,
    paint_inset_surface, paint_keycap,
};
pub use switch::{Switch, SwitchState, paint_switch, switch, switch_row};
pub use tabs::{TabBar, TabItem};
pub use traits::{
    ButtonVariant, ButtonVariants, Disableable, Elevation, FluentBuilder, Selectable, Sizable,
    Size, UiCtx, Widget,
};

/// 关闭记号描边宽度（逻辑像素）。
const ICON_STROKE: f32 = 1.25;
/// 勾选记号描边宽度（逻辑像素）。
const CHECK_MARK_STROKE: f32 = 1.5;

/// CPUI 组件层所需的语义化视觉设计变量（由宿主应用按当前主题注入）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// 当前是否为深色外观。
    pub dark: bool,
    /// 正文文字色。
    pub text: Color,
    /// 次要弱化文字色（用于图标与辅助标签）。
    pub text_muted: Color,
    /// 禁用文字与未勾选边框色。
    pub text_dim: Color,
    /// 强调色（用于勾选框实底、聚焦环等）。
    pub accent: Color,
    /// 主操作按钮与开启态开关实底强调色。
    pub accent_fill: Color,
    /// 强调色实底上的高对比度文字与勾选记号色。
    pub text_on_accent: Color,
    /// 错误与危险操作文字色。
    pub error: Color,
    /// 成功状态文字与徽标前景色。
    pub success: Color,
    /// 普通按钮底色与悬停背景色。
    pub hover: Color,
    /// 普通按钮悬停态背景色。
    pub selected_inactive: Color,
    /// 卡片与浮动容器底色。
    pub surface: Color,
    /// 顶层浮层卡片与弹窗底色（Elevated 海拔层级）。
    pub surface_elevated: Color,
    /// 卡片与输入框外框的 1 像素轮廓线颜色。
    pub surface_border: Color,
    /// 卡片内部行分隔线颜色。
    pub divider: Color,
    /// 中性交互控件静态底色（`element_background`）。
    pub element_bg: Color,
    /// 中性交互控件悬停底色（`element_hover`）。
    pub element_hover: Color,
    /// 中性交互控件激活 / 展开底色（`element_active`）。
    pub element_active: Color,
    /// 幽灵按钮 / 透明行悬停底色。
    pub ghost_hover: Color,
    /// 幽灵按钮 / 透明行激活底色。
    pub ghost_active: Color,
    /// 键盘焦点环与聚焦输入框描边色。
    pub border_focused: Color,
    /// 警告与注意态提示色。
    pub warning: Color,
    /// 关闭态开关底槽色。
    pub switch_off: Color,
    /// 开关圆形滑块色。
    pub switch_knob: Color,
    /// 标准操作控件与按钮高度（逻辑像素）。
    pub control_height: f32,
    /// 标准正方形图标按钮边长（逻辑像素）。
    pub icon_button_size: f32,
    /// 对话框底部标准操作按钮最小/固定宽度（逻辑像素）。
    pub dialog_button_width: f32,
    /// 行与按钮圆角半径（逻辑像素）。
    pub row_radius: f32,
    /// 分组卡片圆角半径（逻辑像素）。
    pub card_radius: f32,
    /// 对话框与面板标准水平内边距（逻辑像素）。
    pub panel_pad: f32,
}

impl Theme {
    /// 返回内置浅色默认语义主题（便于离屏示例、文档示例与单元测试复用）。
    pub fn default_light() -> Self {
        Self {
            dark: false,
            text: Color::hex(0x1e1e1e),
            text_muted: Color::hex(0x666666),
            text_dim: Color::hex(0x999999),
            accent: Color::hex(0x2563eb),
            accent_fill: Color::hex(0x2563eb),
            text_on_accent: Color::hex(0xffffff),
            error: Color::hex(0xdc2626),
            success: Color::hex(0x16a34a),
            hover: Color::hex(0xe5e7eb),
            selected_inactive: Color::hex(0xd1d5db),
            surface: Color::hex(0xffffff),
            surface_elevated: Color::hex(0xffffff),
            surface_border: Color::hex(0x000000).alpha(0.068),
            divider: Color::hex(0x000000).alpha(0.055),
            element_bg: Color::hex(0x000000).alpha(0.048),
            element_hover: Color::hex(0x000000).alpha(0.082),
            element_active: Color::hex(0x000000).alpha(0.105),
            ghost_hover: Color::hex(0xe5e7eb),
            ghost_active: Color::hex(0xd1d5db),
            border_focused: Color::hex(0x2563eb),
            warning: Color::hex(0xd97706),
            switch_off: Color::hex(0xd4d4d8),
            switch_knob: Color::hex(0xffffff),
            control_height: 28.0,
            icon_button_size: 28.0,
            dialog_button_width: 84.0,
            row_radius: 6.0,
            card_radius: 10.0,
            panel_pad: 20.0,
        }
    }

    /// 返回内置深色默认语义主题。
    pub fn default_dark() -> Self {
        Self {
            dark: true,
            text: Color::hex(0xf4f4f5),
            text_muted: Color::hex(0xa1a1aa),
            text_dim: Color::hex(0x71717a),
            accent: Color::hex(0x3b82f6),
            accent_fill: Color::hex(0x2563eb),
            text_on_accent: Color::hex(0xffffff),
            error: Color::hex(0xef4444),
            success: Color::hex(0x22c55e),
            hover: Color::hex(0x27272a),
            selected_inactive: Color::hex(0x3f3f46),
            surface: Color::hex(0x222226),
            surface_elevated: Color::hex(0x27272c),
            surface_border: Color::hex(0xffffff).alpha(0.085),
            divider: Color::hex(0xffffff).alpha(0.06),
            element_bg: Color::hex(0xffffff).alpha(0.072),
            element_hover: Color::hex(0xffffff).alpha(0.115),
            element_active: Color::hex(0xffffff).alpha(0.145),
            ghost_hover: Color::hex(0x27272a),
            ghost_active: Color::hex(0x3f3f46),
            border_focused: Color::hex(0x3b82f6),
            warning: Color::hex(0xf59e0b),
            switch_off: Color::hex(0x3f3f46),
            switch_knob: Color::hex(0xf4f4f5),
            control_height: 28.0,
            icon_button_size: 28.0,
            dialog_button_width: 84.0,
            row_radius: 6.0,
            card_radius: 10.0,
            panel_pad: 20.0,
        }
    }

    /// 返回给定 [`Elevation`] 层级对应的不透明表面底色。
    pub fn elevation_bg(&self, level: Elevation) -> Color {
        match level {
            Elevation::Base => self.element_bg,
            Elevation::Surface => self.surface,
            Elevation::Elevated => self.surface_elevated,
        }
    }

    /// 返回中性交互元件在给定状态下的填充色（`active` 优先于 `hovered`）。
    pub fn element_fill(&self, hovered: bool, active: bool) -> Color {
        if active {
            self.element_active
        } else if hovered {
            self.element_hover
        } else {
            self.element_bg
        }
    }

    /// 返回幽灵 / 透明控件在交互态下的填充色。
    pub fn ghost_fill(&self, hovered: bool, active: bool) -> Color {
        if active {
            self.ghost_active
        } else if hovered {
            self.ghost_hover
        } else {
            Color::hex(0x000000).alpha(0.0)
        }
    }

    /// 按 Porter-Duff source-over 规则将前景 `fg` 混合到背景 `bg` 之上（同时兼容不透明与半透明 `bg`）。
    pub fn over(bg: Color, fg: Color) -> Color {
        let out_a = fg.a + bg.a * (1.0 - fg.a);
        if out_a <= 1e-6 {
            return Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            };
        }
        let bg_weight = bg.a * (1.0 - fg.a);
        Color {
            r: (fg.r * fg.a + bg.r * bg_weight) / out_a,
            g: (fg.g * fg.a + bg.g * bg_weight) / out_a,
            b: (fg.b * fg.a + bg.b * bg_weight) / out_a,
            a: out_a.clamp(0.0, 1.0),
        }
    }

    /// 标准独立控件（下拉选择器、步进器、输入框、按钮）圆角半径。
    pub fn control_radius(&self) -> f32 {
        self.row_radius + 1.0
    }

    /// 返回无边框柔和控件底色（支持常驻与悬停态）。
    pub fn pill_bg(&self, hovered: bool) -> Color {
        if self.dark {
            Color::hex(0xFFFFFF).alpha(if hovered { 0.115 } else { 0.072 })
        } else {
            Color::hex(0x000000).alpha(if hovered { 0.082 } else { 0.048 })
        }
    }

    /// 返回菜单展开或触发器激活态的柔和加深底色。
    pub fn pill_bg_active(&self) -> Color {
        if self.dark {
            Color::hex(0xFFFFFF).alpha(0.145)
        } else {
            Color::hex(0x000000).alpha(0.105)
        }
    }

    /// 返回主键、标题栏与激活项的温和稳定文字色。
    pub fn title_color(&self) -> Color {
        if self.dark {
            Self::over(self.text, Color::hex(0xFFFFFF).alpha(0.16))
        } else {
            Self::over(self.text, Color::hex(0x000000).alpha(0.25))
        }
    }

    /// 返回柔和弱化提示、箭头与分组小标题颜色。
    pub fn muted_heading_color(&self) -> Color {
        if self.dark {
            Color::hex(0xFFFFFF).alpha(0.48)
        } else {
            Color::hex(0x000000).alpha(0.44)
        }
    }

    /// 返回区域边界或激活输入框的发丝细线颜色。
    pub fn hairline(&self) -> Color {
        if self.dark {
            Color::hex(0xFFFFFF).alpha(0.08)
        } else {
            Color::hex(0x000000).alpha(0.075)
        }
    }

    /// 标准浮动卡片与弹出层外框参数（柔和阴影、不透明衬底与 1px 细边）。
    pub fn card_frame(&self) -> crate::node::CardFrame {
        crate::node::CardFrame {
            shadow: Color::hex(0x000000).alpha(if self.dark { 0.42 } else { 0.16 }),
            border_base: self.surface_elevated,
            border: self.surface_border,
        }
    }

    /// 根据底槽不透明底色 `track` 计算分段控件凸起滑块的（底色, 细边）。
    pub fn segment_colors(&self, track: Color) -> (Color, Color) {
        let white = Color::hex(0xFFFFFF);
        if self.dark {
            let raised = Self::over(track, white.alpha(0.09));
            (raised, Self::over(track, white.alpha(0.14)))
        } else {
            (white, Self::over(track, Color::hex(0x000000).alpha(0.08)))
        }
    }
}

/// 绘制居中关闭叉号图标（×），`size` 为叉的边长（逻辑像素）。
pub(crate) fn draw_close_mark(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    size: f32,
    color: Color,
    clip: Rect,
) {
    let h = size / 2.0;
    let lines = [
        Stroke::Line(cx - h, cy - h, cx + h, cy + h),
        Stroke::Line(cx - h, cy + h, cx + h, cy - h),
    ];
    frame.stroke(&lines, ICON_STROKE, color, clip);
}

/// 绘制 12×12 圆角勾选框（勾选态铺强调色并绘制对勾，未勾选态绘制 1px 细框）。
fn draw_checkbox_mark(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    checked: bool,
    accent: Color,
    border: Color,
    on_accent: Color,
    clip: Rect,
) {
    let size = 12.0;
    let rect = Rect::new(
        (cx - size / 2.0).round(),
        (cy - size / 2.0).round(),
        size,
        size,
    );
    if checked {
        frame.rect_clipped(rect, accent, 3.0, clip);
        let (x, y) = (rect.x, rect.y);
        let mark = [
            Stroke::Line(x + 3.0, y + 6.2, x + 5.2, y + 8.4),
            Stroke::Line(x + 5.2, y + 8.4, x + 9.2, y + 3.8),
        ];
        frame.stroke(&mark, CHECK_MARK_STROKE, on_accent, clip);
    } else {
        let outline = rounded_outline(rect.x + 0.5, rect.y + 0.5, rect.w - 1.0, rect.h - 1.0, 3.0);
        frame.stroke(&outline, 1.0, border, clip);
    }
}

/// 声明式复选框 Builder：支持启用/禁用、选中态与零外部 `hovered` 交互。
pub struct Checkbox<'a, A> {
    label: Cow<'a, str>,
    checked: bool,
    disabled: bool,
    action: A,
}

impl<'a, A> Checkbox<'a, A> {
    /// 创建一个复选框控件。
    pub fn new(label: impl Into<Cow<'a, str>>, checked: bool, action: A) -> Self {
        Self {
            label: label.into(),
            checked,
            disabled: false,
            action,
        }
    }
}

impl<A> Disableable for Checkbox<'_, A> {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl<A> Selectable for Checkbox<'_, A> {
    fn selected(mut self, selected: bool) -> Self {
        self.checked = selected;
        self
    }
}

impl<'a, A> Widget<'a, A> for Checkbox<'a, A> {
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A> {
        let theme = ctx.theme;
        let checked = self.checked;
        let disabled = self.disabled;
        let accent = if disabled {
            theme.accent.alpha(0.45)
        } else {
            theme.accent
        };
        let border = if disabled {
            theme.text_dim.alpha(0.5)
        } else {
            theme.text_dim
        };
        let text_on_accent = theme.text_on_accent;
        let text_color = if disabled { theme.text_dim } else { theme.text };

        let icon = custom((20.0, theme.control_height), move |frame, rect, clip| {
            let at = (rect.x + 6.0, rect.y + rect.h / 2.0);
            draw_checkbox_mark(frame, at, checked, accent, border, text_on_accent, clip);
        });

        let mut node = hstack()
            .h(theme.control_height)
            .min_w(0.0)
            .flex_shrink(1.0)
            .items_center()
            .overflow_hidden()
            .rounded(theme.row_radius)
            .child(icon)
            .child(
                text(self.label)
                    .min_w(0.0)
                    .text_size(ctx.font_size)
                    .line_height(theme.control_height)
                    .color(text_color),
            );
        if !disabled {
            node = node
                .hover(move |s| s.bg(theme.ghost_hover))
                .focus_visible(|s| s.border(1.5, theme.border_focused))
                .hit(self.action);
        }
        node
    }
}

/// 构造带左侧复选框图标与右侧标签的勾选项节点；空间受限时文字自动收缩并裁剪，不挤压兄弟节点。
pub fn checkbox<'a, A>(
    theme: &Theme,
    size: f32,
    label: impl Into<Cow<'a, str>>,
    checked: bool,
    action: A,
) -> Node<'a, A> {
    let ctx = UiCtx::new(
        theme,
        crate::layout::TextBasis {
            ui_size: size,
            x_height: size * 0.52,
            cap_height: size * 0.72,
        },
        size,
        size,
    );
    Checkbox::new(label, checked, action).build(ctx)
}

/// 构造居中绘制的左右折线箭头（`left` 为真时指向左，否则指向右）。
pub fn chevron<'a, A>(left: bool, color: Color) -> Node<'a, A> {
    let dx = if left { -2.0 } else { 2.0 };
    custom_measured(
        |known_w, avail_w, _| (known_w.or(avail_w).unwrap_or(16.0), 16.0),
        move |frame, rect, clip| {
            let x = (rect.x + rect.w * 0.5).round();
            let y = (rect.y + rect.h * 0.5).round();
            frame.stroke(
                &[
                    Stroke::Line(x - dx, y - 4.0, x + dx, y),
                    Stroke::Line(x + dx, y, x - dx, y + 4.0),
                ],
                1.35,
                color,
                clip,
            );
        },
    )
    .w_full()
    .h_full()
}

/// 构造单行输入框占位槽：由 Flexbox 计算槽位矩形，再交给调用方调用既有输入框绘制逻辑。
pub fn field_slot<'a, A>(
    height: f32,
    paint: impl FnMut(&mut Frame<'_>, Rect, Rect) + 'a,
) -> Node<'a, A> {
    custom_measured(
        move |known_w, avail_w, _| (known_w.or(avail_w).unwrap_or(0.0), height),
        paint,
    )
    .w_full()
    .h(height)
    .flex_shrink(0.0)
}

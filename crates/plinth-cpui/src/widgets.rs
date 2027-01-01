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
mod form;
mod list_item;
mod list_row;
mod overlay;
mod search;
mod segmented;
mod select;
mod slider;
mod stepper;
mod surface;
mod switch;
mod tabs;
mod traits;

use std::borrow::Cow;

use plinth_render::{Color, Frame, Rect, Stroke, rounded_outline};

use crate::node::{Node, custom, custom_measured, hstack, text};

pub use button::{
    Button, ButtonKind, ButtonSpec, IconButton, action_button, dialog_footer, dialog_header,
    paint_button,
};
pub use filter_pill::FilterPill;
pub use form::{Feedback, FieldChrome};
pub use list_item::ListItem;
pub use list_row::{CountBadge, EmptyState, ListRow};
pub use overlay::{Dialog, Popover};
pub use search::{SearchBox, SearchChromeState, paint_search_chrome, search_box};
pub use segmented::{
    SegmentFade, SegmentLabels, SegmentStyle, Segmented, paint_segment_track, paint_segmented,
    segmented,
};
pub use select::{SELECT_TEXT_INSET, Select, SelectState, paint_select, select};
pub use slider::{Slider, SliderParts};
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

/// Unified 4px-grid spacing scale for chrome layouts and widgets (logical pixels).
pub mod space {
    /// 2px — tight inline binding (title-to-subtitle gap, compact button gap).
    pub const HAIRLINE: f32 = 2.0;
    /// 4px — micro inset and compact control padding.
    pub const XS: f32 = 4.0;
    /// 6px — icon-to-label gap and compact row inset.
    pub const SM: f32 = 6.0;
    /// 8px — standard control gap and horizontal button padding.
    pub const MD: f32 = 8.0;
    /// 12px — card row padding and medium group gap.
    pub const LG: f32 = 12.0;
    /// 16px — card horizontal inset and section inner padding.
    pub const XL: f32 = 16.0;
    /// 20px — dialog outer margin and panel padding.
    pub const XXL: f32 = 20.0;
    /// 24px — settings canvas padding and alert outer padding.
    pub const SECTION: f32 = 24.0;
    /// 28px — sibling settings group gap.
    pub const GROUP: f32 = 28.0;
}

/// 浮动卡片（弹窗、菜单、浮层）的统一外投影模糊半径（逻辑像素）。
pub const CARD_SHADOW_BLUR: f32 = 16.0;
/// 浮动卡片的统一外投影垂直偏移（逻辑像素）。
pub const CARD_SHADOW_OFFSET_Y: f32 = 4.0;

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
    /// 非焦点选中项背景色。
    pub selected_inactive: Color,
    /// 卡片与浮动容器底色。
    pub surface: Color,
    /// 顶层浮层卡片与弹窗底色（Elevated 海拔层级）。
    pub surface_elevated: Color,
    /// 浮层边框与阴影独立于普通分组卡片。
    pub popup_border: Color,
    /// 浮层投影色。
    pub shadow: Color,
    /// 卡片与输入框外框的 1 像素轮廓线颜色。
    pub surface_border: Color,
    /// 卡片内部行分隔线颜色。
    pub divider: Color,
    /// 预先解析的按钮和标签状态。背景与字色始终成对使用。
    pub controls: plinth_theme::ControlColors,
    /// 键盘焦点环与聚焦输入框描边色。
    pub border_focused: Color,
    /// 强调色实底上的键盘焦点描边，供主按钮和开启的开关共用。
    pub border_focused_on_accent: Color,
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
    /// 返回内置浅色默认语义主题。
    pub fn default_light() -> Self {
        Self::from_palette(&plinth_theme::PLINTH_DAY)
    }

    /// 返回内置深色默认语义主题。
    pub fn default_dark() -> Self {
        Self::from_palette(&plinth_theme::PLINTH_NIGHT)
    }

    /// 将主题语义色解析成组件的绘制状态。宿主在切换主题时调用一次。
    pub fn from_palette(p: &plinth_theme::Palette) -> Self {
        let neutral = if p.dark {
            Color::hex(0xffffff)
        } else {
            Color::hex(0)
        };
        let controls = p.control_colors(p.editor_surface());
        // 焦点环画在控件内部，常规强调色在同色底上可能完全消失。
        // 为 8 位像素取整预留余量，渲染后的边框与底色对比度目标为 3:1。
        let primary = controls.primary.normal;
        let fill = primary.background.over(p.editor_surface());
        let focus_on_accent = [p.accent, p.text]
            .into_iter()
            .find(|ink| ink.over(fill).contrast(fill) >= 3.1)
            .unwrap_or(primary.foreground);
        Self {
            dark: p.dark,
            text: p.text,
            text_muted: p.text_muted,
            text_dim: p.text_dim,
            accent: p.accent,
            accent_fill: controls.primary.normal.background,
            text_on_accent: controls.primary.normal.foreground,
            error: p.error,
            success: p.git_added,
            selected_inactive: p.selected_inactive,
            surface: if p.dark {
                Self::over(p.editor_bg, neutral.alpha(0.036))
            } else {
                p.popup_bg
            },
            surface_elevated: p.popup_bg,
            popup_border: p.popup_border,
            shadow: p.shadow,
            surface_border: neutral.alpha(if p.dark { 0.085 } else { 0.068 }),
            divider: neutral.alpha(if p.dark { 0.06 } else { 0.055 }),
            controls,
            border_focused: p.accent,
            border_focused_on_accent: focus_on_accent,
            warning: p.warning,
            switch_off: p.switch_off,
            switch_knob: p.switch_knob,
            control_height: 28.0,
            icon_button_size: 28.0,
            dialog_button_width: 84.0,
            row_radius: 6.0,
            card_radius: 10.0,
            panel_pad: 20.0,
        }
    }

    fn focus_border(&self, on_accent: bool) -> Color {
        if on_accent {
            self.border_focused_on_accent
        } else {
            self.border_focused
        }
    }

    /// 返回给定 [`Elevation`] 层级对应的不透明表面底色。
    pub fn elevation_bg(&self, level: Elevation) -> Color {
        match level {
            Elevation::Base => self.controls.secondary.normal.background,
            Elevation::Surface => self.surface,
            Elevation::Elevated => self.surface_elevated,
        }
    }

    /// 返回中性交互元件在给定状态下的填充色（`active` 优先于 `hovered`）。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub fn element_fill(&self, hovered: bool, active: bool) -> Color {
        self.controls
            .secondary
            .resolve(true, hovered, active)
            .background
    }

    /// 返回幽灵 / 透明控件在交互态下的填充色。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub fn ghost_fill(&self, hovered: bool, active: bool) -> Color {
        self.controls
            .ghost
            .resolve(true, hovered, active)
            .background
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
        self.row_radius
    }

    /// 返回无边框柔和控件底色（支持常驻与悬停态）。
    pub fn pill_bg(&self, hovered: bool) -> Color {
        self.element_fill(hovered, false)
    }

    /// 返回菜单展开或触发器激活态的填色。
    pub fn pill_bg_active(&self) -> Color {
        self.controls.secondary.pressed.background
    }

    /// 返回主键、标题栏与激活项的温和稳定文字色。
    pub fn title_color(&self) -> Color {
        if self.dark {
            Self::over(self.text, Color::hex(0xFFFFFF).alpha(0.16))
        } else {
            Self::over(self.text, Color::hex(0x000000).alpha(0.25))
        }
    }

    /// 返回柔和弱化提示、箭头与分组小标题颜色（经 `ColorPair::on` 保证在浮层底面上满足 4.5:1）。
    pub fn muted_heading_color(&self) -> Color {
        plinth_theme::ColorPair::on(
            self.surface_elevated,
            Color::hex(0).alpha(0.0),
            self.text_muted,
        )
        .foreground
    }

    /// 返回区域边界或激活输入框的发丝细线颜色。
    pub fn hairline(&self) -> Color {
        if self.dark {
            Color::hex(0xFFFFFF).alpha(0.08)
        } else {
            Color::hex(0x000000).alpha(0.075)
        }
    }

    /// 菜单高亮的填色与文字必须成对使用。危险动作在实际浮层底色上校正对比度。
    pub fn menu_highlight(&self, destructive: bool) -> plinth_theme::ColorPair {
        if destructive {
            plinth_theme::ColorPair::on(self.surface_elevated, self.error, Color::hex(0xffffff))
        } else {
            self.controls.primary.normal
        }
    }

    /// 标准浮动卡片与弹出层外框参数（柔和阴影、不透明衬底与 1px 细边）。
    pub fn card_frame(&self) -> crate::node::CardFrame {
        crate::node::CardFrame {
            shadow: self.shadow,
            border_base: self.surface_elevated,
            border: self.popup_border,
        }
    }

    /// 根据底槽不透明底色 `track` 计算分段控件凸起滑块的（底色, 细边）。
    pub fn segment_colors(&self, track: Color) -> (Color, Color) {
        let white = Color::hex(0xFFFFFF);
        if self.dark {
            let raised = Self::over(track, white.alpha(0.09));
            (raised, Self::over(track, white.alpha(0.14)))
        } else {
            (white, Self::over(track, Color::hex(0x000000).alpha(0.018)))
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
            theme.accent_fill.alpha(0.45)
        } else {
            theme.accent_fill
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
            .px(space::SM)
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
                .hover(move |s| s.colors(theme.controls.ghost.hover))
                .active(move |s| s.colors(theme.controls.ghost.pressed))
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

#[cfg(test)]
mod contrast_tests {
    use super::Theme;
    use plinth_theme::CONTROL_CONTRAST;

    #[test]
    fn menu_highlights_keep_labels_readable_on_popups() {
        for base in plinth_theme::builtin_themes() {
            for dark in [false, true] {
                let Some(variant) = base.variant(dark) else {
                    continue;
                };
                let p = &variant.palette;
                let theme = Theme {
                    controls: p.control_colors(p.popup_bg.over(p.editor_surface())),
                    ..Theme::from_palette(p)
                };
                for destructive in [false, true] {
                    let pair = theme.menu_highlight(destructive);
                    let bg = pair.background.over(theme.surface_elevated);
                    let ratio = pair.foreground.over(bg).contrast(bg);
                    assert!(
                        ratio >= CONTROL_CONTRAST,
                        "{} dark={dark} destructive={destructive} contrast={ratio}",
                        base.meta.id
                    );
                }
            }
        }
    }

    #[test]
    fn muted_heading_color_meets_control_contrast() {
        for base in plinth_theme::builtin_themes() {
            for dark in [false, true] {
                let Some(variant) = base.variant(dark) else {
                    continue;
                };
                let ui = Theme::from_palette(&variant.palette);
                let ratio = ui
                    .muted_heading_color()
                    .over(ui.surface_elevated)
                    .contrast(ui.surface_elevated);
                assert!(
                    ratio >= CONTROL_CONTRAST,
                    "{} dark={dark}: muted_heading_color contrast {ratio:.2} < {CONTROL_CONTRAST}",
                    base.meta.id
                );
            }
            for colorway in base.options.labels(plinth_theme::ThemeOption::Colorway) {
                let customized = base.customized(Some(&colorway.id), None);
                for dark in [false, true] {
                    let Some(variant) = customized.variant(dark) else {
                        continue;
                    };
                    let ui = Theme::from_palette(&variant.palette);
                    let ratio = ui
                        .muted_heading_color()
                        .over(ui.surface_elevated)
                        .contrast(ui.surface_elevated);
                    assert!(
                        ratio >= CONTROL_CONTRAST,
                        "{} colorway={} dark={dark}: contrast {ratio:.2} < {CONTROL_CONTRAST}",
                        base.meta.id,
                        colorway.id
                    );
                }
            }
        }
    }
}

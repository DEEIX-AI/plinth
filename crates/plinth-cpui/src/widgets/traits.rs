//! 声明式组件上下文（[`UiCtx`]）、语义化设计枚举与正交能力 Trait。
//!
//! 全部能力 Trait 均以 `Sized` 值语义和泛型单态化编译，不引入动态分发（`dyn`）或运行时对象树。

use super::{ButtonKind, Theme};
use crate::layout::TextBasis;
use crate::node::Node;

/// 组件构建阶段注入的只读渲染上下文（替代散落透传 `&Theme` / `TextBasis` / `font_size` 多参数）。
#[derive(Debug, Clone, Copy)]
pub struct UiCtx<'a> {
    /// 语义化视觉主题令牌。
    pub theme: &'a Theme,
    /// 当前 UI 字体度量基准，用于光学垂直居中与文字基线计算。
    pub basis: TextBasis,
    /// 默认正文控件字号（逻辑像素）。
    pub font_size: f32,
    /// 次要辅助标签字号（逻辑像素）。
    pub font_small: f32,
}

impl<'a> UiCtx<'a> {
    /// 构造指定主题、字体度量与字号规格的组件上下文。
    pub const fn new(theme: &'a Theme, basis: TextBasis, font_size: f32, font_small: f32) -> Self {
        Self {
            theme,
            basis,
            font_size,
            font_small,
        }
    }
}

/// 统一控件尺寸档位（对齐 GPUI Component `Sizable` 尺寸分级）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Size {
    /// 紧凑尺寸（用于表格内、工具栏与行尾图标按钮）。
    Small,
    /// 标准尺寸（默认控件高度 `theme.control_height` 与正文字号）。
    #[default]
    Medium,
    /// 大尺寸（用于强调操作按钮或醒目面板标题区）。
    Large,
}

impl Size {
    /// 返回当前尺寸档位对应的控件逻辑高度。
    pub fn control_height(self, theme: &Theme) -> f32 {
        match self {
            Self::Small => (theme.control_height - 4.0).max(20.0),
            Self::Medium => theme.control_height,
            Self::Large => theme.control_height + 6.0,
        }
    }

    /// 返回当前尺寸档位对应的推荐文字字号。
    pub fn font_size(self, ctx: UiCtx<'_>) -> f32 {
        match self {
            Self::Small => ctx.font_small,
            Self::Medium => ctx.font_size,
            Self::Large => ctx.font_size + 1.0,
        }
    }
}

/// 容器或卡片的视觉海拔层级（对应背景亮度阶梯）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Elevation {
    /// 底层中性交互槽面（`element_bg`）。
    Base,
    /// 标准卡片表面（`surface`）。
    #[default]
    Surface,
    /// 顶层弹出层、下拉列表与对话框卡片表面（`surface_elevated`）。
    Elevated,
}

/// 按钮语义角色变体。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// 普通填充按钮。
    #[default]
    Normal,
    /// 主操作实底强调按钮。
    Primary,
    /// 次级柔和底槽按钮（基于 `element_bg` / `element_hover`）。
    Secondary,
    /// 无 resting 底色的透明幽灵按钮（悬停显底）。
    Ghost,
    /// 危险 / 破坏性操作按钮。
    Danger,
}

impl From<ButtonKind> for ButtonVariant {
    fn from(kind: ButtonKind) -> Self {
        match kind {
            ButtonKind::Primary => Self::Primary,
            ButtonKind::Normal => Self::Normal,
            ButtonKind::Destructive => Self::Danger,
        }
    }
}

/// 可被上下文驱动构建为声明式 [`Node`] 的组件统一契约。
pub trait Widget<'a, A>: Sized {
    /// 在只读 [`UiCtx`] 下展开为声明式布局节点。
    fn build(self, ctx: UiCtx<'_>) -> Node<'a, A>;
}

/// 支持禁用状态的组件能力接口。
pub trait Disableable: Sized {
    /// 设置组件是否禁用；禁用态不应响应点击或悬停。
    fn disabled(self, disabled: bool) -> Self;
}

/// 支持统一尺寸档位的组件能力接口。
pub trait Sizable: Sized {
    /// 设置控件尺寸档位。
    fn size(self, size: Size) -> Self;

    /// 设为紧凑尺寸（等价于 `.size(Size::Small)`）。
    fn small(self) -> Self {
        self.size(Size::Small)
    }

    /// 设为大尺寸（等价于 `.size(Size::Large)`）。
    fn large(self) -> Self {
        self.size(Size::Large)
    }
}

/// 支持选中 / 勾选 / 激活切换态的组件能力接口。
pub trait Selectable: Sized {
    /// 设置当前是否处于选中态。
    fn selected(self, selected: bool) -> Self;
}

/// 支持标准按钮语义角色切换的扩展接口。
pub trait ButtonVariants: Sized {
    /// 设置按钮视觉变体。
    fn variant(self, variant: ButtonVariant) -> Self;

    /// 设为主按钮（等价于 `.variant(ButtonVariant::Primary)`）。
    fn primary(self) -> Self {
        self.variant(ButtonVariant::Primary)
    }

    /// 设为次级柔和按钮（等价于 `.variant(ButtonVariant::Secondary)`）。
    fn secondary(self) -> Self {
        self.variant(ButtonVariant::Secondary)
    }

    /// 设为透明幽灵按钮（等价于 `.variant(ButtonVariant::Ghost)`）。
    fn ghost(self) -> Self {
        self.variant(ButtonVariant::Ghost)
    }

    /// 设为危险按钮（等价于 `.variant(ButtonVariant::Danger)`）。
    fn danger(self) -> Self {
        self.variant(ButtonVariant::Danger)
    }
}

/// 为任意 Builder 结构体提供零样板条件链式拼装的通用扩展 Trait。
pub trait FluentBuilder: Sized {
    /// 当 `condition` 为真时应用闭包变换，否则原样返回。
    fn when(self, condition: bool, apply: impl FnOnce(Self) -> Self) -> Self {
        if condition { apply(self) } else { self }
    }

    /// 当 `option` 为 `Some(v)` 时应用闭包变换，否则原样返回。
    fn when_some<T>(self, option: Option<T>, apply: impl FnOnce(Self, T) -> Self) -> Self {
        match option {
            Some(v) => apply(self, v),
            None => self,
        }
    }
}

impl<T> FluentBuilder for T {}

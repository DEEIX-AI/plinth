//! 统一交互变更原因、可取消事件与零堆分配正交控件位标记。

/// 触发交互状态变更的语义原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeReason {
    /// 指针左键点击触发。
    PointerClick,
    /// 键盘方向键、回车、空格或焦点导航触发。
    Keyboard,
    /// 点击在弹出层边界之外触发关闭。
    OutsidePress,
    /// 按下 `Escape` 键触发关闭。
    EscapeKey,
    /// 列表首字母 / 前缀键入跳转（Typeahead）触发。
    Typeahead,
    /// 由宿主代码直接同步调用触发。
    Programmatic,
}

/// 带受控拒绝（[`ChangeEvent::cancel`]）协议的交互变更事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeEvent<R = ChangeReason> {
    /// 引发此次变更的交互原因。
    pub reason: R,
    /// 调用方是否否决了此次变更；为 `true` 时无头状态机保持原状态不变。
    pub canceled: bool,
}

impl<R> ChangeEvent<R> {
    /// 构造尚未被取消的变更事件。
    pub const fn new(reason: R) -> Self {
        Self {
            reason,
            canceled: false,
        }
    }

    /// 阻止本次状态变更提交。
    pub fn cancel(&mut self) {
        self.canceled = true;
    }

    /// 返回本次变更是否已被阻止。
    pub const fn is_canceled(&self) -> bool {
        self.canceled
    }
}

/// 对齐 Base UI 正交属性（`data-disabled`、`data-invalid`、`data-dirty` 等）的零分配位标记集合。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ControlFlags(u16);

impl ControlFlags {
    /// 禁用态：禁止交互、禁止提交变更。
    pub const DISABLED: Self = Self(1 << 0);
    /// 只读态：可聚焦读取但拒绝写入值。
    pub const READ_ONLY: Self = Self(1 << 1);
    /// 必填标识。
    pub const REQUIRED: Self = Self(1 << 2);
    /// 当前持有焦点。
    pub const FOCUSED: Self = Self(1 << 3);
    /// 仅键盘导航下展示焦点环的可见焦点态。
    pub const FOCUS_VISIBLE: Self = Self(1 << 4);
    /// 当前值已相对初始值发生修改。
    pub const DIRTY: Self = Self(1 << 5);
    /// 用户曾聚焦并离开过该字段（可用于失焦后才提示校验错误）。
    pub const TOUCHED: Self = Self(1 << 6);
    /// 当前输入值非空。
    pub const FILLED: Self = Self(1 << 7);
    /// 校验未通过。
    pub const INVALID: Self = Self(1 << 8);
    /// 弹出面板 / 下拉列表处于展开态。
    pub const OPEN: Self = Self(1 << 9);

    /// 返回空标记集。
    pub const fn empty() -> Self {
        Self(0)
    }

    /// 返回底层位掩码值。
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// 判断是否包含 `flag` 全部位。
    pub const fn contains(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    /// 返回叠加 `flag` 后的新标记集。
    pub const fn with(self, flag: Self) -> Self {
        Self(self.0 | flag.0)
    }

    /// 返回移除 `flag` 后的新标记集。
    pub const fn without(self, flag: Self) -> Self {
        Self(self.0 & !flag.0)
    }

    /// 按 `on` 就地开启或关闭 `flag`。
    pub fn set(&mut self, flag: Self, on: bool) {
        if on {
            self.0 |= flag.0;
        } else {
            self.0 &= !flag.0;
        }
    }

    /// 是否处于禁用态。
    pub const fn is_disabled(self) -> bool {
        self.contains(Self::DISABLED)
    }

    /// 是否处于只读态。
    pub const fn is_read_only(self) -> bool {
        self.contains(Self::READ_ONLY)
    }

    /// 是否为必填字段。
    pub const fn is_required(self) -> bool {
        self.contains(Self::REQUIRED)
    }

    /// 是否持有焦点。
    pub const fn is_focused(self) -> bool {
        self.contains(Self::FOCUSED)
    }

    /// 是否处于仅键盘导航可见焦点态。
    pub const fn is_focus_visible(self) -> bool {
        self.contains(Self::FOCUS_VISIBLE)
    }

    /// 值是否已偏离初始值。
    pub const fn is_dirty(self) -> bool {
        self.contains(Self::DIRTY)
    }

    /// 是否已被用户聚焦并离开。
    pub const fn is_touched(self) -> bool {
        self.contains(Self::TOUCHED)
    }

    /// 当前输入值是否非空。
    pub const fn is_filled(self) -> bool {
        self.contains(Self::FILLED)
    }

    /// 是否处于校验失败态。
    pub const fn is_invalid(self) -> bool {
        self.contains(Self::INVALID)
    }

    /// 关联浮层是否处于展开态。
    pub const fn is_open(self) -> bool {
        self.contains(Self::OPEN)
    }
}

impl std::ops::BitOr for ControlFlags {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for ControlFlags {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

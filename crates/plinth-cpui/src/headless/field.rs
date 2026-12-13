//! 表单字段无头状态机：包含脏值、触碰态、受控拒绝与防乱序异步校验版本号。

use super::event::{ChangeEvent, ChangeReason, ControlFlags};

/// 字段校验结果描述。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Validity {
    /// 当前值是否有效。
    pub valid: bool,
    /// 校验失败时的错误说明文案。
    pub message: Option<String>,
}

impl Validity {
    /// 表示校验通过的状态。
    pub const fn valid() -> Self {
        Self {
            valid: true,
            message: None,
        }
    }

    /// 表示携带错误提示的校验失败状态。
    pub fn invalid(message: impl Into<String>) -> Self {
        Self {
            valid: false,
            message: Some(message.into()),
        }
    }
}

/// 通用文本/表单字段状态载体，内置递增 `validation_epoch` 防止慢速异步校验覆盖最新输入结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldState {
    value: String,
    initial: String,
    flags: ControlFlags,
    validity: Validity,
    validating: bool,
    validation_epoch: u64,
}

impl FieldState {
    /// 以初始值创建未修改且有效的字段状态。
    pub fn new(initial: impl Into<String>) -> Self {
        let initial = initial.into();
        let mut flags = ControlFlags::empty();
        flags.set(ControlFlags::FILLED, !initial.is_empty());
        Self {
            value: initial.clone(),
            initial,
            flags,
            validity: Validity::valid(),
            validating: false,
            validation_epoch: 0,
        }
    }

    /// 返回字段当前文本值。
    pub fn value(&self) -> &str {
        &self.value
    }

    /// 返回字段初始基线值。
    pub fn initial(&self) -> &str {
        &self.initial
    }

    /// 返回当前正交状态位标记集合。
    pub const fn flags(&self) -> ControlFlags {
        self.flags
    }

    /// 返回最近一次提交的校验结果。
    pub fn validity(&self) -> &Validity {
        &self.validity
    }

    /// 若当前无效且存在错误消息，则返回该消息。
    pub fn error(&self) -> Option<&str> {
        (!self.validity.valid)
            .then_some(self.validity.message.as_deref())
            .flatten()
    }

    /// 是否存在尚未落地的异步校验请求。
    pub const fn is_validating(&self) -> bool {
        self.validating
    }

    /// 当前值是否相对初始值发生改变。
    pub const fn is_dirty(&self) -> bool {
        self.flags.is_dirty()
    }

    /// 用户是否曾经聚焦并离开过该字段。
    pub const fn is_touched(&self) -> bool {
        self.flags.is_touched()
    }

    /// 当前值是否非空。
    pub const fn is_filled(&self) -> bool {
        self.flags.is_filled()
    }

    /// 设置禁用状态。
    pub fn set_disabled(&mut self, disabled: bool) {
        self.flags.set(ControlFlags::DISABLED, disabled);
    }

    /// 设置只读状态。
    pub fn set_read_only(&mut self, read_only: bool) {
        self.flags.set(ControlFlags::READ_ONLY, read_only);
    }

    /// 设置必填标记。
    pub fn set_required(&mut self, required: bool) {
        self.flags.set(ControlFlags::REQUIRED, required);
    }

    /// 聚焦字段；`keyboard` 为真时同步设置 `:focus-visible`。
    pub fn on_focus(&mut self, keyboard: bool) {
        if self.flags.is_disabled() {
            return;
        }
        self.flags.set(ControlFlags::FOCUSED, true);
        self.flags.set(ControlFlags::FOCUS_VISIBLE, keyboard);
    }

    /// 失焦字段并标记 `TOUCHED`。
    pub fn on_blur(&mut self) {
        self.flags.set(ControlFlags::FOCUSED, false);
        self.flags.set(ControlFlags::FOCUS_VISIBLE, false);
        self.flags.set(ControlFlags::TOUCHED, true);
    }

    /// 尝试按 `reason` 更新字段值；当禁用、只读或回调执行 `event.cancel()` 时拒绝变更并返回 `false`。
    ///
    /// 成功写入时递增 `validation_epoch` 并取消挂起中的旧异步校验标记。
    pub fn set_value(
        &mut self,
        next: impl Into<String>,
        reason: ChangeReason,
        mut on_change: impl FnMut(&str, &mut ChangeEvent),
    ) -> bool {
        if self.flags.is_disabled() || self.flags.is_read_only() {
            return false;
        }
        let next = next.into();
        let mut event = ChangeEvent::new(reason);
        on_change(&next, &mut event);
        if event.is_canceled() {
            return false;
        }
        self.value = next;
        self.flags
            .set(ControlFlags::DIRTY, self.value != self.initial);
        self.flags.set(ControlFlags::FILLED, !self.value.is_empty());
        self.validating = false;
        self.validation_epoch = self.validation_epoch.wrapping_add(1);
        true
    }

    /// 执行同步校验函数，更新 `validity` 与 `ControlFlags::INVALID`，返回是否有效。
    pub fn validate_sync(&mut self, validator: impl FnOnce(&str) -> Result<(), String>) -> bool {
        self.validation_epoch = self.validation_epoch.wrapping_add(1);
        self.validating = false;
        self.apply_validation(validator(&self.value))
    }

    /// 发起一次异步校验并返回当前代次令牌；随后仅当该令牌未过期时 [`Self::commit_async_validation`] 才会生效。
    pub fn begin_async_validation(&mut self) -> u64 {
        self.validation_epoch = self.validation_epoch.wrapping_add(1);
        self.validating = true;
        self.validation_epoch
    }

    /// 提交异步校验结果；若用户在等待期间继续输入或重发了新校验（`token != validation_epoch`），
    /// 自动丢弃过期结果并返回 `false`。
    pub fn commit_async_validation(&mut self, token: u64, result: Result<(), String>) -> bool {
        if token != self.validation_epoch {
            return false;
        }
        self.validating = false;
        self.apply_validation(result);
        true
    }

    /// 重置字段为初始值并清理 `DIRTY` / `TOUCHED` / `INVALID` 与挂起校验。
    pub fn reset(&mut self) {
        self.value = self.initial.clone();
        self.flags.set(ControlFlags::DIRTY, false);
        self.flags.set(ControlFlags::TOUCHED, false);
        self.flags.set(ControlFlags::INVALID, false);
        self.flags.set(ControlFlags::FILLED, !self.value.is_empty());
        self.validity = Validity::valid();
        self.validating = false;
        self.validation_epoch = self.validation_epoch.wrapping_add(1);
    }

    fn apply_validation(&mut self, result: Result<(), String>) -> bool {
        match result {
            Ok(()) => {
                self.validity = Validity::valid();
                self.flags.set(ControlFlags::INVALID, false);
                true
            }
            Err(message) => {
                self.validity = Validity::invalid(message);
                self.flags.set(ControlFlags::INVALID, true);
                false
            }
        }
    }
}

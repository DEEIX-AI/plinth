//! 富文本浮层的所有权与按键委托。

pub use plinth_markdown::properties::control::PropertyControl;

use crate::{ByteRange, CharOffset, LiveKey};

/// 已定位的预览控件，供宿主分发本地操作。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ControlHandle {
    /// 属性面板的字段、路径或面板控件。
    Property(PropertyControl),
    /// 代码语言徽标的原文范围。
    CodeLanguageBadge(ByteRange),
    /// 提示块徽标的原文范围。
    CalloutKindBadge(ByteRange),
    /// 表格边缘操作，绑定当前布局的顶层块。
    Table {
        /// 当前表格的顶层块索引。
        block: usize,
        /// 具体操作。
        action: TableControl,
    },
    /// 左侧块手柄的原文范围。
    BlockGutter(ByteRange),
}

/// 表格边缘控制项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TableControl {
    /// 整张表格的菜单。
    Menu,
    /// 指定列的菜单及拖拽手柄。
    Column(usize),
    /// 指定行的菜单及拖拽手柄。
    Row(usize),
    /// 在指定边界插入一列。
    InsertColumn(usize),
    /// 在指定边界插入一行。
    InsertRow(usize),
}

/// 单个视图中可以占有富文本交互的模式。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ActiveOverlay<D> {
    /// 当前可直接操作正文。
    #[default]
    None,
    /// 由文内语法或徽标激活的候选界面。
    Trigger(TriggerSession<D>),
    /// 结构化编辑控件占有交互。
    Control(ControlSession<D>),
    /// 表格矩形选区。
    TableSelection(D),
    /// 块选区。
    BlockSelection(D),
}

/// 触发候选时捕获的文档快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriggerSession<D> {
    /// 触发动作所属文档。
    pub doc: D,
    /// 可提交候选的当前文档版本。
    pub revision: u64,
    /// 触发文本的字符位置。
    pub start: CharOffset,
    /// 生命周期标识，适用于延迟渲染和提交。
    pub id: TriggerId,
}

/// 占有焦点的结构化控件会话。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlSession<D> {
    /// 控件所属文档。
    pub doc: D,
    /// 控件容器。
    pub kind: ControlOverlay,
}

/// 控件容器。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlOverlay {
    /// 结构化上下文菜单。
    Menu,
    /// 浮动输入框。
    Picker,
}

/// 跨一轮输入保持稳定的触发标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriggerId(pub u64);

/// 能够使旧测量失效的浮层生命周期版本。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OverlayEpoch(pub u64);

/// 浮层的单一所有者及其生命周期。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayState<D> {
    /// 当前占有交互的模式。
    pub active: ActiveOverlay<D>,
    epoch: OverlayEpoch,
}

impl<D> Default for OverlayState<D> {
    fn default() -> Self {
        Self {
            active: ActiveOverlay::None,
            epoch: OverlayEpoch::default(),
        }
    }
}

impl<D: Copy + Eq> OverlayState<D> {
    /// 切换当前所有者，使延迟操作失效。
    pub fn activate(&mut self, overlay: ActiveOverlay<D>) {
        if self.active != overlay {
            self.epoch.0 = self.epoch.0.wrapping_add(1);
            self.active = overlay;
        }
    }

    /// 启动候选或更新同一候选的文档版本。
    pub fn trigger(
        &mut self,
        doc: D,
        revision: u64,
        start: CharOffset,
    ) -> (OverlayEpoch, TriggerId) {
        let id = match self.active {
            ActiveOverlay::Trigger(trigger) if trigger.doc == doc && trigger.start == start => {
                trigger.id
            }
            _ => TriggerId(self.epoch.0.wrapping_add(1)),
        };
        self.activate(ActiveOverlay::Trigger(TriggerSession {
            doc,
            revision,
            start,
            id,
        }));
        (self.epoch, id)
    }

    /// 检查候选渲染帧仍对应当前浮层和文档版本。
    pub fn matches_trigger(&self, token: (OverlayEpoch, TriggerId), doc: D, revision: u64) -> bool {
        matches!(self.active, ActiveOverlay::Trigger(trigger)
            if (self.epoch, trigger.id) == token && trigger.doc == doc && trigger.revision == revision)
    }

    /// 当前是否没有浮层或特殊选区占有交互（此时允许悬停选择工具栏等非独占界面显示）。
    pub fn is_none(&self) -> bool {
        matches!(self.active, ActiveOverlay::None)
    }

    /// 返回当前浮层借用的按键掩码；仅在候选浮层占有交互时借用导航与确认键。
    pub fn borrowed_keys(&self) -> Option<OverlayKeyMask> {
        matches!(self.active, ActiveOverlay::Trigger(_)).then_some(OverlayKeyMask::SUGGESTIONS)
    }

    /// 校验候选令牌、文档版本及所有权均有效后，再决定是否由当前浮层接管该按键。
    pub fn route_trigger_key(
        &self,
        token: (OverlayEpoch, TriggerId),
        doc: D,
        revision: u64,
        key: LiveKey,
        modified: bool,
        ime_composing: bool,
    ) -> bool {
        self.matches_trigger(token, doc, revision)
            && self
                .borrowed_keys()
                .is_some_and(|mask| route_overlay_key(mask, key, modified, ime_composing))
    }
}

/// 活跃候选委托的导航键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayKeyMask {
    /// 上下方向键。
    pub up_down: bool,
    /// 翻页键。
    pub page_up_down: bool,
    /// 回车键。
    pub enter: bool,
    /// 制表键。
    pub tab: bool,
    /// 取消键。
    pub escape: bool,
}

impl OverlayKeyMask {
    /// 富文本候选列表提供的导航方式。
    pub const SUGGESTIONS: Self = Self {
        up_down: true,
        page_up_down: true,
        enter: true,
        tab: true,
        escape: true,
    };
}

/// 判断此按键是否委托给候选浮层。输入法组字期间所有键透传。
pub fn route_overlay_key(
    mask: OverlayKeyMask,
    key: LiveKey,
    modified: bool,
    ime_composing: bool,
) -> bool {
    !modified
        && !ime_composing
        && match key {
            LiveKey::ArrowUp | LiveKey::ArrowDown => mask.up_down,
            LiveKey::PageUp | LiveKey::PageDown => mask.page_up_down,
            LiveKey::Enter => mask.enter,
            LiveKey::Tab => mask.tab,
            LiveKey::Escape => mask.escape,
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_rejects_old_tokens_after_revision_or_control_change() {
        let mut overlay = OverlayState::default();
        assert!(overlay.is_none());
        assert_eq!(overlay.borrowed_keys(), None);
        let first = overlay.trigger(1, 1, CharOffset(5));
        assert!(!overlay.is_none());
        assert_eq!(overlay.borrowed_keys(), Some(OverlayKeyMask::SUGGESTIONS));
        let second = overlay.trigger(1, 2, CharOffset(5));
        assert_eq!(first.1, second.1);
        assert!(!overlay.matches_trigger(first, 1, 2));
        assert!(overlay.matches_trigger(second, 1, 2));
        assert!(overlay.route_trigger_key(second, 1, 2, LiveKey::Enter, false, false));
        assert!(!overlay.route_trigger_key(first, 1, 2, LiveKey::Enter, false, false));
        assert!(!overlay.route_trigger_key(second, 1, 2, LiveKey::Enter, false, true));
        overlay.activate(ActiveOverlay::Control(ControlSession {
            doc: 1,
            kind: ControlOverlay::Picker,
        }));
        assert!(!overlay.is_none());
        assert_eq!(overlay.borrowed_keys(), None);
        assert!(!overlay.matches_trigger(second, 1, 2));
        assert!(!overlay.route_trigger_key(second, 1, 2, LiveKey::Enter, false, false));
        assert_ne!(overlay.trigger(1, 2, CharOffset(5)).1, second.1);
    }

    #[test]
    fn ime_preedit_keeps_confirmation_cancellation_and_navigation() {
        let keys = [
            LiveKey::Space,
            LiveKey::Enter,
            LiveKey::Escape,
            LiveKey::ArrowDown,
            LiveKey::Tab,
        ];
        assert!(keys.into_iter().all(|key| !route_overlay_key(
            OverlayKeyMask::SUGGESTIONS,
            key,
            false,
            true
        )));
        assert!(route_overlay_key(
            OverlayKeyMask::SUGGESTIONS,
            LiveKey::Enter,
            false,
            false
        ));
        assert!(!route_overlay_key(
            OverlayKeyMask::SUGGESTIONS,
            LiveKey::Space,
            false,
            false
        ));
    }
}

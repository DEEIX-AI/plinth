//! 无窗口的源码抽屉打开态与分栏布局状态。

use std::sync::Arc;

use plinth_typeset::{SourceBlockKind, SourceDrawerLayout};

use crate::ByteRange;

/// 当前打开的源码抽屉（锚定在文档 UTF-8 字节范围）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenSourceDrawer<D> {
    /// 所属宿主文档标识。
    pub doc: D,
    /// 抽屉覆盖的源码字节范围。
    pub range: ByteRange,
    /// 源码块类别。
    pub kind: SourceBlockKind,
    /// 展开 Mermaid 抽屉期间固定的长图开合标识。
    pub mermaid_toggle_id: Option<u64>,
    /// 当前源码内容对应的规范长图开合标识，关闭抽屉时用于迁移展开状态。
    pub canonical_mermaid_toggle_id: Option<u64>,
    /// 最近一次成功解析的有效 Mermaid 源码（用于编辑出错时保留预览提示）。
    pub last_valid_mermaid: Option<Arc<str>>,
}

/// 源码抽屉会话状态（当前打开实例与分栏排布偏好）。
pub struct SourceDrawerState<D> {
    /// 当前打开的源码抽屉。
    pub open: Option<OpenSourceDrawer<D>>,
    /// 源码抽屉与实时预览的排布模式。
    pub layout: SourceDrawerLayout,
}

impl<D> Default for SourceDrawerState<D> {
    fn default() -> Self {
        Self {
            open: None,
            layout: SourceDrawerLayout::Stacked,
        }
    }
}

impl<D> SourceDrawerState<D> {
    /// 返回指定块类型的生效分栏模式（不支持左右分栏的块始终保持上下分栏）。
    pub fn effective_layout(&self, kind: SourceBlockKind) -> SourceDrawerLayout {
        if kind.supports_split_layout() {
            self.layout
        } else {
            SourceDrawerLayout::Stacked
        }
    }

    /// 切换上下/左右分栏模式并返回切换后的模式。
    pub fn toggle_layout(&mut self) -> SourceDrawerLayout {
        self.layout = match self.layout {
            SourceDrawerLayout::Stacked => SourceDrawerLayout::SideBySide,
            SourceDrawerLayout::SideBySide => SourceDrawerLayout::Stacked,
        };
        self.layout
    }

    /// 当前是否打开了源码抽屉。
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// 借用当前打开的源码抽屉。
    pub fn as_ref(&self) -> Option<&OpenSourceDrawer<D>> {
        self.open.as_ref()
    }

    /// 可变借用当前打开的源码抽屉。
    pub fn as_mut(&mut self) -> Option<&mut OpenSourceDrawer<D>> {
        self.open.as_mut()
    }

    /// 取出当前打开的源码抽屉。
    pub fn take(&mut self) -> Option<OpenSourceDrawer<D>> {
        self.open.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ByteOffset;

    #[test]
    fn drawer_state_tracks_open_instance_and_layout() {
        let mut state: SourceDrawerState<u32> = SourceDrawerState::default();
        assert!(!state.is_open());
        assert_eq!(
            state.effective_layout(SourceBlockKind::Mermaid),
            SourceDrawerLayout::Stacked
        );
        assert_eq!(state.toggle_layout(), SourceDrawerLayout::SideBySide);
        assert_eq!(
            state.effective_layout(SourceBlockKind::Mermaid),
            SourceDrawerLayout::SideBySide
        );
        assert_eq!(
            state.effective_layout(SourceBlockKind::Image),
            SourceDrawerLayout::Stacked
        );

        state.open = Some(OpenSourceDrawer {
            doc: 1,
            range: ByteOffset::range(4..20),
            kind: SourceBlockKind::Mermaid,
            mermaid_toggle_id: Some(11),
            canonical_mermaid_toggle_id: Some(22),
            last_valid_mermaid: None,
        });
        assert!(state.is_open());
        let taken = state.take().unwrap();
        assert_eq!(taken.canonical_mermaid_toggle_id, Some(22));
        assert!(!state.is_open());
        assert_eq!(state.layout, SourceDrawerLayout::SideBySide);
    }
}

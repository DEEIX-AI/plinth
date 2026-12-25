//! 跨平台拖放传输协议：屏蔽各窗口后端对坐标、批次边界与操作反馈的差异。

use std::path::PathBuf;

/// 拖放期间向系统回报的预期操作效果（映射至 `NSDragOperation` / `DROPEFFECT`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragEffect {
    /// 禁止放置。
    None,
    /// 复制（如拖入目录或终端）。
    Copy,
    /// 移动（如工作区内文件树拖移）。
    Move,
    /// 插入链接或嵌入图片。
    Link,
    /// 打开 / 新标签页 / 分屏等通用操作。
    Generic,
}

/// 由平台拖放桥或同帧批聚合适配器送入应用层的统一拖入事件。
#[cfg_attr(
    not(any(target_os = "macos", test)),
    allow(
        dead_code,
        reason = "constructed by native platform drag bridges and tests"
    )
)]
#[derive(Debug, Clone)]
pub(crate) enum OsDragEvent {
    /// 拖放载荷进入窗口，坐标为窗口物理或 `AppKit` 逻辑点（由调用方按 `zoom` 换算）。
    Entered {
        pos: (f32, f32),
        paths: Vec<PathBuf>,
        from_own_window: bool,
    },
    /// 拖放指针在窗口内移动，触发落点与系统光标反馈更新。
    Updated {
        pos: (f32, f32),
        from_own_window: bool,
    },
    /// 拖放离开窗口或被取消。
    Exited,
    /// 在窗口内松手完成拖放，携带完整路径批次。
    Dropped {
        pos: (f32, f32),
        paths: Vec<PathBuf>,
        from_own_window: bool,
    },
}

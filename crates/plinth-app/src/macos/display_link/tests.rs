//! `display_link` 的测试辅助：回调计数。

use std::sync::atomic::AtomicUsize;

/// 测试中回调被调用的次数。
pub(super) static FRAMES: AtomicUsize = AtomicUsize::new(0);

//! 本机文件系统的访问入口：安全原子保存、按句柄读取与目录遍历。
//!
//! 文件操作在 [`fs`] 中，上层代码经它访问文件，避免直接散落调用 `std::fs`。

pub mod fs;
pub mod local;
mod meta;
#[cfg(not(target_arch = "wasm32"))]
pub use meta::is_cloud_placeholder;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod vfs;

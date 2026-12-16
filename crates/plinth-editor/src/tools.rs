//! 外部程序：获取用户 shell 的环境、带超时和取消地运行程序。
//!
//! [`shell`] 提供环境与进程运行。

pub(crate) mod copying;
#[cfg(not(target_arch = "wasm32"))]
pub mod host;
#[cfg(not(target_arch = "wasm32"))]
pub mod remote_env;
pub mod shell;
#[cfg(not(target_arch = "wasm32"))]
pub mod wsl;

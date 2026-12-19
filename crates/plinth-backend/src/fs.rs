//! 文件操作：函数名和语义与 `std::fs` 中的同名函数相同，路径可以是本机路径或虚拟路径。
//!
//! 虚拟路径经到该主机的连接访问（见 `crate::remote`），此时还可能返回连接的错误：
//! 没有连接时为 [`io::ErrorKind::NotConnected`]，当前线程不允许等待时为
//! [`io::ErrorKind::WouldBlock`]，连接中断时为 [`io::ErrorKind::BrokenPipe`]。文件信息用本 crate
//! 的 [`Metadata`] 表示：
//! `std::fs::Metadata` 无法由远端的数据构造。

mod dir;
mod save;
#[cfg(test)]
mod tests;

#[cfg(not(target_arch = "wasm32"))]
mod change;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
mod open;
#[cfg(target_arch = "wasm32")]
mod wasm;

#[cfg(not(target_arch = "wasm32"))]
pub use change::{
    copy, copy_symlink, copy_watched, create_dir, create_dir_all, create_new, remove_all,
    remove_file, rename, rename_no_replace, set_mode, write,
};
#[cfg(not(target_arch = "wasm32"))]
pub use native::*;
#[cfg(not(target_arch = "wasm32"))]
pub use open::{Handle, Opened, open};
#[cfg(target_arch = "wasm32")]
pub use wasm::*;

pub use crate::meta::{Kind, Metadata, Stamp, Unix};
pub use dir::{Entry, ReadDir, read_dir};
pub use save::{BeforePublish, BeforeReplace, SaveError, SaveOptions, save};
use std::io;
use std::path::Path;

/// 是否表示文件不存在：路径上没有该项，或路径中间的一段不是目录。
///
/// 其他错误（权限不足、连接中断等）不说明文件是否存在，不能据此认为文件已被删除。
pub fn is_absent(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// 是否存在并且是普通文件（跟随符号链接）；无法确定时为否。
pub fn is_file(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok_and(|m| m.is_file())
}

/// 是否存在并且是目录（跟随符号链接）；无法确定时为否。
pub fn is_dir(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok_and(|m| m.is_dir())
}

/// 是否为符号链接（不跟随链接，指向不存在目标的链接同样为是）；无法确定时为否。
pub fn is_symlink(path: impl AsRef<Path>) -> bool {
    symlink_metadata(path).is_ok_and(|m| m.is_symlink())
}

/// 是否存在（跟随符号链接，指向不存在目标的符号链接不算存在）；无法确定时为否。
pub fn exists(path: impl AsRef<Path>) -> bool {
    metadata(path).is_ok()
}

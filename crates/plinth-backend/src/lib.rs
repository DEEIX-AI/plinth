//! 文件系统的访问入口：区分本机路径与远端主机上的路径。
//!
//! 远端主机上的文件用虚拟路径表示（见 [`virtual_path`]），与本机路径共用 `Path` 类型，上层
//! 代码不区分两者。虚拟路径只在本 crate 的边界换算为连接目标和远端路径（见 [`locate`]），
//! 不对应本机上的任何文件；只能访问本机文件的操作用 [`ensure_local`] 拒绝虚拟路径。
//!
//! 文件操作在 [`fs`] 中，上层代码经它访问文件，不直接调用 `std::fs`。

#[cfg(any(windows, all(test, not(target_arch = "wasm32"))))]
mod escape;
pub mod fs;
#[cfg(not(target_arch = "wasm32"))]
pub mod host_path;
pub mod local;
mod meta;
#[cfg(not(target_arch = "wasm32"))]
pub use meta::is_cloud_placeholder;
#[cfg(not(target_arch = "wasm32"))]
mod path;
#[cfg(not(target_arch = "wasm32"))]
pub mod remote;
#[cfg(not(target_arch = "wasm32"))]
mod target;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod vfs;

#[cfg(not(target_arch = "wasm32"))]
pub use path::{
    Location, carry_name, display, ensure_local, is_remote, join, locate, names_host, native_lossy,
    relative_lossy, resolve, virtual_path,
};
#[cfg(not(target_arch = "wasm32"))]
pub use target::Target;

#[cfg(test)]
pub(crate) fn test_scratch(prefix: &str, name: &str) -> std::path::PathBuf {
    struct ScratchDirs(Vec<(std::path::PathBuf, std::path::PathBuf)>);

    impl Drop for ScratchDirs {
        fn drop(&mut self) {
            for (dir, parent) in self.0.drain(..) {
                let _ = std::fs::remove_dir_all(&dir);
                let _ = std::fs::remove_dir(&parent);
            }
        }
    }

    std::thread_local! {
        static SCRATCH_DIRS: std::cell::RefCell<ScratchDirs> =
            const { std::cell::RefCell::new(ScratchDirs(Vec::new())) };
    }

    let parent = std::env::temp_dir().join(format!("{prefix}-{}", std::process::id()));
    let dir = parent.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    SCRATCH_DIRS.with(|dirs| dirs.borrow_mut().0.push((dir.clone(), parent)));
    dir
}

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

/// Directory reserved for Plinth workspace metadata on every supported host.
pub const WORKSPACE_DIR: &str = ".plinth";

/// Test path components without filesystem access. Callers following links must
/// check the resolved path as well as the spelling supplied by the user.
pub fn is_workspace_metadata(path: &std::path::Path) -> bool {
    path.iter()
        .any(|name| name.eq_ignore_ascii_case(std::ffi::OsStr::new(WORKSPACE_DIR)))
}

#[test]
fn metadata_is_a_complete_component_at_any_depth() {
    use std::path::Path;
    for name in [".plinth", "a/.PLINTH/cache", ".Plinth/../outside"] {
        assert!(is_workspace_metadata(Path::new(name)));
    }
    for name in ["notes.plinth", ".plinth-copy", "a/.other/b"] {
        assert!(!is_workspace_metadata(Path::new(name)));
    }
}

/// Web 构建的路径只指向内存文件系统，没有远端主机挂载。
#[cfg(target_arch = "wasm32")]
pub fn is_remote(_path: &std::path::Path) -> bool {
    false
}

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

    // 各线程单独清理，防止某个用例退出时删掉另一用例刚创建的父目录。
    let parent = std::env::temp_dir().join(format!(
        "{prefix}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let dir = parent.join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    SCRATCH_DIRS.with(|dirs| dirs.borrow_mut().0.push((dir.clone(), parent)));
    dir
}

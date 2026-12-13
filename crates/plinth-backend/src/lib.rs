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

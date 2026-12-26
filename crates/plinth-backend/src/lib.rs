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
#[cfg(windows)]
mod windows_job;

#[cfg(not(target_arch = "wasm32"))]
pub use path::{
    Location, carry_name, display, ensure_local, is_remote, join, locate, names_host, native_lossy,
    relative_lossy, resolve, virtual_path,
};
#[cfg(not(target_arch = "wasm32"))]
pub use target::Target;
#[cfg(windows)]
pub use windows_job::WindowsJob;

/// Directory reserved for Plinth workspace metadata on every supported host.
pub const WORKSPACE_DIR: &str = ".plinth";

/// Classify the first reserved directory. Nested workspaces can have their own
/// settings, but a second .plinth inside private data can never make it public.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceMetadata {
    /// The reserved directory itself.
    Root,
    /// Direct config.json file.
    Config,
    /// Direct .gitignore file.
    Ignore,
    /// Legacy history events and objects.
    History,
    /// Retired attribution records.
    Attribution,
    /// Retired note baselines.
    Baselines,
    /// Legacy configuration backup.
    Backup,
    /// Potential user attachment, subject to file and format checks.
    LegacyAsset,
    /// Unknown or nested private content.
    Other,
}

fn metadata_name(name: &std::ffi::OsStr) -> bool {
    name.eq_ignore_ascii_case(std::ffi::OsStr::new(WORKSPACE_DIR))
}

/// Pure component check for scans. Check resolved paths separately when following links.
pub fn is_workspace_metadata(path: &std::path::Path) -> bool {
    path.iter().any(metadata_name)
}

impl WorkspaceMetadata {
    /// This classifies names only. It never authorizes reading an attachment.
    pub fn classify(path: &std::path::Path) -> Option<Self> {
        let mut parts = path.iter();
        parts.find(|name| metadata_name(name))?;
        let Some(first) = parts.next() else {
            return Some(Self::Root);
        };
        let next = parts.next();
        Some(match (first.to_str(), next) {
            (Some("config.json"), None) => Self::Config,
            (Some(".gitignore"), None) => Self::Ignore,
            (Some("config.json.bak"), None) => Self::Backup,
            (Some("history"), _) => Self::History,
            (Some("attribution"), _) => Self::Attribution,
            (Some("cache"), Some(part)) if part == "baselines" => Self::Baselines,
            (Some("assets"), Some(part))
                if std::iter::once(part)
                    .chain(parts)
                    .all(|p| p != ".." && !metadata_name(p)) =>
            {
                Self::LegacyAsset
            }
            _ => Self::Other,
        })
    }

    /// Only direct, shared settings can be transferred as files.
    pub fn shared(self) -> bool {
        matches!(self, Self::Config | Self::Ignore)
    }
}

#[test]
fn metadata_classification_never_reopens_a_private_subtree() {
    use WorkspaceMetadata as Kind;
    for (path, kind) in [
        ("a/.PLINTH/config.json", Kind::Config),
        (".plinth/assets/sub/old.png", Kind::LegacyAsset),
        (".plinth/assets/.plinth/config.json", Kind::Other),
        (".plinth/history/.plinth/config.json", Kind::History),
        (".plinth/config.json/other", Kind::Other),
        (".plinth/unknown", Kind::Other),
    ] {
        assert_eq!(Kind::classify(std::path::Path::new(path)), Some(kind));
    }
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

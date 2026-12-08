//! 监视打开的目录：其他程序在目录中新建、删除、重命名或改写文件时，系统发出通知（macOS 为
//! FSEvents，Linux 为 inotify，Windows 为 ReadDirectoryChangesW，均经由 `notify` crate 接入）。
//!
//! 文件树、⌘P 的文件表和已打开的文档据此按路径各自更新，不必重新遍历整个目录。收集在 `notify`
//! 自己的线程上进行，第一条变化到达时唤醒界面线程一次，界面线程稍后用 [`Watcher::take`] 一次取走
//! 全部变化，因此密集改动只处理一次。

#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashSet;
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(not(target_arch = "wasm32"))]
use notify::event::EventKind;
#[cfg(not(target_arch = "wasm32"))]
use notify::{RecommendedWatcher, RecursiveMode, Watcher as _};

#[cfg(not(target_arch = "wasm32"))]
use crate::workspace::tree::HIDDEN;

/// 一批变化最多记录的路径数（个）。
///
/// 超过该数量时不再逐个记录，改为重新扫描整个目录（切换分支、`npm install` 等一次改动成千上万个
/// 文件的情况）。该值为经验值。
#[cfg(not(target_arch = "wasm32"))]
const MAX_PATHS: usize = 4096;

/// 一批累积的文件系统变化。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// 发生变化的路径（绝对路径），对应的文件可能已被删除。
    pub paths: Vec<PathBuf>,
    /// 是否需要重新扫描整个目录：系统报告通知丢失、监视出错，或变化的路径超过 `MAX_PATHS` 个。
    ///
    /// 为 `true` 时 `paths` 不完整（此后的路径不再记录），调用方应当整个重新扫描，不依赖 `paths`。
    pub rescan: bool,
}

impl Changes {
    /// 是否没有任何变化：没有路径，也不需要重新扫描。
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && !self.rescan
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Pending {
    paths: HashSet<PathBuf>,
    rescan: bool,
    /// 是否超出了系统允许的监视数量且尚未告知用户。
    limit: bool,
    /// 收集到第一条变化后是否已唤醒过界面线程；在 [`Watcher::take`] 取走之前不再重复唤醒。
    woken: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl Pending {
    /// 记录发生变化的路径 `paths`（`base` 是打开的目录）。
    fn add_paths(&mut self, base: &Path, paths: impl IntoIterator<Item = PathBuf>) {
        if self.rescan {
            return;
        }
        for path in paths {
            if !hidden(base, &path) {
                self.paths.insert(path);
            }
        }
        if self.paths.len() > MAX_PATHS {
            self.paths.clear();
            self.rescan = true;
        }
    }

    /// 是否该唤醒界面线程：有内容且这一批还没有唤醒过；返回 `true` 时记为已唤醒。
    fn wake_due(&mut self) -> bool {
        let due = !self.woken && (self.rescan || self.limit || !self.paths.is_empty());
        self.woken |= due;
        due
    }
}

/// 目录监视器：后台线程累积变化，界面线程一次取走。
///
/// 释放（drop）`Watcher` 即停止监视。
pub struct Watcher {
    root: PathBuf,
    #[cfg(not(target_arch = "wasm32"))]
    pending: Arc<Mutex<Pending>>,
    #[cfg(not(target_arch = "wasm32"))]
    _inner: RecommendedWatcher,
}

impl Watcher {
    /// 开始递归监视 `root` 及其所有子目录。
    ///
    /// 有变化时在后台线程上调用 `wake`，同一批变化只调用一次；`wasm32` 下为内存工作区，返回空监视器。
    ///
    /// # Errors
    ///
    /// 系统无法创建监视器或无法监视该目录时返回错误描述。
    pub fn start(root: &Path, wake: impl Fn() + Send + Sync + 'static) -> Result<Watcher, String> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = wake;
            Ok(Watcher {
                root: root.to_path_buf(),
            })
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let pending = Arc::new(Mutex::new(Pending::default()));
            let shared = Arc::clone(&pending);
            let base = root.to_path_buf();

            let mut inner =
                notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                    let mut pending = shared.lock().unwrap_or_else(PoisonError::into_inner);
                    match event {
                        Ok(event) if event.need_rescan() => pending.rescan = true,
                        // 打开、读取文件不算变化。
                        Ok(event) if matches!(event.kind, EventKind::Access(_)) => return,
                        Ok(event) => pending.add_paths(&base, event.paths),
                        Err(err) if matches!(err.kind, notify::ErrorKind::MaxFilesWatch) => {
                            pending.limit = true;
                            pending.rescan = true;
                        }
                        Err(_) => pending.rescan = true,
                    }
                    if pending.wake_due() {
                        drop(pending);
                        wake();
                    }
                })
                .map_err(|e| e.to_string())?;
            inner
                .watch(root, RecursiveMode::Recursive)
                .map_err(|e| e.to_string())?;
            Ok(Watcher {
                root: root.to_path_buf(),
                pending,
                _inner: inner,
            })
        }
    }

    /// 变化通知是否可靠：本机目录使用系统监视器为真，`wasm32` 上无外部监视器为假。
    pub fn reliable(&self) -> bool {
        !cfg!(target_arch = "wasm32")
    }

    /// 是否刚超出系统允许的监视数量；同一次只返回一次 `true`。
    pub fn take_limit(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        return false;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut pending.limit)
        }
    }

    /// 返回被监视的根目录。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 取走并清空累积的变化，其中的 `paths` 已排序。
    pub fn take(&self) -> Changes {
        #[cfg(target_arch = "wasm32")]
        return Changes::default();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            let mut paths: Vec<PathBuf> = pending.paths.drain().collect();
            paths.sort();
            let rescan = std::mem::take(&mut pending.rescan);
            pending.woken = false;
            Changes { paths, rescan }
        }
    }
}

/// `path` 是否位于文件树、⌘P 和全局搜索都忽略的目录中（如 `.git`，见 `HIDDEN`）。
///
/// 版本库操作会在这些目录中一次改动大量文件，因此在收集阶段直接丢弃。
#[cfg(not(target_arch = "wasm32"))]
fn hidden(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|relative| {
        relative
            .components()
            .any(|c| HIDDEN.contains(&c.as_os_str().to_string_lossy().as_ref()))
    })
}

#[cfg(test)]
mod tests;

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
    review: bool,
    paths: HashSet<PathBuf>,
    rescan: bool,
    // Wake review without requesting a whole-tree rescan on a commit.
    refs_changed: bool,
    /// 是否超出了系统允许的监视数量且尚未告知用户。
    limit: bool,
    /// 收集到第一条变化后是否已唤醒过界面线程；在 [`Watcher::take`] 取走之前不再重复唤醒。
    woken: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl Pending {
    /// 记录发生变化的路径 `paths`（`base` 是打开的目录）。
    fn add_paths(&mut self, base: &Path, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            if self.review
                && path
                    .strip_prefix(base)
                    .is_ok_and(|rel| rel == Path::new(".git/HEAD"))
            {
                // Reconcile branch changes even when the tree itself is unchanged.
                self.rescan = true;
            } else if !hidden(base, &path) {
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
        let due = !self.woken
            && (self.rescan || self.refs_changed || self.limit || !self.paths.is_empty());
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
    inner: Inner,
}

#[cfg(not(target_arch = "wasm32"))]
enum Inner {
    Local { _watcher: RecommendedWatcher },
    Remote(remote::Monitor),
}

#[cfg(not(target_arch = "wasm32"))]
mod remote {
    use super::*;
    use plinth_backend::remote::{Exec, Stopper};
    use std::io::{BufRead, BufReader, Read};
    use std::sync::atomic::{AtomicU8, Ordering};

    const STARTING: u8 = 0;
    const LIVE: u8 = 1;
    const STOPPED: u8 = 2;

    pub(super) struct Monitor {
        state: Arc<AtomicU8>,
        stop: Stopper,
    }

    impl Monitor {
        pub(super) fn start(
            root: &Path,
            at: plinth_backend::Location,
            shared: Arc<Mutex<Pending>>,
            wake: impl Fn() + Send + 'static,
        ) -> std::io::Result<Self> {
            let cmd = Exec::this_server().arg("watch").arg(&at.path);
            let running = plinth_backend::remote::spawn(root, &cmd)?;
            let stop = running.stopper();
            let state = Arc::new(AtomicU8::new(STARTING));
            let current = state.clone();
            let base = root.to_path_buf();
            std::thread::Builder::new()
                .name("plinth-watch".into())
                .spawn(move || {
                    let mut input = BufReader::new(running);
                    let mut message = Vec::new();
                    loop {
                        message.clear();
                        // 限制截断或缺失 NUL 的报告，断流后要求重扫。
                        let read = input.by_ref().take(1 << 20).read_until(0, &mut message);
                        if !matches!(read, Ok(n) if n>0) || message.pop() != Some(0) {
                            break;
                        }
                        if current.load(Ordering::Acquire) == STOPPED {
                            return;
                        }
                        let mut pending = shared.lock().unwrap_or_else(PoisonError::into_inner);
                        match message.split_first() {
                            Some((b'S', _)) => {
                                if current
                                    .compare_exchange(
                                        STARTING,
                                        LIVE,
                                        Ordering::AcqRel,
                                        Ordering::Acquire,
                                    )
                                    .is_err()
                                {
                                    return;
                                }
                                pending.rescan = true;
                            }
                            Some((b'P', raw)) => {
                                if let Some(path) =
                                    crate::workspace::listing::checked_path(&base, &at.target, raw)
                                {
                                    pending.add_paths(&base, [path]);
                                }
                            }
                            Some((b'E', _)) => {
                                pending.limit = true;
                                pending.rescan = true;
                            }
                            Some((b'R', _)) => pending.rescan = true,
                            _ => continue,
                        }
                        if pending.wake_due() {
                            drop(pending);
                            wake();
                        }
                    }
                    if current.swap(STOPPED, Ordering::AcqRel) != STOPPED {
                        let mut pending = shared.lock().unwrap_or_else(PoisonError::into_inner);
                        pending.rescan = true;
                        if pending.wake_due() {
                            drop(pending);
                            wake();
                        }
                    }
                })?;
            Ok(Self { state, stop })
        }

        pub(super) fn live(&self) -> bool {
            self.state.load(Ordering::Acquire) == LIVE
        }
    }

    impl Drop for Monitor {
        fn drop(&mut self) {
            self.state.store(STOPPED, Ordering::Release);
            self.stop.stop();
        }
    }
}

enum WatchScope {
    #[cfg(not(target_arch = "wasm32"))]
    File,
    Folder,
    Review,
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
        Self::start_with_review(root, false, wake)
    }

    /// Watch Git HEAD and refs only for a workspace with external review enabled.
    ///
    /// # Errors
    /// Reports errors starting the main folder watcher.
    pub fn start_with_review(
        root: &Path,
        review: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Watcher, String> {
        Self::start_scoped(
            root,
            if review {
                WatchScope::Review
            } else {
                WatchScope::Folder
            },
            wake,
        )
    }

    /// 只报告指定本地文件的变化。非递归地监听父目录，原子替换后仍能收到通知。
    ///
    /// # Errors
    /// 无法监视父目录时返回错误，调用方仍须在使用文件前复核版本。
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start_file(
        path: &Path,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Watcher, String> {
        Self::start_scoped(path, WatchScope::File, wake)
    }

    fn start_scoped(
        root: &Path,
        scope: WatchScope,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Watcher, String> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (wake, scope);
            Ok(Watcher {
                root: root.to_path_buf(),
            })
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let single = matches!(scope, WatchScope::File);
            let review = matches!(scope, WatchScope::Review);
            let pending = Arc::new(Mutex::new(Pending {
                review,
                ..Default::default()
            }));
            let shared = Arc::clone(&pending);
            if let Some(at) = plinth_backend::locate(root) {
                if single {
                    return Err(std::io::Error::from(std::io::ErrorKind::Unsupported).to_string());
                }
                let watcher =
                    remote::Monitor::start(root, at, shared, wake).map_err(|e| e.to_string())?;
                return Ok(Watcher {
                    root: root.to_path_buf(),
                    pending,
                    inner: Inner::Remote(watcher),
                });
            }
            let base = root.to_path_buf();
            // Linked worktrees and repository subfolders have their HEAD
            // outside the watched tree. Watch its parent to survive replacement
            // by an atomic HEAD.lock rename. Ignore all other Git metadata.
            let extra_head = review
                .then(|| crate::git::revisions::head_path(root))
                .flatten()
                .filter(|head| head != &root.join(".git/HEAD"))
                .and_then(|head| plinth_config::files::canonicalize(head.parent()?).ok())
                .map(|dir| dir.join("HEAD"));
            let head_path = extra_head.clone();
            let common = review
                .then(|| crate::git::revisions::common_dir(root))
                .flatten()
                .and_then(|dir| plinth_config::files::canonicalize(&dir).ok());
            let refs = common.clone();

            let mut inner =
                notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                    let mut pending = shared.lock().unwrap_or_else(PoisonError::into_inner);
                    match event {
                        Ok(event) if event.need_rescan() => pending.rescan = true,
                        // 打开、读取文件不算变化。
                        Ok(event) if matches!(event.kind, EventKind::Access(_)) => return,
                        Ok(event) if single => {
                            if event.paths.iter().any(|path| base.starts_with(path)) {
                                pending.paths.insert(base.clone());
                            }
                        }
                        Ok(event) => {
                            if head_path
                                .as_ref()
                                .is_some_and(|head| event.paths.contains(head))
                            {
                                pending.rescan = true;
                            }
                            if let Some(dir) = &refs {
                                pending.refs_changed |= event.paths.iter().any(|p| {
                                    p.strip_prefix(dir).is_ok_and(|rel| {
                                        rel == Path::new("packed-refs")
                                            || rel.starts_with("refs/heads")
                                                && p.extension().is_none_or(|e| e != "lock")
                                    })
                                });
                            }
                            pending.add_paths(
                                &base,
                                event.paths.into_iter().filter(|path| {
                                    path.starts_with(&base)
                                        && !head_path.as_ref().is_some_and(|head| head == path)
                                }),
                            );
                        }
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
            let (path, mode) = if single {
                (root.parent().unwrap_or(root), RecursiveMode::NonRecursive)
            } else {
                (root, RecursiveMode::Recursive)
            };
            inner.watch(path, mode).map_err(|e| e.to_string())?;
            if let Some(dir) = extra_head.as_deref().and_then(Path::parent)
                && !dir.starts_with(root)
                && inner.watch(dir, RecursiveMode::NonRecursive).is_err()
            {
                // Keep the primary watcher live. Focus checks can retry HEAD.
                pending.lock().unwrap_or_else(PoisonError::into_inner).limit = true;
            }
            if let Some(dir) = common.filter(|dir| !dir.starts_with(root)) {
                // Shared refs of linked worktrees live outside both the notes
                // and the worktree-specific Git directory.
                if extra_head.as_deref().and_then(Path::parent) != Some(dir.as_path()) {
                    let _ = inner.watch(&dir, RecursiveMode::NonRecursive);
                }
                let _ = inner.watch(&dir.join("refs/heads"), RecursiveMode::Recursive);
            }
            Ok(Watcher {
                root: root.to_path_buf(),
                pending,
                inner: Inner::Local { _watcher: inner },
            })
        }
    }

    /// 本机监视器创建后可靠，远端监视器从收到启动确认到断流期间可靠。
    pub fn reliable(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if let Inner::Remote(watcher) = &self.inner {
            return watcher.live();
        }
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

    /// 返回监视的根目录或单个文件。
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
            pending.refs_changed = false;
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

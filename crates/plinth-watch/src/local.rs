//! 编辑器与通知转发进程共享平台选择、失效状态和附加目录管理。

use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::sync::Arc;

#[cfg(target_os = "macos")]
use super::macos;
use notify::{ErrorKind, RecursiveMode, Watcher as _};

#[cfg(target_os = "macos")]
type Handler = Arc<dyn Fn(notify::Result<notify::Event>, bool) + Send + Sync>;

/// 编辑器和服务进程共用的本地监视器。释放时停止监视。
pub struct LocalWatcher(Backend);

enum Backend {
    Native(notify::RecommendedWatcher),
    #[cfg(target_os = "macos")]
    Kqueue {
        root: macos::Monitor,
        extra: std::collections::HashMap<PathBuf, macos::Monitor>,
        handler: Handler,
    },
}

// notify 8.2.1 将 FSEventStreamStart 失败映射为这个通用错误。
// 不得把无效路径、权限错误等当作后端不可用。
fn fsevents_unavailable(error: &notify::Error) -> bool {
    cfg!(target_os = "macos")
        && matches!(&error.kind, ErrorKind::Generic(s) if s == "unable to start FSEvent stream")
}

impl LocalWatcher {
    /// 递归监视目录，或者监视单个文件及其原子替换。回调第二个参数表示监视是否永久中断。
    ///
    /// # Errors
    /// 无法完整注册指定范围时返回错误。
    pub fn start(
        path: &Path,
        single: bool,
        config: notify::Config,
        handler: impl Fn(notify::Result<notify::Event>, bool) + Send + Sync + 'static,
    ) -> notify::Result<Self> {
        let (root, mode) = if single {
            (path.parent().unwrap_or(path), RecursiveMode::NonRecursive)
        } else {
            (path, RecursiveMode::Recursive)
        };
        #[cfg(target_os = "macos")]
        let handler: Handler = Arc::new(handler);
        #[cfg(target_os = "macos")]
        let backup = handler.clone();
        let mut native =
            notify::RecommendedWatcher::new(move |event| handler(event, false), config)?;
        match native.watch(root, mode) {
            Ok(()) => Ok(Self(Backend::Native(native))),
            #[cfg(target_os = "macos")]
            Err(error) if fsevents_unavailable(&error) => {
                drop(native);
                let handler = backup.clone();
                let monitor =
                    macos::Monitor::start(root, single.then_some(path), move |event, stopped| {
                        backup(event, stopped)
                    })?;
                Ok(Self(Backend::Kqueue {
                    root: monitor,
                    extra: std::collections::HashMap::new(),
                    handler,
                }))
            }
            Err(error) => Err(error),
        }
    }

    /// 附加目录是可选的，只有根目录也失去监视时才结束进程。
    pub(super) fn set_extra(&mut self, path: &Path, watch: bool) -> notify::Result<()> {
        match &mut self.0 {
            Backend::Native(native) => {
                let result = if watch {
                    native.watch(path, RecursiveMode::Recursive)
                } else {
                    native.unwatch(path)
                };
                // macOS 修改监视范围会重启整条流。
                if let Err(error) = result
                    && fsevents_unavailable(&error)
                {
                    return Err(error);
                }
            }
            #[cfg(target_os = "macos")]
            Backend::Kqueue { extra, handler, .. } => {
                if !watch {
                    extra.remove(path);
                } else if let std::collections::hash_map::Entry::Vacant(entry) =
                    extra.entry(path.to_owned())
                {
                    let handler = handler.clone();
                    if let Ok(monitor) =
                        macos::Monitor::start(entry.key(), None, move |event, stopped| {
                            handler(event, stopped)
                        })
                    {
                        entry.insert(monitor);
                    }
                }
            }
        }
        Ok(())
    }

    /// 后备监视器在运行中遇到无法继续监视的错误时返回假。
    pub fn reliable(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Backend::Kqueue { root, .. } = &self.0 {
            return root.live();
        }
        true
    }
}

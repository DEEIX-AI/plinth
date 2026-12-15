//! 工作区 `.plinth/` 目录布局、安全路径归一化和本机写锁。
//!
//! 规范见 `docs/specs/workspace-spec.md`：`.md` 正文保持纯净，工作区数据按共享配置（`config.json`）、
//! 按文档分片的伴生归属数据（`attribution/`）和可丢弃本机缓存（`cache/`）三层物理隔离；
//! 进程间并发写锁保存在本机状态目录的 `locks/` 中，不写入工作区目录。

#[cfg(not(target_arch = "wasm32"))]
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use plinth_core::hash::fnv;

use crate::files::{canonicalize, state_dir, write_atomic};

/// 工作区元数据目录名。
pub const WORKSPACE_DIR: &str = ".plinth";

/// `.plinth/` 目录布局与归属元数据规范版本。
pub const WORKSPACE_SPEC_VERSION: u32 = 1;

/// 单个 sidecar 元数据文件的最大读取字节数（4 MiB），防止异常或恶意大文件阻塞编辑。
pub const MAX_SIDECAR_BYTES: usize = 4 * 1024 * 1024;

/// 首次初始化 `.plinth/` 时写入 `.plinth/.gitignore` 的默认内容。
///
/// 仅在 `.plinth/.gitignore` 不存在时写入一次；用户后续修改或删除均不再覆盖。
pub const DEFAULT_GITIGNORE: &str =
    "# Plinth: 本机缓存、历史对象与临时文件，不进 git\ncache/\nhistory/\n*.tmp\n*.bak\n.DS_Store\n";

/// 工作区 `.plinth/` 目录布局与安全路径解析器。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceLayout {
    root: PathBuf,
}

impl WorkspaceLayout {
    /// 基于工作区根目录创建布局对象，尽量规范化根路径以便可靠判断路径越界。
    pub fn new(root: impl AsRef<Path>) -> Self {
        let root = canonicalize(root.as_ref()).unwrap_or_else(|_| root.as_ref().to_path_buf());
        Self { root }
    }

    /// 返回规范化后的工作区根目录。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 返回 `.plinth/` 目录路径。
    pub fn plinth_dir(&self) -> PathBuf {
        self.root.join(WORKSPACE_DIR)
    }

    /// 返回项目配置文件 `.plinth/config.json` 的路径。
    pub fn config_path(&self) -> PathBuf {
        self.plinth_dir().join("config.json")
    }

    /// 返回工作区忽略文件 `.plinth/.gitignore` 的路径。
    pub fn gitignore_path(&self) -> PathBuf {
        self.plinth_dir().join(".gitignore")
    }

    /// 返回 AI 归属 sidecar 目录 `.plinth/attribution/` 的路径。
    pub fn attribution_dir(&self) -> PathBuf {
        self.plinth_dir().join("attribution")
    }

    /// 返回本机可丢弃缓存目录 `.plinth/cache/` 的路径。
    pub fn cache_dir(&self) -> PathBuf {
        self.plinth_dir().join("cache")
    }

    /// 返回工作区轻量版本历史目录 `.plinth/history/` 的路径。
    pub fn history_dir(&self) -> PathBuf {
        self.plinth_dir().join("history")
    }

    /// 返回工作区历史内容寻址对象目录 `.plinth/history/objects/` 的路径。
    pub fn history_objects_dir(&self) -> PathBuf {
        self.history_dir().join("objects")
    }

    /// 返回工作区按设备分片的历史事件日志目录 `.plinth/history/events/` 的路径。
    pub fn history_events_dir(&self) -> PathBuf {
        self.history_dir().join("events")
    }

    /// 返回用于 `diff` 重映射的本机基线目录 `.plinth/cache/baselines/` 的路径。
    pub fn baselines_dir(&self) -> PathBuf {
        self.cache_dir().join("baselines")
    }

    /// 返回当前工作区的稳定标识（16 位小写十六进制 `FNV-1a` 哈希）。
    pub fn workspace_id(&self) -> String {
        hex_fnv(self.root.to_string_lossy().as_bytes())
    }

    /// 返回归一化相对路径对应的文档分片标识（16 位小写十六进制 `FNV-1a` 哈希）。
    pub fn doc_id(relative: &str) -> String {
        hex_fnv(relative.as_bytes())
    }

    /// 把工作区内的绝对或相对路径归一化为 POSIX 风格相对路径（如 `notes/draft.md`）。
    ///
    /// 拒绝工作区外部路径、包含 `..` 的路径、空路径以及指向 `.plinth/` 内部的路径。
    pub fn normalize_relative(&self, path: &Path) -> Option<String> {
        let rel = if path.is_absolute() {
            strip_workspace_root(&self.root, path)?
        } else {
            path.to_path_buf()
        };

        let mut segments = Vec::new();
        for component in rel.components() {
            match component {
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
                Component::Normal(part) => {
                    let text = part.to_str()?;
                    if !text.is_empty() {
                        segments.push(text);
                    }
                }
            }
        }

        if segments.is_empty() || segments[0] == WORKSPACE_DIR {
            return None;
        }
        Some(segments.join("/"))
    }

    /// 返回相对路径 `relative` 对应的 AI 归属 sidecar 文件路径；路径非法或越界时返回 `None`。
    pub fn attribution_path(&self, relative: &str) -> Option<PathBuf> {
        let normalized = self.normalize_relative(Path::new(relative))?;
        Some(
            self.attribution_dir()
                .join(format!("{}.json", Self::doc_id(&normalized))),
        )
    }

    /// 返回相对路径 `relative` 对应的本机基线缓存文件路径；路径非法或越界时返回 `None`。
    pub fn baseline_path(&self, relative: &str) -> Option<PathBuf> {
        let normalized = self.normalize_relative(Path::new(relative))?;
        Some(
            self.baselines_dir()
                .join(format!("{}.txt", Self::doc_id(&normalized))),
        )
    }

    /// 确保 `.plinth/` 目录已初始化；仅在首次创建 `.plinth/` 时写入默认 `.gitignore` 规则。
    ///
    /// # Errors
    ///
    /// 创建 `.plinth/` 目录或原子写入 `.plinth/.gitignore` 失败时返回 `std::io::Error`。
    pub fn ensure_initialized(&self) -> std::io::Result<()> {
        let dir = self.plinth_dir();
        let is_new = !plinth_backend::fs::exists(&dir);
        plinth_backend::fs::create_dir_all(&dir)?;
        let ignore = self.gitignore_path();
        if is_new && !plinth_backend::fs::exists(&ignore) {
            write_atomic(&ignore, DEFAULT_GITIGNORE)?;
        }
        Ok(())
    }

    /// 返回本机写锁文件路径（位于用户本机状态目录 `locks/<workspace-id>.lock`）。
    pub fn lock_path(&self) -> Option<PathBuf> {
        let dir = std::env::var_os("PLINTH_LOCK_DIR")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .or_else(|| state_dir().map(|dir| dir.join("locks")))?;
        Some(dir.join(format!("{}.lock", self.workspace_id())))
    }

    /// 阻塞获取本机工作区写锁；释放返回的 [`WorkspaceLock`] 即解锁。
    ///
    /// # Errors
    ///
    /// 无法确定本机状态目录、创建锁文件或加锁失败时返回 `std::io::Error`。
    pub fn acquire_lock(&self) -> std::io::Result<WorkspaceLock> {
        let path = self.lock_path().ok_or_else(|| {
            Error::new(
                ErrorKind::NotFound,
                "cannot determine local state directory for workspace lock",
            )
        })?;
        Self::acquire_lock_at(&path)
    }

    /// 尝试非阻塞获取本机工作区写锁；已被其他进程持有时返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 无法确定本机状态目录、创建锁文件或加锁发生非争用错误时返回 `std::io::Error`。
    pub fn try_acquire_lock(&self) -> std::io::Result<Option<WorkspaceLock>> {
        let path = self.lock_path().ok_or_else(|| {
            Error::new(
                ErrorKind::NotFound,
                "cannot determine local state directory for workspace lock",
            )
        })?;
        Self::try_acquire_lock_at(&path)
    }

    /// 在指定锁文件路径上阻塞获取独占写锁（主要用于测试或自定义锁目录）。
    ///
    /// # Errors
    ///
    /// 创建锁文件或加锁失败时返回 `std::io::Error`。
    pub fn acquire_lock_at(path: &Path) -> std::io::Result<WorkspaceLock> {
        #[cfg(target_arch = "wasm32")]
        return Ok(WorkspaceLock {
            path: path.to_path_buf(),
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            let file = open_lock_file(path)?;
            file.lock()?;
            Ok(WorkspaceLock {
                file,
                path: path.to_path_buf(),
            })
        }
    }

    /// 在指定锁文件路径上尝试非阻塞获取独占写锁；已被占用时返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 创建锁文件或加锁发生非争用错误时返回 `std::io::Error`。
    pub fn try_acquire_lock_at(path: &Path) -> std::io::Result<Option<WorkspaceLock>> {
        #[cfg(target_arch = "wasm32")]
        return Ok(Some(WorkspaceLock {
            path: path.to_path_buf(),
        }));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let file = open_lock_file(path)?;
            match file.try_lock() {
                Ok(()) => Ok(Some(WorkspaceLock {
                    file,
                    path: path.to_path_buf(),
                })),
                Err(TryLockError::WouldBlock) => Ok(None),
                Err(TryLockError::Error(err)) => Err(err),
            }
        }
    }
}

/// 持有的本机工作区独占写锁，作用域结束时自动释放。
#[derive(Debug)]
pub struct WorkspaceLock {
    #[cfg(not(target_arch = "wasm32"))]
    file: File,
    path: PathBuf,
}

impl WorkspaceLock {
    /// 返回锁文件所在的本机路径。
    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for WorkspaceLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// 计算字节切片的 64 位 `FNV-1a` 小写十六进制摘要（固定 16 字符）。
fn hex_fnv(bytes: &[u8]) -> String {
    format!("{:016x}", fnv(bytes.iter().copied()))
}

/// 打开或创建锁文件，不截断原有内容。
#[cfg(not(target_arch = "wasm32"))]
fn open_lock_file(path: &Path) -> std::io::Result<File> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

/// 将工作区内的绝对路径转为相对工作区根的路径；在工作区之外时返回 `None`。
fn strip_workspace_root(root: &Path, path: &Path) -> Option<PathBuf> {
    if let Ok(rel) = path.strip_prefix(root) {
        return Some(rel.to_path_buf());
    }
    let resolved = resolve_with_existing_ancestor(path);
    resolved.strip_prefix(root).ok().map(Path::to_path_buf)
}

/// 当目标文件尚未落盘时，规范化其最深层已存在的父目录并拼回尾部路径。
fn resolve_with_existing_ancestor(path: &Path) -> PathBuf {
    if let Ok(canon) = canonicalize(path) {
        return canon;
    }
    let mut current = path;
    let mut tail = Vec::new();
    while let Some(name) = current.file_name() {
        tail.push(name.to_os_string());
        let Some(parent) = current.parent() else {
            break;
        };
        if let Ok(canon) = canonicalize(parent) {
            let mut out = canon;
            for part in tail.into_iter().rev() {
                out.push(part);
            }
            return out;
        }
        current = parent;
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests;

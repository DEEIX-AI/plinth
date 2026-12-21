//! 工作区 `.plinth/` 目录布局、安全路径归一化和本机写锁。
//!
//! 工作区只存放项目配置和忽略规则。旧版历史只读兼容。
//! 进程间并发写锁保存在本机运行时目录的 `locks/` 中，不写入工作区目录。
//! 普通打开、移动、保存不应创建 `.plinth/`。显式保存项目设置时才写入共享目录，
//! 同步仅收录直接子文件 config.json 和 .gitignore。项目配置按白名单读取，不能授权
//! 外部命令。保留旧 attribution、history 和 cache/baselines，避免破坏旧版本回滚。
//! 本机锁按规范化根目录区分，无法阻止外部工具改写。提交前仍须复核磁盘版本。

#[cfg(not(target_arch = "wasm32"))]
use std::fs::File;
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use plinth_core::hash::fnv;

use crate::files::{self, canonicalize};

/// 工作区元数据目录名。
pub const WORKSPACE_DIR: &str = ".plinth";

/// 工作区目录布局版本。
pub const WORKSPACE_SPEC_VERSION: u32 = 2;

const V1_GITIGNORE: &str =
    "# Plinth: 本机缓存、历史对象与临时文件，不进 git\ncache/\nhistory/\n*.tmp\n*.bak\n.DS_Store\n";

/// 缺失时补建，旧版原样生成的文件升级到此版本。
pub const DEFAULT_GITIGNORE: &str = "# Plinth: 本机缓存、历史对象与临时文件，不进 git\ncache/\nhistory/\nattribution/\n*.tmp\n*.bak\n.DS_Store\n";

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

    /// 与笔记相对路径不同，私有目录和根目录本身也属于工作区。
    pub(crate) fn contains_path(&self, path: &Path) -> bool {
        strip_workspace_root(&self.root, path).is_some()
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

    /// 返回当前工作区的稳定标识（16 位小写十六进制 `FNV-1a` 哈希）。
    pub fn workspace_id(&self) -> String {
        hex_fnv(self.root.to_string_lossy().as_bytes())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn doc_id(relative: &str) -> String {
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

        if segments.is_empty()
            || segments
                .iter()
                .any(|s| s.eq_ignore_ascii_case(WORKSPACE_DIR))
        {
            return None;
        }
        Some(segments.join("/"))
    }

    /// 确保项目配置目录存在，补建缺失的忽略文件。拒绝沿符号链接写入。
    ///
    /// # Errors
    ///
    /// 目录无效或无法写入时返回文件系统错误。
    pub fn ensure_initialized(&self) -> std::io::Result<()> {
        let dir = self.plinth_dir();
        plinth_backend::fs::create_dir_all(&dir)?;
        self.ensure_gitignore()
    }

    /// 打开已有项目时补建或升级默认忽略规则，不为普通目录创建 .plinth。
    pub(crate) fn ensure_gitignore(&self) -> std::io::Result<()> {
        use plinth_backend::fs;
        if !fs::symlink_metadata(self.plinth_dir())?.is_dir() {
            return Err(ErrorKind::InvalidInput.into());
        }
        let path = self.gitignore_path();
        if fs::symlink_metadata(&path).is_ok() {
            // 用户编辑过的规则保持原样。写入临时文件后再次确认，避免覆盖并发修改。
            let stock = |path: &Path| {
                fs::symlink_metadata(self.plinth_dir()).is_ok_and(|m| m.is_dir())
                    && fs::symlink_metadata(path).is_ok_and(|m| {
                        m.is_file() && m.len == V1_GITIGNORE.len() as u64 && !m.cloud_placeholder
                    })
                    && fs::read(path).is_ok_and(|bytes| bytes == V1_GITIGNORE.as_bytes())
            };
            if !stock(&path) {
                return Ok(());
            }
            let validate = |p: &Path| {
                if stock(p) {
                    Ok(())
                } else {
                    Err(ErrorKind::AlreadyExists.into())
                }
            };
            let options = fs::SaveOptions {
                before_publish: Some(&validate),
                ..Default::default()
            };
            return fs::save(&path, &options, |out| {
                out.write_all(DEFAULT_GITIGNORE.as_bytes())
            })
            .map(drop)
            .map_err(Error::other);
        }
        match fs::create_new(path, DEFAULT_GITIGNORE.as_bytes()) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
            other => other,
        }
    }

    /// 返回工作区在本机运行时目录中的写锁路径。
    pub fn lock_path(&self) -> Option<PathBuf> {
        Some(files::locks_dir()?.join(format!("{}.lock", self.workspace_id())))
    }

    fn prepare_lock(&self) -> std::io::Result<PathBuf> {
        let dir = files::locks_dir().ok_or_else(|| Error::from(ErrorKind::NotFound))?;
        files::prepare_locks_dir(&dir)?;
        Ok(dir.join(format!("{}.lock", self.workspace_id())))
    }

    /// 阻塞获取本机工作区写锁；释放返回的 [`WorkspaceLock`] 即解锁。
    ///
    /// # Errors
    ///
    /// 无法确定本机运行时目录、创建锁文件或加锁失败时返回 `std::io::Error`。
    pub fn acquire_lock(&self) -> std::io::Result<WorkspaceLock> {
        let path = self.prepare_lock()?;
        Self::acquire_lock_at(&path)
    }

    /// 尝试非阻塞获取本机工作区写锁；已被其他进程持有时返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 无法确定本机运行时目录、创建锁文件或加锁发生非争用错误时返回 `std::io::Error`。
    pub fn try_acquire_lock(&self) -> std::io::Result<Option<WorkspaceLock>> {
        let path = self.prepare_lock()?;
        Self::try_acquire_lock_at(&path)
    }

    /// 取得写锁，锁竞争统一返回 `WouldBlock`。
    ///
    /// # Errors
    /// 目录不可用、加锁失败或其他写入正在进行。
    pub fn try_write_lock(&self) -> std::io::Result<WorkspaceLock> {
        self.try_acquire_lock()?
            .ok_or_else(|| ErrorKind::WouldBlock.into())
    }

    /// 规范化后按实际锁路径排序和去重。中途失败时释放前面取得的锁。
    ///
    /// # Errors
    /// 任一工作区锁目录不可用、加锁失败或已有其他写入时返回错误。
    pub fn try_write_locks<'a>(
        roots: impl IntoIterator<Item = &'a Path>,
    ) -> std::io::Result<Vec<WorkspaceLock>> {
        let paths = roots
            .into_iter()
            .map(|root| Self::new(root).prepare_lock())
            .collect::<std::io::Result<std::collections::BTreeSet<_>>>()?;
        paths
            .into_iter()
            .map(|path| Self::lock_at(&path, false)?.ok_or_else(|| ErrorKind::WouldBlock.into()))
            .collect()
    }

    /// 在指定锁文件路径上阻塞获取独占写锁（主要用于测试或自定义锁目录）。
    ///
    /// # Errors
    ///
    /// 创建锁文件或加锁失败时返回 `std::io::Error`。
    pub fn acquire_lock_at(path: &Path) -> std::io::Result<WorkspaceLock> {
        Self::lock_at(path, true)?.ok_or_else(|| ErrorKind::WouldBlock.into())
    }

    /// 在指定锁文件路径上尝试非阻塞获取独占写锁；已被占用时返回 `Ok(None)`。
    ///
    /// # Errors
    ///
    /// 创建锁文件或加锁发生非争用错误时返回 `std::io::Error`。
    pub fn try_acquire_lock_at(path: &Path) -> std::io::Result<Option<WorkspaceLock>> {
        Self::lock_at(path, false)
    }

    fn lock_at(path: &Path, blocking: bool) -> std::io::Result<Option<WorkspaceLock>> {
        #[cfg(target_arch = "wasm32")]
        let _ = blocking;
        #[cfg(not(target_arch = "wasm32"))]
        let file = {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let Some(file) = files::lock_file(path, blocking)? else {
                return Ok(None);
            };
            file
        };
        Ok(Some(WorkspaceLock {
            #[cfg(not(target_arch = "wasm32"))]
            file,
            path: path.to_path_buf(),
        }))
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

/// 将工作区内的绝对路径转为相对工作区根的路径；在工作区之外时返回 `None`。
fn strip_workspace_root(root: &Path, path: &Path) -> Option<PathBuf> {
    if let Ok(rel) = path.strip_prefix(root) {
        return Some(rel.to_path_buf());
    }
    let resolved = resolve_with_existing_ancestor(path);
    resolved.strip_prefix(root).ok().map(Path::to_path_buf)
}

/// 当目标文件尚未落盘时，规范化其最深层已存在的父目录并拼回尾部路径。
pub(crate) fn resolve_with_existing_ancestor(path: &Path) -> PathBuf {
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

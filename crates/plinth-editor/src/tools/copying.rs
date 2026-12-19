//! 复制文件和目录的过程：逐项复制，以及供界面读取的进度和取消的入口。

#[cfg(not(target_arch = "wasm32"))]
mod moving;
#[cfg(test)]
mod tests;

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use plinth_backend::fs::{self, Kind};

/// 一次复制的进度和取消的入口：执行复制的线程写入，界面线程读取和取消。
#[derive(Debug, Default)]
pub struct Copying {
    cancelled: AtomicBool,
    /// 正在复制的一项已复制的字节数。
    copied: AtomicU64,
    /// 正在复制的一项的名字；它是单个文件时还有文件的大小（字节）。
    item: Mutex<(String, Option<u64>)>,
}

impl Copying {
    /// 取消：正在复制的一项停止并删除已复制出的部分，此前复制完的各项保留。
    ///
    /// 文件在同一台机器上复制时由那台机器一次复制完，复制完这个文件之后才停止。
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// 是否已取消。
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// 正在复制的一项已复制的字节数。
    pub fn copied(&self) -> u64 {
        self.copied.load(Ordering::Relaxed)
    }

    /// 正在复制的一项的名字，以及它是单个文件时的大小（字节）；目录的大小事先不知道。
    pub fn item(&self) -> (String, Option<u64>) {
        self.item
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// 开始复制名为 `name` 的一项；`size` 是它作为单个文件的大小。
    fn begin(&self, name: String, size: Option<u64>) {
        *self.item.lock().unwrap_or_else(PoisonError::into_inner) = (name, size);
        self.copied.store(0, Ordering::Relaxed);
    }

    /// 记下新复制的 `bytes` 字节，返回是否继续复制。
    fn advance(&self, bytes: u64) -> bool {
        self.copied.fetch_add(bytes, Ordering::Relaxed);
        !self.is_cancelled()
    }
}

/// 复制符号链接的方式：把链接 `from` 复制为 `to`。
pub(crate) type Links = fn(&Path, &Path) -> io::Result<()>;

/// 把 `from` 复制为尚不存在的 `to`：文件复制内容和权限，目录连同其中的内容一起复制，符号链接
/// 按 `links` 复制；进度记入 `copying`。
///
/// # Errors
///
/// 取消或失败只清理本次创建的暂存目录，不碰其他进程刚创建的目标。
pub(crate) fn copy_item(from: &Path, to: &Path, links: Links, copying: &Copying) -> io::Result<()> {
    copy_checked(from, to, links, copying, |_| Ok(()))
}

fn copy_checked(
    from: &Path,
    to: &Path,
    links: Links,
    copying: &Copying,
    verify: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let meta = fs::symlink_metadata(from)?;
    let parent = to.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if meta.is_dir() && crate::canonical_path(parent).starts_with(crate::canonical_path(from)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    copying.begin(
        crate::display_name(from).into_owned(),
        meta.is_file().then_some(meta.len),
    );
    copying.check_cancelled()?;
    // 在目标卷独占暂存目录。复制只写入其内部，最终名字只通过排他改名发布。
    let staging = loop {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = parent.join(format!(".plinth-copy-{}-{seq}", crate::process_id()));
        if dir == to {
            continue;
        }
        match fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let staged = staging.join("item");
    let result = (|| {
        fs::set_mode(&staging, 0o700)?;
        copy_tree(from, &staged, meta.kind, links, copying)?;
        copying.check_cancelled()?;
        verify(&staged)?;
        copying.check_cancelled()?;
        fs::rename_no_replace(&staged, to)
    })();
    let _ = fs::remove_all(staging);
    result
}

impl Copying {
    fn check_cancelled(&self) -> io::Result<()> {
        if self.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }
}

/// 复制种类为 `kind` 的 `from`；目录逐项递归，每一项开始之前检查是否已取消。
fn copy_tree(
    from: &Path,
    to: &Path,
    kind: Kind,
    links: Links,
    copying: &Copying,
) -> io::Result<()> {
    if copying.is_cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if kind.is_symlink() {
        return links(from, to);
    }
    if kind.is_other() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    if !kind.is_dir() {
        let watch = |bytes| copying.advance(bytes);
        return plinth_backend::fs::copy_watched(from, to, &watch).map(drop);
    }
    plinth_backend::fs::create_dir(to)?;
    for entry in plinth_backend::fs::read_dir(from)? {
        let entry = entry?;
        copy_tree(
            &entry.path(),
            &to.join(&entry.name),
            entry.kind,
            links,
            copying,
        )?;
    }
    Ok(())
}

/// 把符号链接 `from` 复制为指向同一目标的符号链接 `to`。
#[cfg(unix)]
pub(crate) fn copy_symlink(from: &Path, to: &Path) -> io::Result<()> {
    plinth_backend::fs::copy_symlink(from, to)
}

/// 其他平台上创建符号链接需要额外权限，复制链接指向的内容。
#[cfg(not(unix))]
pub(crate) fn copy_symlink(from: &Path, to: &Path) -> io::Result<()> {
    plinth_backend::fs::copy(from, to).map(drop)
}

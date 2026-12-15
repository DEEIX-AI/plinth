//! Version of the original bytes, independent of modification time and display encoding.

use super::*;
use sha2::{Digest, Sha256};

/// SHA-256 of a file's exact bytes, including any BOM and original line endings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileRevision([u8; 32]);

impl FileRevision {
    /// Fingerprint a byte buffer already read from the file.
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }

    pub(super) fn utf8(rope: &Rope, bom: bool) -> Self {
        let mut hasher = Sha256::new();
        if bom {
            hasher.update(UTF8_BOM);
        }
        for chunk in rope.chunks() {
            hasher.update(chunk.as_bytes());
        }
        Self(hasher.finalize().into())
    }

    /// Read a bounded file through the native or virtual filesystem.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read in full within the supplied limit.
    pub fn read(path: &Path, limit: u64) -> io::Result<Self> {
        let mut opened = plinth_backend::fs::open(path, 0)?;
        let size = opened.metadata.len;
        if size > limit || !opened.metadata.is_file() {
            return Err(changed());
        }
        let mut hasher = Sha256::new();
        let mut input = opened.reader()?.take(size.saturating_add(1));
        if io::copy(&mut input, &mut hasher)? != size {
            return Err(changed());
        }
        Ok(Self(hasher.finalize().into()))
    }

    pub(crate) fn hex(self) -> String {
        plinth_config::sync::e2ee::hex_encode(&self.0)
    }
}

pub(super) fn changed() -> io::Error {
    io::Error::other(t!("editor-original-changed"))
}

/// The text and its identity must come from the same open file.
pub(super) struct DiskSnapshot {
    pub(super) text: String,
    version: FileRevision,
    mtime: Option<Stamp>,
    len: u64,
}

impl Document {
    pub(super) fn accept_disk_base(&mut self, disk: DiskSnapshot) {
        self.disk_mtime = disk.mtime;
        self.disk_len = disk.len;
        self.disk_revision = Some(disk.version);
        self.disk_base = Some(disk.text);
        self.reviewed = None;
        self.conflict = false;
    }

    /// 读出磁盘上的当前内容（按文档的编码解码），用于和未保存的内容比较。
    ///
    /// # Errors
    ///
    /// 没有路径、读取失败、文件变成二进制、超过大小上限，或是按需读取的大文件时返回 [`OpenError`]。
    pub fn disk_text(&self) -> Result<String, OpenError> {
        self.disk_snapshot().map(|disk| disk.text)
    }

    /// Record exactly the bytes displayed on the disk side of the conflict diff.
    ///
    /// # Errors
    ///
    /// See [`Document::disk_text`].
    pub fn compare_disk_text(&mut self) -> Result<String, OpenError> {
        let disk = self.disk_snapshot()?;
        self.reviewed = Some(disk.version);
        Ok(disk.text)
    }

    pub(super) fn disk_snapshot(&self) -> Result<DiskSnapshot, OpenError> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, t!("editor-file-no-path")))?;
        let too_large = || io::Error::other(t!("editor-large-cannot-compare")).into();
        // 大文件读入时要先把整个文件扫一遍建索引，无法逐行比较，因此先按大小排除。
        if plinth_backend::fs::metadata(path)?.len > LARGE_FILE {
            return Err(too_large());
        }
        let loaded = load_with(path, false, self.encoding, None)?;
        let Some(version) = loaded.disk_revision else {
            return Err(too_large());
        };
        let Some(rope) = loaded.text.rope() else {
            return Err(too_large());
        };
        Ok(DiskSnapshot {
            text: rope.to_string(),
            version,
            mtime: loaded.mtime,
            len: loaded.len,
        })
    }

    /// 解决冲突：保留未保存的修改，下次保存时覆盖磁盘上的内容（之后自动保存也仍然进行）。
    /// 返回是否成功。若用户决定期间文件又变了，保留冲突，等用户重新确认。
    pub fn keep_mine(&mut self) -> bool {
        if !self.conflict {
            return false;
        }
        if self.is_large() {
            let Some(metadata) = self
                .path
                .as_deref()
                .and_then(|p| plinth_backend::fs::metadata(p).ok())
            else {
                return false;
            };
            if self.disk_differs(&metadata) {
                self.mark_conflict(&metadata);
                return false;
            }
            (self.reviewed, self.conflict) = (None, false);
        } else {
            let Ok(disk) = self.disk_snapshot() else {
                return false;
            };
            if self.reviewed != Some(disk.version) {
                // Repeated clicks on an old prompt do not count as reviewing new bytes.
                self.reviewed = None;
                return false;
            }
            self.accept_disk_base(disk);
        }
        self.revision += 1;
        true
    }

    /// Pin the version the first conflict prompt refers to. Watch notifications must
    /// never silently advance that decision while the user is looking at an old diff.
    pub(super) fn mark_conflict(&mut self, metadata: &Metadata) {
        if !self.conflict && !self.is_large() {
            self.reviewed = self
                .path
                .as_deref()
                .and_then(|path| FileRevision::read(path, LARGE_FILE).ok());
        }
        (self.disk_mtime, self.disk_len) = (metadata.modified, metadata.len);
        self.conflict = true;
    }

    pub(super) fn matches_saved_bytes(&self, path: &Path) -> bool {
        self.is_large()
            || self.disk_revision.is_some_and(|revision| {
                FileRevision::read(path, self.disk_len).is_ok_and(|found| found == revision)
            })
    }

    /// A missing file may be explicitly recreated, but a file appearing while
    /// the temporary file is written must not be replaced.
    pub(super) fn save_guard(&self, path: &Path) -> io::Result<Option<FileRevision>> {
        let Some(metadata) = SaveDestination::read(path)?.0 else {
            return Ok(None);
        };
        if self.conflict || self.disk_differs(&metadata) {
            return Err(changed());
        }
        self.disk_revision.map(Some).ok_or_else(changed)
    }
}

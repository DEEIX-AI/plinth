//! Version of the original bytes, independent of modification time and display encoding.

use super::*;
use crate::document::large::{RevisionPoll, RevisionSlot};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};

/// SHA-256 of a file's exact bytes, including any BOM and original line endings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileRevision([u8; 32]);

impl FileRevision {
    /// 传给远端服务端复核的原始字节摘要。
    #[must_use]
    pub fn sha256(self) -> [u8; 32] {
        self.0
    }

    pub(crate) fn from_sha256(digest: [u8; 32]) -> Self {
        Self(digest)
    }

    pub(in crate::document) fn from_digest(hasher: Sha256) -> Self {
        Self(hasher.finalize().into())
    }

    /// 分块读取同一打开句柄，包含 BOM，内存用量不随文件大小增加。
    pub(in crate::document) fn prefix(
        file: &plinth_backend::fs::Handle,
        len: u64,
    ) -> io::Result<Self> {
        Self::extend_prefix(file, len, None)
    }

    /// 追加时只顺序读一遍，在旧长度处先核对原始字节，再沿用同一个摘要状态。
    pub(in crate::document) fn extend_prefix(
        file: &plinth_backend::fs::Handle,
        len: u64,
        previous: Option<(u64, Self)>,
    ) -> io::Result<Self> {
        Self::extend_prefix_cancellable(file, len, previous, None)
    }

    /// 可取消的顺序摘要读取：每读一块前检查 `cancel`，取消时立即返回 `Interrupted`。
    pub(in crate::document) fn extend_prefix_cancellable(
        file: &plinth_backend::fs::Handle,
        len: u64,
        previous: Option<(u64, Self)>,
        cancel: Option<&AtomicBool>,
    ) -> io::Result<Self> {
        let mut hash = Sha256::new();
        let mut offset = 0;
        let mut buf = vec![0; len.clamp(1, 1 << 20) as usize];
        let mut read_to = |hash: &mut Sha256, end: u64| -> io::Result<()> {
            while offset < end {
                if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
                }
                let n = (end - offset).min(buf.len() as u64) as usize;
                if file.read_full(offset, &mut buf[..n])? != n {
                    return Err(changed());
                }
                hash.update(&buf[..n]);
                offset += n as u64;
            }
            Ok(())
        };
        if let Some((old, expected)) = previous {
            read_to(&mut hash, old)?;
            if old > len || Self::from_digest(hash.clone()) != expected {
                return Err(changed());
            }
        }
        read_to(&mut hash, len)?;
        Ok(Self::from_digest(hash))
    }

    /// Fingerprint a byte buffer already read from the file.
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }

    pub(crate) fn utf8(rope: &Rope, bom: bool) -> Self {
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
        let info = plinth_backend::fs::symlink_metadata(path)?;
        if info.len > limit {
            return Err(changed());
        }
        Self::read_at(path, info)
    }

    /// 对扫描时已经取得的文件版本取摘要，避免再次解析路径后接受另一份内容。
    ///
    /// # Errors
    ///
    /// 读取不完整、不是可用的普通文件或身份变化时返回错误。
    pub fn read_at(path: &Path, info: Metadata) -> io::Result<Self> {
        regular_file(&info)?;
        let mut hash = Sha256::new();
        plinth_backend::fs::read_checked(path, info, &mut hash)?;
        Ok(Self::from_digest(hash))
    }

    /// 核对包含原始编码、换行与 BOM 的完整版本。
    ///
    /// # Errors
    ///
    /// 目标不可用、被替换或内容变化时返回错误。
    pub fn verify_at(self, path: &Path, info: Metadata) -> io::Result<()> {
        if Self::read_at(path, info)? != self {
            return Err(changed());
        }
        Ok(())
    }

    /// 返回原始字节摘要的小写十六进制表示，供恢复目录校验内容。
    #[must_use]
    pub fn hex(self) -> String {
        plinth_config::sync::e2ee::hex_encode(&self.0)
    }
}

pub(super) fn changed() -> io::Error {
    io::Error::other(t!("editor-original-changed"))
}

/// 文件版本与字节摘要分开。备份跨重启只保存摘要，进程内的覆盖确认还要核对文件身份。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DiskVersion {
    pub(crate) revision: FileRevision,
    identity: Option<(u64, u64)>,
}

impl DiskVersion {
    pub(super) fn new(metadata: &Metadata, revision: FileRevision) -> Self {
        Self {
            revision,
            identity: metadata.unix.map(|unix| (unix.dev, unix.ino)),
        }
    }

    pub(super) fn same_file(self, metadata: &Metadata) -> bool {
        self.identity == metadata.unix.map(|unix| (unix.dev, unix.ino))
    }

    /// 复核实际文件，既不跟随同名链接，也不以时间戳代替内容。
    pub(super) fn verify(self, path: &Path, len: u64) -> io::Result<()> {
        let info = plinth_backend::fs::symlink_metadata(path)?;
        if info.len != len || !self.same_file(&info) {
            return Err(changed());
        }
        self.revision.verify_at(path, info)
    }
}

/// 打开阶段读取到的磁盘摘要：多段大文件先以 `Pending` 立刻返回首屏，后台完成后按需晋升。
#[derive(Clone, Debug)]
pub(crate) enum LoadedRevision {
    Verified(FileRevision),
    Pending(RevisionSlot),
}

impl LoadedRevision {
    pub(super) fn into_verified(self) -> io::Result<FileRevision> {
        match self {
            Self::Verified(rev) => Ok(rev),
            Self::Pending(slot) => slot.wait(),
        }
    }

    pub(super) fn resolve_in_place(&mut self) -> io::Result<FileRevision> {
        match self {
            Self::Verified(rev) => Ok(*rev),
            Self::Pending(slot) => {
                let rev = slot.wait()?;
                *self = Self::Verified(rev);
                Ok(rev)
            }
        }
    }
}

/// 保存目标期望的原始内容摘要；多段大文件在后台哈希未完成时携带 `Pending(slot)`。
#[derive(Clone)]
pub(crate) enum ExpectedRevision {
    None,
    Verified(FileRevision),
    Pending(RevisionSlot),
}

impl ExpectedRevision {
    pub(super) fn verified(&self) -> Option<FileRevision> {
        match self {
            Self::Verified(rev) => Some(*rev),
            Self::None | Self::Pending(_) => None,
        }
    }

    pub(super) fn resolve(self) -> io::Result<Option<FileRevision>> {
        match self {
            Self::None => Ok(None),
            Self::Verified(rev) => Ok(Some(rev)),
            Self::Pending(slot) => slot.wait().map(Some),
        }
    }
}

pub(super) enum BaselinePromotion {
    Unchanged,
    Promoted,
    Failed,
}

/// 文档持有的磁盘基线：始终保留文件身份 `(dev, ino)` 与单调 `id`，禁止在后台哈希期间退回 `None`。
#[derive(Clone, Debug)]
pub(crate) enum DiskBaseline {
    Verified {
        id: u64,
        version: DiskVersion,
    },
    Pending {
        id: u64,
        identity: Option<(u64, u64)>,
        slot: RevisionSlot,
    },
    Invalidated {
        id: u64,
        identity: Option<(u64, u64)>,
    },
}

impl PartialEq for DiskBaseline {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Verified { id: a, version: va }, Self::Verified { id: b, version: vb }) => {
                a == b && va == vb
            }
            (
                Self::Pending {
                    id: a,
                    identity: ia,
                    ..
                },
                Self::Pending {
                    id: b,
                    identity: ib,
                    ..
                },
            )
            | (
                Self::Invalidated {
                    id: a,
                    identity: ia,
                },
                Self::Invalidated {
                    id: b,
                    identity: ib,
                },
            ) => a == b && ia == ib,
            _ => false,
        }
    }
}

impl Eq for DiskBaseline {}

impl DiskBaseline {
    pub(crate) fn resolved_verified(&self) -> Option<DiskVersion> {
        match self {
            Self::Verified { version, .. } => Some(*version),
            Self::Pending { identity, slot, .. } => match slot.try_get() {
                RevisionPoll::Ready(revision) => Some(DiskVersion {
                    revision,
                    identity: *identity,
                }),
                RevisionPoll::Pending | RevisionPoll::Failed => None,
            },
            Self::Invalidated { .. } => None,
        }
    }

    pub(super) fn identity(&self) -> Option<(u64, u64)> {
        match self {
            Self::Verified { version, .. } => version.identity,
            Self::Pending { identity, .. } | Self::Invalidated { identity, .. } => *identity,
        }
    }

    pub(super) fn same_file(&self, metadata: &Metadata) -> bool {
        self.identity() == metadata.unix.map(|unix| (unix.dev, unix.ino))
    }

    pub(super) fn is_invalidated(&self) -> bool {
        matches!(self, Self::Invalidated { .. })
    }

    pub(super) fn try_promote(&mut self) -> BaselinePromotion {
        let Self::Pending { id, identity, slot } = self else {
            return BaselinePromotion::Unchanged;
        };
        match slot.try_get() {
            RevisionPoll::Pending => BaselinePromotion::Unchanged,
            RevisionPoll::Ready(revision) => {
                *self = Self::Verified {
                    id: *id,
                    version: DiskVersion {
                        revision,
                        identity: *identity,
                    },
                };
                BaselinePromotion::Promoted
            }
            RevisionPoll::Failed => {
                *self = Self::Invalidated {
                    id: *id,
                    identity: *identity,
                };
                BaselinePromotion::Failed
            }
        }
    }
}

/// 弹窗显示时的文档、路径、本地稿及待确认的外部版本。应答只能用于同一份差异。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveConfirmation {
    /// 发起请求的文档。
    pub id: DocumentId,
    path: Option<PathBuf>,
    revision: u64,
    encoding: Encoding,
    reviewed: Option<DiskVersion>,
}

impl SaveConfirmation {
    /// 比较页可以跨帧保留，检查来源时不复制路径，也不访问磁盘。
    pub fn matches(&self, doc: &Document) -> bool {
        self.id == doc.id
            && self.path == doc.path
            && self.revision == doc.revision
            && self.encoding == doc.encoding
            && self.reviewed == doc.reviewed
    }
}

/// The text and its identity must come from the same open file.
pub(super) struct DiskSnapshot {
    pub(super) text: String,
    encoding: Encoding,
    line_ending: LineEnding,
    version: DiskVersion,
    metadata: Metadata,
}

impl DiskSnapshot {
    /// 比较可以显示替换字符，自动合并则必须能按原格式无损写回。
    pub(super) fn can_merge_into(&self, doc: &Document) -> bool {
        if !self.encoding.writable()
            || self.encoding != doc.encoding
            || self.line_ending != doc.line_ending
        {
            return false;
        }
        // 旧编码可能有多个字节序列映射到同一字符，未标记字节序的 UTF-16
        // 重新编码也可能增加 BOM。UTF-8 的 BOM 已由编码枚举区分。
        matches!(self.encoding, Encoding::Utf8 | Encoding::Utf8Bom)
            || self
                .encoding
                .encode(&self.text)
                .is_ok_and(|bytes| FileRevision::of(&bytes) == self.version.revision)
    }
}

impl Document {
    /// 同名、符号链接和硬链接都可能指向当前文档。远端实例号仅在同一主机内比较。
    ///
    /// # Errors
    /// 无法确定现有文件身份时返回错误，不能退回按不同文件处理。
    pub fn shares_file(&self, target: &Path) -> io::Result<bool> {
        let Some(source) = self.path.as_deref() else {
            return Ok(false);
        };
        if source == target || crate::canonical_path(source) == crate::canonical_path(target) {
            return Ok(true);
        }
        #[cfg(not(target_arch = "wasm32"))]
        match (
            plinth_backend::locate(source),
            plinth_backend::locate(target),
        ) {
            (Some(a), Some(b)) if a.target == b.target => {
                let identity = |path: &Path| match plinth_backend::fs::metadata(path) {
                    Ok(info) => Ok(info.unix.map(|m| (m.dev, m.ino))),
                    Err(e) if plinth_backend::fs::is_absent(&e) => Ok(None),
                    Err(e) => Err(e),
                };
                let Some(id) = identity(target)? else {
                    return Ok(false);
                };
                return Ok(identity(source)? == Some(id));
            }
            (None, None) => {}
            _ => return Ok(false),
        }
        let identity = |path: &Path| match plinth_config::files::instance_id(path) {
            Err(e) if plinth_backend::fs::is_absent(&e) => Ok(None),
            other => other,
        };
        // 目标尚不存在时，原路径失效也不能妨碍把内存中的稿件救到新文件。
        let Some(id) = identity(target)? else {
            return Ok(false);
        };
        Ok(identity(source)? == Some(id))
    }

    /// 在显示覆盖或重建提示时记录，收到应答后重新取值比较。
    pub fn save_confirmation(&self) -> SaveConfirmation {
        SaveConfirmation {
            id: self.id,
            path: self.path.clone(),
            revision: self.revision,
            encoding: self.encoding,
            reviewed: self.reviewed,
        }
    }

    /// 同步读写、外部合入和后台保存只在接受磁盘结果时清除对应的提示。
    /// 保存位置由调用方决定，后台写出的版本可能已经不是当前稿。
    pub(super) fn finish_disk_sync(&mut self, mtime: Option<Stamp>, len: u64) {
        if !self.is_dirty() {
            self.recovered_revision = None;
        }
        self.disk_mtime = mtime;
        self.disk_len = len;
        self.cancel_overwrite();
        self.reviewed = None;
        self.conflict = false;
        self.disk_deleted = false;
    }

    /// 非阻塞轮询大文件后台摘要是否已完成；完成后晋升基线，失败则作废基线。
    pub fn poll_disk_revision(&mut self) -> bool {
        self.try_promote_baseline()
    }

    pub(super) fn try_promote_baseline(&mut self) -> bool {
        let Some(base) = &mut self.disk_version else {
            return false;
        };
        match base.try_promote() {
            BaselinePromotion::Unchanged => false,
            BaselinePromotion::Promoted => true,
            BaselinePromotion::Failed => {
                if self.is_dirty() {
                    self.conflict = true;
                }
                true
            }
        }
    }

    /// 当前稿就是已读入或已写出的版本。普通保存保留撤销栈里的外部编辑。
    pub(super) fn mark_current_saved(&mut self, metadata: Metadata, revision: FileRevision) {
        self.mark_current_saved_loaded(metadata, LoadedRevision::Verified(revision));
    }

    pub(super) fn mark_current_saved_loaded(
        &mut self,
        metadata: Metadata,
        revision: LoadedRevision,
    ) {
        self.disk_baseline_id = self.disk_baseline_id.wrapping_add(1);
        let id = self.disk_baseline_id;
        let identity = metadata.unix.map(|unix| (unix.dev, unix.ino));
        self.disk_encoding = self.encoding;
        self.disk_version = Some(match revision {
            LoadedRevision::Verified(rev) => DiskBaseline::Verified {
                id,
                version: DiskVersion::new(&metadata, rev),
            },
            LoadedRevision::Pending(slot) => match slot.try_get() {
                RevisionPoll::Ready(rev) => DiskBaseline::Verified {
                    id,
                    version: DiskVersion::new(&metadata, rev),
                },
                RevisionPoll::Pending => DiskBaseline::Pending { id, identity, slot },
                RevisionPoll::Failed => DiskBaseline::Invalidated { id, identity },
            },
        });
        // 三方合并的 disk_snapshot 只接收普通文件。超限原件仅保留上面的字节摘要，
        // 避免在打开或保存时再复制一份长文。
        self.disk_base = self
            .text
            .rope()
            .filter(|_| self.encoding.writable() && metadata.len <= LARGE_FILE)
            .map(Rope::to_string);
        self.history.mark_saved();
        self.finish_disk_sync(metadata.modified, metadata.len);
    }

    /// 接受外部原文不代表当前稿已保存。仅元数据变动时保留原保存位置。
    pub(super) fn accept_disk_base(&mut self, disk: DiskSnapshot) {
        self.disk_encoding = disk.encoding;
        let same_rev = self
            .disk_version
            .as_ref()
            .and_then(DiskBaseline::resolved_verified)
            .map(|v| v.revision)
            == Some(disk.version.revision);
        if self
            .text
            .rope()
            .is_some_and(|text| *text == disk.text.as_str())
        {
            self.history.mark_saved();
        } else if !same_rev {
            self.history.invalidate_saved();
        }
        self.disk_baseline_id = self.disk_baseline_id.wrapping_add(1);
        self.disk_version = Some(DiskBaseline::Verified {
            id: self.disk_baseline_id,
            version: disk.version,
        });
        // 明确选择保留本地稿也不能让有损预览成为下次三方合并的共同原文。
        self.disk_base = disk.encoding.writable().then_some(disk.text);
        self.finish_disk_sync(disk.metadata.modified, disk.metadata.len);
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
        self.compare_disk().map(|(text, _)| text)
    }

    /// 用同一次读取确定展示的正文和能否撤销，避免再读一次得到另一个版本。
    ///
    /// # Errors
    /// 同 [`Document::disk_text`]。
    pub fn compare_disk(&mut self) -> Result<(String, Encoding), OpenError> {
        let disk = self.disk_snapshot()?;
        self.reviewed = Some(disk.version);
        (self.disk_mtime, self.disk_len) = (disk.metadata.modified, disk.metadata.len);
        Ok((disk.text, disk.encoding))
    }

    /// 在用户操作前复核刚才比较的文件身份与原始字节，不以通知或时间戳代替复核。
    pub fn reviewed_version_is_current(&self) -> bool {
        self.path
            .as_deref()
            .zip(self.reviewed)
            .is_some_and(|(path, version)| version.verify(path, self.disk_len).is_ok())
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
        let Some(rope) = loaded.text.rope() else {
            return Err(too_large());
        };
        let revision = loaded.disk_revision.into_verified()?;
        Ok(DiskSnapshot {
            text: rope.to_string(),
            encoding: loaded.encoding,
            line_ending: loaded.line_ending,
            version: DiskVersion::new(&loaded.metadata, revision),
            metadata: loaded.metadata,
        })
    }

    /// 仅因撤销而暂停写回时，在首次确认时绑定基线。已比较过的版本优先，
    /// 即使后续又收到文件变化通知，也不能改变本次确认的对象。
    pub(super) fn begin_conflict_review(&mut self) -> bool {
        self.try_promote_baseline();
        if !self.conflict && self.reverted_disk_edit() && self.reviewed.is_none() {
            self.reviewed = self
                .disk_version
                .as_ref()
                .and_then(DiskBaseline::resolved_verified);
        }
        self.in_conflict()
    }

    /// 只授予同一文档、路径、修订、编码和外部版本一次写入机会。磁盘基线等落盘后再更新。
    pub fn keep_mine(&mut self) -> bool {
        if !self.begin_conflict_review() {
            return false;
        }
        if self.path.is_none() || self.reviewed.is_none() {
            return false;
        }
        if !self.reviewed_version_is_current() {
            self.reviewed = None;
            self.conflict = true;
            return false;
        }
        self.revision += 1;
        self.approved_overwrite = Some(Box::new(self.save_confirmation()));
        true
    }

    /// 内容或目标变化后，即使回到原来的文字，也必须重新决定。
    pub fn overwrite_approved(&self) -> bool {
        self.approved_overwrite
            .as_deref()
            .is_some_and(|approval| approval.matches(self))
    }

    /// 工作区锁等外层准备失败时同样消耗本次授权，保留原冲突。
    pub fn cancel_overwrite(&mut self) {
        self.approved_overwrite = None;
    }

    pub(super) fn consume_overwrite(&mut self, intent: SaveTarget) -> SaveTarget {
        let approved = intent == SaveTarget::Original && self.overwrite_approved();
        self.cancel_overwrite();
        if approved && let Some(version) = self.reviewed {
            return SaveTarget::Overwrite(version);
        }
        intent
    }

    /// Pin the version the first conflict prompt refers to. Watch notifications must
    /// never silently advance that decision while the user is looking at an old diff.
    pub(super) fn mark_conflict(&mut self, metadata: &Metadata) {
        self.mark_conflict_with(metadata, |path| FileRevision::read(path, OPEN_LIMIT).ok());
    }

    /// 后台保存使用回执中的版本，不再读取一次。重建被抢先时，原来的删除提示也随之失效。
    pub(super) fn mark_conflict_with(
        &mut self,
        metadata: &Metadata,
        revision: impl FnOnce(&Path) -> Option<FileRevision>,
    ) {
        if !self.conflict && self.reviewed.is_none() {
            self.reviewed = self
                .path
                .as_deref()
                .and_then(revision)
                .map(|revision| DiskVersion::new(metadata, revision));
        }
        (self.disk_mtime, self.disk_len) = (metadata.modified, metadata.len);
        self.disk_deleted = false;
        self.conflict = true;
    }

    pub(super) fn matches_saved_bytes(&self, path: &Path) -> bool {
        if self.overwrite_approved() {
            return self
                .reviewed
                .is_some_and(|v| v.verify(path, self.disk_len).is_ok());
        }
        matches!(self.saved_bytes_differ(path), Ok(false))
    }

    pub(super) fn saved_bytes_differ(&self, path: &Path) -> io::Result<bool> {
        let Some(version) = self
            .disk_version
            .as_ref()
            .and_then(DiskBaseline::resolved_verified)
        else {
            return Ok(true);
        };
        Ok(FileRevision::read(path, self.disk_len)? != version.revision)
    }

    pub(super) fn check_failed_save(&mut self, path: &Path) {
        if self.in_conflict() {
            return;
        }
        match SaveDestination::metadata(path) {
            Ok(Some(found))
                if self.disk_deleted
                    || self.disk_differs(&found)
                    || self.saved_bytes_differ(path).unwrap_or(false) =>
            {
                self.mark_conflict(&found);
            }
            Ok(None) => self.set_disk_deleted(true),
            _ => {}
        }
    }

    /// 普通保存绑定已接受的原始字节。只在另存到其他目标时采集该目标自己的版本。
    pub(super) fn save_guard(
        &self,
        path: &Path,
        intent: SaveTarget,
    ) -> io::Result<SaveDestination<'static>> {
        if (intent == SaveTarget::Original && self.disk_deleted)
            || (matches!(intent, SaveTarget::Original | SaveTarget::Recreate) && self.in_conflict())
        {
            return Err(changed());
        }
        let metadata = SaveDestination::metadata(path)?;
        if intent == SaveTarget::Other && self.shares_file(path)? {
            return Err(changed());
        }
        let revision = match (intent, metadata) {
            (SaveTarget::Overwrite(version), Some(info))
                if version.same_file(&info) && info.len == self.disk_len =>
            {
                ExpectedRevision::Verified(version.revision)
            }
            (SaveTarget::Original, Some(found)) if !self.disk_differs(&found) => {
                match self.disk_version.as_ref().ok_or_else(changed)? {
                    DiskBaseline::Verified { version, .. } => {
                        ExpectedRevision::Verified(version.revision)
                    }
                    DiskBaseline::Pending { slot, .. } => match slot.try_get() {
                        RevisionPoll::Ready(rev) => ExpectedRevision::Verified(rev),
                        RevisionPoll::Pending => ExpectedRevision::Pending(slot.clone()),
                        RevisionPoll::Failed => return Err(changed()),
                    },
                    DiskBaseline::Invalidated { .. } => return Err(changed()),
                }
            }
            (SaveTarget::Original, None)
                if !self.disk_deleted
                    && self.disk_version.is_none()
                    && self.disk_mtime.is_none() =>
            {
                ExpectedRevision::None
            }
            (SaveTarget::Recreate | SaveTarget::Other, None) => ExpectedRevision::None,
            (SaveTarget::Other, Some(info)) if info.len <= OPEN_LIMIT => {
                ExpectedRevision::Verified(FileRevision::read_at(path, info)?)
            }
            _ => return Err(changed()),
        };
        Ok(SaveDestination {
            extra_check: None,
            // 远端将“目标缺失”传到发布端。本机保留确认后重建父目录的流程，
            // 临时文件仍经 rename_no_replace 排他发布。
            create_new: metadata.is_none() && plinth_backend::is_remote(path),
            preserve: matches!(intent, SaveTarget::Overwrite(_)),
            metadata,
            revision,
        })
    }
}

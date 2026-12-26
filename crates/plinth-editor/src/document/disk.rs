//! 文档与磁盘文件的同步：保存、另存为、磁盘文件被其他程序修改后的冲突与同步、按指定编码
//! 重新打开、恢复现场时尚未读取的文档，以及读文件和原子写入。

use super::*;

use plinth_backend::fs::{Metadata, SaveError, SaveOptions, Stamp};
use plinth_i18n::t;

use super::progress::{Counted, ReadProgress};

mod append;
mod copy;
pub use copy::SavedCopy;
#[cfg(not(target_arch = "wasm32"))]
mod legacy_large;
#[cfg(not(target_arch = "wasm32"))]
mod markdown;
mod save_job;
mod version;
pub use save_job::{HandedSave, SaveJob, Saved};
pub(crate) use version::{DiskBaseline, DiskVersion, ExpectedRevision, LoadedRevision};
pub use version::{FileRevision, SaveConfirmation};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveTarget {
    Original,
    Overwrite(DiskVersion),
    Recreate,
    Other,
}

/// 自动三方合并磁盘改动的尝试结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoMergeOutcome {
    /// 非重叠修改已自动合并并保留撤销记录。
    Merged,
    /// 存在交叉修改，或用户已撤销合入，保留冲突状态等待人工处理。
    Conflict,
    /// 缺少基线、格式不兼容或无法无损读写，无法自动合并。
    Unavailable,
}

/// Regular text's saved size and timestamp, captured for a background check.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DiskProbe {
    base: DiskVersion,
    modified: Option<Stamp>,
    len: u64,
}

/// 后台检查保留访问错误。只有确认没有目录项，才能显示「重新创建」。
pub struct DiskCheck(io::Result<(Option<Metadata>, Option<FileRevision>)>);

impl DiskCheck {
    /// 监视器只报告比较是否过期，不更新用户正在确认的版本。
    pub fn differs_from(&self, probe: DiskProbe) -> bool {
        let Ok((Some(info), revision)) = &self.0 else {
            return true;
        };
        info.len != probe.len
            || !probe.base.same_file(info)
            || revision.map_or(info.modified != probe.modified, |rev| {
                rev != probe.base.revision
            })
    }

    /// 接受批量读取的一项结果。仅在元数据无法区分版本时读取原始字节。
    pub fn read(path: &Path, found: io::Result<Metadata>, probe: Option<DiskProbe>) -> Self {
        Self(checked_metadata(found).and_then(|metadata| {
            let revision = match (metadata, probe) {
                (Some(info), Some(probe))
                    if probe.len == info.len && probe.base.same_file(&info) =>
                {
                    Some(FileRevision::read_at(path, info)?)
                }
                _ => None,
            };
            Ok((metadata, revision))
        }))
    }
}

fn regular_file(metadata: &Metadata) -> io::Result<()> {
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            t!("editor-disk-not-file"),
        ));
    }
    if metadata.cloud_placeholder {
        return Err(io::Error::other(t!("editor-disk-offline")));
    }
    Ok(())
}

/// 输入来自 `symlink_metadata` 或其批量读取版本。悬空链接仍有目录项。
fn checked_metadata(found: io::Result<Metadata>) -> io::Result<Option<Metadata>> {
    match found {
        Ok(info) => {
            regular_file(&info)?;
            Ok(Some(info))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// [`Document::check_disk`] 的结果。
#[derive(Debug)]
pub enum DiskSync {
    /// 已经就地处理完。
    Done(DiskChange),
    /// 文件暂时不可用，正文和保存基线不变。
    Unavailable(io::Error),
    /// 要读文件（接入追加部分，或者整个重读）：在后台 [`Reread::read`]，读好后交给
    /// [`Document::apply_reread`]。
    Reread(Reread),
}

/// 保存和只改编码都可能不递增正文修订号。三种重读只替换发起时的那份稿件。
#[derive(Debug)]
struct ReadOrigin {
    id: DocumentId,
    path: PathBuf,
    revision: u64,
    encoding: Encoding,
    chosen: Option<Encoding>,
    baseline_id: u64,
    reviewed: Option<DiskVersion>,
}

impl ReadOrigin {
    fn capture(doc: &Document, path: PathBuf) -> Box<Self> {
        Box::new(Self {
            id: doc.id,
            path,
            revision: doc.revision,
            encoding: doc.encoding,
            chosen: doc.chosen,
            baseline_id: doc.disk_baseline_id,
            reviewed: doc.reviewed,
        })
    }

    fn matches(&self, doc: &Document) -> bool {
        self.id == doc.id
            && Some(&self.path) == doc.path.as_ref()
            && self.revision == doc.revision
            && self.encoding == doc.encoding
            && self.chosen == doc.chosen
            && self.baseline_id == doc.disk_baseline_id
            && self.reviewed == doc.reviewed
    }

    fn load(&self) -> Result<Loaded, OpenError> {
        load_chosen(
            &self.path,
            self.chosen,
            self.encoding == Encoding::Binary,
            self.encoding,
        )
    }
}

/// 后台读取任务，可能携带用于增量追加的内容副本。
#[derive(Debug)]
pub struct Reread {
    origin: Box<ReadOrigin>,
    append: Option<append::Append>,
}

impl Reread {
    /// 后台核对原有字节，纯追加时复用原内容，否则整个重读。
    ///
    /// 耗时与文件大小成正比，发出读取时已备好追加部分的内容副本。
    pub fn read(self) -> DiskRead {
        let outcome = match self.append.and_then(|a| a.read(&self.origin.path)) {
            Some(appended) => Outcome::Appended(appended),
            None => Outcome::Loaded(self.origin.load()),
        };
        DiskRead {
            origin: self.origin,
            outcome,
        }
    }
}

/// 后台读好的文件内容，交给 [`Document::apply_reread`]。
pub struct DiskRead {
    origin: Box<ReadOrigin>,
    outcome: Outcome,
}

/// 按用户选择的编码重新读取文件的任务：在后台 [`EncodingReread::read`]，读好后交给
/// [`Document::finish_reopen_with_encoding`]。
#[derive(Debug)]
pub struct EncodingReread {
    encoding: Encoding,
    origin: Box<ReadOrigin>,
}

impl EncodingReread {
    /// 读取文件并按指定编码解码（耗时与文件大小成正比，在后台线程上调用）。
    pub fn read(self) -> EncodingRead {
        let loaded = load_as(&self.origin.path, self.encoding).and_then(|mut loaded| {
            loaded.disk_revision.resolve_in_place()?;
            Ok(loaded)
        });
        EncodingRead {
            loaded,
            encoding: self.encoding,
            origin: self.origin,
        }
    }
}

/// 按用户选择的编码读好的文件内容，见 [`EncodingReread`]。
pub struct EncodingRead {
    encoding: Encoding,
    origin: Box<ReadOrigin>,
    loaded: Result<Loaded, OpenError>,
}

impl EncodingRead {
    /// 用户选择的编码。
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }
}

/// 「使用磁盘版本」要在后台执行的读取和比较，见 [`Document::begin_take_disk_version`]。
pub struct DiskTake {
    origin: Box<ReadOrigin>,
    /// 发起时文档的内容；可以逐行比较、按一次编辑换上新内容时为 `Some`。
    current: Option<Rope>,
    draft: Option<Box<copy::Draft>>,
}

impl DiskTake {
    /// 读取文件，可以逐行比较时算出改动（耗时与文件大小成正比，在后台线程上调用）。
    pub fn read(self) -> DiskTaken {
        let loaded = self.origin.load().and_then(|mut loaded| {
            loaded.disk_revision.resolve_in_place()?;
            Ok(loaded)
        });
        let changes = match (&loaded, &self.current) {
            (Ok(fresh), Some(current))
                if !matches!(fresh.encoding, Encoding::Lossy | Encoding::Binary) =>
            {
                match &fresh.text {
                    Content::Rope(rope) => {
                        let (old, new) = (current.to_string(), rope.to_string());
                        Some(if old == new {
                            Vec::new()
                        } else {
                            diff::line_changes(&old, &new)
                        })
                    }
                    Content::Large(_) => None,
                }
            }
            _ => None,
        };
        let recovery = if loaded.is_ok() && changes.is_none() {
            self.draft
                .map(|draft| Box::new(draft.protect(&self.origin.path, self.origin.encoding)))
        } else {
            None
        };
        DiskTaken {
            recovery,
            origin: self.origin,
            loaded,
            changes,
        }
    }
}

/// 后台读好的磁盘版本，交给 [`Document::finish_take_disk_version`]。
pub struct DiskTaken {
    origin: Box<ReadOrigin>,
    loaded: Result<Loaded, OpenError>,
    /// 从发起时的内容到磁盘内容的逐行改动；无法逐行比较时为 `None`，整个重新读取。
    changes: Option<Vec<plinth_core::Change>>,
    recovery: Option<Box<io::Result<SavedCopy>>>,
}

/// 后台读好的一个文件，见 [`Document::read_any`]。
pub struct Opened {
    config: FileConfig,
    content: OpenedContent,
}

/// 打开时读到了什么。
enum OpenedContent {
    /// 图片：只有修改时间，解码另外做。
    Image(Option<Stamp>),
    /// xlsx 工作簿：只有修改时间，读取另外做。
    Workbook(Option<Stamp>),
    /// docx 文字文档：只有修改时间，读取和转换另外做。
    Docx(Option<Stamp>),
    /// 飞书 / Quiet `DocxXML` 文档：只有修改时间，读取和转换另外做。
    DocxXml(Option<Stamp>),
    /// EPUB 电子书：只有修改时间，读取和转换另外做。
    Epub(Option<Stamp>),
    /// PDF：只有修改时间，读取和渲染另外做。
    Pdf(Option<Stamp>),
    /// 文本，或者打不开的原因。
    Text(Result<Loaded, OpenError>),
}

/// 后台读到了什么。
enum Outcome {
    /// 整个重读的内容。
    Loaded(Result<Loaded, OpenError>),
    /// 核对原有字节后接入了末尾追加的部分。
    Appended(append::Appended),
}

impl Document {
    /// 把文档写回磁盘文件，成功后标记为已保存并清除冲突标记。
    ///
    /// 先写同目录下的临时文件，成功后再改名替换目标文件，不会留下写了一半的文件。
    ///
    /// # Errors
    ///
    /// 文档没有路径或只读、文本含当前编码无法表示的字符、原文件在打开后被其他程序
    /// 修改，或写入失败时返回 `std::io::Error`。
    pub fn save(&mut self) -> io::Result<()> {
        self.save_current(SaveTarget::Original, None)
    }

    /// 当前磁盘基线的原始字节版本，编辑内存稿件不会改变它。
    pub fn disk_revision(&self) -> Option<FileRevision> {
        self.disk_version
            .as_ref()
            .and_then(DiskBaseline::resolved_verified)
            .map(|v| v.revision)
    }

    /// 使用常规保存流程，发布之前额外复核调用方持有的恢复材料。
    ///
    /// # Errors
    /// 与 [`Self::save`] 相同。额外复核失败时不发布新内容。
    pub fn save_with_check(
        &mut self,
        check: impl Fn(&Path) -> io::Result<()> + Sync,
    ) -> io::Result<()> {
        self.save_current(SaveTarget::Original, Some(&check))
    }

    /// 用户确认重建后调用。只允许创建，不覆盖后来出现的同名文件。
    /// 普通本地文件写完返回 `None`，其余返回与 [`Self::begin_save`] 相同的后台任务。
    ///
    /// # Errors
    ///
    /// 目标已存在、正在处理冲突或保存失败。
    pub fn recreate(&mut self) -> io::Result<Option<SaveJob>> {
        let job = self.prepare_save(SaveTarget::Recreate)?;
        if job.is_none() {
            self.save_current(SaveTarget::Recreate, None)?;
        }
        Ok(job)
    }

    fn save_current(
        &mut self,
        intent: SaveTarget,
        check: Option<PublishCheck<'_>>,
    ) -> io::Result<()> {
        let intent = self.consume_overwrite(intent);
        let Some(path) = &self.path else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                t!("editor-file-no-path"),
            ));
        };

        if let Some(reason) = self.unwritable_reason() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, reason));
        }

        // 符号链接写入其指向的文件，不替换链接本身。
        let target = plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.clone());
        self.save_to(&target, intent, check)
    }

    fn save_to(
        &mut self,
        target: &Path,
        intent: SaveTarget,
        check: Option<PublishCheck<'_>>,
    ) -> io::Result<()> {
        let result = self.write_content(target, intent, check);
        if intent != SaveTarget::Other && result.is_err() {
            self.check_failed_save(target);
        }
        let (written, revision, recovery) = result?;
        self.last_recovery = recovery;
        if matches!(intent, SaveTarget::Other | SaveTarget::Overwrite(_)) {
            self.disk_edit = None;
        }
        self.mark_current_saved(written, revision);
        Ok(())
    }

    /// 把文档的内容按当前的编码写到 `path`，文档对应的路径与保存状态不变。
    ///
    /// # Errors
    ///
    /// 文本含当前编码无法表示的字符、大文件的原文件在打开后被其他程序修改，或写入失败时返回
    /// `std::io::Error`。
    pub fn write_copy(&self, path: &Path) -> io::Result<()> {
        let target =
            plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.write_content(&target, SaveTarget::Other, None)
            .map(drop)
    }

    /// 把文档的内容按当前的编码写到 `target`，先写临时文件再改名替换，返回写入后的文件信息。
    fn write_content(
        &self,
        target: &Path,
        intent: SaveTarget,
        check: Option<PublishCheck<'_>>,
    ) -> io::Result<(Metadata, FileRevision, Option<SavedCopy>)> {
        let destination = SaveDestination {
            extra_check: check,
            ..self.save_guard(target, intent)?
        };
        Self::write_snapshot(&self.text, self.encoding, target, destination)
    }

    fn write_snapshot(
        text: &Content,
        encoding: Encoding,
        target: &Path,
        destination: SaveDestination<'_>,
    ) -> io::Result<(Metadata, FileRevision, Option<SavedCopy>)> {
        match text {
            Content::Rope(rope) => write_rope(target, rope, encoding, destination),
            Content::Large(large) => {
                // 改动表中的片段引用原文件的字节范围；原文件被其他程序原地修改后，按这些范围
                // 写出的内容是错误的。
                if large.original_changed() {
                    return Err(io::Error::other(t!("editor-original-changed")));
                }

                write_large(target, large, encoding, destination)
            }
        }
    }

    /// 另存为：换成新路径（语言按新文件名重新识别）并保存。
    ///
    /// 保存失败时文档仍对应原来的路径（语言、`.editorconfig` 也恢复），不会指向一个没有写成的文件。
    ///
    /// # Errors
    ///
    /// 与 [`Document::save`] 相同。
    pub fn save_as(&mut self, path: PathBuf) -> io::Result<()> {
        // 选址或身份检查本身也可能失败，先消耗这次确认。
        let original = self.consume_overwrite(SaveTarget::Original);
        if let Some(reason) = self.unwritable_reason() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, reason));
        }
        // 只有成功写入后才切换关联。核对目标期间仍然需要原路径来识别硬链接。
        let target = crate::canonical_path(&path);
        let intent = if self.shares_file(&target)? {
            original
        } else {
            SaveTarget::Other
        };
        self.save_to(&target, intent, None)?;
        self.set_path(path);
        self.show_markdown_after_path_change();
        Ok(())
    }

    /// 是否能不询问用户直接保存（自动保存）：磁盘文件自上次读写后没有被其他程序修改或删除，
    /// 且文件不是只读的。
    ///
    /// 磁盘文件已被修改即为冲突，需要用户决定保留哪一边；已被删除的文件不会自动写回
    /// （[`Document::deleted_on_disk`]），用户手动保存时由 [`Document::save`] 提示。
    pub fn can_save_quietly(&self) -> bool {
        self.can_attempt_auto_save()
            && self
                .path
                .as_deref()
                .is_some_and(|path| self.matches_saved_bytes(path))
    }

    /// 仅筛选适合发起自动保存的文档。实际写入前仍需在工作区锁内核对正文。
    pub fn can_attempt_auto_save(&self) -> bool {
        !self.disk_deleted
            && !self.in_conflict()
            && self
                .disk_version
                .as_ref()
                .is_none_or(|b| b.resolved_verified().is_some())
            && self.auto_save_path().is_some_and(|path| {
                matches!(SaveDestination::metadata(path), Ok(Some(metadata))
                    if !metadata.readonly && !self.disk_differs(&metadata))
            })
    }

    /// 文件在最近一次读写时还在，现在磁盘上没有了（被其他程序删除、移动、重命名，或切换分支）。
    ///
    /// 这时自动保存不写（[`Document::can_save_quietly`]）：自动保存写回后，删掉的文件重新出现在
    /// 磁盘上，用户无从得知原因。用户自己按保存时先由界面确认后再重建。从来没在磁盘上的
    /// （新建还没保存的、另存为的目标）不算。
    pub fn deleted_on_disk(&self) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        (self.disk_deleted || self.disk_mtime.is_some() || self.disk_version.is_some())
            && matches!(SaveDestination::metadata(path), Ok(None))
    }

    /// 最近一次同步磁盘时是否确认该文件已从磁盘删除。
    pub fn is_deleted_on_disk(&self) -> bool {
        self.disk_deleted
    }

    /// 更新「文件已从磁盘删除」状态标记（由保存或同步状态更新）。
    pub fn set_disk_deleted(&mut self, deleted: bool) {
        if deleted && self.overwrite_approved() {
            // 已授权的原件不存在了。重建必须走独立的确认路径。
            self.cancel_overwrite();
            self.conflict = false;
            self.reviewed = None;
        }
        self.disk_deleted = deleted;
    }

    /// 磁盘文件是否与最近一次读写时不同：修改时间或大小变了。
    ///
    /// 仅比较修改时间不足：有的文件系统时间只精确到 1～2 秒（FAT、exFAT、HFS+、一些网络文件
    /// 系统），保存后同一秒内别的程序再写一次，修改时间可能不变，大小通常会变。最近一次读写时
    /// 文件还不存在（`disk_mtime` 为 `None`）而现在有了，也算不同。
    fn disk_differs(&self, metadata: &Metadata) -> bool {
        metadata.modified != self.disk_mtime
            || metadata.len != self.disk_len
            || (!self.conflict
                && self.disk_version.as_ref().is_some_and(|version| {
                    version.is_invalidated() || !version.same_file(metadata)
                }))
    }

    fn same_saved_content(&self, info: &Metadata, revision: Option<FileRevision>) -> bool {
        self.disk_len == info.len
            && self
                .disk_version
                .as_ref()
                .and_then(DiskBaseline::resolved_verified)
                .is_some_and(|base| base.same_file(info) && Some(base.revision) == revision)
    }

    /// 本地与磁盘存在待确认的差异，包括撤销了已接受的外部修改。
    pub fn in_conflict(&self) -> bool {
        // 确认删除后只能选择重建或关闭。保留原来的冲突标记，文件重现时仍须复核。
        !self.disk_deleted
            && (self.conflict || self.reverted_disk_edit())
            && !self.overwrite_approved()
    }

    /// 只有历史栈顶仍是刚合入的外部修改时，才允许从比较页直接撤销。
    pub fn can_undo_disk_edit(&self) -> bool {
        self.disk_edit
            .as_ref()
            .is_some_and(|edit| !edit.undone && edit.version == self.history.version())
            && !self.is_deleted_on_disk()
            && !self.in_conflict()
            && self.readonly_reason().is_none()
    }

    fn reverted_disk_edit(&self) -> bool {
        self.disk_edit.as_ref().is_some_and(|edit| edit.undone)
    }

    /// 只有跨过合入外部正文的那一笔事务，才改变它的写回限制。
    /// 撤销后另起编辑分支时重做栈会被丢弃，仍需保留限制。
    pub(super) fn crossed_disk_edit(&mut self, version: u64, undo: bool) {
        if let Some(edit) = &mut self.disk_edit
            && edit.version == version
        {
            edit.undone = undo;
            if !self.conflict {
                self.reviewed = None;
            }
        }
    }

    /// 是否在保存时会覆盖其他程序对磁盘文件所做的修改：已经标记为冲突，或者磁盘文件自上次读写后
    /// 又被修改了（文件监视还没来得及通知）。
    ///
    /// 后一种情况同时标记为冲突。
    ///
    /// 没有待处理的冲突时，磁盘上已没有该文件、没有路径时返回 `false`。
    pub fn check_overwrite(&mut self) -> bool {
        if self.overwrite_approved() {
            if self.deleted_on_disk() {
                self.set_disk_deleted(true);
                return false;
            }
            if self
                .path
                .as_deref()
                .is_some_and(|path| self.matches_saved_bytes(path))
            {
                return false;
            }
            self.cancel_overwrite();
        }
        if self.begin_conflict_review() {
            return true;
        }
        let Some(path) = &self.path else {
            return false;
        };
        // 访问失败时让写入前的复核报告具体错误，不能锁定一个从未读到的冲突版本。
        if let Ok(Some(metadata)) = SaveDestination::metadata(path) {
            self.disk_deleted = false;
            if self.in_conflict() {
                return true;
            }
            if !self.is_large() && metadata.len == self.disk_len {
                let Ok(revision) = FileRevision::read_at(path, metadata) else {
                    return false;
                };
                if self.same_saved_content(&metadata, Some(revision)) {
                    self.disk_mtime = metadata.modified;
                    return false;
                }
            } else if !self.disk_differs(&metadata) {
                return false;
            }
            self.mark_conflict(&metadata);
        }
        self.in_conflict()
    }

    /// 解决冲突：换成磁盘上的内容，放弃未保存的修改。
    ///
    /// 在调用的线程上读取和比较；界面线程上用 [`Document::begin_take_disk_version`]，交给后台。
    /// 返回值的含义见 [`Document::finish_take_disk_version`]。
    ///
    /// # Errors
    ///
    /// 读取失败时返回 [`OpenError`]，文档不变。
    pub fn take_disk_version(&mut self) -> Result<bool, OpenError> {
        let Some(take) = self.begin_take_disk_version() else {
            return Ok(false);
        };
        Ok(self.finish_take_disk_version(take.read())?.unwrap_or(false))
    }

    /// 准备「使用磁盘版本」：返回要在后台执行的读取和比较，自身不访问磁盘。
    ///
    /// 文档没有路径时返回 `None`。
    pub fn begin_take_disk_version(&self) -> Option<DiskTake> {
        self.prepare_disk_take(false)
    }

    /// 已保留独立副本的操作无需在后台另存一份；切换前仍须交回有效的副本回执。
    pub fn prepare_disk_take(&self, kept_copy: bool) -> Option<DiskTake> {
        let path = self.path.clone()?;
        let current = match &self.text {
            Content::Rope(rope) if self.text_editable() => Some(rope.clone()),
            _ => None,
        };
        let draft = (!kept_copy && self.is_dirty()).then(|| Box::new(copy::Draft::capture(self)));
        Some(DiskTake {
            draft,
            origin: ReadOrigin::capture(self, path),
            current,
        })
    }

    /// 换上后台读好的磁盘版本 `taken`，放弃未保存的修改。
    ///
    /// 换内容算一次修改，⌘Z 可以回到放弃之前的内容，返回 `Some(true)`；大文件、只读文档或内容有
    /// 无法解码的字节时整个重新读取，撤销记录清空并返回 `Some(false)`；读取期间文档被编辑过或换了
    /// 路径时不换，返回 `None`。
    ///
    /// # Errors
    ///
    /// 读取失败时返回 [`OpenError`]，文档不变。
    pub fn finish_take_disk_version(
        &mut self,
        taken: DiskTaken,
    ) -> Result<Option<bool>, OpenError> {
        self.finish_take_disk_version_with_copy(taken, None)
    }

    /// 「保留两份」已写出用户可见的本地稿。仅当它仍对应当前稿件时才可复用。
    ///
    /// # Errors
    /// 读取失败、旧副本不再有效或无法保护不可撤销的本地稿时保留当前文档。
    pub fn finish_take_disk_version_with_copy(
        &mut self,
        taken: DiskTaken,
        kept: Option<&SavedCopy>,
    ) -> Result<Option<bool>, OpenError> {
        if !taken.origin.matches(self) {
            return Ok(None);
        }
        let loaded = taken.loaded?;
        let revision = loaded.disk_revision.clone().into_verified()?;
        let read = DiskVersion::new(&loaded.metadata, revision);
        let conflicts = self.conflict || self.reverted_disk_edit();
        if conflicts && self.reviewed.is_some_and(|reviewed| reviewed != read) {
            return Err(version::changed().into());
        }
        let changes = taken.changes.filter(|_| self.text_editable());
        let needs_copy = changes.is_none() && self.is_dirty();
        let recovery = if let Some(copy) = kept {
            copy.verify_draft(self)?;
            None
        } else if needs_copy {
            let copy = (*taken.recovery.ok_or_else(version::changed)?)?;
            copy.verify_draft(self)?;
            Some(copy)
        } else {
            None
        };
        read.verify(&taken.origin.path, loaded.metadata.len)?;
        self.last_recovery = recovery;
        let Some(changes) = changes else {
            self.replace_content(loaded);
            return Ok(Some(false));
        };

        self.apply_disk_changes(changes);
        self.encoding = loaded.encoding;
        self.line_ending = loaded.line_ending;
        self.mark_current_saved(loaded.metadata, revision);
        Ok(Some(true))
    }

    /// 采用磁盘版本与三方合并都应能单独撤销，不能混入用户正在进行的编辑分组。
    fn apply_disk_changes(&mut self, changes: Vec<plinth_core::Change>) {
        if changes.is_empty() {
            if self.reverted_disk_edit() {
                self.disk_edit = None;
            }
            return;
        }
        let before = self.selection;
        let mapped = diff::map_positions(&changes, &[before.anchor, before.head]);
        let after = Selection {
            anchor: mapped[0],
            head: mapped[1],
        };
        self.history.seal();
        // SVG 预览暂时只读，允许更新底层正文。
        let readonly = std::mem::replace(&mut self.readonly, false);
        self.apply_unlocked(Transaction::new(changes, before, after, EditKind::Other));
        self.readonly = readonly;
        self.selection = after.clamped(self.text.end_pos());
        self.disk_edit = Some(DiskEdit {
            version: self.history.seal(),
            undone: false,
        });
    }

    /// 当磁盘与本地存在并发修改时，基于最近一次本机基线尝试三方无损自动合并。
    ///
    /// 互不重叠的外部改动作为一次可撤销编辑合入。结果与磁盘一致时标为已保存，
    /// 否则保留未保存修改。交叉修改或撤销了上次合入时保留冲突。
    ///
    /// # Errors
    ///
    /// 读取磁盘版本失败、文件变成二进制或超过大文件阈值时返回 [`OpenError`]。
    pub fn try_auto_merge_disk(&mut self) -> Result<AutoMergeOutcome, OpenError> {
        if self.reverted_disk_edit() {
            return Ok(AutoMergeOutcome::Conflict);
        }
        let Some(base) = self.disk_base.as_deref() else {
            return Ok(AutoMergeOutcome::Unavailable);
        };
        if !self.text_editable() {
            return Ok(AutoMergeOutcome::Unavailable);
        }
        let disk = self.disk_snapshot()?;
        if !disk.can_merge_into(self) {
            return Ok(AutoMergeOutcome::Unavailable);
        }
        let Some(mine) = self.text.rope().map(Rope::to_string) else {
            return Ok(AutoMergeOutcome::Unavailable);
        };

        match diff::merge3(base, &mine, &disk.text) {
            diff::Merge3Result::Clean(merged) => {
                if matches!(self.encoding, Encoding::Legacy(_))
                    && self.encoding.encode(&merged).is_err()
                {
                    return Ok(AutoMergeOutcome::Unavailable);
                }
                let changes = if mine == merged {
                    Vec::new()
                } else {
                    diff::line_changes(&mine, &merged)
                };
                self.apply_disk_changes(changes);
                self.accept_disk_base(disk);
                Ok(AutoMergeOutcome::Merged)
            }
            diff::Merge3Result::Conflict { .. } => Ok(AutoMergeOutcome::Conflict),
        }
    }

    /// 检查磁盘文件是否被其他程序修改；文档没有未保存的修改时直接重新加载。
    ///
    /// 整个重读就在调用的线程上读；界面线程上用 [`Document::check_disk`]，把重读交给后台。
    ///
    /// # Errors
    ///
    /// 重新加载时读取失败、内容变成二进制或超过大小上限时返回 [`OpenError`]。
    pub fn sync_with_disk(&mut self) -> Result<DiskChange, OpenError> {
        match self.check_disk() {
            DiskSync::Done(change) => Ok(change),
            DiskSync::Unavailable(error) => Err(error.into()),
            DiskSync::Reread(reread) => self.apply_reread(reread.read()),
        }
    }

    /// 根据元数据判断是否需要重读。需要重读时，调用方在后台执行
    /// [`Reread::read`]，再交给 [`Document::apply_reread`]。
    ///
    /// 普通文本首次出现冲突时读取磁盘指纹，后续通知不能改变用户正在确认的版本。
    pub fn check_disk(&mut self) -> DiskSync {
        let Some(path) = self.path.as_deref() else {
            return DiskSync::Done(DiskChange::Unchanged);
        };
        self.apply_disk_check(DiskCheck::read(
            path,
            plinth_backend::fs::symlink_metadata(path),
            self.disk_probe(),
        ))
    }

    /// 应用后台检查的结果。只有确认不存在才进入删除状态。
    pub fn apply_disk_check(&mut self, check: DiskCheck) -> DiskSync {
        match check.0 {
            Ok((metadata, revision)) => self.check_disk_version(metadata.as_ref(), revision),
            Err(_) if self.pending || self.path.is_none() => DiskSync::Done(DiskChange::Unchanged),
            Err(error) => {
                self.disk_deleted = false;
                DiskSync::Unavailable(error)
            }
        }
    }

    /// 尚未读入、已处于冲突中或后台摘要尚未完成的文件没有可供本次核对的基线。
    pub fn disk_probe(&self) -> Option<DiskProbe> {
        let base = self
            .disk_version
            .as_ref()
            .and_then(DiskBaseline::resolved_verified)?;
        (!self.pending && !self.conflict && self.unsupported.is_none()).then_some(DiskProbe {
            base,
            modified: self.disk_mtime,
            len: self.disk_len,
        })
    }

    /// 冲突比较页只核对用户看到的版本。其他文档仍使用原有监视策略。
    pub fn review_probe(&self) -> Option<DiskProbe> {
        if !self.in_conflict() {
            return self.disk_probe();
        }
        Some(DiskProbe {
            base: self.reviewed?,
            modified: self.disk_mtime,
            len: self.disk_len,
        })
    }

    /// 使用调用方读好的元数据。只有确认不存在时才传 `None`。访问失败请使用 [`Document::apply_disk_check`]。
    pub fn check_disk_with(&mut self, metadata: Option<&Metadata>) -> DiskSync {
        self.check_disk_version(metadata, None)
    }

    /// Apply a metadata check and, if sampled, compare the exact bytes to the saved base.
    pub fn check_disk_version(
        &mut self,
        metadata: Option<&Metadata>,
        revision: Option<FileRevision>,
    ) -> DiskSync {
        self.try_promote_baseline();
        let Some(path) = self.path.clone() else {
            return DiskSync::Done(DiskChange::Unchanged);
        };
        if self.pending {
            return DiskSync::Done(DiskChange::Unchanged);
        }

        let Some(metadata) = metadata else {
            if (self.disk_mtime.is_some() || self.disk_version.is_some()) && !self.disk_deleted {
                self.set_disk_deleted(true);
                return DiskSync::Done(DiskChange::Deleted);
            }
            return DiskSync::Done(DiskChange::Unchanged);
        };
        self.disk_deleted = false;
        if let Err(error) = regular_file(metadata) {
            return DiskSync::Unavailable(error);
        }

        // 图片、工作簿、docx、EPUB、PDF 被其他程序修改：重新读取。递增 `revision` 使正在进行的
        // 那次读取结果被丢弃（见 `set_picture`、`set_table`），工作簿随后按新版本重新读
        // （`table_to_load`），docx、EPUB、PDF 由界面按新版本重新转换、渲染。
        if matches!(
            self.unsupported,
            Some(
                Unsupported::Image
                    | Unsupported::Workbook
                    | Unsupported::Docx
                    | Unsupported::DocxXml
                    | Unsupported::Epub
                    | Unsupported::Pdf
            )
        ) {
            let mtime = metadata.modified;
            if mtime.is_none() || mtime == self.disk_mtime {
                return DiskSync::Done(DiskChange::Unchanged);
            }
            self.disk_mtime = mtime;
            self.revision += 1;
            if self.unsupported == Some(Unsupported::Image) {
                self.picture = Some(PictureState::Loading);
            }
            return DiskSync::Done(DiskChange::Reloaded);
        }
        // 无法打开的文件在用户点「重试」后才读取。
        if self.unsupported.is_some() {
            return DiskSync::Done(DiskChange::Unchanged);
        }

        if !self.conflict && self.same_saved_content(metadata, revision) {
            // touch 或同步工具只更新了时间戳。保留正文、撤销历史和保存位置。
            self.disk_mtime = metadata.modified;
            return DiskSync::Done(DiskChange::Unchanged);
        }
        let rewritten = !self.conflict
            && revision
                .zip(
                    self.disk_version
                        .as_ref()
                        .and_then(DiskBaseline::resolved_verified),
                )
                .is_some_and(|(now, saved)| now != saved.revision);
        if !self.disk_differs(metadata) && !rewritten {
            return DiskSync::Done(DiskChange::Unchanged);
        }

        if self.is_dirty() {
            // 记录新的修改时间和大小，使同一次外部修改只提示一次。
            self.mark_conflict(metadata);
            return DiskSync::Done(DiskChange::Conflict);
        }

        DiskSync::Reread(Reread {
            origin: ReadOrigin::capture(self, path),
            append: self.append_source(),
        })
    }

    /// 后台读回的 `reread` 是否仍然适用于当前文档：版本、路径都没变，也没有未保存的修改。
    pub fn accepts_reread(&self, reread: &DiskRead) -> bool {
        reread.origin.matches(self) && !self.is_dirty()
    }

    /// 换上后台读好的内容 `reread`（见 [`Document::check_disk`]）：整个重读的返回
    /// [`DiskChange::Reloaded`]，只接入末尾追加部分的返回 [`DiskChange::Appended`]。
    ///
    /// 读取期间文档变了（编辑过、换了路径）时读好的内容不能用，返回 [`DiskChange::Unchanged`]。
    ///
    /// # Errors
    ///
    /// 重读失败（读取出错、内容变成二进制或超过大小上限）时返回 [`OpenError`]，文档不变。
    pub fn apply_reread(&mut self, reread: DiskRead) -> Result<DiskChange, OpenError> {
        if !self.accepts_reread(&reread) {
            return Ok(DiskChange::Unchanged);
        }
        match reread.outcome {
            Outcome::Loaded(loaded) => {
                let loaded = loaded?;
                if loaded.encoding == Encoding::Lossy && self.encoding.writable() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        t!("editor-disk-lossy"),
                    )
                    .into());
                }
                self.replace_content(loaded);
                Ok(DiskChange::Reloaded)
            }
            Outcome::Appended(appended) => {
                self.apply_append(appended);
                Ok(DiskChange::Appended)
            }
        }
    }

    /// 换成新读入的内容 `loaded`：清空撤销历史，光标尽量保持在原来的行和列。
    fn replace_content(&mut self, loaded: Loaded) {
        let (line, col) = self.text.pos_to_line_col(self.selection.head);
        self.set_content(loaded);
        self.history.clear();
        self.paragraphs = Default::default();
        self.selection = Selection::point(self.text.line_col_to_pos(line, col));
        self.goal_cell = None;
        self.after_change(0);
    }

    /// 按 `encoding` 重新读取磁盘文件（丢弃未保存的修改），光标尽量保持在原来的行和列。
    ///
    /// 存在无法解码的字节时文档转为只读：坏字节显示为 U+FFFD，保存会改写原文件。在调用的线程上
    /// 读取；界面线程上用 [`Document::begin_reopen_with_encoding`]，把读取交给后台。
    ///
    /// # Errors
    ///
    /// 文档没有路径、是大文件或二进制文件，或读取失败时返回原因（显示给用户的文字）。
    pub fn reopen_with_encoding(&mut self, encoding: Encoding) -> Result<(), String> {
        let read = self.begin_reopen_with_encoding(encoding)?.read();
        self.finish_reopen_with_encoding(read).map(|_| ())
    }

    /// 准备按 `encoding` 重新读取磁盘文件，返回要在后台执行的读取任务，本方法自身不访问磁盘。
    ///
    /// # Errors
    ///
    /// 文档没有路径或是大文件时返回原因（显示给用户的文字）。二进制文件也可以按选的编码读。
    pub fn begin_reopen_with_encoding(&self, encoding: Encoding) -> Result<EncodingReread, String> {
        let Some(path) = &self.path else {
            return Err(t!("editor-file-no-path").to_owned());
        };
        if self.is_large() && !large_encoding(encoding) {
            return Err(t!("editor-large-utf8-only").to_owned());
        }
        Ok(EncodingReread {
            encoding,
            origin: ReadOrigin::capture(self, path.clone()),
        })
    }

    /// 换上按用户选择的编码读好的内容 `read`（丢弃未保存的修改），返回是否换上。
    ///
    /// 读取期间文档被编辑过或换了路径时不换，返回 `Ok(false)`。
    ///
    /// # Errors
    ///
    /// 读取失败时返回原因（显示给用户的文字），文档不变。
    pub fn finish_reopen_with_encoding(&mut self, read: EncodingRead) -> Result<bool, String> {
        if !read.origin.matches(self) {
            return Ok(false);
        }
        let loaded = read.loaded.map_err(|e| e.to_string())?;
        let revision = loaded
            .disk_revision
            .clone()
            .into_verified()
            .map_err(|e| e.to_string())?;
        DiskVersion::new(&loaded.metadata, revision)
            .verify(&read.origin.path, loaded.metadata.len)
            .map_err(|e| e.to_string())?;
        self.replace_content(loaded);
        self.chosen = Some(read.encoding);
        Ok(true)
    }

    /// 设置之后保存使用的编码 `encoding`，返回是否设置成功；保存由调用方随后执行。
    ///
    /// 不能按该编码保存（[`Document::can_save_with`]）时不设置，返回 `false`。
    pub fn set_save_encoding(&mut self, encoding: Encoding) -> bool {
        if !self.can_save_with(encoding) {
            return false;
        }
        if encoding != self.encoding {
            self.cancel_overwrite();
            self.encoding = encoding;
            self.chosen = self.chosen.map(|_| encoding);
        }
        true
    }

    /// 能否改用 `encoding` 保存。
    ///
    /// 文档只读或该编码不支持写入时不能。大文件按片段原样写出原文件的字节，
    /// 只能用 UTF-8（带或不带 BOM）。
    pub fn can_save_with(&self, encoding: Encoding) -> bool {
        !self.readonly && encoding.writable() && (large_encoding(encoding) || !self.is_large())
    }

    /// 文件在磁盘上被重命名或移动（例如在文件树中重命名）后更新路径。
    ///
    /// 按新文件名重新识别语言，内容、撤销记录和修改状态保持不变。
    pub fn moved_to(&mut self, path: PathBuf) {
        self.disk_deleted = false;
        self.set_path(path);
        self.show_markdown_after_path_change();
    }

    /// 改名或另存为 Markdown 后仍在同一个标签里直接编辑排版内容。
    fn show_markdown_after_path_change(&mut self) {
        if self.holds_file_text() && self.preview_kind() == Some(PreviewKind::Markdown) {
            self.set_preview_mode(PreviewMode::Preview);
        }
    }

    /// 创建尚未读取的文档：只记录路径，文本为空，文档只读，不检查磁盘。
    ///
    /// 恢复现场时当前标签以外的文档先按本方法占位，切换到该标签时再读取（[`crate::Editor::load`]），
    /// 几十个标签的启动不必逐个读文件。占位的文档不会被保存、不随磁盘同步，也不备份。
    pub fn pending(id: DocumentId, path: PathBuf) -> Self {
        let mut document = Document::empty(id);
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            document.set_language(name);
        }
        document.path = Some(path);
        document.readonly = true;
        document.pending = true;
        document
    }

    /// 是否是尚未读取的文档（见 [`Document::pending`]）。
    ///
    /// 这样的文档文本为空，不代表文件的内容：要文件内容时读磁盘，或先 [`crate::Editor::load`]。
    pub fn is_pending(&self) -> bool {
        self.pending
    }

    /// 创建尚未读取的文档（见 [`Document::pending`]），读取时把二进制内容也按文本读入，只读。
    pub(crate) fn pending_as_text(id: DocumentId, path: PathBuf) -> Self {
        let mut document = Self::pending(id, path);
        document.pending_as_text = true;
        document
    }

    /// 文本是否就是文件的内容：已经读取，也不是打不开的文件的占位标签。
    pub fn holds_file_text(&self) -> bool {
        !self.pending && self.unsupported.is_none()
    }

    /// 尚未读取的文档读取时用的编码：用户选的（见 `Document::chosen`），没有选时为 `None`。
    pub fn reads_with(&self) -> Option<Encoding> {
        self.chosen
    }

    /// 记下用户明确选择的编码，供会话恢复和后续的磁盘读取使用。
    pub fn keep_chosen(&mut self, encoding: Option<Encoding>) {
        self.chosen = encoding.or(self.chosen);
    }

    /// 尚未读取的文档在读取时是否把二进制内容也按文本读入（见 [`Document::pending_as_text`]）。
    pub(crate) fn reads_as_text(&self) -> bool {
        self.pending_as_text
    }

    /// 设置文档对应的路径 `path`，按新文件名重新识别语言，并从磁盘读取适用的 `.editorconfig`。
    pub(super) fn set_path(&mut self, path: PathBuf) {
        let config = editorconfig::lookup(&path);
        self.set_path_with(path, config);
    }

    /// 和 [`Document::set_path`] 一样，但用已经读好的 `.editorconfig` 设置 `config`，不访问磁盘。
    fn set_path_with(&mut self, path: PathBuf, config: FileConfig) {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            self.set_language(name);
        }
        self.editorconfig = config;
        self.path = Some(path);
    }

    /// 打开文件：图片作为预览打开，其余文件作为文本打开。
    ///
    /// 图片的解码由界面交给后台线程，见 [`PictureState::Loading`]。无法打开的文件也返回文档，
    /// 由 `unsupported` 字段说明原因。就在调用的线程上读；界面线程上在后台
    /// [`Document::read_any`]，再 [`Document::from_opened`]。
    pub fn open_any(id: DocumentId, path: PathBuf) -> Self {
        let opened = Document::read_any(&path);
        Document::from_opened(id, path, opened)
    }

    /// 读文件 `path`，供 [`Document::from_opened`] 建文档（耗时和文件大小成正比，在后台线程上
    /// 调用）：图片、xlsx 工作簿、docx 和 PDF 只读修改时间（解码、读取另由界面交给后台），其余按
    /// 文本读；同时读适用的 `.editorconfig`。
    pub fn read_any(path: &Path) -> Opened {
        Self::read(path, false, None, None)
    }

    /// 与 [`Document::read_any`] 相同；`as_text` 为 `true` 时图片和二进制文件也按文本读入
    /// （「以文本方式打开」），读过的字节计入 `progress`。
    pub(crate) fn read(
        path: &Path,
        as_text: bool,
        encoding: Option<Encoding>,
        progress: Option<&ReadProgress>,
    ) -> Opened {
        let mtime = || {
            plinth_backend::fs::metadata(path)
                .ok()
                .and_then(|m| m.modified)
        };
        let content = || {
            if !as_text && plinth_preview::image::is_image(path) {
                OpenedContent::Image(mtime())
            } else if !as_text && plinth_preview::table::is_workbook(path) {
                OpenedContent::Workbook(mtime())
            } else if !as_text && plinth_preview::docx::is_docx(path) {
                OpenedContent::Docx(mtime())
            } else if !as_text && plinth_preview::docxml::is_docxml_file(path) {
                OpenedContent::DocxXml(mtime())
            } else if !as_text && plinth_preview::epub::is_epub(path) {
                OpenedContent::Epub(mtime())
            } else if !as_text
                && plinth_preview::pdf::supported()
                && plinth_preview::pdf::is_pdf(path)
            {
                OpenedContent::Pdf(mtime())
            } else if let Some(encoding) = encoding.filter(|e| *e != Encoding::Utf8) {
                OpenedContent::Text(load_as(path, encoding))
            } else {
                OpenedContent::Text(load_with(path, as_text, Encoding::Utf8, progress))
            }
        };
        let config = editorconfig::lookup(path);
        let content = content();
        Opened { config, content }
    }

    /// 用后台读好的 `opened`（[`Document::read_any`]）建文档，自身不访问磁盘；结果和
    /// [`Document::open_any`] 相同。
    pub fn from_opened(id: DocumentId, path: PathBuf, opened: Opened) -> Self {
        let mut document = Document::empty(id);
        document.set_path_with(path, opened.config);
        match opened.content {
            OpenedContent::Image(mtime) => {
                document.readonly = true;
                document.unsupported = Some(Unsupported::Image);
                document.picture = Some(PictureState::Loading);
                document.disk_mtime = mtime;
            }
            OpenedContent::Workbook(mtime) => {
                document.readonly = true;
                document.unsupported = Some(Unsupported::Workbook);
                document.table = Some(TableView::loading(document.revision));
                document.disk_mtime = mtime;
            }
            OpenedContent::Docx(mtime) => {
                document.readonly = true;
                document.unsupported = Some(Unsupported::Docx);
                document.disk_mtime = mtime;
            }
            OpenedContent::DocxXml(mtime) => {
                document.readonly = true;
                document.unsupported = Some(Unsupported::DocxXml);
                document.disk_mtime = mtime;
            }
            OpenedContent::Epub(mtime) => {
                document.readonly = true;
                document.unsupported = Some(Unsupported::Epub);
                document.disk_mtime = mtime;
            }
            OpenedContent::Pdf(mtime) => {
                document.readonly = true;
                document.unsupported = Some(Unsupported::Pdf);
                document.disk_mtime = mtime;
            }
            OpenedContent::Text(Ok(loaded)) => document.set_content(loaded),
            OpenedContent::Text(Err(e)) => {
                document.readonly = true;
                document.unsupported = Some(e.into());
            }
        }
        document
    }

    /// 换上读好的内容 `loaded`：按编码决定是否只读，更新编码、换行风格、修改时间和缩进检测。
    pub(super) fn set_content(&mut self, loaded: Loaded) {
        let overlong = matches!(&loaded.text, Content::Large(large) if large.has_overlong_lines());
        self.readonly = matches!(loaded.encoding, Encoding::Lossy | Encoding::Binary) || overlong;
        if matches!(&loaded.text, Content::Large(_))
            && matches!(
                PreviewKind::of(self.highlighter.language()),
                Some(
                    PreviewKind::Markdown
                        | PreviewKind::Json
                        | PreviewKind::Mermaid
                        | PreviewKind::Base
                        | PreviewKind::Html
                )
            )
        {
            // 重载成分段读取的大文件后，退回只能逐段显示的源码。
            self.rendered = false;
            self.diagram_preview = false;
            self.split = false;
        }
        // 只读预览继续保持只读；排版后的 Markdown 与 `.base` 预览保持可写。
        if self.previewing() {
            self.readonly_before_preview = self.readonly;
            let interactive_preview = self.rendered
                || (self.diagram_preview && self.preview_kind() == Some(PreviewKind::Base));
            self.readonly |= !interactive_preview;
        }
        self.text = loaded.text;
        self.whole.forget();
        self.clear_folds();
        self.encoding = loaded.encoding;
        self.line_ending = loaded.line_ending;
        self.disk_edit = None;
        self.mark_current_saved_loaded(loaded.metadata, loaded.disk_revision);
        self.detected_indent = indent::detect(&self.text);
        // 尚不含换行符的文件（例如新建的空文件）使用 `.editorconfig` 指定的换行风格。
        if let Some(eol) = self.editorconfig.end_of_line
            && self.text.line_count() <= 1
        {
            self.line_ending = eol;
        }
    }
}

/// 读入文件并按 `encoding` 解码（「通过编码重新打开」）。
///
/// 无法解码的字节替换为 U+FFFD，编码记为 `Lossy`；大文件仅支持部分编码。修改时间
/// 和大小取自同一个已打开的文件、在读取内容之前获取：读取期间文件被其他程序修改时，记录的
/// 修改时间早于实际内容，之后的磁盘同步仍能发现这次修改。
fn load_as(path: &Path, encoding: Encoding) -> Result<Loaded, OpenError> {
    let mut opened = plinth_backend::fs::open(path, 0)?;
    let metadata = opened.metadata;
    if opened.metadata.len > OPEN_LIMIT {
        return Err(OpenError::TooLarge(opened.metadata.len));
    }
    if opened.metadata.len > LARGE_FILE {
        if matches!(encoding, Encoding::Utf8 | Encoding::Utf8Bom) {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(loaded) = markdown::try_load(path, &mut opened, Some(encoding), None)? {
                return Ok(loaded);
            }
            let large = open_large(path, opened, None)?;
            let encoding = if large.is_utf8() {
                encoding
            } else {
                Encoding::Lossy
            };
            return Ok(loaded_large(large, encoding, metadata, None));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(codec) = legacy_large::supported(encoding) {
            let (large, damaged, revision) = legacy_large::decode(opened, codec, None)?;
            return Ok(loaded_large(
                large,
                if damaged { Encoding::Lossy } else { encoding },
                metadata,
                Some(revision),
            ));
        }
    }
    // 文档打开时不超过 `LARGE_FILE`，之后文件可能变大：超过时按大文件的规则只支持 UTF-8，
    // 不把整个文件读进内存再解码。读的过程中还在变大的，读到上限为止再判断。
    let mut bytes = Vec::new();
    (opened.reader()?)
        .take(LARGE_FILE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LARGE_FILE {
        return Err(OpenError::Io(io::Error::other(t!(
            "editor-large-utf8-only"
        ))));
    }
    let (text, damaged) = charset::decode_as(&bytes, encoding);
    let rope = Rope::from_str(&text);
    Ok(Loaded {
        line_ending: LineEnding::detect(&rope),
        text: Content::Rope(rope),
        encoding: if damaged { Encoding::Lossy } else { encoding },
        metadata: Metadata {
            len: bytes.len() as u64,
            ..metadata
        },
        disk_revision: LoadedRevision::Verified(FileRevision::of(&bytes)),
    })
}

/// 按用户选的编码 `chosen` 重新读文件：选的是 UTF-8 时照常读（大文件也能读），不再判断是否
/// 二进制；选的是其他编码时按它解码；没有选时同 [`load_with`]。
fn load_chosen(
    path: &Path,
    chosen: Option<Encoding>,
    allow_binary: bool,
    encoding: Encoding,
) -> Result<Loaded, OpenError> {
    match chosen {
        Some(chosen) => load_as(path, chosen),
        None => load_with(path, allow_binary, encoding, None),
    }
}

/// 读入文件；开头 `BINARY_SNIFF` 字节内含 NUL 时视为二进制文件，`allow_binary` 为 `true` 时
/// 仍然读入，编码记为 `Binary`。
pub(super) fn load(path: &Path, allow_binary: bool) -> Result<Loaded, OpenError> {
    load_with(path, allow_binary, Encoding::Utf8, None)
}

/// 与 [`load`] 相同，但非 UTF-8 的文件优先按 `prefer`（用户通过「通过编码重新打开」选择的编码）
/// 解码；已读的字节计入 `progress`。
///
/// 按文档当前的编码重新读取时传入它，避免自动猜测的编码一旦错误，每次重读都得到乱码。
fn load_with(
    path: &Path,
    allow_binary: bool,
    prefer: Encoding,
    progress: Option<&ReadProgress>,
) -> Result<Loaded, OpenError> {
    let mut opened = plinth_backend::fs::open(path, BINARY_SNIFF)?;
    let size = opened.metadata.len;
    let metadata = opened.metadata;
    if let Some(progress) = progress {
        progress.begin(size);
    }

    if size > OPEN_LIMIT {
        return Err(OpenError::TooLarge(size));
    }
    let head = std::mem::take(&mut opened.head);

    // 大文件只支持按需读取 UTF-8；UTF-16 的大文件无法读取，按二进制文件处理。
    let binary = looks_binary(&head) || (size > LARGE_FILE && utf16_text(&head));

    if binary && !allow_binary {
        return Err(OpenError::Binary(size));
    }

    if size > LARGE_FILE {
        #[cfg(not(target_arch = "wasm32"))]
        if !binary && let Some(loaded) = markdown::try_load(path, &mut opened, None, progress)? {
            return Ok(loaded);
        }
        let large = open_large(path, opened, progress)?;
        let encoding = match (large.is_utf8(), large.has_bom()) {
            _ if binary => Encoding::Binary,
            (false, _) => Encoding::Lossy,
            (true, true) => Encoding::Utf8Bom,
            (true, false) => Encoding::Utf8,
        };
        #[cfg(not(target_arch = "wasm32"))]
        if encoding == Encoding::Lossy {
            let mut raw = plinth_backend::fs::open(path, 0)?;
            if raw.metadata == metadata {
                let codec = legacy_large::supported(prefer).or_else(|| {
                    plinth_search::text::detect_large_gb18030(&mut raw, &|| Ok(()))
                        .ok()
                        .flatten()
                });
                if let Some(codec) = codec {
                    let (decoded, damaged, revision) = legacy_large::decode(raw, codec, None)?;
                    if !damaged {
                        return Ok(loaded_large(
                            decoded,
                            Encoding::Legacy(codec),
                            metadata,
                            Some(revision),
                        ));
                    }
                }
            }
        }
        return Ok(loaded_large(large, encoding, metadata, None));
    }

    // 合法的 UTF-8 边读边建 rope，内存中不会同时存在整个文件的另一份副本；BOM 的处理与
    // `decode` 相同。只有非 UTF-8（GBK、UTF-16 等）才把整个文件读入内存，交给 `decode` 识别编码。
    // 不带 BOM 的 UTF-16 也可能是合法的 UTF-8（夹着 NUL）：直接整个读入识别编码。
    let read = match utf16_unmarked(&head) {
        Some(_) => Err(io::ErrorKind::InvalidData.into()),
        None => {
            let inner = opened.reader()?;
            Rope::from_reader(BufReader::with_capacity(
                64 << 10,
                Counted { inner, progress },
            ))
        }
    };
    let disk_revision;
    let (rope, encoding) = match read {
        Ok(mut rope) => {
            disk_revision = FileRevision::utf8(&rope, false);
            let bom = head.starts_with(&UTF8_BOM);
            if bom {
                rope.remove(..1);
            }
            let encoding = if bom {
                Encoding::Utf8Bom
            } else {
                Encoding::Utf8
            };
            (rope, encoding)
        }
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            let mut bytes = Vec::with_capacity(size as usize);
            opened.reader()?.read_to_end(&mut bytes)?;
            disk_revision = FileRevision::of(&bytes);
            // 二进制文件以文本方式打开：不检测编码，非法字节显示为 U+FFFD。
            if binary {
                (
                    Rope::from_str(&String::from_utf8_lossy(&bytes)),
                    Encoding::Binary,
                )
            } else if let Encoding::Legacy(_) = prefer
                && encoding_rs::Encoding::for_bom(&bytes).is_none()
            {
                // 旧编码只作无 BOM 时的偏好，不能掩盖新文件明确标记的编码和解码错误。
                let (text, damaged) = charset::decode_as(&bytes, prefer);
                (
                    Rope::from_str(&text),
                    if damaged { Encoding::Lossy } else { prefer },
                )
            } else {
                let decoded = charset::decode(&bytes);
                (Rope::from_str(&decoded.text), decoded.encoding)
            }
        }
        Err(e) => return Err(e.into()),
    };
    let encoding = if binary { Encoding::Binary } else { encoding };

    let line_ending = LineEnding::detect(&rope);
    Ok(Loaded {
        text: Content::Rope(rope),
        encoding,
        line_ending,
        metadata,
        disk_revision: LoadedRevision::Verified(disk_revision),
    })
}

/// 把 `write` 写出的内容原子地保存到 `path`，返回写入后的文件信息，见 [`plinth_backend::fs::save`]。
///
/// # Errors
///
/// 目标文件只读、改名替换会改变文件身份，或写入失败时返回 `std::io::Error`。
pub(super) fn write_atomic(
    path: &Path,
    options: &SaveOptions<'_>,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<Metadata> {
    match plinth_backend::fs::save(path, options, write) {
        Ok(written) => Ok(written),
        Err(SaveError::ReadOnly) => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            t!("editor-file-read-only"),
        )),
        Err(SaveError::IdentityWouldChange) => Err(io::Error::other(t!("editor-large-identity"))),
        Err(SaveError::TemporaryFile) => Err(io::Error::other(t!("editor-temp-file-failed"))),
        Err(SaveError::Changed) => Err(version::changed()),
        Err(SaveError::Recovery { path, error }) => Err(io::Error::other(t!(
            "editor-in-place-recovery",
            path = path.display().to_string(),
            error = error.to_string()
        ))),
        Err(SaveError::Unconfirmed(_)) => Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            t!("editor-remote-save-unconfirmed"),
        )),
        Err(SaveError::Io(error))
            if plinth_backend::is_remote(path) && error.kind() == io::ErrorKind::Unsupported =>
        {
            Err(io::Error::new(
                error.kind(),
                t!("editor-remote-save-unsupported"),
            ))
        }
        Err(SaveError::Io(error)) => Err(error),
    }
}

/// 远端按路径分段读取，原子替换后旧句柄也会指向新内容。建立行索引之前把原件
/// 固定到关闭即删除的本机临时文件，后续编辑和分段写回只读这一份快照。
fn open_large(
    _path: &Path,
    opened: plinth_backend::fs::Opened,
    progress: Option<&ReadProgress>,
) -> io::Result<LargeText> {
    #[cfg(not(target_arch = "wasm32"))]
    if plinth_backend::is_remote(_path) {
        let mut opened = opened;
        let metadata = opened.metadata;
        let mut file = plinth_backend::local::scratch_file()?;
        let read = io::copy(
            &mut Counted {
                inner: opened.reader()?.take(metadata.len + 1),
                progress,
            },
            &mut file,
        )?;
        if read != metadata.len || plinth_backend::fs::metadata(_path)? != metadata {
            return Err(version::changed());
        }
        return LargeText::open(file);
    }
    LargeText::open_counting(opened.into_handle(), progress)
}

fn large_encoding(encoding: Encoding) -> bool {
    if matches!(encoding, Encoding::Utf8 | Encoding::Utf8Bom) {
        return true;
    }
    #[cfg(not(target_arch = "wasm32"))]
    return legacy_large::supported(encoding).is_some();
    #[cfg(target_arch = "wasm32")]
    return false;
}

fn loaded_large(
    large: LargeText,
    encoding: Encoding,
    metadata: Metadata,
    source: Option<FileRevision>,
) -> Loaded {
    let line_ending = if large.is_crlf() {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    };
    Loaded {
        disk_revision: source.map_or_else(
            || LoadedRevision::Pending(large.original_revision_slot()),
            LoadedRevision::Verified,
        ),
        text: Content::Large(Box::new(large)),
        encoding,
        line_ending,
        metadata,
    }
}

type PublishCheck<'a> = &'a (dyn Fn(&Path) -> io::Result<()> + Sync);

/// 目标身份取自准备保存时。覆盖所依据的字节必须来自打开、上次保存或明确确认。
#[derive(Clone)]
struct SaveDestination<'a> {
    extra_check: Option<PublishCheck<'a>>,
    create_new: bool,
    preserve: bool,
    metadata: Option<Metadata>,
    revision: ExpectedRevision,
}

impl<'a> SaveDestination<'a> {
    fn resolve(self) -> io::Result<SaveDestination<'a>> {
        let revision = match self.revision.resolve()? {
            Some(rev) => ExpectedRevision::Verified(rev),
            None => ExpectedRevision::None,
        };
        Ok(SaveDestination { revision, ..self })
    }

    fn remote_version(&self) -> Option<(Metadata, [u8; 32])> {
        self.metadata
            .zip(self.revision.verified())
            .map(|(meta, rev)| (meta, rev.sha256()))
    }

    fn metadata(path: &Path) -> io::Result<Option<Metadata>> {
        checked_metadata(plinth_backend::fs::symlink_metadata(path))
    }

    fn check(&self, path: &Path) -> io::Result<()> {
        // 独占新建由最终发布操作保证，在客户端检查无法消除远端写入竞争。
        if self.create_new {
            return Ok(());
        }
        if Self::metadata(path)? != self.metadata {
            return Err(version::changed());
        }
        match (&self.revision, self.metadata) {
            (ExpectedRevision::Verified(revision), Some(metadata)) => {
                revision.verify_at(path, metadata)
            }
            (ExpectedRevision::None, None) => Ok(()),
            _ => Err(version::changed()),
        }
    }
}

// 输出正文的编码规则必须与查找可复用草稿时使用的规则相同。BOM 由调用者处理。
fn write_large_body(large: &LargeText, encoding: Encoding, out: &mut dyn Write) -> io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    let _ = encoding;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(codec) = legacy_large::supported(encoding) {
        return large.write_chunks(|chunk| legacy_large::encode(out, codec, chunk));
    }
    large.write_to(out)
}

fn write_large(
    target: &Path,
    large: &LargeText,
    encoding: Encoding,
    destination: SaveDestination<'_>,
) -> io::Result<(Metadata, FileRevision, Option<SavedCopy>)> {
    use sha2::{Digest, Sha256};

    // 保存回执只接受实际输出的字节，不重新读取可能已被再次替换的路径作为基线。
    struct Output<'a> {
        writer: &'a mut dyn Write,
        hash: &'a mut Sha256,
    }
    impl Write for Output<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let n = self.writer.write(bytes)?;
            self.hash.update(&bytes[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.writer.flush()
        }
    }
    let destination = destination.resolve()?;
    let mut hash = Sha256::new();
    let recovery = destination.protect(target)?;
    let validate = |path: &Path| destination.before_publish(path, recovery.as_ref());
    let options = SaveOptions {
        create_new: destination.create_new,
        remote_version: destination.remote_version(),
        bom: encoding == Encoding::Utf8Bom,
        before_publish: Some(&validate),
        ..SaveOptions::default()
    };
    if options.bom {
        hash.update(UTF8_BOM);
    }
    let written = write_atomic(target, &options, |writer| {
        let mut out = Output {
            writer,
            hash: &mut hash,
        };
        write_large_body(large, encoding, &mut out)
    })?;
    Ok((written, FileRevision::from_digest(hash), recovery))
}

/// 把 `rope` 按编码 `encoding` 写到 `target`，先写临时文件再改名替换，返回写入后的文件信息。
///
/// 非 UTF-8 编码（GBK、UTF-16 等）按原编码写回；遇到该编码无法表示的字符时不写入，并在错误
/// 信息中指出该字符。
fn write_rope(
    target: &Path,
    rope: &Rope,
    encoding: Encoding,
    destination: SaveDestination<'_>,
) -> io::Result<(Metadata, FileRevision, Option<SavedCopy>)> {
    // 旧编码可能无法表示新稿。先确认能编码，避免每次重试都留下无用的恢复副本。
    let encoded = if matches!(encoding, Encoding::Utf8 | Encoding::Utf8Bom) {
        None
    } else {
        Some(encoding.encode_for_save(&rope.to_string())?)
    };
    let destination = destination.resolve()?;
    let recovery = destination.protect(target)?;
    let validate = |path: &Path| destination.before_publish(path, recovery.as_ref());
    let options = SaveOptions {
        create_new: destination.create_new,
        remote_version: destination.remote_version(),
        bom: encoding == Encoding::Utf8Bom,
        in_memory: true,
        before_publish: Some(&validate),
        ..SaveOptions::default()
    };
    let Some(bytes) = encoded else {
        let written = write_atomic(target, &options, |out| {
            rope.chunks()
                .try_for_each(|chunk| out.write_all(chunk.as_bytes()))
        })?;
        return Ok((written, FileRevision::utf8(rope, options.bom), recovery));
    };
    let written = write_atomic(target, &options, |out| out.write_all(&bytes))?;
    Ok((written, FileRevision::of(&bytes), recovery))
}

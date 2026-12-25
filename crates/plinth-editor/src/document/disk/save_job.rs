//! 在后台保存：大文件按片段整个写出需要数秒，在界面线程上写会阻塞事件循环。
//!
//! 发起时复制片段表（[`LargeText::try_clone`]，与原文件共用，不复制内容），后台按这份片段表写出
//! 并替换原文件，界面线程上可以继续编辑。写完时期间没有再改就改为引用刚写好的文件，旧文件占的
//! 磁盘空间随之释放；期间又改过则继续引用原文件，原文件已被改名替换，但打开着的文件句柄仍指向
//! 原来的内容。

use super::*;

use plinth_i18n::t;

/// 一次要在后台做的保存，由 [`Document::begin_save`] 创建。
pub struct SaveJob {
    origin: SaveOrigin,
    /// 写给哪个文件：路径是符号链接时取链接指向的文件。
    target: PathBuf,
    destination: SaveDestination<'static>,
    /// 大文件片段表或远端文档的不可变快照。
    text: Snapshot,
}

/// 允许保存期间继续编辑，但不允许另一个标签、路径或更新的磁盘基线接收旧回执。
struct SaveOrigin {
    id: DocumentId,
    path: PathBuf,
    baseline_id: u64,
    /// 只确认这次实际写出的编码，不覆盖排队中的新选择。
    encoding: Encoding,
    version: u64,
    revision: u64,
}

impl SaveOrigin {
    fn capture(doc: &mut Document, path: PathBuf) -> Self {
        Self {
            id: doc.id,
            path,
            baseline_id: doc.disk_baseline_id,
            encoding: doc.encoding,
            version: doc.history.seal(),
            revision: doc.revision,
        }
    }

    fn accepts(&self, doc: &Document) -> bool {
        self.id == doc.id
            && doc.path.as_ref() == Some(&self.path)
            && self.baseline_id == doc.disk_baseline_id
    }
}

enum Snapshot {
    Large(Box<LargeText>),
    #[cfg(not(target_arch = "wasm32"))]
    Remote(Rope),
}

/// 后台保存的结果，交给 [`Document::finish_save`]。
pub struct Saved {
    origin: SaveOrigin,
    result: io::Result<Written>,
    /// 文件已被其他程序修改而没有写入时，文件当前的修改时间和大小。
    changed: Option<(Metadata, Option<FileRevision>)>,
}

/// 交给另一个进程写出的保存（以管理员身份写入），由 [`Document::begin_handed_save`] 创建：内容已
/// 按文档的编码写进一个临时文件，那个进程把它写进 [`HandedSave::target`]。
pub struct HandedSave {
    origin: SaveOrigin,
    target: PathBuf,
    expected: FileRevision,
    recovery: Option<SavedCopy>,
    base: Rope,
}

impl HandedSave {
    /// 要写入的文件：路径是符号链接时为链接指向的文件。
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// 那个进程写完，结果为 `result`：读取文件此刻的状态，得到交给 [`Document::finish_save`] 的
    /// 结果。在后台线程上调用。
    pub fn finish(self, result: io::Result<()>) -> Saved {
        let mut changed = None;
        let result = result.and_then(|()| {
            let metadata = SaveDestination::metadata(&self.target)?.ok_or_else(version::changed)?;
            let actual = FileRevision::read_at(&self.target, metadata)?;
            if actual != self.expected {
                changed = Some((metadata, Some(actual)));
                return Err(version::changed());
            }
            Ok(Written {
                fresh: None,
                base: Some(self.base),
                disk_revision: actual,
                recovery: self.recovery,
                metadata,
            })
        });
        Saved {
            origin: self.origin,
            result,
            changed,
        }
    }
}

/// 写好的文件。
struct Written {
    /// 重新打开的刚写好的文件；打不开时为 `None`，继续引用原来的原文件。
    fresh: Option<LargeText>,
    base: Option<Rope>,
    disk_revision: FileRevision,
    recovery: Option<SavedCopy>,
    metadata: Metadata,
}

#[cfg(not(target_arch = "wasm32"))]
fn large_hashes(file: &Path, text: &LargeText, encoding: Encoding) -> Option<(String, String)> {
    use sha2::{Digest, Sha256};

    if !matches!(encoding, Encoding::Utf8 | Encoding::Utf8Bom) || plinth_backend::is_remote(file) {
        return None;
    }
    let limit = plinth_config::MAX_HISTORY_BLOB_BYTES as u64;
    let bom = encoding == Encoding::Utf8Bom;
    if text.byte_len(0, text.end_pos()) + if bom { 3 } else { 0 } > limit {
        return None;
    }
    // Hash the same immutable piece table as the writer. Never infer authorship
    // from whatever happens to be at the destination after the rename.
    let prior = FileRevision::read(file, limit).ok()?.hex();
    let mut digest = Sha256::new();
    if bom {
        digest.update(UTF8_BOM);
    }
    text.write_to(&mut digest).ok()?;
    Some((prior, format!("{:x}", digest.finalize())))
}

impl SaveJob {
    /// Stream the prior and intended SHA-256 fingerprints on the save worker.
    pub fn large_review_hashes(&self) -> Option<(String, String)> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match &self.text {
                Snapshot::Large(text) => {
                    large_hashes(&self.origin.path, text, self.origin.encoding)
                }
                Snapshot::Remote(..) => None,
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    /// 写出并改名替换原文件（在后台线程上调用）。大文件随后打开写好的文件并建好行索引，耗时
    /// 和文件大小成正比。
    pub fn run(self) -> Saved {
        let dest_meta = self.destination.metadata;
        let resolved = self.destination.resolve();
        let expected_rev = resolved.as_ref().ok().and_then(|d| d.revision.verified());
        // 片段引用原文件的字节范围，不用原地写入（会先截断原文件）。
        let result = match (resolved, &self.text) {
            (Err(err), _) => Err(err),
            (Ok(destination), Snapshot::Large(large)) => {
                write_large(&self.target, large, self.origin.encoding, destination).map(
                    |(written, revision, recovery)| Written {
                        recovery,
                        base: None,
                        disk_revision: revision,
                        fresh: matches!(self.origin.encoding, Encoding::Utf8 | Encoding::Utf8Bom)
                            .then(|| {
                                plinth_backend::fs::open(&self.target, 0)
                                    .and_then(|opened| open_large(&self.target, opened, None))
                                    .ok()
                                    .filter(|fresh| {
                                        fresh.original_revision_blocking().ok() == Some(revision)
                                    })
                            })
                            .flatten(),
                        metadata: written,
                    },
                )
            }
            #[cfg(not(target_arch = "wasm32"))]
            (Ok(destination), Snapshot::Remote(rope)) => {
                write_rope(&self.target, rope, self.origin.encoding, destination).map(
                    |(meta, revision, recovery)| Written {
                        recovery,
                        fresh: None,
                        base: Some(rope.clone()),
                        disk_revision: revision,
                        metadata: meta,
                    },
                )
            }
        };
        let changed = if result.is_err() {
            SaveDestination::metadata(&self.target)
                .ok()
                .flatten()
                .and_then(|found| {
                    let revision = FileRevision::read(&self.target, OPEN_LIMIT).ok();
                    (Some(found) != dest_meta || revision != expected_rev)
                        .then_some((found, revision))
                })
        } else {
            None
        };
        Saved {
            origin: self.origin,
            result,
            changed,
        }
    }
}

impl Saved {
    /// Whether the worker successfully published its immutable snapshot.
    pub fn published(&self) -> bool {
        self.result.is_ok()
    }
}

impl Document {
    /// Synchronous counterpart of [`SaveJob::large_review_hashes`].
    pub fn large_review_hashes(&self) -> Option<(String, String)> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            match &self.text {
                Content::Large(text) => large_hashes(self.path.as_deref()?, text, self.encoding),
                Content::Rope(_) => None,
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    /// 发起后台保存；本机普通文档返回 `None`。远端保存需要读取目标元数据。
    ///
    /// 返回的 [`SaveJob`] 在后台线程上调用 `SaveJob::run`，写完交给 [`Document::finish_save`]；
    /// 返回 `None` 时调用方走 [`Document::save`]。
    ///
    /// # Errors
    ///
    /// 与 [`Document::save`] 能发现的错误相同：没有路径、只读、原文件在打开后被其他程序修改。
    /// 复制文件句柄失败时同样返回错误。写入时的错误在 [`Document::finish_save`] 里返回。
    pub fn begin_save(&mut self) -> io::Result<Option<SaveJob>> {
        let result = self.prepare_save(SaveTarget::Original);
        if result.is_err() {
            self.cancel_overwrite();
        }
        result
    }

    pub(super) fn prepare_save(&mut self, intent: SaveTarget) -> io::Result<Option<SaveJob>> {
        self.try_promote_baseline();
        let Some(path) = &self.path else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                t!("editor-file-no-path"),
            ));
        };
        if let Some(reason) = self.unwritable_reason() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, reason));
        }
        let text = match &self.text {
            #[cfg(not(target_arch = "wasm32"))]
            Content::Rope(rope) if plinth_backend::is_remote(path) => {
                Snapshot::Remote(rope.clone())
            }
            Content::Rope(_) => return Ok(None),
            Content::Large(large) if large.original_changed() => {
                return Err(io::Error::other(t!("editor-original-changed")));
            }
            Content::Large(large) => Snapshot::Large(Box::new(large.try_clone()?)),
        };
        let path = path.clone();
        let intent = self.consume_overwrite(intent);
        let target = plinth_config::files::canonicalize(&path).unwrap_or_else(|_| path.clone());
        let destination = self
            .save_guard(&target, intent)
            .inspect_err(|_| self.check_failed_save(&target))?;
        Ok(Some(SaveJob {
            origin: SaveOrigin::capture(self, path),
            target,
            destination,
            text,
        }))
    }

    /// 发起交给另一个进程的保存：把内容按当前的编码写到 `copy`，返回之后用的 [`HandedSave`]。
    ///
    /// # Errors
    ///
    /// 与 [`Document::save`] 相同：没有路径、只读、内容无法按当前的编码写出，或写 `copy` 失败。
    /// 大文件不交给其他进程：片段引用原文件的字节范围，那个进程原地写入后就对不上了。
    pub fn begin_handed_save(&mut self, copy: &Path) -> io::Result<HandedSave> {
        let intent = self.consume_overwrite(SaveTarget::Original);
        if self.is_large() {
            return Err(io::Error::other(t!("editor-large-handed-save")));
        }
        let Some(path) = self.path.clone() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                t!("editor-file-no-path"),
            ));
        };
        if let Some(reason) = self.unwritable_reason() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, reason));
        }
        let target = crate::canonical_path(&path);
        let copy = crate::canonical_path(copy);
        if copy == target {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let base = self.text.rope().ok_or_else(version::changed)?.clone();
        let destination = self.save_guard(&target, intent)?;
        destination
            .check(&target)
            .inspect_err(|_| self.check_failed_save(&target))?;
        let recovery = destination.protect(&target)?;
        let (_, expected, _) = self.write_content(&copy, SaveTarget::Other, None)?;
        destination
            .before_publish(&target, recovery.as_ref())
            .inspect_err(|_| self.check_failed_save(&target))?;
        Ok(HandedSave {
            target,
            expected,
            recovery,
            base,
            origin: SaveOrigin::capture(self, path),
        })
    }

    /// 收下后台保存的结果：把发起时的版本记为已保存，记下磁盘文件的当前状态，清除冲突标记。
    ///
    /// # Errors
    ///
    /// 写入失败时返回 `std::io::Error`，文档不变。保存期间文档的路径改变（重命名、移动）时同样
    /// 返回错误且文档不变：写入的是原来的路径，新路径上的文件没有保存。
    pub fn finish_save(&mut self, saved: Saved) -> io::Result<()> {
        // 文件已被其他程序修改：记下它当前的状态并标记冲突，由用户决定保留哪一边。
        if !saved.origin.accepts(self) {
            return Err(io::Error::other(t!("editor-moved-while-saving")));
        }
        if let Some((found, reviewed)) = saved.changed {
            self.mark_conflict_with(&found, |_| reviewed);
        }
        let written = saved.result?;
        if written.recovery.is_some()
            && self.revision == saved.origin.revision
            && self.reverted_disk_edit()
        {
            self.disk_edit = None;
        }
        self.last_recovery = written.recovery;
        if self.revision == saved.origin.revision {
            // 期间没改过：和 `save` 一样封口，之后的键入另起一个撤销单元。
            self.history.mark_saved();
            if let Some(fresh) = written.fresh {
                self.text = Content::Large(Box::new(fresh));
            }
        } else {
            self.history.mark_saved_version(saved.origin.version);
        }
        self.disk_encoding = saved.origin.encoding;
        self.disk_baseline_id = self.disk_baseline_id.wrapping_add(1);
        self.disk_version = Some(DiskBaseline::Verified {
            id: self.disk_baseline_id,
            version: DiskVersion::new(&written.metadata, written.disk_revision),
        });
        self.disk_base = written.base.map(|rope| rope.to_string());
        self.finish_disk_sync(written.metadata.modified, written.metadata.len);
        Ok(())
    }
}

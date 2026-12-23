//! 先核对全部旧字节，确认只在末尾追加（例如日志持续写入）时，复用原文本和索引。
//!
//! 读、比对和接上都在后台做（[`Reread::read`]）：发起时复制整个文档内容（rope 的复制只是加
//! 引用计数；大文件复制文件句柄和行索引，不复制内容），后台对着副本比对原内容、读追加的部分
//! 并接到副本末尾；界面线程上只把接好的副本换进文档（[`Document::apply_append`]）。

use super::*;

/// 接入追加部分要用的文档内容副本，见 [`Document::append_source`]。
pub(super) enum Append {
    /// 上次读写的长度与版本包含 BOM，不能只验证解码后的正文。
    Rope {
        rope: Rope,
        disk_len: u64,
        base: DiskVersion,
    },
    /// 大文件：在副本上把行索引向后扩展；仅记录文件身份，后台扩展前会等待摘要槽位就绪。
    Large(Box<LargeText>, Option<(u64, u64)>),
}

impl std::fmt::Debug for Append {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Append::Rope { .. } => "Append::Rope",
            Append::Large(..) => "Append::Large",
        })
    }
}

/// 后台读好的追加部分，交给 [`Document::apply_append`]。
///
/// 记录已接入部分对应的文件信息。
pub(super) enum Appended {
    /// 末尾已经接上追加内容的 rope，换掉原来那份。
    Rope { rope: Rope, metadata: Metadata },
    /// 行索引已经扩展好的大文件，换掉原来那份。
    Large {
        text: Box<LargeText>,
        metadata: Metadata,
    },
}

impl Append {
    /// 读 `path` 末尾追加的部分（在后台线程上调用）。
    ///
    /// 不是只在末尾追加（原内容对不上、文件变短），或追加部分不是完整的 UTF-8 文字时返回
    /// `None`，由调用方整个重读。
    pub(super) fn read(self, path: &Path) -> Option<Appended> {
        match self {
            Append::Rope {
                rope,
                disk_len,
                base,
            } => read_rope(path, rope, disk_len, base),
            Append::Large(mut text, identity) => {
                if text.grow().is_none() || text.has_overlong_lines() {
                    return None;
                }
                let metadata = plinth_backend::fs::symlink_metadata(path).ok()?;
                if identity != metadata.unix.map(|u| (u.dev, u.ino))
                    || regular_file(&metadata).is_err()
                {
                    return None;
                }
                Some(Appended::Large { text, metadata })
            }
        }
    }
}

/// 读 `path` 中 `disk_len` 之后追加的文字，接到 `rope` 末尾。
///
/// 原有字节、文件身份或编码变化时，交回整篇重读。
fn read_rope(path: &Path, mut rope: Rope, disk_len: u64, base: DiskVersion) -> Option<Appended> {
    /// 一次追加的最大字节数（字节，16 MiB）。
    ///
    /// 追加部分整段读进内存后合成字符串，超过该值改由整个重读处理，使单次追加占用的内存有上限。
    /// 该上限取自调参：日志一类的文件每次追加量通常只有几 KB 到几百 KB。
    const MAX_APPEND: u64 = 16 << 20;

    // 文件信息与随后各段的读取来自同一次打开。
    let opened = plinth_backend::fs::open(path, 0).ok()?;
    let metadata = opened.metadata;
    let file = opened.into_handle();
    let (old, new) = (disk_len, metadata.len);
    if new <= old || new - old > MAX_APPEND || new > LARGE_FILE {
        return None;
    }

    // 有些写入者先等长改写中段再追加。对同一打开句柄分块核对，内存不随前缀增长。
    if !base.same_file(&metadata) || FileRevision::prefix(&file, old).ok()? != base.revision {
        return None;
    }

    let mut added = vec![0; (new - old) as usize];
    let read = file.read_full(old, &mut added).ok()?;
    if read != added.len() || plinth_backend::fs::symlink_metadata(path).ok()? != metadata {
        return None;
    }
    // 其他程序可能正在写入，最后一个字符只写入了部分字节：只追加前面完整的部分，其余留到下次。
    let complete = match std::str::from_utf8(&added) {
        Ok(_) => added.len(),
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        Err(_) => return None,
    };
    added.truncate(complete);
    let added = String::from_utf8(added).ok()?;
    if added.is_empty() || looks_binary(added.as_bytes()) {
        return None;
    }
    rope.insert(rope.len_chars(), &added);
    Some(Appended::Rope {
        rope,
        metadata: Metadata {
            len: old + complete as u64,
            ..metadata
        },
    })
}

impl Document {
    /// 可以复用旧内容时返回所需的副本，要求 UTF-8，大文件还要能复制文件句柄。
    pub(super) fn append_source(&self) -> Option<Append> {
        if !matches!(self.encoding, Encoding::Utf8 | Encoding::Utf8Bom) {
            return None;
        }
        let base = self.disk_version.as_ref()?;
        match &self.text {
            Content::Rope(rope) => Some(Append::Rope {
                rope: rope.clone(),
                disk_len: self.disk_len,
                base: base.resolved_verified()?,
            }),
            Content::Large(large) => (!base.is_invalidated())
                .then(|| {
                    large
                        .try_clone()
                        .ok()
                        .map(|l| Append::Large(Box::new(l), base.identity()))
                })
                .flatten(),
        }
    }

    /// 把后台读好的追加部分 `appended` 接到文档末尾。
    ///
    /// 撤销记录中的位置都在原内容范围内，追加到末尾不影响它们；当前内容就是磁盘上的内容。
    pub(super) fn apply_append(&mut self, appended: Appended) {
        let line = self.text.line_count() - 1;
        // 最后一行可能变长，其列索引不再可用。
        self.whole.forget();
        match appended {
            Appended::Rope { rope, metadata } => {
                let revision = FileRevision::utf8(&rope, self.encoding == Encoding::Utf8Bom);
                self.text = Content::Rope(rope);
                self.mark_current_saved(metadata, revision);
                self.appended_rope(line);
            }
            // 大文件：原文留在磁盘上，换上行索引向后扩展过的那份。
            Appended::Large { text, metadata } => {
                let revision = text
                    .original_revision_blocking()
                    .expect("grow produces ready revision");
                self.text = Content::Large(text);
                self.mark_current_saved(metadata, revision);
                self.highlighter.invalidate_from(line);
                self.revision += 1;
            }
        }
    }

    /// rope 末尾接上了内容，原来的最后一行是第 `line` 行：重新高亮、更新折叠。
    fn appended_rope(&mut self, line: usize) {
        self.highlighter.invalidate_from(line);
        self.revision += 1;
        self.appended(line);
    }
}

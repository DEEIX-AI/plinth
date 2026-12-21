//! 冲突副本的回执绑定写出的字节和文件身份，不改变文档的保存状态。
use super::*;

/// 独占创建副本时记录的路径、文件身份与编码后的内容摘要。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedCopy {
    path: PathBuf,
    version: DiskVersion,
    len: u64,
}

impl SavedCopy {
    /// 实际发布的同目录副本。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 核对副本仍为写出的普通文件，包含编码、BOM 和换行。
    ///
    /// # Errors
    ///
    /// 副本不可读、被替换或内容被改写时返回错误。
    pub fn verify(&self) -> io::Result<()> {
        self.version.verify(&self.path, self.len)
    }
}

impl Document {
    /// 排他创建冲突副本。调用方在工作区锁内用回执核对实际落盘的内容。
    ///
    /// # Errors
    ///
    /// 遇到已有的目录项返回 `AlreadyExists`。其他错误同 [`Document::write_copy`]。
    pub fn create_copy(&self, path: &Path) -> io::Result<SavedCopy> {
        let destination = SaveDestination {
            create_new: true,
            metadata: None,
            revision: None,
        };
        let (metadata, revision) = self.write_to(path, destination)?;
        Ok(SavedCopy {
            path: path.to_owned(),
            version: DiskVersion::new(&metadata, revision),
            len: metadata.len,
        })
    }
}

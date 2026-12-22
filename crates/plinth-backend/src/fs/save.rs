//! 本机与远端保存：优先原子替换，必要时保留文件身份并原地写入。
//!
//! 先写同目录下的临时文件，落盘后恢复原文件的权限和属组，再改名替换目标文件；断电或进程中止后
//! 目标通常是完整的旧文件或新文件。原地写入无法保证原子性，需要在同目录先创建恢复副本。

#[cfg(test)]
mod tests;

use std::io::{self, Write};
use std::path::Path;

pub use crate::local::save::{BeforePublish, BeforeReplace, SaveError, SaveOptions};
use crate::local::save_local;
use crate::meta::Metadata;

/// 把 `write` 写出的内容保存到 `path`，返回写入后的文件信息。
///
/// 文件所在的目录不存在时先创建。已有文件的权限和属组保留（macOS 上还有扩展属性和 ACL）；
/// 新文件使用默认权限。原地保存时先单独备份旧正文，写入失败时尝试恢复。
/// 若回滚也失败，[`SaveError::Recovery`] 指明旧正文的保留位置。
///
/// # Errors
///
/// 见 [`SaveError`]。远端保存不支持 `before_replace`；`before_publish` 在本机发送最终
/// 写入请求之前执行，远端在实际发布时独立核对目标版本或排他创建。
pub fn save(
    path: impl AsRef<Path>,
    options: &SaveOptions<'_>,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<Metadata, SaveError> {
    let path = path.as_ref();
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(at) = crate::locate(path) {
        // 替换前复制文件属性需要访问服务端的临时文件，本机闭包无法完成。
        if options.before_replace.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "before_replace requires a local file",
            )
            .into());
        }
        let connection = crate::remote::connection(&at.target)?;
        return connection.save(&at, options, |out| {
            write(out)?;
            if let Some(validate) = options.before_publish {
                out.flush()?;
                validate(path)?;
            }
            Ok(())
        });
    }
    save_local(path, options, write)
}

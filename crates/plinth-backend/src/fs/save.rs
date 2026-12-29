//! 本机与远端文件保存。

#[cfg(test)]
mod tests;

use std::io::{self, Write};
use std::path::Path;

pub use crate::local::save::{BeforePublish, BeforeReplace, SaveError, SaveOptions};
use crate::local::save_local;
use crate::meta::Metadata;

/// 把 `write` 写出的内容保存到 `path`，返回写入后的文件信息。
///
/// 在本机，普通保存会补建父目录，排他新建（[`SaveOptions::create_new`]）要求父目录已存在。
/// 排他新建不会覆盖同名文件或链接。
/// 通常先写同目录的临时文件，再改名替换。替换前会复制原文件的权限，并尽量保留 Unix 属组、
/// macOS 扩展属性和 ACL。
///
/// 覆盖已有文件时，若内容全在内存中，可原地写入以保留硬链接或原属主，也可通过
/// [`SaveOptions::prefer_in_place`] 主动选择。原地写入不具备原子性，写入前会在同目录
/// 备份旧正文，写入失败时尝试恢复。
///
/// # Errors
///
/// 本机原地写入和回滚都失败时，[`SaveError::Recovery`] 指明旧正文的保留位置。
/// 远端不支持 `before_replace`。`before_publish` 在客户端提交前执行，服务端独立核对目标版本
/// 或排他创建。若返回 [`SaveError::Unconfirmed`]，重试前需先确认远端文件的实际内容。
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

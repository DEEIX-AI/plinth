//! 本机文件与虚拟路径的读取。
use super::Metadata;
use crate::{locate, remote};
use std::io;
use std::path::{Path, PathBuf};

/// 远端文件一次读取最多返回的字节数（1 MiB）；分块读取远端文件时每块取这一长度，往返次数最少。
pub const MAX_READ: u32 = remote::MAX_READ;

/// 返回 `path` 的文件信息，跟随符号链接。
///
/// # Errors
///
/// 与 `std::fs::metadata` 相同；`path` 是虚拟路径时还有连接的错误，见 `crate::fs`。
pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let path = path.as_ref();
    match locate(path) {
        None => std::fs::metadata(path).map(|m| Metadata::from(&m)),
        Some(at) => remote::connection(&at.target)?.metadata(&at.path, true),
    }
}

/// 返回 `path` 的文件信息，不跟随符号链接。
///
/// # Errors
///
/// 与 `std::fs::symlink_metadata` 相同；`path` 是虚拟路径时还有连接的错误，见 `crate::fs`。
pub fn symlink_metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let path = path.as_ref();
    match locate(path) {
        None => std::fs::symlink_metadata(path).map(|m| Metadata::from(&m)),
        Some(at) => remote::connection(&at.target)?.metadata(&at.path, false),
    }
}

/// 一个路径在调用方列表中的位置，以及它在远端的路径。
type Indexed = (usize, Vec<u8>);

/// 对若干路径逐个取文件信息（跟随符号链接），结果与 `paths` 的顺序一一对应。
///
/// 远端路径由一次请求完成，不逐个往返。
pub fn metadata_many<P: AsRef<Path>>(paths: &[P]) -> Vec<io::Result<Metadata>> {
    metadata_batch(paths, true)
}

/// 与 [`metadata_many`] 一样批量读取，但不跟随末级符号链接。
pub fn symlink_metadata_many<P: AsRef<Path>>(paths: &[P]) -> Vec<io::Result<Metadata>> {
    metadata_batch(paths, false)
}

fn metadata_batch<P: AsRef<Path>>(paths: &[P], follow: bool) -> Vec<io::Result<Metadata>> {
    let mut results: Vec<Option<io::Result<Metadata>>> = Vec::new();
    // 远端的路径按主机分组，每个主机一次往返；本机的路径逐个取。
    let mut groups: Vec<(crate::Target, Vec<Indexed>)> = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        let path = path.as_ref();
        match locate(path) {
            None => {
                let found = if follow {
                    std::fs::metadata(path)
                } else {
                    std::fs::symlink_metadata(path)
                };
                results.push(Some(found.map(|m| Metadata::from(&m))));
            }
            Some(at) => {
                results.push(None);
                match groups.iter_mut().find(|(target, _)| *target == at.target) {
                    Some((_, group)) => group.push((index, at.path)),
                    None => groups.push((at.target, vec![(index, at.path)])),
                }
            }
        }
    }
    for (target, group) in groups {
        let remote: Vec<&[u8]> = group.iter().map(|(_, path)| path.as_slice()).collect();
        let found = remote::connection(&target).and_then(|c| c.metadata_many(&remote, follow));
        match found {
            Ok(found) => {
                for ((index, _), metadata) in group.iter().zip(found) {
                    results[*index] = Some(metadata);
                }
            }
            // 整组失败（没有连接、连接中断）：每个路径都是同一种错误。
            Err(error) => {
                for (index, _) in &group {
                    results[*index] = Some(Err(io::Error::new(error.kind(), error.to_string())));
                }
            }
        }
    }
    (results.into_iter())
        .map(|result| {
            result.unwrap_or_else(|| Err(remote::unavailable(remote::Unavailable::NotConnected)))
        })
        .collect()
}

/// 读取 `path` 的全部内容。
///
/// # Errors
///
/// 与 `std::fs::read` 相同；`path` 是虚拟路径时还有连接的错误，见 `crate::fs`。
pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    match locate(path) {
        None => std::fs::read(path),
        Some(at) => remote::connection(&at.target)?.read(&at.path),
    }
}

/// 读取 `path` 从 `offset` 起至多 `len` 字节，返回数据和是否已到文件末尾；`len` 超过 1 MiB 时
/// 按 1 MiB 读。
///
/// 用于只需要文件开头一部分、或要边读边处理的调用方：不把整个文件放进内存。
///
/// # Errors
///
/// 与 `std::fs::File` 的打开、定位和读取相同；`path` 是虚拟路径时还有连接的错误，见本模块的
/// 说明。
pub fn read_range(path: impl AsRef<Path>, offset: u64, len: u32) -> io::Result<(Vec<u8>, bool)> {
    use std::io::{Read, Seek};
    let path = path.as_ref();
    let len = len.min(remote::MAX_READ);
    if let Some(at) = locate(path) {
        return remote::connection(&at.target)?.read_range(&at.path, offset, len);
    }
    let mut file = std::fs::File::open(path)?;
    file.seek(io::SeekFrom::Start(offset))?;
    let mut data = Vec::new();
    file.by_ref().take(u64::from(len)).read_to_end(&mut data)?;
    // 读到的不足所要的长度：已到末尾。正好读满时再看后面还有没有。
    let end = data.len() < len as usize || file.read(&mut [0])? == 0;
    Ok((data, end))
}

/// 读取 `path` 的全部内容并按 UTF-8 解码。
///
/// # Errors
///
/// 与 `std::fs::read_to_string` 相同；`path` 是虚拟路径时还有连接的错误，见 `crate::fs`。
pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    let path = path.as_ref();
    match locate(path) {
        None => std::fs::read_to_string(path),
        Some(at) => {
            let bytes = remote::connection(&at.target)?.read(&at.path)?;
            String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
        }
    }
}

/// 返回符号链接 `path` 指向的目标。
///
/// # Errors
///
/// 与 `std::fs::read_link` 相同。`path` 是虚拟路径时，结果是远端的目标原样的写法，不是虚拟路径。
pub fn read_link(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let path = path.as_ref();
    match locate(path) {
        None => std::fs::read_link(path),
        Some(at) => {
            let target = remote::connection(&at.target)?.read_link(&at.path)?;
            #[cfg(unix)]
            let target: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(target);
            // Windows 的字符串无法表示不是有效 UTF-8 的目标，换成替换字符。
            #[cfg(not(unix))]
            let target = String::from_utf8_lossy(&target).into_owned();
            Ok(PathBuf::from(target))
        }
    }
}

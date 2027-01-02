//! Download and verify a signed update before either platform can install it.

use std::io;
use std::path::Path;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use ed25519_dalek::VerifyingKey;
use plinth_update::{Item, PayloadError};

use super::{PackageError, UpdateState};
use crate::web::{Failure, curl, wget};

/// 下载时读取已下载大小的间隔。
///
/// 取 200 毫秒：进度每秒更新五次，看起来是连续的，读取文件大小的开销可以忽略。
const PROGRESS_POLL: Duration = Duration::from_millis(200);
/// 下载更新包的等待上限（秒）。
///
/// 超过该时长仍未返回时按下载失败处理；该时长按慢速网络下传输完整个安装包留出余量。
const DOWNLOAD_TIMEOUT: u64 = 1800;

/// 两种安装方式使用相同的下载和验证步骤。传输结束后仍需核对整个文件。
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: reads staged local updater files"
)]
pub(super) fn download_verified(
    item: &Item,
    path: &Path,
    key: &VerifyingKey,
    progress: &dyn Fn(UpdateState),
    should_commit: &dyn Fn() -> bool,
) -> Result<String, PackageError> {
    let shown = std::cell::Cell::new(0);
    let show_percent = |percent| {
        if percent != shown.replace(percent) {
            progress(UpdateState::Downloading(item.version.clone(), percent));
        }
    };
    let attempt = |url: &str| download(url, path, item.length, &show_percent, should_commit);
    download_with_fallback(item, should_commit, attempt)?;
    progress(UpdateState::Verifying(item.version.clone()));
    let bytes = std::fs::read(path).map_err(|_| PackageError::Storage)?;
    verify(item, &bytes, key)?;
    let digest = plinth_config::sha256_hex(&bytes);
    if !should_commit() {
        return Err(PackageError::Download(None));
    }
    Ok(digest)
}

// Only a transport failure can retry the same release asset. Size, signature
// and storage errors are terminal. Both routes use the original signed metadata.
fn download_with_fallback(
    item: &Item,
    should_commit: &dyn Fn() -> bool,
    mut attempt: impl FnMut(&str) -> Result<(), PackageError>,
) -> Result<(), PackageError> {
    // Historical clients and Sparkle use the signed URL directly. Only
    // substitute a known Plinth release path for the first attempt.
    if let Some(asset) = item
        .url
        .strip_prefix("https://github.com/DEEIX-AI/plinth/releases/download/")
        && let Some((tag, file)) = asset.split_once('/')
        && tag.strip_prefix('v') == Some(&item.version)
        && file.starts_with(&format!("Plinth-{}-", item.version))
        && file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
    {
        let result = attempt(&format!("https://dl.plinthwrite.com/{asset}"));
        if !matches!(result, Err(PackageError::Download(_))) || !should_commit() {
            return result;
        }
    }
    attempt(&item.url)
}

/// 把 `url` 下载到 `path`：优先使用 `curl`，未安装时使用 `wget`。
///
/// 下载期间每隔 [`PROGRESS_POLL`] 按 `path` 的大小与预期的 `length`（字节）算出已下载的百分比，
/// 交给 `progress`。
///
/// # Errors
///
/// 命令无法运行或下载失败时返回错误类型。
fn download(
    url: &str,
    path: &Path,
    length: u64,
    progress: &dyn Fn(u8),
    should_commit: &dyn Fn() -> bool,
) -> Result<(), PackageError> {
    let deadline = Instant::now() + Duration::from_secs(DOWNLOAD_TIMEOUT);
    let timeout = DOWNLOAD_TIMEOUT.to_string();
    let max_size = (length > 0).then(|| length.to_string());
    let mut curl = curl();
    let proxied = plinth_editor::proxy::configured(&curl);
    let proto = if cfg!(test) {
        "=http,https,file"
    } else {
        "=https"
    };
    let proto_redir = if cfg!(test) { "=http,https" } else { "=https" };
    curl.args([
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--connect-timeout",
        "15",
        "--max-redirs",
        "5",
        "--proto",
        proto,
        "--proto-redir",
        proto_redir,
    ])
    .args(["--max-time", &timeout]);
    if let Some(limit) = &max_size {
        curl.args(["--max-filesize", limit]);
    }
    let curl = curl
        .arg("--output")
        .arg(path)
        .args(["--", url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let (child, wget) = match curl {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !cfg!(test) && !url.starts_with("https://") {
                return Err(PackageError::Download(None));
            }
            let mut cmd = wget();
            cmd.args(["--quiet", "--max-redirect=5", "--timeout", &timeout]);
            if url.starts_with("https://") {
                cmd.arg("--https-only");
            }
            let child = cmd
                .arg("--output-document")
                .arg(path)
                .args(["--", url])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| PackageError::Download(Failure::tool_error(e).public_reason()))?;
            (child, true)
        }
        result => (
            result.map_err(|e| PackageError::Download(Failure::tool_error(e).public_reason()))?,
            false,
        ),
    };
    let output =
        watch(child, path, length, deadline, progress, should_commit).map_err(|e| {
            match e.kind() {
                io::ErrorKind::InvalidData => PackageError::Size,
                io::ErrorKind::TimedOut => PackageError::Download(Some(Failure::Timeout)),
                _ => PackageError::Download(None),
            }
        })?;
    if output.status.success() {
        return Ok(());
    }
    // curl 也可能在轮询发现超限之前就因 --max-filesize 退出。
    Err(match (wget, output.status.code()) {
        (false, Some(63)) => PackageError::Size,
        (false, Some(23)) | (true, Some(3)) => PackageError::Storage,
        _ => PackageError::Download(
            crate::web::failure(
                &output,
                if wget {
                    crate::web::FetchTool::Wget
                } else {
                    crate::web::FetchTool::Curl
                },
                proxied,
            )
            .public_reason(),
        ),
    })
}

/// 等下载命令 `child` 结束，期间按 `path` 的大小报告进度（见 [`download`]），返回命令的输出。
///
/// 两个命令都只在出错时写标准错误，内容很少，结束前不读也不会写满管道。
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: update packages download to local disk"
)]
fn watch(
    mut child: Child,
    path: &Path,
    length: u64,
    deadline: Instant,
    progress: &dyn Fn(u8),
    should_commit: &dyn Fn() -> bool,
) -> io::Result<std::process::Output> {
    while child.try_wait()?.is_none() {
        if !should_commit() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::Interrupted, "更新通道已切换"));
        }
        let done = std::fs::metadata(path).map_or(0, |m| m.len());
        if length > 0 && done > length {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "下载文件超过预期大小",
            ));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "下载超时"));
        }
        progress(percent(done, length));
        std::thread::sleep(PROGRESS_POLL);
    }
    child.wait_with_output()
}

/// 已下载 `done` 字节、共 `length` 字节时的百分比，0 到 100；`length` 为 0 时为 0。
fn percent(done: u64, length: u64) -> u8 {
    if length == 0 {
        return 0;
    }
    u8::try_from(done.min(length) * 100 / length).unwrap_or(100)
}

/// 核对下载的内容：长度与 appcast 中的一致，且签名由 `key` 对应的私钥签出。
///
/// # Errors
///
/// 长度或签名不符时返回错误信息。
fn verify(item: &Item, bytes: &[u8], key: &VerifyingKey) -> Result<(), PackageError> {
    item.verify(bytes, key).map_err(|error| match error {
        PayloadError::Size => PackageError::Size,
        PayloadError::Signature => PackageError::Signature,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_package_fallback_respects_cancellation_and_integrity_errors() {
        let item = Item {
            version: "1.0.0".into(),
            url: "https://github.com/DEEIX-AI/plinth/releases/download/v1.0.0/Plinth-1.0.0-windows-x64.msi".into(),
            length: 1,
            signature: [0; 64],
        };
        for (active, error, retry) in [
            (true, PackageError::Download(Some(Failure::Network)), true),
            (false, PackageError::Download(None), false),
            (true, PackageError::Size, false),
            (true, PackageError::Storage, false),
        ] {
            let mut urls = Vec::new();
            let result = download_with_fallback(&item, &|| active, |url| {
                urls.push(url.to_owned());
                if urls.len() == 1 {
                    Err(error.clone())
                } else {
                    Ok(())
                }
            });
            assert_eq!(
                urls[0],
                "https://dl.plinthwrite.com/v1.0.0/Plinth-1.0.0-windows-x64.msi"
            );
            assert_eq!(result.is_ok(), retry);
            if retry {
                assert_eq!(urls[1], item.url);
            }
        }
    }
}

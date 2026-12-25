//! Linux 等 Unix 平台：以 AppImage 运行时（环境变量 `APPIMAGE` 指向 AppImage 文件）由应用自己
//! 更新。更新包是新版的 AppImage，下载到原文件旁边，核对后暂存，退出前才替换原文件；重新启动时等本进程
//! 结束后运行新文件。

#![allow(
    clippy::disallowed_methods,
    reason = "local-only: update packages and the binary live locally"
)]

use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use ed25519_dalek::VerifyingKey;

use super::{Item, PackageError, Prepared, UpdateState, download_verified};

/// appcast 中本平台更新包的 `sparkle:os`。
pub const OS: &str = "linux";
/// 各通道地址下本平台的 appcast 文件名；macOS 的 `appcast.xml` 由 Sparkle 的工具整个重新
/// 生成，各平台分开放。`x86_64` 沿用 `appcast-linux.xml`，不中断旧版自动更新。
pub const FEED_FILE: &str = if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    "appcast-linux-arm64.xml"
} else {
    "appcast-linux.xml"
};

/// 正在运行的 AppImage 文件；不是以 AppImage 运行时返回 `None`。
pub fn locate() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
}

/// 下载并验签，成功时保留原文件和已验证的暂存文件，直到退出时由 `commit` 替换。
pub(super) fn prepare(
    item: &Item,
    appimage: &Path,
    key: &VerifyingKey,
    progress: &dyn Fn(UpdateState),
    should_commit: &dyn Fn() -> bool,
) -> Result<Prepared, PackageError> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let dir = appimage.parent().ok_or(PackageError::Storage)?;
    let name = appimage.file_name().ok_or(PackageError::Storage)?;
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let part = dir.join(format!(
        ".{}.update-{}-{seq}",
        name.to_string_lossy(),
        std::process::id()
    ));
    // 使用 create_new + 0600 独占创建临时文件：拒绝跟随预置符号链接，并在目录不可写时尽早失败。
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&part)
        .map_err(|_| PackageError::Storage)?;
    let result = download_verified(item, &part, key, progress, should_commit).and_then(|sha256| {
        // 保留原文件权限位且仅确保属主读写执行，绝不放宽组/其他用户权限。
        let orig = std::fs::metadata(appimage).map_or(0o700, |m| m.permissions().mode());
        let mode = (orig & 0o777) | 0o700;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(mode))
            .map_err(|_| PackageError::Storage)?;
        if !should_commit() {
            return Err(PackageError::Download(None));
        }
        Ok(Prepared {
            path: appimage.to_owned(),
            staged: Some(part.clone()),
            sha256,
        })
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// 在进程退出前复核暂存文件的 SHA-256，再原子替换目标 AppImage。
pub(super) fn commit(prepared: &Prepared) -> Result<(), String> {
    if let Some(staged) = &prepared.staged {
        let bytes = std::fs::read(staged).map_err(|e| e.to_string())?;
        if plinth_config::sha256_hex(&bytes) != prepared.sha256 {
            let _ = std::fs::remove_file(staged);
            return Err("更新包校验不匹配".to_owned());
        }
        std::fs::rename(staged, &prepared.path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 进程退出前：先复核并原子替换暂存的 AppImage；要求过重新启动（`relaunch`）时，交给一个
/// shell 等本进程结束后运行新的 AppImage。
///
/// 等到本进程结束再启动，新版本才不会把自己交给仍在运行的旧进程（单实例，见 `instance`）。
pub fn after_exit(prepared: &Prepared, relaunch: bool) {
    if let Err(e) = commit(prepared) {
        eprintln!("plinth: 无法替换 AppImage：{e}");
        return;
    }
    if !relaunch {
        return;
    }
    let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; exec "$2""#;
    let spawned = Command::new("sh")
        .args(["-c", script, "sh"])
        .arg(std::process::id().to_string())
        .arg(&prepared.path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    if let Err(e) = spawned {
        eprintln!("plinth: 无法重新启动：{e}");
    }
}

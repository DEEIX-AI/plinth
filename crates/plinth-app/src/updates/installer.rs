//! Windows：按安装包留下的标记区分 NSIS、MSI，便携版只提示更新。
//!
//! 更新包通过签名核对后交给独立的 PowerShell 进程；它等应用退出后运行相应的静默安装命令，
//! 要求过重新启动时再启动新版本。MSI 的计算机级安装在需要时请求提升权限。

#![allow(
    clippy::disallowed_methods,
    reason = "local-only: update packages and install markers live locally"
)]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use ed25519_dalek::VerifyingKey;

use super::{Item, PackageError, Prepared, UpdateState, download_verified};

/// appcast 中本平台更新包的系统名称。
pub const OS: &str = "windows";
/// Windows 的更新清单；每种安装包各有一项。`x86_64` 沿用 `appcast-windows.xml`，不中断旧版自动更新。
pub const FEED_FILE: &str = if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
    "appcast-windows-arm64.xml"
} else {
    "appcast-windows.xml"
};

/// 安装包在主程序旁写入的安装类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// 当前用户的 NSIS 安装。
    Nsis,
    /// 计算机级 MSI 安装。
    Msi,
}

impl Kind {
    /// appcast 中的安装类型名称。
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Nsis => "nsis",
            Self::Msi => "msi",
        }
    }

    /// 下载到本地的安装包扩展名。
    fn extension(self) -> &'static str {
        match self {
            Self::Nsis => "exe",
            Self::Msi => "msi",
        }
    }
}

/// 读取主程序旁的标记；没有标记或类型不认识时视为便携版。
fn kind_at(exe: &Path) -> Option<Kind> {
    let marker = std::fs::read_to_string(exe.parent()?.join("plinth-installation")).ok()?;
    match marker.trim() {
        "nsis" => Some(Kind::Nsis),
        "msi" => Some(Kind::Msi),
        _ => None,
    }
}

/// 当前运行程序的安装类型。
pub(super) fn current_kind() -> Option<Kind> {
    kind_at(&std::env::current_exe().ok()?)
}

/// 正在运行的已安装程序；便携版返回 `None`。
pub fn locate() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .filter(|exe| kind_at(exe).is_some())
}

/// 下载并核对安装包，下载期间把已下载的百分比交给 `progress`；失败时删除整个临时目录。
///
/// 安装包存放在当前用户私有应用目录下的独立运行子目录中，避免使用共享临时目录。
///
/// # Errors
/// 安装类型不明、无法创建私有目录、下载或签名核对失败时返回原因。
pub(super) fn prepare(
    item: &Item,
    exe: &Path,
    key: &VerifyingKey,
    progress: &dyn Fn(UpdateState),
    should_commit: &dyn Fn() -> bool,
) -> Result<Prepared, PackageError> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let kind = kind_at(exe).ok_or(PackageError::Installation)?;
    let root = update_directory().ok_or(PackageError::Storage)?;
    plinth_config::files::ensure_private_dir(&root).map_err(|_| PackageError::Storage)?;
    // 通道切换后，旧下载可能仍在收尾。各自清理自己的目录，避免误删本进程的新任务。
    let own_prefix = format!("run-{}-", std::process::id());
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("run-") && !name.starts_with(&own_prefix) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = root.join(format!("run-{}-{seq}", std::process::id()));
    prepare_in(&dir, item, key, kind, progress, should_commit)
}

/// [`prepare`]，显式指定输出目录和安装类型，供隔离测试使用。
fn prepare_in(
    dir: &Path,
    item: &Item,
    key: &VerifyingKey,
    kind: Kind,
    progress: &dyn Fn(UpdateState),
    should_commit: &dyn Fn() -> bool,
) -> Result<Prepared, PackageError> {
    let _ = std::fs::remove_dir_all(dir);
    plinth_config::files::ensure_private_dir(dir).map_err(|_| PackageError::Storage)?;
    let setup = dir.join(format!("plinth-setup.{}", kind.extension()));
    let result = download_verified(item, &setup, key, progress, should_commit);
    match result {
        Ok(sha256) => Ok(Prepared {
            path: setup,
            staged: None,
            sha256,
        }),
        Err(e) => {
            let _ = std::fs::remove_dir_all(dir);
            Err(e)
        }
    }
}

fn update_directory() -> Option<PathBuf> {
    plinth_config::files::cache_dir()
        .or_else(plinth_config::files::state_dir)
        .map(|base| base.join("updates"))
}

// 同一用户可以同时安装 MSI 和 NSIS。升级结果只交给原安装路径。
fn result_path(exe: &Path) -> Option<PathBuf> {
    let id = plinth_config::sha256_hex(exe.as_os_str().as_encoded_bytes());
    Some(update_directory()?.join(format!("install-{id}.result")))
}

pub(super) fn last_failure() -> Option<super::install_result::InstallFailure> {
    super::install_result::take(&result_path(&locate()?)?, plinth_version::VERSION)
}

/// 启动独立的更新进程，由它等待本进程退出后复核安装包 SHA-256 再安装，并按 `relaunch` 决定是否重启。
///
/// 脚本以 `-Command` 传入，参数经环境变量传递：执行策略只限制脚本文件，不限制命令行输入，
/// 因此不需要 `-ExecutionPolicy Bypass`。安全软件的行为规则会拦截由图形界面程序发起、带
/// `-ExecutionPolicy Bypass` 的 PowerShell 进程。
pub fn after_exit(prepared: &Prepared, version: &str, relaunch: bool) {
    let result = (|| -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let kind = kind_at(&exe).ok_or("无法识别安装类型")?;
        let marker = result_path(&exe).ok_or("无法记录安装结果")?;
        std::fs::write(&marker, "start").map_err(|e| e.to_string())?;
        let system = std::env::var_os("SystemRoot").ok_or("无法找到系统目录")?;
        let powershell =
            PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        Command::new(powershell)
            .env_remove("PSModulePath")
            .env("PLINTH_UPDATE_RESULT", marker)
            .env("PLINTH_UPDATE_VERSION", version)
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(include_str!("installer/update.ps1"))
            .env("PLINTH_UPDATE_PARENT", std::process::id().to_string())
            .env("PLINTH_UPDATE_SETUP", &prepared.path)
            .env("PLINTH_UPDATE_SHA256", &prepared.sha256)
            .env("PLINTH_UPDATE_EXE", exe)
            .env("PLINTH_UPDATE_KIND", kind.name())
            .env("PLINTH_UPDATE_RELAUNCH", if relaunch { "1" } else { "0" })
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("plinth: 无法运行安装包：{e}");
        if relaunch && let Some(exe) = locate() {
            let _ = Command::new(exe).spawn();
        }
    }
}

#[cfg(test)]
mod tests;

//! 跨平台设备指纹采集与 `SHA-256` 脱敏摘要计算。
//!
//! 仅向外部输出加盐后的 64 位十六进制 `machine_hash`，绝不暴露原始硬件或系统 ID。

#![cfg(not(target_arch = "wasm32"))]

use std::path::Path;
#[cfg(any(target_os = "macos", windows))]
use std::process::Command;

use sha2::{Digest, Sha256};

const MACHINE_HASH_DOMAIN: &str = "plinth-machine-v1:";
const DEVICE_ID_FILENAME: &str = "device-id";

/// 读取当前设备标识并在指定 `state_dir` 兜底持久化 `device-id`，返回 64 位小写十六进制 `machine_hash`。
///
/// Windows 便携版检测到 `portable_dir()` 时直接使用 `state_dir/device-id`，支持随 U 盘跨设备携带而不占用多台激活名额。
///
/// # Errors
///
/// 无法读取或创建兜底 `device-id` 文件时返回 `std::io::Error`。
pub fn machine_hash_in(state_dir: &Path) -> std::io::Result<String> {
    let raw_id = if plinth_config::files::portable_dir().is_some() {
        load_or_create_device_id(state_dir)?
    } else if let Some(platform_id) = read_platform_machine_id() {
        platform_id
    } else {
        load_or_create_device_id(state_dir)?
    };

    Ok(hash_machine_id(&raw_id))
}

/// 读取当前应用 `state_dir()` 对应的 `machine_hash`。
///
/// # Errors
///
/// 无法解析状态目录或读写兜底 `device-id` 文件时返回 `std::io::Error`。
pub fn current_machine_hash() -> std::io::Result<String> {
    let state_dir = plinth_config::files::state_dir()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "missing state_dir"))?;
    machine_hash_in(&state_dir)
}

/// 对原始设备 ID 做应用域分隔 `SHA-256` 摘要，返回 64 位小写十六进制字符串。
pub fn hash_machine_id(raw_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(MACHINE_HASH_DOMAIN.as_bytes());
    hasher.update(raw_id.trim().as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn read_platform_machine_id() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        read_macos_platform_uuid()
    }
    #[cfg(windows)]
    {
        read_windows_machine_guid()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        read_linux_machine_id()
    }
}

#[cfg(target_os = "macos")]
fn read_macos_platform_uuid() -> Option<String> {
    let output = Command::new("ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_ioreg_uuid(&stdout)
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn parse_ioreg_uuid(output: &str) -> Option<String> {
    for line in output.lines() {
        if !line.contains("IOPlatformUUID") {
            continue;
        }
        if let Some((_, rhs)) = line.split_once('=') {
            let trimmed = rhs.trim().trim_matches('"').trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

#[cfg(windows)]
fn read_windows_machine_guid() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = Command::new("reg")
        .args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\Cryptography",
            "/v",
            "MachineGuid",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_windows_reg_guid(&stdout)
}

#[cfg(any(test, windows))]
pub(crate) fn parse_windows_reg_guid(output: &str) -> Option<String> {
    for line in output.lines() {
        let trimmed = line.trim();
        if !trimmed.contains("MachineGuid") {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let _name = parts.next()?;
        let _ty = parts.next()?;
        let value = parts.next()?.trim();
        if !value.is_empty() {
            return Some(value.to_owned());
        }
    }
    None
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read_linux_machine_id() -> Option<String> {
    for path in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
        if let Ok(content) = std::fs::read_to_string(path) {
            let trimmed = content.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn load_or_create_device_id(state_dir: &Path) -> std::io::Result<String> {
    plinth_config::files::ensure_private_dir(state_dir)?;
    let path = state_dir.join(DEVICE_ID_FILENAME);
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let trimmed = existing.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_owned());
        }
    }

    let generated = generate_uuid_v4()?;
    plinth_config::files::write_atomic_bytes(&path, generated.as_bytes())?;
    set_private_file_mode(&path)?;
    Ok(generated)
}

fn generate_uuid_v4() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    ))
}

pub(crate) fn set_private_file_mode(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

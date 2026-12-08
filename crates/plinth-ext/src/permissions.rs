//! 扩展最小权限模型、风险评级与规范化权限哈希。

use serde::{Deserialize, Serialize};

use crate::manifest::{ConfigurationSchema, Manifest, Tier};

/// 扩展的风险评级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    /// 纯声明式数据，无任何外部权限。
    Low,
    /// 包含包内脚本但未申请高危外部权限。
    Medium,
    /// 申请了网络、文档读写、工作区或剪贴板权限。
    High,
    /// 申请了外部进程执行权限。
    Critical,
}

/// 文档访问权限级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocumentPermission {
    /// 仅读取当前文档内容与选区。
    Read,
    /// 允许通过单步撤销事务修改当前文档。
    Write,
}

/// 工作区访问权限级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspacePermission {
    /// 仅读取打开的工作区目录内容。
    Read,
}

/// `[permissions]` 最小权限白名单声明。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permissions {
    /// 当前文档访问权限。
    #[serde(default)]
    pub document: Option<DocumentPermission>,
    /// 工作区访问权限。
    #[serde(default)]
    pub workspace: Option<WorkspacePermission>,
    /// 剪贴板读写权限。
    #[serde(default)]
    pub clipboard: Option<bool>,
    /// 允许宿主代发网络请求的精确 `https://host[:port]` 或 `{config.<key>}` 白名单。
    #[serde(default)]
    pub network: Vec<String>,
    /// 允许执行的精确命令名白名单。
    #[serde(default)]
    pub process: Vec<String>,
}

impl Permissions {
    /// 判断权限表是否未声明任何实际权限。
    pub fn is_empty(&self) -> bool {
        self.document.is_none()
            && self.workspace.is_none()
            && self.clipboard != Some(true)
            && self.network.is_empty()
            && self.process.is_empty()
    }
}

/// 校验 `[permissions]` 声明合法性；若有配置引用则联动校验 `{config.<key>}`。
///
/// # Errors
///
/// 当 L0 扩展声明权限、或出现通配符/非法 URL/非法命令名时返回错误列表。
pub fn validate_permissions(
    manifest: &Manifest,
    configuration: Option<&ConfigurationSchema>,
) -> Vec<String> {
    let mut errors = Vec::new();
    let Some(perms) = &manifest.permissions else {
        return errors;
    };
    if !manifest.contributes.has_l1() {
        errors.push("permissions: L0 extensions must omit [permissions]".to_owned());
        return errors;
    }
    if manifest.tier() == Tier::L0 {
        errors.push("permissions: L0 extensions cannot declare permissions".to_owned());
    }

    let static_hosts: Vec<&str> = perms
        .network
        .iter()
        .filter(|item| !item.starts_with("{config."))
        .map(String::as_str)
        .collect();

    for entry in &perms.network {
        if let Some(rest) = entry.strip_prefix("{config.")
            && let Some(key) = rest.strip_suffix('}')
        {
            let Some(schema) = configuration else {
                errors.push(format!(
                    "permissions.network: `{entry}` requires [contributes.configuration]"
                ));
                continue;
            };
            let Some(prop) = schema.properties.get(key) else {
                errors.push(format!(
                    "permissions.network: `{entry}` references unknown config `{key}`"
                ));
                continue;
            };
            if let Some(default) = &prop.default {
                match default.as_str() {
                    Some("") => {}
                    Some(url) if is_valid_https_origin(url) && static_hosts.contains(&url) => {}
                    Some(url) => errors.push(format!(
                        "permissions.network: default `{url}` for `{key}` must be empty or listed in static permissions.network"
                    )),
                    None => errors.push(format!(
                        "permissions.network: default for `{key}` must be a string"
                    )),
                }
            }
            continue;
        }
        if !is_valid_https_origin(entry) {
            errors.push(format!(
                "permissions.network: `{entry}` must be an exact `https://host[:port]` origin without wildcards or paths"
            ));
        }
    }

    for cmd in &perms.process {
        if !is_valid_process_name(cmd) {
            errors.push(format!(
                "permissions.process: `{cmd}` must be a plain command name without path separators or wildcards"
            ));
        }
    }
    errors
}

/// 判断网络权限项是否为合法的精确 `https://host[:port]` 源。
pub fn is_valid_https_origin(origin: &str) -> bool {
    let Some(authority) = origin.strip_prefix("https://") else {
        return false;
    };
    if authority.is_empty()
        || authority.bytes().any(|b| b <= 0x20 || b == 0x7f)
        || authority.contains(['/', '?', '#', '*', '@', '\\', '%'])
        || authority.starts_with('.')
        || authority.ends_with('.')
    {
        return false;
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = rest.split_once(']') else {
            return false;
        };
        if ipv6.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        let port = if tail.is_empty() {
            None
        } else if let Some(p) = tail.strip_prefix(':') {
            Some(p)
        } else {
            return false;
        };
        (ipv6, port)
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        if host.is_empty()
            || host.contains(':')
            || host.split('.').any(|label| {
                label.is_empty()
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return false;
        }
        (host, port)
    };
    if host.is_empty() {
        return false;
    }
    if let Some(port) = port {
        let Ok(num) = port.parse::<u16>() else {
            return false;
        };
        if num == 0 || (port.len() > 1 && port.starts_with('0')) {
            return false;
        }
    }
    true
}

/// 判断外部命令名是否为纯命令名（不含路径分隔符、通配符或空白）。
pub fn is_valid_process_name(cmd: &str) -> bool {
    !cmd.is_empty()
        && !cmd.contains(['/', '\\', '*', '?', '\0'])
        && !cmd.chars().any(char::is_whitespace)
}

/// 根据清单及脚本存在情况推导扩展的风险评级。
pub fn risk_level(manifest: &Manifest, has_scripts: bool) -> RiskLevel {
    let Some(perms) = &manifest.permissions else {
        return if has_scripts {
            RiskLevel::Medium
        } else {
            RiskLevel::Low
        };
    };
    if !perms.process.is_empty() {
        RiskLevel::Critical
    } else if perms.document.is_some()
        || perms.workspace.is_some()
        || perms.clipboard == Some(true)
        || !perms.network.is_empty()
    {
        RiskLevel::High
    } else if has_scripts {
        RiskLevel::Medium
    } else {
        RiskLevel::Low
    }
}

/// 计算权限集合的确定性 SHA-256 指纹（小写十六进制），用于授权快照与提权检测。
pub fn permissions_hash(perms: Option<&Permissions>) -> String {
    let mut normalized = perms.cloned().unwrap_or_default();
    normalized.network.sort();
    normalized.network.dedup();
    normalized.process.sort();
    normalized.process.dedup();
    if normalized.clipboard == Some(false) {
        normalized.clipboard = None;
    }
    let bytes = serde_json::to_vec(&normalized).unwrap_or_default();
    sha256_hex(&bytes)
}

/// 判断权限是否从 `old` 扩大到了 `new`（新增项或文档权限从读升级到写）。
pub fn permissions_expanded(old: Option<&Permissions>, new: Option<&Permissions>) -> bool {
    let old = old.cloned().unwrap_or_default();
    let new = new.cloned().unwrap_or_default();
    if new.document > old.document {
        return true;
    }
    if new.workspace > old.workspace {
        return true;
    }
    if new.clipboard == Some(true) && old.clipboard != Some(true) {
        return true;
    }
    if new.network.iter().any(|h| !old.network.contains(h)) {
        return true;
    }
    if new.process.iter().any(|p| !old.process.contains(p)) {
        return true;
    }
    false
}

/// 计算字节切片的 SHA-256 小写十六进制摘要（零外部依赖、零 `unsafe`）。
pub fn sha256_hex(data: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = sha256(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for block in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        let next = [a, b, c, d, e, f, g, h];
        for (s, delta) in state.iter_mut().zip(next) {
            *s = s.wrapping_add(delta);
        }
    }

    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

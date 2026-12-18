//! 离线许可证票据（Signed Lease）数据结构与 `Ed25519` 本地验签。

use std::fmt;

use serde::{Deserialize, Serialize};

#[cfg(not(target_arch = "wasm32"))]
use ed25519_dalek::{Signature, VerifyingKey};

#[cfg(not(target_arch = "wasm32"))]
use crate::base64url;

/// 支持的票据信封与载荷版本号。
pub const LEASE_SCHEMA_VERSION: u32 = 1;

/// 校验证书签发时间时允许的最大系统时钟回拨宽容窗口（24 小时）。
#[cfg(not(target_arch = "wasm32"))]
pub const LEASE_FUTURE_TOLERANCE_SECS: i64 = 86_400;

/// 服务端下发的 `Ed25519` 离线票据信封。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedLeaseEnvelope {
    /// 票据格式版本，当前固定为 `1`。
    pub schema_version: u32,
    /// `LeasePayload` 紧凑 JSON 字符串的 `UTF-8` 字节经 `Base64url` 编码后的载荷；签名直接覆盖本字段原始字节。
    pub payload_b64: String,
    /// 64 字节 `Ed25519` 签名的 `Base64url` 编码。
    pub signature_b64: String,
}

/// 票据解码后的完整载荷。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeasePayload {
    /// 载荷格式版本，当前固定为 `1`。
    pub schema_version: u32,
    /// 单次签发生成的全局唯一票据标识。
    pub lease_id: String,
    /// 服务端签发时间（Unix 秒级时间戳）。
    pub issued_at: i64,
    /// 建议客户端静默联网续签的时间点（Unix 秒级时间戳）。
    pub refresh_after: i64,
    /// 离线宽限期截止时间（Unix 秒级时间戳）。
    pub lease_valid_until: i64,
    /// 桌面客户端买断授权信息。
    pub desktop: DesktopLease,
    /// 预留的云端订阅与托管额度信息。
    pub cloud: CloudLease,
}

/// 桌面客户端买断授权字段。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopLease {
    /// 授权档位标识（如 `pro_lifetime`）。
    pub plan: String,
    /// 买断覆盖的主版本号（如 `1` 对应 `v1.x`）。
    pub major_version: u32,
    /// 单把密钥允许同时激活的设备上限。
    pub activation_limit: u32,
    /// 服务端为当前设备激活记录生成的实例标识。
    pub instance_id: String,
    /// 绑定的设备指纹 `SHA-256` 摘要（64 位小写十六进制）。
    pub machine_hash: String,
    /// 脱敏展示用的密钥尾号（如 `PLINTH-****-9A2F`）。
    pub key_hint: String,
}

/// 预留的云端服务字段。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudLease {
    /// 官方云同步是否激活。
    pub sync_active: bool,
    /// 托管 AI 额度模式（当前为 `none`）。
    pub ai_credits_mode: String,
}

/// 通过 `Ed25519` 验签及设备绑定检查后的票据结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedLease {
    /// 已验签并解析的载荷。
    pub payload: LeasePayload,
    /// 是否已到 `refresh_after` 建议续签时间。
    pub needs_refresh: bool,
    /// 是否已超过 `lease_valid_until` 离线宽限期上限。
    pub expired: bool,
}

/// 票据验签或字段校验失败原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaseError {
    /// 不支持的 `schema_version`。
    UnsupportedSchema(u32),
    /// 硬编码的 `Ed25519` 公钥无效。
    InvalidPublicKey,
    /// 签名字符串解码失败或长度不为 64 字节。
    InvalidSignatureEncoding,
    /// `Ed25519` 签名校验不通过（票据被篡改或非官方私钥签发）。
    SignatureMismatch,
    /// `payload_b64` 解码失败或不是合法 `LeasePayload` JSON。
    InvalidPayload,
    /// 票据中的 `machine_hash` 与当前设备不匹配。
    MachineMismatch,
    /// 本机时间远早于票据签发时间（系统时钟疑似被大幅回拨）。
    ClockSkewed,
}

impl fmt::Display for LeaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchema(v) => write!(f, "unsupported lease schema version: {v}"),
            Self::InvalidPublicKey => f.write_str("invalid license verifying public key"),
            Self::InvalidSignatureEncoding => f.write_str("invalid lease signature encoding"),
            Self::SignatureMismatch => f.write_str("lease signature verification failed"),
            Self::InvalidPayload => f.write_str("invalid lease payload"),
            Self::MachineMismatch => f.write_str("lease does not belong to this device"),
            Self::ClockSkewed => f.write_str("system clock is earlier than lease issue time"),
        }
    }
}

impl std::error::Error for LeaseError {}

/// 使用硬编码的 32 字节 `Ed25519` 公钥校验离线票据，并检查设备指纹与有效期。
///
/// # Errors
///
/// 签名无效、格式不支持、设备指纹不匹配或系统时间显著早于签发时间时返回对应 [`LeaseError`]。
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_lease(
    envelope: &SignedLeaseEnvelope,
    public_key_raw: &[u8; 32],
    expected_machine_hash: &str,
    now_unix: i64,
) -> Result<VerifiedLease, LeaseError> {
    if envelope.schema_version != LEASE_SCHEMA_VERSION {
        return Err(LeaseError::UnsupportedSchema(envelope.schema_version));
    }

    let sig_bytes =
        base64url::decode(&envelope.signature_b64).ok_or(LeaseError::InvalidSignatureEncoding)?;
    let sig_array: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| LeaseError::InvalidSignatureEncoding)?;
    let signature = Signature::from_bytes(&sig_array);

    let verifying_key =
        VerifyingKey::from_bytes(public_key_raw).map_err(|_| LeaseError::InvalidPublicKey)?;

    verifying_key
        .verify_strict(envelope.payload_b64.as_bytes(), &signature)
        .map_err(|_| LeaseError::SignatureMismatch)?;

    let payload_bytes =
        base64url::decode(&envelope.payload_b64).ok_or(LeaseError::InvalidPayload)?;
    let payload: LeasePayload =
        serde_json::from_slice(&payload_bytes).map_err(|_| LeaseError::InvalidPayload)?;

    if payload.schema_version != LEASE_SCHEMA_VERSION {
        return Err(LeaseError::UnsupportedSchema(payload.schema_version));
    }

    if payload.desktop.machine_hash != expected_machine_hash {
        return Err(LeaseError::MachineMismatch);
    }

    if now_unix.saturating_add(LEASE_FUTURE_TOLERANCE_SECS) < payload.issued_at {
        return Err(LeaseError::ClockSkewed);
    }

    Ok(VerifiedLease {
        needs_refresh: now_unix >= payload.refresh_after,
        expired: now_unix > payload.lease_valid_until,
        payload,
    })
}

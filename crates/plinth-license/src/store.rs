//! 本地试用状态机、时钟异常保护与 `state_dir()/license.json` 原子持久化。

use std::fmt;

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

#[cfg(not(target_arch = "wasm32"))]
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use sha2::{Digest, Sha256};

#[cfg(not(target_arch = "wasm32"))]
use crate::lease::{LeaseError, SignedLeaseEnvelope, verify_lease};
#[cfg(not(target_arch = "wasm32"))]
use crate::machine::{machine_hash_in, set_private_file_mode};

/// 免费试用总时长（7 天）。
pub const TRIAL_DURATION_SECS: i64 = 7 * 86_400;

/// 允许的系统时钟自然漂移或跨时区误差容忍窗口（24 小时）。
pub const CLOCK_ROLLBACK_TOLERANCE_SECS: i64 = 86_400;

/// 刷新 `last_seen_at` 落盘的最小间隔（1 小时），避免高频写盘。
#[cfg(not(target_arch = "wasm32"))]
const LAST_SEEN_PERSIST_INTERVAL_SECS: i64 = 3_600;

#[cfg(not(target_arch = "wasm32"))]
const LICENSE_FILENAME: &str = "license.json";
#[cfg(not(target_arch = "wasm32"))]
const LICENSE_FILE_VERSION: u32 = 1;
#[cfg(not(target_arch = "wasm32"))]
const TRIAL_INTEGRITY_DOMAIN: &str = "plinth-trial-v1:";

/// 当前客户端的授权状态枚举。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LicenseState {
    /// 处于 7 天全功能免费试用期，`days_left` 取值 `1..=7`。
    ActiveTrial {
        /// 向上取整后的剩余试用天数。
        days_left: u8,
    },
    /// 7 天试用已到期或本地试用校验被篡改，进入只读保护模式。
    TrialExpiredReadOnly,
    /// 检测到系统时钟被大幅回拨，暂停编辑直到时间恢复正常。
    ClockTampered,
    /// 已通过 `Ed25519` 离线验签激活。
    Licensed {
        /// 授权档位（如 `pro_lifetime`）。
        plan: String,
        /// 买断覆盖的主版本号。
        major_version: u32,
        /// 脱敏展示的密钥尾号（如 `PLINTH-****-9A2F`）。
        key_hint: String,
        /// 当前设备对应的服务端实例标识。
        instance_id: String,
        /// 已过 7 天 `refresh_after`，建议后台静默联网续签。
        needs_refresh: bool,
    },
    /// 超过 30 天离线宽限期仍未续签，提示联网验证。
    LeaseExpiredPending {
        /// 脱敏展示的密钥尾号。
        key_hint: String,
        /// 当前设备对应的服务端实例标识。
        instance_id: String,
    },
    /// 浏览器 `wasm32` 演示环境固定状态。
    WebDemo,
}

/// 业务层唯一读取的统一权益摘要（禁止上层直接判断 `is_paid: bool`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entitlements {
    /// 是否允许编辑、新建与写盘保存；为 `false` 时保留只读浏览、复制与原文件访问能力。
    pub can_edit: bool,
    /// 细粒度授权状态。
    pub license_state: LicenseState,
    /// 试用期内剩余天数；到期时为 `Some(0)`，已激活或 Web 演示为 `None`。
    pub trial_days_left: Option<u8>,
}

impl Entitlements {
    /// 返回 `wasm32` 演示环境的固定只读/试用兜底权益，不访问本机存储或密码学库。
    #[must_use]
    pub fn web_demo() -> Self {
        Self {
            can_edit: true,
            license_state: LicenseState::WebDemo,
            trial_days_left: None,
        }
    }

    /// 生成可安全放入「复制脱敏诊断信息」的摘要字符串，绝不含完整密钥、设备指纹或实例 ID。
    #[must_use]
    pub fn diagnostic_summary(&self) -> String {
        match &self.license_state {
            LicenseState::ActiveTrial { days_left } => {
                format!("license: active_trial({days_left}d)")
            }
            LicenseState::TrialExpiredReadOnly => "license: trial_expired".to_owned(),
            LicenseState::ClockTampered => "license: clock_anomaly".to_owned(),
            LicenseState::Licensed {
                plan,
                major_version,
                needs_refresh,
                ..
            } => {
                if *needs_refresh {
                    format!("license: {plan}_v{major_version} (refresh_due)")
                } else {
                    format!("license: {plan}_v{major_version}")
                }
            }
            LicenseState::LeaseExpiredPending { .. } => "license: lease_expired".to_owned(),
            LicenseState::WebDemo => "license: web_demo".to_owned(),
        }
    }
}

/// 授权存储与校验错误。
#[derive(Debug)]
pub enum LicenseError {
    /// 本机状态目录解析或磁盘读写错误。
    Io(std::io::Error),
    /// 本地票据 `JSON` 解析或序列化错误。
    Json(serde_json::Error),
    /// 离线票据验签或设备绑定校验失败。
    #[cfg(not(target_arch = "wasm32"))]
    Lease(LeaseError),
}

impl fmt::Display for LicenseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "license storage I/O error: {err}"),
            Self::Json(err) => write!(f, "license storage JSON error: {err}"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Lease(err) => write!(f, "license lease error: {err}"),
        }
    }
}

impl std::error::Error for LicenseError {}

impl From<std::io::Error> for LicenseError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<serde_json::Error> for LicenseError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<LeaseError> for LicenseError {
    fn from(value: LeaseError) -> Self {
        Self::Lease(value)
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Serialize, Deserialize)]
struct TrialRecord {
    first_seen_at: i64,
    last_seen_at: i64,
    integrity_tag: String,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Serialize, Deserialize)]
struct LicenseFile {
    version: u32,
    trial: Option<TrialRecord>,
    lease: Option<SignedLeaseEnvelope>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Default for LicenseFile {
    fn default() -> Self {
        Self {
            version: LICENSE_FILE_VERSION,
            trial: None,
            lease: None,
        }
    }
}

/// 负责读写 `state_dir()/license.json` 并推算当前 [`Entitlements`] 的本地存储控制器。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub struct LicenseStore {
    state_dir: PathBuf,
    public_key: [u8; 32],
    machine_hash: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl LicenseStore {
    /// 使用指定的 `state_dir`、`Ed25519` 公钥和 `machine_hash` 构造存储控制器（适用于测试隔离）。
    #[must_use]
    pub fn open_in(state_dir: PathBuf, public_key: [u8; 32], machine_hash: String) -> Self {
        Self {
            state_dir,
            public_key,
            machine_hash,
        }
    }

    /// 使用默认 `plinth_config::files::state_dir()` 与本机 `machine_hash` 构造存储控制器。
    ///
    /// # Errors
    ///
    /// 无法解析状态目录或采集本机设备指纹摘要时返回 [`LicenseError`]。
    pub fn open_default(public_key: [u8; 32]) -> Result<Self, LicenseError> {
        let state_dir = plinth_config::files::state_dir().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "missing state_dir")
        })?;
        let machine_hash = machine_hash_in(&state_dir)?;
        Ok(Self::open_in(state_dir, public_key, machine_hash))
    }

    /// 返回绑定的 64 位十六进制 `machine_hash`。
    #[must_use]
    pub fn machine_hash(&self) -> &str {
        &self.machine_hash
    }

    /// 返回本地状态文件完整路径（`state_dir/license.json`）。
    #[must_use]
    pub fn license_path(&self) -> PathBuf {
        self.state_dir.join(LICENSE_FILENAME)
    }

    /// 按当前系统时间计算权益并维护试用记录。
    ///
    /// # Errors
    ///
    /// 读写 `license.json` 失败时返回 [`LicenseError`]。
    pub fn evaluate(&mut self) -> Result<Entitlements, LicenseError> {
        self.evaluate_at(current_unix_secs())
    }

    /// 按给定的 Unix 秒级时间戳 `now_unix` 计算权益并维护试用记录（便于确定性单测）。
    ///
    /// # Errors
    ///
    /// 读写 `license.json` 失败时返回 [`LicenseError`]。
    pub fn evaluate_at(&mut self, now_unix: i64) -> Result<Entitlements, LicenseError> {
        let (mut file, mut dirty) = self.load_or_default()?;
        if file.trial.is_none() {
            file.trial = Some(self.new_trial_record(now_unix));
            dirty = true;
        }

        // 先检查离线票据（即使已过试用期，有效票据依然解锁）。
        let lease_result = file
            .lease
            .as_ref()
            .map(|envelope| verify_lease(envelope, &self.public_key, &self.machine_hash, now_unix));

        let entitlements = match lease_result {
            Some(Ok(verified)) => {
                if verified.expired {
                    Entitlements {
                        can_edit: false,
                        license_state: LicenseState::LeaseExpiredPending {
                            key_hint: verified.payload.desktop.key_hint,
                            instance_id: verified.payload.desktop.instance_id,
                        },
                        trial_days_left: None,
                    }
                } else {
                    Entitlements {
                        can_edit: true,
                        license_state: LicenseState::Licensed {
                            plan: verified.payload.desktop.plan,
                            major_version: verified.payload.desktop.major_version,
                            key_hint: verified.payload.desktop.key_hint,
                            instance_id: verified.payload.desktop.instance_id,
                            needs_refresh: verified.needs_refresh,
                        },
                        trial_days_left: None,
                    }
                }
            }
            Some(Err(LeaseError::ClockSkewed)) => Entitlements {
                can_edit: false,
                license_state: LicenseState::ClockTampered,
                trial_days_left: None,
            },
            Some(Err(_)) | None => {
                let Some(trial) = file.trial.as_mut() else {
                    return Ok(Entitlements {
                        can_edit: false,
                        license_state: LicenseState::TrialExpiredReadOnly,
                        trial_days_left: Some(0),
                    });
                };
                if !self.verify_trial_record(trial) || trial.last_seen_at < trial.first_seen_at {
                    Entitlements {
                        can_edit: false,
                        license_state: LicenseState::TrialExpiredReadOnly,
                        trial_days_left: Some(0),
                    }
                } else if now_unix
                    < trial
                        .last_seen_at
                        .saturating_sub(CLOCK_ROLLBACK_TOLERANCE_SECS)
                {
                    Entitlements {
                        can_edit: false,
                        license_state: LicenseState::ClockTampered,
                        trial_days_left: None,
                    }
                } else {
                    if now_unix.saturating_sub(trial.last_seen_at)
                        >= LAST_SEEN_PERSIST_INTERVAL_SECS
                    {
                        trial.last_seen_at = now_unix;
                        trial.integrity_tag =
                            compute_trial_tag(&self.machine_hash, trial.first_seen_at, now_unix);
                        dirty = true;
                    }

                    let elapsed = now_unix.saturating_sub(trial.first_seen_at);
                    if elapsed < TRIAL_DURATION_SECS {
                        let remaining = TRIAL_DURATION_SECS - elapsed;
                        let days_left =
                            (remaining.saturating_add(86_399) / 86_400).clamp(1, 7) as u8;
                        Entitlements {
                            can_edit: true,
                            license_state: LicenseState::ActiveTrial { days_left },
                            trial_days_left: Some(days_left),
                        }
                    } else {
                        Entitlements {
                            can_edit: false,
                            license_state: LicenseState::TrialExpiredReadOnly,
                            trial_days_left: Some(0),
                        }
                    }
                }
            }
        };

        if dirty {
            self.write_file(&file)?;
        }

        Ok(entitlements)
    }

    /// 验签并保存服务端下发的新离线票据，同时返回最新 [`Entitlements`]。
    ///
    /// # Errors
    ///
    /// 票据验签失败、设备指纹不匹配或落盘失败时返回 [`LicenseError`]。
    pub fn save_lease(
        &mut self,
        envelope: SignedLeaseEnvelope,
        now_unix: i64,
    ) -> Result<Entitlements, LicenseError> {
        let _verified = verify_lease(&envelope, &self.public_key, &self.machine_hash, now_unix)?;
        let (mut file, _) = self.load_or_default()?;
        if file.trial.is_none() {
            file.trial = Some(self.new_trial_record(now_unix));
        }
        file.lease = Some(envelope);
        self.write_file(&file)?;
        self.evaluate_at(now_unix)
    }

    /// 清除本地离线票据（用于设备停用或服务端吊销通知），保留试用记录并重新评估权益。
    ///
    /// # Errors
    ///
    /// 读写 `license.json` 失败时返回 [`LicenseError`]。
    pub fn clear_lease(&mut self, now_unix: i64) -> Result<Entitlements, LicenseError> {
        let (mut file, _) = self.load_or_default()?;
        file.lease = None;
        self.write_file(&file)?;
        self.evaluate_at(now_unix)
    }

    fn new_trial_record(&self, now_unix: i64) -> TrialRecord {
        TrialRecord {
            first_seen_at: now_unix,
            last_seen_at: now_unix,
            integrity_tag: compute_trial_tag(&self.machine_hash, now_unix, now_unix),
        }
    }

    fn verify_trial_record(&self, trial: &TrialRecord) -> bool {
        let expected =
            compute_trial_tag(&self.machine_hash, trial.first_seen_at, trial.last_seen_at);
        constant_time_eq(trial.integrity_tag.as_bytes(), expected.as_bytes())
    }

    fn load_or_default(&self) -> Result<(LicenseFile, bool), LicenseError> {
        let path = self.license_path();
        match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<LicenseFile>(&bytes) {
                Ok(parsed) if parsed.version == LICENSE_FILE_VERSION => Ok((parsed, false)),
                Ok(_) | Err(_) => {
                    // 文件损坏或未知格式时，不能重置试用期给用户无限续期；
                    // 但若之前只是空文件，重新初始化。仅当完全无法解析时返回只读或重建需谨慎：
                    // 这里以最小写入重建，若已有不可读内容视为已到期保护更稳妥，
                    // 但为了兼容首次异常，先返回带 0 完整性校验的失效试用。
                    Ok((
                        LicenseFile {
                            version: LICENSE_FILE_VERSION,
                            trial: Some(TrialRecord {
                                first_seen_at: 0,
                                last_seen_at: 0,
                                integrity_tag: "corrupted".to_owned(),
                            }),
                            lease: None,
                        },
                        false,
                    ))
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok((LicenseFile::default(), true))
            }
            Err(err) => Err(err.into()),
        }
    }

    fn write_file(&self, file: &LicenseFile) -> Result<(), LicenseError> {
        plinth_config::files::ensure_private_dir(&self.state_dir)?;
        let path = self.license_path();
        let bytes = serde_json::to_vec_pretty(file)?;
        plinth_config::files::write_atomic_bytes(&path, &bytes)?;
        set_private_file_mode(&path)?;
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn compute_trial_tag(machine_hash: &str, first_seen_at: i64, last_seen_at: i64) -> String {
    let mut hasher = Sha256::new();
    hasher.update(TRIAL_INTEGRITY_DOMAIN.as_bytes());
    hasher.update(machine_hash.as_bytes());
    hasher.update(b":");
    hasher.update(first_seen_at.to_string().as_bytes());
    hasher.update(b":");
    hasher.update(last_seen_at.to_string().as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(not(target_arch = "wasm32"))]
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(not(target_arch = "wasm32"))]
fn current_unix_secs() -> i64 {
    i64::try_from(
        web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    )
    .unwrap_or(i64::MAX)
}

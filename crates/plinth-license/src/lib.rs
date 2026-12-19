//! `plinth-license`：本地试用状态机、设备指纹摘要与 `Ed25519` 离线许可证验签库。
//!
//! 该 crate 不包含任何 GUI 依赖；在 `wasm32` 目标下仅提供固定演示权益，确保
//! `plinth-web` 不引入文件系统与密码学依赖。

pub mod base64url;
pub mod lease;
#[cfg(not(target_arch = "wasm32"))]
pub mod machine;
pub mod store;

#[cfg(not(target_arch = "wasm32"))]
pub use lease::verify_lease;
pub use lease::{
    CloudLease, DesktopLease, LEASE_SCHEMA_VERSION, LeaseError, LeasePayload, SignedLeaseEnvelope,
    VerifiedLease,
};
#[cfg(not(target_arch = "wasm32"))]
pub use machine::{current_machine_hash, hash_machine_id, machine_hash_in};
#[cfg(not(target_arch = "wasm32"))]
pub use store::LicenseStore;
pub use store::{
    CLOCK_ROLLBACK_TOLERANCE_SECS, Entitlements, LicenseError, LicenseState, TRIAL_DURATION_SECS,
};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

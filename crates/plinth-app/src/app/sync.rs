//! 工作区 BYOS / Git / E2EE 多端同步编排与系统云盘互斥守卫。

#[cfg(not(target_arch = "wasm32"))]
mod curl;
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
mod git;
#[cfg(not(target_arch = "wasm32"))]
mod github;
#[cfg(not(target_arch = "wasm32"))]
mod s3;
#[cfg(not(target_arch = "wasm32"))]
mod webdav;

use std::path::Path;

use plinth_i18n::t;

#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) use desktop::validate_git_binding;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use desktop::{SyncGuard, SyncOutcome};

use crate::app::App;

/// 强制校验本地路径 `path` 是否允许绑定内置远端同步：
/// 一旦检测到目录已处于 iCloud / `OneDrive` / Dropbox / Google Drive 等系统云盘客户端托管之下，
/// 硬性拦截并返回面向用户的解释原因，严防双重同步互咬。
///
/// # Errors
///
/// 目录受系统云盘托管或与私有恢复数据重叠时返回原因。
pub(crate) fn validate_sync_binding(path: &Path) -> Result<(), String> {
    if plinth_config::files::state_dir()
        .is_some_and(|state| plinth_config::files::overlaps_private_state(path, &state))
    {
        return Err(t!("sync-private-state-blocked").to_owned());
    }
    let provider = crate::system::detect_sync_provider(path);
    if provider.is_system_managed() {
        return Err(t!("sync-double-sync-blocked", provider = provider.label()));
    }
    Ok(())
}

impl App {
    /// 对当前打开的工作区执行一轮同步（尊重系统云盘互斥拦截与 E2EE 配置）。
    pub(crate) fn sync_active_workspace(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            self.flash(t!("sync-web-unsupported"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_active_workspace_desktop();
    }
}

//! 扩展状态文件（`extensions-state.json`）的原子并发读写。
use crate::Package;
use plinth_ext::ExtensionsState;
use std::path::Path;

/// 从磁盘读取扩展启停与语言包状态。格式损坏、版本不兼容或链接均拒绝。
///
/// # Errors
/// 读取或解析失败时返回错误，文件不存在则返回默认空状态。
pub fn read_state(path: &Path) -> std::io::Result<ExtensionsState> {
    let m = match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ExtensionsState::default()),
        other => other?,
    };
    if !m.is_file() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let state: ExtensionsState = serde_json::from_slice(&std::fs::read(path)?)?;
    if state.schema_version != ExtensionsState::default().schema_version {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(state)
}

/// 在磁盘仍与本窗口一致时保存状态，避免覆盖其它窗口的更改。
///
/// # Errors
/// 无法写入时返回错误。文件已变更则返回 `false`。
pub fn save_state(
    path: &Path,
    before: &ExtensionsState,
    after: &ExtensionsState,
) -> std::io::Result<bool> {
    // 原子替换只能防止半份文件。桌面窗口和 CLI 还必须串行检查并提交同一份快照。
    let Some(_lock) =
        plinth_config::WorkspaceLayout::try_acquire_lock_at(&path.with_extension("json.lock"))?
    else {
        return Ok(false);
    };
    let data = after.to_json_pretty()?;
    plinth_config::files::write_atomic_bytes_if(path, data.as_bytes(), || {
        read_state(path).is_ok_and(|s| s == *before)
    })
}

impl Package {
    /// 判断该资源包在给定状态快照下是否已启用。
    pub fn enabled(&self, state: &ExtensionsState) -> bool {
        self.can_activate() && state.enabled.get(&self.manifest.id) == Some(&true)
    }

    /// 切换该资源包的启用状态。
    ///
    /// # Errors
    /// 开启不可激活的包时返回错误。
    pub fn set_enabled(&self, state: &mut ExtensionsState, on: bool) -> Result<(), String> {
        if on {
            self.check_resources()?;
            if !self.can_activate() {
                return Err(format!("plugin {} unavailable", self.manifest.id));
            }
        }
        state.set_enabled(&self.manifest.id, on);
        Ok(())
    }
}

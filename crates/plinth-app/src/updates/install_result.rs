//! Windows 安装进程只回传状态码。原始命令输出和本机路径不进入界面。

use plinth_i18n::t;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallFailure {
    Start,
    Locked,
    Package,
    Installer,
    Exit(i32),
    Restart,
    Version,
    Relaunch,
}

impl InstallFailure {
    pub(crate) fn message(self) -> String {
        match self {
            Self::Start => t!("settings-updates-install-start").to_owned(),
            Self::Locked => t!("settings-updates-install-locked").to_owned(),
            Self::Package => t!("settings-updates-install-package").to_owned(),
            Self::Installer => t!("settings-updates-install-failed").to_owned(),
            Self::Exit(code) => t!("settings-updates-install-exit", code = code.to_string()),
            Self::Restart => t!("settings-updates-install-reboot").to_owned(),
            Self::Version => t!("settings-updates-install-version").to_owned(),
            Self::Relaunch => t!("settings-updates-install-relaunch").to_owned(),
        }
    }
}

/// Read once on startup. Only a running copy of the requested version confirms success.
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: consumes the updater result"
)]
pub(super) fn take(path: &Path, running: &str) -> Option<InstallFailure> {
    let result = std::fs::read_to_string(path).ok()?;
    #[cfg(windows)]
    let restarted = result.starts_with("reboot ")
        && std::fs::metadata(path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age > crate::windows::uptime());
    #[cfg(not(windows))]
    let restarted = false;
    std::fs::remove_file(path).ok()?;
    interpret(result.trim(), running, restarted)
}

fn interpret(result: &str, running: &str, restarted: bool) -> Option<InstallFailure> {
    use InstallFailure as F;
    Some(match result {
        "start" => F::Start,
        "locked" => F::Locked,
        "package" => F::Package,
        "relaunch" => F::Relaunch,
        "version" => F::Version,
        line if line.strip_prefix("installed ") == Some(running) => return None,
        line if line.starts_with("installed ") => F::Version,
        line if line.starts_with("reboot ") && !restarted => F::Restart,
        line if line.strip_prefix("reboot ") == Some(running) => return None,
        line if line.starts_with("reboot ") => F::Version,
        line => line
            .strip_prefix("exit ")
            .and_then(|s| s.parse().ok())
            .map_or(F::Installer, F::Exit),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_install_result_requires_the_expected_version_and_is_consumed_once() {
        assert_eq!(interpret("reboot 1.2.3", "1.2.3", true), None);
        assert_eq!(
            interpret("reboot 1.2.4", "1.2.3", true),
            Some(InstallFailure::Version)
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("result");
        for (record, expected) in [
            ("installed 1.2.3", None),
            ("installed 1.2.4", Some(InstallFailure::Version)),
            ("reboot 1.2.4", Some(InstallFailure::Restart)),
            ("reboot 1.2.3", Some(InstallFailure::Restart)),
            ("exit 1603", Some(InstallFailure::Exit(1603))),
            ("locked", Some(InstallFailure::Locked)),
            ("exit private/path", Some(InstallFailure::Installer)),
        ] {
            std::fs::write(&path, record).unwrap();
            let result = take(&path, "1.2.3");
            assert_eq!(result, expected);
            if let Some(error) = result {
                assert!(!error.message().contains("private"));
            }
            assert_eq!(take(&path, "1.2.3"), None);
        }
    }
}

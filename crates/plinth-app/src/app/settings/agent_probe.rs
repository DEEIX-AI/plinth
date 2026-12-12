//! 本机 CLI Agent 与 Plinth Skill 环境只读探测：识别已安装工具与 Hook 配置状态。

#![allow(
    clippy::disallowed_methods,
    reason = "只读探测本机已安装的 CLI Agent 与 Skill 目录"
)]

use std::ffi::OsStr;
use std::path::Path;

/// 本机单个 Agent 工具 / Skill 的探测状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentToolState {
    #[default]
    NotFound,
    Detected,
    Ready,
}

/// 「连接 Agent」页缓存的本机 CLI Agent 与 Skill 探测快照。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentProbe {
    pub probed: bool,
    pub plinth_cli: AgentToolState,
    pub plinth_skill: AgentToolState,
    pub claude_code: AgentToolState,
    pub codex: AgentToolState,
    pub cursor: AgentToolState,
}

const HOOK_MARKER: &str = "plinth-cli attr hook";
const MAX_CONFIG_BYTES: u64 = 128 * 1024;

/// 基于显式目录与环境变量执行纯探测逻辑，便于在测试中隔离验证。
pub(crate) fn probe_in(
    home: Option<&Path>,
    path_var: Option<&OsStr>,
    cli_linked: bool,
) -> AgentProbe {
    let mut probe = AgentProbe {
        probed: true,
        ..AgentProbe::default()
    };

    if cli_linked || has_binary(path_var, &["plinth-cli", "plinth-cli.exe"]) {
        probe.plinth_cli = AgentToolState::Ready;
    }

    if let Some(home) = home {
        let skill_paths = [
            home.join(".agents/skills/plinth/SKILL.md"),
            home.join(".claude/skills/plinth/SKILL.md"),
            home.join(".codex/skills/plinth/SKILL.md"),
            home.join(".cursor/skills/plinth/SKILL.md"),
            home.join(".gemini/config/skills/plinth/SKILL.md"),
        ];
        if skill_paths.iter().any(|path| path.is_file()) {
            probe.plinth_skill = AgentToolState::Ready;
        }
    }

    probe.claude_code = probe_agent(
        home.map(|h| h.join(".claude")),
        path_var,
        &["claude", "claude.exe"],
        &["settings.json"],
    );
    probe.codex = probe_agent(
        home.map(|h| h.join(".codex")),
        path_var,
        &["codex", "codex.exe"],
        &["config.toml", "hooks.json"],
    );
    probe.cursor = probe_agent(
        home.map(|h| h.join(".cursor")),
        path_var,
        &["cursor", "cursor.exe"],
        &["hooks.json"],
    );

    probe
}

/// 扫描当前宿主机的 CLI Agent 与 Skill 安装状态（Web 端返回已探测空状态）。
pub(crate) fn probe_host() -> AgentProbe {
    #[cfg(target_arch = "wasm32")]
    {
        AgentProbe {
            probed: true,
            ..AgentProbe::default()
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from);
        let path_var = std::env::var_os("PATH");
        let cli_linked = crate::shell_command::agent_cli_installed();
        probe_in(home.as_deref(), path_var.as_deref(), cli_linked)
    }
}

fn probe_agent(
    config_dir: Option<std::path::PathBuf>,
    path_var: Option<&OsStr>,
    binaries: &[&str],
    hook_files: &[&str],
) -> AgentToolState {
    let dir_present = config_dir.as_ref().is_some_and(|dir| dir.is_dir());
    let bin_present = has_binary(path_var, binaries);
    if !dir_present && !bin_present {
        return AgentToolState::NotFound;
    }
    if let Some(dir) = config_dir
        && hook_files
            .iter()
            .any(|name| file_contains(&dir.join(name), HOOK_MARKER))
    {
        return AgentToolState::Ready;
    }
    AgentToolState::Detected
}

fn has_binary(path_var: Option<&OsStr>, names: &[&str]) -> bool {
    let Some(path_var) = path_var else {
        return false;
    };
    for dir in std::env::split_paths(path_var) {
        if names.iter().any(|name| dir.join(name).is_file()) {
            return true;
        }
    }
    false
}

fn file_contains(path: &Path, needle: &str) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES {
        return false;
    }
    std::fs::read_to_string(path).is_ok_and(|text| text.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("plinth-agent-probe-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn empty_environment_reports_not_found() {
        let home = temp_home("empty");
        let probe = probe_in(Some(&home), None, false);
        assert!(probe.probed);
        assert_eq!(probe.plinth_cli, AgentToolState::NotFound);
        assert_eq!(probe.plinth_skill, AgentToolState::NotFound);
        assert_eq!(probe.claude_code, AgentToolState::NotFound);
        assert_eq!(probe.codex, AgentToolState::NotFound);
        assert_eq!(probe.cursor, AgentToolState::NotFound);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn detects_skill_dirs_path_binaries_and_configured_hooks() {
        let home = temp_home("full");
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("plinth-cli"), "").unwrap();
        std::fs::write(bin.join("codex"), "").unwrap();

        std::fs::create_dir_all(home.join(".agents/skills/plinth")).unwrap();
        std::fs::write(home.join(".agents/skills/plinth/SKILL.md"), "# Plinth").unwrap();

        std::fs::create_dir_all(home.join(".claude")).unwrap();
        std::fs::write(
            home.join(".claude/settings.json"),
            r#"{"hooks":{"PostToolUse":[{"command":"plinth-cli attr hook --harness claude"}]}}"#,
        )
        .unwrap();

        std::fs::create_dir_all(home.join(".cursor")).unwrap();
        std::fs::write(home.join(".cursor/hooks.json"), "{}").unwrap();

        let probe = probe_in(Some(&home), Some(bin.as_os_str()), false);
        assert_eq!(probe.plinth_cli, AgentToolState::Ready);
        assert_eq!(probe.plinth_skill, AgentToolState::Ready);
        assert_eq!(probe.claude_code, AgentToolState::Ready);
        assert_eq!(probe.codex, AgentToolState::Detected);
        assert_eq!(probe.cursor, AgentToolState::Detected);

        let _ = std::fs::remove_dir_all(&home);
    }
}

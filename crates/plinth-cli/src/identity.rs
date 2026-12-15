//! 外部 Agent 身份识别与 `stdin` Hook 载荷解析。
//!
//! 按 4 级优先级确定来源标识：
//! 1. 显式 CLI 参数（`--agent`、`--model`、`--vendor`）；
//! 2. 原生 Agent Hook 传入的 `stdin` JSON；
//! 3. 进程环境变量嗅探（`PLINTH_*`、`CLAUDECODE`、`CODEX_*`、`CURSOR_*`）；
//! 4. 兜底为 `"external-cli"`。

use plinth_config::{HistoryAuthorKind, HistoryMeta, Json};
use plinth_core::attribution::{Contributor, ContributorKind};

/// 解析原生 Hook 传入的 `stdin` JSON 后提取的上下文信息。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HookPayload {
    /// Hook 事件名（如 `PreToolUse`、`PostToolUse`）。
    pub event_name: Option<String>,
    /// 目标文件路径（来自 `tool_input.file_path`、`tool_input.path` 等字段）。
    pub file_path: Option<String>,
    /// 载荷中携带的模型名称。
    pub model: Option<String>,
    /// 载荷中携带的会话或对话 ID。
    pub conversation_id: Option<String>,
}

impl HookPayload {
    /// 从原生 Hook 的 JSON 文本解析载荷；解析失败返回 `None`。
    pub fn parse_json(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Some(Self::default());
        }
        let root = Json::parse(trimmed)?;
        let obj = root.as_object()?;
        let tool_input = obj.get("tool_input").and_then(Json::as_object);

        let file_path = tool_input
            .and_then(|input| first_non_empty(input, &["file_path", "path", "target_file"]))
            .or_else(|| first_non_empty(obj, &["file_path", "path", "target_file"]));

        let event_name = first_non_empty(obj, &["hook_event_name", "event", "hookEventName"]);
        let model = first_non_empty(obj, &["model"]).or_else(|| {
            obj.get("session")
                .and_then(Json::as_object)
                .and_then(|s| first_non_empty(s, &["model"]))
        });
        let conversation_id = first_non_empty(obj, &["session_id", "conversation_id", "thread_id"]);

        Some(Self {
            event_name,
            file_path,
            model,
            conversation_id,
        })
    }
}

/// 综合参数、Hook 载荷与环境变量解析出的外部归属身份。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedIdentity {
    /// 贡献者结构（含自动推导的厂商名称）。
    pub contributor: Contributor,
    /// 会话或对话标识。
    pub conversation_id: Option<String>,
    /// 是否显式指定了 AI 身份或运行在可识别的 AI Agent 环境中。
    pub detected_ai_agent: bool,
}

impl ResolvedIdentity {
    /// 转为写入 `.plinth/history/` 所需的作者与批次上下文。
    pub fn to_history_meta(&self, is_human: bool, fallback_batch: Option<String>) -> HistoryMeta {
        if is_human {
            let mut meta = HistoryMeta::human();
            meta.batch_id = self.conversation_id.clone().or(fallback_batch);
            meta
        } else {
            let mut meta = HistoryMeta::from_contributor(
                &self.contributor,
                self.conversation_id.clone().or(fallback_batch),
            );
            meta.author = HistoryAuthorKind::Ai;
            meta
        }
    }
}

/// 显式 CLI 身份覆盖参数。
#[derive(Debug, Clone, Default)]
pub struct ExplicitIdentity<'a> {
    /// 显式指定的 Agent 名称。
    pub agent: Option<&'a str>,
    /// 显式指定的模型名称。
    pub model: Option<&'a str>,
    /// 显式指定的厂商名称。
    pub vendor: Option<&'a str>,
    /// 显式指定的会话 ID。
    pub conversation_id: Option<&'a str>,
    /// Hook harness 名称（如 `claude`、`codex`、`cursor`）。
    pub harness: Option<&'a str>,
}

/// 按 4 级优先级解析外部工具的归属身份与厂商。
pub fn resolve_identity(
    kind: ContributorKind,
    explicit: ExplicitIdentity<'_>,
    hook: Option<&HookPayload>,
) -> ResolvedIdentity {
    let env_agent = non_empty_env("PLINTH_AGENT");
    let env_model = non_empty_env("PLINTH_MODEL");
    let env_vendor = non_empty_env("PLINTH_VENDOR");
    let env_batch = non_empty_env("PLINTH_BATCH");
    let env_conv = non_empty_env("PLINTH_CONVERSATION_ID");

    let (sniffed_agent, sniffed_model, sniffed_conv) = sniff_agent_env();

    let harness_agent = explicit.harness.and_then(|h| match h {
        "claude" => Some("claude-code".to_owned()),
        "codex" => Some("codex".to_owned()),
        "cursor" => Some("cursor".to_owned()),
        other if !other.trim().is_empty() => Some(other.trim().to_owned()),
        _ => None,
    });

    let agent_specific = clean_opt(explicit.agent)
        .or(harness_agent)
        .or(env_agent)
        .or(sniffed_agent);

    let model = clean_opt(explicit.model)
        .or_else(|| hook.and_then(|h| clean_opt(h.model.as_deref())))
        .or(env_model)
        .or(sniffed_model);

    let conversation_id = clean_opt(explicit.conversation_id)
        .or(env_batch)
        .or_else(|| hook.and_then(|h| clean_opt(h.conversation_id.as_deref())))
        .or(env_conv)
        .or(sniffed_conv);

    let detected_ai_agent = agent_specific.is_some() || model.is_some();
    let agent = agent_specific.unwrap_or_else(|| "external-cli".to_owned());

    let contributor = Contributor {
        kind,
        agent: Some(agent),
        model,
        vendor: clean_opt(explicit.vendor).or(env_vendor),
    }
    .with_inferred_vendor();

    ResolvedIdentity {
        contributor,
        conversation_id,
        detected_ai_agent,
    }
}

fn sniff_agent_env() -> (Option<String>, Option<String>, Option<String>) {
    if std::env::var_os("CLAUDECODE").is_some_and(|v| !v.is_empty()) {
        return (
            Some("claude-code".to_owned()),
            non_empty_env("ANTHROPIC_MODEL"),
            non_empty_env("CLAUDE_SESSION_ID"),
        );
    }
    if non_empty_env("CODEX_MODEL").is_some()
        || non_empty_env("CODEX_SANDBOX").is_some()
        || non_empty_env("CODEX_THREAD_ID").is_some()
    {
        return (
            Some("codex".to_owned()),
            non_empty_env("CODEX_MODEL"),
            non_empty_env("CODEX_THREAD_ID"),
        );
    }
    if non_empty_env("CURSOR_AGENT").is_some() || non_empty_env("CURSOR_TRACE_ID").is_some() {
        return (
            Some("cursor".to_owned()),
            non_empty_env("CURSOR_MODEL"),
            non_empty_env("CURSOR_TRACE_ID"),
        );
    }
    (None, None, None)
}

fn first_non_empty(
    obj: &std::collections::BTreeMap<String, Json>,
    keys: &[&str],
) -> Option<String> {
    keys.iter().find_map(|key| {
        obj.get(*key)
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    })
}

fn clean_opt(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

//! 工作区 `.plinth/history/` 轻量版本历史与作者审计引擎。
//!
//! 采用「内容寻址对象 + 按设备分片事件日志」设计：
//! - 文本内容按 SHA-256 存入 `.plinth/history/objects/<前2位>/<其余62位>.txt`（写一次即不可变，同步盘零冲突）；
//! - 每次改动的作者、模型、批次与操作记录追加到本机 `.plinth/history/events/<device-id>.jsonl`；
//! - `.plinth/.gitignore` 默认忽略 `history/`，绝不污染用户工作区自身的 Git 仓库。

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use plinth_core::attribution::{Contributor, ContributorKind};
use plinth_core::diff::{Merge3Result, line_hunks, merge3};

use crate::files::write_atomic;
use crate::json::Json;
use crate::workspace::WorkspaceLayout;

/// 历史规范版本号。
pub const HISTORY_SPEC_VERSION: u32 = 1;
/// 单份内容对象允许保存的最大字节数（2 MiB）。
pub const MAX_HISTORY_BLOB_BYTES: usize = 2 * 1024 * 1024;
/// 单文件默认保留的最新历史事件数（用于裁剪）。
pub const DEFAULT_MAX_EVENTS_PER_FILE: usize = 200;

/// 历史条目的修改来源类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryAuthorKind {
    /// 用户在 Plinth 编辑器中保存或手动触发。
    Human,
    /// AI Agent（通过 `Hook` 或 `plinth-cli` 显式/自动识别）。
    Ai,
    /// 未接入 Hook 的其他外部程序在磁盘上的改动。
    External,
}

impl HistoryAuthorKind {
    /// 序列化写法。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Ai => "ai",
            Self::External => "external",
        }
    }

    /// 从字符串解析。
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw {
            "human" => Self::Human,
            "ai" => Self::Ai,
            _ => Self::External,
        }
    }
}

/// 历史操作类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryOp {
    /// 新建文档。
    Create,
    /// 修改正文或属性。
    Edit,
    /// 删除文档。
    Delete,
    /// 重命名或移动文档。
    Rename,
    /// 撤回历史改动产生的新记录。
    Revert,
}

impl HistoryOp {
    /// 序列化写法。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Edit => "edit",
            Self::Delete => "delete",
            Self::Rename => "rename",
            Self::Revert => "revert",
        }
    }

    /// 从字符串解析。
    pub fn from_str_name(raw: &str) -> Option<Self> {
        match raw {
            "create" => Some(Self::Create),
            "edit" => Some(Self::Edit),
            "delete" => Some(Self::Delete),
            "rename" => Some(Self::Rename),
            "revert" => Some(Self::Revert),
            _ => None,
        }
    }
}

/// 记录历史事件时提供的作者与批次上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryMeta {
    /// 作者类别。
    pub author: HistoryAuthorKind,
    /// Agent 名称（如 `claude-code`、`codex`、`cursor`）。
    pub agent: Option<String>,
    /// 模型名称（如 `claude-sonnet-4-5`）。
    pub model: Option<String>,
    /// 模型厂商（如 `anthropic`、`openai`）。
    pub vendor: Option<String>,
    /// 会话 / 轮次批次标识，供 `revert --batch` 整批撤回。
    pub batch_id: Option<String>,
    /// 操作类型覆盖（不传时按 `before/after` 自动推断）。
    pub op: Option<HistoryOp>,
}

impl HistoryMeta {
    /// 构造一条人类编辑上下文。
    pub fn human() -> Self {
        Self {
            author: HistoryAuthorKind::Human,
            agent: None,
            model: None,
            vendor: None,
            batch_id: None,
            op: None,
        }
    }

    /// 构造一条未挂载 Hook 的外部改动上下文。
    pub fn external() -> Self {
        Self {
            author: HistoryAuthorKind::External,
            agent: None,
            model: None,
            vendor: None,
            batch_id: None,
            op: None,
        }
    }

    /// 由 `plinth-core` 贡献者结构构造上下文。
    pub fn from_contributor(contributor: &Contributor, batch_id: Option<String>) -> Self {
        let author = match contributor.kind {
            ContributorKind::Ai | ContributorKind::Mixed => HistoryAuthorKind::Ai,
            ContributorKind::Quote => HistoryAuthorKind::External,
        };
        Self {
            author,
            agent: contributor.agent.clone(),
            model: contributor.model.clone(),
            vendor: contributor.vendor.clone(),
            batch_id,
            op: None,
        }
    }
}

/// 单条工作区历史事件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEvent {
    /// 格式版本（固定 `1`）。
    pub version: u32,
    /// 事件唯一 ID（16 位小写十六进制）。
    pub id: String,
    /// Unix 毫秒时间戳。
    pub ts: u64,
    /// ISO-8601 UTC 时间字符串。
    pub at: String,
    /// 写入该事件的设备 ID。
    pub device: String,
    /// 归一化工作区相对路径（POSIX）。
    pub file: String,
    /// 操作类型。
    pub op: HistoryOp,
    /// `rename` 操作时的原相对路径。
    pub from_file: Option<String>,
    /// 改动前内容对象 SHA-256 哈希。
    pub before_blob: Option<String>,
    /// 改动后内容对象 SHA-256 哈希。
    pub after_blob: Option<String>,
    /// 作者类别。
    pub author: HistoryAuthorKind,
    /// Agent 名称。
    pub agent: Option<String>,
    /// 模型名称。
    pub model: Option<String>,
    /// 厂商名称。
    pub vendor: Option<String>,
    /// 轮次批次 ID。
    pub batch_id: Option<String>,
    /// 新增行数。
    pub lines_added: usize,
    /// 删除行数。
    pub lines_removed: usize,
}

impl HistoryEvent {
    /// 返回面向 UI / CLI 展示的紧凑作者标签。
    pub fn display_author(&self, human_label: &str, external_label: &str) -> String {
        match self.author {
            HistoryAuthorKind::Human => human_label.to_owned(),
            HistoryAuthorKind::External => external_label.to_owned(),
            HistoryAuthorKind::Ai => match (&self.agent, &self.model) {
                (Some(agent), Some(model)) => format!("{agent} · {model}"),
                (Some(agent), None) => agent.clone(),
                (None, Some(model)) => model.clone(),
                (None, None) => "ai".to_owned(),
            },
        }
    }

    /// 判断事件作者/Agent/模型/设备是否匹配 `--by WHO` 过滤词（不区分大小写）。
    pub fn matches_author_filter(&self, who: &str) -> bool {
        let needle = who.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        [
            Some(self.author.as_str()),
            self.agent.as_deref(),
            self.model.as_deref(),
            self.vendor.as_deref(),
            Some(self.device.as_str()),
        ]
        .into_iter()
        .flatten()
        .any(|field| field.to_ascii_lowercase().contains(&needle))
    }

    /// 序列化为单行 JSON。
    pub fn to_json(&self) -> Json {
        let mut pairs: Vec<(&str, Json)> = vec![
            ("v", Json::Number(f64::from(self.version))),
            ("id", Json::String(self.id.clone())),
            ("ts", Json::Number(self.ts as f64)),
            ("at", Json::String(self.at.clone())),
            ("device", Json::String(self.device.clone())),
            ("file", Json::String(self.file.clone())),
            ("op", Json::String(self.op.as_str().to_owned())),
            ("author", Json::String(self.author.as_str().to_owned())),
            ("linesAdded", Json::Number(self.lines_added as f64)),
            ("linesRemoved", Json::Number(self.lines_removed as f64)),
        ];
        if let Some(ref v) = self.from_file {
            pairs.push(("fromFile", Json::String(v.clone())));
        }
        if let Some(ref v) = self.before_blob {
            pairs.push(("beforeBlob", Json::String(v.clone())));
        }
        if let Some(ref v) = self.after_blob {
            pairs.push(("afterBlob", Json::String(v.clone())));
        }
        if let Some(ref v) = self.agent {
            pairs.push(("agent", Json::String(v.clone())));
        }
        if let Some(ref v) = self.model {
            pairs.push(("model", Json::String(v.clone())));
        }
        if let Some(ref v) = self.vendor {
            pairs.push(("vendor", Json::String(v.clone())));
        }
        if let Some(ref v) = self.batch_id {
            pairs.push(("batchId", Json::String(v.clone())));
        }
        Json::object(pairs)
    }

    /// 从 JSON 解析事件。
    pub fn from_json(value: &Json) -> Option<Self> {
        let obj = value.as_object()?;
        let version = obj
            .get("v")
            .and_then(Json::as_number)
            .map(|n| n as u32)
            .filter(|&v| v == HISTORY_SPEC_VERSION)?;
        let id = obj.get("id").and_then(Json::as_str)?.to_owned();
        let ts = obj.get("ts").and_then(Json::as_number)? as u64;
        let at = obj.get("at").and_then(Json::as_str)?.to_owned();
        let device = obj.get("device").and_then(Json::as_str)?.to_owned();
        let file = obj.get("file").and_then(Json::as_str)?.to_owned();
        let op = obj
            .get("op")
            .and_then(Json::as_str)
            .and_then(HistoryOp::from_str_name)?;
        let author = obj
            .get("author")
            .and_then(Json::as_str)
            .map(HistoryAuthorKind::from_str_lossy)
            .unwrap_or(HistoryAuthorKind::External);
        let opt_str = |key: &str| obj.get(key).and_then(Json::as_str).map(str::to_owned);
        let lines_added = obj
            .get("linesAdded")
            .and_then(Json::as_number)
            .map_or(0, |n| n.max(0.0) as usize);
        let lines_removed = obj
            .get("linesRemoved")
            .and_then(Json::as_number)
            .map_or(0, |n| n.max(0.0) as usize);
        Some(Self {
            version,
            id,
            ts,
            at,
            device,
            file,
            op,
            from_file: opt_str("fromFile"),
            before_blob: opt_str("beforeBlob"),
            after_blob: opt_str("afterBlob"),
            author,
            agent: opt_str("agent"),
            model: opt_str("model"),
            vendor: opt_str("vendor"),
            batch_id: opt_str("batchId"),
            lines_added,
            lines_removed,
        })
    }
}

/// 逐行 `blame` 结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineBlame {
    /// 1-based 行号。
    pub line: usize,
    /// 该行原文（不含结尾换行符）。
    pub text: String,
    /// 最后修改该行的事件 ID（未匹配历史时为 `None`）。
    pub event_id: Option<String>,
    /// 作者类别。
    pub author: HistoryAuthorKind,
    /// Agent 名称。
    pub agent: Option<String>,
    /// 模型名称。
    pub model: Option<String>,
    /// 最后修改时间（ISO-8601）。
    pub at: Option<String>,
}

/// 撤回目标：单条事件或整轮批次。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevertTarget {
    /// 事件 ID 或前缀，或 `@0` / `@1` 相对索引。
    Event(String),
    /// 批次 ID。
    Batch(String),
}

/// 单个文件的撤回动作计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevertFileAction {
    /// 归一化相对路径。
    pub file: String,
    /// 当前磁盘文本（若文件存在）。
    pub current_text: Option<String>,
    /// 撤回后的目标文本（`None` 表示恢复为删除该文件）。
    pub next_text: Option<String>,
    /// 是否因为用户之后修改冲突而跳过。
    pub skipped_conflict: bool,
    /// 是否由 `--take` 强制覆盖后续编辑。
    pub forced: bool,
    /// 冲突块数量（非强制且有冲突时 > 0）。
    pub conflict_count: usize,
}

/// 整次撤回（单条或整批）的执行计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevertPlan {
    /// 匹配的事件（按新到旧排列）。
    pub matched_events: Vec<HistoryEvent>,
    /// 逐文件还原计划。
    pub files: Vec<RevertFileAction>,
}

/// 工作区 `.plinth/history/` 读写入口。
pub struct WorkspaceHistory;

impl WorkspaceHistory {
    /// 记录一次文档文本变动（`before_text` / `after_text` 为 `None` 表示新建或删除）。
    ///
    /// 当编辑前后内容一致且非显式创建/删除时静默跳过，避免产生空事件。
    ///
    /// # Errors
    ///
    /// 路径非法/越界或磁盘写入失败时返回 `std::io::Error`。
    pub fn record_edit(
        layout: &WorkspaceLayout,
        relative: &str,
        before_text: Option<&str>,
        after_text: Option<&str>,
        meta: HistoryMeta,
    ) -> std::io::Result<Option<HistoryEvent>> {
        let Some(norm) = layout.normalize_relative(Path::new(relative)) else {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "invalid workspace-relative path for history",
            ));
        };
        if before_text == after_text && meta.op.is_none() {
            return Ok(None);
        }
        let op = meta.op.unwrap_or(match (before_text, after_text) {
            (None, Some(_)) => HistoryOp::Create,
            (Some(_), None) => HistoryOp::Delete,
            _ => HistoryOp::Edit,
        });
        let before_blob = match before_text {
            Some(text) => Self::store_blob(layout, text)?,
            None => None,
        };
        let after_blob = match after_text {
            Some(text) => Self::store_blob(layout, text)?,
            None => None,
        };
        if before_blob == after_blob && op == HistoryOp::Edit {
            return Ok(None);
        }
        let (lines_added, lines_removed) = count_line_delta(
            before_text.unwrap_or_default(),
            after_text.unwrap_or_default(),
        );
        let event = build_event(
            norm,
            op,
            None,
            before_blob,
            after_blob,
            meta,
            lines_added,
            lines_removed,
        );
        Self::append_event(layout, &event)?;
        Ok(Some(event))
    }

    /// 记录一次文档重命名或移动事件。
    ///
    /// # Errors
    ///
    /// 路径非法/越界或磁盘写入失败时返回 `std::io::Error`。
    pub fn record_rename(
        layout: &WorkspaceLayout,
        from_relative: &str,
        to_relative: &str,
        text: Option<&str>,
        meta: HistoryMeta,
    ) -> std::io::Result<HistoryEvent> {
        let Some(from_norm) = layout.normalize_relative(Path::new(from_relative)) else {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "invalid source path for history rename",
            ));
        };
        let Some(to_norm) = layout.normalize_relative(Path::new(to_relative)) else {
            return Err(std::io::Error::new(
                ErrorKind::InvalidInput,
                "invalid destination path for history rename",
            ));
        };
        let blob = match text {
            Some(t) => Self::store_blob(layout, t)?,
            None => None,
        };
        let event = build_event(
            to_norm,
            HistoryOp::Rename,
            Some(from_norm),
            blob.clone(),
            blob,
            meta,
            0,
            0,
        );
        Self::append_event(layout, &event)?;
        Ok(event)
    }

    /// 读取指定内容哈希对应的文本对象；不存在、损坏或越界时返回 `None`。
    pub fn read_blob(layout: &WorkspaceLayout, hash: &str) -> Option<String> {
        if !is_valid_sha256_hex(hash) {
            return None;
        }
        let path = blob_path(layout, hash);
        let bytes = plinth_backend::fs::read(&path).ok()?;
        if bytes.len() > MAX_HISTORY_BLOB_BYTES {
            return None;
        }
        let text = String::from_utf8(bytes).ok()?;
        (sha256_hex(text.as_bytes()) == hash).then_some(text)
    }

    /// 读取所有设备分片的历史事件，按时间倒序（最新在前）返回。
    pub fn load_events(layout: &WorkspaceLayout) -> Vec<HistoryEvent> {
        let dir = layout.history_events_dir();
        let Ok(entries) = plinth_backend::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut events = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(text) = plinth_backend::fs::read_to_string(&path) else {
                continue;
            };
            for line in text.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(json) = Json::parse(trimmed)
                    && let Some(ev) = HistoryEvent::from_json(&json)
                {
                    events.push(ev);
                }
            }
        }
        // 同设备同毫秒内按日志追加顺序倒排。事件 ID 后缀是随机数，不能用来判定先后。
        events.reverse();
        events.sort_by(|a, b| b.ts.cmp(&a.ts).then_with(|| b.device.cmp(&a.device)));
        events
    }

    /// 计算文件 `relative` 对应的历史事件（追踪重命名链路，最新在前）。
    pub fn file_events(layout: &WorkspaceLayout, relative: &str) -> Vec<HistoryEvent> {
        let Some(norm) = layout.normalize_relative(Path::new(relative)) else {
            return Vec::new();
        };
        // 从当前名字向前追溯。遇到移入就换到旧名，遇到移出则已跨过同名的上一份文件。
        let mut current = norm;
        let mut out = Vec::new();
        for ev in Self::load_events(layout) {
            if ev.op == HistoryOp::Rename
                && let Some(from) = &ev.from_file
            {
                if current == ev.file {
                    current.clone_from(from);
                    out.push(ev);
                    continue;
                }
                if let Some(rest) = current
                    .strip_prefix(&ev.file)
                    .and_then(|s| s.strip_prefix('/'))
                {
                    current = format!("{from}/{rest}");
                    continue;
                }
                if current == *from
                    || current
                        .strip_prefix(from)
                        .is_some_and(|s| s.starts_with('/'))
                {
                    break;
                }
            }
            if ev.file == current {
                out.push(ev);
            }
        }
        out
    }

    /// 返回指定文件的最新一次历史事件内容哈希。
    pub fn latest_after_blob(layout: &WorkspaceLayout, relative: &str) -> Option<String> {
        Self::file_events(layout, relative)
            .into_iter()
            .find_map(|ev| ev.after_blob)
    }

    /// 计算 `current_text` 的逐行作者归属（`blame`）。
    pub fn blame_lines(
        layout: &WorkspaceLayout,
        relative: &str,
        current_text: &str,
    ) -> Vec<LineBlame> {
        let raw_lines: Vec<String> = split_lines_no_eol(current_text);
        if raw_lines.is_empty() {
            return Vec::new();
        }
        let events = Self::file_events(layout, relative);
        let mut remaining: Vec<Option<usize>> = (0..raw_lines.len()).map(Some).collect();
        let mut blamed: Vec<Option<&HistoryEvent>> = vec![None; raw_lines.len()];

        // 记录与当前行一致的“正在跟踪中的文本行序列”：从最新事件往回走。
        let mut tracked_text = current_text.to_owned();
        let mut tracked_to_orig: Vec<Option<usize>> = (0..raw_lines.len()).map(Some).collect();

        for ev in &events {
            let Some(ref after_hash) = ev.after_blob else {
                continue;
            };
            let Some(after_text) = Self::read_blob(layout, after_hash) else {
                continue;
            };
            if tracked_text == after_text || tracked_to_orig.iter().any(Option::is_some) {
                // 把 tracked_text 映射回 after_text 的对应行。
                let after_lines = split_lines_no_eol(&after_text);
                let mut next_map: Vec<Option<usize>> = vec![None; after_lines.len()];
                if tracked_text == after_text {
                    let count = next_map.len().min(tracked_to_orig.len());
                    next_map[..count].copy_from_slice(&tracked_to_orig[..count]);
                } else {
                    let mapped = map_unchanged_lines(&after_text, &tracked_text);
                    for (t_idx, o_idx) in tracked_to_orig.iter().enumerate() {
                        if let Some(orig) = o_idx
                            && let Some(a_idx) = mapped.get(t_idx).copied().flatten()
                            && a_idx < next_map.len()
                        {
                            next_map[a_idx] = Some(*orig);
                        }
                    }
                }

                let before_text = ev
                    .before_blob
                    .as_deref()
                    .and_then(|h| Self::read_blob(layout, h))
                    .unwrap_or_default();
                let before_map = if ev.before_blob.is_none() {
                    vec![None; after_lines.len()]
                } else {
                    map_unchanged_lines(&before_text, &after_text)
                };

                let mut survivors: Vec<Option<usize>> =
                    vec![None; split_lines_no_eol(&before_text).len()];
                for (a_idx, orig_opt) in next_map.iter().enumerate() {
                    let Some(orig) = orig_opt else { continue };
                    if blamed[*orig].is_some() {
                        continue;
                    }
                    if let Some(b_idx) = before_map.get(a_idx).copied().flatten() {
                        if b_idx < survivors.len() {
                            survivors[b_idx] = Some(*orig);
                        }
                    } else {
                        blamed[*orig] = Some(ev);
                        remaining[*orig] = None;
                    }
                }
                tracked_text = before_text;
                tracked_to_orig = survivors;
                if remaining.iter().all(Option::is_none) {
                    break;
                }
            }
        }

        // 若仍有行贯穿到最早记录仍一致，则归因给该文件最早一条有记录的事件。
        if let Some(oldest) = events.last() {
            for slot in &mut blamed {
                if slot.is_none() {
                    *slot = Some(oldest);
                }
            }
        }

        raw_lines
            .into_iter()
            .enumerate()
            .map(|(i, text)| {
                if let Some(ev) = blamed[i] {
                    LineBlame {
                        line: i + 1,
                        text,
                        event_id: Some(ev.id.clone()),
                        author: ev.author,
                        agent: ev.agent.clone(),
                        model: ev.model.clone(),
                        at: Some(ev.at.clone()),
                    }
                } else {
                    LineBlame {
                        line: i + 1,
                        text,
                        event_id: None,
                        author: HistoryAuthorKind::Human,
                        agent: None,
                        model: None,
                        at: None,
                    }
                }
            })
            .collect()
    }

    /// 为单条事件或整批操作生成撤回计划，若之后被人修改且非冲突，则自动三方合并保留后续编辑。
    ///
    /// # Errors
    ///
    /// 未找到目标事件或批次时返回说明文本。
    pub fn plan_revert(
        layout: &WorkspaceLayout,
        target: &RevertTarget,
        take_files: &[String],
    ) -> Result<RevertPlan, String> {
        let all = Self::load_events(layout);
        if all.is_empty() {
            return Err("no workspace history events recorded yet".to_owned());
        }
        let matched: Vec<HistoryEvent> = match target {
            RevertTarget::Event(spec) => {
                if let Some(idx_str) = spec.strip_prefix('@')
                    && let Ok(idx) = idx_str.parse::<usize>()
                {
                    let Some(ev) = all.get(idx) else {
                        return Err(format!("history index @{idx} out of range"));
                    };
                    vec![ev.clone()]
                } else {
                    let candidates: Vec<&HistoryEvent> =
                        all.iter().filter(|e| e.id.starts_with(spec)).collect();
                    match candidates.as_slice() {
                        [] => return Err(format!("history event not found: {spec}")),
                        [one] => vec![(*one).clone()],
                        many => {
                            return Err(format!(
                                "ambiguous event prefix '{spec}' ({} matches)",
                                many.len()
                            ));
                        }
                    }
                }
            }
            RevertTarget::Batch(batch) => {
                let items: Vec<HistoryEvent> = all
                    .iter()
                    .filter(|e| e.batch_id.as_deref() == Some(batch.as_str()))
                    .cloned()
                    .collect();
                if items.is_empty() {
                    return Err(format!("no history events found for batch '{batch}'"));
                }
                items
            }
        };

        // 按文件汇总该次/该批的最早 before 与最新 after（matched 按时间新到旧排列）。
        let mut by_file: BTreeMap<String, Vec<&HistoryEvent>> = BTreeMap::new();
        for ev in &matched {
            by_file.entry(ev.file.clone()).or_default().push(ev);
        }

        let mut files = Vec::new();
        for (file, evs) in by_file {
            // evs[0] 最新，evs[last] 最早。
            let newest = evs[0];
            let earliest = evs[evs.len() - 1];
            // 事件记录的是当时的路径。后来的改名可能已把这个名字交给另一篇笔记，
            // 此时既不能按旧名写回，也不能在旧位置重新创建文件。
            let path_moved = all.iter().take_while(|ev| ev.id != earliest.id).any(|ev| {
                ev.op == HistoryOp::Rename
                    && (Path::new(&file).starts_with(&ev.file)
                        || ev
                            .from_file
                            .as_ref()
                            .is_some_and(|from| Path::new(&file).starts_with(from)))
            });
            if path_moved {
                files.push(RevertFileAction {
                    file,
                    current_text: None,
                    next_text: None,
                    skipped_conflict: true,
                    forced: false,
                    conflict_count: 1,
                });
                continue;
            }
            let before_text = earliest
                .before_blob
                .as_deref()
                .and_then(|h| Self::read_blob(layout, h));
            let after_text = newest
                .after_blob
                .as_deref()
                .and_then(|h| Self::read_blob(layout, h));

            let disk_path = layout.root().join(&file);
            let current_text = plinth_backend::fs::read_to_string(&disk_path).ok();
            let forced = take_files.iter().any(|t| t == &file);

            let action = match (before_text, after_text, current_text.clone()) {
                (None, Some(_), Some(_)) => {
                    // 文件是该批创建的：若未变动或强制，则撤回为删除；否则若用户改动了先标冲突。
                    let changed_since = newest
                        .after_blob
                        .as_deref()
                        .and_then(|h| Self::read_blob(layout, h))
                        != current_text;
                    if changed_since && !forced {
                        RevertFileAction {
                            file,
                            current_text,
                            next_text: None,
                            skipped_conflict: true,
                            forced: false,
                            conflict_count: 1,
                        }
                    } else {
                        RevertFileAction {
                            file,
                            current_text,
                            next_text: None,
                            skipped_conflict: false,
                            forced,
                            conflict_count: 0,
                        }
                    }
                }
                (Some(before), Some(after), Some(curr)) => {
                    let is_same = curr == after;
                    if is_same || forced {
                        RevertFileAction {
                            file,
                            current_text: Some(curr),
                            next_text: Some(before),
                            skipped_conflict: false,
                            forced: forced && !is_same,
                            conflict_count: 0,
                        }
                    } else {
                        match merge3(&after, &curr, &before) {
                            Merge3Result::Clean(merged) => RevertFileAction {
                                file,
                                current_text: Some(curr),
                                next_text: Some(merged),
                                skipped_conflict: false,
                                forced: false,
                                conflict_count: 0,
                            },
                            Merge3Result::Conflict { conflicts, .. } => RevertFileAction {
                                file,
                                current_text: Some(curr),
                                next_text: None,
                                skipped_conflict: true,
                                forced: false,
                                conflict_count: conflicts,
                            },
                        }
                    }
                }
                (Some(before), _, None) => {
                    // 原文件后来被删：撤回恢复。
                    RevertFileAction {
                        file,
                        current_text: None,
                        next_text: Some(before),
                        skipped_conflict: false,
                        forced,
                        conflict_count: 0,
                    }
                }
                _ => RevertFileAction {
                    file,
                    current_text,
                    next_text: None,
                    skipped_conflict: true,
                    forced: false,
                    conflict_count: 1,
                },
            };
            files.push(action);
        }

        Ok(RevertPlan {
            matched_events: matched,
            files,
        })
    }

    fn store_blob(layout: &WorkspaceLayout, text: &str) -> std::io::Result<Option<String>> {
        if text.len() > MAX_HISTORY_BLOB_BYTES {
            return Ok(None);
        }
        let hash = sha256_hex(text.as_bytes());
        let path = blob_path(layout, &hash);
        if !plinth_backend::fs::exists(&path) {
            layout.ensure_initialized()?;
            write_atomic(&path, text)?;
        }
        Ok(Some(hash))
    }

    fn append_event(layout: &WorkspaceLayout, event: &HistoryEvent) -> std::io::Result<()> {
        layout.ensure_initialized()?;
        let events_dir = layout.history_events_dir();
        plinth_backend::fs::create_dir_all(&events_dir)?;
        let log_path = events_dir.join(format!("{}.jsonl", event.device));
        let line = format!("{}\n", event.to_json().compact());
        append_line(&log_path, line.as_bytes())
    }
}

fn blob_path(layout: &WorkspaceLayout, hash: &str) -> PathBuf {
    let (prefix, rest) = hash.split_at(2);
    layout
        .history_objects_dir()
        .join(prefix)
        .join(format!("{rest}.txt"))
}

fn is_valid_sha256_hex(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

#[allow(clippy::too_many_arguments)]
fn build_event(
    file: String,
    op: HistoryOp,
    from_file: Option<String>,
    before_blob: Option<String>,
    after_blob: Option<String>,
    meta: HistoryMeta,
    lines_added: usize,
    lines_removed: usize,
) -> HistoryEvent {
    let ts = now_unix_ms();
    let at = format_utc_iso8601(ts);
    let device = current_device_id();
    let id = generate_event_id(ts, &file);
    HistoryEvent {
        version: HISTORY_SPEC_VERSION,
        id,
        ts,
        at,
        device,
        file,
        op,
        from_file,
        before_blob,
        after_blob,
        author: meta.author,
        agent: meta.agent,
        model: meta.model,
        vendor: meta.vendor,
        batch_id: meta.batch_id,
        lines_added,
        lines_removed,
    }
}

fn append_line(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        let mut existing = plinth_backend::fs::read(path).unwrap_or_default();
        existing.extend_from_slice(bytes);
        plinth_backend::fs::write(path, &existing)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Write as _;
        #[allow(clippy::disallowed_methods)]
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        file.write_all(bytes)?;
        file.sync_data()
    }
}

fn current_device_id() -> String {
    #[cfg(target_arch = "wasm32")]
    return "web".to_owned();
    #[cfg(not(target_arch = "wasm32"))]
    {
        static DEVICE_ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        DEVICE_ID
            .get_or_init(|| {
                if let Some(dir) = crate::files::state_dir() {
                    let path = dir.join("device-id");
                    if let Ok(existing) = std::fs::read_to_string(&path) {
                        let clean = existing.trim();
                        if !clean.is_empty()
                            && clean.len() <= 32
                            && clean
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        {
                            return clean.to_owned();
                        }
                    }
                    let id = random_hex_16();
                    let _ = write_atomic(&path, &format!("{id}\n"));
                    return id;
                }
                random_hex_16()
            })
            .clone()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn random_hex_16() -> String {
    let mut buf = [0u8; 8];
    let _ = getrandom::getrandom(&mut buf);
    let mut out = String::with_capacity(16);
    for b in buf {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn generate_event_id(ts: u64, file: &str) -> String {
    let mut rnd = [0u8; 4];
    let _ = getrandom::getrandom(&mut rnd);
    let rand_u32 = u32::from_be_bytes(rnd);
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for b in file.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    let lo = (hash as u32) ^ rand_u32;
    // 保留时间单调前缀，同毫秒内再拼随机后缀。
    format!("{:08x}{:08x}", (ts / 1000) as u32, lo ^ ((ts as u32) << 16))
}

fn now_unix_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    return 0;
    #[cfg(not(target_arch = "wasm32"))]
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn format_utc_iso8601(ms: u64) -> String {
    let secs = ms / 1000;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn count_line_delta(before: &str, after: &str) -> (usize, usize) {
    let mut added = 0usize;
    let mut removed = 0usize;
    for h in line_hunks(before, after) {
        removed += h.old.len();
        added += h.new.len();
    }
    (added, removed)
}

fn split_lines_no_eol(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
        .collect()
}

/// 把 `new_text` 中未在 `old_text -> new_text` 中改动到的行，映射回 `old_text` 的 0-based 行号。
fn map_unchanged_lines(old_text: &str, new_text: &str) -> Vec<Option<usize>> {
    let old_count = split_lines_no_eol(old_text).len();
    let new_count = split_lines_no_eol(new_text).len();
    let mut out = vec![None; new_count];
    let hunks = line_hunks(old_text, new_text);
    let mut oi = 0usize;
    let mut ni = 0usize;
    for h in hunks {
        while oi < h.old.start && ni < h.new.start {
            if ni < out.len() && oi < old_count {
                out[ni] = Some(oi);
            }
            oi += 1;
            ni += 1;
        }
        oi = h.old.end;
        ni = h.new.end;
    }
    while oi < old_count && ni < new_count {
        out[ni] = Some(oi);
        oi += 1;
        ni += 1;
    }
    out
}

/// 计算字节切片的 SHA-256（64 位小写十六进制），无额外外部依赖。
pub fn sha256_hex(data: &[u8]) -> String {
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
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(out, "{word:08x}");
    }
    out
}

#[cfg(test)]
mod tests;

//! 历史面板只读兼容 v1 工作区的事件日志和内容对象。

use crate::{Json, WorkspaceLayout, sha256_hex};
use std::path::{Path, PathBuf};

/// 历史规范版本号。
pub const HISTORY_SPEC_VERSION: u32 = 1;
/// 单份内容对象允许读取的最大字节数（2 MiB）。
pub const MAX_HISTORY_BLOB_BYTES: usize = 2 * 1024 * 1024;

/// 历史条目的修改来源类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryAuthorKind {
    /// 用户在 Plinth 编辑器中保存或手动触发。
    Human,
    /// AI Agent（旧日志记录）。
    Ai,
    /// 其他外部程序在磁盘上的改动。
    External,
}

impl HistoryAuthorKind {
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
    /// 返回面向历史面板展示的紧凑作者标签。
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

/// 工作区 `.plinth/history/` 只读入口。
pub struct WorkspaceHistory;

impl WorkspaceHistory {
    /// 读取指定内容哈希对应的文本对象；不存在、损坏或越界时返回 `None`。
    pub fn read_blob(layout: &WorkspaceLayout, hash: &str) -> Option<String> {
        if !is_valid_sha256_hex(hash) {
            return None;
        }
        let path = blob_path(layout, hash);
        if !legacy_directories(layout, path.parent()?) {
            return None;
        }
        let meta = plinth_backend::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len > MAX_HISTORY_BLOB_BYTES as u64 {
            return None;
        }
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
        if !legacy_directories(layout, &dir) {
            return Vec::new();
        }
        let Ok(entries) = plinth_backend::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut events = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.kind != plinth_backend::fs::Kind::File
                || path.extension().and_then(|s| s.to_str()) != Some("jsonl")
            {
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
}

// 即使文件本身是普通文件，也不沿工作区中的符号链接读取其他位置的历史。
fn legacy_directories(layout: &WorkspaceLayout, dir: &Path) -> bool {
    dir.ancestors()
        .take_while(|p| *p != layout.root())
        .all(|p| plinth_backend::fs::symlink_metadata(p).is_ok_and(|meta| meta.is_dir()))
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

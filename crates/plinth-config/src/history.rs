//! 历史面板只读兼容 v1 工作区的事件日志和内容对象。

use crate::{Json, WorkspaceLayout, sha256_hex};
use plinth_backend::fs;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

// 旧日志不再增长。限制一次打开历史面板时的总工作量，包括无效行、坏对象和非日志项。
const MAX_LOG_ENTRIES: usize = 128;
const MAX_LOG_BYTES: u64 = 4 << 20;
const MAX_EVENT_LINES: usize = 8192;
const MAX_EVENT_LINE_BYTES: usize = 64 << 10;
const MAX_PREVIEWS: usize = 30;
const MAX_PREVIEW_BYTES: u64 = 8 << 20;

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
        let mut remaining = MAX_HISTORY_BLOB_BYTES as u64;
        read_blob(layout, hash, &mut remaining).ok()
    }

    /// 按时间倒序访问最近的可恢复版本。相同内容只读取一次，保留各次编辑的时间和作者。
    ///
    /// # Errors
    /// 日志未能完整读取时不从缺失的改名链推断文件身份。某份正文不可用或预览超限时，
    /// 已校验的其他版本仍可展示，调用者应提示列表不完整。
    pub fn visit_file_versions(
        layout: &WorkspaceLayout,
        relative: &str,
        mut visit: impl FnMut(&HistoryEvent, &str),
    ) -> io::Result<()> {
        let Some(norm) = layout.normalize_relative(Path::new(relative)) else {
            return Ok(());
        };
        let (events, incomplete) = read_events(layout)?;
        let events = matching_events(events, norm, incomplete)?;
        let mut cache = HashMap::new();
        let mut remaining = MAX_PREVIEW_BYTES;
        let mut result = if incomplete {
            Err(io::ErrorKind::InvalidData.into())
        } else {
            Ok(())
        };
        let versions = events
            .iter()
            .filter_map(|ev| Some((ev, ev.after_blob.as_deref()?)));
        for (index, (ev, hash)) in versions.enumerate() {
            if index >= MAX_PREVIEWS {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            let text = cache.entry(hash).or_insert_with(|| {
                match read_blob(layout, hash, &mut remaining) {
                    Ok(text) => Some(text),
                    Err(error) => {
                        result = Err(error);
                        None
                    }
                }
            });
            if let Some(text) = text {
                visit(ev, text);
            }
        }
        result
    }

    /// 兼容旧版只读查询，跳过无效记录。分片无法完整读取或超限时不返回部分日志。
    pub fn load_events(layout: &WorkspaceLayout) -> Vec<HistoryEvent> {
        read_events(layout).unwrap_or_default().0
    }

    /// 计算文件的历史事件（最新在前）。恢复版本请使用 [`Self::visit_file_versions`]。
    pub fn file_events(layout: &WorkspaceLayout, relative: &str) -> Vec<HistoryEvent> {
        let Some(norm) = layout.normalize_relative(Path::new(relative)) else {
            return Vec::new();
        };
        let (events, incomplete) = read_events(layout).unwrap_or_default();
        matching_events(events, norm, incomplete).unwrap_or_default()
    }
}

fn read_blob(layout: &WorkspaceLayout, hash: &str, remaining: &mut u64) -> io::Result<String> {
    if !is_valid_sha256_hex(hash) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let path = blob_path(layout, hash);
    legacy_directories(layout, path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let text = read_text(&path, MAX_HISTORY_BLOB_BYTES as u64, remaining)?;
    if sha256_hex(text.as_bytes()) != hash {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(text)
}

fn read_text(path: &Path, limit: u64, remaining: &mut u64) -> io::Result<String> {
    let meta = fs::symlink_metadata(path)?;
    if meta.unix.is_some_and(|u| u.nlink > 1) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if meta.len > limit || meta.len > *remaining {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    *remaining -= meta.len;
    let mut bytes = Vec::new();
    // 拒绝链接和云占位符，并用预检长度约束实际读取，失败时也不退回预算。
    fs::read_checked(path, meta, &mut bytes)?;
    String::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData.into())
}

fn read_events(layout: &WorkspaceLayout) -> io::Result<(Vec<HistoryEvent>, bool)> {
    let mut incomplete = false;
    let dir = layout.history_events_dir();
    match legacy_directories(layout, &dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), false)),
        other => other?,
    }
    let mut remaining = MAX_LOG_BYTES;
    let mut lines = 0;
    let mut events = Vec::new();
    for (index, entry) in fs::read_dir(&dir)?.enumerate() {
        if index >= MAX_LOG_ENTRIES {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
            continue;
        }
        if !entry.kind.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let text = read_text(&path, MAX_LOG_BYTES, &mut remaining)?;
        for line in text.lines() {
            lines += 1;
            if lines > MAX_EVENT_LINES || line.len() > MAX_EVENT_LINE_BYTES {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(json) = Json::parse(trimmed)
                && let Some(ev) = HistoryEvent::from_json(&json)
            {
                if ev.op == HistoryOp::Rename && ev.from_file.as_deref().is_none_or(str::is_empty) {
                    incomplete = true;
                }
                events.push(ev);
            } else {
                incomplete = true;
            }
        }
    }
    // 同设备同毫秒内按日志追加顺序倒排。事件 ID 后缀是随机数，不能用来判定先后。
    events.reverse();
    events.sort_by(|a, b| b.ts.cmp(&a.ts).then_with(|| b.device.cmp(&a.device)));
    Ok((events, incomplete))
}

fn matching_events(
    events: Vec<HistoryEvent>,
    norm: String,
    incomplete: bool,
) -> io::Result<Vec<HistoryEvent>> {
    // 从当前名字向前追溯。遇到移入就换到旧名，遇到移出则已跨过同名的上一份文件。
    let mut current = norm;
    let mut out = Vec::new();
    for ev in events {
        if ev.op == HistoryOp::Rename {
            // With missing records only direct matches are trustworthy. Do not cross
            // a file or parent-folder rename in either direction.
            let touches = |name: &str| {
                current == name
                    || current
                        .strip_prefix(name)
                        .is_some_and(|s| s.starts_with('/'))
            };
            let Some(from) = ev.from_file.as_ref().filter(|name| !name.is_empty()) else {
                break;
            };
            if incomplete && (touches(&ev.file) || touches(from)) {
                break;
            }
            if current == ev.file {
                current.clone_from(from);
                out.push(ev);
                continue;
            }
            if let Some(rest) = current
                .strip_prefix(&ev.file)
                .and_then(|s| s.strip_prefix('/'))
            {
                if from.len() + 1 + rest.len() > MAX_EVENT_LINE_BYTES {
                    return Err(io::ErrorKind::FileTooLarge.into());
                }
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
    Ok(out)
}

// 先从根目录往下检查，不能在发现父目录是链接或云占位符之前访问其子项。
fn legacy_directories(layout: &WorkspaceLayout, dir: &Path) -> io::Result<()> {
    let mut current = layout.root().to_path_buf();
    for part in dir
        .strip_prefix(layout.root())
        .map_err(|_| io::ErrorKind::InvalidInput)?
    {
        current.push(part);
        let meta = fs::symlink_metadata(&current)?;
        if !meta.is_dir() || meta.cloud_placeholder {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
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

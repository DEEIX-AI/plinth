//! 侧栏平铺列表视图的数据收集、摘要提取与相对时间格式化。

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use plinth_editor::{EntryKind, list_dir};
use plinth_i18n::t;

/// 平铺列表单张笔记卡片的高度（逻辑像素）。
pub(crate) const FLAT_ROW: f32 = 92.0;
/// 递归遍历的最大目录深度。
const MAX_DEPTH: usize = 12;
/// 最多收集的笔记数，防止超大目录阻塞界面线程。
const MAX_ITEMS: usize = 2000;
/// 摘要提取读取的文件前导字节上限。
const EXCERPT_BYTES: usize = 2048;

/// 判断路径是否属于平铺列表包含的笔记/纯文本文件（Markdown 及常见纯文本笔记格式）。
pub(crate) fn is_flat_note(path: &Path) -> bool {
    if plinth_preview::markdown::is_markdown(path) {
        return true;
    }
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt" | "text" | "org" | "rst" | "adoc" | "asciidoc"
    )
}

/// 平铺列表中的单条笔记元数据与摘要。
#[derive(Clone, Debug)]
pub(crate) struct FlatNoteItem {
    pub(crate) path: PathBuf,
    pub(crate) relative: String,
    pub(crate) folder_label: String,
    pub(crate) stem: String,
    pub(crate) ext: String,
    pub(crate) excerpt: [String; 2],
    pub(crate) modified_secs: Option<u64>,
}

/// 侧栏平铺笔记列表的缓存与滚动状态。
pub(crate) struct FlatNotes {
    pub(crate) root: Option<PathBuf>,
    pub(crate) items: Vec<FlatNoteItem>,
    pub(crate) scroll: f32,
    pub(crate) dirty: bool,
    pub(crate) show_hidden: bool,
    pub(crate) reverse: bool,
}

impl Default for FlatNotes {
    fn default() -> Self {
        Self {
            root: None,
            items: Vec::new(),
            scroll: 0.0,
            dirty: true,
            show_hidden: false,
            reverse: false,
        }
    }
}

impl FlatNotes {
    /// 标记需要重新扫描。
    pub(crate) fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// 如果目录或设置变化或缓存已脏，重新扫描 `root` 下的平铺笔记列表。
    pub(crate) fn sync(&mut self, root: &Path, show_hidden: bool, reverse: bool) {
        if !self.dirty
            && self.root.as_deref() == Some(root)
            && self.show_hidden == show_hidden
            && self.reverse == reverse
        {
            return;
        }
        self.refresh(root, show_hidden, reverse);
    }

    /// 扫描工作区 `root` 并按最近修改时间倒序排序（无修改时间时按路径排序）。
    pub(crate) fn refresh(&mut self, root: &Path, show_hidden: bool, reverse: bool) {
        self.root = Some(root.to_path_buf());
        self.show_hidden = show_hidden;
        self.reverse = reverse;
        self.dirty = false;
        self.items.clear();

        let mut items = Vec::new();
        collect_dir(root, root, 0, show_hidden, &mut items);

        items.sort_by(|a, b| match (b.modified_secs, a.modified_secs) {
            (Some(bt), Some(at)) if bt != at => bt.cmp(&at),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            _ => {
                if reverse {
                    b.relative.cmp(&a.relative)
                } else {
                    a.relative.cmp(&b.relative)
                }
            }
        });
        self.items = items;
    }

    pub(crate) fn content_height(&self) -> f32 {
        self.items.len() as f32 * FLAT_ROW + 44.0
    }
}

fn collect_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    show_hidden: bool,
    out: &mut Vec<FlatNoteItem>,
) {
    if depth > MAX_DEPTH || out.len() >= MAX_ITEMS {
        return;
    }
    let Ok(entries) = list_dir(dir) else {
        return;
    };
    for entry in entries {
        if out.len() >= MAX_ITEMS {
            return;
        }
        if entry.symlink {
            continue;
        }
        if entry.name == ".git" || entry.name == plinth_config::WORKSPACE_DIR {
            continue;
        }
        if !show_hidden && entry.name.starts_with('.') {
            continue;
        }
        match entry.kind {
            EntryKind::Dir => collect_dir(root, &entry.path, depth + 1, show_hidden, out),
            EntryKind::File if is_flat_note(&entry.path) => {
                out.push(build_item(root, &entry.path, &entry.name));
            }
            EntryKind::File => {}
        }
    }
}

fn build_item(root: &Path, path: &Path, file_name: &str) -> FlatNoteItem {
    let rel = path.strip_prefix(root).ok();
    let relative = rel
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| file_name.to_owned());
    let folder_label = rel
        .and_then(|p| p.parent())
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let (stem, ext) = split_stem_ext(file_name);
    let (excerpt, modified_secs) = match plinth_backend::fs::open(path, EXCERPT_BYTES) {
        Ok(opened) => {
            let text = plinth_editor::encoding::decode_prefix(
                &opened.head,
                opened.metadata.len > opened.head.len() as u64,
            );
            let modified = opened
                .metadata
                .modified
                .and_then(|stamp| u64::try_from(stamp.secs).ok());
            (extract_excerpt(&text), modified)
        }
        Err(_) => ([String::new(), String::new()], None),
    };
    FlatNoteItem {
        path: path.to_path_buf(),
        relative,
        folder_label,
        stem,
        ext,
        excerpt,
        modified_secs,
    }
}

fn split_stem_ext(name: &str) -> (String, String) {
    if let Some((stem, ext)) = name.rsplit_once('.')
        && !stem.is_empty()
    {
        return (stem.to_owned(), format!(".{ext}"));
    }
    (name.to_owned(), String::new())
}

fn extract_excerpt(text: &str) -> [String; 2] {
    let mut lines = text.lines();
    let mut in_frontmatter = false;
    if let Some(first) = lines.next() {
        let trimmed = first.trim();
        if trimmed == "---" {
            in_frontmatter = true;
        } else if let Some(clean) = clean_preview_line(trimmed) {
            let second = find_next_clean_line(&mut lines);
            return [clean, second];
        }
    }
    if in_frontmatter {
        for line in &mut lines {
            let trimmed = line.trim();
            if trimmed == "---" || trimmed == "..." {
                break;
            }
        }
    }
    let first = find_next_clean_line(&mut lines);
    let second = if first.is_empty() {
        String::new()
    } else {
        find_next_clean_line(&mut lines)
    };
    [first, second]
}

/// 提取文件悬停预览卡片使用的正文段落列表与截断标记。
pub(crate) fn extract_preview_paragraphs(
    text: &str,
    source_truncated: bool,
) -> (Vec<String>, bool) {
    const MAX_PARAGRAPHS: usize = 6;
    const MAX_CHARS: usize = 600;

    let mut lines = text.lines();
    let mut paragraphs = Vec::new();
    let mut total_chars = 0usize;
    let mut clipped = false;

    if let Some(first) = lines.next() {
        let trimmed = first.trim();
        if trimmed == "---" {
            for line in &mut lines {
                let end = line.trim();
                if end == "---" || end == "..." {
                    break;
                }
            }
        } else if let Some(clean) = clean_preview_line(trimmed) {
            let count = clean.chars().count();
            if count > MAX_CHARS {
                paragraphs.push(clean.chars().take(MAX_CHARS).collect());
                clipped = true;
            } else {
                total_chars = count;
                paragraphs.push(clean);
            }
        }
    }

    if !clipped {
        for line in &mut lines {
            let Some(clean) = clean_preview_line(line) else {
                continue;
            };
            if paragraphs.len() >= MAX_PARAGRAPHS {
                clipped = true;
                break;
            }
            let count = clean.chars().count();
            if total_chars + count > MAX_CHARS {
                if paragraphs.is_empty() {
                    paragraphs.push(clean.chars().take(MAX_CHARS).collect());
                }
                clipped = true;
                break;
            }
            total_chars += count;
            paragraphs.push(clean);
        }
    }

    (paragraphs, clipped || source_truncated)
}

/// 将 Unix 秒时间戳格式化为本地日期时间字符串（用于文件悬停预览底栏）。
pub(crate) fn format_modified_datetime(secs: i64) -> String {
    let (year, month, day, hour, minute, _) = crate::system::local_time_from_secs(secs);
    t!(
        "workspace-file-preview-date",
        year = year,
        month = month,
        day = day,
        hour = format!("{hour:02}"),
        minute = format!("{minute:02}")
    )
}

fn find_next_clean_line<'a>(lines: &mut impl Iterator<Item = &'a str>) -> String {
    for line in lines {
        if let Some(clean) = clean_preview_line(line) {
            return clean;
        }
    }
    String::new()
}

fn clean_preview_line(line: &str) -> Option<String> {
    let mut s = line.trim();
    if s.is_empty() || s.starts_with("```") || s.starts_with("~~~") {
        return None;
    }
    if s.chars().all(|c| matches!(c, '-' | '*' | '_' | ' ')) && s.len() >= 3 {
        return None;
    }
    s = s.trim_start_matches('#').trim_start();
    while let Some(rest) = s.strip_prefix('>') {
        s = rest.trim_start();
    }
    for prefix in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim_start();
            break;
        }
    }
    let collapsed = s
        .replace('`', "")
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!collapsed.is_empty()).then_some(collapsed)
}

/// 将 Unix 秒时间戳格式化为相对时间或 `YYYY-MM-DD` 日期字符串。
pub(crate) fn format_relative_time(modified_secs: Option<u64>) -> String {
    let Some(secs) = modified_secs else {
        return String::new();
    };
    let now = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(secs, |d| d.as_secs());
    let delta = now.saturating_sub(secs);
    if delta < 60 {
        return t!("workspace-notebook-time-just-now").to_owned();
    }
    if delta < 3600 {
        return t!("workspace-notebook-time-minutes", count = delta / 60);
    }
    if delta < 86_400 {
        return t!("workspace-notebook-time-hours", count = delta / 3600);
    }
    if delta < 2 * 86_400 {
        return t!("workspace-notebook-time-yesterday").to_owned();
    }
    if delta < 30 * 86_400 {
        return t!("workspace-notebook-time-days", count = delta / 86_400);
    }
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32)
}

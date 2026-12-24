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
    pub(crate) pinned: bool,
}

/// 侧栏平铺笔记列表的缓存与滚动状态。
pub(crate) struct FlatNotes {
    pub(crate) folders: Vec<PathBuf>,
    pub(crate) items: Vec<FlatNoteItem>,
    pub(crate) scroll: f32,
    pub(crate) dirty: bool,
    pub(crate) show_hidden: bool,
    pub(crate) reverse: bool,
}

impl Default for FlatNotes {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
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

    /// 如果目录或设置变化或缓存已脏，重新扫描 `folders` 下的平铺笔记列表。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multiple bool parameters; replace with semantic types later"
    )]
    pub(crate) fn sync(
        &mut self,
        folders: &[PathBuf],
        show_hidden: bool,
        reverse: bool,
        pinned_notes: &[PathBuf],
    ) {
        if !self.dirty
            && self.folders.as_slice() == folders
            && self.show_hidden == show_hidden
            && self.reverse == reverse
        {
            return;
        }
        self.refresh(folders, show_hidden, reverse, pinned_notes);
    }

    /// 扫描工作区 `folders` 并按置顶优先、最近修改时间倒序排序（无修改时间时按路径排序）。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multiple bool parameters; replace with semantic types later"
    )]
    pub(crate) fn refresh(
        &mut self,
        folders: &[PathBuf],
        show_hidden: bool,
        reverse: bool,
        pinned_notes: &[PathBuf],
    ) {
        self.folders = folders.to_vec();
        self.show_hidden = show_hidden;
        self.reverse = reverse;
        self.dirty = false;
        self.items.clear();

        let pinned_set: std::collections::HashSet<&Path> =
            pinned_notes.iter().map(PathBuf::as_path).collect();
        let multi = folders.len() > 1;
        let mut items = Vec::new();
        for root in folders {
            let prefix = multi.then(|| plinth_editor::display_name(root).into_owned());
            collect_dir(
                root,
                prefix.as_deref(),
                root,
                0,
                show_hidden,
                &pinned_set,
                &mut items,
            );
        }

        items.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| match (b.modified_secs, a.modified_secs) {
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
                })
        });
        self.items = items;
    }

    pub(crate) fn content_height(&self) -> f32 {
        self.items.len() as f32 * FLAT_ROW + 44.0
    }
}

fn collect_dir(
    root: &Path,
    prefix: Option<&str>,
    dir: &Path,
    depth: usize,
    show_hidden: bool,
    pinned_set: &std::collections::HashSet<&Path>,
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
            EntryKind::Dir => collect_dir(
                root,
                prefix,
                &entry.path,
                depth + 1,
                show_hidden,
                pinned_set,
                out,
            ),
            EntryKind::File if is_flat_note(&entry.path) => {
                let pinned = pinned_set.contains(entry.path.as_path())
                    || plinth_config::files::canonicalize(&entry.path)
                        .ok()
                        .is_some_and(|canon| pinned_set.contains(canon.as_path()));
                out.push(build_item(root, prefix, &entry.path, &entry.name, pinned));
            }
            EntryKind::File => {}
        }
    }
}

fn build_item(
    root: &Path,
    prefix: Option<&str>,
    path: &Path,
    file_name: &str,
    pinned: bool,
) -> FlatNoteItem {
    let rel = path.strip_prefix(root).ok();
    let base_relative = rel
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| file_name.to_owned());
    let relative = match prefix {
        Some(prefix) => format!("{prefix}/{base_relative}"),
        None => base_relative,
    };
    let sub_label = rel
        .and_then(|p| p.parent())
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_string_lossy().replace('\\', "/"));
    let folder_label = match (prefix, sub_label) {
        (Some(prefix), Some(sub)) => format!("{prefix}/{sub}"),
        (Some(prefix), None) => prefix.to_owned(),
        (None, Some(sub)) => sub,
        (None, None) => String::new(),
    };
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
            (extract_excerpt(&text, &stem), modified)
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
        pinned,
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

fn extract_excerpt(text: &str, stem: &str) -> [String; 2] {
    let stem = stem.trim();
    let mut lines = text.lines();
    let mut in_frontmatter = false;
    let mut skipped_title = false;
    if let Some(first) = lines.next() {
        let trimmed = first.trim();
        if trimmed == "---" {
            in_frontmatter = true;
        } else if let Some(clean) = clean_preview_line(trimmed) {
            if !stem.is_empty() && clean.eq_ignore_ascii_case(stem) {
                skipped_title = true;
            } else {
                let second = find_next_clean_line(&mut lines);
                return [clean, second];
            }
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
    let mut first = find_next_clean_line(&mut lines);
    if !skipped_title && !stem.is_empty() && first.eq_ignore_ascii_case(stem) {
        first = find_next_clean_line(&mut lines);
    }
    let second = if first.is_empty() {
        String::new()
    } else {
        find_next_clean_line(&mut lines)
    };
    [first, second]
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
    if s.starts_with("![") && (s.ends_with(')') || s.ends_with("]]")) {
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
    let cleaned = strip_inline_markdown(s);
    let collapsed = cleaned
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!collapsed.is_empty()).then_some(collapsed)
}

/// 剥离行内 Markdown 语法（图片、链接、双链、粗体/斜体/删除线/行内代码），保留可读纯文本。
fn strip_inline_markdown(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        if rest.starts_with("![[")
            && let Some(end) = rest.find("]]")
        {
            i += end + 2;
            continue;
        }
        if rest.starts_with("![")
            && let Some(mid) = rest.find("](")
            && let Some(end) = rest[mid + 2..].find(')')
        {
            i += mid + 2 + end + 1;
            continue;
        }
        if rest.starts_with("[[")
            && let Some(end) = rest[2..].find("]]")
        {
            let inner = &rest[2..2 + end];
            let shown = inner.split_once('|').map_or(inner, |(_, alias)| alias);
            out.push_str(shown);
            i += 2 + end + 2;
            continue;
        }
        if rest.starts_with('[')
            && let Some(mid) = rest[1..].find("](")
            && let Some(end) = rest[1 + mid + 2..].find(')')
        {
            out.push_str(&rest[1..1 + mid]);
            i += 1 + mid + 2 + end + 1;
            continue;
        }
        if rest.starts_with("**") || rest.starts_with("__") || rest.starts_with("~~") {
            i += 2;
            continue;
        }
        let ch = rest.chars().next().unwrap_or(' ');
        if ch != '`' {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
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

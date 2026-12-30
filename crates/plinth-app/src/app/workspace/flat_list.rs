//! 侧栏平铺列表视图的数据收集、摘要提取与相对时间格式化。

use crate::app::{App, BackgroundJob};
use plinth_backend::fs::{self, Stamp};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use plinth_editor::{EntryKind, list_dir};
use plinth_i18n::t;

/// 平铺列表单张笔记卡片的高度（逻辑像素）。
pub(crate) const FLAT_ROW: f32 = 72.0;
/// 递归遍历的最大目录深度。
const MAX_DEPTH: usize = 12;
/// 最多收集的笔记数，防止超大目录阻塞界面线程。
pub(crate) const MAX_ITEMS: usize = 10_000;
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

/// 平铺列表中的单条笔记元数据与懒加载摘要。
#[derive(Clone, Debug)]
pub(crate) struct FlatNoteItem {
    pub(crate) path: PathBuf,
    pub(crate) relative: String,
    pub(crate) folder_label: String,
    pub(crate) stem: String,
    pub(crate) ext: String,
    /// `None` 表示尚未进入视口、尚未读取文件前导字节；`Some` 为已缓存的两行摘要。
    pub(crate) excerpt: Option<[String; 2]>,
    pub(crate) modified_secs: Option<u64>,
    created: Option<Stamp>,
    modified: Option<Stamp>,
    pub(crate) pinned: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Sort {
    #[default]
    Name,
    ReverseName,
    Modified,
    Created,
}

impl Sort {
    fn compare(self, a: &FlatNoteItem, b: &FlatNoteItem) -> std::cmp::Ordering {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| match self {
                Self::Modified => b.modified.cmp(&a.modified),
                Self::Created => b.created.cmp(&a.created),
                Self::Name => a.relative.cmp(&b.relative),
                Self::ReverseName => b.relative.cmp(&a.relative),
            })
            .then_with(|| a.relative.cmp(&b.relative))
    }
}

enum Update {
    Scan(Vec<FlatNoteItem>, bool),
    File(PathBuf, Option<Box<FlatNoteItem>>),
    Excerpts(Vec<(usize, [String; 2])>),
}

/// 每个视图只提交一批工作。换库或重扫时丢弃旧邮箱，晚到的结果无法覆盖新列表。
#[derive(Default)]
pub(crate) struct FlatNotes {
    folders: Vec<PathBuf>,
    pub(crate) items: Vec<FlatNoteItem>,
    pub(crate) scroll: f32,
    pub(crate) truncated: bool,
    sort: Sort,
    pending: BTreeSet<PathBuf>,
    job: Option<Arc<Mutex<Option<Update>>>>,
}

impl FlatNotes {
    pub(crate) fn loading(&self) -> bool {
        self.job.is_some()
    }

    pub(crate) fn content_height(&self) -> f32 {
        self.items.len() as f32 * FLAT_ROW + if self.truncated { 40. } else { 12. }
    }

    fn replace_file(&mut self, path: &Path, item: Option<FlatNoteItem>) {
        if let Some(i) = self.items.iter().position(|old| old.path == path) {
            self.items.remove(i);
        }
        if let Some(item) = item {
            if self.items.len() >= MAX_ITEMS {
                self.truncated = true;
                return;
            }
            let i = self
                .items
                .partition_point(|other| self.sort.compare(other, &item).is_lt());
            self.items.insert(i, item);
        }
    }
}

impl App {
    fn run_flat_job(&mut self, work: impl FnOnce() -> Update + Send + 'static) {
        let slot = Arc::new(Mutex::new(None));
        self.panels.sidebar.flat_notes.job = Some(slot.clone());
        self.spawn_then(BackgroundJob::FlatNotesScanned, move || {
            let result = work();
            *slot.lock().unwrap() = Some(result);
        });
    }

    pub(in crate::app) fn invalidate_flat_notes(&mut self) {
        let notes = &mut self.panels.sidebar.flat_notes;
        notes.folders.clear();
        notes.pending.clear();
        notes.job = None;
    }

    pub(crate) fn sync_flat_notes(&mut self) {
        let Some(ws) = self.sidebar_tree() else {
            return;
        };
        let side = &self.panels.sidebar;
        let sort = if side.sort_by_created {
            Sort::Created
        } else if side.sort_by_modified {
            Sort::Modified
        } else if side.reverse_name_order {
            Sort::ReverseName
        } else {
            Sort::Name
        };
        let notes = &side.flat_notes;
        if notes.sort == sort && ws.folders().eq(notes.folders.iter().map(PathBuf::as_path)) {
            return;
        }
        let folders: Vec<_> = ws.folders().map(Path::to_owned).collect();
        let pinned = ws.pinned_notes();
        let rules = self.effective_visibility_rules();
        let excludes = self.effective_file_filters().1.to_vec();
        self.panels.sidebar.flat_notes = FlatNotes {
            scroll: notes.scroll,
            folders: folders.clone(),
            sort,
            ..Default::default()
        };
        self.run_flat_job(move || {
            let mut items = Vec::new();
            let pinned = build_pinned_set(&pinned);
            let mut truncated = false;
            for root in &folders {
                let prefix = (folders.len() > 1).then(|| plinth_editor::display_name(root));
                let mut filter = rules
                    .respect_gitignore
                    .then(|| plinth_editor::search_filter(root, &excludes));
                let mut scan = Scan {
                    root,
                    prefix: prefix.as_deref(),
                    rules: &rules,
                    pinned: &pinned,
                    filter: &mut |path, dir| filter.as_mut().is_none_or(|f| f(path, dir)),
                    items: &mut items,
                };
                if scan.collect(root, 0) {
                    truncated = true;
                    break;
                }
            }
            items.sort_by(|a, b| sort.compare(a, b));
            Update::Scan(items, truncated)
        });
    }

    pub(in crate::app) fn refresh_flat_note(&mut self, path: &Path) {
        let notes = &mut self.panels.sidebar.flat_notes;
        if !notes.folders.is_empty()
            && is_flat_note(path)
            && notes.folders.iter().any(|root| path.starts_with(root))
        {
            notes.pending.insert(path.to_owned());
            self.next_flat_change();
        }
    }

    fn next_flat_change(&mut self) {
        let notes = &mut self.panels.sidebar.flat_notes;
        if notes.loading() {
            return;
        }
        let Some(path) = notes.pending.pop_first() else {
            return;
        };
        let Some(root) = notes
            .folders
            .iter()
            .find(|root| path.starts_with(root))
            .cloned()
        else {
            return;
        };
        let multi = notes.folders.len() > 1;
        let pinned = self
            .sidebar_tree()
            .is_some_and(|ws| ws.is_pinned_note(&path));
        let rules = self.effective_visibility_rules();
        let excludes = self.effective_file_filters().1.to_vec();
        self.run_flat_job(move || {
            let prefix = multi.then(|| plinth_editor::display_name(&root));
            let relative = path.strip_prefix(&root).unwrap();
            let allowed = relative.components().count() <= MAX_DEPTH + 1
                && !relative.iter().any(|c| ignored_dir(&c.to_string_lossy()))
                && rules.allows_relative_path(&relative.to_string_lossy().replace('\\', "/"))
                && (!rules.respect_gitignore
                    || plinth_editor::search_filter(&root, &excludes)(relative, false));
            let item = if allowed {
                build_item(&root, prefix.as_deref(), &path, pinned)
            } else {
                None
            };
            Update::File(path, item.map(Box::new))
        });
    }

    pub(crate) fn request_flat_excerpts(&mut self, visible: std::ops::Range<usize>) {
        let notes = &self.panels.sidebar.flat_notes;
        if notes.loading() {
            return;
        }
        let requests: Vec<_> = visible
            .filter_map(|i| {
                let item = notes.items.get(i)?;
                item.excerpt
                    .is_none()
                    .then(|| (i, item.path.clone(), item.stem.clone()))
            })
            .collect();
        if !requests.is_empty() {
            self.run_flat_job(move || {
                Update::Excerpts(
                    requests
                        .into_iter()
                        .map(|(i, path, stem)| (i, read_excerpt(&path, &stem)))
                        .collect(),
                )
            });
        }
    }

    pub(in crate::app) fn poll_flat_notes(&mut self) {
        let notes = &mut self.panels.sidebar.flat_notes;
        let Some(result) = notes
            .job
            .as_ref()
            .and_then(|slot| slot.lock().unwrap().take())
        else {
            return;
        };
        notes.job = None;
        match result {
            Update::Scan(items, truncated) => {
                notes.items = items;
                notes.truncated = truncated;
            }
            Update::File(path, item) => notes.replace_file(&path, item.map(|note| *note)),
            Update::Excerpts(batch) => {
                for (i, excerpt) in batch {
                    notes.items[i].excerpt = Some(excerpt);
                }
            }
        }
        if self.sidebar_flat_list() {
            self.clamp_flat_scroll();
            self.request_redraw();
        }
        self.next_flat_change();
    }
}

fn build_pinned_set(pinned_notes: &[PathBuf]) -> std::collections::HashSet<PathBuf> {
    let mut set = std::collections::HashSet::with_capacity(pinned_notes.len() * 2);
    for path in pinned_notes {
        if let Ok(canon) = plinth_config::files::canonicalize(path) {
            set.insert(canon);
        }
        set.insert(path.clone());
    }
    set
}

fn read_excerpt(path: &Path, stem: &str) -> [String; 2] {
    // Files can be evicted after the scan. Never open an unknown or cloud-only entry.
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Default::default();
    };
    if !meta.is_file() || meta.cloud_placeholder {
        return Default::default();
    }
    match plinth_backend::fs::open(path, EXCERPT_BYTES) {
        Ok(opened) => {
            let text = plinth_editor::encoding::decode_prefix(
                &opened.head,
                opened.metadata.len > opened.head.len() as u64,
            );
            extract_excerpt(&text, stem)
        }
        Err(_) => [String::new(), String::new()],
    }
}

fn ignored_dir(name: &str) -> bool {
    matches!(
        name,
        ".git" | "node_modules" | "target" | plinth_config::WORKSPACE_DIR
    )
}

struct Scan<'a> {
    root: &'a Path,
    prefix: Option<&'a str>,
    rules: &'a plinth_editor::VisibilityRules,
    pinned: &'a HashSet<PathBuf>,
    filter: &'a mut dyn FnMut(&Path, bool) -> bool,
    items: &'a mut Vec<FlatNoteItem>,
}

impl Scan<'_> {
    /// Return true only if the limit actually hid another note.
    fn collect(&mut self, dir: &Path, depth: usize) -> bool {
        let Ok(entries) = list_dir(dir) else {
            return false;
        };
        for entry in entries {
            if entry.symlink
                || ignored_dir(&entry.name)
                || (self.rules.hidden_entries == plinth_editor::HiddenEntries::Hide
                    && entry.name.starts_with('.'))
            {
                continue;
            }
            let Ok(relative) = entry.path.strip_prefix(self.root) else {
                continue;
            };
            if !(self.filter)(relative, entry.kind == EntryKind::Dir) {
                continue;
            }
            match entry.kind {
                EntryKind::Dir if depth < MAX_DEPTH => {
                    if self.collect(&entry.path, depth + 1) {
                        return true;
                    }
                }
                EntryKind::File
                    if is_flat_note(&entry.path) && self.rules.allows_file(&entry.path) =>
                {
                    if let Some(item) = build_item(
                        self.root,
                        self.prefix,
                        &entry.path,
                        self.pinned.contains(&entry.path),
                    ) {
                        if self.items.len() >= MAX_ITEMS {
                            return true;
                        }
                        self.items.push(item);
                    }
                }
                _ => {}
            }
        }
        false
    }
}

fn build_item(
    root: &Path,
    prefix: Option<&str>,
    path: &Path,
    pinned: bool,
) -> Option<FlatNoteItem> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.cloud_placeholder {
        return None;
    }
    let file_name = path.file_name()?.to_str()?;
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
    Some(FlatNoteItem {
        path: path.to_path_buf(),
        relative,
        folder_label,
        stem,
        ext,
        excerpt: None,
        modified_secs: meta.modified.and_then(|s| u64::try_from(s.secs).ok()),
        modified: meta.modified,
        created: meta.created,
        pinned,
    })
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
    let (y, m, d, ..) = crate::system::local_time_from_secs(secs as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_notes_lazy_excerpts_and_incremental_refresh_one() {
        let dir = std::env::temp_dir().join(format!(
            "plinth-flat-lazy-{}-{}",
            std::process::id(),
            web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("alpha.md");
        let b = dir.join("beta.md");
        std::fs::write(&a, "# alpha\n\nFirst body line\n").unwrap();
        std::fs::write(&b, "# beta\n\nSecond body line\n").unwrap();

        let mut notes = FlatNotes::default();
        for path in [&a, &b] {
            notes.replace_file(path, build_item(&dir, None, path, false));
        }
        assert_eq!(notes.items.len(), 2);
        // Metadata-only scan does not eagerly read excerpts.
        assert!(notes.items.iter().all(|i| i.excerpt.is_none()));

        let idx_a = notes.items.iter().position(|i| i.path == a).unwrap();
        let idx_b = notes.items.iter().position(|i| i.path == b).unwrap();
        notes.items[idx_a].excerpt = Some(read_excerpt(&a, "alpha"));
        assert_eq!(
            notes.items[idx_a].excerpt.as_ref().unwrap()[0],
            "First body line"
        );
        assert!(notes.items[idx_b].excerpt.is_none());

        // Single-file save refresh updates alpha without eagerly reading beta.
        std::fs::write(&a, "# alpha\n\nUpdated alpha line\n").unwrap();
        notes.replace_file(&a, build_item(&dir, None, &a, false));
        let new_a = notes.items.iter().position(|i| i.path == a).unwrap();
        let new_b = notes.items.iter().position(|i| i.path == b).unwrap();
        assert!(notes.items[new_a].excerpt.is_none());
        notes.items[new_a].excerpt = Some(read_excerpt(&a, "alpha"));
        assert_eq!(
            notes.items[new_a].excerpt.as_ref().unwrap()[0],
            "Updated alpha line"
        );
        assert!(notes.items[new_b].excerpt.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

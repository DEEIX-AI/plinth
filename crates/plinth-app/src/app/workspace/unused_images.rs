//! 扫描并清理工作区或当前笔记目录下未被任何 Markdown 文档引用的本地图片。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use plinth_editor::{DocumentId, FileRevision};
use plinth_i18n::t;
use plinth_preview::note_links::extract_raw_targets;

use super::*;

const IGNORED_DIRS: &[&str] = &["node_modules", "target"];
const MAX_PREVIEW_LIST: usize = 10;

fn canonical_or_lexical(path: &Path) -> PathBuf {
    plinth_config::files::canonicalize(path).unwrap_or_else(|_| normalize_lexical(path))
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    out.components().next_back(),
                    None | Some(Component::ParentDir | Component::RootDir | Component::Prefix(_))
                ) {
                    out.pop();
                } else if !out.has_root() {
                    out.push(comp);
                }
            }
            _ => out.push(comp),
        }
    }
    out
}

fn collect_dir(
    root: &Path,
    visited_dirs: &mut HashSet<PathBuf>,
    md_files: &mut Vec<PathBuf>,
    images: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    let mut entries = plinth_backend::fs::read_dir(root)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.sort();
    for path in entries {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy()) else {
            continue;
        };
        if name.starts_with('.') || IGNORED_DIRS.contains(&name.as_ref()) {
            continue;
        }
        let metadata = plinth_backend::fs::symlink_metadata(&path)?;
        if metadata.is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            let key = canonical_or_lexical(&path);
            if visited_dirs.insert(key) {
                collect_dir(&path, visited_dirs, md_files, images)?;
            }
        } else if metadata.is_file() {
            if plinth_preview::markdown::is_markdown(&path) {
                md_files.push(path);
            } else if !metadata.cloud_placeholder && plinth_editor::paste::is_markdown_image(&path)
            {
                images.push(path);
            }
        }
    }
    Ok(())
}

fn is_external_url(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    if let Some((scheme, _)) = lower.split_once(':')
        && !scheme.contains(['/', '\\', ' '])
        && scheme.len() > 1
    {
        return !scheme.eq_ignore_ascii_case("file");
    }
    false
}

/// 早期插入的链接可能直接包含文件名中的 `#`、`?` 或字面量 `%20`。
/// 预览仍遵循 URL 语义。清理时同时保护两种解释，不能凭旧链接猜用户要保留哪一张。
fn visit_local_paths(raw: &str, mut visit: impl FnMut(&str)) {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(raw)
        .trim();
    if is_external_url(raw) {
        return;
    }
    let raw = raw
        .strip_prefix("file://")
        .or_else(|| raw.strip_prefix("FILE://"))
        .unwrap_or(raw);
    let path = raw.split(['#', '?']).next().unwrap_or_default().trim();
    let decoded = plinth_core::percent::decode(path);
    if !decoded.is_empty() {
        visit(&decoded);
    }
    if decoded != raw && plinth_editor::paste::is_markdown_image(Path::new(raw)) {
        visit(raw);
    }
}

// Keep legacy wiki spellings as an additional, conservative veto on deletion,
// including names that the current Markdown dialect does not recognize.
fn extract_wiki_embeds(text: &str, targets: &mut Vec<String>) {
    let mut in_fence = false;
    let mut fence_char = '`';
    for line in text.lines() {
        let trimmed = line.trim_start();
        let fence = trimmed.chars().next().filter(|&c| {
            (c == '`' || c == '~') && trimmed.chars().take_while(|&x| x == c).count() >= 3
        });
        if let Some(fc) = fence {
            if !in_fence {
                in_fence = true;
                fence_char = fc;
            } else if fc == fence_char {
                in_fence = false;
            }
            continue;
        }
        if in_fence {
            continue;
        }
        let mut rest = line;
        while let Some(pos) = rest.find("![[") {
            let after = &rest[pos + 3..];
            let Some(end) = after.find("]]") else {
                break;
            };
            let inner = after[..end].split('|').next().unwrap_or("").trim();
            if !inner.is_empty() {
                targets.push(inner.to_owned());
            }
            rest = &after[end + 2..];
        }
    }
}

fn extract_doc_image_targets(text: &str) -> Vec<String> {
    let mut targets = extract_raw_targets(text);
    extract_wiki_embeds(text, &mut targets);
    targets
}

fn mark_referenced(
    decoded: &str,
    md_dir: &Path,
    scope_root: &Path,
    image_by_name: &HashMap<String, Vec<PathBuf>>,
    referenced: &mut HashSet<PathBuf>,
) {
    let rel = PathBuf::from(decoded);
    let candidate = if rel.is_absolute() {
        rel
    } else {
        md_dir.join(&rel)
    };
    referenced.insert(canonical_or_lexical(&candidate));
    if !decoded.starts_with("./")
        && !decoded.starts_with("../")
        && !Path::new(decoded).is_absolute()
    {
        let root_candidate = scope_root.join(decoded);
        referenced.insert(canonical_or_lexical(&root_candidate));
        if !decoded.contains(['/', '\\'])
            && let Some(matches) = image_by_name.get(&decoded.to_ascii_lowercase())
        {
            for m in matches {
                referenced.insert(m.clone());
            }
        }
    }
}

// 草稿可能尚未落盘。权限或连接错误不能当成文件不存在。
fn optional_metadata(path: &Path) -> std::io::Result<Option<plinth_backend::fs::Metadata>> {
    match plinth_backend::fs::metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(error) if plinth_backend::fs::is_absent(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// 将附件目录设置解析为规范化的基础目录（去掉 `${filename}` 等模板后缀）。
///
/// 当 `${...}` 出现在某段路径组件内部（例如 `../ws-a/assets/note-${filename}`）时，
/// 回退到其上级静态目录（`../ws-a/assets`），保证后续组件级 `Path::starts_with` 匹配准确。
/// 传 `ws_root = None` 时仅解析绝对路径或 `~/…` 全局路径。
fn resolve_attachment_base(ws_root: Option<&Path>, setting: &str) -> Option<PathBuf> {
    let (_, trimmed) = plinth_editor::paste::ImageLocation::parse(None, Some(setting));
    if trimmed.is_empty() {
        return None;
    }
    let static_part = if let Some(pos) = trimmed.find("${") {
        let before = &trimmed[..pos];
        if before.ends_with(['/', '\\']) {
            before.trim_end_matches(['/', '\\'])
        } else if let Some(sep) = before.rfind(['/', '\\']) {
            before[..sep].trim_end_matches(['/', '\\'])
        } else {
            ""
        }
    } else {
        trimmed
    };
    if static_part.is_empty() {
        return None;
    }
    let expanded = if static_part == "~" {
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))?;
        PathBuf::from(home)
    } else if let Some(rel) = static_part
        .strip_prefix("~/")
        .or_else(|| static_part.strip_prefix("~\\"))
    {
        let home = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))?;
        PathBuf::from(home).join(rel)
    } else {
        PathBuf::from(static_part)
    };
    let resolved = if expanded.is_absolute() {
        expanded
    } else {
        ws_root?.join(expanded)
    };
    Some(canonical_or_lexical(&resolved))
}

/// 在后台扫描线程中解析与当前范围重叠的共享附件目录（只读，不向其他工作区写入任何文件）。
fn resolve_shared_attachment_dirs(
    scope_canon: &Path,
    other_roots: &[PathBuf],
    global_image_folder: Option<&str>,
) -> Vec<PathBuf> {
    let mut protected = Vec::new();
    let mut push_if_inside = |dir: PathBuf| {
        if dir.starts_with(scope_canon) && !protected.contains(&dir) {
            protected.push(dir);
        }
    };

    // 全局配置了绝对路径或 ~/… 附件目录且落入当前扫描范围时，任何工作区或草稿都可能写入其中。
    if let Some(global) = global_image_folder
        && let Some(dir) = resolve_attachment_base(None, global)
    {
        push_if_inside(dir);
    }

    // 检查其他已知工作区（最近目录、笔记本工作区、置顶目录、已打开窗口）是否将附件目录指向当前范围内。
    let mut seen_ws = HashSet::new();
    for raw_root in other_roots {
        let other_canon = canonical_or_lexical(raw_root);
        if other_canon == scope_canon
            || other_canon.starts_with(scope_canon)
            || !seen_ws.insert(other_canon.clone())
            || !plinth_backend::fs::is_dir(&other_canon)
        {
            continue;
        }
        let project_folder = plinth_config::Config::load_project_readonly(&other_canon)
            .and_then(|(cfg, _)| cfg.markdown_image_folder);
        let effective = project_folder.as_deref().or(global_image_folder);
        if let Some(setting) = effective
            && let Some(dir) = resolve_attachment_base(Some(&other_canon), setting)
        {
            push_if_inside(dir);
        }
    }
    protected
}

/// 磁盘和已加载的编辑缓冲区各自都能保护图片。读取不完整时不提供清理候选；
/// 落入 `protected_dirs`（与其他未扫描工作区共用的附件目录）的图片一律跳过保护，不列入删除清单。
fn scan_unused_images(
    scope_root: &Path,
    scope_canon: &Path,
    open_docs: &[NoteSnapshot],
    protected_dirs: &[PathBuf],
    folders: &[PathBuf],
) -> std::io::Result<(Vec<PathBuf>, usize)> {
    // 插入图片的目录可能由多个工作区共用。只在能同时扫描笔记引用的范围内收集候选。
    let mut visited_dirs = HashSet::from([scope_canon.to_path_buf()]);
    let mut md_files = Vec::new();
    let mut images = Vec::new();
    collect_dir(scope_root, &mut visited_dirs, &mut md_files, &mut images)?;

    // 其余已附加目录只提供引用，绝不扩大候选图片范围。
    for folder in folders {
        if visited_dirs.insert(plinth_config::files::canonicalize(folder)?) {
            collect_dir(folder, &mut visited_dirs, &mut md_files, &mut Vec::new())?;
        }
    }

    let mut unique_images = Vec::new();
    let mut seen_imgs = HashSet::new();
    let mut image_by_name: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for img in images {
        let canon = plinth_config::files::canonicalize(&img)?;
        if !canon.starts_with(scope_canon) || !seen_imgs.insert(canon.clone()) {
            continue;
        }
        if let Some(name) = img.file_name().and_then(|n| n.to_str()) {
            image_by_name
                .entry(name.to_ascii_lowercase())
                .or_default()
                .push(canon.clone());
        }
        unique_images.push((canon, img));
    }

    if unique_images.is_empty() {
        return Ok((Vec::new(), 0));
    }

    let mut referenced = HashSet::new();
    let mut mark_note = |md_dir: &Path, text: &str| {
        for target in extract_doc_image_targets(text) {
            visit_local_paths(&target, |path| {
                mark_referenced(path, md_dir, scope_canon, &image_by_name, &mut referenced);
            });
        }
    };

    // 恢复中的标签可能只是空占位。打开的工作区外笔记也可能引用这里的图片。
    let mut seen: HashSet<_> = md_files.iter().map(|p| canonical_or_lexical(p)).collect();
    for doc in open_docs {
        let path = doc.key.path.as_deref();
        if let Some(path) = path
            && seen.insert(canonical_or_lexical(path))
            && optional_metadata(path)?.is_some_and(|meta| meta.is_file())
        {
            let is_symlink =
                plinth_backend::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink());
            if !is_symlink || doc.text.is_none() {
                md_files.push(path.to_path_buf());
            }
        }
        // Untitled notes and open symlinked notes are already scanned from their in-memory text.
        if let Some(rope) = &doc.text {
            mark_note(
                path.and_then(Path::parent).unwrap_or(scope_root),
                &rope.to_string(),
            );
        }
    }
    for md in md_files {
        let note = super::note_io::read_complete_note(&md).map_err(|error| {
            let mut report = super::scan::ScanReport::default();
            report.record(&md, error);
            io::Error::other(report.details())
        })?;
        mark_note(md.parent().unwrap_or(scope_root), &note.text);
    }

    let mut removable = Vec::new();
    let mut skipped_shared = 0usize;
    for (canon, path) in unique_images {
        if referenced.contains(&canon) {
            continue;
        }
        if protected_dirs.iter().any(|dir| canon.starts_with(dir)) {
            skipped_shared += 1;
            continue;
        }
        removable.push(path);
    }
    Ok((removable, skipped_shared))
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

#[derive(Debug, PartialEq, Eq)]
struct NoteKey {
    id: DocumentId,
    revision: u64,
    path: Option<PathBuf>,
    pending: bool,
}

struct NoteSnapshot {
    key: NoteKey,
    text: Option<ropey::Rope>,
}

#[derive(Debug, PartialEq, Eq)]
struct ImageVersion {
    metadata: plinth_backend::fs::Metadata,
    content: FileRevision,
}

impl ImageVersion {
    fn read(path: &Path) -> io::Result<Self> {
        let metadata = plinth_backend::fs::symlink_metadata(path)?;
        if !metadata.is_file() || metadata.cloud_placeholder {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let content = FileRevision::read(path, metadata.len)?;
        if plinth_backend::fs::symlink_metadata(path)? != metadata {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self { metadata, content })
    }
}

/// The exact candidates shown in a cleanup prompt, including their original bytes' digests.
#[derive(Debug, PartialEq, Eq)]
pub struct CleanupPlan {
    root: PathBuf,
    destination: plinth_config::TrashDestination,
    canonical_root: PathBuf,
    folders: Vec<PathBuf>,
    images: BTreeMap<PathBuf, ImageVersion>,
    skipped_shared: usize,
}

impl CleanupPlan {
    fn scan(
        root: PathBuf,
        destination: plinth_config::TrashDestination,
        notes: &[NoteSnapshot],
        folders: Vec<PathBuf>,
        other_roots: &[PathBuf],
        global_image_folder: Option<&str>,
    ) -> io::Result<Self> {
        let canonical_root = plinth_config::files::canonicalize(&root)?;
        let protected_dirs =
            resolve_shared_attachment_dirs(&canonical_root, other_roots, global_image_folder);
        let (unused, skipped_shared) =
            scan_unused_images(&root, &canonical_root, notes, &protected_dirs, &folders)?;
        let images = unused
            .into_iter()
            .map(|path| ImageVersion::read(&path).map(|version| (path, version)))
            .collect::<io::Result<_>>()?;
        Ok(Self {
            root,
            destination,
            canonical_root,
            folders,
            images,
            skipped_shared,
        })
    }
}

/// Only the UI thread may commit the result of a scan.
#[derive(Debug)]
pub struct ScanResult {
    notes: Vec<NoteKey>,
    confirmed: Option<Arc<CleanupPlan>>,
    result: io::Result<CleanupPlan>,
}

impl App {
    fn cleanup_root(&self) -> Option<PathBuf> {
        self.active_folder()
            .or_else(|| self.editor.active()?.path.as_deref()?.parent())
            .map(Path::to_path_buf)
    }

    fn cleanup_notes(&self) -> impl Iterator<Item = NoteSnapshot> + '_ {
        self.editor.documents.iter().filter_map(|doc| {
            if !doc
                .path
                .as_deref()
                .is_some_and(plinth_preview::markdown::is_markdown)
                && doc.highlighter.language().id != "markdown"
            {
                return None;
            }
            let pending = doc.is_pending();
            Some(NoteSnapshot {
                key: NoteKey {
                    id: doc.id,
                    revision: doc.revision,
                    path: doc.path.clone(),
                    pending,
                },
                text: if pending {
                    None
                } else {
                    doc.text().rope().cloned()
                },
            })
        })
    }

    /// 收集内存中已知的其他工作区根目录（不触发磁盘 I/O，交由后台线程只读解析）。
    fn cleanup_folders(&self) -> Vec<PathBuf> {
        self.editor
            .workspace
            .as_ref()
            .map(|ws| ws.folders().map(Path::to_path_buf).collect())
            .unwrap_or_default()
    }

    fn known_other_workspace_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        let mut seen = HashSet::new();
        for path in self
            .state
            .recent
            .iter()
            .chain(self.state.notebook_workspaces.iter())
            .chain(self.state.pinned_folders.iter())
            .chain(self.state.others.iter())
            .cloned()
            .chain(self.link.shared.open_folders())
        {
            if seen.insert(path.clone()) {
                roots.push(path);
            }
        }
        roots
    }

    #[cfg(test)]
    pub(crate) fn image_cleanup_plan(&self) -> io::Result<Arc<CleanupPlan>> {
        let root = self.cleanup_root().ok_or(io::ErrorKind::NotFound)?;
        let other_roots = self.known_other_workspace_roots();
        let global_image_folder = self.config.markdown_image_folder.as_deref();
        CleanupPlan::scan(
            root,
            self.image_trash_destination(),
            &self.cleanup_notes().collect::<Vec<_>>(),
            self.cleanup_folders(),
            &other_roots,
            global_image_folder,
        )
        .map(Arc::new)
    }

    #[cfg(test)]
    pub(crate) fn find_unused_images(&self) -> io::Result<(PathBuf, Vec<PathBuf>)> {
        let plan = self.image_cleanup_plan()?;
        Ok((plan.root.clone(), plan.images.keys().cloned().collect()))
    }

    pub(in crate::app) fn clean_unused_images(&mut self) {
        self.start_image_scan(None);
    }

    pub(in crate::app) fn confirm_unused_images(&mut self, plan: Arc<CleanupPlan>) {
        self.wait_for_saves();
        self.start_image_scan(Some(plan));
    }

    fn start_image_scan(&mut self, confirmed: Option<Arc<CleanupPlan>>) {
        if self.tasks.scanning_images || self.tasks.deleting {
            self.flash(t!("common-trash-in-progress"));
            return;
        }
        let Some(root) = self.cleanup_root() else {
            self.notify(NoticeKind::Warning, t!("workspace-unused-images-no-scope"));
            return;
        };
        let other_roots = self.known_other_workspace_roots();
        let global_image_folder = self.config.markdown_image_folder.clone();
        let notes: Vec<_> = self.cleanup_notes().collect();
        let folders = self.cleanup_folders();
        let destination = self.image_trash_destination();
        let scan = move || ScanResult {
            result: CleanupPlan::scan(
                root,
                destination,
                &notes,
                folders,
                &other_roots,
                global_image_folder.as_deref(),
            ),
            notes: notes.into_iter().map(|doc| doc.key).collect(),
            confirmed,
        };
        if let Some(proxy) = self.link.proxy.clone() {
            self.tasks.scanning_images = true;
            plinth_editor::background::spawn_blocking(move || {
                let _ = proxy.send_event(UserEvent::UnusedImagesScanned(Box::new(scan())));
            });
        } else {
            self.finish_image_scan(scan());
        }
    }

    pub(in crate::app) fn finish_image_scan(&mut self, scan: ScanResult) {
        self.tasks.scanning_images = false;
        let plan = match scan.result {
            Ok(plan) => plan,
            Err(error) => {
                let title = t!("workspace-unused-images-incomplete");
                let message = format!("{title}\n{error}");
                self.notify(NoticeKind::Warning, message);
                return;
            }
        };
        if self.cleanup_root().as_ref() != Some(&plan.root)
            || self.image_trash_destination() != plan.destination
            || self.cleanup_folders() != plan.folders
            || self.cleanup_notes().map(|d| d.key).ne(scan.notes)
            || scan.confirmed.as_deref().is_some_and(|old| old != &plan)
        {
            self.notify(NoticeKind::Warning, t!("workspace-unused-images-changed"));
            return;
        }
        if let Some(confirmed) = scan.confirmed {
            let paths: Vec<_> = plan.images.into_keys().collect();
            self.trash_checked_images(paths, move |path| {
                let actual = plinth_backend::fs::symlink_metadata(path)?;
                if !plinth_config::files::canonicalize(path)?.starts_with(&confirmed.canonical_root)
                    || confirmed
                        .images
                        .get(path)
                        .is_none_or(|expected| expected.metadata != actual)
                {
                    return Err(io::Error::other(t!("workspace-unused-image-changed")));
                }
                Ok(())
            });
            return;
        }
        if plan.images.is_empty() {
            if plan.skipped_shared > 0 {
                self.flash(t!(
                    "workspace-unused-images-none-skipped-shared",
                    count = plan.skipped_shared
                ));
            } else {
                self.flash_done(t!("workspace-unused-images-none"));
            }
            return;
        }
        let plan = Arc::new(plan);
        if self.window.handle.is_none() {
            self.confirm_unused_images(plan);
            return;
        }
        let unused = &plan.images;
        let total_bytes = unused.values().map(|v| v.metadata.len).sum();
        let mut lines = Vec::new();
        for path in unused.keys().take(MAX_PREVIEW_LIST) {
            let rel = path.strip_prefix(&plan.root).unwrap_or(path);
            lines.push(format!("• {}", rel.display()));
        }
        if unused.len() > MAX_PREVIEW_LIST {
            lines.push(format!(
                "• … ({})",
                t!(
                    "workspace-unused-images-more",
                    count = unused.len() - MAX_PREVIEW_LIST
                )
            ));
        }
        let (title, button) = if plan.destination == plinth_config::TrashDestination::WorkspaceTrash
        {
            (
                plinth_i18n::trusted!(
                    "workspace-unused-images-workspace-confirm",
                    count = unused.len()
                ),
                plinth_i18n::trusted!("common-trash-workspace-move"),
            )
        } else {
            (
                plinth_i18n::trusted!("workspace-unused-images-confirm", count = unused.len()),
                plinth_i18n::trusted!("common-trash-move"),
            )
        };
        let mut detail = t!(
            "workspace-unused-images-detail",
            size = format_bytes(total_bytes),
            list = lines.join("\n")
        );
        if plan.skipped_shared > 0 {
            detail.push_str("\n\n");
            detail.push_str(&t!(
                "workspace-unused-images-skipped-shared-note",
                count = plan.skipped_shared
            ));
        }
        self.show_confirm(&title, &detail, button, move |ok| {
            ok.then(|| UserEvent::ConfirmUnusedImages(plan.clone()))
        });
    }
}

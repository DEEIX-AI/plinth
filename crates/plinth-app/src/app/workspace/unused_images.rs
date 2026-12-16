//! 扫描并清理工作区或当前笔记目录下未被任何 Markdown 文档引用的本地图片。

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use plinth_editor::{Document, Encoding, encoding::decode_unknown};
use plinth_i18n::t;
use plinth_preview::note_links::extract_raw_targets;

use super::*;

const IGNORED_DIRS: &[&str] = &["node_modules", "target"];
const MARKDOWN_EXTS: &[&str] = &["md", "markdown", "mdown", "mkd", "mkdn"];
const MAX_PREVIEW_LIST: usize = 10;

fn is_markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| MARKDOWN_EXTS.iter().any(|m| ext.eq_ignore_ascii_case(m)))
}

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
    collect_markdown: bool,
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
                collect_dir(&path, collect_markdown, visited_dirs, md_files, images)?;
            }
        } else if metadata.is_file() {
            if collect_markdown && is_markdown_file(&path) {
                md_files.push(path);
            } else if plinth_editor::paste::is_markdown_image(&path) {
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

// 自定义图片目录可能尚未创建，草稿可能尚未落盘。权限或连接错误不能当成文件不存在。
fn optional_metadata(path: &Path) -> std::io::Result<Option<plinth_backend::fs::Metadata>> {
    match plinth_backend::fs::metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(error) if plinth_backend::fs::is_absent(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// 磁盘和已加载的编辑缓冲区各自都能保护图片。读取不完整时不提供清理候选。
fn scan_unused_images(
    scope_root: &Path,
    open_docs: &[Document],
    extra_image_dirs: &[PathBuf],
) -> std::io::Result<Vec<PathBuf>> {
    let mut visited_dirs = HashSet::new();
    let scope_canon = canonical_or_lexical(scope_root);
    visited_dirs.insert(scope_canon.clone());

    let mut md_files = Vec::new();
    let mut images = Vec::new();
    collect_dir(
        scope_root,
        true,
        &mut visited_dirs,
        &mut md_files,
        &mut images,
    )?;
    for dir in extra_image_dirs {
        let dir_canon = canonical_or_lexical(dir);
        if visited_dirs.insert(dir_canon)
            && optional_metadata(dir)?.is_some_and(|meta| meta.is_dir())
        {
            collect_dir(dir, false, &mut visited_dirs, &mut md_files, &mut images)?;
        }
    }

    let mut unique_images = Vec::new();
    let mut seen_imgs = HashSet::new();
    let mut image_by_name: HashMap<String, Vec<PathBuf>> = HashMap::new();
    for img in images {
        let canon = canonical_or_lexical(&img);
        if !seen_imgs.insert(canon.clone()) {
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
        return Ok(Vec::new());
    }

    let mut referenced = HashSet::new();
    let mut mark_note = |path: &Path, text: &str| {
        let md_dir = path.parent().unwrap_or(scope_root);
        for target in extract_doc_image_targets(text) {
            visit_local_paths(&target, |path| {
                mark_referenced(path, md_dir, &scope_canon, &image_by_name, &mut referenced);
            });
        }
    };

    // 恢复中的标签可能只是空占位。打开的工作区外笔记也可能引用这里的图片。
    let mut seen: HashSet<_> = md_files.iter().map(|p| canonical_or_lexical(p)).collect();
    for doc in open_docs {
        let Some(path) = doc.path.as_deref().filter(|p| is_markdown_file(p)) else {
            continue;
        };
        if seen.insert(canonical_or_lexical(path))
            && optional_metadata(path)?.is_some_and(|meta| meta.is_file())
        {
            md_files.push(path.to_path_buf());
        }
        if !doc.is_pending()
            && let Some(rope) = doc.text().rope()
        {
            mark_note(path, &rope.to_string());
        }
    }
    for md in md_files {
        let bytes = plinth_backend::fs::read(&md)?;
        let (text, encoding) = decode_unknown(&bytes);
        if matches!(encoding, Encoding::Binary | Encoding::Lossy) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        mark_note(&md, &text);
    }

    let mut unused: Vec<PathBuf> = unique_images
        .into_iter()
        .filter(|(canon, _)| !referenced.contains(canon))
        .map(|(_, path)| path)
        .collect();
    unused.sort();
    Ok(unused)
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

impl App {
    /// 扫描工作区（或当前保存笔记所在目录）内未被任何 Markdown 文档引用的本地图片。
    pub(crate) fn find_unused_images(&self) -> Result<(PathBuf, Vec<PathBuf>), String> {
        let scope_root = self
            .editor
            .root()
            .map(Path::to_path_buf)
            .or_else(|| {
                self.editor
                    .active()
                    .and_then(|d| d.path.as_deref())
                    .and_then(Path::parent)
                    .map(Path::to_path_buf)
            })
            .ok_or_else(|| t!("workspace-unused-images-no-scope"))?;
        let extra = self.markdown_image_folder();
        let unused = scan_unused_images(&scope_root, &self.editor.documents, extra.as_slice())
            .map_err(|_| t!("workspace-unused-images-incomplete"))?;
        Ok((scope_root, unused))
    }

    /// 确认框打开期间，外部写入或草稿修改都可能让原有候选失效。
    pub(in crate::app) fn confirm_unused_images(&mut self, root: &Path, paths: &[PathBuf]) {
        self.wait_for_saves();
        match self.find_unused_images() {
            Ok((current, unused)) if current == root && unused == paths => {
                self.delete_entries(paths, false);
            }
            Ok(_) => self.notify(NoticeKind::Warning, t!("workspace-unused-images-changed")),
            Err(message) => self.notify(NoticeKind::Warning, message),
        }
    }

    /// 扫描并预览未被引用的本地图片，确认后安全移入系统回收站/废纸篓。
    pub(in crate::app) fn clean_unused_images(&mut self) {
        let (scope_root, unused) = match self.find_unused_images() {
            Ok(scan) => scan,
            Err(message) => {
                self.notify(NoticeKind::Warning, message);
                return;
            }
        };
        if unused.is_empty() {
            self.flash_done(t!("workspace-unused-images-none"));
            return;
        }
        if self.window.handle.is_none() {
            self.confirm_unused_images(&scope_root, &unused);
            return;
        }
        let total_bytes: u64 = unused
            .iter()
            .filter_map(|p| plinth_backend::fs::metadata(p).ok().map(|m| m.len))
            .sum();
        let mut lines = Vec::new();
        for path in unused.iter().take(MAX_PREVIEW_LIST) {
            let rel = path.strip_prefix(&scope_root).unwrap_or(path);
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
        let title = t!("workspace-unused-images-confirm", count = unused.len());
        let detail = t!(
            "workspace-unused-images-detail",
            size = format_bytes(total_bytes),
            list = lines.join("\n")
        );
        let button = t!("common-trash-move");
        self.show_confirm(&title, &detail, button, move |ok| {
            ok.then(|| UserEvent::ConfirmUnusedImages(scope_root.clone(), unused.clone()))
        });
    }
}

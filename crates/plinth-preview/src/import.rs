//! 纯数据多源导入内核：支持 Notion、飞书、Word (`.docx`)、网页 HTML、EPUB 与通用 Markdown 目录/Zip。
//!
//! 本模块不依赖窗口、编辑器状态或系统弹窗；所有来源先加载为虚拟文件树，统一规整路径、重写内部链接、
//! 抽取图片至目标资源目录，按需本地化外链图片，并以非破坏方式写入新的目标目录及 `import-report.md`。

mod feishu;
mod generic;
mod localize;
mod notion;
mod source;

pub use localize::{validate_remote_image_url, validate_remote_image_url_with_dns};

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// 导入来源格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImportSource {
    /// 根据扩展名与目录内容自动识别来源格式。
    #[default]
    Auto,
    /// 通用 Markdown 文件、目录或 Zip 归档。
    Markdown,
    /// Notion 导出的 Markdown + CSV 归档或目录。
    Notion,
    /// 飞书 / Lark 导出的 Markdown / `.docx` 归档或目录。
    Feishu,
    /// Word / 飞书 / 金山 / 腾讯导出的 `.docx` 文档。
    Docx,
    /// 单个 HTML 网页文档。
    Html,
    /// EPUB 电子书。
    Epub,
}

impl ImportSource {
    /// 返回简短的英文标识符，便于 CLI `--json` 与报告输出。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Markdown => "markdown",
            Self::Notion => "notion",
            Self::Feishu => "feishu",
            Self::Docx => "docx",
            Self::Html => "html",
            Self::Epub => "epub",
        }
    }
}

/// 批量导入配置选项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOptions {
    /// 指定来源类型；默认 [`ImportSource::Auto`] 自动探测。
    pub source: ImportSource,
    /// 输出目录中用于存放本地图片资源的相对目录名（如 `"assets"`）。
    pub assets_dir: String,
    /// 为 `true` 时下载文档中的 `http(s)` 外链图片到本地资源目录。
    pub localize_images: bool,
    /// 为 `true` 时将 Obsidian `![[image]]` 等双链图片嵌入转为标准相对路径。
    pub normalize_wikilinks: bool,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            source: ImportSource::Auto,
            assets_dir: "assets".to_owned(),
            localize_images: true,
            normalize_wikilinks: false,
        }
    }
}

/// 导入过程中出现的非致命告警或降级提示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportWarning {
    /// 关联的相对文件路径或目标地址。
    pub path: String,
    /// 供用户核对的原因说明。
    pub message: String,
}

/// 一次导入完成后生成的结构化迁移报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// 实际生效的导入来源类别（已解析 [`ImportSource::Auto`]）。
    pub source_kind: ImportSource,
    /// 最终写入的非破坏性新目录路径。
    pub output_dir: PathBuf,
    /// 建议导入完成后默认打开的主文档路径（如有）。
    pub entry_document: Option<PathBuf>,
    /// 成功写入的 Markdown 文档数量（不含导入报告本身）。
    pub documents_imported: usize,
    /// 复制或抽取出的本地图片/媒体资源数量。
    pub assets_copied: usize,
    /// 成功本地化下载的外链图片数量。
    pub remote_images_localized: usize,
    /// 已重写的内部链接或本地图片引用数量。
    pub links_rewritten: usize,
    /// 已注入或合并 YAML Front Matter 属性的文档数量。
    pub front_matter_injected: usize,
    /// 需要用户关注或手动核对的告警与降级清单。
    pub warnings: Vec<ImportWarning>,
}

impl ImportReport {
    /// 将导入报告格式化为易读的 Markdown 摘要（保存为目标目录下的 `import-report.md`）。
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Import Report\n");
        let _ = writeln!(out, "- Source type: `{}`", self.source_kind.as_str());
        let _ = writeln!(out, "- Output directory: `{}`", self.output_dir.display());
        let _ = writeln!(out, "- Documents imported: {}", self.documents_imported);
        let _ = writeln!(out, "- Local assets copied: {}", self.assets_copied);
        let _ = writeln!(
            out,
            "- Remote images localized: {}",
            self.remote_images_localized
        );
        let _ = writeln!(out, "- Links rewritten: {}", self.links_rewritten);
        let _ = writeln!(
            out,
            "- Front matter blocks injected: {}",
            self.front_matter_injected
        );
        if let Some(entry) = &self.entry_document {
            let _ = writeln!(out, "- Entry document: `{}`", entry.display());
        }
        if !self.warnings.is_empty() {
            let _ = writeln!(
                out,
                "\n## Warnings & Manual Review ({})\n",
                self.warnings.len()
            );
            for warning in &self.warnings {
                let _ = writeln!(out, "- `{}`: {}", warning.path, warning.message);
            }
        }
        out
    }
}

/// 可选的外链图片抓取回调，用于把 `http(s)` 图片下载为原始字节。
pub type ImageFetcher<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>, String>;

/// 纯数据导入中间产物：待写出的 Markdown 文档、二进制资源与统计计数。
#[derive(Debug, Default)]
pub(crate) struct ImportPlan {
    pub documents: BTreeMap<String, String>,
    pub assets: BTreeMap<String, Vec<u8>>,
    pub entry_rel: Option<String>,
    pub links_rewritten: usize,
    pub front_matter_injected: usize,
    pub warnings: Vec<ImportWarning>,
}

/// 从 `source` 读取文件、目录或 Zip 归档，转换并写入非破坏性新目录 `dest_dir`。
///
/// 若 `dest_dir` 已存在且非空，会自动在同级或子路径分配全新目录名，绝不覆盖现有笔记。
///
/// # Errors
///
/// 当源路径不存在、归档损坏、无任何可导入内容或目标目录无法创建/写入时返回错误信息。
pub fn import_path(
    source_path: &Path,
    dest_dir: &Path,
    options: &ImportOptions,
    fetcher: Option<ImageFetcher<'_>>,
) -> Result<ImportReport, String> {
    import_path_with_images(source_path, dest_dir, options, fetcher, &|_, _| None)
}

/// Import with a destination policy for each note's images. Both inputs and
/// the returned path are relative to the new import directory.
///
/// # Errors
/// Returns the same errors as [`import_path`]. Unsafe image paths are skipped.
pub fn import_path_with_images(
    source_path: &Path,
    dest_dir: &Path,
    options: &ImportOptions,
    fetcher: Option<ImageFetcher<'_>>,
    image_path: &dyn Fn(&Path, &Path) -> Option<PathBuf>,
) -> Result<ImportReport, String> {
    let tree = source::SourceTree::load(source_path)?;
    let kind = match options.source {
        ImportSource::Auto => source::detect_source(&tree),
        explicit => explicit,
    };

    let assets_dir = clean_assets_dir(&options.assets_dir);
    let mut plan = match kind {
        ImportSource::Notion => notion::convert(&tree, &assets_dir),
        ImportSource::Feishu => feishu::convert(&tree, &assets_dir),
        ImportSource::Docx
        | ImportSource::Html
        | ImportSource::Epub
        | ImportSource::Markdown
        | ImportSource::Auto => generic::convert(&tree, kind, &assets_dir, options),
    };

    plan.warnings.extend(tree.warnings);

    if plan.documents.is_empty() {
        return Err("No Markdown, Word, HTML, or EPUB documents found to import.".to_owned());
    }

    let remote_images_localized = if options.localize_images
        && let Some(fetcher) = fetcher
    {
        localize::localize_remote_images(&mut plan, &assets_dir, fetcher)
    } else {
        0
    };

    let assets = plan_image_paths(&mut plan, image_path);
    let target_dir = allocate_non_destructive_dir(dest_dir)?;
    write_plan(&target_dir, &plan, &assets)?;

    let entry_document = plan
        .entry_rel
        .as_deref()
        .map(|rel| target_dir.join(rel))
        .or_else(|| plan.documents.keys().next().map(|rel| target_dir.join(rel)));

    let mut report = ImportReport {
        source_kind: kind,
        output_dir: target_dir.clone(),
        entry_document,
        documents_imported: plan.documents.len(),
        assets_copied: assets.len(),
        remote_images_localized,
        links_rewritten: plan.links_rewritten,
        front_matter_injected: plan.front_matter_injected,
        warnings: plan.warnings,
    };

    let report_path = target_dir.join("import-report.md");
    plinth_backend::fs::create_new(&report_path, report.to_markdown().as_bytes())
        .map_err(|e| format!("Failed to write import-report.md: {e}"))?;
    if report.entry_document.is_none() {
        report.entry_document = Some(report_path);
    }

    Ok(report)
}

fn clean_assets_dir(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches("./")
        .trim_matches(['/', '\\']);
    source::validate_entry_path(trimmed).unwrap_or_else(|| "assets".to_owned())
}

/// 若 `dest` 已存在且非空，则依次分配 `<dest>-2`、`<dest>-3`……确保永不覆盖既有文件。
fn allocate_non_destructive_dir(dest: &Path) -> Result<PathBuf, String> {
    if !plinth_backend::fs::exists(dest) {
        plinth_backend::fs::create_dir_all(dest)
            .map_err(|e| format!("Failed to create destination {}: {e}", dest.display()))?;
        return Ok(dest.to_path_buf());
    }
    if !plinth_backend::fs::is_symlink(dest) && plinth_backend::fs::is_dir(dest) {
        let is_empty = plinth_backend::fs::read_dir(dest)
            .map(|mut rd| rd.next().is_none())
            .unwrap_or(false);
        if is_empty {
            return Ok(dest.to_path_buf());
        }
    }
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let stem = dest
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported");
    for n in 2..10_000 {
        let candidate = parent.join(format!("{stem}-{n}"));
        if !plinth_backend::fs::exists(&candidate) {
            plinth_backend::fs::create_dir_all(&candidate).map_err(|e| {
                format!("Failed to create destination {}: {e}", candidate.display())
            })?;
            return Ok(candidate);
        }
    }
    Err(format!(
        "Unable to find an unused destination directory near {}",
        dest.display()
    ))
}

// Map output paths back to original buffers. Shared images can have different
// destinations without duplicating the bytes in memory.
fn plan_image_paths(
    plan: &mut ImportPlan,
    image_path: &dyn Fn(&Path, &Path) -> Option<PathBuf>,
) -> BTreeMap<String, String> {
    use source::{dir_of_posix, resolve_source_target};
    let mut used: HashSet<_> = plan
        .assets
        .keys()
        .chain(plan.documents.keys())
        .map(|p| p.to_ascii_lowercase())
        .collect();
    let mut outputs = BTreeMap::new();
    let mut assigned = BTreeMap::new();
    let mut moved = HashSet::new();
    for (doc, text) in &mut plan.documents {
        let dir = dir_of_posix(doc);
        *text = localize::map_markdown_links(text, |image, label, target| {
            let (old, anchor) = resolve_source_target(dir, target)?;
            if !plan.assets.contains_key(&old) || !crate::image::is_image(Path::new(&old)) {
                return None;
            }
            let Some(desired) = image_path(Path::new(doc), Path::new(&old)) else {
                outputs.insert(old.clone(), old);
                return None;
            };
            let Some(raw) = desired.to_str().and_then(source::validate_entry_path) else {
                plan.warnings.push(ImportWarning {
                    path: doc.clone(),
                    message: "Unsafe image destination, kept original import path".into(),
                });
                outputs.insert(old.clone(), old);
                return None;
            };
            let desired = raw
                .split('/')
                .map(sanitize_file_name)
                .collect::<Vec<_>>()
                .join("/");
            if desired == old {
                outputs.insert(old.clone(), old);
                return None;
            }
            let path = assigned
                .entry((old.clone(), desired.clone()))
                .or_insert_with(|| {
                    let path = unique_rel_path(&desired, &mut used);
                    outputs.insert(path.clone(), old.clone());
                    moved.insert(old);
                    path
                });
            let rel = relative_posix_path(dir, path)
                .replace('%', "%25")
                .replace('#', "%23");
            let url = crate::convert::destination(&format!("{rel}{anchor}"));
            let prefix = if image { "!" } else { "" };
            Some(format!("{prefix}[{label}]({url})"))
        });
    }
    for old in plan.assets.keys().filter(|old| !moved.contains(*old)) {
        outputs.insert(old.clone(), old.clone());
    }
    outputs
}

fn write_plan(
    target_dir: &Path,
    plan: &ImportPlan,
    assets: &BTreeMap<String, String>,
) -> Result<(), String> {
    let files = plan
        .documents
        .iter()
        .map(|(rel, text)| (rel, text.as_bytes()))
        .chain(
            assets
                .iter()
                .map(|(rel, original)| (rel, plan.assets[original].as_slice())),
        );
    for (rel, bytes) in files {
        let Some(safe) = source::validate_entry_path(rel) else {
            return Err(format!("Unsafe import destination: {rel}"));
        };
        let full = target_dir.join(&safe);
        let mut parent = target_dir.to_owned();
        for component in Path::new(&safe).parent().into_iter().flat_map(Path::iter) {
            parent.push(component);
            if plinth_backend::fs::is_symlink(&parent) {
                return Err(format!("Refusing to follow a link at {}", parent.display()));
            }
            if !plinth_backend::fs::is_dir(&parent) {
                plinth_backend::fs::create_dir(&parent)
                    .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
            }
        }
        plinth_backend::fs::create_new(&full, bytes)
            .map_err(|e| format!("Failed to write {}: {e}", full.display()))?;
    }
    Ok(())
}

/// 计算从 `from_dir`（如 `"sub/notes"` 或 `""`）指向 `to_rel`（如 `"assets/a.png"`）的 POSIX 相对路径。
pub(crate) fn relative_posix_path(from_dir: &str, to_rel: &str) -> String {
    let from_parts: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    let to_parts: Vec<&str> = to_rel.split('/').filter(|s| !s.is_empty()).collect();
    let mut common = 0;
    while common < from_parts.len()
        && common < to_parts.len()
        && from_parts[common] == to_parts[common]
    {
        common += 1;
    }
    let mut out = vec![".."; from_parts.len() - common];
    out.extend_from_slice(&to_parts[common..]);
    if out.is_empty() {
        ".".to_owned()
    } else if out.len() == 1 && from_parts.len() == common {
        format!("./{}", out[0])
    } else {
        out.join("/")
    }
}

/// 将外部传入的目标名清洗为安全的文件名片段（保留中文与常见标点，去掉路径分隔符和非法字符）。
pub(crate) fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "untitled".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// 为 `desired`（如 `"assets/image.png"`）在 `used` 中分配唯一不重名路径。
pub(crate) fn unique_rel_path(desired: &str, used: &mut HashSet<String>) -> String {
    let norm = desired.replace('\\', "/");
    let lower = norm.to_ascii_lowercase();
    if used.insert(lower) {
        return norm;
    }
    let (dir, file) = match norm.rsplit_once('/') {
        Some((d, f)) => (Some(d), f),
        None => (None, norm.as_str()),
    };
    let (stem, ext) = match file.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, Some(e)),
        _ => (file, None),
    };
    for n in 2usize.. {
        let candidate_file = match ext {
            Some(ext) => format!("{stem}-{n}.{ext}"),
            None => format!("{stem}-{n}"),
        };
        let candidate = match dir {
            Some(dir) => format!("{dir}/{candidate_file}"),
            None => candidate_file,
        };
        if used.insert(candidate.to_ascii_lowercase()) {
            return candidate;
        }
    }
    unreachable!()
}

//! 导入来源加载、安全路径规范化、编码解码与来源类型自动识别。

use plinth_backend::fs;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use crate::export::percent_decode;
use crate::zip::{self, Archive};

use super::{ImportSource, ImportWarning};

const MAX_ZIP_DEPTH: usize = 3;
/// 单次导入累计装入内存的字节上限（256 MiB），防止多条目或嵌套 Zip 炸弹耗尽内存。
const MAX_IMPORT_BYTES: usize = 256 * 1024 * 1024;
/// 单次导入最多处理的条目数，防止超大目录或畸形归档造成长时间卡顿。
const MAX_IMPORT_ENTRIES: usize = 20_000;

/// 加载到内存中的规范化导入文件树（相对 POSIX 路径 -> 原始字节）。
#[derive(Debug, Default)]
pub(crate) struct SourceTree {
    pub files: BTreeMap<String, Vec<u8>>,
    pub warnings: Vec<ImportWarning>,
    pub single_file: bool,
    pub revisions: BTreeMap<String, fs::Metadata>,
    pub wrapper: String,
    pub archive_digest: Option<[u8; 32]>,
    total_bytes: usize,
    total_entries: usize,
}

impl SourceTree {
    fn skip(&mut self, path: &str, message: &str) {
        self.warnings.push(ImportWarning {
            path: path.into(),
            message: message.into(),
        });
    }

    fn insert(&mut self, path: String, bytes: Vec<u8>) {
        match self.files.entry(path) {
            std::collections::btree_map::Entry::Occupied(entry) => {
                self.warnings.push(ImportWarning {
                    path: entry.key().clone(),
                    message: "Skipped duplicate entry; kept first occurrence".into(),
                })
            }
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(bytes);
            }
        }
    }

    fn reserve_entry(&mut self, bytes: usize) -> Result<(), String> {
        let next_entries = self.total_entries.saturating_add(1);
        let next_bytes = self.total_bytes.saturating_add(bytes);
        if next_entries > MAX_IMPORT_ENTRIES {
            return Err(format!(
                "Import exceeds maximum entry limit ({MAX_IMPORT_ENTRIES})."
            ));
        }
        if next_bytes > MAX_IMPORT_BYTES {
            return Err(format!(
                "Import exceeds maximum total size ({} MiB).",
                MAX_IMPORT_BYTES / (1024 * 1024)
            ));
        }
        self.total_entries = next_entries;
        self.total_bytes = next_bytes;
        Ok(())
    }

    fn remaining_bytes(&self) -> usize {
        MAX_IMPORT_BYTES.saturating_sub(self.total_bytes)
    }
}

impl SourceTree {
    /// 从本地文件、目录或 Zip 归档加载 [`SourceTree`]。
    pub(crate) fn load(source: &Path) -> Result<Self, String> {
        if plinth_backend::is_remote(source) {
            return Err("Import only accepts local paths".into());
        }
        let meta = fs::symlink_metadata(source)
            .map_err(|e| format!("Failed to inspect {}: {e}", source.display()))?;
        if meta.is_symlink() {
            return Err(format!("Refusing symlink source: {}", source.display()));
        }
        if meta.cloud_placeholder {
            return Err(format!(
                "Source {} is an online-only cloud placeholder; download it first.",
                source.display()
            ));
        }

        let mut tree = Self::default();
        tree.revisions.insert(String::new(), meta);

        if meta.is_dir() {
            load_dir(source, "", &mut tree)?;
            strip_wrapper_dir(&mut tree.files, &mut tree.wrapper);
            return Ok(tree);
        }

        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !meta.is_file() || meta.len > MAX_IMPORT_BYTES as u64 {
            return Err("Expected a regular file up to 256 MiB".into());
        }
        let mut bytes = Vec::new();
        fs::read_checked(source, meta, &mut bytes)
            .map_err(|e| format!("Failed to read {}: {e}", source.display()))?;

        if ext == "zip" {
            tree.archive_digest = Some(Sha256::digest(&bytes).into());
            load_zip(&bytes, "", 0, &mut tree)?;
            strip_wrapper_dir(&mut tree.files, &mut tree.wrapper);
        } else {
            let name = source
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("Invalid source filename")?;
            if let Some(safe) = validate_entry_path(name) {
                tree.insert(safe, bytes);
                tree.single_file = true;
            }
        }
        Ok(tree)
    }
}

fn load_dir(dir: &Path, prefix: &str, tree: &mut SourceTree) -> Result<(), String> {
    if prefix.split('/').count() > 128 {
        return Err("Source directory depth limit exceeded".into());
    }
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Failed to read directory {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                tree.warnings.push(ImportWarning {
                    path: prefix.to_owned(),
                    message: format!("Skipped unreadable entry: {e}"),
                });
                continue;
            }
        };
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            tree.skip(
                &join_posix(
                    prefix,
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                ),
                "Skipped non-UTF8 filename",
            );
            continue;
        };
        let rel = join_posix(prefix, name);
        if validate_entry_path(&rel).as_deref() != Some(&rel) {
            tree.skip(&rel, "Skipped ignored or unsafe path");
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            tree.skip(&rel, "Skipped unreadable metadata");
            continue;
        };
        if tree.revisions.len() > MAX_IMPORT_ENTRIES {
            return Err("Import exceeds maximum entry limit (20000)".into());
        }
        tree.revisions.insert(rel.clone(), meta);
        if meta.is_symlink() || meta.kind.is_other() {
            tree.skip(&rel, "Skipped link or special file");
            continue;
        }
        if meta.cloud_placeholder {
            tree.warnings.push(ImportWarning {
                path: join_posix(prefix, name),
                message: "Skipped online-only cloud placeholder file.".to_owned(),
            });
            continue;
        }

        if meta.is_dir() {
            load_dir(&path, &rel, tree)?;
        } else if meta.is_file() {
            if meta.len > tree.remaining_bytes() as u64 {
                return Err(format!(
                    "Import exceeds maximum total size ({} MiB).",
                    MAX_IMPORT_BYTES / (1024 * 1024)
                ));
            }
            let mut bytes = Vec::new();
            match fs::read_checked(&path, meta, &mut bytes) {
                Ok(()) => {
                    tree.reserve_entry(bytes.len())?;
                    tree.insert(rel, bytes);
                }
                Err(e) => tree.warnings.push(ImportWarning {
                    path: rel,
                    message: format!("Failed to read file: {e}"),
                }),
            }
        }
    }
    Ok(())
}

fn load_zip(bytes: &[u8], prefix: &str, depth: usize, tree: &mut SourceTree) -> Result<(), String> {
    let archive = Archive::open(bytes).map_err(|e| match e {
        zip::Error::Invalid => "Invalid or corrupted zip archive.".to_owned(),
        zip::Error::Unsupported => "Encrypted or zip64 archives are not supported.".to_owned(),
    })?;

    let entry_count = archive.entry_count();
    if entry_count > MAX_IMPORT_ENTRIES.saturating_sub(tree.total_entries) {
        return Err("Archive exceeds maximum entry limit (20000)".into());
    }
    let mut non_ignored_count = 0usize;
    let mut all_nested_zip = true;
    for index in 0..entry_count {
        let Some(name) = archive.entry_name(index) else {
            continue;
        };
        if !name.ends_with('/') && validate_entry_path(name).is_some() {
            non_ignored_count += 1;
            if !name.to_ascii_lowercase().ends_with(".zip") {
                all_nested_zip = false;
            }
        }
    }
    let unwrap_nested = depth < MAX_ZIP_DEPTH && non_ignored_count > 0 && all_nested_zip;

    for index in 0..entry_count {
        let Some(raw_name) = archive.entry_name(index) else {
            tree.skip(&format!("#{index}"), "Skipped unreadable archive name");
            continue;
        };
        if raw_name.ends_with('/') {
            continue;
        }
        let Some(safe) = validate_entry_path(raw_name) else {
            if is_noise_path(raw_name) {
                tree.skip(raw_name, "Skipped ignored archive entry");
            } else {
                tree.warnings.push(ImportWarning {
                    path: raw_name.to_owned(),
                    message: "Skipped unsafe archive path.".to_owned(),
                });
            }
            continue;
        };
        if depth >= MAX_ZIP_DEPTH && all_nested_zip {
            tree.skip(&safe, "Skipped nested ZIP beyond depth limit (3)");
            continue;
        }
        let remaining = tree.remaining_bytes();
        let Some(entry_res) = archive.read_checked(index, remaining) else {
            tree.skip(&safe, "Skipped unreadable or oversized archive entry");
            continue;
        };
        let data = match entry_res {
            Ok(d) => d,
            Err(e) => {
                tree.warnings.push(ImportWarning {
                    path: safe,
                    message: format!(
                        "Skipped invalid, non-regular or oversized archive entry ({e:?})."
                    ),
                });
                continue;
            }
        };
        tree.reserve_entry(data.len())?;
        if unwrap_nested && safe.to_ascii_lowercase().ends_with(".zip") {
            let sub_prefix = if non_ignored_count == 1 {
                prefix.to_owned()
            } else {
                let stem = safe
                    .rsplit('/')
                    .next()
                    .and_then(|f| f.strip_suffix(".zip"))
                    .unwrap_or(&safe);
                join_posix(prefix, stem)
            };
            if let Err(err) = load_zip(&data, &sub_prefix, depth + 1, tree) {
                tree.warnings.push(ImportWarning {
                    path: safe,
                    message: err,
                });
            }
            continue;
        }
        let full_rel = join_posix(prefix, &safe);
        tree.insert(full_rel, data);
    }
    Ok(())
}

/// 若所有条目都在唯一顶层目录 `<top>/...` 下，且根部没有同名 `.md`/`.csv`，则去掉这一层外壳目录。
fn strip_wrapper_dir(files: &mut BTreeMap<String, Vec<u8>>, wrapper: &mut String) {
    loop {
        let mut tops = HashSet::new();
        let mut has_root_file = false;
        for path in files.keys() {
            match path.split_once('/') {
                Some((top, _)) => {
                    tops.insert(top.to_owned());
                }
                None => {
                    has_root_file = true;
                    break;
                }
            }
        }
        if has_root_file || tops.len() != 1 {
            break;
        }
        let top = tops.into_iter().next().unwrap_or_default();
        let prefix = format!("{top}/");
        // Notion 导出如果只有单一页面文件夹 + 内部子页，外壳目录本身若是 "Export-..." 等打包名才剥离，
        // 保留有意义的内容子目录。更稳妥地：只剥离嵌套至少 1 层的单一导出壳（如 ExportBlock / 名称相同外包目录）。
        let has_nested_sub = files
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix))
            .any(|rest| rest.contains('/'));
        let looks_like_export_wrapper = top.starts_with("Export")
            || top.starts_with("Notion")
            || top.ends_with(".assets")
            || has_nested_sub;
        if !looks_like_export_wrapper {
            break;
        }
        let updated: BTreeMap<String, Vec<u8>> = std::mem::take(files)
            .into_iter()
            .filter_map(|(k, v)| k.strip_prefix(&prefix).map(|rest| (rest.to_owned(), v)))
            .collect();
        wrapper.push_str(&prefix);
        *files = updated;
    }
}

fn should_skip_name(name: &str) -> bool {
    plinth_backend::is_workspace_metadata(Path::new(name))
        || matches!(
            name,
            ".DS_Store" | "__MACOSX" | ".git" | ".obsidian" | "Thumbs.db"
        )
}

fn is_noise_path(raw: &str) -> bool {
    raw.split(['/', '\\']).any(should_skip_name)
}

/// 校验归档或目录相对路径：规范化为 POSIX 分隔符，拦截 `..`、绝对路径、盘符前缀及 NUL 字节。
pub(crate) fn validate_entry_path(raw: &str) -> Option<String> {
    if raw.chars().any(char::is_control) || raw.split(['/', '\\']).count() > 128 {
        return None;
    }
    let norm = raw.replace('\\', "/");
    if norm.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for seg in norm.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains(':') || should_skip_name(seg) {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

/// Only page and table names provide evidence of a Notion export.
pub(super) fn classify(tree: &SourceTree) -> Detection {
    let mut formats = BTreeMap::new();
    let mut notion = false;
    let mut feishu = false;
    for (path, bytes) in &tree.files {
        let format = if is_markdown_path(path) {
            if std::str::from_utf8(bytes).is_ok_and(|t| {
                t.contains("<callout") || t.contains("lark-record-data") || t.contains("feishu.cn/")
            }) {
                feishu = true;
            }
            "markdown"
        } else if is_docxml_entry(path, bytes) {
            "docxml"
        } else if is_docx_path(path) {
            "docx"
        } else {
            match ext_lower(path).as_str() {
                "html" | "htm" => "html",
                "epub" => "epub",
                "csv" => "csv",
                _ => "asset",
            }
        };
        notion |= matches!(format, "markdown" | "html" | "csv")
            && path.split('/').any(segment_has_notion_id);
        *formats.entry(format).or_default() += 1;
    }
    let has = |k| formats.contains_key(k);
    let mixed = has("html") && (has("markdown") || has("docx") || has("docxml") || has("epub"));
    let (kind, reason) =
        if mixed || (has("epub") && (has("markdown") || has("docx") || has("docxml"))) {
            (
                ImportSource::Markdown,
                "Mixed document formats; using generic converters",
            )
        } else if has("html") {
            (
                ImportSource::Html,
                if notion {
                    "Notion-style HTML IDs; generic HTML only"
                } else {
                    "HTML pages"
                },
            )
        } else if has("epub") {
            (ImportSource::Epub, "EPUB books")
        } else if notion && has("markdown") {
            (
                ImportSource::Notion,
                "Notion-style page or table IDs with Markdown",
            )
        } else if feishu || has("docxml") || (has("docx") && has("markdown")) {
            (
                ImportSource::Feishu,
                "Feishu markers, DocXML or Word with Markdown",
            )
        } else if has("docx") {
            (ImportSource::Docx, "Word documents")
        } else {
            (ImportSource::Markdown, "Generic Markdown source")
        };
    Detection {
        kind,
        reason,
        formats,
        notion,
    }
}

pub(super) struct Detection {
    pub kind: ImportSource,
    pub reason: &'static str,
    pub formats: BTreeMap<&'static str, usize>,
    pub notion: bool,
}

/// 判断单个路径片段（目录名或去扩展名后的文件名）是否带有 Notion 的空格 + 32 位十六进制 ID。
pub(crate) fn segment_has_notion_id(segment: &str) -> bool {
    let base = match segment.rsplit_once('.') {
        Some((stem, ext))
            if matches!(
                ext.to_ascii_lowercase().as_str(),
                "md" | "markdown" | "csv" | "html" | "htm"
            ) =>
        {
            stem
        }
        _ => segment,
    };
    strip_notion_id_suffix(base).1
}

/// 剥离 Notion 末尾 `" <32hex>"`；返回 `(干净名称, 是否剥离了 ID)`。
pub(crate) fn strip_notion_id_suffix(name: &str) -> (&str, bool) {
    let bytes = name.as_bytes();
    if bytes.len() > 33 {
        let split = bytes.len() - 33;
        if bytes[split] == b' ' && bytes[split + 1..].iter().all(u8::is_ascii_hexdigit) {
            let stripped = name[..split].trim_end();
            if !stripped.is_empty() {
                return (stripped, true);
            }
        }
    }
    (name, false)
}

/// 将字节解码为 UTF-8 字符串，兼容 UTF-8 BOM 与 UTF-16 LE/BE BOM，并在有损解码时记录告警。
pub(crate) fn decode_text(
    bytes: &[u8],
    rel_path: &str,
    warnings: &mut Vec<ImportWarning>,
) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return decode_utf8_or_lossy(rest, rel_path, warnings);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let u16s: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_be_bytes)
            .collect();
        return String::from_utf16_lossy(&u16s);
    }
    decode_utf8_or_lossy(bytes, rel_path, warnings)
}

fn decode_utf8_or_lossy(bytes: &[u8], rel_path: &str, warnings: &mut Vec<ImportWarning>) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            warnings.push(ImportWarning {
                path: rel_path.to_owned(),
                message: "File was not valid UTF-8 and was decoded lossily.".to_owned(),
            });
            String::from_utf8_lossy(bytes).into_owned()
        }
    }
}

pub(crate) fn ext_lower(path: &str) -> String {
    path.rsplit('.')
        .next()
        .filter(|_| path.contains('.'))
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

pub(crate) fn dir_of_posix(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

pub(crate) fn file_name_posix(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

pub(crate) fn stem_posix(rel: &str) -> &str {
    let file = file_name_posix(rel);
    file.rsplit_once('.').map_or(file, |(s, _)| s)
}

pub(crate) fn join_posix(dir: &str, child: &str) -> String {
    if dir.is_empty() {
        child.to_owned()
    } else if child.is_empty() {
        dir.to_owned()
    } else {
        format!("{dir}/{child}")
    }
}

pub(crate) fn format_markdown_link(
    is_image: bool,
    label: &str,
    from_dir: &str,
    target_rel: &str,
    anchor: &str,
) -> String {
    let rel = super::relative_posix_path(from_dir, target_rel);
    let dest = crate::convert::destination(&format!("{rel}{anchor}"));
    if is_image {
        format!("![{label}]({dest})")
    } else {
        format!("[{label}]({dest})")
    }
}

/// 将相对 Markdown 目录 `base_dir` 的 URL（可能带 `%XX` 与 `../`）规范化为 `SourceTree` 键。
pub(crate) fn resolve_source_target(base_dir: &str, raw_target: &str) -> Option<(String, String)> {
    let trimmed = raw_target.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('#')
        || trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("data:")
        || trimmed.starts_with("mailto:")
    {
        return None;
    }
    let (path_part, anchor) = match trimmed.find('#') {
        Some(idx) => (&trimmed[..idx], trimmed[idx..].to_owned()),
        None => (trimmed, String::new()),
    };
    let path_part = path_part.split('?').next().unwrap_or(path_part);
    let decoded = percent_decode(path_part);
    let norm = decoded.replace('\\', "/");
    if norm.starts_with('/') {
        return None;
    }
    let mut stack: Vec<&str> = base_dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in norm.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            s => stack.push(s),
        }
    }
    if stack.is_empty() {
        None
    } else {
        Some((stack.join("/"), anchor))
    }
}

pub(crate) fn is_markdown_path(path: &str) -> bool {
    matches!(
        ext_lower(path).as_str(),
        "md" | "markdown" | "mkd" | "mdown"
    )
}

pub(crate) fn is_docx_path(path: &str) -> bool {
    matches!(ext_lower(path).as_str(), "docx" | "docm" | "dotx" | "dotm")
}

pub(crate) fn is_docxml_entry(path: &str, bytes: &[u8]) -> bool {
    ext_lower(path) == "xml" && crate::docxml::is_docxml_bytes(bytes)
}

#[cfg(test)]
mod limits {
    use super::*;

    #[test]
    fn scan_allows_exact_limits_and_rejects_one_more() {
        let mut tree = SourceTree::default();
        tree.reserve_entry(MAX_IMPORT_BYTES).unwrap();
        assert!(tree.reserve_entry(1).is_err());
        for _ in 1..MAX_IMPORT_ENTRIES {
            tree.reserve_entry(0).unwrap();
        }
        assert!(tree.reserve_entry(0).is_err());
    }
}

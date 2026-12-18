//! 洁净标准 Markdown 打包导出器：支持 Front Matter 保留/剥离、`[[WikiLink]]` 转换与本地资源打包。

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use plinth_core::percent::encode_link_path;

use super::{MAX_EXPORT_ASSET_BYTES, resolve_local_asset};
use crate::markdown::properties::{self, Header};
use crate::relocate::{WikiNames, WikiResult};

/// 洁净标准 Markdown 导出选项。
#[derive(Debug, Clone)]
pub struct MarkdownExportOptions<'a> {
    /// 源文档所在目录，用于定位并复制被引用的本地图片。
    pub source_dir: Option<&'a Path>,
    /// 工作区根目录边界；提供且包含 `source_dir` 时允许同工作区内相对路径，否则限制在 `source_dir` 内。
    pub workspace_root: Option<&'a Path>,
    /// 为 `true` 时移除文档开头的 YAML Front Matter。
    pub strip_front_matter: bool,
    /// 为 `true` 时将 `[[Target|Alias]]` 与 `[[Target]]` 改写为标准相对 Markdown 链接。
    pub rewrite_wikilinks: bool,
    /// 同目录存放打包图片的子目录名（如 `"doc.assets"`）。
    pub assets_dir_name: &'a str,
}

/// 洁净标准 Markdown 打包产物。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownBundleResult {
    /// 重写并规整后的标准 Markdown 文本。
    pub markdown: String,
    /// 须复制到输出目录旁边的本地资源 `(相对目标路径, 源路径)`。
    pub copied_assets: Vec<(String, PathBuf)>,
    /// 已重写的双链/图片引用次数。
    pub rewritten_links: usize,
}

struct BundleState<'a> {
    options: &'a MarkdownExportOptions<'a>,
    output_dir: Option<&'a Path>,
    wiki_index: Option<Option<WorkspaceWikiIndex>>,
    used_assets: HashSet<String>,
    copied_assets: Vec<(String, PathBuf)>,
    /// 第 1 步由 `![[WikiEmbed]]` 改写生成的编码后相对路径，供第 2 步跳过避免二次重复打包。
    staged_wiki_links: HashSet<String>,
    rewritten_links: usize,
}

struct WorkspaceWikiIndex {
    root: PathBuf,
    source_dir: PathBuf,
    link_base_dir: PathBuf,
    names: WikiNames,
    notes: HashSet<PathBuf>,
}

impl WorkspaceWikiIndex {
    fn build(root: &Path, source_dir: &Path, output_dir: Option<&Path>) -> Option<Self> {
        let root_canon = super::canonicalize_local(root)?;
        let src_canon = super::canonicalize_local(source_dir)?;
        if !src_canon.starts_with(&root_canon) {
            return None;
        }
        let link_base_dir = output_dir
            .and_then(canonicalize_existing_or_parent)
            .filter(|dir| dir.starts_with(&root_canon))
            .unwrap_or_else(|| src_canon.clone());
        let mut names = WikiNames::default();
        let mut notes = HashSet::new();
        let mut stack = vec![root_canon.clone()];
        let mut visited_dirs = HashSet::new();
        visited_dirs.insert(root_canon.clone());
        while let Some(dir) = stack.pop() {
            let Ok(entries) = plinth_backend::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let name_str = entry.name.to_string_lossy();
                if name_str.starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let Ok(meta) = plinth_backend::fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    if let Some(canon) = super::canonicalize_local(&path)
                        && canon.starts_with(&root_canon)
                        && visited_dirs.insert(canon.clone())
                    {
                        stack.push(canon);
                    }
                } else if meta.is_file() && is_markdown_note(&path) {
                    let canon = super::canonicalize_local(&path).unwrap_or(path);
                    if canon.starts_with(&root_canon) && notes.insert(canon.clone()) {
                        names.insert(&canon);
                    }
                }
            }
        }
        Some(Self {
            root: root_canon,
            source_dir: src_canon,
            link_base_dir,
            names,
            notes,
        })
    }

    fn resolve_relative(&self, note: &str) -> Option<String> {
        let normalized_input = note.replace('\\', "/");
        if normalized_input.starts_with('/') || Path::new(&normalized_input).is_absolute() {
            return None;
        }
        let target = if normalized_input.contains('/') {
            let base = if normalized_input.starts_with("./") || normalized_input.starts_with("../")
            {
                &self.source_dir
            } else {
                &self.root
            };
            let joined = normalize_lexical(&base.join(&normalized_input))?;
            if !joined.starts_with(&self.root) {
                return None;
            }
            if self.notes.contains(&joined) {
                joined
            } else {
                let with_md = append_md_extension(&joined);
                if self.notes.contains(&with_md) {
                    with_md
                } else if has_file_extension(&joined) {
                    joined
                } else {
                    with_md
                }
            }
        } else {
            match self.names.resolve(&self.source_dir, &normalized_input) {
                WikiResult::Found(found) => found.to_path_buf(),
                WikiResult::Ambiguous(_) | WikiResult::Missing => return None,
            }
        };
        let rel = relative_path(&self.link_base_dir, &target);
        let rel_str = path_to_posix(&rel);
        if rel_str.is_empty() {
            return None;
        }
        Some(if rel_str.starts_with("./") || rel_str.starts_with("../") {
            rel_str
        } else {
            format!("./{rel_str}")
        })
    }
}

impl BundleState<'_> {
    fn resolve_wikilink(&mut self, note: &str) -> Option<String> {
        let index = self.wiki_index.get_or_insert_with(|| {
            let root = self.options.workspace_root?;
            let src = self.options.source_dir?;
            WorkspaceWikiIndex::build(root, src, self.output_dir)
        });
        index.as_ref()?.resolve_relative(note)
    }
}

/// 将原始 Markdown 文本转换为可独立分发的标准 Markdown 文本与资源复制清单，绝不修改源文件。
pub fn bundle_markdown(source: &str, options: &MarkdownExportOptions<'_>) -> MarkdownBundleResult {
    bundle_markdown_with_output(source, options, None)
}

fn bundle_markdown_with_output(
    source: &str,
    options: &MarkdownExportOptions<'_>,
    output_dir: Option<&Path>,
) -> MarkdownBundleResult {
    let body = if options.strip_front_matter {
        match properties::header(source) {
            Header::Valid { end, .. } => source.get(end..).unwrap_or(""),
            Header::Absent | Header::Unsupported => source,
        }
    } else {
        source
    };

    let mut state = BundleState {
        options,
        output_dir,
        wiki_index: None,
        used_assets: HashSet::new(),
        copied_assets: Vec::new(),
        staged_wiki_links: HashSet::new(),
        rewritten_links: 0,
    };

    // 1. 改写 `[[WikiLink]]` 与 `![[WikiEmbed]]`（忽略围栏代码块和行内反引号片段）。
    let after_wiki = rewrite_wikilinks_and_embeds(body, &mut state);

    // 2. 收集并重写标准 Markdown 相对图片引用 `![alt](path)`。
    let final_md = rewrite_markdown_images(&after_wiki, &mut state);

    MarkdownBundleResult {
        markdown: final_md,
        copied_assets: state.copied_assets,
        rewritten_links: state.rewritten_links,
    }
}

/// 将洁净 Markdown 与其引用的本地图片一并写入 `out_path` 及其资源子目录。
///
/// # Errors
///
/// 创建目标目录、读取引用图片或写出文件失败时返回 `std::io::Error`。
pub fn write_markdown_bundle(
    source: &str,
    out_path: &Path,
    options: &MarkdownExportOptions<'_>,
) -> std::io::Result<MarkdownBundleResult> {
    let mut result = bundle_markdown_with_output(source, options, out_path.parent());
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        plinth_backend::fs::create_dir_all(parent)?;
    }
    plinth_backend::fs::write(out_path, result.markdown.as_bytes())?;
    let parent = out_path.parent().unwrap_or_else(|| Path::new(""));
    let mut written_assets = Vec::with_capacity(result.copied_assets.len());
    for (rel, src) in result.copied_assets {
        let meta = plinth_backend::fs::metadata(&src)?;
        if !meta.is_file() || meta.cloud_placeholder || meta.len > MAX_EXPORT_ASSET_BYTES {
            continue;
        }
        let dest = parent.join(&rel);
        if let Some(dir) = dest.parent() {
            plinth_backend::fs::create_dir_all(dir)?;
        }
        let bytes = plinth_backend::fs::read(&src)?;
        if bytes.len() as u64 > MAX_EXPORT_ASSET_BYTES {
            continue;
        }
        plinth_backend::fs::write(&dest, &bytes)?;
        written_assets.push((rel, src));
    }
    result.copied_assets = written_assets;
    Ok(result)
}

fn rewrite_wikilinks_and_embeds(input: &str, state: &mut BundleState<'_>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_fence = false;
    let mut fence_char = '`';

    for segment in input.split_inclusive('\n') {
        let trimmed = segment.trim_start();
        if let Some(first) = trimmed.chars().next()
            && matches!(first, '`' | '~')
            && trimmed.chars().take_while(|&c| c == first).count() >= 3
        {
            if !in_fence {
                in_fence = true;
                fence_char = first;
            } else if first == fence_char {
                in_fence = false;
            }
            out.push_str(segment);
            continue;
        }
        if in_fence {
            out.push_str(segment);
            continue;
        }
        out.push_str(&rewrite_line_wikilinks(segment, state));
    }
    out
}

fn rewrite_line_wikilinks(line: &str, state: &mut BundleState<'_>) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_code = false;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_code = !in_code;
            out.push('`');
            i += 1;
            continue;
        }
        if !in_code {
            let embed = bytes[i] == b'!' && line[i + 1..].starts_with("[[");
            let wiki_start = if embed {
                Some(i + 3)
            } else if line[i..].starts_with("[[") {
                Some(i + 2)
            } else {
                None
            };
            if let Some(inner_start) = wiki_start
                && let Some(rel_end) = line[inner_start..].find("]]")
            {
                let inner = &line[inner_start..inner_start + rel_end];
                if !inner.contains('\n') && !inner.trim().is_empty() {
                    if embed {
                        let (target, alt) = match inner.split_once('|') {
                            Some((t, a)) => (t.trim(), a.trim()),
                            None => (inner.trim(), ""),
                        };
                        if let Some(asset) = resolve_local_asset(
                            state.options.source_dir,
                            state.options.workspace_root,
                            target,
                        ) {
                            let rel = stage_asset(
                                &asset,
                                state.options.assets_dir_name,
                                &mut state.used_assets,
                                &mut state.copied_assets,
                            );
                            let encoded_rel = encode_link_path(&rel);
                            state.staged_wiki_links.insert(encoded_rel.clone());
                            out.push_str(&format!("![{alt}](./{encoded_rel})"));
                            state.rewritten_links += 1;
                            i = inner_start + rel_end + 2;
                            continue;
                        }
                    } else if state.options.rewrite_wikilinks {
                        let (target, alias) = match inner.split_once('|') {
                            Some((t, a)) => (t.trim(), a.trim()),
                            None => (inner.trim(), inner.trim()),
                        };
                        let dest = format_wikilink_dest(target, state);
                        out.push_str(&format!("[{alias}]({dest})"));
                        state.rewritten_links += 1;
                        i = inner_start + rel_end + 2;
                        continue;
                    }
                }
            }
        }
        let ch = line[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn format_wikilink_dest(target: &str, state: &mut BundleState<'_>) -> String {
    let (note, heading) = match target.split_once('#') {
        Some((n, h)) => (n.trim(), Some(h.trim())),
        None => (target.trim(), None),
    };
    let mut encoded = String::new();
    if !note.is_empty() {
        if let Some(resolved) = state.resolve_wikilink(note) {
            encoded.push_str(&encode_link_path(&resolved));
        } else {
            let normalized = note.replace('\\', "/");
            if !normalized.starts_with("./") && !normalized.starts_with("../") {
                encoded.push_str("./");
            }
            encoded.push_str(&encode_link_path(&normalized));
            let file_part = normalized.rsplit('/').next().unwrap_or(&normalized);
            if !file_part.is_empty() && !file_part.contains('.') {
                encoded.push_str(".md");
            }
        }
    }
    if let Some(h) = heading
        && !h.is_empty()
    {
        encoded.push('#');
        encoded.push_str(&encode_link_path(h));
    }
    encoded
}

fn rewrite_markdown_images(input: &str, state: &mut BundleState<'_>) -> String {
    let Some(base_dir) = state.options.source_dir else {
        return input.to_owned();
    };
    let mut out = String::with_capacity(input.len());
    let mut in_fence = false;
    let mut fence_char = '`';

    for segment in input.split_inclusive('\n') {
        let trimmed = segment.trim_start();
        if let Some(first) = trimmed.chars().next()
            && matches!(first, '`' | '~')
            && trimmed.chars().take_while(|&c| c == first).count() >= 3
        {
            if !in_fence {
                in_fence = true;
                fence_char = first;
            } else if first == fence_char {
                in_fence = false;
            }
            out.push_str(segment);
            continue;
        }
        if in_fence {
            out.push_str(segment);
            continue;
        }
        out.push_str(&rewrite_line_markdown_images(segment, base_dir, state));
    }
    out
}

fn rewrite_line_markdown_images(
    line: &str,
    base_dir: &Path,
    state: &mut BundleState<'_>,
) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_code = false;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_code = !in_code;
            out.push('`');
            i += 1;
            continue;
        }
        if !in_code && bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[') {
            let after_bang = &line[i + 2..];
            if let Some(bracket_end) = after_bang.find("](") {
                let alt = &after_bang[..bracket_end];
                let after_paren = &after_bang[bracket_end + 2..];
                if let Some(paren_end) = after_paren.find(')') {
                    let raw_dest = &after_paren[..paren_end];
                    // 支持 `![alt](path "title")` 末尾可选标题。
                    let (url_part, title_part) = split_url_and_title(raw_dest);
                    let trimmed_url = url_part.trim_start_matches("./");
                    if state.staged_wiki_links.contains(trimmed_url) {
                        out.push_str(&line[i..i + 2 + bracket_end + 2 + paren_end + 1]);
                    } else if let Some(asset) =
                        resolve_local_asset(Some(base_dir), state.options.workspace_root, url_part)
                    {
                        let rel = stage_asset(
                            &asset,
                            state.options.assets_dir_name,
                            &mut state.used_assets,
                            &mut state.copied_assets,
                        );
                        let encoded_rel = encode_link_path(&rel);
                        if encoded_rel != trimmed_url {
                            state.rewritten_links += 1;
                        }
                        if let Some(title) = title_part {
                            out.push_str(&format!("![{alt}](./{encoded_rel} {title})"));
                        } else {
                            out.push_str(&format!("![{alt}](./{encoded_rel})"));
                        }
                    } else {
                        out.push_str(&line[i..i + 2 + bracket_end + 2 + paren_end + 1]);
                    }
                    i += 2 + bracket_end + 2 + paren_end + 1;
                    continue;
                }
            }
        }
        let ch = line[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn split_url_and_title(raw: &str) -> (&str, Option<&str>) {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed.strip_prefix('<')
        && let Some(end) = inner.find('>')
    {
        let title = inner[end + 1..].trim();
        return (&inner[..end], (!title.is_empty()).then_some(title));
    }
    match trimmed.split_once(char::is_whitespace) {
        Some((u, t)) if t.trim().starts_with(['"', '\'']) => (u, Some(t.trim())),
        _ => (trimmed, None),
    }
}

fn stage_asset(
    asset: &Path,
    assets_dir: &str,
    used_assets: &mut HashSet<String>,
    copied_assets: &mut Vec<(String, PathBuf)>,
) -> String {
    if let Some((existing_rel, _)) = copied_assets.iter().find(|(_, p)| p == asset) {
        return existing_rel.clone();
    }
    let stem = asset
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("asset");
    let ext = asset
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty());
    let mut n = 1usize;
    let filename = loop {
        let candidate = match (n, ext) {
            (1, Some(ext)) => format!("{stem}.{ext}"),
            (1, None) => stem.to_owned(),
            (k, Some(ext)) => format!("{stem}-{k}.{ext}"),
            (k, None) => format!("{stem}-{k}"),
        };
        if used_assets.insert(candidate.clone()) {
            break candidate;
        }
        n += 1;
    };
    let rel = format!("{assets_dir}/{filename}");
    copied_assets.push((rel.clone(), asset.to_path_buf()));
    rel
}

fn canonicalize_existing_or_parent(dir: &Path) -> Option<PathBuf> {
    if let Some(canon) = super::canonicalize_local(dir) {
        return Some(canon);
    }
    let mut suffix = Vec::new();
    let mut cur = dir;
    loop {
        if let Some(canon) = super::canonicalize_local(cur) {
            let mut full = canon;
            for part in suffix.into_iter().rev() {
                full.push(part);
            }
            return normalize_lexical(&full);
        }
        let name = cur.file_name()?;
        suffix.push(name.to_os_string());
        cur = cur.parent()?;
    }
}

fn is_markdown_note(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        e.eq_ignore_ascii_case("md")
            || e.eq_ignore_ascii_case("markdown")
            || e.eq_ignore_ascii_case("mdown")
            || e.eq_ignore_ascii_case("mkd")
            || e.eq_ignore_ascii_case("mkdn")
    })
}

fn has_file_extension(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.contains('.'))
}

fn append_md_extension(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".md");
    PathBuf::from(os)
}

fn normalize_lexical(path: &Path) -> Option<PathBuf> {
    let mut normalized = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if !normalized.pop() => return None,
            Component::ParentDir => {}
            part => normalized.push(part.as_os_str()),
        }
    }
    Some(normalized)
}

fn relative_path(from_dir: &Path, to_path: &Path) -> PathBuf {
    let from_parts: Vec<_> = from_dir.components().collect();
    let to_parts: Vec<_> = to_path.components().collect();
    let common = from_parts
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut out = PathBuf::new();
    for _ in common..from_parts.len() {
        out.push("..");
    }
    for part in &to_parts[common..] {
        out.push(part.as_os_str());
    }
    out
}

fn path_to_posix(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::CurDir => None,
            Component::ParentDir => Some("..".to_owned()),
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

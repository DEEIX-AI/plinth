//! 洁净标准 Markdown 打包导出器：支持 Front Matter 保留/剥离、`[[WikiLink]]` 转换与本地资源打包。

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use plinth_core::percent::encode_link_path;

use super::resolve_local_asset;
use crate::links::{
    WikiNames, WikiResult, normalize_path, path_to_posix, relative_path, wiki_path, with_md_ext,
};
use crate::note_links::{DestinationSyntax, ReferenceKind, RewriteScope, rewrite_targets};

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

/// 写入暂存目录时，相对链接仍以最终文件的父目录为基准。
pub struct MarkdownDestination<'a> {
    options: &'a MarkdownExportOptions<'a>,
    link_base: Option<&'a Path>,
}

impl<'a> From<&'a MarkdownExportOptions<'a>> for MarkdownDestination<'a> {
    fn from(options: &'a MarkdownExportOptions<'a>) -> Self {
        Self {
            options,
            link_base: None,
        }
    }
}

impl MarkdownExportOptions<'_> {
    /// 按最终输出路径计算相对链接，允许写入时先使用单独的暂存目录。
    pub fn relative_to<'a>(&'a self, target: &'a Path) -> MarkdownDestination<'a> {
        MarkdownDestination {
            options: self,
            link_base: target.parent(),
        }
    }
}

/// 洁净标准 Markdown 打包产物。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownBundleResult {
    /// 重写并规整后的标准 Markdown 文本。
    pub markdown: String,
    /// 须复制到输出目录旁边的本地资源 `(相对目标路径, 源路径)`。
    pub copied_assets: Vec<(String, PathBuf)>,
    /// A referenced private file was blocked. Do not publish this bundle.
    pub blocked_metadata: bool,
    /// 已重写的链接和图片引用次数。
    pub rewritten_links: usize,
}

struct BundleState<'a> {
    options: &'a MarkdownExportOptions<'a>,
    links: Option<ExportLinks>,
    used_assets: HashSet<String>,
    copied_assets: Vec<(String, PathBuf)>,
    /// 第 1 步由 `![[WikiEmbed]]` 改写生成的编码后相对路径，供第 2 步跳过避免二次重复打包。
    staged_wiki_links: HashSet<String>,
    blocked_metadata: bool,
    rewritten_links: usize,
}

pub(super) struct ExportLinks {
    root: PathBuf,
    source_dir: PathBuf,
    pub(super) output_dir: Option<PathBuf>,
    names: OnceCell<WikiNames>,
}

impl ExportLinks {
    pub(super) fn new(
        root: Option<&Path>,
        source_dir: Option<&Path>,
        output_dir: Option<&Path>,
    ) -> Option<Self> {
        let root_canon = super::canonicalize_local(root?)?;
        let src_canon = super::canonicalize_local(source_dir?)?;
        if !src_canon.starts_with(&root_canon) {
            return None;
        }
        let output_dir = output_dir
            .and_then(canonicalize_existing_or_parent)
            .filter(|dir| dir.starts_with(&root_canon));
        Some(Self {
            root: root_canon,
            source_dir: src_canon,
            output_dir,
            names: OnceCell::new(),
        })
    }

    // Ordinary links only need path arithmetic. Scan the workspace on the first wiki link.
    fn wiki_names(&self) -> WikiNames {
        let root_canon = &self.root;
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
                        && canon.starts_with(root_canon)
                        && visited_dirs.insert(canon.clone())
                    {
                        stack.push(canon);
                    }
                } else if meta.is_file() && crate::markdown::is_markdown(&path) {
                    let canon = super::canonicalize_local(&path).unwrap_or(path);
                    if canon.starts_with(root_canon) && notes.insert(canon.clone()) {
                        names.insert(&canon);
                    }
                }
            }
        }
        names
    }

    fn rebase_dir(&self) -> Option<&Path> {
        self.output_dir
            .as_deref()
            .filter(|dir| *dir != self.source_dir)
    }

    pub(super) fn relative_link(&self, url: &str) -> Option<String> {
        let output = self.rebase_dir()?;
        let raw = url.split(['?', '#']).next()?;
        let path = plinth_core::percent::decode(raw);
        if path.is_empty() || path.contains([':', '\\']) || path.starts_with('/') {
            return None;
        }
        let target = normalize_path(&self.source_dir.join(path.as_ref()))?;
        if !target.starts_with(&self.root) || plinth_backend::is_workspace_metadata(&target) {
            return None;
        }
        let relative = relative_path(output, &target);
        let mut dest = encode_link_path(&path_to_posix(&relative));
        if dest.is_empty() {
            dest.push('.');
        }
        if raw.ends_with('/') {
            dest.push('/');
        }
        dest.push_str(&url[raw.len()..]);
        (dest != url).then_some(dest)
    }

    fn resolve_relative(&self, note: &str) -> Option<String> {
        let normalized_input = note.replace('\\', "/");
        let target = match self
            .names
            .get_or_init(|| self.wiki_names())
            .resolve_reference(
                &self.root,
                &self.source_dir,
                &normalized_input,
                ReferenceKind::Link,
            ) {
            WikiResult::Found(path) => path.to_path_buf(),
            // 导出保留缺失的显式路径，未带后缀时按原有规则补 .md。
            WikiResult::Missing => {
                let path = wiki_path(&self.root, &self.source_dir, &normalized_input)?;
                if has_file_extension(&path) {
                    path
                } else {
                    with_md_ext(&path)
                }
            }
            WikiResult::Ambiguous(_) => return None,
        };
        // Markdown bundles without a workspace destination retain source-relative wiki links.
        let base = self.output_dir.as_deref().unwrap_or(&self.source_dir);
        let rel = relative_path(base, &target);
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

// Rebase only original link tokens. Images are bundled separately and wiki links
// already use the final directory when converted below.
fn rebase_links<'a>(body: &'a str, state: &mut BundleState<'_>) -> Cow<'a, str> {
    let Some(links) = &state.links else {
        return Cow::Borrowed(body);
    };
    if links.rebase_dir().is_none() {
        return Cow::Borrowed(body);
    }
    let mut result = String::new();
    let mut cursor = 0;
    for link in rewrite_targets(body, RewriteScope::Document) {
        if link.syntax == DestinationSyntax::Markdown
            && link.kind == ReferenceKind::Link
            && let Some(path) = links.relative_link(link.url_path())
        {
            result.push_str(&body[cursor..link.path.start]);
            result.push_str(&path);
            cursor = link.path.end;
            state.rewritten_links += 1;
        }
    }
    if cursor == 0 {
        return Cow::Borrowed(body);
    }
    result.push_str(&body[cursor..]);
    Cow::Owned(result)
}

/// 将原始 Markdown 文本转换为可独立分发的标准 Markdown 文本与资源复制清单，绝不修改源文件。
pub fn bundle_markdown(source: &str, options: &MarkdownExportOptions<'_>) -> MarkdownBundleResult {
    bundle_markdown_with_output(source, options, None)
}

fn bundle_markdown_with_output<'a>(
    source: &str,
    destination: impl Into<MarkdownDestination<'a>>,
    output_dir: Option<&Path>,
) -> MarkdownBundleResult {
    let MarkdownDestination { options, link_base } = destination.into();
    let output_dir = link_base.or(output_dir);
    let body = if options.strip_front_matter {
        super::split_front_matter(source).1
    } else {
        source
    };

    let mut state = BundleState {
        options,
        links: ExportLinks::new(options.workspace_root, options.source_dir, output_dir),
        used_assets: HashSet::new(),
        copied_assets: Vec::new(),
        staged_wiki_links: HashSet::new(),
        blocked_metadata: false,
        rewritten_links: 0,
    };

    let body = rebase_links(body, &mut state);

    // 1. 改写 `[[WikiLink]]` 与 `![[WikiEmbed]]`（忽略围栏代码块和行内反引号片段）。
    let after_wiki = rewrite_wikilinks_and_embeds(&body, &mut state);

    // 2. 收集并重写标准 Markdown 相对图片引用 `![alt](path)`。
    let final_md = rewrite_markdown_images(&after_wiki, &mut state);

    MarkdownBundleResult {
        markdown: final_md,
        copied_assets: state.copied_assets,
        blocked_metadata: state.blocked_metadata,
        rewritten_links: state.rewritten_links,
    }
}

/// 将洁净 Markdown 与其引用的本地图片一并写入 `out_path` 及其资源子目录。
///
/// # Errors
///
/// 创建目标目录、读取引用图片或写出文件失败时返回 `std::io::Error`。
pub fn write_markdown_bundle<'a>(
    source: &str,
    out_path: &Path,
    options: impl Into<MarkdownDestination<'a>>,
) -> std::io::Result<MarkdownBundleResult> {
    let result = bundle_markdown_with_output(source, options, out_path.parent());
    if result.blocked_metadata {
        return Err(super::private_asset_error());
    }
    super::write_bundle(out_path, result.markdown.as_bytes(), &result.copied_assets)?;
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
                            &mut state.blocked_metadata,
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
                        let dest = format_wikilink_dest(target, state.links.as_ref());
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

pub(super) fn format_wikilink_dest(target: &str, links: Option<&ExportLinks>) -> String {
    let (note, heading) = match target.split_once('#') {
        Some((n, h)) => (n.trim(), Some(h.trim())),
        None => (target.trim(), None),
    };
    let mut encoded = String::new();
    if !note.is_empty() {
        if let Some(resolved) = links.and_then(|links| links.resolve_relative(note)) {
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
                    } else if let Some(asset) = resolve_local_asset(
                        Some(base_dir),
                        state.options.workspace_root,
                        url_part,
                        &mut state.blocked_metadata,
                    ) {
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
    let filename = super::unique_asset_name(asset, used_assets, "asset");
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
            return normalize_path(&full);
        }
        let name = cur.file_name()?;
        suffix.push(name.to_os_string());
        cur = cur.parent()?;
    }
}

fn has_file_extension(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.contains('.'))
}

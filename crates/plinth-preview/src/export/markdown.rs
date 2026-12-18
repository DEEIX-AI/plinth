//! 洁净标准 Markdown 打包导出器：支持 Front Matter 保留/剥离、`[[WikiLink]]` 转换与本地资源打包。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{MAX_EXPORT_ASSET_BYTES, resolve_local_asset};
use crate::markdown::properties::{self, Header};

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
    used_assets: HashSet<String>,
    copied_assets: Vec<(String, PathBuf)>,
    rewritten_links: usize,
}

/// 将原始 Markdown 文本转换为可独立分发的标准 Markdown 文本与资源复制清单，绝不修改源文件。
pub fn bundle_markdown(source: &str, options: &MarkdownExportOptions<'_>) -> MarkdownBundleResult {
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
        used_assets: HashSet::new(),
        copied_assets: Vec::new(),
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
    let mut result = bundle_markdown(source, options);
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
                            out.push_str(&format!("![{alt}](./{rel})"));
                            state.rewritten_links += 1;
                            i = inner_start + rel_end + 2;
                            continue;
                        }
                    } else if state.options.rewrite_wikilinks {
                        let (target, alias) = match inner.split_once('|') {
                            Some((t, a)) => (t.trim(), a.trim()),
                            None => (inner.trim(), inner.trim()),
                        };
                        let dest = format_wikilink_dest(target);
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

fn format_wikilink_dest(target: &str) -> String {
    let (note, heading) = match target.split_once('#') {
        Some((n, h)) => (n.trim(), Some(h.trim())),
        None => (target.trim(), None),
    };
    let mut encoded = String::from("./");
    if !note.is_empty() {
        encoded.push_str(&encode_link_path(note));
        if !note.contains('.') {
            encoded.push_str(".md");
        }
    } else {
        encoded.clear();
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
    let mut rest = input;
    while let Some(pos) = rest.find("![") {
        out.push_str(&rest[..pos]);
        let after_bang = &rest[pos + 2..];
        let Some(bracket_end) = after_bang.find("](") else {
            out.push_str("![");
            rest = after_bang;
            continue;
        };
        let alt = &after_bang[..bracket_end];
        let after_paren = &after_bang[bracket_end + 2..];
        let Some(paren_end) = after_paren.find(')') else {
            out.push_str("![");
            rest = after_bang;
            continue;
        };
        let raw_dest = &after_paren[..paren_end];
        // 支持 `![alt](path "title")` 末尾可选标题。
        let (url_part, title_part) = split_url_and_title(raw_dest);
        if let Some(asset) =
            resolve_local_asset(Some(base_dir), state.options.workspace_root, url_part)
        {
            let rel = stage_asset(
                &asset,
                state.options.assets_dir_name,
                &mut state.used_assets,
                &mut state.copied_assets,
            );
            if rel != url_part.trim_start_matches("./") {
                state.rewritten_links += 1;
            }
            if let Some(title) = title_part {
                out.push_str(&format!("![{alt}](./{rel} {title})"));
            } else {
                out.push_str(&format!("![{alt}](./{rel})"));
            }
        } else {
            out.push_str("![");
            out.push_str(alt);
            out.push_str("](");
            out.push_str(raw_dest);
            out.push(')');
        }
        rest = &after_paren[paren_end + 1..];
    }
    out.push_str(rest);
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

fn encode_link_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for ch in path.chars() {
        if ch == ' ' {
            out.push_str("%20");
        } else {
            out.push(ch);
        }
    }
    out
}

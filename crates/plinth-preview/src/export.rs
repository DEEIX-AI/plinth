//! 纯 Rust 导出内核：单文件/静态 HTML、洁净标准 Markdown 包、便携内联富文本与 PDF 1.4 封装。
//!
//! 本模块不依赖窗口或 GPU；字体排版与光栅化由调用方（如 `plinth-app`）完成，PDF 封装与
//! 文本/HTML 转换均可直接在后台线程和单元测试中运行。

pub mod html;
pub mod markdown;
pub mod pdf;
pub mod rich_html;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use crate::markdown::properties::{self, Header};

/// 从 Markdown 文档中剥离受支持的开头 YAML Front Matter，返回 `(title_override, body)`。
pub(crate) fn split_front_matter(source: &str) -> (Option<String>, &str) {
    match properties::header(source) {
        Header::Valid { end, fields } => {
            let title = fields
                .into_iter()
                .find(|f| f.name.eq_ignore_ascii_case("title") && !f.input.trim().is_empty())
                .map(|f| f.input.trim().to_owned());
            let body = source.get(end..).unwrap_or("");
            (title, body)
        }
        Header::Absent | Header::Unsupported => (None, source),
    }
}

/// 导出单张内联图片（Base64 `data:` URI）的体积上限（16 MiB）。
pub(crate) const MAX_INLINE_ASSET_BYTES: u64 = 16 << 20;
/// 导出随稿复制单个本地资源的体积上限（64 MiB）。
pub(crate) const MAX_EXPORT_ASSET_BYTES: u64 = 64 << 20;

// Keep the source spelling in links, but reserve names case-insensitively.
// The staging directory and the destination can be on different volumes.
fn unique_asset_name(path: &Path, used: &mut HashSet<String>, fallback: &str) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty());
    let mut n = 1usize;
    loop {
        let candidate = match (n, ext) {
            (1, Some(ext)) => format!("{stem}.{ext}"),
            (1, None) => stem.to_owned(),
            (k, Some(ext)) => format!("{stem}-{k}.{ext}"),
            (k, None) => format!("{stem}-{k}"),
        };
        if used.insert(candidate.to_lowercase()) {
            return candidate;
        }
        n += 1;
    }
}

fn has_url_scheme(raw: &str) -> bool {
    let Some((scheme, _)) = raw.split_once(':') else {
        return false;
    };
    !scheme.is_empty()
        && scheme.len() > 1
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

#[allow(
    clippy::disallowed_methods,
    reason = "export boundary enforcement canonicalizes local paths to block traversal and symlink escapes"
)]
fn canonicalize_local(path: &Path) -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::canonicalize(path).ok()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut out = PathBuf::new();
        for comp in path.components() {
            match comp {
                Component::CurDir => {}
                Component::ParentDir => {
                    if !matches!(out.components().next_back(), Some(Component::Normal(_))) {
                        return None;
                    }
                    out.pop();
                }
                other => out.push(other),
            }
        }
        Some(out)
    }
}

/// 将相对路径安全解析到允许边界内（`root_dir` 包含 `base_dir` 时以 `root_dir` 为边界，否则以
/// `base_dir` 为边界），拒绝绝对路径、任意 URL 协议、跳出边界的 `..` 与指向边界外的符号链接。
pub(crate) fn resolve_local_asset(
    base_dir: Option<&Path>,
    root_dir: Option<&Path>,
    raw_url: &str,
) -> Option<PathBuf> {
    let url = raw_url.trim();
    if url.is_empty() || url.starts_with('#') {
        return None;
    }
    let without_fragment = url.split(['?', '#']).next().unwrap_or(url).trim();
    if without_fragment.is_empty() || has_url_scheme(without_fragment) {
        return None;
    }
    let decoded = percent_decode(without_fragment);
    if has_url_scheme(decoded.as_ref()) {
        return None;
    }
    let rel = Path::new(decoded.as_ref());
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::RootDir | Component::Prefix(_)))
    {
        return None;
    }

    let base = base_dir?;
    let base_canon = canonicalize_local(base)?;
    let boundary_canon = root_dir
        .and_then(canonicalize_local)
        .filter(|root| base_canon.starts_with(root))
        .unwrap_or_else(|| base_canon.clone());

    let candidate_canon = canonicalize_local(&base_canon.join(rel))?;
    if !candidate_canon.starts_with(&boundary_canon) {
        return None;
    }
    let meta = plinth_backend::fs::metadata(&candidate_canon).ok()?;
    (meta.is_file() && !meta.cloud_placeholder && meta.len <= MAX_EXPORT_ASSET_BYTES)
        .then_some(candidate_canon)
}

pub(crate) use plinth_core::percent::decode as percent_decode;

/// Escape text for an HTML text node. Do not use this in attributes.
pub fn escape_html_text(text: &str) -> String {
    escape_html(text, false)
}

pub(super) fn escape_html_attr(text: &str) -> String {
    escape_html(text, true)
}

fn escape_html(text: &str, escape_quotes: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if escape_quotes => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn sanitize_image_url(url: &str) -> bool {
    if url.contains(|c: char| c.is_control()) {
        return false;
    }
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.starts_with("//") {
        return false;
    }
    if let Some((scheme, rest)) = trimmed.split_once(':') {
        let valid_scheme = scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if valid_scheme && !scheme.is_empty() {
            if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
                return true;
            }
            if scheme.eq_ignore_ascii_case("data") {
                return rest
                    .trim_start()
                    .get(..6)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("image/"));
            }
            return false;
        }
    }
    let without_fragment = trimmed.split(['?', '#']).next().unwrap_or(trimmed).trim();
    let decoded = percent_decode(without_fragment);
    if has_url_scheme(decoded.as_ref()) {
        return false;
    }
    let rel = Path::new(decoded.as_ref());
    !rel.is_absolute()
        && !rel.components().any(|c| {
            matches!(
                c,
                Component::RootDir | Component::Prefix(_) | Component::ParentDir
            )
        })
}

pub(crate) fn sanitize_link_url(url: &str) -> bool {
    if url.contains(|c: char| c.is_control()) {
        return false;
    }
    let trimmed = url.trim();
    if let Some((scheme, _)) = trimmed.split_once(':') {
        let valid_scheme = scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if valid_scheme && !scheme.is_empty() {
            return ["http", "https", "mailto", "tel"]
                .iter()
                .any(|allowed| scheme.eq_ignore_ascii_case(allowed));
        }
    }
    true
}

pub(crate) fn sanitize_css_color(value: &str, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'#' | b'(' | b')' | b',' | b'.' | b'%' | b' ' | b'-')
        })
    {
        return fallback.to_owned();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("url") || lower.contains("expression") {
        return fallback.to_owned();
    }
    let mut depth = 0i32;
    for b in trimmed.bytes() {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth < 0 {
                    return fallback.to_owned();
                }
            }
            _ => {}
        }
    }
    if depth != 0 {
        return fallback.to_owned();
    }
    trimmed.to_owned()
}

pub(crate) fn sanitize_css_page_size(value: &str) -> String {
    let trimmed = value.trim();
    if !trimmed.is_empty()
        && trimmed.len() <= 32
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b' ' | b'-'))
        && !trimmed.to_ascii_lowercase().contains("url")
    {
        trimmed.to_owned()
    } else {
        "A4".to_owned()
    }
}

pub(crate) fn sanitize_css_font_stack(stack: &str, fallback: &str) -> String {
    const GENERIC_FAMILIES: [&str; 12] = [
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
        "ui-serif",
        "ui-sans-serif",
        "ui-monospace",
        "ui-rounded",
        "-apple-system",
        "blinkmacsystemfont",
    ];

    let mut families = Vec::new();
    for part in stack.split(',') {
        let mut token = part.trim();
        if token.len() >= 2
            && ((token.starts_with('"') && token.ends_with('"'))
                || (token.starts_with('\'') && token.ends_with('\'')))
        {
            token = &token[1..token.len() - 1];
        }
        let cleaned: String = token
            .chars()
            .filter(|&c| {
                !c.is_control()
                    && !matches!(
                        c,
                        '<' | '>' | '"' | '\'' | '\\' | ';' | '{' | '}' | '`' | '/' | '*'
                    )
            })
            .collect();
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        let limited: String = trimmed.chars().take(128).collect();
        if GENERIC_FAMILIES
            .iter()
            .any(|generic| limited.eq_ignore_ascii_case(generic))
        {
            families.push(limited);
        } else {
            families.push(format!("\"{limited}\""));
        }
    }
    if families.is_empty() {
        fallback.to_owned()
    } else {
        families.join(", ")
    }
}

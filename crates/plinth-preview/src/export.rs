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

use std::borrow::Cow;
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

/// 将相对路径安全解析到 `base_dir` 下，拒绝 `..` 越权穿越到目录之外或绝对路径逃逸（除非本就存在且为用户工作区显式文件）。
pub(crate) fn resolve_local_asset(base_dir: Option<&Path>, raw_url: &str) -> Option<PathBuf> {
    let url = raw_url.trim();
    if url.is_empty()
        || url.starts_with('#')
        || url.starts_with("http://")
        || url.starts_with("https://")
        || url.starts_with("data:")
        || url.starts_with("mailto:")
    {
        return None;
    }
    let without_fragment = url.split(['?', '#']).next().unwrap_or(url);
    let decoded = percent_decode(without_fragment);
    let rel = Path::new(decoded.as_ref());
    if rel.is_absolute() {
        return plinth_backend::fs::is_file(rel).then(|| rel.to_path_buf());
    }
    let base = base_dir?;
    // 禁止包含过多 `..` 逃逸出祖先之外；一般笔记相对路径允许至多 2 层以内同库引用。
    let mut normalized = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(s) => normalized.push(s),
            Component::ParentDir => {
                if normalized.pop().is_none() {
                    // 即使向上引用同工作区 sibling 目录（例如 `../assets/a.png`），仍须实际存在为普通文件。
                    let candidate = base.join(rel);
                    return plinth_backend::fs::is_file(&candidate).then_some(candidate);
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let candidate = base.join(rel);
    plinth_backend::fs::is_file(&candidate).then_some(candidate)
}

pub(crate) fn percent_decode(input: &str) -> Cow<'_, str> {
    if !input.as_bytes().contains(&b'%') {
        return Cow::Borrowed(input);
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    match String::from_utf8(out) {
        Ok(s) => Cow::Owned(s),
        Err(_) => Cow::Borrowed(input),
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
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

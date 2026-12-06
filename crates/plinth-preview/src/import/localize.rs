//! 外链图片本地化与围栏代码块感知的 Markdown 行内链接扫描辅助。

use std::collections::{HashMap, HashSet};

use crate::convert::destination;

use super::{ImageFetcher, ImportPlan, ImportWarning, relative_posix_path, unique_rel_path};

const MAX_REMOTE_IMAGE_BYTES: usize = 25 * 1024 * 1024;

/// 外链图片本地化：下载 `http(s)` 图片到 `assets_dir`，写入 `plan.assets` 并重写引用。
pub(crate) fn localize_remote_images(
    plan: &mut ImportPlan,
    assets_dir: &str,
    fetcher: ImageFetcher<'_>,
) -> usize {
    let mut used_asset_paths: HashSet<String> =
        plan.assets.keys().map(|k| k.to_ascii_lowercase()).collect();
    let mut url_to_asset: HashMap<String, String> = HashMap::new();
    let mut failed_urls: HashMap<String, String> = HashMap::new();
    let mut counter = 0usize;
    let mut localized_refs = 0usize;

    let doc_keys: Vec<String> = plan.documents.keys().cloned().collect();
    for doc_rel in doc_keys {
        let Some(original) = plan.documents.get(&doc_rel).cloned() else {
            continue;
        };
        let doc_dir = super::source::dir_of_posix(&doc_rel).to_owned();
        let mut updated = false;
        let rewritten = map_markdown_links(&original, |is_image, alt, target| {
            if !is_image {
                return None;
            }
            let url = target.trim();
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return None;
            }
            if let Some(asset_rel) = url_to_asset.get(url) {
                localized_refs += 1;
                updated = true;
                let rel = destination(&relative_posix_path(&doc_dir, asset_rel));
                return Some(format!("![{alt}]({rel})"));
            }
            if failed_urls.contains_key(url) {
                return None;
            }
            match fetcher(url) {
                Ok(bytes) if !bytes.is_empty() && bytes.len() <= MAX_REMOTE_IMAGE_BYTES => {
                    counter += 1;
                    let ext = sniff_image_ext(&bytes, url);
                    let desired = format!("{assets_dir}/remote-{counter}.{ext}");
                    let asset_rel = unique_rel_path(&desired, &mut used_asset_paths);
                    plan.assets.insert(asset_rel.clone(), bytes);
                    url_to_asset.insert(url.to_owned(), asset_rel.clone());
                    localized_refs += 1;
                    updated = true;
                    let rel = destination(&relative_posix_path(&doc_dir, &asset_rel));
                    Some(format!("![{alt}]({rel})"))
                }
                Ok(_) => {
                    let msg = "Downloaded image was empty or exceeded 25 MiB limit.".to_owned();
                    failed_urls.insert(url.to_owned(), msg.clone());
                    plan.warnings.push(ImportWarning {
                        path: doc_rel.clone(),
                        message: format!("Remote image skipped ({url}): {msg}"),
                    });
                    None
                }
                Err(err) => {
                    failed_urls.insert(url.to_owned(), err.clone());
                    plan.warnings.push(ImportWarning {
                        path: doc_rel.clone(),
                        message: format!("Failed to download remote image ({url}): {err}"),
                    });
                    None
                }
            }
        });
        if updated {
            plan.documents.insert(doc_rel, rewritten);
        }
    }
    localized_refs
}

fn sniff_image_ext(bytes: &[u8], url: &str) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        "jpg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "gif"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        let head = std::str::from_utf8(&bytes[..bytes.len().min(256)]).unwrap_or("");
        if head.contains("<svg") {
            return "svg";
        }
        let path_part = url.split(['?', '#']).next().unwrap_or(url);
        let ext = super::source::ext_lower(path_part);
        match ext.as_str() {
            "png" => "png",
            "jpg" | "jpeg" | "jpe" => "jpg",
            "gif" => "gif",
            "webp" => "webp",
            "svg" => "svg",
            "bmp" => "bmp",
            "ico" => "ico",
            _ => "png",
        }
    }
}

/// 遍历 Markdown 文本中的行内 `[text](target)` 与 `![alt](target)`（跳过围栏代码块与行内反引号）。
pub(crate) fn map_markdown_links(
    input: &str,
    mut transform: impl FnMut(bool, &str, &str) -> Option<String>,
) -> String {
    map_links_and_imgs(input, &mut transform, None)
}

pub(crate) type LinkTransform<'a> = &'a mut dyn FnMut(bool, &str, &str) -> Option<String>;
pub(crate) type ImgSrcTransform<'a> = &'a mut dyn FnMut(&str) -> Option<String>;

/// 遍历 Markdown 文本中的行内链接/图片以及（可选）HTML `<img src="...">`（跳过围栏代码块与行内反引号）。
pub(crate) fn map_links_and_imgs(
    input: &str,
    link_transform: LinkTransform<'_>,
    mut img_src_transform: Option<ImgSrcTransform<'_>>,
) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_fence = false;
    let mut fence_char = '`';

    for segment in input.split_inclusive('\n') {
        let (line, nl) = match segment.strip_suffix('\n') {
            Some(line) => (line, "\n"),
            None => (segment, ""),
        };
        let trimmed = line.trim_start();
        if let Some(fc) = fence_marker(trimmed) {
            if !in_fence {
                in_fence = true;
                fence_char = fc;
            } else if fc == fence_char {
                in_fence = false;
            }
            out.push_str(line);
            out.push_str(nl);
            continue;
        }
        if in_fence {
            out.push_str(line);
            out.push_str(nl);
            continue;
        }
        let mut updated = map_line_links(line, link_transform);
        if let Some(ref mut transform) = img_src_transform {
            updated = map_line_html_imgs(&updated, *transform);
        }
        out.push_str(&updated);
        out.push_str(nl);
    }
    out
}

fn map_line_html_imgs(line: &str, transform: &mut dyn FnMut(&str) -> Option<String>) -> String {
    if !line.contains("<img") {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(pos) = rest.find("<img") {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let Some(gt) = after.find('>') else {
            out.push_str(after);
            return out;
        };
        let tag = &after[..=gt];
        if let Some(src_val) = extract_attr(tag, "src")
            && let Some(new_src) = transform(src_val)
        {
            if let Some(alt_val) = extract_attr(tag, "alt")
                && !tag.contains("width=")
                && !tag.contains("height=")
                && !tag.contains("style=")
            {
                out.push_str(&format!("![{alt_val}]({new_src})"));
            } else {
                let replaced = replace_attr(tag, "src", &new_src);
                out.push_str(&replaced);
            }
        } else {
            out.push_str(tag);
        }
        rest = &after[gt + 1..];
    }
    out.push_str(rest);
    out
}

fn extract_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let idx = tag.find(&needle)?;
    let start = idx + needle.len();
    let end = tag[start..].find('"')?;
    Some(&tag[start..start + end])
}

fn replace_attr(tag: &str, name: &str, new_val: &str) -> String {
    let needle = format!("{name}=\"");
    let Some(idx) = tag.find(&needle) else {
        return tag.to_owned();
    };
    let start = idx + needle.len();
    let Some(end) = tag[start..].find('"') else {
        return tag.to_owned();
    };
    let mut out = String::with_capacity(tag.len() + new_val.len());
    out.push_str(&tag[..start]);
    out.push_str(new_val);
    out.push_str(&tag[start + end..]);
    out
}

/// 将 `docx`/`epub` 等转换输出的 Markdown 与内嵌媒体列表写入 `plan`，并把 `<img src>` / 链接重写为相对路径。
pub(crate) fn finalize_extracted_document(
    old_rel: &str,
    markdown: &str,
    media: Vec<(String, std::sync::Arc<[u8]>)>,
    assets_dir: &str,
    used_docs: &mut HashSet<String>,
    used_assets: &mut HashSet<String>,
    plan: &mut ImportPlan,
) {
    let dir = super::source::dir_of_posix(old_rel);
    let stem = super::sanitize_file_name(super::source::stem_posix(old_rel));
    let desired_doc = super::source::join_posix(dir, &format!("{stem}.md"));
    let doc_rel = unique_rel_path(&desired_doc, used_docs);
    if plan.entry_rel.is_none() {
        plan.entry_rel = Some(doc_rel.clone());
    }
    let doc_dir = super::source::dir_of_posix(&doc_rel);

    let mut media_map = HashMap::new();
    for (media_key, media_bytes) in media {
        let name = super::sanitize_file_name(super::source::file_name_posix(&media_key));
        let desired_asset = super::source::join_posix(assets_dir, &format!("{stem}-{name}"));
        let asset_rel = unique_rel_path(&desired_asset, used_assets);
        plan.assets.insert(asset_rel.clone(), media_bytes.to_vec());
        media_map.insert(media_key, asset_rel);
    }

    let rewritten = std::cell::Cell::new(0usize);
    let md = map_links_and_imgs(
        markdown,
        &mut |is_image, label, target| {
            let asset_rel = media_map.get(target)?;
            rewritten.set(rewritten.get() + 1);
            let rel = destination(&relative_posix_path(doc_dir, asset_rel));
            Some(if is_image {
                format!("![{label}]({rel})")
            } else {
                format!("[{label}]({rel})")
            })
        },
        Some(&mut |src| {
            let asset_rel = media_map.get(src)?;
            rewritten.set(rewritten.get() + 1);
            Some(destination(&relative_posix_path(doc_dir, asset_rel)))
        }),
    );

    plan.links_rewritten += rewritten.get();
    plan.documents.insert(doc_rel, md);
}

fn map_line_links(
    line: &str,
    transform: &mut dyn FnMut(bool, &str, &str) -> Option<String>,
) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut ticks = 0;
            while i + ticks < bytes.len() && bytes[i + ticks] == b'`' {
                ticks += 1;
            }
            let close = find_closing_ticks(line, i + ticks, ticks);
            let end = close.map_or(bytes.len(), |pos| pos + ticks);
            out.push_str(&line[i..end]);
            i = end;
            continue;
        }
        let is_image = bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[';
        let bracket_start = if is_image { i + 1 } else { i };
        if bytes[bracket_start] == b'['
            && let Some(label_end) = find_closing_bracket(line, bracket_start + 1)
            && bytes.get(label_end + 1) == Some(&b'(')
            && let Some((target_raw, paren_end)) = parse_link_target(line, label_end + 2)
        {
            let label = &line[bracket_start + 1..label_end];
            if let Some(replacement) = transform(is_image, label, target_raw) {
                out.push_str(&replacement);
                i = paren_end + 1;
                continue;
            }
        }
        let ch = line[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn fence_marker(trimmed: &str) -> Option<char> {
    if trimmed.starts_with("```") {
        Some('`')
    } else if trimmed.starts_with("~~~") {
        Some('~')
    } else {
        None
    }
}

fn find_closing_ticks(line: &str, mut pos: usize, count: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    while pos < bytes.len() {
        if bytes[pos] == b'`' {
            let mut n = 0;
            while pos + n < bytes.len() && bytes[pos + n] == b'`' {
                n += 1;
            }
            if n == count {
                return Some(pos);
            }
            pos += n;
        } else {
            pos += 1;
        }
    }
    None
}

fn find_closing_bracket(line: &str, mut pos: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut depth = 1usize;
    while pos < bytes.len() {
        match bytes[pos] {
            b'\\' => pos += 2,
            b'[' => {
                depth += 1;
                pos += 1;
            }
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(pos);
                }
                pos += 1;
            }
            _ => pos += 1,
        }
    }
    None
}

fn parse_link_target(line: &str, start: usize) -> Option<(&str, usize)> {
    let bytes = line.as_bytes();
    if bytes.get(start) == Some(&b'<')
        && let Some(rel_gt) = line[start + 1..].find('>')
    {
        let gt = start + 1 + rel_gt;
        if bytes.get(gt + 1) == Some(&b')') {
            return Some((&line[start + 1..gt], gt + 1));
        }
    }
    let mut pos = start;
    let mut depth = 1usize;
    while pos < bytes.len() {
        match bytes[pos] {
            b'\\' => pos += 2,
            b'(' => {
                depth += 1;
                pos += 1;
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    let raw = line[start..pos].trim();
                    let path_only = raw.split_once(" \"").map_or(raw, |(u, _)| u.trim());
                    return Some((path_only, pos));
                }
                pos += 1;
            }
            _ => pos += 1,
        }
    }
    None
}

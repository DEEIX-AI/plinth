//! 粘贴 Markdown 中的网络图片本地化下载与链接改写。

use std::path::{Path, PathBuf};

use plinth_editor::paste;

#[derive(Clone, Copy)]
pub(super) struct Destination<'a> {
    pub folder: &'a Path,
    pub owner: Option<&'a Path>,
    pub boundary: Option<&'a Path>,
    pub name: Option<&'a str>,
}

/// 将 Markdown 文本中引用的 `http(s)://` 网络图片拉取并保存到 `folder`，按 `style` 与 `escape_url` 改写本地链接。
///
/// 跳过代码块与行内代码；单个 URL 下载失败时保留原链接；同一 URL 在一次粘贴内复用同一本地副本。
pub(super) fn localize_remote_markdown_with_options(
    text: &str,
    doc_dir: &Path,
    root: Option<&Path>,
    folder: Destination<'_>,
    style: plinth_config::ImagePathStyle,
    escape_url: bool,
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
) -> (String, Vec<PathBuf>) {
    let mut cached: std::collections::HashMap<String, PathBuf> = std::collections::HashMap::new();
    let mut created = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut fence: Option<(char, usize)> = None;

    for line in text.split_inclusive('\n') {
        let (body, ending) = if let Some(b) = line.strip_suffix("\r\n") {
            (b, "\r\n")
        } else if let Some(b) = line.strip_suffix('\n') {
            (b, "\n")
        } else {
            (line, "")
        };

        if let Some((fc, flen)) = fence {
            out.push_str(line);
            if is_closing_fence_line(body, fc, flen) {
                fence = None;
            }
            continue;
        }
        if let Some((fc, flen)) = opening_fence_line(body) {
            fence = Some((fc, flen));
            out.push_str(line);
            continue;
        }

        let rewritten = localize_line_outside_code(
            body,
            doc_dir,
            root,
            folder,
            style,
            escape_url,
            fetch,
            &mut cached,
            &mut created,
        );
        out.push_str(&rewritten);
        out.push_str(ending);
    }

    (out, created)
}

fn opening_fence_line(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let ch = trimmed.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    if count < 3 {
        return None;
    }
    let rest = &trimmed[count * ch.len_utf8()..];
    if ch == '`' && rest.contains('`') {
        return None;
    }
    Some((ch, count))
}

fn is_closing_fence_line(line: &str, ch: char, min_len: usize) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    count >= min_len && trimmed[count * ch.len_utf8()..].trim().is_empty()
}

#[allow(clippy::too_many_arguments)]
fn localize_line_outside_code(
    line: &str,
    doc_dir: &Path,
    root: Option<&Path>,
    folder: Destination<'_>,
    style: plinth_config::ImagePathStyle,
    escape_url: bool,
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    cached: &mut std::collections::HashMap<String, PathBuf>,
    created: &mut Vec<PathBuf>,
) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    let mut plain_start = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            let tick_len = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            let search_from = i + tick_len;
            if let Some(close_rel) = find_closing_ticks(&bytes[search_from..], tick_len) {
                out.push_str(&localize_plain_images(
                    &line[plain_start..i],
                    doc_dir,
                    root,
                    folder,
                    style,
                    escape_url,
                    fetch,
                    cached,
                    created,
                ));
                let code_end = search_from + close_rel + tick_len;
                out.push_str(&line[i..code_end]);
                i = code_end;
                plain_start = code_end;
                continue;
            }
            i += tick_len;
            continue;
        }
        i += 1;
    }

    if plain_start < line.len() {
        out.push_str(&localize_plain_images(
            &line[plain_start..],
            doc_dir,
            root,
            folder,
            style,
            escape_url,
            fetch,
            cached,
            created,
        ));
    }

    out
}

fn find_closing_ticks(bytes: &[u8], tick_len: usize) -> Option<usize> {
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            let run = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            if run == tick_len {
                return Some(i);
            }
            i += run;
        } else {
            i += 1;
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn localize_plain_images(
    text: &str,
    doc_dir: &Path,
    root: Option<&Path>,
    folder: Destination<'_>,
    style: plinth_config::ImagePathStyle,
    escape_url: bool,
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    cached: &mut std::collections::HashMap<String, PathBuf>,
    created: &mut Vec<PathBuf>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let bytes = text.as_bytes();

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next_len = text[i + 1..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&text[i..i + 1 + next_len]);
            i += 1 + next_len;
            continue;
        }
        if bytes[i..].starts_with(b"![")
            && let Some((alt_end, paren_end)) = parse_image_link(&text[i + 1..])
        {
            let full_end = i + 1 + paren_end;
            let alt = &text[i..=i + 1 + alt_end];
            let inside = &text[i + 1 + alt_end + 2..full_end];
            if let Some(updated_inside) = rewrite_remote_image_dest(
                inside, doc_dir, root, folder, style, escape_url, fetch, cached, created,
            ) {
                out.push_str(alt);
                out.push('(');
                out.push_str(&updated_inside);
                out.push(')');
            } else {
                out.push_str(&text[i..=full_end]);
            }
            i = full_end + 1;
            continue;
        }
        let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }

    out
}

fn parse_image_link(s: &str) -> Option<(usize, usize)> {
    let bytes = s.as_bytes();
    if bytes.first().copied() != Some(b'[') {
        return None;
    }
    let mut i = 1usize;
    let mut bracket_depth = 1usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        match bytes[i] {
            b'[' => bracket_depth += 1,
            b']' => {
                bracket_depth -= 1;
                if bracket_depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if bracket_depth != 0 || i + 1 >= bytes.len() || bytes[i + 1] != b'(' {
        return None;
    }
    let alt_end = i;
    let mut j = i + 2;
    let mut paren_depth = 1usize;
    while j < bytes.len() {
        if bytes[j] == b'\\' {
            j += 2;
            continue;
        }
        match bytes[j] {
            b'(' => paren_depth += 1,
            b')' => {
                paren_depth -= 1;
                if paren_depth == 0 {
                    return Some((alt_end, j));
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn rewrite_remote_image_dest(
    inside_paren: &str,
    doc_dir: &Path,
    root: Option<&Path>,
    folder: Destination<'_>,
    style: plinth_config::ImagePathStyle,
    escape_url: bool,
    fetch: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    cached: &mut std::collections::HashMap<String, PathBuf>,
    created: &mut Vec<PathBuf>,
) -> Option<String> {
    let lead_ws_len = inside_paren.len() - inside_paren.trim_start().len();
    let trimmed = &inside_paren[lead_ws_len..];
    if trimmed.is_empty() {
        return None;
    }
    let lead_ws = &inside_paren[..lead_ws_len];

    let (raw_url, rest_suffix) = if let Some(after_lt) = trimmed.strip_prefix('<') {
        let end = after_lt.find('>')?;
        (&after_lt[..end], &after_lt[end + 1..])
    } else {
        let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
        (&trimmed[..end], &trimmed[end..])
    };

    let normalized_url = normalize_http_scheme(raw_url)?;

    let saved = if let Some(existing) = cached.get(&normalized_url) {
        existing.clone()
    } else {
        let bytes = fetch(&normalized_url).ok()?;
        let mut filename = inferred_remote_image_name(&normalized_url, &bytes);
        if let Some(name) = folder.name
            && let Some((_, extension)) = filename.rsplit_once('.')
        {
            filename = format!("{name}.{extension}");
        }
        // Download first. Recheck the destination after the network wait and under its lock.
        let _lock =
            crate::app::workspace::note_io::acquire_workspace_write_lock(folder.owner).ok()?;
        if folder
            .boundary
            .is_some_and(|base| !super::image_folder_inside(base, folder.folder))
        {
            return None;
        }
        let path = paste::save_image(folder.folder, &filename, &bytes).ok()?;
        cached.insert(normalized_url, path.clone());
        created.push(path.clone());
        path
    };

    let target = paste::format_link_target_escaped(Some(doc_dir), root, &saved, style, escape_url);
    Some(format!("{lead_ws}{target}{rest_suffix}"))
}

const MAX_REMOTE_IMAGE_STEM_BYTES: usize = 64;

fn normalize_http_scheme(url: &str) -> Option<String> {
    if url
        .get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case("http://"))
    {
        Some(format!("http://{}", &url[7..]))
    } else if url
        .get(..8)
        .is_some_and(|head| head.eq_ignore_ascii_case("https://"))
    {
        Some(format!("https://{}", &url[8..]))
    } else {
        None
    }
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut hash = 0x811c_9dc5u32;
    for &b in bytes {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    &s[..end]
}

fn inferred_remote_image_name(url: &str, bytes: &[u8]) -> String {
    let no_frag = url.split('#').next().unwrap_or(url);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    let last_seg = no_query.rsplit('/').next().unwrap_or("");
    let raw_stem = Path::new(last_seg)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let stem: String = raw_stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = stem.trim_matches('-');
    let stem = if trimmed.is_empty() {
        "remote-image".to_owned()
    } else if trimmed.len() > MAX_REMOTE_IMAGE_STEM_BYTES {
        let prefix =
            truncate_utf8_bytes(trimmed, MAX_REMOTE_IMAGE_STEM_BYTES).trim_end_matches('-');
        let prefix = if prefix.is_empty() {
            "remote-image"
        } else {
            prefix
        };
        format!("{prefix}-{:08x}", fnv1a_32(url.as_bytes()))
    } else {
        trimmed.to_owned()
    };

    let url_ext = Path::new(last_seg)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .filter(|ext| {
            matches!(
                ext.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif"
            )
        });
    let ext = url_ext.unwrap_or_else(|| sniff_image_ext(bytes).to_owned());
    format!("{stem}.{ext}")
}

fn sniff_image_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "gif"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        let head = std::str::from_utf8(&bytes[..bytes.len().min(256)])
            .unwrap_or("")
            .to_ascii_lowercase();
        if head.contains("<svg") { "svg" } else { "png" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloaded_images_follow_explicit_names_preserve_extensions_and_never_overwrite() {
        let root =
            std::env::temp_dir().join(format!("plinth-localize-named-{}", std::process::id()));
        let docs = root.join("notes");
        let folder = root.join("attachments/images");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("shot.jpg"), b"keep").unwrap();
        let (text, created) = localize_remote_markdown_with_options(
            "![alt](https://example.com/source.jpg) ![](https://example.com/b.png)",
            &docs,
            Some(&root),
            Destination {
                folder: &folder,
                owner: Some(&root),
                boundary: Some(&root),
                name: Some("shot"),
            },
            plinth_config::ImagePathStyle::Relative,
            false,
            &|_| Ok(b"data".to_vec()),
        );
        assert_eq!(
            text,
            "![alt](../attachments/images/shot-1.jpg) ![](../attachments/images/shot.png)"
        );
        assert_eq!(
            created,
            [folder.join("shot-1.jpg"), folder.join("shot.png")]
        );
        assert_eq!(std::fs::read(folder.join("shot.jpg")).unwrap(), b"keep");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn localize_remote_markdown_downloads_dedups_and_respects_path_style_and_code() {
        let dir =
            std::env::temp_dir().join(format!("plinth-localize-remote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("ws");
        let docs = root.join("notes");
        let assets = docs.join("assets");
        std::fs::create_dir_all(&docs).unwrap();

        let calls = std::cell::Cell::new(0usize);
        let fetcher = |url: &str| -> Result<Vec<u8>, String> {
            calls.set(calls.get() + 1);
            if url.contains("missing") {
                return Err("404".to_owned());
            }
            if url.contains("photo") {
                return Ok(vec![0xff, 0xd8, 0xff, 0xe0]);
            }
            Ok(b"\x89PNG\r\n\x1a\npng-data".to_vec())
        };

        let input = concat!(
            "![图一](https://cdn.example.com/images/hero.png \"封面\")\n",
            "![图二](https://cdn.example.com/images/hero.png)\n",
            "![写真](https://cdn.example.com/photo?size=2x)\n",
            "![失效](https://cdn.example.com/missing.png)\n",
            "`![行内](https://cdn.example.com/ignored.png)`\n",
            "```markdown\n![代码](https://cdn.example.com/ignored.png)\n```\n",
        );

        let (rewritten, created) = localize_remote_markdown_with_options(
            input,
            &docs,
            Some(&root),
            Destination {
                folder: &assets,
                owner: Some(&root),
                boundary: Some(&root),
                name: None,
            },
            plinth_config::ImagePathStyle::DotSlash,
            false,
            &fetcher,
        );

        // missing 失败，hero 只请求一次，photo 探测为 jpg：共 2 个创建文件、3 次拉取
        assert_eq!(calls.get(), 3);
        assert_eq!(created.len(), 2);
        assert!(
            rewritten.contains("![图一](./assets/hero.png \"封面\")"),
            "{rewritten}"
        );
        assert!(
            rewritten.contains("![图二](./assets/hero.png)"),
            "{rewritten}"
        );
        assert!(
            rewritten.contains("![写真](./assets/photo.jpg)"),
            "{rewritten}"
        );
        assert!(
            rewritten.contains("![失效](https://cdn.example.com/missing.png)"),
            "{rewritten}"
        );
        assert!(rewritten.contains("`![行内](https://cdn.example.com/ignored.png)`"));
        assert!(
            rewritten.contains("```markdown\n![代码](https://cdn.example.com/ignored.png)\n```")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn localize_remote_markdown_matches_uppercase_scheme_and_truncates_long_names() {
        let dir = std::env::temp_dir().join(format!(
            "plinth-localize-remote-long-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("ws");
        let docs = root.join("notes");
        let assets = docs.join("assets");
        std::fs::create_dir_all(&docs).unwrap();

        let long_a = format!("HTTPS://cdn.example.com/images/{}a.png", "x".repeat(260));
        let long_a_lower = format!("https://cdn.example.com/images/{}a.png", "x".repeat(260));
        let long_b = format!("HTTP://cdn.example.com/images/{}b.png", "x".repeat(260));
        let cjk_long = format!("https://cdn.example.com/{}.png", "封面图".repeat(40));
        let input =
            format!("![A]({long_a})\n![A2]({long_a_lower})\n![B]({long_b})\n![C]({cjk_long})\n");

        let calls = std::cell::Cell::new(0usize);
        let fetcher = |url: &str| -> Result<Vec<u8>, String> {
            assert!(
                url.starts_with("http://") || url.starts_with("https://"),
                "scheme should be normalized to lowercase: {url}"
            );
            calls.set(calls.get() + 1);
            Ok(b"\x89PNG\r\n\x1a\npng-data".to_vec())
        };
        let (rewritten, created) = localize_remote_markdown_with_options(
            &input,
            &docs,
            Some(&root),
            Destination {
                folder: &assets,
                owner: Some(&root),
                boundary: Some(&root),
                name: None,
            },
            plinth_config::ImagePathStyle::Relative,
            false,
            &fetcher,
        );

        assert_eq!(
            calls.get(),
            3,
            "HTTPS and https variants should deduplicate"
        );
        assert_eq!(created.len(), 3, "rewritten={rewritten}");
        for path in &created {
            let name = path.file_name().unwrap().to_str().unwrap();
            assert!(
                name.len() <= MAX_REMOTE_IMAGE_STEM_BYTES + 16,
                "filename too long ({}): {name}",
                name.len()
            );
            assert!(name.ends_with(".png"), "unexpected ext: {name}");
        }
        assert_ne!(created[0], created[1]);
        assert!(!rewritten.contains("HTTPS://") && !rewritten.contains("HTTP://"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

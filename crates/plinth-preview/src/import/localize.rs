//! 外链图片本地化与围栏代码块感知的 Markdown 行内链接扫描辅助。

use super::Notice;
use std::collections::{HashMap, HashSet};

use crate::convert::destination;

use super::{ImageFetcher, ImportPlan, relative_posix_path, unique_rel_path};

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
    let mut failed_urls = HashSet::new();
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
            if failed_urls.contains(url) {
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
                    failed_urls.insert(url.to_owned());
                    plan.warnings.push(Notice::RemoteSize.at(doc_rel.clone()));
                    None
                }
                Err(_) => {
                    failed_urls.insert(url.to_owned());
                    plan.warnings.push(Notice::RemoteError.at(doc_rel.clone()));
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
        plan.origins.insert(asset_rel.clone(), old_rel.into());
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
    plan.origins.insert(doc_rel.clone(), old_rel.into());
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
            if is_image {
                // An unchanged image is not a second, ordinary link starting at '['.
                out.push_str(&line[i..=paren_end]);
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

/// 校验外链图片 URL 是否为安全的公网 `http(s)` 目标，阻止常见的 SSRF 内网/回环/元数据地址。
///
/// # Errors
/// 协议不是 `http`/`https`、包含空白或 `@` 凭据区、主机名属于保留本地域名，或 IP 为回环/私网/链路本地/保留段时返回错误。
pub fn validate_remote_image_url(url: &str) -> Result<(), String> {
    remote_image_endpoint(url).map(|_| ())
}

/// Parse a remote image URL and reject unsafe hosts before DNS lookup.
///
/// # Errors
/// Returns an error for unsupported URLs, local names and non-public IP literals.
pub fn remote_image_endpoint(url: &str) -> Result<(String, u16), String> {
    let (host, port) = parse_http_host_port(url)?;
    validate_host(&host)?;
    Ok((host, port))
}

/// 在 [`validate_remote_image_url`] 的基础上检查 DNS 解析结果，阻止域名解析到内网或保留 IP。
///
/// 当本机 DNS 解析自身失败时不阻断（兼容仅由外部代理完成解析的网络环境）。
///
/// # Errors
/// URL 校验不通过，或域名解析到任意回环/私网/链路本地/非公网保留 IP 时返回错误。
pub fn validate_remote_image_url_with_dns(url: &str) -> Result<(), String> {
    let (host, port) = remote_image_endpoint(url)?;

    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::net::ToSocketAddrs;

        let addr_str = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        if let Ok(addrs) = addr_str.to_socket_addrs() {
            for socket in addrs {
                if !is_public_ip(socket.ip()) {
                    return Err(format!(
                        "Blocked remote image resolving to non-public address ({})",
                        socket.ip()
                    ));
                }
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (host, port);

    Ok(())
}

fn parse_http_host_port(url: &str) -> Result<(String, u16), String> {
    if url.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err(
            "Remote image URL contains invalid control characters or whitespace".to_owned(),
        );
    }
    let (default_port, rest) = if let Some(rest) = strip_prefix_ignore_ascii_case(url, "https://") {
        (443u16, rest)
    } else if let Some(rest) = strip_prefix_ignore_ascii_case(url, "http://") {
        (80u16, rest)
    } else {
        return Err("Only http/https image URLs are allowed".to_owned());
    };

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('\\') || authority.contains('@') {
        return Err("Remote image URL has an invalid or disallowed authority".to_owned());
    }

    let (raw_host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some(close) = after_open.find(']') else {
            return Err("Invalid IPv6 host in remote image URL".to_owned());
        };
        let host = &after_open[..close];
        let suffix = &after_open[close + 1..];
        let port = if suffix.is_empty() {
            default_port
        } else if let Some(port_str) = suffix.strip_prefix(':') {
            parse_port(port_str)?
        } else {
            return Err("Invalid port suffix in remote image URL".to_owned());
        };
        (host, port)
    } else if let Some((h, port_str)) = authority.split_once(':') {
        if port_str.contains(':') {
            return Err("Unbracketed IPv6 literal in remote image URL".to_owned());
        }
        (h, parse_port(port_str)?)
    } else {
        (authority, default_port)
    };

    let host = raw_host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Err("Empty host in remote image URL".to_owned());
    }
    Ok((host, port))
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

fn parse_port(port_str: &str) -> Result<u16, String> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Invalid port in remote image URL".to_owned());
    }
    let port: u16 = port_str
        .parse()
        .map_err(|_| "Port out of range in remote image URL".to_owned())?;
    if port == 0 {
        return Err("Port 0 is not allowed in remote image URL".to_owned());
    }
    Ok(port)
}

fn validate_host(host: &str) -> Result<(), String> {
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host.ends_with(".home.arpa")
    {
        return Err(format!(
            "Blocked local or internal remote image host: {host}"
        ));
    }

    if let Some((ip_part, zone)) = host.split_once('%')
        && (zone.is_empty() || ip_part.parse::<std::net::Ipv6Addr>().is_ok())
    {
        return Err(format!("Blocked scoped IPv6 remote image host: {host}"));
    }

    if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
        if !is_public_ipv6(ip) {
            return Err(format!("Blocked non-public IPv6 remote image host: {ip}"));
        }
        return Ok(());
    }

    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        if !is_public_ipv4(ip) {
            return Err(format!("Blocked non-public IPv4 remote image host: {ip}"));
        }
        return Ok(());
    }

    if looks_like_numeric_ipv4(host) {
        let Some(ip) = parse_legacy_ipv4(host) else {
            return Err(format!(
                "Blocked malformed numeric remote image host: {host}"
            ));
        };
        if !is_public_ipv4(ip) {
            return Err(format!(
                "Blocked non-public numeric remote image host: {ip}"
            ));
        }
    }

    Ok(())
}

fn looks_like_numeric_ipv4(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return false;
    }
    parts.iter().all(|part| parse_ip_component(part).is_some())
}

fn parse_legacy_ipv4(host: &str) -> Option<std::net::Ipv4Addr> {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let vals: Vec<u32> = parts
        .iter()
        .map(|p| parse_ip_component(p))
        .collect::<Option<_>>()?;
    let addr = match vals.as_slice() {
        [a] => *a,
        [a, b] => {
            if *a > 0xff || *b > 0x00ff_ffff {
                return None;
            }
            (*a << 24) | *b
        }
        [a, b, c] => {
            if *a > 0xff || *b > 0xff || *c > 0xffff {
                return None;
            }
            (*a << 24) | (*b << 16) | *c
        }
        [a, b, c, d] => {
            if *a > 0xff || *b > 0xff || *c > 0xff || *d > 0xff {
                return None;
            }
            (*a << 24) | (*b << 16) | (*c << 8) | *d
        }
        _ => return None,
    };
    Some(std::net::Ipv4Addr::from(addr))
}

fn parse_ip_component(part: &str) -> Option<u32> {
    if part.is_empty() {
        return None;
    }
    if let Some(hex) = part.strip_prefix("0x") {
        if hex.is_empty() {
            return None;
        }
        u32::from_str_radix(hex, 16).ok()
    } else if part.starts_with('0') && part.len() > 1 {
        u32::from_str_radix(&part[1..], 8).ok()
    } else {
        part.parse::<u32>().ok()
    }
}

/// Whether an address is publicly routable under the remote resource policy.
pub fn is_public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_public_ipv4(v4),
        std::net::IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn is_public_ipv4(ip: std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    let shared_cgnat = o[0] == 100 && (o[1] & 0xc0) == 64; // 100.64.0.0/10
    let ietf_protocol = o[0] == 192 && o[1] == 0 && o[2] == 0; // 192.0.0.0/24
    let test_net_1 = o[0] == 192 && o[1] == 0 && o[2] == 2; // 192.0.2.0/24
    let benchmark = o[0] == 198 && (o[1] & 0xfe) == 18; // 198.18.0.0/15
    let test_net_2 = o[0] == 198 && o[1] == 51 && o[2] == 100; // 198.51.100.0/24
    let test_net_3 = o[0] == 203 && o[1] == 0 && o[2] == 113; // 203.0.113.0/24
    let future_reserved = o[0] >= 240; // 240.0.0.0/4 & broadcast

    o[0] != 0
        && !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_broadcast()
        && !ip.is_unspecified()
        && !ip.is_multicast()
        && !shared_cgnat
        && !ietf_protocol
        && !test_net_1
        && !benchmark
        && !test_net_2
        && !test_net_3
        && !future_reserved
}

fn is_public_ipv6(ip: std::net::Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_ipv4(v4);
    }
    let s = ip.segments();
    // Deprecated IPv4-compatible IPv6 (::w.x.y.z)
    if s[0..6] == [0; 6] {
        let v4 =
            std::net::Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
        return is_public_ipv4(v4);
    }
    // 6to4 (2002::/16)
    if s[0] == 0x2002 {
        let v4 =
            std::net::Ipv4Addr::new((s[1] >> 8) as u8, s[1] as u8, (s[2] >> 8) as u8, s[2] as u8);
        return is_public_ipv4(v4);
    }
    // NAT64 well-known prefix (64:ff9b::/96)
    if s[0..6] == [0x0064, 0xff9b, 0, 0, 0, 0] {
        let v4 =
            std::net::Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
        return is_public_ipv4(v4);
    }
    let ula = (s[0] & 0xfe00) == 0xfc00; // fc00::/7
    let link_local = (s[0] & 0xffc0) == 0xfe80; // fe80::/10
    let site_local = (s[0] & 0xffc0) == 0xfec0; // fec0::/10
    let doc = s[0] == 0x2001 && s[1] == 0x0db8; // 2001:db8::/32
    !ula && !link_local && !site_local && !doc
}

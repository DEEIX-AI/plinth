//! 跨文档复制粘贴时按目标文档所在目录重算相对链接与图片路径（并在配置独立附件目录时拷贝图片）。

use std::path::{Component, Path, PathBuf};

use super::{Copying, Naming, copy_one, escape_link_path, inside, is_markdown_image, same};

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    out.components().next_back(),
                    None | Some(Component::ParentDir | Component::RootDir | Component::Prefix(_))
                ) {
                    out.pop();
                } else if !out.has_root() {
                    out.push(comp);
                }
            }
            _ => out.push(comp),
        }
    }
    out
}

fn canonical_dir(dir: &Path) -> PathBuf {
    plinth_config::files::canonicalize(dir).unwrap_or_else(|_| normalize_lexical(dir))
}

fn relative_posix(from_dir: &Path, to_path: &Path) -> Option<String> {
    let from = canonical_dir(from_dir);
    let to = plinth_config::files::canonicalize(to_path).unwrap_or_else(|_| {
        if let Some(parent) = to_path.parent()
            && let Some(name) = to_path.file_name()
        {
            return canonical_dir(parent).join(name);
        }
        normalize_lexical(to_path)
    });
    let from_comps: Vec<_> = from.components().collect();
    let to_comps: Vec<_> = to.components().collect();
    let common = from_comps
        .iter()
        .zip(&to_comps)
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return None;
    }
    let mut parts = Vec::new();
    for _ in common..from_comps.len() {
        parts.push("..".to_owned());
    }
    for comp in &to_comps[common..] {
        if let Component::Normal(s) = comp {
            parts.push(s.to_string_lossy().into_owned());
        }
    }
    if parts.is_empty() {
        Some(".".to_owned())
    } else {
        Some(parts.join("/"))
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

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_owned())
}

fn has_url_scheme_or_non_relative(dest: &str) -> bool {
    let trimmed = dest.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('/') {
        return true;
    }
    let before = trimmed.split(['/', '?', '#']).next().unwrap_or_default();
    if let Some((scheme, _)) = before.split_once(':')
        && !scheme.is_empty()
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return true;
    }
    Path::new(trimmed).is_absolute()
}

struct RewriteCtx<'a> {
    src_dir: &'a Path,
    dst_dir: &'a Path,
    dst_image_folder: Option<&'a Path>,
    copy_images_to_folder: bool,
    root: Option<&'a Path>,
    created: Vec<PathBuf>,
}

impl RewriteCtx<'_> {
    fn rewrite_destination(&mut self, raw_dest: &str, is_image_ctx: bool) -> Option<String> {
        let mut dest = raw_dest.trim();
        let mut had_brackets = false;
        if dest.starts_with('<') && dest.ends_with('>') && dest.len() >= 2 {
            dest = &dest[1..dest.len() - 1];
            had_brackets = true;
        }
        let _ = had_brackets;
        if has_url_scheme_or_non_relative(dest) {
            return None;
        }
        let split_at = dest.find(['#', '?']).unwrap_or(dest.len());
        let (path_part, suffix) = (&dest[..split_at], &dest[split_at..]);
        if path_part.is_empty() {
            return None;
        }
        let decoded = percent_decode(path_part);
        let src_base = canonical_dir(self.src_dir);
        let resolved = normalize_lexical(&src_base.join(&decoded));

        let treat_as_image = is_image_ctx || is_markdown_image(&resolved);
        let should_copy = is_image_ctx
            && treat_as_image
            && (self.copy_images_to_folder || self.root.is_some_and(|r| !inside(&resolved, r)))
            && self
                .dst_image_folder
                .is_some_and(|folder| !inside(&resolved, folder))
            && plinth_backend::fs::is_file(&resolved);

        let target_path = if should_copy
            && let Some(folder) = self.dst_image_folder
            && plinth_backend::fs::create_dir_all(folder).is_ok()
            && let Ok(copied) = copy_one(&resolved, folder, Naming::Numbered, &Copying::default())
        {
            self.created.push(copied.clone());
            copied
        } else {
            if same(self.src_dir, self.dst_dir) {
                return None;
            }
            resolved
        };

        let rel = relative_posix(self.dst_dir, &target_path)?;
        Some(format!("{rel}{suffix}"))
    }
}

fn fence_marker(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    (count >= 3).then_some((first, count))
}

fn find_inline_code_end(s: &str, open_ticks: usize) -> Option<usize> {
    let mut i = open_ticks;
    while i < s.len() {
        let rest = &s[i..];
        if rest.starts_with('`') {
            let run = rest.bytes().take_while(|&b| b == b'`').count();
            if run == open_ticks {
                return Some(i + run);
            }
            i += run;
        } else {
            let ch = rest.chars().next()?;
            i += ch.len_utf8();
        }
    }
    None
}

fn find_closing_bracket(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn parse_link_parens(s: &str, open_paren: usize) -> Option<(usize, &str, &str)> {
    let inner = &s[open_paren + 1..];
    let bytes = inner.as_bytes();
    let trimmed_start = inner.len() - inner.trim_start().len();
    if trimmed_start >= bytes.len() {
        return None;
    }
    let (dest_slice, after_dest) = if bytes[trimmed_start] == b'<' {
        let mut i = trimmed_start + 1;
        while i < bytes.len() {
            if bytes[i] == b'\\' {
                i += 2;
            } else if bytes[i] == b'>' {
                break;
            } else {
                i += 1;
            }
        }
        if i >= bytes.len() || bytes[i] != b'>' {
            return None;
        }
        (&inner[trimmed_start..=i], i + 1)
    } else {
        let mut i = trimmed_start;
        let mut paren_depth = 0usize;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'(' => {
                    paren_depth += 1;
                    i += 1;
                }
                b')' => {
                    if paren_depth == 0 {
                        break;
                    }
                    paren_depth -= 1;
                    i += 1;
                }
                b if b.is_ascii_whitespace() => break,
                _ => i += 1,
            }
        }
        (&inner[trimmed_start..i], i)
    };
    let mut j = after_dest;
    let mut paren_depth = 0usize;
    let mut quote: Option<u8> = None;
    while j < bytes.len() {
        let b = bytes[j];
        if let Some(q) = quote {
            if b == b'\\' {
                j += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            j += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => paren_depth += 1,
            b')' => {
                if paren_depth == 0 {
                    let tail = &inner[after_dest..j];
                    return Some((open_paren + 1 + j + 1, dest_slice, tail));
                }
                paren_depth -= 1;
            }
            _ => {}
        }
        j += 1;
    }
    None
}

fn rewrite_html_tag(
    tag: &str,
    attr_name: &str,
    is_image: bool,
    ctx: &mut RewriteCtx<'_>,
) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    for quote in ['"', '\''] {
        let needle = format!("{attr_name}={quote}");
        if let Some(pos) = lower.find(&needle) {
            let start = pos + needle.len();
            if let Some(rel_end) = tag[start..].find(quote) {
                let raw_val = &tag[start..start + rel_end];
                if let Some(new_val) = ctx.rewrite_destination(raw_val, is_image) {
                    let encoded = new_val.replace(' ', "%20");
                    return Some(format!(
                        "{}{}{}",
                        &tag[..start],
                        encoded,
                        &tag[start + rel_end..]
                    ));
                }
            }
        }
    }
    None
}

fn rewrite_ref_definition(line: &str, ctx: &mut RewriteCtx<'_>) -> Option<String> {
    let indent = line.bytes().take_while(|&b| b == b' ').count();
    if indent > 3 || !line[indent..].starts_with('[') {
        return None;
    }
    let close_bracket = find_closing_bracket(line, indent)?;
    let after = &line[close_bracket + 1..];
    let rest = after.strip_prefix(':')?;
    let ws = rest.len() - rest.trim_start().len();
    if ws == 0 {
        return None;
    }
    let body = &rest[ws..];
    let dest_len = if body.starts_with('<') {
        body.find('>').map(|end| end + 1)?
    } else {
        body.find(char::is_whitespace).unwrap_or(body.len())
    };
    if dest_len == 0 {
        return None;
    }
    let raw_dest = &body[..dest_len];
    let new_dest = ctx.rewrite_destination(raw_dest, false)?;
    let formatted = escape_link_path(&new_dest);
    let prefix_len = line.len() - body.len();
    Some(format!(
        "{}{formatted}{}",
        &line[..prefix_len],
        &body[dest_len..]
    ))
}

fn rewrite_line(line: &str, ctx: &mut RewriteCtx<'_>) -> String {
    if let Some(rewritten_def) = rewrite_ref_definition(line, ctx) {
        return rewritten_def;
    }
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        if rest.starts_with('`') {
            let run = rest.bytes().take_while(|&b| b == b'`').count();
            if let Some(end) = find_inline_code_end(rest, run) {
                out.push_str(&rest[..end]);
                i += end;
                continue;
            }
            out.push_str(rest);
            break;
        }
        if rest.starts_with('\\') && rest.len() >= 2 {
            let next_ch = rest[1..].chars().next().map_or(0, char::len_utf8);
            out.push_str(&rest[..1 + next_ch]);
            i += 1 + next_ch;
            continue;
        }
        let is_image = rest.starts_with("![");
        let bracket_at = if is_image { i + 1 } else { i };
        if (is_image || rest.starts_with('['))
            && let Some(close_br) = find_closing_bracket(line, bracket_at)
            && line[close_br + 1..].starts_with('(')
            && let Some((after_link, raw_dest, tail)) = parse_link_parens(line, close_br + 1)
            && let Some(new_dest) = ctx.rewrite_destination(raw_dest, is_image)
        {
            out.push_str(&line[i..=close_br]);
            out.push('(');
            out.push_str(&escape_link_path(&new_dest));
            out.push_str(tail);
            out.push(')');
            i = after_link;
            continue;
        }
        let html_kind = if rest
            .as_bytes()
            .get(..4)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"<img"))
            && rest
                .as_bytes()
                .get(4)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            Some(true)
        } else if rest
            .as_bytes()
            .get(..2)
            .is_some_and(|b| b.eq_ignore_ascii_case(b"<a"))
            && rest
                .as_bytes()
                .get(2)
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
        {
            Some(false)
        } else {
            None
        };
        if let Some(is_img) = html_kind
            && let Some(gt) = rest.find('>')
        {
            let tag = &rest[..=gt];
            let rewritten = if is_img {
                rewrite_html_tag(tag, "src", true, ctx)
            } else {
                rewrite_html_tag(tag, "href", false, ctx)
            };
            if let Some(updated_tag) = rewritten {
                out.push_str(&updated_tag);
                i += gt + 1;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// 将从 `src_doc` 复制的 Markdown 片段按目标文档 `dst_doc` 的目录重算相对链接与图片路径；
/// 当启用了按文档分目录存放图片或源图在工作区外时拷贝图片到 `dst_image_folder` 并返回新建文件列表。
pub fn rewrite_cross_doc_markdown(
    text: &str,
    src_doc: &Path,
    dst_doc: &Path,
    dst_image_folder: Option<&Path>,
    copy_images_to_folder: bool,
    root: Option<&Path>,
) -> (String, Vec<PathBuf>) {
    let (Some(src_dir), Some(dst_dir)) = (src_doc.parent(), dst_doc.parent()) else {
        return (text.to_owned(), Vec::new());
    };
    if same(src_doc, dst_doc) || (same(src_dir, dst_dir) && !copy_images_to_folder) {
        return (text.to_owned(), Vec::new());
    }

    let mut ctx = RewriteCtx {
        src_dir,
        dst_dir,
        dst_image_folder,
        copy_images_to_folder,
        root,
        created: Vec::new(),
    };
    let mut out = String::with_capacity(text.len());
    let mut in_fence: Option<(char, usize)> = None;

    for segment in text.split_inclusive('\n') {
        let (line, nl) = if let Some(s) = segment.strip_suffix("\r\n") {
            (s, "\r\n")
        } else if let Some(s) = segment.strip_suffix('\n') {
            (s, "\n")
        } else {
            (segment, "")
        };
        let trimmed = line.trim_start();
        if let Some((fc, fcount)) = fence_marker(trimmed) {
            match in_fence {
                None => in_fence = Some((fc, fcount)),
                Some((open_c, open_n))
                    if fc == open_c
                        && fcount >= open_n
                        && trimmed[fcount * fc.len_utf8()..].trim().is_empty() =>
                {
                    in_fence = None;
                }
                _ => {}
            }
            out.push_str(line);
            out.push_str(nl);
            continue;
        }
        if in_fence.is_some() {
            out.push_str(line);
            out.push_str(nl);
            continue;
        }
        out.push_str(&rewrite_line(line, &mut ctx));
        out.push_str(nl);
    }

    (out, ctx.created)
}

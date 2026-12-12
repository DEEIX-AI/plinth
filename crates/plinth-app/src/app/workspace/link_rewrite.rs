//! 工作区文件重命名后的双链/Markdown 相对链接改写，以及工作区 `.trash/` 回收站移动逻辑。

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_i18n::t;

use super::super::*;

const TRASH_DIR_NAME: &str = ".trash";

/// 待应用的工作区链接改写计划。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRewritePlan {
    pub(crate) old_path: PathBuf,
    pub(crate) new_path: PathBuf,
    pub(crate) edits: Vec<LinkRewriteFile>,
}

/// 单个文档中的链路改写结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LinkRewriteFile {
    pub(crate) path: PathBuf,
    pub(crate) next_text: String,
    pub(crate) replacements: usize,
}

#[derive(Debug, Clone)]
struct RenamedNotePair {
    old_abs: PathBuf,
    new_abs: PathBuf,
    old_rel: Option<String>,
    new_rel: Option<String>,
    old_rel_stem: Option<String>,
    new_rel_stem: Option<String>,
    old_name: String,
    new_name: String,
    old_stem: String,
    new_stem: String,
    old_ext: String,
    new_ext: String,
}

impl RenamedNotePair {
    fn new(old_abs: PathBuf, new_abs: PathBuf, root: Option<&Path>) -> Self {
        let old_abs = normalize_lexical(&old_abs);
        let new_abs = normalize_lexical(&new_abs);
        let root_norm = root.map(normalize_lexical);

        let old_rel = root_norm
            .as_deref()
            .and_then(|r| old_abs.strip_prefix(r).ok())
            .map(slash_path);
        let new_rel = root_norm
            .as_deref()
            .and_then(|r| new_abs.strip_prefix(r).ok())
            .map(slash_path);
        let old_rel_stem = old_rel.as_deref().map(strip_ext_str);
        let new_rel_stem = new_rel.as_deref().map(strip_ext_str);

        let old_name = old_abs
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let new_name = new_abs
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let old_stem = old_abs
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let new_stem = new_abs
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let old_ext = old_abs
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_owned();
        let new_ext = new_abs
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_owned();

        Self {
            old_abs,
            new_abs,
            old_rel,
            new_rel,
            old_rel_stem,
            new_rel_stem,
            old_name,
            new_name,
            old_stem,
            new_stem,
            old_ext,
            new_ext,
        }
    }
}

/// 将工作区内的 `path` 移入 `<root>/.trash/`（保留相对目录结构并在重名时追加 `-2` 等后缀）。
///
/// 若 `path` 本身已处于 `.trash/` 内，则直接永久移除；若 `path` 不属于 `root` 下方则返回错误。
pub(in crate::app) fn move_to_workspace_trash(root: &Path, path: &Path) -> std::io::Result<()> {
    let rel = path.strip_prefix(root).map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path is outside workspace root",
        )
    })?;
    if rel.starts_with(TRASH_DIR_NAME) {
        return plinth_backend::fs::remove_all(path);
    }

    let trash_root = root.join(TRASH_DIR_NAME);
    plinth_backend::fs::create_dir_all(&trash_root)?;

    let mut dest = trash_root.join(rel);
    if plinth_backend::fs::symlink_metadata(&dest).is_ok() {
        let parent = dest.parent().unwrap_or(&trash_root).to_path_buf();
        let is_dir = plinth_backend::fs::is_dir(path);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("deleted");
        let ext = path.extension().and_then(|e| e.to_str());
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("deleted");

        let mut counter = 2usize;
        loop {
            let candidate_name = if !is_dir {
                match ext {
                    Some(e) if !e.is_empty() => format!("{stem}-{counter}.{e}"),
                    _ => format!("{name}-{counter}"),
                }
            } else {
                format!("{name}-{counter}")
            };
            let candidate = parent.join(candidate_name);
            if plinth_backend::fs::symlink_metadata(&candidate).is_err() {
                dest = candidate;
                break;
            }
            counter += 1;
        }
    }

    if let Some(parent) = dest.parent() {
        plinth_backend::fs::create_dir_all(parent)?;
    }
    plinth_backend::fs::rename(path, &dest)
}

/// 构造将工作区中引用 `old_path` 的链接改写为 `new_path` 的变更计划。
pub(crate) fn plan_workspace_link_rewrites(
    root: Option<&Path>,
    old_path: &Path,
    new_path: &Path,
    open_texts: &HashMap<PathBuf, String>,
) -> LinkRewritePlan {
    let old_norm = normalize_lexical(old_path);
    let new_norm = normalize_lexical(new_path);
    if old_norm == new_norm {
        return LinkRewritePlan {
            old_path: old_norm,
            new_path: new_norm,
            edits: Vec::new(),
        };
    }

    let raw_pairs = collect_renamed_note_pairs(&old_norm, &new_norm);
    if raw_pairs.is_empty() {
        return LinkRewritePlan {
            old_path: old_norm,
            new_path: new_norm,
            edits: Vec::new(),
        };
    }

    let pairs: Vec<RenamedNotePair> = raw_pairs
        .into_iter()
        .map(|(old_p, new_p)| RenamedNotePair::new(old_p, new_p, root))
        .collect();

    let mut candidate_paths = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    if let Some(ws_root) = root {
        let mut disk_notes = Vec::new();
        collect_workspace_notes(ws_root, &mut disk_notes);
        for p in disk_notes {
            let norm = normalize_lexical(&p);
            if seen.insert(norm.clone()) {
                candidate_paths.push((p, norm));
            }
        }
    }
    for p in open_texts.keys() {
        if is_note_file(p) {
            let norm = normalize_lexical(p);
            if seen.insert(norm.clone()) {
                candidate_paths.push((p.clone(), norm));
            }
        }
    }

    let mut edits = Vec::new();
    for (orig_path, norm_path) in candidate_paths {
        let content = if let Some(open) = open_texts
            .get(&orig_path)
            .or_else(|| open_texts.get(&norm_path))
        {
            open.clone()
        } else {
            let Ok(disk) = plinth_backend::fs::read_to_string(&orig_path) else {
                continue;
            };
            disk
        };
        let (next_text, replacements) = rewrite_note_content(&norm_path, &content, &pairs);
        if replacements > 0 && next_text != content {
            edits.push(LinkRewriteFile {
                path: orig_path,
                next_text,
                replacements,
            });
        }
    }

    LinkRewritePlan {
        old_path: old_norm,
        new_path: new_norm,
        edits,
    }
}

fn is_note_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("md")
                || ext.eq_ignore_ascii_case("markdown")
                || ext.eq_ignore_ascii_case("txt")
        })
}

fn collect_renamed_note_pairs(old_path: &Path, new_path: &Path) -> Vec<(PathBuf, PathBuf)> {
    if plinth_backend::fs::is_dir(new_path) {
        let mut notes = Vec::new();
        collect_workspace_notes(new_path, &mut notes);
        return notes
            .into_iter()
            .filter_map(|new_note| {
                let rel = new_note.strip_prefix(new_path).ok()?;
                Some((old_path.join(rel), new_note))
            })
            .collect();
    }
    if is_note_file(new_path) || is_note_file(old_path) {
        return vec![(old_path.to_path_buf(), new_path.to_path_buf())];
    }
    Vec::new()
}

fn collect_workspace_notes(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = plinth_backend::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .into_iter()
        .filter_map(|e| e.ok().map(|x| x.path()))
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(
            name,
            ".git" | TRASH_DIR_NAME | ".plinth" | "node_modules" | "target"
        ) {
            continue;
        }
        if plinth_backend::fs::is_dir(&path) {
            collect_workspace_notes(&path, out);
        } else if is_note_file(&path) {
            out.push(path);
        }
    }
}

fn rewrite_note_content(
    source_path: &Path,
    content: &str,
    pairs: &[RenamedNotePair],
) -> (String, usize) {
    let source_dir = source_path.parent().unwrap_or_else(|| Path::new(""));
    let mut out = String::with_capacity(content.len());
    let mut total_replacements = 0usize;
    let mut fence: Option<(char, usize)> = None;

    for line in content.split_inclusive('\n') {
        let (body, ending) = if let Some(b) = line.strip_suffix("\r\n") {
            (b, "\r\n")
        } else if let Some(b) = line.strip_suffix('\n') {
            (b, "\n")
        } else {
            (line, "")
        };

        if let Some((fc, flen)) = fence {
            out.push_str(line);
            if is_closing_fence(body, fc, flen) {
                fence = None;
            }
            continue;
        }
        if let Some((fc, flen)) = opening_fence(body) {
            fence = Some((fc, flen));
            out.push_str(line);
            continue;
        }

        let (rewritten, count) = rewrite_line_outside_code(body, source_dir, pairs);
        total_replacements += count;
        out.push_str(&rewritten);
        out.push_str(ending);
    }

    (out, total_replacements)
}

fn opening_fence(line: &str) -> Option<(char, usize)> {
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

fn is_closing_fence(line: &str, ch: char, min_len: usize) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    count >= min_len && trimmed[count * ch.len_utf8()..].trim().is_empty()
}

fn rewrite_line_outside_code(
    line: &str,
    source_dir: &Path,
    pairs: &[RenamedNotePair],
) -> (String, usize) {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;
    let mut plain_start = 0usize;
    let mut count = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == b'`' {
            let tick_len = bytes[i..].iter().take_while(|&&b| b == b'`').count();
            let search_from = i + tick_len;
            if let Some(close_rel) = find_closing_backticks(&bytes[search_from..], tick_len) {
                let (seg, seg_count) =
                    rewrite_plain_segment(&line[plain_start..i], source_dir, pairs);
                out.push_str(&seg);
                count += seg_count;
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
        let (seg, seg_count) = rewrite_plain_segment(&line[plain_start..], source_dir, pairs);
        out.push_str(&seg);
        count += seg_count;
    }

    (out, count)
}

fn find_closing_backticks(bytes: &[u8], tick_len: usize) -> Option<usize> {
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

fn rewrite_plain_segment(
    text: &str,
    source_dir: &Path,
    pairs: &[RenamedNotePair],
) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let bytes = text.as_bytes();
    let mut count = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let next_len = text[i + 1..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&text[i..i + 1 + next_len]);
            i += 1 + next_len;
            continue;
        }

        // `[[wikilink]]` or `![[embed]]`
        if bytes[i..].starts_with(b"[[")
            && let Some(end_rel) = find_unescaped_double_bracket(&text[i + 2..])
        {
            let inner = &text[i + 2..i + 2 + end_rel];
            if let Some(updated_inner) = rewrite_wikilink_inner(inner, source_dir, pairs) {
                out.push_str("[[");
                out.push_str(&updated_inner);
                out.push_str("]]");
                count += 1;
            } else {
                out.push_str(&text[i..i + 2 + end_rel + 2]);
            }
            i += 2 + end_rel + 2;
            continue;
        }

        // `[label](dest)` or `![alt](dest)`
        if bytes[i] == b'['
            && let Some((label_end, paren_end)) = parse_inline_md_link(&text[i..])
        {
            let label = &text[i..=i + label_end];
            let inside_paren = &text[i + label_end + 2..i + paren_end];
            if let Some(updated_paren) = rewrite_md_link_dest(inside_paren, source_dir, pairs) {
                out.push_str(label);
                out.push('(');
                out.push_str(&updated_paren);
                out.push(')');
                count += 1;
            } else {
                out.push_str(&text[i..=i + paren_end]);
            }
            i += paren_end + 1;
            continue;
        }

        let ch_len = text[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }

    (out, count)
}

fn find_unescaped_double_bracket(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b']' && bytes[i + 1] == b']' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn parse_inline_md_link(s: &str) -> Option<(usize, usize)> {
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
    let label_end = i;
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
                    return Some((label_end, j));
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

fn rewrite_wikilink_inner(
    inner: &str,
    source_dir: &Path,
    pairs: &[RenamedNotePair],
) -> Option<String> {
    let (target_and_frag, alias_suffix) = match inner.find('|') {
        Some(idx) => (&inner[..idx], &inner[idx..]),
        None => (inner, ""),
    };
    let (raw_target, frag_suffix) = match target_and_frag.find('#') {
        Some(idx) => (&target_and_frag[..idx], &target_and_frag[idx..]),
        None => (target_and_frag, ""),
    };

    let lead_ws_len = raw_target.len() - raw_target.trim_start().len();
    let trail_ws_len = raw_target.len() - raw_target.trim_end().len();
    let core = raw_target.trim();
    if core.is_empty() {
        return None;
    }
    let lead_ws = &raw_target[..lead_ws_len];
    let trail_ws = &raw_target[raw_target.len() - trail_ws_len..];

    let had_dot_slash = core.starts_with("./") || core.starts_with(".\\");
    let normalized_slash = core.replace('\\', "/");
    let stripped = normalized_slash
        .strip_prefix("./")
        .unwrap_or(&normalized_slash);

    for pair in pairs {
        if stripped.contains('/') {
            let resolved = normalize_lexical(&source_dir.join(stripped));
            let resolved_no_ext = normalize_lexical(&source_dir.join(strip_ext_str(stripped)));
            let old_no_ext = pair.old_abs.with_extension("");
            let matches_rel_dir = resolved == pair.old_abs
                || (has_note_ext(stripped) && resolved == pair.old_abs)
                || (!has_note_ext(stripped) && resolved_no_ext == old_no_ext);
            let matches_vault_rel = pair.old_rel.as_deref() == Some(stripped)
                || pair.old_rel_stem.as_deref() == Some(stripped);

            if !matches_rel_dir && !matches_vault_rel {
                continue;
            }

            let keep_ext = has_ext_str(stripped) || !pair.new_ext.eq_ignore_ascii_case("md");
            let replacement = if matches_rel_dir && had_dot_slash {
                let rel = relative_slash_path(source_dir, &pair.new_abs);
                let body = if keep_ext { rel } else { strip_ext_str(&rel) };
                if body.starts_with("../") {
                    body
                } else {
                    format!("./{body}")
                }
            } else if matches_vault_rel {
                if keep_ext {
                    pair.new_rel.clone()?
                } else {
                    pair.new_rel_stem.clone()?
                }
            } else {
                let rel = relative_slash_path(source_dir, &pair.new_abs);
                if keep_ext { rel } else { strip_ext_str(&rel) }
            };

            if replacement != core {
                return Some(format!(
                    "{lead_ws}{replacement}{trail_ws}{frag_suffix}{alias_suffix}"
                ));
            }
            return None;
        }

        // Bare note stem / filename without `/`
        let matches_bare_name = stripped == pair.old_name;
        let matches_bare_stem =
            !pair.old_ext.is_empty() && is_note_ext_str(&pair.old_ext) && stripped == pair.old_stem;

        if matches_bare_name {
            let replacement = if has_ext_str(stripped) || !pair.new_ext.eq_ignore_ascii_case("md") {
                pair.new_name.clone()
            } else {
                pair.new_stem.clone()
            };
            if replacement != core {
                return Some(format!(
                    "{lead_ws}{replacement}{trail_ws}{frag_suffix}{alias_suffix}"
                ));
            }
            return None;
        }
        if matches_bare_stem && pair.old_stem != pair.new_stem {
            let replacement = if pair.new_ext.eq_ignore_ascii_case("md") {
                pair.new_stem.clone()
            } else {
                pair.new_name.clone()
            };
            if replacement != core {
                return Some(format!(
                    "{lead_ws}{replacement}{trail_ws}{frag_suffix}{alias_suffix}"
                ));
            }
            return None;
        }
    }

    None
}

fn rewrite_md_link_dest(
    inside_paren: &str,
    source_dir: &Path,
    pairs: &[RenamedNotePair],
) -> Option<String> {
    let lead_ws_len = inside_paren.len() - inside_paren.trim_start().len();
    let trimmed_start = &inside_paren[lead_ws_len..];
    if trimmed_start.is_empty() {
        return None;
    }
    let lead_ws = &inside_paren[..lead_ws_len];

    let (bracketed, raw_dest, rest_suffix) = if let Some(after_lt) = trimmed_start.strip_prefix('<')
    {
        let end = after_lt.find('>')?;
        (true, &after_lt[..end], &after_lt[end + 1..])
    } else {
        let trimmed_end_len = trimmed_start.trim_end().len();
        let body = &trimmed_start[..trimmed_end_len];
        let dest_end = split_unbracketed_title_start(body).unwrap_or(trimmed_end_len);
        (
            false,
            &trimmed_start[..dest_end],
            &trimmed_start[dest_end..],
        )
    };

    let (raw_path, frag_suffix) = match raw_dest.find('#') {
        Some(idx) => (&raw_dest[..idx], &raw_dest[idx..]),
        None => (raw_dest, ""),
    };

    if raw_path.is_empty()
        || raw_path.contains("://")
        || raw_path.starts_with("mailto:")
        || raw_path.starts_with('/')
    {
        return None;
    }

    let had_dot_slash = raw_path.starts_with("./") || raw_path.starts_with(".\\");
    let uses_pct20 = raw_path.contains("%20");
    let decoded_path = raw_path.replace("%20", " ").replace('\\', "/");
    let resolved = normalize_lexical(&source_dir.join(&decoded_path));

    for pair in pairs {
        if resolved == pair.old_abs {
            let mut next_rel = relative_slash_path(source_dir, &pair.new_abs);
            if had_dot_slash && !next_rel.starts_with("../") {
                next_rel = format!("./{next_rel}");
            }
            if uses_pct20 {
                next_rel = next_rel.replace(' ', "%20");
            }
            if next_rel == raw_path {
                return None;
            }
            return Some(if bracketed {
                format!("{lead_ws}<{next_rel}{frag_suffix}>{rest_suffix}")
            } else {
                format!("{lead_ws}{next_rel}{frag_suffix}{rest_suffix}")
            });
        }
    }

    None
}

fn split_unbracketed_title_start(body: &str) -> Option<usize> {
    let quote = body
        .chars()
        .next_back()
        .filter(|&c| c == '"' || c == '\'')?;
    let before_close = &body[..body.len() - quote.len_utf8()];
    let open_quote = before_close.rfind(quote)?;
    let before_quote = &body[..open_quote];
    let dest_end = before_quote.trim_end().len();
    (dest_end < open_quote && dest_end > 0).then_some(dest_end)
}

fn has_ext_str(s: &str) -> bool {
    Path::new(s).extension().is_some()
}

fn is_note_ext_str(ext: &str) -> bool {
    ext.eq_ignore_ascii_case("md")
        || ext.eq_ignore_ascii_case("markdown")
        || ext.eq_ignore_ascii_case("txt")
}

fn has_note_ext(s: &str) -> bool {
    Path::new(s)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(is_note_ext_str)
}

fn strip_ext_str(s: &str) -> String {
    let p = Path::new(s);
    match p.extension() {
        Some(_) => slash_path(&p.with_extension("")),
        None => s.to_owned(),
    }
}

fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(Component::ParentDir.as_os_str());
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

fn relative_slash_path(from_dir: &Path, to_file: &Path) -> String {
    let from = normalize_lexical(from_dir);
    let to = normalize_lexical(to_file);
    let from_parts: Vec<Component<'_>> = from.components().collect();
    let to_parts: Vec<Component<'_>> = to.components().collect();

    let mut common = 0usize;
    while common < from_parts.len()
        && common < to_parts.len()
        && from_parts[common] == to_parts[common]
    {
        common += 1;
    }

    let mut rel = PathBuf::new();
    for comp in &from_parts[common..] {
        if matches!(comp, Component::Normal(_)) {
            rel.push("..");
        }
    }
    for comp in &to_parts[common..] {
        rel.push(comp.as_os_str());
    }
    if rel.as_os_str().is_empty() {
        to.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned()
    } else {
        slash_path(&rel)
    }
}

fn minimal_char_diff(old_text: &str, new_text: &str) -> Option<(usize, String, String)> {
    if old_text == new_text {
        return None;
    }
    let old_chars: Vec<char> = old_text.chars().collect();
    let new_chars: Vec<char> = new_text.chars().collect();
    let mut prefix = 0usize;
    let min_len = old_chars.len().min(new_chars.len());
    while prefix < min_len && old_chars[prefix] == new_chars[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while prefix + suffix < min_len
        && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let removed: String = old_chars[prefix..old_chars.len() - suffix].iter().collect();
    let inserted: String = new_chars[prefix..new_chars.len() - suffix].iter().collect();
    Some((prefix, removed, inserted))
}

impl App {
    /// 文件重命名后根据「重命名时自动更新内部链接」策略扫描工作区笔记，自动应用或弹窗确认。
    pub(in crate::app) fn handle_rename_link_updates(&mut self, old_path: &Path, new_path: &Path) {
        if old_path == new_path {
            return;
        }
        let policy = self.auto_update_links_policy();
        if policy == plinth_config::LinkUpdatePolicy::Never {
            return;
        }
        let open_texts: HashMap<PathBuf, String> = self
            .editor
            .documents
            .iter()
            .filter_map(|doc| {
                let p = doc.path.as_ref()?.clone();
                let s = doc.text().rope()?.to_string();
                Some((p, s))
            })
            .collect();
        let root = self.editor.workspace.as_ref().map(|w| w.root.to_path_buf());
        let plan = plan_workspace_link_rewrites(root.as_deref(), old_path, new_path, &open_texts);
        if plan.edits.is_empty() {
            return;
        }

        if policy == plinth_config::LinkUpdatePolicy::Ask && self.window.handle.is_some() {
            let files = plan.edits.len();
            let links: usize = plan.edits.iter().map(|e| e.replacements).sum();
            let name = plinth_editor::display_name(&plan.new_path);
            let message = t!("workspace-links-confirm-title", name = name);
            let detail = t!(
                "workspace-links-confirm-detail",
                files = files,
                links = links
            );
            let confirm = t!("workspace-links-confirm-button");
            self.show_confirm(&message, &detail, confirm, move |ok| {
                ok.then(|| UserEvent::ApplyLinkRewrites(Box::new(plan.clone())))
            });
            return;
        }

        self.apply_link_rewrites(plan);
    }

    /// 执行跨笔记双链与相对链接改写计划：已打开文档写入撤销历史，未打开文件写回磁盘。
    pub(in crate::app) fn apply_link_rewrites(&mut self, plan: LinkRewritePlan) {
        if plan.edits.is_empty() {
            return;
        }
        let mut updated_files = 0usize;
        let mut updated_links = 0usize;

        for edit in plan.edits {
            let norm_edit = normalize_lexical(&edit.path);
            let doc_id = self
                .editor
                .documents
                .iter()
                .find(|d| {
                    !d.is_pending()
                        && d.path
                            .as_deref()
                            .is_some_and(|p| p == edit.path || normalize_lexical(p) == norm_edit)
                })
                .map(|d| d.id);

            if let Some(id) = doc_id {
                let Some(doc) = self.editor.document_mut(id) else {
                    continue;
                };
                if doc.readonly {
                    continue;
                }
                let was_dirty = doc.is_dirty();
                let current_text = doc
                    .text()
                    .rope()
                    .map_or_else(String::new, |r| r.to_string());
                if let Some((start, removed, inserted)) =
                    minimal_char_diff(&current_text, &edit.next_text)
                {
                    let inserted_chars = inserted.chars().count();
                    let end = start + removed.chars().count();
                    let map = |pos| {
                        if pos >= end {
                            pos + inserted_chars - (end - start)
                        } else if pos >= start {
                            start + inserted_chars
                        } else {
                            pos
                        }
                    };
                    let before = doc.selection;
                    let after = Selection::new(map(before.anchor), map(before.head));
                    let change = Change {
                        start,
                        removed,
                        inserted,
                    };
                    doc.collapse_selections();
                    doc.apply(Transaction::new(
                        vec![change],
                        before,
                        after,
                        EditKind::Other,
                    ));
                    if !was_dirty {
                        self.save_document(id, None);
                    }
                    updated_files += 1;
                    updated_links += edit.replacements;
                }
            } else if plinth_backend::fs::write(&edit.path, edit.next_text.as_bytes()).is_ok() {
                updated_files += 1;
                updated_links += edit.replacements;
            }
        }

        if updated_files > 0 {
            self.flash_done(t!(
                "workspace-links-updated",
                files = updated_files,
                links = updated_links
            ));
            if !self.panels.global.query.text().is_empty() {
                self.run_global_search();
            }
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_wikilinks_embeds_and_relative_md_links_preserving_fences_and_aliases() {
        let root = std::env::temp_dir().join("plinth-link-rewrite-unit");
        let old_path = root.join("notes/Old Name.md");
        let new_path = root.join("notes/New Name.md");
        let source_path = root.join("journal/Today.md");

        let pairs = vec![RenamedNotePair::new(
            old_path.clone(),
            new_path.clone(),
            Some(&root),
        )];

        let source = concat!(
            "See [[Old Name#Heading|Alias]] and ![[Old Name]] and [[notes/Old Name]].\n",
            "Also [link](../notes/Old%20Name.md#sec) and [rel](../notes/Old Name.md \"Title\").\n",
            "Inline code `[[Old Name]]` stays intact.\n",
            "```markdown\n",
            "[[Old Name]] and [x](../notes/Old Name.md)\n",
            "```\n",
        );

        let (rewritten, count) = rewrite_note_content(&source_path, source, &pairs);
        assert_eq!(count, 5);
        assert!(rewritten.contains("[[New Name#Heading|Alias]]"));
        assert!(rewritten.contains("![[New Name]]"));
        assert!(rewritten.contains("[[notes/New Name]]"));
        assert!(rewritten.contains("[link](../notes/New%20Name.md#sec)"));
        assert!(rewritten.contains("[rel](../notes/New Name.md \"Title\")"));
        assert!(rewritten.contains("`[[Old Name]]`"));
        assert!(rewritten.contains("```markdown\n[[Old Name]] and [x](../notes/Old Name.md)\n```"));
    }

    #[test]
    fn workspace_trash_moves_under_dot_trash_with_dedup_suffix() {
        let dir = std::env::temp_dir().join(format!("plinth-ws-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let file1 = dir.join("sub/note.md");
        std::fs::write(&file1, "first").unwrap();
        move_to_workspace_trash(&dir, &file1).unwrap();
        assert!(!file1.exists());
        assert_eq!(
            std::fs::read_to_string(dir.join(".trash/sub/note.md")).unwrap(),
            "first"
        );

        std::fs::write(&file1, "second").unwrap();
        move_to_workspace_trash(&dir, &file1).unwrap();
        assert!(!file1.exists());
        assert_eq!(
            std::fs::read_to_string(dir.join(".trash/sub/note-2.md")).unwrap(),
            "second"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! 工作区文件或目录重命名/移动后的缓存、归属元数据和笔记链接同步。

use std::path::{Component, Path, PathBuf};

use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_i18n::t;
use plinth_preview::note_links::{LinkSyntax, ReferenceKind, extract_references, is_web};

use crate::app::preview::markdown::{local_target, percent_decode};

use super::*;

const MAX_LINK_REWRITE_BYTES: u64 = 4 << 20;

impl App {
    /// 同步重命名/移动后的预览缓存、`.plinth/attribution/` 元数据、断链索引，以及受影响的
    /// `[[双链]]` 与相对 Markdown 链接/图片路径。
    pub(super) fn relocate_workspace_references(&mut self, from: &Path, to: &Path) {
        self.preview.markdown.relocate_paths(from, to);
        let touched = [from.to_path_buf(), to.to_path_buf()];
        let dir_move = plinth_backend::fs::is_dir(to);
        self.note_links_changed(dir_move, &touched);

        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            return;
        };
        let root_canon = plinth_editor::canonical_path(&root);
        let to_canon = plinth_editor::canonical_path(to);
        let from_canon = plinth_editor::canonical_source(from, &to_canon);

        self.relocate_attribution(&root, &root_canon, from, &from_canon, to, &to_canon);
        let Some((from_rel, to_rel)) =
            relative_pair(&root, &root_canon, from, &from_canon, to, &to_canon)
        else {
            return;
        };
        let _ = (from_rel, to_rel);

        let md_files = collect_markdown_notes(&root_canon);
        if md_files.is_empty() {
            return;
        }

        let mut updated_notes = 0usize;
        let mut updated_links = 0usize;
        let moving_markdown = !dir_move && is_markdown_file(&to_canon);

        for note_path in md_files {
            let Some(text) = self.note_text_for_relocate(&note_path) else {
                continue;
            };
            let old_note_path =
                rebase(&note_path, &to_canon, &from_canon).unwrap_or_else(|| note_path.clone());
            let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();

            for r in extract_references(&text) {
                if let Some(replacement) = match r.syntax {
                    LinkSyntax::Wiki => rewrite_wiki_reference(
                        &text[r.source.clone()],
                        &root_canon,
                        &old_note_path,
                        &from_canon,
                        &to_canon,
                        moving_markdown,
                        dir_move,
                    ),
                    LinkSyntax::Markdown => rewrite_markdown_reference(
                        &text[r.source.clone()],
                        r.kind,
                        &old_note_path,
                        &note_path,
                        &from_canon,
                        &to_canon,
                    ),
                } && replacement != text[r.source.clone()]
                {
                    edits.push((r.source, replacement));
                }
            }

            if edits.is_empty() {
                continue;
            }
            edits.sort_by_key(|(range, _)| range.start);
            // 防御性过滤重叠替换范围，避免生成非法 UTF-8 偏移。
            let mut non_overlapping = Vec::with_capacity(edits.len());
            let mut last_end = 0usize;
            for (range, repl) in edits {
                if range.start >= last_end && range.end <= text.len() {
                    last_end = range.end;
                    non_overlapping.push((range, repl));
                }
            }
            if non_overlapping.is_empty() {
                continue;
            }
            let count = non_overlapping.len();
            if self.apply_relocated_links(&note_path, &text, non_overlapping) {
                updated_links += count;
                updated_notes += 1;
            }
        }

        if updated_links > 0 {
            self.note_links_changed(true, &touched);
            self.flash(t!(
                "workspace-links-updated",
                links = updated_links,
                files = updated_notes
            ));
        }
    }

    fn relocate_attribution(
        &self,
        root: &Path,
        root_canon: &Path,
        from: &Path,
        from_canon: &Path,
        to: &Path,
        to_canon: &Path,
    ) {
        let Some((from_rel, to_rel)) =
            relative_pair(root, root_canon, from, from_canon, to, to_canon)
        else {
            return;
        };
        let layout = plinth_config::WorkspaceLayout::new(root_canon);
        let _ = plinth_config::AttributionDocument::relocate_path(
            &layout,
            &path_to_posix(&from_rel),
            &path_to_posix(&to_rel),
        );
    }

    fn note_text_for_relocate(&self, note_path: &Path) -> Option<String> {
        if let Some(doc) = self
            .editor
            .documents
            .iter()
            .find(|doc| doc.path.as_deref() == Some(note_path) && doc.holds_file_text())
        {
            return doc.text().rope().map(ToString::to_string);
        }
        let meta = plinth_backend::fs::metadata(note_path).ok()?;
        if !meta.is_file() || meta.len > MAX_LINK_REWRITE_BYTES {
            return None;
        }
        plinth_backend::fs::read_to_string(note_path).ok()
    }

    fn apply_relocated_links(
        &mut self,
        note_path: &Path,
        original: &str,
        edits: Vec<(std::ops::Range<usize>, String)>,
    ) -> bool {
        if let Some(doc) = self
            .editor
            .documents
            .iter_mut()
            .find(|doc| doc.path.as_deref() == Some(note_path) && doc.holds_file_text())
            && doc.text_editable()
        {
            let before = doc.selection;
            let changes: Vec<Change> = edits
                .into_iter()
                .rev()
                .map(|(range, insert)| {
                    let start = original[..range.start].chars().count();
                    Change {
                        start,
                        removed: original[range].to_owned(),
                        inserted: insert,
                    }
                })
                .collect();
            let mapped = plinth_core::diff::map_positions(&changes, &[before.anchor, before.head]);
            let end_after = original.chars().count() as isize
                + changes
                    .iter()
                    .map(|c| {
                        c.inserted.chars().count() as isize - c.removed.chars().count() as isize
                    })
                    .sum::<isize>();
            let clamp_end = end_after.max(0) as usize;
            let after = Selection {
                anchor: mapped[0].min(clamp_end),
                head: mapped[1].min(clamp_end),
            };
            doc.apply(Transaction::new(changes, before, after, EditKind::Other));
            return true;
        }

        let mut rebuilt = String::with_capacity(original.len());
        let mut cursor = 0usize;
        for (range, insert) in edits {
            rebuilt.push_str(&original[cursor..range.start]);
            rebuilt.push_str(&insert);
            cursor = range.end;
        }
        rebuilt.push_str(&original[cursor..]);
        plinth_config::files::write_atomic_bytes(note_path, rebuilt.as_bytes()).is_ok()
    }
}

fn relative_pair(
    root: &Path,
    root_canon: &Path,
    from: &Path,
    from_canon: &Path,
    to: &Path,
    to_canon: &Path,
) -> Option<(PathBuf, PathBuf)> {
    let strip = |raw: &Path, canon: &Path| {
        canon
            .strip_prefix(root_canon)
            .ok()
            .or_else(|| raw.strip_prefix(root).ok())
            .map(Path::to_path_buf)
    };
    Some((strip(from, from_canon)?, strip(to, to_canon)?))
}

fn collect_markdown_notes(root: &Path) -> Vec<PathBuf> {
    let mut notes = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = plinth_backend::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.name.to_str().unwrap_or_default();
            if name.starts_with('.') || matches!(name, "node_modules" | "target") {
                continue;
            }
            let path = entry.path();
            if entry.kind == plinth_backend::fs::Kind::Dir {
                stack.push(path);
            } else if entry.kind == plinth_backend::fs::Kind::File && is_markdown_file(&path) {
                notes.push(path);
            }
        }
    }
    notes.sort();
    notes
}

fn is_markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

fn rewrite_wiki_reference(
    raw_span: &str,
    root: &Path,
    old_note_path: &Path,
    from: &Path,
    to: &Path,
    moving_markdown: bool,
    dir_move: bool,
) -> Option<String> {
    let prefix = if raw_span.starts_with("![[") {
        "![["
    } else if raw_span.starts_with("[[") {
        "[["
    } else {
        return None;
    };
    let inner = raw_span.strip_prefix(prefix)?.strip_suffix("]]")?;
    let (head, alias) = match inner.find('|') {
        Some(pos) => (&inner[..pos], &inner[pos..]),
        None => (inner, ""),
    };
    let (raw_target, anchor) = match head.find('#') {
        Some(pos) => (&head[..pos], &head[pos..]),
        None => (head, ""),
    };
    let trimmed = raw_target.trim();
    if trimmed.is_empty() {
        return None;
    }

    let had_ext = Path::new(trimmed).extension().is_some();
    let slash = trimmed.replace('\\', "/");

    let new_target = if slash.contains('/') {
        let base = if slash.starts_with("./") || slash.starts_with("../") {
            old_note_path.parent().unwrap_or(root)
        } else {
            root
        };
        let joined = normalize_path(&base.join(&slash))?;
        let candidate = if had_ext {
            joined
        } else {
            with_md_ext(&joined)
        };
        let relocated = rebase(&candidate, from, to)?;
        if slash.starts_with("./") || slash.starts_with("../") {
            let note_dir = rebase(old_note_path, from, to)
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| old_note_path.parent().unwrap_or(root).to_path_buf());
            let rel = relative_path(&note_dir, &relocated);
            let mut s = path_to_posix(&if had_ext { rel } else { strip_md_ext(&rel) });
            if !s.starts_with("../") && !s.starts_with("./") {
                s = format!("./{s}");
            }
            s
        } else {
            let rel = relocated.strip_prefix(root).ok()?;
            path_to_posix(&if had_ext {
                rel.to_path_buf()
            } else {
                strip_md_ext(rel)
            })
        }
    } else if moving_markdown && !dir_move {
        let old_name = from.file_name().and_then(|n| n.to_str())?;
        let old_stem = from.file_stem().and_then(|n| n.to_str())?;
        if trimmed != old_stem && trimmed != old_name {
            return None;
        }
        let new_name = to.file_name().and_then(|n| n.to_str())?;
        let new_stem = to.file_stem().and_then(|n| n.to_str())?;
        if had_ext && trimmed == old_name {
            new_name.to_owned()
        } else {
            new_stem.to_owned()
        }
    } else {
        return None;
    };

    Some(format!("{prefix}{new_target}{anchor}{alias}]]"))
}

fn rewrite_markdown_reference(
    raw_span: &str,
    _kind: ReferenceKind,
    old_note_path: &Path,
    new_note_path: &Path,
    from: &Path,
    to: &Path,
) -> Option<String> {
    let dest_span = inline_destination_span(raw_span)?;
    let dest_raw = &raw_span[dest_span.clone()];
    let (wrapped, inner) = match dest_raw.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        Some(inside) => (true, inside),
        None => (false, dest_raw),
    };
    let (raw_path, suffix) = match inner.find(['?', '#']) {
        Some(pos) => (&inner[..pos], &inner[pos..]),
        None => (inner, ""),
    };
    if raw_path.is_empty() || is_web(raw_path) || raw_path.contains(':') {
        return None;
    }

    let decoded = percent_decode(raw_path);
    let candidate = Path::new(&decoded);
    if candidate.is_absolute() {
        return None;
    }

    let old_resolved = local_target(Some(old_note_path), &decoded)
        .as_deref()
        .and_then(normalize_path)?;
    let new_resolved = rebase(&old_resolved, from, to).unwrap_or_else(|| old_resolved.clone());

    let target_moved = new_resolved != old_resolved;
    let note_dir_moved = old_note_path.parent() != new_note_path.parent();
    if !target_moved && !note_dir_moved {
        return None;
    }

    let new_dir = new_note_path.parent()?;
    let rel = relative_path(new_dir, &new_resolved);
    let mut posix = path_to_posix(&rel);
    if raw_path.starts_with("./") && !posix.starts_with("./") && !posix.starts_with("../") {
        posix = format!("./{posix}");
    }
    let formatted_path = if wrapped {
        format!("<{posix}{suffix}>")
    } else if raw_path.contains("%20") || posix.contains(' ') {
        format!("{}{suffix}", posix.replace(' ', "%20"))
    } else {
        format!("{posix}{suffix}")
    };

    if formatted_path == dest_raw {
        return None;
    }
    let mut out = String::with_capacity(raw_span.len());
    out.push_str(&raw_span[..dest_span.start]);
    out.push_str(&formatted_path);
    out.push_str(&raw_span[dest_span.end..]);
    Some(out)
}

fn inline_destination_span(raw_span: &str) -> Option<std::ops::Range<usize>> {
    let bytes = raw_span.as_bytes();
    let mut i = usize::from(bytes.first() == Some(&b'!'));
    if bytes.get(i) != Some(&b'[') {
        return None;
    }
    i += 1;
    let mut depth = 1usize;
    while i < bytes.len() && depth > 0 {
        match bytes[i] {
            b'\\' => i += 2,
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                depth -= 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    if depth != 0 || bytes.get(i) != Some(&b'(') {
        return None;
    }
    i += 1;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    if bytes.get(i) == Some(&b'<') {
        i += 1;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'>' => {
                    i += 1;
                    return Some(start..i);
                }
                _ => i += 1,
            }
        }
        return None;
    }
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
    (i > start).then_some(start..i)
}

fn rebase(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}

fn normalize_path(path: &Path) -> Option<PathBuf> {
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

fn strip_md_ext(path: &Path) -> PathBuf {
    if is_markdown_file(path) {
        path.with_extension("")
    } else {
        path.to_path_buf()
    }
}

fn with_md_ext(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".md");
    PathBuf::from(os)
}

fn path_to_posix(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::ParentDir => Some("..".to_owned()),
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

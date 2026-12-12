//! 工作区文件或目录重命名/移动后的缓存、归属元数据和笔记链接同步。

use std::path::{Component, Path, PathBuf};

use plinth_i18n::t;
use plinth_preview::note_links::{LinkSyntax, ReferenceKind, extract_references, is_web};

use crate::app::preview::markdown::{local_target, percent_decode};

use super::link_rewrite::{LinkRewriteFile, LinkRewritePlan};
use super::*;

const MAX_LINK_REWRITE_BYTES: u64 = 4 << 20;

impl App {
    /// 同步重命名/移动后的预览缓存、`.plinth/attribution/` 元数据、断链索引，以及受影响的
    /// `[[双链]]` 与相对 Markdown 链接/图片路径（遵循 `files.autoUpdateLinks` 策略）。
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

        let policy = self.auto_update_links_policy();
        if policy == plinth_config::LinkUpdatePolicy::Never {
            return;
        }
        let Some((_from_rel, _to_rel)) =
            relative_pair(&root, &root_canon, from, &from_canon, to, &to_canon)
        else {
            return;
        };

        let Some(plan) =
            self.plan_relocated_links(from, to, &root_canon, &from_canon, &to_canon, dir_move)
        else {
            return;
        };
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

    /// 扫描工作区笔记，构造重命名/移动 `from -> to` 的链接改写计划。
    fn plan_relocated_links(
        &self,
        from: &Path,
        to: &Path,
        root_canon: &Path,
        from_canon: &Path,
        to_canon: &Path,
        dir_move: bool,
    ) -> Option<LinkRewritePlan> {
        let md_files = collect_markdown_notes(root_canon);
        if md_files.is_empty() {
            return None;
        }
        let moving_markdown = !dir_move && is_markdown_file(to_canon);
        let mut edits = Vec::new();

        for note_path in md_files {
            let Some(text) = self.note_text_for_relocate(&note_path) else {
                continue;
            };
            let Some((next_text, replacements)) = rewrite_relocated_note_text(
                &text,
                root_canon,
                &note_path,
                from_canon,
                to_canon,
                moving_markdown,
                dir_move,
            ) else {
                continue;
            };
            edits.push(LinkRewriteFile {
                path: note_path,
                next_text,
                replacements,
            });
        }

        Some(LinkRewritePlan {
            old_path: from.to_path_buf(),
            new_path: to.to_path_buf(),
            edits,
        })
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
        if let Some(doc) = self.editor.documents.iter().find(|doc| {
            doc.holds_file_text()
                && doc.path.as_deref().is_some_and(|p| {
                    p == note_path || plinth_editor::canonical_path(p) == note_path
                })
        }) {
            return doc.text().rope().map(ToString::to_string);
        }
        let meta = plinth_backend::fs::metadata(note_path).ok()?;
        if !meta.is_file() || meta.len > MAX_LINK_REWRITE_BYTES {
            return None;
        }
        plinth_backend::fs::read_to_string(note_path).ok()
    }
}

/// 根据 `from_canon -> to_canon` 的移动改写单篇笔记中的双链与相对链接，无变化时返回 `None`。
pub(super) fn rewrite_relocated_note_text(
    text: &str,
    root_canon: &Path,
    note_path: &Path,
    from_canon: &Path,
    to_canon: &Path,
    moving_markdown: bool,
    dir_move: bool,
) -> Option<(String, usize)> {
    let old_note_path =
        rebase(note_path, to_canon, from_canon).unwrap_or_else(|| note_path.to_path_buf());
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();

    for r in extract_references(text) {
        if let Some(replacement) = match r.syntax {
            LinkSyntax::Wiki => rewrite_wiki_reference(
                &text[r.source.clone()],
                root_canon,
                &old_note_path,
                from_canon,
                to_canon,
                moving_markdown,
                dir_move,
            ),
            LinkSyntax::Markdown => rewrite_markdown_reference(
                &text[r.source.clone()],
                r.kind,
                &old_note_path,
                note_path,
                from_canon,
                to_canon,
            ),
        } && replacement != text[r.source.clone()]
        {
            edits.push((r.source, replacement));
        }
    }

    if edits.is_empty() {
        return None;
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
        return None;
    }

    let replacements = non_overlapping.len();
    let mut rebuilt = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for (range, insert) in non_overlapping {
        rebuilt.push_str(&text[cursor..range.start]);
        rebuilt.push_str(&insert);
        cursor = range.end;
    }
    rebuilt.push_str(&text[cursor..]);
    (rebuilt != text).then_some((rebuilt, replacements))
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
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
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

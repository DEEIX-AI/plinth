//! 重命名或移动工作区笔记后的 `[[WikiLink]]` 与相对 Markdown 链接改写逻辑。

use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use plinth_core::percent::{decode, encode_link_path};
use plinth_markdown::note_links::{LinkSyntax, NoteReference, rewrite_targets};

/// 根据 `from_canon -> to_canon` 的移动改写单篇笔记中的双链与相对链接，无变化时返回 `None`。
pub fn rewrite_relocated_note_text(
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
    let mut edits = Vec::new();

    for r in rewrite_targets(text) {
        let edit = match r.syntax {
            LinkSyntax::Wiki => rewrite_wiki_reference(
                &text[r.source.clone()],
                root_canon,
                &old_note_path,
                from_canon,
                to_canon,
                moving_markdown,
                dir_move,
            )
            .map(|value| (r.source, value)),
            LinkSyntax::Markdown => rewrite_markdown_reference(
                text,
                &r,
                &old_note_path,
                note_path,
                from_canon,
                to_canon,
            ),
        };
        if let Some((range, replacement)) = edit
            && replacement != text[range.clone()]
        {
            edits.push((range, replacement));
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

/// 将路径转为 POSIX 斜杠风格字符串（用于双链与相对链接）。
pub fn path_to_posix(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::ParentDir => Some("..".to_owned()),
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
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
    text: &str,
    reference: &NoteReference,
    old_note_path: &Path,
    new_note_path: &Path,
    from: &Path,
    to: &Path,
) -> Option<(Range<usize>, String)> {
    // 解析器已处理 Markdown 反斜杠和实体转义，再做 URI 解码才能定位到磁盘文件。
    let target = reference.target.as_str();
    let raw_path = target.split(['?', '#']).next()?;
    if raw_path.is_empty() || raw_path.contains(':') {
        return None;
    }

    let decoded = decode(raw_path);
    let candidate = Path::new(decoded.as_ref());
    if candidate.is_absolute() {
        return None;
    }

    let old_resolved = old_note_path
        .parent()
        .map(|p| p.join(candidate))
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
    if posix == decoded {
        return None;
    }

    // 只替换路径。标题、查询串、锚点和链接文字中的嵌套图片分别保留自己的源码。
    let raw_span = &text[reference.source.clone()];
    let dest = markdown_destination_span(raw_span)?;
    let raw = raw_span.get(dest.clone())?;
    let wrapped = raw.starts_with('<');
    let inner = if wrapped {
        raw.strip_prefix('<')?.strip_suffix('>')?
    } else {
        raw
    };
    let suffix = &target[raw_path.len()..];
    let path = inner.strip_suffix(suffix).or_else(|| {
        // 查询串中可能有尚未反转义的 `&amp;` 等实体。
        inner.split_once(['?', '#']).map(|(path, _)| path)
    })?;
    let start = reference.source.start + dest.start + usize::from(wrapped);
    let mut encoded = encode_link_path(&posix);
    if wrapped && !path.contains("%20") {
        encoded = encoded.replace("%20", " ");
    }
    Some((start..start + path.len(), encoded))
}

fn markdown_destination_span(raw_span: &str) -> Option<Range<usize>> {
    let bytes = raw_span.as_bytes();
    let definition = raw_span.starts_with('[');
    let mut i = if definition {
        // 定义标签可以含有反斜杠转义的右方括号。
        let mut end = 1;
        while let Some(&b) = bytes.get(end) {
            match b {
                b'\\' => end += 2,
                b']' => break,
                _ => end += 1,
            }
        }
        raw_span.get(end..)?.strip_prefix("]:")?;
        end + 2
    } else {
        raw_span.strip_prefix("](")?;
        2
    };
    // 引用定义允许目标另起一行。块引用的续行还会带有一个或多个 `>`。
    let mut continuation = false;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\r' | b'\n' => continuation = true,
            b' ' | b'\t' => {}
            b'>' if definition && continuation => {}
            _ => break,
        }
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

fn is_markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_rewrites_only_active_definitions_once_and_preserves_markup() {
        let root = Path::new("vault");
        let source = concat!(
            "[甲][A]、[乙][a]、[a][]、[a] 和 [`](旧%20名.md)` 和 `]:`](旧%20名.md)\r\n\r\n",
            "[a]: <旧 名.md?view=1#早班> \"旧 名.md\"\r\n",
            "[a]: 旧%20名.md\r\n",
            "[unused]: 旧%20名.md\r\n\r\n",
            "`[代码][unused]`\r\n\r\n",
            "```md\r\n[示例][a]\r\n[a]: 旧%20名.md\r\n```\r\n",
        );
        let (actual, count) = rewrite_relocated_note_text(
            source,
            root,
            &root.join("导航.md"),
            &root.join("旧 名.md"),
            &root.join("归档/新 名.md"),
            true,
            false,
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            actual,
            source
                .replace("](旧%20名.md)\r\n", "](归档/新%20名.md)\r\n")
                .replace("<旧 名.md?", "<归档/新 名.md?")
        );
    }

    #[test]
    fn renamed_paths_round_trip_reserved_characters_in_definitions_and_nested_links() {
        let root = Path::new("vault");
        let note = root.join("目录.md");
        let old = root.join("旧(1).md");
        let new = root.join("新 #1(%20.md");
        let source = "[![图](旧\\(1\\).md)](旧%281%29.md) 和 [详情][id]\n\n[id]: 旧\\(1\\).md?x=1&amp;y=2#段落\n";
        let (actual, count) =
            rewrite_relocated_note_text(source, root, &note, &old, &new, true, false).unwrap();
        assert_eq!(count, 3);
        assert_eq!(actual.matches("新%20%231%28%2520.md").count(), 3);
        let (restored, count) =
            rewrite_relocated_note_text(&actual, root, &note, &new, &old, true, false).unwrap();
        assert_eq!(count, 3);
        assert_eq!(restored, source.replace("旧\\(1\\)", "旧%281%29"));
    }

    #[test]
    fn moving_note_rebases_reference_images_and_shortcuts_but_leaves_urls_alone() {
        let root = Path::new("vault");
        let source = concat!(
            "![图][] 和 [笔记]、[网页]\n\n",
            "> [图]:\n>   assets/屏幕%20截图.png '示例'\n\n",
            "[笔记]: ./笔记.md#内容\n",
            "[网页]: https://example.org/笔记.md\n",
        );
        let moved = root.join("草稿/导航.md");
        let (actual, count) = rewrite_relocated_note_text(
            source,
            root,
            &moved,
            &root.join("导航.md"),
            &moved,
            true,
            false,
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            actual,
            source
                .replace("assets/", "../assets/")
                .replace("./笔记", "../笔记")
        );
    }
}

//! 重命名或移动工作区笔记后的 `[[WikiLink]]` 与相对 Markdown 链接改写逻辑。

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use plinth_core::percent::{decode, encode_link_path};
use plinth_markdown::note_links::{Destination, DestinationSyntax, RewriteScope, rewrite_targets};

/// 短双链在当前笔记目录中的解析结果。
#[derive(Debug, PartialEq, Eq)]
pub enum WikiResult<'a> {
    /// 唯一的最近候选。
    Found(&'a Path),
    /// 最近距离相同，保留全部候选供用户选择。
    Ambiguous(&'a [PathBuf]),
    /// 没有匹配的笔记。
    Missing,
}

/// 导航、反向链接和移动改写共用的短名称索引。
#[derive(Default)]
pub struct WikiNames(BTreeMap<String, Vec<PathBuf>>);

impl WikiNames {
    /// 为一篇笔记同时登记文件名和不带扩展名的名称。
    pub fn insert(&mut self, path: &Path) {
        for name in [path.file_stem(), path.file_name()].into_iter().flatten() {
            let entries = self
                .0
                .entry(name.to_string_lossy().into_owned())
                .or_default();
            if entries.last().is_none_or(|last| last != path) {
                entries.push(path.to_path_buf());
            }
        }
    }

    /// 嵌入需要唯一匹配，避免移动文档后卡片自动指向另一篇同名笔记。
    pub fn resolve_unique(&self, name: &str) -> WikiResult<'_> {
        match self.0.get(name).map(Vec::as_slice) {
            Some([path]) => WikiResult::Found(path),
            Some(paths) => WikiResult::Ambiguous(paths),
            None => WikiResult::Missing,
        }
    }

    /// 从引用笔记所在目录解析短名称，距离相同的候选不自动选择。
    pub fn resolve(&self, source_dir: &Path, name: &str) -> WikiResult<'_> {
        match self.resolve_unique(name) {
            WikiResult::Ambiguous(paths) => nearest_note(source_dir, paths),
            result => result,
        }
    }
}

fn nearest_note<'a>(source_dir: &Path, paths: &'a [PathBuf]) -> WikiResult<'a> {
    let source_depth = source_dir.components().count();
    let mut best = None;
    let mut distance = usize::MAX;
    for path in paths {
        let Some(dir) = path.parent() else {
            continue;
        };
        // Count steps up to the shared directory and down to the candidate. Only an
        // unambiguous minimum may contribute a backlink; alphabetical order is not evidence.
        let common = source_dir
            .components()
            .zip(dir.components())
            .take_while(|(a, b)| a == b)
            .count();
        let steps = (source_depth - common) + (dir.components().count() - common);
        match steps.cmp(&distance) {
            std::cmp::Ordering::Less => {
                distance = steps;
                best = Some(path.as_path());
            }
            std::cmp::Ordering::Equal => best = None,
            std::cmp::Ordering::Greater => {}
        }
    }
    best.map_or(WikiResult::Ambiguous(paths), WikiResult::Found)
}

/// 一次移动的前后名称索引。扫描一次，供所有待改写笔记复用。
pub struct Relocation<'a> {
    root: &'a Path,
    from: &'a Path,
    to: &'a Path,
    before: WikiNames,
    after: WikiNames,
}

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
    Relocation::new(
        root_canon,
        from_canon,
        to_canon,
        moving_markdown && !dir_move,
    )
    .rewrite(text, note_path)
}

impl<'a> Relocation<'a> {
    /// 创建移动计划。单篇 Markdown 移动时预先登记源、目标名称。
    pub fn new(root: &'a Path, from: &'a Path, to: &'a Path, moving_note: bool) -> Self {
        let mut plan = Self {
            root,
            from,
            to,
            before: WikiNames::default(),
            after: WikiNames::default(),
        };
        if moving_note {
            plan.before.insert(from);
            plan.after.insert(to);
        }
        plan
    }

    /// 登记扫描到的工作区笔记，兼容移动前的命令行扫描及移动后的桌面扫描。
    pub fn add_note(&mut self, path: &Path) {
        if path == self.from || path == self.to {
            return;
        }
        let old = rebase(path, self.to, self.from);
        let new = rebase(path, self.from, self.to);
        self.before.insert(old.as_deref().unwrap_or(path));
        self.after.insert(new.as_deref().unwrap_or(path));
    }

    /// 按移动后的位置改写一篇笔记，返回新内容和替换数。
    pub fn rewrite(&self, text: &str, note_path: &Path) -> Option<(String, usize)> {
        let old_note_path = rebase(note_path, self.to, self.from);
        let old_note_path = old_note_path.as_deref().unwrap_or(note_path);
        let mut edits = Vec::new();

        for r in rewrite_targets(text, RewriteScope::Document) {
            let edit = match r.syntax {
                DestinationSyntax::Wiki => self
                    .rewrite_wiki_reference(&text[r.source.clone()], old_note_path, note_path)
                    .map(|value| (r.source, value)),
                DestinationSyntax::Html => continue,
                DestinationSyntax::Markdown => rewrite_markdown_reference(
                    text,
                    &r,
                    old_note_path,
                    note_path,
                    self.from,
                    self.to,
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

    fn rewrite_wiki_reference(
        &self,
        raw_span: &str,
        old_note_path: &Path,
        note_path: &Path,
    ) -> Option<String> {
        let prefix = if raw_span.starts_with("![[") {
            "![["
        } else if raw_span.starts_with("[[") {
            "[["
        } else {
            return None;
        };
        let inner = raw_span.strip_prefix(prefix)?.strip_suffix("]]")?;
        let trimmed = inner.split(['#', '|']).next()?.trim();
        // 只替换路径，保留目标前后的空白、锚点和别名的原始拼写。
        let replace = |name: &str| {
            (name != trimmed).then(|| format!("{prefix}{}]]", inner.replacen(trimmed, name, 1)))
        };
        if trimmed.is_empty() {
            return None;
        }

        let old_dir = old_note_path.parent().unwrap_or(self.root);
        let new_dir = note_path.parent().unwrap_or(self.root);
        let slash = trimmed.replace('\\', "/");
        let relative = slash.starts_with("./") || slash.starts_with("../");
        let (target, explicit_ext) = if slash.contains('/') {
            let base = if relative { old_dir } else { self.root };
            let joined = normalize_path(&base.join(&slash))?;
            // 桌面解析路径时先尝试原名，再追加 .md，笔记名本身可以含点号。
            let explicit_ext = is_markdown_file(&joined) || joined == self.from;
            let original = if explicit_ext {
                joined
            } else {
                with_md_ext(&joined)
            };
            let moved = rebase(&original, self.from, self.to);
            if moved.is_none() && (!relative || old_dir == new_dir) {
                return None;
            }
            (moved.unwrap_or(original), explicit_ext)
        } else {
            // 优先确认原始目标，之前就有歧义的短名称不能猜测。
            let WikiResult::Found(original) = self.before.resolve(old_dir, trimmed) else {
                return None;
            };
            let moved = rebase(original, self.from, self.to);
            let target = moved.as_deref().unwrap_or(original);
            let explicit_ext = original.file_name()?.to_str()? == trimmed;
            let name = if explicit_ext {
                target.file_name()?
            } else {
                target.file_stem()?
            }
            .to_str()?;
            if self.after.resolve(new_dir, name) == WikiResult::Found(target) {
                return replace(name);
            }
            // 目标名称冲突，或引用者移到了另一篇同名笔记旁边，改为明确的路径。
            (target.to_path_buf(), explicit_ext)
        };

        let root_path = target.strip_prefix(self.root).ok()?;
        let spelling = |path: &Path| {
            if !explicit_ext && path.extension().is_some_and(|ext| ext == "md") {
                path_to_posix(&path.with_extension(""))
            } else {
                path_to_posix(path)
            }
        };
        let mut name = spelling(root_path);
        // 根目录中的文件没有目录前缀，必要时用 ./ 或 ../ 避免被当作短名称。
        if relative
            || (!name.contains('/')
                && self.after.resolve(new_dir, &name) != WikiResult::Found(&target))
        {
            name = spelling(&relative_path(new_dir, &target));
            if !name.starts_with("../") && !name.starts_with("./") {
                name = format!("./{name}");
            }
        }
        replace(&name)
    }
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

fn rewrite_markdown_reference(
    text: &str,
    reference: &Destination,
    old_note_path: &Path,
    new_note_path: &Path,
    from: &Path,
    to: &Path,
) -> Option<(Range<usize>, String)> {
    // 解析器已处理 Markdown 反斜杠和实体转义，再做 URI 解码才能定位到磁盘文件。
    let raw_path = reference.url_path();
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
    let mut encoded = encode_link_path(&posix);
    if reference.wrapped() && !text[reference.path.clone()].contains("%20") {
        encoded = encoded.replace("%20", " ");
    }
    Some((reference.path.clone(), encoded))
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
    fn desktop_directory_move_preserves_short_targets_and_original_spacing() {
        let root = Path::new("vault");
        let from = root.join("a/sub");
        let to = root.join("b/sub");
        let moved = to.join("note.md");
        let mut plan = Relocation::new(root, &from, &to, false);
        for path in [
            &moved,
            &root.join("a/ref.markdown"),
            &root.join("b/ref.md"),
            &root.join("Other.md"),
        ] {
            plan.add_note(path);
        }
        let text = "[[ ref #sect|alias]] [[ Other ]] [[../v.2]]";
        let (actual, count) = plan.rewrite(text, &moved).unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            actual,
            "[[ a/ref.markdown #sect|alias]] [[ Other ]] [[../../a/v.2]]"
        );
    }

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

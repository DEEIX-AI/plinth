//! 重命名或移动工作区笔记后的 `[[WikiLink]]` 与相对 Markdown 链接改写逻辑。

use std::ops::Range;
use std::path::{Path, PathBuf};

use plinth_core::percent::{decode, encode_link_path};
use plinth_markdown::note_links::{
    Destination, DestinationSyntax, ReferenceKind, RewriteScope, Wiki, rewrite_targets, wiki_target,
};

pub use crate::links::{WikiNames, WikiResult, path_to_posix};
use crate::links::{is_note_embed, normalize_path, relative_path, wiki_path, with_md_ext};

/// 一次移动的前后名称索引。扫描一次，供所有待改写笔记复用。
pub struct Relocation<'a> {
    root: &'a Path,
    from: &'a Path,
    to: &'a Path,
    before: WikiNames,
    after: WikiNames,
}

/// 根据 `from_canon -> to_canon` 的移动改写单篇笔记中的双链与相对链接，无变化时返回 `None`。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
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

    /// 将扫描时的路径映射到移动后的位置。目录移动时同样适用于其下所有笔记。
    pub fn destination(&self, path: &Path) -> PathBuf {
        rebase(path, self.from, self.to).unwrap_or_else(|| path.to_path_buf())
    }

    /// 按移动后的位置改写一篇笔记，返回新内容和替换数。
    pub fn rewrite(&self, text: &str, note_path: &Path) -> Option<(String, usize)> {
        let old_note_path = rebase(note_path, self.to, self.from);
        let old_note_path = old_note_path.as_deref().unwrap_or(note_path);
        let mut edits = Vec::new();

        for r in rewrite_targets(text, RewriteScope::Document) {
            let edit = match r.syntax {
                DestinationSyntax::Wiki => self
                    .rewrite_wiki_reference(&r, old_note_path, note_path)
                    .map(|value| (r.path, value)),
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
        reference: &Destination,
        old_note_path: &Path,
        note_path: &Path,
    ) -> Option<String> {
        let Wiki::Note(name, _) = wiki_target(&reference.target) else {
            return None;
        };
        let kind = reference.kind;
        let old_dir = old_note_path.parent().unwrap_or(self.root);
        let new_dir = note_path.parent().unwrap_or(self.root);
        let slash = name.replace('\\', "/");
        let relative = slash.starts_with("./") || slash.starts_with("../");
        let explicit = slash.contains('/');
        let attachment = kind == ReferenceKind::Image && !is_note_embed(&slash);

        // 不猜测缺失或有歧义的短名。显式路径即使未被索引，也要跟随所在目录移动。
        let (original, explicit_ext) = match self
            .before
            .resolve_reference(self.root, old_dir, &slash, kind)
        {
            WikiResult::Found(path) => (
                path.to_path_buf(),
                path.file_name() == Path::new(&slash).file_name(),
            ),
            WikiResult::Missing if explicit => {
                let path = wiki_path(self.root, old_dir, &slash)?;
                if attachment || plinth_markdown::is_markdown(&path) || path == self.from {
                    (path, true)
                } else {
                    (with_md_ext(&path), false)
                }
            }
            _ => return None,
        };
        let target = self.destination(&original);
        if explicit && original == target && (!relative || old_dir == new_dir) {
            return None;
        }
        let resolves = |candidate: &str| {
            self.after
                .resolve_reference(self.root, new_dir, candidate, kind)
                == WikiResult::Found(&target)
        };
        let stem = target.file_stem()?.to_str()?;
        // 省略 .md 后含点号的嵌入可能被当作图片，保留后缀才能继续显示笔记卡片。
        let keep_ext = explicit_ext || (kind == ReferenceKind::Image && !is_note_embed(stem));
        if !explicit {
            let short = if keep_ext {
                target.file_name()?.to_str()?
            } else {
                stem
            };
            if resolves(short) {
                return (short != name).then(|| short.to_owned());
            }
        }

        let spelling = |path: &Path| {
            if !keep_ext && path.extension().is_some_and(|ext| ext == "md") {
                path_to_posix(&path.with_extension(""))
            } else {
                path_to_posix(path)
            }
        };
        let mut result = spelling(target.strip_prefix(self.root).ok()?);
        // 根目录中的同名笔记也需要显式前缀，否则会再次按短名解析。
        if relative || (!result.contains('/') && !resolves(&result)) {
            result = spelling(&relative_path(new_dir, &target));
            if !result.starts_with("../") && !result.starts_with("./") {
                result = format!("./{result}");
            }
        }
        // 显式路径优先按完整文件名匹配，省略末尾的 .md 仍可能指向另一篇笔记。
        if !keep_ext && target.extension().is_some_and(|ext| ext == "md") && !resolves(&result) {
            let full = format!("{result}.md");
            if resolves(&full) {
                result = full;
            }
        }
        (result != name).then_some(result)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_fallback_must_not_bind_to_an_existing_filename() {
        let root = Path::new("vault");
        let from = root.join("A/Draft.md");
        let to = root.join("A/Plan.md.md");
        let source = root.join("A/Index.md");
        let mut plan = Relocation::new(root, &from, &to, true);
        plan.add_note(&root.join("A/Plan.md"));
        let (rewritten, count) = plan.rewrite("![[Draft]] [[Draft]]", &source).unwrap();
        assert_eq!(count, 2);
        assert_eq!(rewritten, "![[A/Plan.md.md]] [[A/Plan.md.md]]");
        for dest in rewrite_targets(&rewritten, RewriteScope::Document) {
            assert_eq!(
                plan.after.resolve_reference(
                    root,
                    source.parent().unwrap(),
                    &dest.target,
                    dest.kind
                ),
                WikiResult::Found(&to)
            );
        }
    }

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

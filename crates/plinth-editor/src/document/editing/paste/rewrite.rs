//! 跨文档复制粘贴时按目标文档所在目录重算相对链接与图片路径（并在配置独立附件目录时拷贝图片）。

use std::path::{Component, Path, PathBuf};

use super::{Copying, Naming, copy_one, escape_link_path, inside, same};
use plinth_preview::note_links::{DestinationSyntax, ReferenceKind, RewriteScope, rewrite_targets};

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
    fn rewrite_destination(&mut self, path_part: &str, is_image_ctx: bool) -> Option<String> {
        if has_url_scheme_or_non_relative(path_part) {
            return None;
        }
        let decoded = plinth_core::percent::decode(path_part);
        let src_base = canonical_dir(self.src_dir);
        let resolved = normalize_lexical(&src_base.join(decoded.as_ref()));

        let should_copy = is_image_ctx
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

        relative_posix(self.dst_dir, &target_path)
    }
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
    let mut cursor = 0;
    for dest in rewrite_targets(text, RewriteScope::Fragment) {
        if dest.syntax == DestinationSyntax::Wiki || dest.source.start < cursor {
            continue;
        }
        let Some(path) =
            ctx.rewrite_destination(dest.url_path(), dest.kind == ReferenceKind::Image)
        else {
            continue;
        };
        let suffix = dest.suffix(text);
        out.push_str(&text[cursor..dest.source.start]);
        if dest.syntax == DestinationSyntax::Html {
            out.push_str(&plinth_core::percent::encode_link_path(&path).replace('\'', "%27"));
            out.push_str(suffix);
        } else {
            out.push_str(&escape_link_path(&path, suffix));
        }
        cursor = dest.source.end;
    }
    out.push_str(&text[cursor..]);
    (out, ctx.created)
}

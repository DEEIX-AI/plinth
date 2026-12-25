//! 笔记目标与路径解析。预览、反向链接、移动改写和导出都只查询调用方提供的索引。

use plinth_markdown::note_links::{ReferenceKind, Wiki, wiki_target};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// 索引中的 Wiki 笔记目标。
#[derive(Debug, PartialEq, Eq)]
pub enum WikiResult<'a> {
    /// 目标已确定。
    Found(&'a Path),
    /// 无法唯一确定，保留全部候选供用户选择。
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

    /// 解析 Wiki 笔记引用。显式路径先尝试原名再追加 .md，短名按引用种类消歧。
    pub fn resolve_reference(
        &self,
        root: &Path,
        source_dir: &Path,
        name: &str,
        kind: ReferenceKind,
    ) -> WikiResult<'_> {
        if name.is_empty()
            || Path::new(name).is_absolute()
            || (kind == ReferenceKind::Image && !is_note_embed(name))
        {
            return WikiResult::Missing;
        }
        if name.contains('/') {
            return wiki_path(root, source_dir, name)
                .and_then(|path| {
                    self.exact(&path)
                        .or_else(|| self.exact(&with_md_ext(&path)))
                })
                .map_or(WikiResult::Missing, WikiResult::Found);
        }
        match kind {
            ReferenceKind::Link => self.resolve(source_dir, name),
            ReferenceKind::Image => self.resolve_unique(name),
        }
    }

    fn exact(&self, path: &Path) -> Option<&Path> {
        self.0
            .get(path.file_name()?.to_str()?)?
            .iter()
            .find(|p| *p == path)
            .map(PathBuf::as_path)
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

/// 仅无后缀或带 Markdown 后缀的 Wiki 嵌入显示为笔记卡片，其他资源由附件处理。
pub fn wiki_embed_name(url: &str) -> Option<&str> {
    let Wiki::Note(name, _) = wiki_target(url) else {
        return None;
    };
    is_note_embed(name).then_some(name)
}

pub(crate) fn is_note_embed(name: &str) -> bool {
    let path = Path::new(name);
    !name.contains([':', '?'])
        && !path.is_absolute()
        && (path.extension().is_none() || plinth_markdown::is_markdown(path))
}

pub(crate) fn wiki_path(root: &Path, source_dir: &Path, name: &str) -> Option<PathBuf> {
    if !name.contains('/') || name.starts_with('/') || Path::new(name).is_absolute() {
        return None;
    }
    let base = if name.starts_with("./") || name.starts_with("../") {
        source_dir
    } else {
        root
    };
    normalize_path(&base.join(name)).filter(|p| p.starts_with(root))
}

/// 返回文档 `doc` 中地址 `url` 指向的本地文件；网址、`mailto:` 等返回 `None`。
///
/// 去掉 `#…`、`?…`，相对路径按文档所在目录解析，并还原 `%20` 等转义。`file://主机/路径`
/// 取其中的路径：本地文件都在编辑区中打开，不交给系统，因为系统打开 `.app`、`.command`
/// 时会运行这些文件。
pub fn local_target(doc: Option<&Path>, url: &str) -> Option<PathBuf> {
    let (is_file_url, url) = match url
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("file://"))
        .map(|_| &url[7..])
    {
        Some(rest) => (true, &rest[rest.find('/')?..]),
        None if url.is_empty()
            || url.contains("://")
            || plinth_markdown::note_links::is_web(url)
            || url.starts_with("mailto:")
            || url.starts_with("data:") =>
        {
            return None;
        }
        None => (false, url),
    };
    let path = url.split(['#', '?']).next().unwrap_or_default();
    if path.is_empty() {
        return None;
    }
    #[cfg_attr(
        not(windows),
        allow(unused_mut, reason = "mutated on other target platforms")
    )]
    let mut path = plinth_core::percent::decode(path).into_owned();
    #[cfg(windows)]
    if is_file_url
        && matches!(
            path.as_bytes(),
            [b'/', drive, b':', b'/' | b'\\', ..] | [b'/', drive, b':'] if drive.is_ascii_alphabetic()
        )
    {
        path.remove(0);
    }
    #[cfg(not(windows))]
    let _ = is_file_url;
    let path = Path::new(&path);
    Some(if path.is_absolute() {
        path.to_path_buf()
    } else {
        doc?.parent()?.join(path)
    })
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

/// 按词法消去当前目录与父目录，不访问文件系统。越过根目录时返回 None。
pub fn normalize_path(path: &Path) -> Option<PathBuf> {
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

pub(crate) fn relative_path(from_dir: &Path, to_path: &Path) -> PathBuf {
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

pub(crate) fn with_md_ext(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".md");
    PathBuf::from(os)
}

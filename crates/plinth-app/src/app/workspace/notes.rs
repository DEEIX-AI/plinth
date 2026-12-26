//! 工作区中可供笔记索引使用的目录条目过滤。

use std::io;
use std::path::Path;

use plinth_editor::{DirEntry, EntryKind, list_dir};
use plinth_preview::markdown::is_markdown;

/// 笔记索引只包含可见的 Markdown 文件，不跟随符号链接。
pub(super) fn entries(folder: &Path) -> io::Result<Vec<DirEntry>> {
    let mut entries = list_dir(folder)?;
    entries.retain(|entry| {
        !entry.name.starts_with('.')
            && !entry.symlink
            && (entry.kind == EntryKind::Dir || is_markdown(&entry.path))
    });
    Ok(entries)
}

//! 工作区文件树的可见性与支持格式判定。

use std::path::{Path, PathBuf};

use super::excludes::Excludes;
use super::tree::{DirEntry, EntryKind, HiddenEntries};

/// 判断文件 `path` 是否为受支持（可编辑文本或可内置预览）的格式。
pub fn is_supported_file(path: &Path) -> bool {
    if plinth_preview::image::is_image(path)
        || plinth_preview::image::is_svg(path)
        || plinth_preview::pdf::is_pdf(path)
        || plinth_preview::docx::is_docx(path)
        || plinth_preview::epub::is_epub(path)
        || plinth_preview::table::is_workbook(path)
        || plinth_preview::table::is_delimited(path)
        || plinth_preview::docxml::is_docxml_extension(path)
    {
        return true;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if plinth_syntax::detect(name).id != "text" {
        return true;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    matches!(
        ext.as_deref(),
        Some(
            "txt"
                | "md"
                | "markdown"
                | "mdx"
                | "log"
                | "conf"
                | "cfg"
                | "ini"
                | "env"
                | "toml"
                | "json"
                | "jsonc"
                | "yaml"
                | "yml"
                | "xml"
                | "csv"
                | "tsv"
                | "rst"
                | "adoc"
                | "org"
                | "tex"
        )
    )
}

pub(super) fn visible_entry(
    entry: &DirEntry,
    hidden_entries: HiddenEntries,
    supported_only: bool,
    excludes: &Excludes,
    root: &Path,
    extra: &[PathBuf],
) -> bool {
    if hidden_entries.hides(&entry.name) {
        return false;
    }
    if supported_only && entry.kind == EntryKind::File && !is_supported_file(&entry.path) {
        return false;
    }
    if excludes.patterns.is_empty() {
        return true;
    }
    let relative = extra
        .iter()
        .map(PathBuf::as_path)
        .chain(std::iter::once(root))
        .find_map(|dir| entry.path.strip_prefix(dir).ok());
    !relative.is_some_and(|p| {
        !p.as_os_str().is_empty() && excludes.matches(p, entry.kind == EntryKind::Dir)
    })
}

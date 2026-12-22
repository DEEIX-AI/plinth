//! 将内容或文件名的匹配附上工作区路径。

use super::*;

/// 构造一个文件的结果；没有匹配时返回 `None`。
pub(super) fn file_result(
    (root, extra): (&Path, &[(String, PathBuf)]),
    path: &Path,
    matches: Vec<LineMatch>,
    lossy: bool,
    source: SearchVersion,
) -> Option<FileResult> {
    if matches.is_empty() {
        return None;
    }

    Some(FileResult {
        source,
        open_document: None,
        path: path.to_path_buf(),
        relative: crate::workspace::tree::labelled_path(root, extra, path),
        matches,
        lossy,
    })
}

pub(super) fn name_result(
    (root, extra): (&Path, &[(String, PathBuf)]),
    matcher: &Matcher,
    path: &Path,
) -> Option<FileResult> {
    let name = path.file_name()?.to_string_lossy();
    (matcher
        .find_all(&name, |_, _| ControlFlow::Break(()))
        .is_break()
        && plinth_backend::fs::is_file(path))
    .then(|| FileResult {
        source: SearchVersion::Unversioned,
        open_document: None,
        path: path.to_path_buf(),
        relative: crate::workspace::tree::labelled_path(root, extra, path),
        matches: Vec::new(),
        lossy: false,
    })
}

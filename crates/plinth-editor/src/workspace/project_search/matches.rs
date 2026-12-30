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

impl FileResult {
    /// 读取第 `index` 处匹配所在的完整原文行，不带换行。原文与搜索预览不符时返回 `None`。
    pub fn match_line(&self, index: usize, editor: &crate::Editor) -> Option<String> {
        let found = self.matches.get(index)?;
        // 只搜打开的文档时，关闭标签后不能改读同名文件。
        let document = match self.open_document {
            Some(id) => Some(editor.document(id)?),
            None => editor
                .documents
                .iter()
                .find(|doc| doc.path.as_deref() == Some(&self.path) && !doc.is_pending()),
        };
        let mut result = None;
        if let Some(doc) = document {
            // 行号已失效或大文件只能提供截断的行时，不复制部分内容。
            doc.text()
                .visit_short_lines(found.line, usize::MAX, |_, _, line| {
                    result = line.map(str::to_owned);
                    ControlFlow::Break(())
                });
        } else {
            let bytes = plinth_backend::fs::read(&self.path).ok()?;
            let (text, _) = crate::encoding::decode_unknown(&bytes);
            let _ = plinth_search::for_each_line(&text, 0, true, |n, line| {
                if n == found.line {
                    result = Some(line.to_owned());
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            });
        }
        let line = result?;

        // 即使行号仍存在，也可能指向别的内容。跨行匹配的预览只取首行。
        let slice = ropey::RopeSlice::from(line.as_str());
        if found.cols.start > slice.len_chars() {
            return None;
        }
        let start = slice.char_to_byte(found.cols.start);
        let end = slice.char_to_byte(found.cols.end.min(slice.len_chars()));
        let (preview, highlight) = plinth_search::match_preview(&line, start, end);
        (preview == found.preview && highlight == found.highlight).then_some(line)
    }
}

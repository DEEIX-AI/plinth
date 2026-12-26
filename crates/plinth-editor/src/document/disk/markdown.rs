//! 仅对预算内的本地 UTF-8 Markdown 放宽分段读取阈值。

use std::io::{self, Read};
use std::path::Path;

use plinth_backend::fs::Opened;
use ropey::Rope;

use super::{
    Content, Encoding, FileRevision, LineEnding, Loaded, LoadedRevision, ReadProgress, version,
};
use crate::markdown_budget;

/// 用同一个文件句柄试读，超出预算或不是 UTF-8 时仍交给原来的分段读取路径。
pub(super) fn try_load(
    path: &Path,
    opened: &mut Opened,
    chosen: Option<Encoding>,
    progress: Option<&ReadProgress>,
) -> io::Result<Option<Loaded>> {
    let metadata = opened.metadata;
    if !markdown_budget::is_candidate(metadata.len)
        || !metadata.is_file()
        || !plinth_preview::markdown::is_markdown(path)
        || plinth_backend::is_remote(path)
    {
        return Ok(None);
    }

    // 限制读取期间文件增长带来的分配，不将截断的内容当作可保存的全文。
    let mut bytes = Vec::with_capacity(metadata.len as usize + 1);
    opened
        .reader()?
        .take(metadata.len + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != metadata.len {
        return Err(version::changed());
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok(None);
    };
    if !markdown_budget::allows(text) {
        return Ok(None);
    }
    if let Some(progress) = progress {
        progress.add(metadata.len);
    }

    // 与普通文件一致，显式按无 BOM 的 UTF-8 重开时，开头的 U+FEFF 属于正文。
    let (text, encoding) = match (text.strip_prefix('\u{feff}'), chosen) {
        (Some(body), None | Some(Encoding::Utf8Bom)) => (body, Encoding::Utf8Bom),
        _ => (text, chosen.unwrap_or(Encoding::Utf8)),
    };
    let rope = Rope::from_str(text);
    Ok(Some(Loaded {
        line_ending: LineEnding::detect(&rope),
        text: Content::Rope(rope),
        encoding,
        metadata,
        disk_revision: LoadedRevision::Verified(FileRevision::of(&bytes)),
    }))
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::test_util::scratch;
    use std::fs;

    fn prose() -> String {
        let paragraph = format!("{}\r\n\r\n", "这是一段普通中文正文。".repeat(24));
        paragraph.repeat(LARGE_FILE as usize / paragraph.len() + 1)
    }

    #[test]
    fn editable_markdown_preserves_bom_and_crlf_on_save_and_reopen() {
        let path = scratch("save").join("note.md");
        let mut text = prose();
        text.insert(0, '\u{feff}');
        fs::write(&path, &text).unwrap();

        let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
        assert!(!doc.is_large() && !doc.readonly);
        assert_eq!(doc.encoding, Encoding::Utf8Bom);
        assert_eq!(doc.line_ending, LineEnding::CrLf);
        assert!(doc.set_preview_mode(PreviewMode::Preview));
        doc.execute(Command::Insert("新".into()), 10, 4);
        assert!(doc.is_dirty());
        doc.save().unwrap();
        text.insert(UTF8_BOM.len(), '新');
        assert!(fs::read(&path).unwrap() == text.as_bytes());
        assert!(!doc.is_dirty());

        doc.reopen_with_encoding(Encoding::Utf8Bom).unwrap();
        assert!(!doc.is_large() && !doc.readonly);
        assert_eq!(doc.preview_mode(), PreviewMode::Preview);
        assert_eq!(doc.text_range(0, 2).unwrap(), "新这");
    }

    #[test]
    fn external_edit_cannot_be_overwritten_by_an_editable_markdown_buffer() {
        let path = scratch("conflict").join("note.markdown");
        fs::write(&path, prose()).unwrap();
        let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
        assert!(!doc.is_large() && doc.can_preview());
        doc.execute(Command::Insert("本地".into()), 10, 4);
        fs::write(&path, "外部").unwrap();
        assert!(doc.save().is_err());
        assert!(doc.is_dirty() && doc.in_conflict());
        assert_eq!(doc.text_range(0, 2).unwrap(), "本地");
        assert_eq!(fs::read_to_string(&path).unwrap(), "外部");
    }

    #[test]
    fn reloading_overlong_markdown_leaves_preview_and_split_for_source() {
        let path = scratch("fallback").join("note.md");
        for mode in [PreviewMode::Preview, PreviewMode::Split] {
            fs::write(&path, "# Title").unwrap();
            let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
            assert!(doc.set_preview_mode(mode));
            fs::write(&path, vec![b'x'; LARGE_FILE as usize + 1]).unwrap();
            assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Reloaded);
            assert!(doc.is_large() && doc.readonly);
            assert!(doc.shows_text() && !doc.split && !doc.can_preview());
            assert_eq!(doc.preview_mode(), PreviewMode::Source);
        }
    }

    #[test]
    fn ordinary_text_and_invalid_utf8_keep_the_large_file_reader() {
        let path = scratch("source").join("note.txt");
        let mut text = prose().into_bytes();
        fs::write(&path, &text).unwrap();
        assert!(
            Document::open(DocumentId(1), path.clone())
                .unwrap()
                .is_large()
        );

        let path = path.with_extension("md");
        text.push(0xff);
        fs::write(&path, text).unwrap();
        let loaded = load_as(&path, Encoding::Utf8).unwrap();
        assert!(loaded.text.is_large());
        assert_eq!(loaded.encoding, Encoding::Lossy);
    }
}

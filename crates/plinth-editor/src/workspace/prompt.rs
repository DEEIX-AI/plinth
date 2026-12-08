//! Gather local, non-ignored text files for a bounded clipboard export.

use std::fmt::Write as _;
use std::io::{self, Read};
use std::path::Path;

use crate::document::encoding;
use crate::document::looks_binary;

use super::tree::walker;

/// A Markdown bundle of text files from one folder.
#[derive(Debug)]
pub struct FolderPrompt {
    /// Relative file names with fenced contents.
    pub text: String,
    /// Number of files copied into the bundle.
    pub files: usize,
    /// Whether the file-count or byte-size budget stopped the export.
    pub limited: bool,
}

/// Read ordinary files with the same ignore rules as workspace search.
///
/// Unreadable, binary, and oversized entries are skipped. Symlinks and online-only cloud
/// placeholders do not contribute content.
pub fn folder_prompt(folder: &Path) -> FolderPrompt {
    const FILE_BYTES: u64 = 128 << 10;
    const TOTAL_BYTES: usize = 1 << 20;
    const FILES: usize = 128;
    let mut text = String::new();
    let mut files = 0;
    let mut limited = false;
    for entry in walker(folder)
        .hidden(true)
        .sort_by_file_name(|a, b| a.cmp(b))
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
    {
        let path = entry.path();
        if plinth_backend::fs::symlink_metadata(path).is_ok_and(|m| m.cloud_placeholder) {
            continue;
        }
        let Some(bytes) = read_small(path, FILE_BYTES).ok() else {
            continue;
        };
        if bytes.is_empty() || looks_binary(&bytes) {
            continue;
        }
        let decoded = encoding::decode(&bytes);
        if decoded.lossy() {
            continue;
        }
        let source = decoded.text;
        if files == FILES || text.len() + source.len() > TOTAL_BYTES {
            limited = true;
            break;
        }
        let name = path.strip_prefix(folder).unwrap_or(path).to_string_lossy();
        let name = name.replace(['\r', '\n'], " ");
        let fence_len = source.split(|c| c != '`').map(str::len).max().unwrap_or(0) + 1;
        let fence = "`".repeat(fence_len.max(3));
        let _ = writeln!(
            text,
            "## {name}\n\n{fence}\n{}{fence}\n",
            if source.ends_with('\n') {
                source.into_owned()
            } else {
                format!("{source}\n")
            }
        );
        files += 1;
    }
    FolderPrompt {
        text,
        files,
        limited,
    }
}

fn read_small(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    let mut opened = plinth_backend::fs::open(path, 0)?;
    if opened.metadata.len > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    opened.reader()?.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

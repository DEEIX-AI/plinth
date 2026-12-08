//! Helpers for preserving document EOL style, UTF-8 BOM, and read-only file protection on CLI
//! writes.

use std::io::{self, ErrorKind};
use std::path::Path;

use plinth_config::files::write_atomic_bytes;
use plinth_core::LineEnding;
use plinth_core::diff::{line_hunks, lines};

/// UTF-8 Byte Order Mark scalar value.
const UTF8_BOM: char = '\u{feff}';

/// Dominant line-ending summary detected from an existing document body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DetectedEol {
    dominant: LineEnding,
    mixed: bool,
}

/// Detect the line-ending style of `text` using the same precedence as `plinth_core::LineEnding`.
///
/// Returns `None` when the text contains no line breaks at all.
fn detect_line_ending(text: &str) -> Option<DetectedEol> {
    let bytes = text.as_bytes();
    let mut crlf = 0usize;
    let mut lf = 0usize;
    let mut cr = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                if bytes.get(i + 1) == Some(&b'\n') {
                    crlf += 1;
                    i += 2;
                } else {
                    cr += 1;
                    i += 1;
                }
            }
            b'\n' => {
                lf += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }

    let kinds = usize::from(crlf > 0) + usize::from(lf > 0) + usize::from(cr > 0);
    if kinds == 0 {
        return None;
    }

    let dominant = if crlf > lf && crlf >= cr {
        LineEnding::CrLf
    } else if cr > lf && cr > crlf {
        LineEnding::Cr
    } else {
        LineEnding::Lf
    };
    Some(DetectedEol {
        dominant,
        mixed: kinds > 1,
    })
}

/// Split `text` into `(body, eol)` slices using the exact line boundaries of `line_hunks`.
fn split_lines_with_eol(text: &str) -> Vec<(&str, &str)> {
    lines(text)
        .into_iter()
        .map(|line| {
            let eol_len = if line.ends_with("\r\n") {
                2
            } else if line.ends_with('\n') || line.ends_with('\r') {
                1
            } else {
                0
            };
            line.split_at(line.len() - eol_len)
        })
        .collect()
}

/// Replace every bare `\n` (not preceded by `\r`) with `\r\n`, leaving existing `\r\n` untouched.
fn normalize_bare_lf_to_crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut prev_cr = false;
    for ch in text.chars() {
        if ch == '\n' && !prev_cr {
            out.push('\r');
        }
        out.push(ch);
        prev_cr = ch == '\r';
    }
    out
}

/// Replace every `\n` in an LF-only string with `eol`.
fn apply_eol_to_lf_text(text: &str, eol: LineEnding) -> String {
    match eol {
        LineEnding::Lf => text.to_owned(),
        LineEnding::CrLf => text.replace('\n', "\r\n"),
        LineEnding::Cr => text.replace('\n', "\r"),
    }
}

/// Preserve each untouched line's original line ending when updating a mixed-EOL file with LF
/// input, applying `dominant` to changed or inserted lines.
fn preserve_mixed_eol(old_body: &str, new_body: &str, dominant: LineEnding) -> String {
    let old_lines = split_lines_with_eol(old_body);
    let new_lines = split_lines_with_eol(new_body);
    let hunks = line_hunks(old_body, new_body);

    let mut out = String::with_capacity(new_body.len() + 16);
    let mut old_idx = 0usize;
    let mut new_idx = 0usize;

    let push_unchanged = |out: &mut String, old_idx: &mut usize, new_idx: &mut usize| {
        let (body, new_eol) = new_lines[*new_idx];
        let old_eol = old_lines[*old_idx].1;
        out.push_str(body);
        if !new_eol.is_empty() {
            out.push_str(if old_eol.is_empty() {
                dominant.as_str()
            } else {
                old_eol
            });
        }
        *old_idx += 1;
        *new_idx += 1;
    };

    for hunk in hunks {
        while old_idx < hunk.old.start && new_idx < hunk.new.start {
            push_unchanged(&mut out, &mut old_idx, &mut new_idx);
        }
        for &(body, new_eol) in &new_lines[hunk.new.clone()] {
            out.push_str(body);
            if !new_eol.is_empty() {
                out.push_str(dominant.as_str());
            }
        }
        old_idx = hunk.old.end;
        new_idx = hunk.new.end;
    }

    while old_idx < old_lines.len() && new_idx < new_lines.len() {
        push_unchanged(&mut out, &mut old_idx, &mut new_idx);
    }
    for &(body, new_eol) in &new_lines[new_idx..] {
        out.push_str(body);
        if !new_eol.is_empty() {
            out.push_str(dominant.as_str());
        }
    }

    out
}

/// Format `new_text` so it preserves an existing file's UTF-8 BOM and line-ending style.
///
/// New files (`old_text` is `None`) are written as provided. When `old_text` is `Some`, an
/// existing UTF-8 BOM is preserved without duplicating it, and LF input is adapted to match the
/// original file's line endings.
pub fn preserve_document_format(old_text: Option<&str>, new_text: &str) -> String {
    let Some(old_text) = old_text else {
        return new_text.to_owned();
    };

    let old_has_bom = old_text.starts_with(UTF8_BOM);
    let old_body = old_text.strip_prefix(UTF8_BOM).unwrap_or(old_text);
    let new_has_bom = new_text.starts_with(UTF8_BOM);
    let new_body = new_text.strip_prefix(UTF8_BOM).unwrap_or(new_text);

    let formatted_body = match detect_line_ending(old_body) {
        None => new_body.to_owned(),
        Some(DetectedEol {
            dominant: LineEnding::Lf,
            mixed: false,
        }) => new_body.to_owned(),
        Some(DetectedEol { dominant, mixed }) => {
            if !new_body.contains('\r') {
                if mixed {
                    preserve_mixed_eol(old_body, new_body, dominant)
                } else {
                    apply_eol_to_lf_text(new_body, dominant)
                }
            } else if dominant == LineEnding::CrLf {
                normalize_bare_lf_to_crlf(new_body)
            } else {
                new_body.to_owned()
            }
        }
    };

    if old_has_bom || new_has_bom {
        let mut out = String::with_capacity(UTF8_BOM.len_utf8() + formatted_body.len());
        out.push(UTF8_BOM);
        out.push_str(&formatted_body);
        out
    } else {
        formatted_body
    }
}

/// Reject writes targeting an existing read-only file before atomic replacement.
///
/// On Unix, renaming a temporary file over an existing file only checks write permission on the
/// parent directory, not on the target file itself. Checking the target's read-only permission bit
/// aligns CLI writes with the GUI save path.
pub fn ensure_writable(path: &Path, display_name: &str) -> io::Result<()> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.permissions().readonly() => Err(io::Error::new(
            ErrorKind::PermissionDenied,
            format!("file is read-only: {display_name}"),
        )),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

/// Atomically write document bytes after verifying the target is not read-only.
pub fn write_document_atomic(path: &Path, display_name: &str, bytes: &[u8]) -> io::Result<()> {
    ensure_writable(path, display_name)?;
    write_atomic_bytes(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_crlf_when_new_text_uses_lf() {
        let old = "line1\r\nline2\r\n";
        let new = "line1\nline2\nline3";
        assert_eq!(
            preserve_document_format(Some(old), new),
            "line1\r\nline2\r\nline3"
        );
    }

    #[test]
    fn preserves_utf8_bom_and_crlf_without_duplicating_either() {
        let old = "\u{feff}line1\r\nline2\r\n";
        assert_eq!(
            preserve_document_format(Some(old), "line1\nline2\nline3"),
            "\u{feff}line1\r\nline2\r\nline3"
        );
        assert_eq!(
            preserve_document_format(Some(old), "\u{feff}line1\r\nline2\r\nline3"),
            "\u{feff}line1\r\nline2\r\nline3"
        );
        assert_eq!(
            preserve_document_format(Some(old), "\u{feff}line1\r\nline2\nline3"),
            "\u{feff}line1\r\nline2\r\nline3"
        );
    }

    #[test]
    fn preserves_cr_and_mixed_line_endings() {
        assert_eq!(
            preserve_document_format(Some("a\rb\r"), "a\nb\nc"),
            "a\rb\rc"
        );
        assert_eq!(
            preserve_document_format(Some("a\r\nb\nc\r\n"), "a\nb\nc\nd\n"),
            "a\r\nb\nc\r\nd\r\n"
        );
    }

    #[test]
    fn keeps_new_file_and_pure_lf_unchanged() {
        assert_eq!(
            preserve_document_format(None, "line1\nline2\n"),
            "line1\nline2\n"
        );
        assert_eq!(
            preserve_document_format(Some("line1\nline2\n"), "line1\nline2\nline3\n"),
            "line1\nline2\nline3\n"
        );
        assert_eq!(
            preserve_document_format(Some("single-line"), "a\nb\n"),
            "a\nb\n"
        );
    }
}

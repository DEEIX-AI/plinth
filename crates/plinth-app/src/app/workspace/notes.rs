//! 工作区中可供笔记索引使用的条目和搜索结果的 Markdown 摘要。

use plinth_editor::{DirEntry, EntryKind, list_dir};
use plinth_preview::markdown::{self, Align, Block, IMAGE_MARK, is_markdown};
use std::io;
use std::path::{Path, PathBuf};
use unicode_segmentation::UnicodeSegmentation;

const PREVIEW_LINES: usize = 14;
const LINE_CHARS: usize = 200;
const PREVIEW_TABLE_ROWS: usize = 3;
const PREVIEW_TABLE_COLUMNS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PreviewLine {
    Text(String),
    Heading(String),
    List(String),
    Quote(String),
    Code(String),
    Table(Box<PreviewTable>),
    Rule,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreviewTable {
    pub(crate) aligns: Vec<Align>,
    pub(crate) rows: Vec<Vec<String>>,
    pub(crate) header: bool,
    pub(crate) more_rows: bool,
    pub(crate) more_columns: bool,
}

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

/// 反向链接与移动改写共用可见笔记名，是否读取正文由调用方决定。
pub(super) fn visit_markdown_paths(root: &Path, mut visit: impl FnMut(PathBuf)) {
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in entries(&dir).unwrap_or_default() {
            if entry.kind == EntryKind::Dir {
                dirs.push(entry.path);
            } else {
                visit(entry.path);
            }
        }
    }
}

pub(crate) fn preview_lines(text: &str) -> Vec<PreviewLine> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.split_inclusive('\n');
    let mut skip = 0;
    if let Some(first) = lines.next().filter(|line| line.trim() == "---") {
        let mut end = first.len();
        for line in lines {
            end += line.len();
            if matches!(line.trim(), "---" | "...") {
                skip = end;
                break;
            }
        }
    }
    let md = markdown::parse(&text[skip..]);
    let mut out = Vec::new();
    let mut remaining = PREVIEW_LINES;
    collect_lines(&md.blocks, &mut out, &mut remaining, 0);
    out
}

fn preview_text(text: &str) -> String {
    let mut text = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    text.retain(|c| c != IMAGE_MARK && !c.is_control());
    if let Some((end, _)) = text.grapheme_indices(true).nth(LINE_CHARS) {
        text.truncate(end);
        text.push('…');
    }
    text
}

fn collect_lines(
    blocks: &[Block],
    out: &mut Vec<PreviewLine>,
    remaining: &mut usize,
    depth: usize,
) {
    if depth >= 5 {
        return;
    }
    for block in blocks {
        if *remaining == 0 {
            return;
        }
        let mut push = |text: &str, kind: fn(String) -> PreviewLine| {
            let text = preview_text(text);
            if !text.trim().is_empty() && *remaining > 0 {
                out.push(kind(text));
                *remaining -= 1;
            }
        };
        match block {
            Block::Paragraph(text) => push(&text.text, PreviewLine::Text),
            Block::Heading(_, text) => push(&text.text, PreviewLine::Heading),
            Block::Code { text, .. } => {
                for line in text.lines().take(3) {
                    push(line, PreviewLine::Code);
                }
            }
            Block::Quote(_, children) => {
                let from = out.len();
                collect_lines(children, out, remaining, depth + 1);
                for line in &mut out[from..] {
                    if let PreviewLine::Text(text) = line {
                        *line = PreviewLine::Quote(std::mem::take(text));
                    }
                }
            }
            Block::List(_, items) => {
                for item in items.iter().take(5) {
                    let from = out.len();
                    collect_lines(&item.blocks, out, remaining, depth + 1);
                    if let Some(line @ PreviewLine::Text(_)) = out.get_mut(from)
                        && let PreviewLine::Text(text) = line
                    {
                        *line = PreviewLine::List(std::mem::take(text));
                    }
                }
            }
            Block::Table(aligns, rows, header) => {
                let columns = rows
                    .iter()
                    .map(Vec::len)
                    .max()
                    .unwrap_or(0)
                    .max(aligns.len());
                let shown = columns.min(PREVIEW_TABLE_COLUMNS);
                if shown > 0 && !rows.is_empty() {
                    let count = rows.len().min(PREVIEW_TABLE_ROWS).min(*remaining);
                    out.push(PreviewLine::Table(Box::new(PreviewTable {
                        aligns: (0..shown)
                            .map(|i| aligns.get(i).copied().unwrap_or_default())
                            .collect(),
                        rows: rows[..count]
                            .iter()
                            .map(|row| {
                                row.iter()
                                    .take(shown)
                                    .map(|c| preview_text(&c.text))
                                    .collect()
                            })
                            .collect(),
                        header: *header,
                        more_rows: rows.len() > count,
                        more_columns: columns > shown,
                    })));
                    *remaining -= count;
                }
            }
            Block::Rule(_) => {
                out.push(PreviewLine::Rule);
                *remaining -= 1;
            }
            Block::Math(text, _) => push(text, PreviewLine::Code),
            Block::Details { summary, .. } => push(&summary.text, PreviewLine::Heading),
            Block::Footnote(..) => {}
        }
    }
}

//! 快速打开（⌘P）的跨文件 Markdown 标题检索与工作区目录收集。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use plinth_editor::symbols::{SymbolKind, symbols};
use ropey::Rope;

use crate::app::App;
use crate::app::input::palette::{needle, rate};

/// 跨文件扫描的最大 Markdown 文件数与单文件体积上限（1 MiB）。
const MAX_HEADING_FILES: usize = 200;
const MAX_HEADING_FILE_BYTES: u64 = 1024 * 1024;

/// 快速打开中命中的一条跨文件标题结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HeadingHit {
    pub path: PathBuf,
    pub relative: String,
    pub heading: String,
    pub level: u8,
    pub line: usize,
    pub col: usize,
}

fn canonical_or_self(path: &Path) -> PathBuf {
    plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn is_markdown_file(path: &Path) -> bool {
    plinth_preview::markdown::is_markdown(path)
}

/// 按 `query`（格式 `file#heading` 或 `#heading`）搜索工作区与已打开 Markdown 文档的标题。
pub(crate) fn search_workspace_headings(app: &App, query: &str) -> Vec<HeadingHit> {
    let (file_part, heading_part) = query.split_once('#').unwrap_or(("", query));
    let file_needle = needle(file_part.trim());
    let head_needle = needle(heading_part.trim());
    let root = app.editor.root();
    let md_lang = plinth_syntax::detect("note.md");

    let mut open_buffers: HashMap<PathBuf, (String, Rope)> = HashMap::new();
    for doc in &app.editor.documents {
        let Some(path) = doc.path.as_deref().filter(|p| is_markdown_file(p)) else {
            continue;
        };
        let Some(rope) = doc.text().rope() else {
            continue;
        };
        let canonical = canonical_or_self(path);
        let rel = root
            .and_then(|r| {
                canonical
                    .strip_prefix(r)
                    .ok()
                    .or_else(|| path.strip_prefix(r).ok())
            })
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| plinth_editor::display_name(path).into_owned());
        if !app
            .overlays
            .picker
            .index
            .is_excluded(Path::new(&rel), false)
        {
            open_buffers.insert(canonical, (rel, rope.clone()));
        }
    }

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();
    for (canon, (rel, _)) in &open_buffers {
        seen.insert(canon.clone());
        candidates.push((canon.clone(), rel.clone()));
    }

    let index = &app.overlays.picker.index;
    for i in 0..index.len() {
        if candidates.len() >= MAX_HEADING_FILES {
            break;
        }
        if !index.is_allowed(i) {
            continue;
        }
        let Some(file) = index.file(i) else {
            continue;
        };
        let Some(abs) = index.absolute(i) else {
            continue;
        };
        if !is_markdown_file(&abs) {
            continue;
        }
        let canon = canonical_or_self(&abs);
        if seen.insert(canon.clone()) {
            candidates.push((canon, file.path.to_owned()));
        }
    }

    let mut scored: Vec<(u32, u32, u8, usize, HeadingHit)> = Vec::new();
    for (path, relative) in candidates {
        let file_score = if file_needle.is_empty() {
            0
        } else if let Some(score) = rate(&file_needle, &relative) {
            score
        } else {
            continue;
        };

        let extracted = if let Some((_, rope)) = open_buffers.get(&path) {
            symbols(rope, md_lang)
        } else {
            let Ok(meta) = plinth_backend::fs::metadata(&path) else {
                continue;
            };
            if meta.len > MAX_HEADING_FILE_BYTES {
                continue;
            }
            let Ok(text) = plinth_backend::fs::read_to_string(&path) else {
                continue;
            };
            symbols(&Rope::from_str(&text), md_lang)
        };

        for sym in extracted {
            if sym.kind != SymbolKind::Heading {
                continue;
            }
            let head_score = if head_needle.is_empty() {
                0
            } else if let Some(score) = rate(&head_needle, &sym.name) {
                score
            } else {
                continue;
            };
            let order = scored.len();
            scored.push((
                head_score,
                file_score,
                sym.heading,
                order,
                HeadingHit {
                    path: path.clone(),
                    relative: relative.clone(),
                    heading: sym.name,
                    level: sym.heading,
                    line: sym.line,
                    col: sym.col,
                },
            ));
        }
    }

    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
    });
    scored.truncate(plinth_editor::PICKER_MAX_RESULTS);
    scored.into_iter().map(|(_, _, _, _, hit)| hit).collect()
}

/// 从工作区索引和目录树收集匹配的文件夹列表，返回 `(绝对路径, 相对路径)`。
pub(crate) fn collect_workspace_folders(app: &App, query: &str) -> Vec<(PathBuf, String)> {
    let Some(root) = app.editor.root() else {
        return Vec::new();
    };
    let needle_chars = needle(query.trim());
    let mut dirs: HashMap<String, PathBuf> = HashMap::new();

    let index = &app.overlays.picker.index;
    for i in 0..index.len() {
        if !index.is_allowed(i) {
            continue;
        }
        let Some(file) = index.file(i) else {
            continue;
        };
        let mut cur = file.path;
        while let Some((parent, _)) = cur.rsplit_once('/') {
            if parent.is_empty() {
                break;
            }
            dirs.entry(parent.to_owned()).or_insert_with(|| {
                let native = parent.replace('/', std::path::MAIN_SEPARATOR_STR);
                root.join(native)
            });
            cur = parent;
        }
    }

    if let Some(ws) = &app.editor.workspace {
        for row in ws.rows() {
            if row.kind == plinth_editor::EntryKind::Dir
                && let Ok(rel) = row.path.strip_prefix(root)
                && !index.is_excluded(rel, true)
            {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                if !rel_str.is_empty() {
                    dirs.entry(rel_str).or_insert_with(|| row.path.clone());
                }
            }
        }
    }

    let mut ranked: Vec<(u32, usize, String, PathBuf)> = dirs
        .into_iter()
        .filter_map(|(rel, abs)| {
            let depth = rel.matches('/').count();
            if needle_chars.is_empty() {
                Some((0, depth, rel, abs))
            } else {
                rate(&needle_chars, &rel).map(|score| (score, depth, rel, abs))
            }
        })
        .collect();
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    ranked.truncate(plinth_editor::PICKER_MAX_RESULTS);
    ranked
        .into_iter()
        .map(|(_, _, rel, abs)| (abs, rel))
        .collect()
}

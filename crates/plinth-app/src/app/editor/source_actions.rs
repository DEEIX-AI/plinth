//! 源码模式交互操作：任务复选框原地切换、围栏代码块解析与快捷动作（复制 / Mermaid 预览），
//! 以及公式、Mermaid、本地图片、链接/锚点的轻量悬浮预览目标识别与有界缓存。

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use plinth_core::text::{MAX_LINE_BYTES, MAX_LINE_CHARS};
use plinth_core::{Change, EditKind, Lines, Transaction};
use plinth_editor::DocumentId;
use plinth_i18n::t;
use plinth_preview::image::Pixels;

use crate::app::preview::markdown::DiagramView;
use crate::app::{App, BackgroundJob};

/// 围栏代码块定位上限（向下与向上扫描行数）。
const FENCE_SCAN_DOWN: usize = 2048;
const FENCE_SCAN_UP: usize = 1024;
/// 块级公式 `$$…$$` / `\[…\]` 最大扫描行数。
const MATH_BLOCK_SCAN: usize = 64;
/// 悬浮预览缓存上限。
const MAX_IMAGE_CACHE: usize = 8;
const MAX_NOTE_CACHE: usize = 12;

/// 围栏代码块的结构摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FencedBlockInfo {
    pub open_line: usize,
    pub close_line: Option<usize>,
    pub lang: String,
    pub ch: char,
    pub count: usize,
}

/// 解析 `line` 是否为围栏行（至少 3 个 `` ` `` 或 `~`），返回 `(字符, 连续数量, 信息串起点)`。
pub(crate) fn parse_fence_line(chars: &[char]) -> Option<(char, usize, usize)> {
    let indent = chars.iter().take_while(|c| c.is_whitespace()).count();
    let ch = *chars.get(indent)?;
    if !matches!(ch, '`' | '~') {
        return None;
    }
    let count = chars[indent..].iter().take_while(|&&c| c == ch).count();
    (count >= 3).then_some((ch, count, indent + count))
}

fn is_closing_fence(chars: impl Iterator<Item = char>, ch: char, min_count: usize) -> bool {
    let mut chars = chars.skip_while(|c| c.is_whitespace()).peekable();
    let mut count = 0;
    while chars.next_if_eq(&ch).is_some() {
        count += 1;
    }
    count >= min_count && chars.all(char::is_whitespace)
}

fn opening_fence(text: &impl Lines, open_line: usize) -> Option<FencedBlockInfo> {
    if open_line >= text.line_count() {
        return None;
    }
    let chars: Vec<char> = text
        .line_prefix(open_line, MAX_LINE_BYTES)
        .slice()
        .chars()
        .take(MAX_LINE_CHARS)
        .collect();
    let (ch, count, info_start) = parse_fence_line(&chars)?;
    // 起始反引号围栏的信息串不能包含反引号（避免误判行内代码 ```` ```foo``` ````）。
    if ch == '`' && chars[info_start..].contains(&'`') {
        return None;
    }
    let info: String = chars[info_start..].iter().collect();
    let lang = info
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned();
    Some(FencedBlockInfo {
        open_line,
        close_line: None,
        lang,
        ch,
        count,
    })
}

/// 界面只在有限行数内定位闭合围栏。没有命中不代表代码块一直延伸到文档末尾。
pub(crate) fn fenced_block_at(text: &impl Lines, open_line: usize) -> Option<FencedBlockInfo> {
    let mut info = opening_fence(text, open_line)?;
    let limit = text
        .line_count()
        .min(open_line.saturating_add(FENCE_SCAN_DOWN));
    info.close_line = (open_line + 1..limit).find(|&line| {
        is_closing_fence(
            text.line_prefix(line, MAX_LINE_BYTES)
                .slice()
                .chars()
                .take(MAX_LINE_CHARS),
            info.ch,
            info.count,
        )
    });
    Some(info)
}

/// 从 `line` 向上回溯（最多 [`FENCE_SCAN_UP`] 行），若当前处于未闭合围栏块内部则返回起始围栏行号。
pub(crate) fn find_fence_open_above(text: &impl Lines, line: usize) -> Option<usize> {
    let start = line.saturating_sub(FENCE_SCAN_UP);
    let mut open: Option<(usize, char, usize)> = None;
    let mut buf = Vec::new();
    for at in start..=line.min(text.line_count().saturating_sub(1)) {
        buf.clear();
        buf.extend(
            text.line_prefix(at, MAX_LINE_BYTES)
                .slice()
                .chars()
                .take(MAX_LINE_CHARS),
        );
        match open {
            None => {
                if let Some((ch, count, info_start)) = parse_fence_line(&buf)
                    && (ch != '`' || !buf[info_start..].contains(&'`'))
                {
                    open = Some((at, ch, count));
                }
            }
            Some((open_line, ch, count)) => {
                if is_closing_fence(buf.iter().copied(), ch, count) {
                    if at == line {
                        return Some(open_line);
                    }
                    open = None;
                }
            }
        }
    }
    open.map(|(open_line, _, _)| open_line)
}

/// 提取围栏代码块的正文（不含首尾围栏行）。
pub(crate) fn fenced_block_body(text: &impl Lines, open_line: usize) -> Option<String> {
    let info = opening_fence(text, open_line)?;
    let mut body = String::new();
    // 提取时本就需要逐行读取，直接在同一次遍历中检查完整的闭合行。
    for line in open_line + 1..text.line_count() {
        let content = text.line_content(line);
        let slice = content.slice();
        if is_closing_fence(slice.chars(), info.ch, info.count) {
            break;
        }
        if line > open_line + 1 {
            body.push('\n');
        }
        for chunk in slice.chunks() {
            body.push_str(chunk);
        }
    }
    Some(body)
}

/// 源码预览浮层的图片缩略图缓存状态。
#[derive(Clone)]
pub(crate) enum SourceImageThumb {
    Loading,
    Ready {
        pixels: Arc<Pixels>,
        natural: (u32, u32),
    },
    Failed,
}

/// 源码预览浮层的笔记摘要缓存状态。
#[derive(Clone)]
pub(crate) enum SourceNoteSnippet {
    Loading,
    Ready(String),
    Failed,
}

/// 源码预览浮层的目标类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SourcePreviewTarget {
    Math {
        tex: String,
        display: bool,
        anchor_line: usize,
        anchor_span: Range<usize>,
    },
    Mermaid {
        open_line: usize,
        source: String,
    },
    Image {
        alt: String,
        target: String,
        anchor_line: usize,
    },
    Link {
        label: String,
        target: String,
        is_wiki: bool,
        anchor_line: usize,
    },
}

impl SourcePreviewTarget {
    pub(crate) fn anchor_line(&self) -> usize {
        match self {
            Self::Math { anchor_line, .. }
            | Self::Image { anchor_line, .. }
            | Self::Link { anchor_line, .. } => *anchor_line,
            Self::Mermaid { open_line, .. } => *open_line,
        }
    }
}

/// 数学公式缓存键：`(tex, display, dark, base_size_bits)`。
pub(crate) type MathCacheKey = (String, bool, bool, u32);
/// Mermaid 缓存键：`(source, dark, base_size_bits)`。
pub(crate) type MermaidCacheKey = (String, bool, u32);
/// Mermaid 图表缓存条目：`(键, 排版项与宽高, 错误信息)`。
pub(crate) type MermaidCacheEntry = (
    MermaidCacheKey,
    Option<(Vec<plinth_typeset::Item>, f32, f32)>,
    Option<String>,
);

/// 源码模式轻量悬浮预览的跨帧缓存（不触发主线程阻塞）。
#[derive(Default)]
pub(crate) struct SourcePreviewCache {
    /// 用户按 `Esc` 主动收起后记录 `(doc_id, revision, line)`；移动行或修改文档时自动解除。
    pub dismissed: Option<(DocumentId, u64, usize)>,
    /// 上一帧是否实际绘制了悬浮预览卡（供 `Esc` 与像素滚屏快照检查）。
    pub last_visible: bool,
    pub math_cache: Option<(MathCacheKey, Vec<plinth_typeset::Item>, f32, f32, f32)>,
    pub mermaid_cache: Option<MermaidCacheEntry>,
    pub image_cache: Arc<Mutex<HashMap<PathBuf, SourceImageThumb>>>,
    pub note_cache: Arc<Mutex<HashMap<PathBuf, SourceNoteSnippet>>>,
}

impl SourcePreviewCache {
    pub(crate) fn is_dismissed(&self, doc_id: DocumentId, revision: u64, line: usize) -> bool {
        self.dismissed == Some((doc_id, revision, line))
    }
}

/// 检测行内位置 `(line, col)` 是否处于公式、Mermaid、图片或链接内。
pub(crate) fn detect_source_preview_target(
    text: &impl Lines,
    line: usize,
    col: usize,
    hover_only: bool,
) -> Option<SourcePreviewTarget> {
    if line >= text.line_count() {
        return None;
    }
    let line_chars: Vec<char> = text
        .line_prefix(line, MAX_LINE_BYTES)
        .slice()
        .chars()
        .take(MAX_LINE_CHARS)
        .collect();

    if hover_only {
        return detect_link_or_image_at(&line_chars, line, col);
    }

    // 1. 处于 Mermaid 围栏代码块内时优先预览整图。
    if let Some(open_line) = find_fence_open_above(text, line)
        && let Some(info) = fenced_block_at(text, open_line)
        && info.close_line.is_none_or(|close| line <= close)
    {
        if info.lang.eq_ignore_ascii_case("mermaid")
            && let Some(body) = fenced_block_body(text, open_line)
            && !body.trim().is_empty()
        {
            return Some(SourcePreviewTarget::Mermaid {
                open_line,
                source: body,
            });
        }
        return None;
    }

    // 2. 多行或单行显示公式 `$$…$$` / `\[…\]`。
    if let Some(math) = detect_display_math(text, line, col) {
        return Some(math);
    }

    // 3. 行内公式 `$…$` / `\(…\)`（跳过行内代码与转义 `\$`）。
    if let Some(math) = detect_inline_math(&line_chars, line, col) {
        return Some(math);
    }

    // 4. 图片或链接。
    detect_link_or_image_at(&line_chars, line, col)
}

fn detect_display_math(text: &impl Lines, line: usize, col: usize) -> Option<SourcePreviewTarget> {
    let line_chars: Vec<char> = text
        .line_prefix(line, MAX_LINE_BYTES)
        .slice()
        .chars()
        .take(MAX_LINE_CHARS)
        .collect();

    // 单行 `$$ ... $$`
    if let Some(t) = detect_delimited_on_line(&line_chars, col, "$$", "$$", true) {
        let tex: String = line_chars[t.start + 2..t.end - 2].iter().collect();
        if !tex.trim().is_empty() {
            return Some(SourcePreviewTarget::Math {
                tex: tex.trim().to_owned(),
                display: true,
                anchor_line: line,
                anchor_span: t,
            });
        }
    }
    // 单行 `\[ ... \]`
    if let Some(t) = detect_delimited_on_line(&line_chars, col, "\\[", "\\]", true) {
        let tex: String = line_chars[t.start + 2..t.end - 2].iter().collect();
        if !tex.trim().is_empty() {
            return Some(SourcePreviewTarget::Math {
                tex: tex.trim().to_owned(),
                display: true,
                anchor_line: line,
                anchor_span: t,
            });
        }
    }

    // 多行 `$$` ... `$$` 块
    let trimmed_eq = |l: usize, delim: &str| {
        text.line_prefix(l, MAX_LINE_BYTES)
            .slice()
            .chars()
            .collect::<String>()
            .trim()
            == delim
    };
    let start_scan = line.saturating_sub(MATH_BLOCK_SCAN);
    let mut open: Option<usize> = None;
    for l in start_scan..=line {
        if trimmed_eq(l, "$$") {
            if open.is_some() {
                if l == line {
                    break;
                }
                open = None;
            } else {
                open = Some(l);
            }
        }
    }
    let open_line = open?;
    let end_limit = text.line_count().min(open_line + MATH_BLOCK_SCAN + 1);
    let close_line = ((open_line + 1)..end_limit).find(|&l| trimmed_eq(l, "$$"))?;
    if line < open_line || line > close_line {
        return None;
    }
    let mut tex = String::new();
    for l in (open_line + 1)..close_line {
        if l > open_line + 1 {
            tex.push('\n');
        }
        tex.push_str(&text.line_content(l).slice().to_string());
    }
    let trimmed = tex.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(SourcePreviewTarget::Math {
        tex: trimmed.to_owned(),
        display: true,
        anchor_line: line,
        anchor_span: 0..line_chars.len(),
    })
}

fn detect_inline_math(chars: &[char], line: usize, col: usize) -> Option<SourcePreviewTarget> {
    if let Some(span) = detect_delimited_on_line(chars, col, "\\(", "\\)", false) {
        let tex: String = chars[span.start + 2..span.end - 2].iter().collect();
        if !tex.trim().is_empty() {
            return Some(SourcePreviewTarget::Math {
                tex: tex.trim().to_owned(),
                display: false,
                anchor_line: line,
                anchor_span: span,
            });
        }
    }
    let mut i = 0usize;
    let mut in_code = false;
    let mut code_ticks = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            let run = chars[i..].iter().take_while(|&&c| c == '`').count();
            if !in_code {
                in_code = true;
                code_ticks = run;
            } else if run == code_ticks {
                in_code = false;
            }
            i += run;
            continue;
        }
        if !in_code && chars[i] == '$' && chars.get(i + 1) != Some(&'$') {
            let start = i;
            let mut k = i + 1;
            let mut close = None;
            while k < chars.len() {
                if chars[k] == '\\' && k + 1 < chars.len() {
                    k += 2;
                    continue;
                }
                if chars[k] == '$' && chars.get(k + 1) != Some(&'$') {
                    close = Some(k);
                    break;
                }
                k += 1;
            }
            if let Some(end_dollar) = close {
                let end = end_dollar + 1;
                if col >= start && col <= end {
                    let tex: String = chars[start + 1..end_dollar].iter().collect();
                    let t = tex.trim();
                    if !t.is_empty()
                        && !chars[start + 1].is_whitespace()
                        && !chars[end_dollar - 1].is_whitespace()
                    {
                        return Some(SourcePreviewTarget::Math {
                            tex: t.to_owned(),
                            display: false,
                            anchor_line: line,
                            anchor_span: start..end,
                        });
                    }
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    None
}

fn detect_delimited_on_line(
    chars: &[char],
    col: usize,
    open: &str,
    close: &str,
    allow_ws: bool,
) -> Option<Range<usize>> {
    let o: Vec<char> = open.chars().collect();
    let c: Vec<char> = close.chars().collect();
    let mut i = 0usize;
    while i + o.len() <= chars.len() {
        if chars[i..i + o.len()] == o[..] {
            let mut k = i + o.len();
            while k + c.len() <= chars.len() {
                if chars[k..k + c.len()] == c[..] {
                    let end = k + c.len();
                    if col >= i && col <= end && (allow_ws || k > i + o.len()) {
                        return Some(i..end);
                    }
                    i = end;
                    break;
                }
                k += 1;
            }
            if k + c.len() > chars.len() {
                break;
            }
            continue;
        }
        i += 1;
    }
    None
}

/// 检测行内光标/悬停处是否命中 `![alt](url)`、`![[img]]`、`[text](url)` 或 `[[note|alias]]`。
pub(crate) fn detect_link_or_image_at(
    chars: &[char],
    line: usize,
    col: usize,
) -> Option<SourcePreviewTarget> {
    let mut i = 0usize;
    let mut in_code = false;
    let mut code_ticks = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            let run = chars[i..].iter().take_while(|&&c| c == '`').count();
            if !in_code {
                in_code = true;
                code_ticks = run;
            } else if run == code_ticks {
                in_code = false;
            }
            i += run;
            continue;
        }
        if in_code {
            i += 1;
            continue;
        }
        let is_image = chars[i] == '!' && chars.get(i + 1) == Some(&'[');
        let bracket = if is_image { i + 1 } else { i };
        if chars.get(bracket) == Some(&'[') {
            // 双链 `[[...]]` 或嵌入 `![[...]]`
            if chars.get(bracket + 1) == Some(&'[')
                && let Some(rel_close) = find_seq(&chars[bracket + 2..], &[']', ']'])
            {
                let inner_end = bracket + 2 + rel_close;
                let end = inner_end + 2;
                if col >= i && col <= end {
                    let inner: String = chars[bracket + 2..inner_end].iter().collect();
                    let (target, label) = match inner.split_once('|') {
                        Some((t, alias)) => (t.trim(), alias.trim()),
                        None => (inner.trim(), inner.trim()),
                    };
                    if !target.is_empty() {
                        return Some(if is_image {
                            SourcePreviewTarget::Image {
                                alt: label.to_owned(),
                                target: target.to_owned(),
                                anchor_line: line,
                            }
                        } else {
                            SourcePreviewTarget::Link {
                                label: label.to_owned(),
                                target: target.to_owned(),
                                is_wiki: true,
                                anchor_line: line,
                            }
                        });
                    }
                }
                i = end;
                continue;
            }
            // 标准 `[label](target)` 或 `![alt](target)`
            if let Some(rel_rb) = chars[bracket + 1..].iter().position(|&ch| ch == ']') {
                let rb = bracket + 1 + rel_rb;
                if chars.get(rb + 1) == Some(&'(')
                    && let Some(rel_rp) = chars[rb + 2..].iter().position(|&ch| ch == ')')
                {
                    let rp = rb + 2 + rel_rp;
                    let end = rp + 1;
                    if col >= i && col <= end {
                        let label: String = chars[bracket + 1..rb].iter().collect();
                        let raw_dest: String = chars[rb + 2..rp].iter().collect();
                        let target = raw_dest
                            .trim()
                            .trim_matches(|c| c == '<' || c == '>')
                            .split_whitespace()
                            .next()
                            .unwrap_or_default()
                            .to_owned();
                        if !target.is_empty() {
                            return Some(if is_image {
                                SourcePreviewTarget::Image {
                                    alt: label,
                                    target,
                                    anchor_line: line,
                                }
                            } else {
                                SourcePreviewTarget::Link {
                                    label,
                                    target,
                                    is_wiki: false,
                                    anchor_line: line,
                                }
                            });
                        }
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    None
}

fn find_seq(hay: &[char], needle: &[char]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// 规范化标题锚点 slug（与 GFM 风格锚点匹配一致，保留字母/数字/CJK 与连字符）。
pub(crate) fn heading_slug(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_dash = false;
    for ch in text.trim().chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            last_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    if out.ends_with('-') {
        out.pop();
    }
    out
}

/// 在当前文档内查找匹配 `#anchor` 的标题及其下方最多 2 行正文摘要。
pub(crate) fn find_heading_anchor_snippet(text: &impl Lines, anchor: &str) -> Option<String> {
    let want = heading_slug(anchor.trim_start_matches('#'));
    if want.is_empty() {
        return None;
    }
    let mut in_fence: Option<(char, usize)> = None;
    let mut buf = Vec::new();
    let count = text.line_count().min(10_000);
    for line in 0..count {
        buf.clear();
        buf.extend(
            text.line_prefix(line, MAX_LINE_BYTES)
                .slice()
                .chars()
                .take(MAX_LINE_CHARS),
        );
        match in_fence {
            None => {
                if let Some((ch, n, info_start)) = parse_fence_line(&buf)
                    && (ch != '`' || !buf[info_start..].contains(&'`'))
                {
                    in_fence = Some((ch, n));
                    continue;
                }
            }
            Some((ch, n)) => {
                if is_closing_fence(buf.iter().copied(), ch, n) {
                    in_fence = None;
                }
                continue;
            }
        }
        let hashes = buf.iter().take_while(|&&c| c == '#').count();
        if (1..=6).contains(&hashes) && buf.get(hashes).is_some_and(|c| c.is_whitespace()) {
            let title: String = buf[hashes..].iter().collect();
            let title = title.trim();
            if heading_slug(title) == want {
                let mut snippet = format!("{} {title}", "#".repeat(hashes));
                let mut added = 0;
                for body_line in (line + 1)..text.line_count().min(line + 8) {
                    let s = text.line_content(body_line).slice().to_string();
                    let t = s.trim();
                    if t.is_empty() {
                        continue;
                    }
                    if t.starts_with('#') {
                        break;
                    }
                    snippet.push('\n');
                    snippet.push_str(t);
                    added += 1;
                    if added >= 2 {
                        break;
                    }
                }
                return Some(snippet);
            }
        }
    }
    None
}

/// 解析本地图片路径（相对当前文档目录或工作区根目录）；网络地址返回 `None`。
pub(crate) fn resolve_local_image_path(
    doc_path: Option<&Path>,
    root: Option<&Path>,
    raw: &str,
) -> Option<PathBuf> {
    let target = raw.split('#').next().unwrap_or(raw).trim();
    if target.is_empty()
        || target.starts_with("http://")
        || target.starts_with("https://")
        || target.starts_with("data:")
    {
        return None;
    }
    let decoded = percent_decode(target);
    if let Some(dir) = doc_path.and_then(Path::parent) {
        let candidate = dir.join(&decoded);
        if plinth_backend::fs::is_file(&candidate) {
            return Some(candidate);
        }
    }
    if let Some(root) = root {
        let candidate = root.join(decoded.trim_start_matches('/'));
        if plinth_backend::fs::is_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// 解析 `[[wikilink]]` 或相对 `.md` 路径到本地文件。
pub(crate) fn resolve_note_link_path(
    doc_path: Option<&Path>,
    root: Option<&Path>,
    raw: &str,
    is_wiki: bool,
) -> Option<PathBuf> {
    let target = raw.split('#').next().unwrap_or(raw).trim();
    if target.is_empty()
        || target.starts_with("http://")
        || target.starts_with("https://")
        || target.starts_with("mailto:")
    {
        return None;
    }
    let decoded = percent_decode(target);
    let mut candidates = Vec::new();
    if let Some(dir) = doc_path.and_then(Path::parent) {
        candidates.push(dir.join(&decoded));
        if is_wiki && Path::new(&decoded).extension().is_none() {
            candidates.push(dir.join(format!("{decoded}.md")));
        }
    }
    if let Some(root) = root {
        let rel = decoded.trim_start_matches('/');
        candidates.push(root.join(rel));
        if is_wiki && Path::new(rel).extension().is_none() {
            candidates.push(root.join(format!("{rel}.md")));
        }
    }
    candidates
        .into_iter()
        .find(|p| plinth_backend::fs::is_file(p))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 生成供源码预览浮层使用的缩略图（保持宽高比，最大边 `max_edge` 物理像素）。
fn build_thumb(path: &Path, max_edge: u32) -> Result<(Arc<Pixels>, (u32, u32)), String> {
    let pic = plinth_preview::image::load(path)?;
    let natural = (pic.width, pic.height);
    let max_dim = pic.width.max(pic.height).max(1);
    let scale = (max_edge as f32 / max_dim as f32).min(1.0);
    let tw = (pic.width as f32 * scale).round().max(1.0) as u32;
    let th = (pic.height as f32 * scale).round().max(1.0) as u32;
    let pixels = match pic.source {
        plinth_preview::image::Source::Raster(px) => {
            if tw == px.width && th == px.height {
                px
            } else {
                plinth_preview::image::resize(&px, tw, th)
            }
        }
        plinth_preview::image::Source::Vector(drawing) => drawing.render(tw, th),
    };
    Ok((Arc::new(pixels), natural))
}

fn extract_note_snippet(text: &str) -> String {
    let mut lines = text.lines();
    let mut out = Vec::new();
    let mut in_frontmatter = false;
    if let Some(first) = lines.next() {
        let t = first.trim();
        if t == "---" || t == "+++" {
            in_frontmatter = true;
            let end_mark = t;
            for l in lines.by_ref() {
                if l.trim() == end_mark || (end_mark == "---" && l.trim() == "...") {
                    in_frontmatter = false;
                    break;
                }
            }
        } else if !t.is_empty() {
            out.push(t.to_owned());
        }
    }
    if !in_frontmatter {
        for l in lines {
            let t = l.trim();
            if t.is_empty() {
                continue;
            }
            out.push(t.to_owned());
            if out.len() >= 4 {
                break;
            }
        }
    }
    out.join("\n")
}

impl App {
    /// 原地切换 Markdown 源码中的任务复选框 `[ ]` <-> `[x]`，保留撤销栈与光标选区。
    pub(in crate::app) fn toggle_source_task(&mut self, char_pos: usize) -> bool {
        let Some(doc) = self.editor.active_mut() else {
            return false;
        };
        if doc.readonly_reason().is_some() || !doc.edits_text() {
            return false;
        }
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if char_pos == 0 || char_pos + 1 >= rope.len_chars() {
            return false;
        }
        let left = rope.char(char_pos - 1);
        let cur = rope.char(char_pos);
        let right = rope.char(char_pos + 1);
        if left != '[' || right != ']' {
            return false;
        }
        let next = match cur {
            ' ' => "x",
            'x' | 'X' => " ",
            _ => return false,
        };
        let before = doc.selection;
        let tx = Transaction::new(
            vec![Change {
                start: char_pos,
                removed: cur.to_string(),
                inserted: next.to_owned(),
            }],
            before,
            before,
            EditKind::Other,
        );
        doc.apply(tx);
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 复制围栏代码块正文到剪贴板并记录短暂反馈时间。
    pub(in crate::app) fn copy_source_fence(&mut self, open_line: usize) -> bool {
        let body = {
            let Some(doc) = self.editor.active() else {
                return false;
            };
            let Some(body) = fenced_block_body(doc.text(), open_line) else {
                return false;
            };
            body
        };
        if self.set_clipboard(body, false) {
            self.motion.source_copied_fence = Some((open_line, web_time::Instant::now()));
            self.flash(t!("preview-code-copied"));
            self.request_redraw();
            true
        } else {
            false
        }
    }

    /// 从源码模式直接全屏预览 Mermaid 围栏代码块。
    pub(in crate::app) fn preview_source_mermaid(&mut self, open_line: usize) -> bool {
        let Some((doc_id, body)) = self.editor.active().and_then(|doc| {
            let body = fenced_block_body(doc.text(), open_line)?;
            Some((doc.id, body))
        }) else {
            return false;
        };
        self.panels.outline.dock_hovered = false;
        self.dismiss_outline_popover();
        self.preview.markdown.diagram = Some(DiagramView::mermaid(doc_id, body.into()));
        self.update_cursor_icon();
        self.request_redraw();
        true
    }

    /// 请求后台加载源码悬浮预览所需的本地图片缩略图。
    pub(crate) fn request_source_image_thumb(&self, path: PathBuf) {
        let cache = Arc::clone(&self.caches.source_preview.image_cache);
        {
            let Ok(mut map) = cache.lock() else {
                return;
            };
            if map.contains_key(&path) {
                return;
            }
            if map.len() >= MAX_IMAGE_CACHE {
                map.clear();
            }
            map.insert(path.clone(), SourceImageThumb::Loading);
        }
        let proxy = self.link.proxy.clone();
        plinth_editor::background::spawn(move || {
            let entry = match build_thumb(&path, 520) {
                Ok((pixels, natural)) => SourceImageThumb::Ready { pixels, natural },
                Err(_) => SourceImageThumb::Failed,
            };
            if let Ok(mut map) = cache.lock() {
                map.insert(path, entry);
            }
            if let Some(proxy) = proxy {
                let _ = proxy.send_event(BackgroundJob::ImageReady.into());
            }
        });
    }

    /// 请求后台读取源码悬浮预览所需的笔记摘要片段。
    pub(crate) fn request_source_note_snippet(&self, path: PathBuf) {
        let cache = Arc::clone(&self.caches.source_preview.note_cache);
        {
            let Ok(mut map) = cache.lock() else {
                return;
            };
            if map.contains_key(&path) {
                return;
            }
            if map.len() >= MAX_NOTE_CACHE {
                map.clear();
            }
            map.insert(path.clone(), SourceNoteSnippet::Loading);
        }
        let proxy = self.link.proxy.clone();
        plinth_editor::background::spawn(move || {
            let entry = match plinth_backend::fs::read_to_string(&path) {
                Ok(text) => SourceNoteSnippet::Ready(extract_note_snippet(&text)),
                Err(_) => SourceNoteSnippet::Failed,
            };
            if let Ok(mut map) = cache.lock() {
                map.insert(path, entry);
            }
            if let Some(proxy) = proxy {
                let _ = proxy.send_event(BackgroundJob::ImageReady.into());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_math_mermaid_image_and_link_targets() {
        let rope = ropey::Rope::from_str(
            "Inline $E=mc^2$ and [Plinth](#intro) and ![logo](a.png)\n\n# Intro\nHello world\nSecond line\n",
        );
        assert!(matches!(
            detect_source_preview_target(&rope, 0, 10, false),
            Some(SourcePreviewTarget::Math { display: false, ref tex, .. }) if tex == "E=mc^2"
        ));
        assert!(matches!(
            detect_source_preview_target(&rope, 0, 23, false),
            Some(SourcePreviewTarget::Link { ref target, .. }) if target == "#intro"
        ));
        assert!(matches!(
            detect_source_preview_target(&rope, 0, 43, false),
            Some(SourcePreviewTarget::Image { ref target, .. }) if target == "a.png"
        ));
        assert_eq!(
            find_heading_anchor_snippet(&rope, "#intro").as_deref(),
            Some("# Intro\nHello world\nSecond line")
        );

        let mm = ropey::Rope::from_str("```mermaid\nflowchart LR\n  A-->B\n```\n");
        assert!(matches!(
            detect_source_preview_target(&mm, 1, 2, false),
            Some(SourcePreviewTarget::Mermaid { open_line: 0, .. })
        ));
    }

    #[test]
    fn detects_multiline_display_math_and_ignores_escaped_dollars() {
        let rope = ropey::Rope::from_str("Price is \\$5 and \\$10\n$$\na^2 + b^2 = c^2\n$$\n");
        assert_eq!(detect_source_preview_target(&rope, 0, 12, false), None);
        assert!(matches!(
            detect_source_preview_target(&rope, 2, 3, false),
            Some(SourcePreviewTarget::Math { display: true, ref tex, .. }) if tex == "a^2 + b^2 = c^2"
        ));
    }
}

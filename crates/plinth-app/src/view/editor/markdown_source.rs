//! 写作模式 Markdown 源码的视觉降噪与语义样式覆盖层。
//!
//! 仅在绘制阶段按单行 [`OverlayInput`] 生成只读覆盖，
//! 不改动文档内容、光标位置或等宽网格坐标。

use plinth_render::{Color, Faux, Rect};
use plinth_syntax::{LineState, Token, TokenKind};
use plinth_theme::DocColors;

use crate::theme::Palette;

/// 跨行块背景色带（围栏代码块、YAML Frontmatter）的行位置，用于绘制圆角。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BandKind {
    Top,
    Middle,
    Bottom,
    Single,
}

/// YAML Frontmatter 行角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FrontmatterLine {
    Opening,
    Body,
    Closing,
}

/// 跨行块背景色带（围栏代码块、Frontmatter）的圆角半径（逻辑像素）。
pub(super) const BLOCK_BAND_RADIUS: f32 = 6.0;

/// 行内代码与高亮底纹胶囊矩形。
pub(super) fn pill_rect(top: f32, x0: f32, x1: f32, lh: f32) -> Rect {
    Rect::new(x0 - 1.5, top + 2.0, (x1 - x0) + 3.0, lh - 4.0)
}

/// 删除线矩形。
pub(super) fn strike_rect(top: f32, x0: f32, x1: f32, lh: f32) -> Rect {
    Rect::new(x0, (top + lh * 0.52).round(), (x1 - x0).max(1.0), 1.0)
}

/// 表格行的语义角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TableLineRole {
    Header,
    Active {
        is_header: bool,
        is_caret_row: bool,
        active_col: usize,
    },
}

/// 单行 Markdown 源码覆盖的跨行上下文。
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct OverlayContext {
    pub frontmatter: Option<FrontmatterLine>,
    /// 从当前引用块首行继承的 GFM Callout 类型下标（0=Note, 1=Tip, 2=Important, 3=Warning, 4=Caution）。
    pub callout_alert: Option<usize>,
    /// `chars` 相对完整行首的字符偏移（超长行窗口或横向滚动裁切时非零）。
    pub col_offset: usize,
    /// 当前行是否为光标所在行（用于适度提亮语法标点以便精确编辑）。
    pub is_caret_line: bool,
    /// 当前行在 GFM 表格中的角色（表头加粗、当前列高亮）。
    pub table: Option<TableLineRole>,
}

/// 单行 Markdown 源码覆盖层输入。
pub(super) struct OverlayInput<'a> {
    pub chars: &'a [char],
    pub tokens: &'a [Token],
    pub state_before: LineState,
    pub state_after: LineState,
    pub palette: &'a Palette,
    pub colors: &'a DocColors,
    pub ctx: OverlayContext,
}

/// 单个字符格的视觉覆盖样式。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct CellStyle {
    pub color: Color,
    pub bold: bool,
    pub italic: bool,
}

impl CellStyle {
    pub(super) fn faux(self) -> Faux {
        Faux {
            bold: self.bold,
            italic: self.italic,
            weight: None,
        }
    }
}

/// 一行 Markdown 源码的语义装饰信息（复用缓冲区，跨行零重复分配）。
#[derive(Default)]
pub(super) struct SourceOverlay {
    /// 与 `chars` 等长的逐格样式覆盖；`None` 时沿用调色板默认 `token_style`。
    pub cells: Vec<Option<CellStyle>>,
    /// 柔和底纹区间：`(start_col, end_col, fill, radius)`（行内代码、高亮等）。
    pub bg_spans: Vec<(usize, usize, Color, f32)>,
    /// 删除线区间：`(start_col, end_col, color)`。
    pub strike_spans: Vec<(usize, usize, Color)>,
    /// 引用标记 `>` 所在列与对应的左侧引用竖条颜色。
    pub quote_bars: Vec<(usize, Color)>,
    /// 块级背景色带（围栏代码块、YAML Frontmatter）及其圆角位置。
    pub block_band: Option<(Color, BandKind)>,
}

impl SourceOverlay {
    pub(super) fn clear(&mut self) {
        self.cells.clear();
        self.bg_spans.clear();
        self.strike_spans.clear();
        self.quote_bars.clear();
        self.block_band = None;
    }

    pub(super) fn cells_slice(&self) -> &[Option<CellStyle>] {
        &self.cells
    }
}

/// 检测引用行上的 GFM Callout 标签（如 `> [!NOTE]`），返回 `(alert_idx, bracket_start, bracket_end)`。
pub(super) fn detect_callout_alert(chars: &[char]) -> Option<(usize, usize, usize)> {
    let mut i = 0;
    let mut saw_quote = false;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if chars.get(i) == Some(&'>') {
            saw_quote = true;
            i += 1;
        } else {
            break;
        }
    }
    if !saw_quote || chars.get(i) != Some(&'[') || chars.get(i + 1) != Some(&'!') {
        return None;
    }
    let name_start = i + 2;
    let rel_end = chars[name_start..].iter().position(|&c| c == ']')?;
    let name_end = name_start + rel_end;
    let end = name_end + 1;
    if chars.get(end).is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    let name = &chars[name_start..name_end];
    let idx = match name.len() {
        3 if eq_ascii_ignore_case(name, "TIP") => 1,
        4 if eq_ascii_ignore_case(name, "NOTE") => 0,
        7 if eq_ascii_ignore_case(name, "WARNING") => 3,
        7 if eq_ascii_ignore_case(name, "CAUTION") => 4,
        9 if eq_ascii_ignore_case(name, "IMPORTANT") => 2,
        _ => return None,
    };
    Some((idx, i, end))
}

fn eq_ascii_ignore_case(chars: &[char], target: &str) -> bool {
    chars.len() == target.len()
        && chars
            .iter()
            .zip(target.bytes())
            .all(|(&c, b)| c.is_ascii() && (c as u8).eq_ignore_ascii_case(&b))
}

fn alert_color(idx: usize, palette: &Palette, colors: &DocColors) -> Color {
    match idx {
        0 => colors.alerts[0].unwrap_or(palette.accent),
        1 => colors.alerts[1].unwrap_or(palette.git_added),
        2 => colors.alerts[2].unwrap_or(palette.syntax_number),
        3 => colors.alerts[3].unwrap_or(palette.warning),
        4 => colors.alerts[4].unwrap_or(palette.error),
        _ => palette.accent,
    }
}

/// 构造一行的 Markdown 源码样式覆盖层。
pub(super) fn build_overlay(out: &mut SourceOverlay, input: OverlayInput<'_>) {
    let OverlayInput {
        chars,
        tokens,
        state_before,
        state_after,
        palette,
        colors,
        ctx,
    } = input;
    out.clear();
    let len = chars.len();
    if len == 0 && ctx.frontmatter.is_none() {
        return;
    }
    out.cells.resize(len, None);

    let marker_color = match colors.syntax_marker {
        Some(c) if ctx.is_caret_line => c.alpha((c.a + 0.22).min(0.92)),
        Some(c) => c,
        None if ctx.is_caret_line => palette.text.alpha(if palette.dark { 0.68 } else { 0.64 }),
        None => palette.text.alpha(if palette.dark { 0.44 } else { 0.40 }),
    };
    let marker_style = CellStyle {
        color: marker_color,
        bold: false,
        italic: false,
    };
    let link_dest_style = CellStyle {
        color: palette
            .text_muted
            .alpha(if palette.dark { 0.80 } else { 0.84 }),
        bold: false,
        italic: false,
    };
    let inline_code_bg = colors
        .inline_code_bg
        .filter(|c| c.a < 0.5)
        .unwrap_or_else(|| palette.text.alpha(if palette.dark { 0.10 } else { 0.065 }));
    let inline_code_text = colors
        .inline_code_text
        .unwrap_or_else(|| palette.text.alpha(if palette.dark { 0.92 } else { 0.90 }));

    if let Some(role) = ctx.frontmatter {
        style_frontmatter(out, chars, role, ctx.col_offset, palette, marker_style);
        return;
    }

    let in_fence_before = matches!(state_before, LineState::Fence { .. });
    let in_fence_after = matches!(state_after, LineState::Fence { .. });
    if in_fence_before || in_fence_after {
        style_fence(
            out,
            chars,
            (in_fence_before, in_fence_after),
            ctx.col_offset,
            palette,
            colors,
            marker_style,
        );
        return;
    }

    let highlight_bg = palette
        .warning
        .alpha(if palette.dark { 0.24 } else { 0.28 });
    let list_marker_color = palette.accent.alpha(palette.accent.a * 0.78);
    let quote_text = colors.quote_text.unwrap_or(palette.text_muted);

    let callout_hit = if ctx.col_offset == 0 {
        detect_callout_alert(chars)
    } else {
        None
    };
    let effective_alert = callout_hit.map(|(idx, ..)| idx).or(ctx.callout_alert);
    let quote_bar_color = if let Some(idx) = effective_alert {
        let c = alert_color(idx, palette, colors);
        if colors.alerts[idx].is_some() {
            c
        } else {
            c.alpha(if palette.dark { 0.80 } else { 0.72 })
        }
    } else {
        colors
            .quote_bar
            .unwrap_or_else(|| palette.accent.alpha(if palette.dark { 0.50 } else { 0.45 }))
    };

    let heading_ov = palette.syntax_overrides.style(14);
    let strong_ov = palette.syntax_overrides.style(16);
    let link_ov = palette.syntax_overrides.style(17);

    let mut is_quote_line = false;
    let mut completed_task_start: Option<usize> = None;
    let mut prev_kind: Option<TokenKind> = None;

    for token in tokens {
        let start = token.start.min(len);
        let end = token.end.min(len);
        if start >= end {
            continue;
        }
        let slice = &chars[start..end];
        match token.kind {
            TokenKind::Heading => {
                style_heading_token(
                    out,
                    chars,
                    start..end,
                    ctx.col_offset,
                    HeadingPalette {
                        palette,
                        colors,
                        marker_style,
                        inline_code_bg,
                        inline_code_text,
                        italic: heading_ov.italic,
                        override_color: heading_ov.color,
                    },
                );
            }
            TokenKind::Strong => {
                let mark = slice[0];
                let open = slice.iter().take_while(|&&c| c == mark).count();
                let close = slice.iter().rev().take_while(|&&c| c == mark).count();
                let d = open.min(close).min(3);
                if d >= 2 && end - start > d * 2 {
                    fill_cells(&mut out.cells, start, start + d, marker_style);
                    fill_cells(&mut out.cells, end - d, end, marker_style);
                    fill_cells(
                        &mut out.cells,
                        start + d,
                        end - d,
                        CellStyle {
                            color: strong_ov.color.unwrap_or(palette.text),
                            bold: true,
                            italic: d >= 3 || strong_ov.italic,
                        },
                    );
                }
            }
            TokenKind::Emphasis => {
                style_emphasis_token(out, slice, start..end, palette, marker_style, highlight_bg);
            }
            TokenKind::String => {
                if slice.first() == Some(&'`') && slice.last() == Some(&'`') && slice.len() >= 2 {
                    let ticks = slice.iter().take_while(|&&c| c == '`').count();
                    let close = slice.iter().rev().take_while(|&&c| c == '`').count();
                    let d = ticks.min(close);
                    if end - start >= d * 2 {
                        out.bg_spans.push((start, end, inline_code_bg, 3.0));
                        fill_cells(&mut out.cells, start, start + d, marker_style);
                        fill_cells(&mut out.cells, end - d, end, marker_style);
                        fill_cells(
                            &mut out.cells,
                            start + d,
                            end - d,
                            CellStyle {
                                color: inline_code_text,
                                bold: false,
                                italic: false,
                            },
                        );
                    }
                } else if prev_kind == Some(TokenKind::Link) {
                    fill_cells(&mut out.cells, start, end, link_dest_style);
                }
            }
            TokenKind::Link => {
                let is_image = slice.starts_with(&['!', '[']);
                let open_len = if is_image { 2 } else { 1 };
                if (is_image || slice.starts_with(&['[']))
                    && slice.ends_with(&[']'])
                    && end - start > open_len + 1
                {
                    fill_cells(&mut out.cells, start, start + open_len, marker_style);
                    fill_cells(&mut out.cells, end - 1, end, marker_style);
                    fill_cells(
                        &mut out.cells,
                        start + open_len,
                        end - 1,
                        CellStyle {
                            color: link_ov.color.unwrap_or(palette.accent),
                            bold: link_ov.bold,
                            italic: link_ov.italic,
                        },
                    );
                }
            }
            TokenKind::Keyword => {
                if slice == ['>'] {
                    is_quote_line = true;
                    if ctx.col_offset == 0 && (start == 0 || chars[start - 1].is_whitespace()) {
                        out.quote_bars.push((start, quote_bar_color));
                    }
                    fill_cells(&mut out.cells, start, end, marker_style);
                } else if slice == ['[', 'x', ']'] || slice == ['[', 'X', ']'] {
                    fill_cells(&mut out.cells, start, start + 1, marker_style);
                    fill_cells(
                        &mut out.cells,
                        start + 1,
                        start + 2,
                        CellStyle {
                            color: palette.git_added,
                            bold: true,
                            italic: false,
                        },
                    );
                    fill_cells(&mut out.cells, start + 2, end, marker_style);
                    completed_task_start = Some(end);
                } else if slice == ['[', ' ', ']'] {
                    fill_cells(
                        &mut out.cells,
                        start,
                        end,
                        CellStyle {
                            color: palette.accent,
                            bold: false,
                            italic: false,
                        },
                    );
                } else if is_rule_or_pipe(slice) {
                    fill_cells(&mut out.cells, start, end, marker_style);
                } else {
                    fill_cells(
                        &mut out.cells,
                        start,
                        end,
                        CellStyle {
                            color: list_marker_color,
                            bold: false,
                            italic: false,
                        },
                    );
                }
            }
            _ => {}
        }
        prev_kind = Some(token.kind);
    }

    if let Some(body_start) = completed_task_start {
        style_completed_task(out, chars, body_start, palette);
    }

    if let Some(role) = ctx.table
        && ctx.col_offset == 0
    {
        style_table_line(out, chars, role, palette);
    }

    if is_quote_line {
        style_quote_line(out, callout_hit, palette, colors, marker_style, quote_text);
    }
}

fn style_emphasis_token(
    out: &mut SourceOverlay,
    slice: &[char],
    range: std::ops::Range<usize>,
    palette: &Palette,
    marker_style: CellStyle,
    highlight_bg: Color,
) {
    let (start, end) = (range.start, range.end);
    let mark = slice[0];
    if mark == '~'
        && slice.len() > 4
        && slice.starts_with(&['~', '~'])
        && slice.ends_with(&['~', '~'])
    {
        fill_cells(&mut out.cells, start, start + 2, marker_style);
        fill_cells(&mut out.cells, end - 2, end, marker_style);
        fill_cells(
            &mut out.cells,
            start + 2,
            end - 2,
            CellStyle {
                color: palette.text_muted,
                bold: false,
                italic: false,
            },
        );
        out.strike_spans.push((
            start + 2,
            end - 2,
            palette.text_muted.alpha(palette.text_muted.a * 0.78),
        ));
    } else if mark == '='
        && slice.len() > 4
        && slice.starts_with(&['=', '='])
        && slice.ends_with(&['=', '='])
    {
        fill_cells(&mut out.cells, start, start + 2, marker_style);
        fill_cells(&mut out.cells, end - 2, end, marker_style);
        fill_cells(
            &mut out.cells,
            start + 2,
            end - 2,
            CellStyle {
                color: palette.text,
                bold: false,
                italic: false,
            },
        );
        out.bg_spans.push((start + 2, end - 2, highlight_bg, 3.0));
    } else if matches!(mark, '*' | '_') && slice.len() > 2 && slice.ends_with(&[mark]) {
        let emphasis_ov = palette.syntax_overrides.style(15);
        fill_cells(&mut out.cells, start, start + 1, marker_style);
        fill_cells(&mut out.cells, end - 1, end, marker_style);
        fill_cells(
            &mut out.cells,
            start + 1,
            end - 1,
            CellStyle {
                color: emphasis_ov.color.unwrap_or(palette.text),
                bold: emphasis_ov.bold,
                italic: true,
            },
        );
    }
}

fn style_completed_task(
    out: &mut SourceOverlay,
    chars: &[char],
    body_start: usize,
    palette: &Palette,
) {
    let len = chars.len();
    let text_start = body_start
        + chars[body_start..]
            .iter()
            .take_while(|c| c.is_whitespace())
            .count();
    if text_start < len {
        let muted = CellStyle {
            color: palette.text_muted,
            bold: false,
            italic: false,
        };
        for cell in &mut out.cells[text_start..len] {
            if cell.is_none() {
                *cell = Some(muted);
            }
        }
        out.strike_spans.push((
            text_start,
            len,
            palette.text_muted.alpha(palette.text_muted.a * 0.72),
        ));
    }
}

/// 判断字符序列是否为 GFM 表格分隔行（例如 `| :--- | ---: |`）。
pub(super) fn is_table_delimiter_chars(chars: impl Iterator<Item = char>) -> bool {
    let mut saw_pipe = false;
    let mut saw_dash = false;
    for c in chars {
        match c {
            '|' => saw_pipe = true,
            '-' => saw_dash = true,
            ':' | ' ' | '\t' => {}
            _ => return false,
        }
    }
    saw_pipe && saw_dash
}

/// 返回光标 `caret_col` 在表格行 `chars` 中所在的 0-based 列下标。
pub(super) fn table_col_at(chars: &[char], caret_col: usize) -> Option<usize> {
    let cells = table_cells(chars);
    if cells.is_empty() {
        return None;
    }
    for (idx, (range, lp, rp)) in cells.iter().enumerate() {
        let lo = lp.unwrap_or(range.start);
        let hi = rp.unwrap_or(range.end);
        if caret_col >= lo && caret_col <= hi {
            if Some(caret_col) == *rp && idx + 1 < cells.len() {
                return Some(idx + 1);
            }
            return Some(idx);
        }
    }
    if caret_col < cells[0].0.start {
        Some(0)
    } else {
        Some(cells.len() - 1)
    }
}

fn table_cells(chars: &[char]) -> Vec<(std::ops::Range<usize>, Option<usize>, Option<usize>)> {
    let mut pipes = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => i += 2,
            '`' => {
                let open_end = i + chars[i..].iter().take_while(|&&c| c == '`').count();
                let d = open_end - i;
                let mut k = open_end;
                let mut closed = None;
                while k < chars.len() {
                    if chars[k] == '`' {
                        let run_end = k + chars[k..].iter().take_while(|&&c| c == '`').count();
                        if run_end - k == d {
                            closed = Some(run_end);
                            break;
                        }
                        k = run_end;
                    } else {
                        k += 1;
                    }
                }
                i = closed.unwrap_or(open_end);
            }
            '|' => {
                pipes.push(i);
                i += 1;
            }
            _ => i += 1,
        }
    }
    if pipes.is_empty() {
        return Vec::new();
    }
    let first_non_ws = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
    let last_non_ws = chars.iter().rposition(|c| !c.is_whitespace()).unwrap_or(0);
    let leading = pipes.first().copied() == Some(first_non_ws);
    let trailing = pipes.last().copied() == Some(last_non_ws);
    let mut bounds = Vec::with_capacity(pipes.len() + 2);
    if !leading {
        bounds.push((None, 0));
    }
    for &p in &pipes {
        bounds.push((Some(p), p));
    }
    if !trailing {
        bounds.push((None, chars.len()));
    }
    let mut out = Vec::with_capacity(bounds.len().saturating_sub(1));
    for pair in bounds.windows(2) {
        let (lp, l_at) = pair[0];
        let (rp, r_at) = pair[1];
        let start = if lp.is_some() { l_at + 1 } else { l_at };
        out.push((start..r_at, lp, rp));
    }
    out
}

fn style_table_line(
    out: &mut SourceOverlay,
    chars: &[char],
    role: TableLineRole,
    palette: &Palette,
) {
    let is_header = matches!(
        role,
        TableLineRole::Header
            | TableLineRole::Active {
                is_header: true,
                ..
            }
    );
    if is_header {
        let header_style = CellStyle {
            color: palette.text,
            bold: true,
            italic: false,
        };
        for cell in &mut out.cells {
            if cell.is_none() {
                *cell = Some(header_style);
            }
        }
    }
    if let TableLineRole::Active {
        is_header,
        is_caret_row,
        active_col,
    } = role
    {
        let cells = table_cells(chars);
        if let Some((range, lp, rp)) = cells.get(active_col) {
            if range.start < range.end {
                let alpha = if is_header {
                    if palette.dark { 0.22 } else { 0.14 }
                } else if is_caret_row {
                    if palette.dark { 0.20 } else { 0.13 }
                } else if palette.dark {
                    0.11
                } else {
                    0.065
                };
                out.bg_spans.insert(
                    0,
                    (range.start, range.end, palette.accent.alpha(alpha), 3.0),
                );
            }
            let pipe_style = CellStyle {
                color: palette.accent.alpha(if palette.dark { 0.72 } else { 0.62 }),
                bold: false,
                italic: false,
            };
            if let Some(p) = *lp {
                out.cells[p] = Some(pipe_style);
            }
            if let Some(p) = *rp {
                out.cells[p] = Some(pipe_style);
            }
        }
    }
}

fn style_frontmatter(
    out: &mut SourceOverlay,
    chars: &[char],
    role: FrontmatterLine,
    col_offset: usize,
    palette: &Palette,
    marker_style: CellStyle,
) {
    let len = chars.len();
    let fm_bg = palette.text.alpha(if palette.dark { 0.036 } else { 0.024 });
    let band_kind = match role {
        FrontmatterLine::Opening => BandKind::Top,
        FrontmatterLine::Body => BandKind::Middle,
        FrontmatterLine::Closing => BandKind::Bottom,
    };
    out.block_band = Some((fm_bg, band_kind));
    if len == 0 {
        return;
    }
    match role {
        FrontmatterLine::Opening | FrontmatterLine::Closing => {
            fill_cells(&mut out.cells, 0, len, marker_style);
        }
        FrontmatterLine::Body => {
            let muted = CellStyle {
                color: palette.text_muted,
                bold: false,
                italic: false,
            };
            if col_offset > 0 {
                fill_cells(&mut out.cells, 0, len, muted);
                return;
            }
            let indent = chars.iter().take_while(|c| c.is_whitespace()).count();
            if indent >= len {
                return;
            }
            let rest = &chars[indent..len];
            if rest[0] == '#' {
                fill_cells(
                    &mut out.cells,
                    indent,
                    len,
                    CellStyle {
                        color: palette.token(TokenKind::Comment),
                        bold: false,
                        italic: false,
                    },
                );
            } else if rest[0] == '-' && rest.get(1).is_none_or(|c| c.is_whitespace()) {
                fill_cells(&mut out.cells, indent, indent + 1, marker_style);
                if indent + 1 < len {
                    fill_cells(&mut out.cells, indent + 1, len, muted);
                }
            } else if !matches!(rest[0], '"' | '\'')
                && let Some(rel_colon) = rest.iter().position(|&c| c == ':')
                && rel_colon > 0
                && rest.get(rel_colon + 1).is_none_or(|c| c.is_whitespace())
            {
                let colon = indent + rel_colon;
                fill_cells(
                    &mut out.cells,
                    indent,
                    colon,
                    CellStyle {
                        color: palette.token(TokenKind::Property),
                        bold: false,
                        italic: false,
                    },
                );
                fill_cells(&mut out.cells, colon, colon + 1, marker_style);
                if colon + 1 < len {
                    fill_cells(&mut out.cells, colon + 1, len, muted);
                }
            } else {
                fill_cells(&mut out.cells, 0, len, muted);
            }
        }
    }
}

fn style_fence(
    out: &mut SourceOverlay,
    chars: &[char],
    (in_before, in_after): (bool, bool),
    col_offset: usize,
    palette: &Palette,
    colors: &DocColors,
    marker_style: CellStyle,
) {
    let fence_bg = colors
        .code_bg
        .filter(|c| c.a < 0.5)
        .unwrap_or_else(|| palette.text.alpha(if palette.dark { 0.06 } else { 0.04 }));
    let band_kind = match (in_before, in_after) {
        (false, true) => BandKind::Top,
        (true, true) => BandKind::Middle,
        (true, false) => BandKind::Bottom,
        (false, false) => BandKind::Single,
    };
    out.block_band = Some((fence_bg, band_kind));
    if (in_before && in_after) || col_offset > 0 {
        return;
    }
    let len = chars.len();
    let indent = chars.iter().take_while(|c| c.is_whitespace()).count();
    if let Some(&fence_ch) = chars.get(indent).filter(|&&c| c == '`' || c == '~') {
        let run_end = indent
            + chars[indent..]
                .iter()
                .take_while(|&&c| c == fence_ch)
                .count();
        fill_cells(&mut out.cells, indent, run_end, marker_style);
        if run_end < len {
            fill_cells(
                &mut out.cells,
                run_end,
                len,
                CellStyle {
                    color: palette.text_muted,
                    bold: false,
                    italic: false,
                },
            );
        }
    }
}

fn style_quote_line(
    out: &mut SourceOverlay,
    callout_hit: Option<(usize, usize, usize)>,
    palette: &Palette,
    colors: &DocColors,
    marker_style: CellStyle,
    quote_text: Color,
) {
    let quote_style = CellStyle {
        color: quote_text,
        bold: false,
        italic: false,
    };
    if let Some((alert_idx, b_start, b_end)) = callout_hit {
        let color = alert_color(alert_idx, palette, colors);
        fill_cells(&mut out.cells, b_start, b_start + 2, marker_style);
        fill_cells(
            &mut out.cells,
            b_start + 2,
            b_end - 1,
            CellStyle {
                color,
                bold: true,
                italic: false,
            },
        );
        fill_cells(&mut out.cells, b_end - 1, b_end, marker_style);
        let title_style = CellStyle {
            color: palette.text,
            bold: true,
            italic: false,
        };
        for (idx, cell) in out.cells.iter_mut().enumerate() {
            if cell.is_none() {
                *cell = Some(if idx >= b_end {
                    title_style
                } else {
                    quote_style
                });
            }
        }
    } else {
        for cell in &mut out.cells {
            if cell.is_none() {
                *cell = Some(quote_style);
            }
        }
    }
}

struct HeadingPalette<'a> {
    palette: &'a Palette,
    colors: &'a DocColors,
    marker_style: CellStyle,
    inline_code_bg: Color,
    inline_code_text: Color,
    italic: bool,
    override_color: Option<Color>,
}

fn style_heading_token(
    out: &mut SourceOverlay,
    chars: &[char],
    range: std::ops::Range<usize>,
    col_offset: usize,
    hp: HeadingPalette<'_>,
) {
    let (start, end) = (range.start, range.end);
    let slice = &chars[start..end];
    let hashes = slice.iter().take_while(|&&c| c == '#').count();
    let (text_start, heading_color) = if start == 0 && col_offset > 0 {
        let color = hp.colors.headings[0]
            .or(hp.override_color)
            .unwrap_or(hp.palette.text);
        (0, color)
    } else if (1..=6).contains(&hashes) && slice.get(hashes).is_none_or(|c| c.is_whitespace()) {
        let color = hp.colors.headings[hashes - 1]
            .or(hp.override_color)
            .or(hp.colors.headings[0])
            .unwrap_or_else(|| {
                if hashes <= 3 {
                    hp.palette.text
                } else {
                    hp.palette.text.alpha(0.92)
                }
            });
        fill_cells(&mut out.cells, start, start + hashes, hp.marker_style);
        (start + hashes, color)
    } else {
        fill_cells(&mut out.cells, start, end, hp.marker_style);
        return;
    };
    fill_cells(
        &mut out.cells,
        text_start,
        end,
        CellStyle {
            color: heading_color,
            bold: true,
            italic: hp.italic,
        },
    );
    style_heading_inline_code(
        out,
        chars,
        text_start,
        end,
        hp.marker_style,
        hp.inline_code_bg,
        hp.inline_code_text,
    );
}

fn style_heading_inline_code(
    out: &mut SourceOverlay,
    chars: &[char],
    from: usize,
    end: usize,
    marker_style: CellStyle,
    inline_code_bg: Color,
    inline_code_text: Color,
) {
    let mut j = from;
    while j < end {
        if chars[j] != '`' {
            j += 1;
            continue;
        }
        let open_end = j + chars[j..end].iter().take_while(|&&c| c == '`').count();
        let d = open_end - j;
        let mut k = open_end;
        let mut matched = None;
        while k < end {
            if chars[k] == '`' {
                let run_end = k + chars[k..end].iter().take_while(|&&c| c == '`').count();
                if run_end - k == d {
                    matched = Some((k, run_end));
                    break;
                }
                k = run_end;
            } else {
                k += 1;
            }
        }
        if let Some((close_start, close_end)) = matched {
            if close_start > open_end {
                out.bg_spans.push((j, close_end, inline_code_bg, 3.0));
                fill_cells(&mut out.cells, j, open_end, marker_style);
                fill_cells(
                    &mut out.cells,
                    open_end,
                    close_start,
                    CellStyle {
                        color: inline_code_text,
                        bold: true,
                        italic: false,
                    },
                );
                fill_cells(&mut out.cells, close_start, close_end, marker_style);
            }
            j = close_end;
        } else {
            j = open_end;
        }
    }
}

fn fill_cells(cells: &mut [Option<CellStyle>], start: usize, end: usize, style: CellStyle) {
    for cell in &mut cells[start..end] {
        *cell = Some(style);
    }
}

fn is_rule_or_pipe(slice: &[char]) -> bool {
    if slice == ['|'] {
        return true;
    }
    if slice.contains(&'|')
        && slice.contains(&'-')
        && slice
            .iter()
            .all(|&c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
    {
        return true;
    }
    let first = slice[0];
    matches!(first, '-' | '*' | '_')
        && slice.iter().all(|&c| c == first || c == ' ' || c == '\t')
        && slice.iter().filter(|&&c| c == first).count() >= 3
}

#[cfg(test)]
mod tests {
    use super::*;
    use plinth_syntax::highlight_line;

    fn style_line(text: &str, state_before: LineState) -> (Vec<char>, SourceOverlay, LineState) {
        style_line_with(
            text,
            state_before,
            Palette::for_dark(false),
            &DocColors::default(),
            OverlayContext::default(),
        )
    }

    fn style_line_with(
        text: &str,
        state_before: LineState,
        palette: &Palette,
        colors: &DocColors,
        ctx: OverlayContext,
    ) -> (Vec<char>, SourceOverlay, LineState) {
        let md = plinth_syntax::detect("note.md");
        let chars: Vec<char> = text.chars().collect();
        let mut tokens = Vec::new();
        let state_after = highlight_line(md, &chars, state_before, &mut tokens);
        let mut overlay = SourceOverlay::default();
        build_overlay(
            &mut overlay,
            OverlayInput {
                chars: &chars,
                tokens: &tokens,
                state_before,
                state_after,
                palette,
                colors,
                ctx,
            },
        );
        (chars, overlay, state_after)
    }

    #[test]
    fn heading_dims_hashes_uses_strong_contrast_and_styles_inline_code() {
        let palette = Palette::for_dark(false);
        let (_, ov, _) = style_line("### 2.5 `--dry-run` preview", LineState::Normal);
        assert!(!ov.cells[0].unwrap().bold);
        assert!(!ov.cells[1].unwrap().bold);
        assert!(!ov.cells[2].unwrap().bold);
        assert!(ov.cells[4].unwrap().bold);
        assert_eq!(ov.cells[4].unwrap().color, palette.text);
        assert_ne!(ov.cells[0].unwrap().color, ov.cells[4].unwrap().color);
        assert_eq!(ov.bg_spans.len(), 1);
        assert_eq!((ov.bg_spans[0].0, ov.bg_spans[0].1), (8, 19));
        assert!(!ov.cells[8].unwrap().bold);
        assert!(ov.cells[9].unwrap().bold);
        assert!(!ov.cells[18].unwrap().bold);
    }

    #[test]
    fn theme_syntax_overrides_apply_to_markdown_source() {
        let theme = &plinth_theme::builtin_themes()[0];
        let mut variant = theme
            .variant(false)
            .expect("default theme has light variant")
            .clone();
        let heading_color = Color::hex(0xB45309);
        let strong_color = Color::hex(0x7C2D12);
        let em_color = Color::hex(0x0F766E);
        let link_color = Color::hex(0x6D28D9);
        variant.syntax_overrides.entries[14].color = Some(heading_color);
        variant.syntax_overrides.entries[15].color = Some(em_color);
        variant.syntax_overrides.entries[16].color = Some(strong_color);
        variant.syntax_overrides.entries[17].color = Some(link_color);
        let palette = Palette::resolve(variant.palette, &variant, &theme.layout);

        let colors = DocColors::default();
        let (_, h, _) = style_line_with(
            "## Title",
            LineState::Normal,
            &palette,
            &colors,
            OverlayContext::default(),
        );
        assert_eq!(h.cells[3].unwrap().color, heading_color);
        assert!(h.cells[3].unwrap().bold);

        let (_, s, _) = style_line_with(
            "**bold**",
            LineState::Normal,
            &palette,
            &colors,
            OverlayContext::default(),
        );
        assert_eq!(s.cells[2].unwrap().color, strong_color);
        assert!(s.cells[2].unwrap().bold);

        let (_, e, _) = style_line_with(
            "*em*",
            LineState::Normal,
            &palette,
            &colors,
            OverlayContext::default(),
        );
        assert_eq!(e.cells[1].unwrap().color, em_color);
        assert!(e.cells[1].unwrap().italic);

        let (_, l, _) = style_line_with(
            "[Plinth](https://example.com)",
            LineState::Normal,
            &palette,
            &colors,
            OverlayContext::default(),
        );
        assert_eq!(l.cells[1].unwrap().color, link_color);
    }

    #[test]
    fn inline_emphasis_strike_highlight_code_and_links() {
        let palette = Palette::for_dark(false);
        let (_, bold, _) = style_line("**bold**", LineState::Normal);
        assert!(!bold.cells[0].unwrap().bold);
        assert!(bold.cells[2].unwrap().bold);
        assert!(!bold.cells[7].unwrap().bold);

        let (_, italic, _) = style_line("*em*", LineState::Normal);
        assert!(!italic.cells[0].unwrap().italic);
        assert!(italic.cells[1].unwrap().italic);
        assert!(!italic.cells[3].unwrap().italic);

        let (_, both, _) = style_line("***hi***", LineState::Normal);
        assert!(!both.cells[0].unwrap().bold);
        assert!(both.cells[3].unwrap().bold);
        assert!(both.cells[3].unwrap().italic);

        let (_, strike, _) = style_line("~~old~~", LineState::Normal);
        assert_eq!(strike.strike_spans.len(), 1);
        assert_eq!(strike.strike_spans[0].0, 2);
        assert_eq!(strike.strike_spans[0].1, 5);

        let (_, hl, _) = style_line("==mark==", LineState::Normal);
        assert_eq!(hl.bg_spans.len(), 1);
        assert_eq!((hl.bg_spans[0].0, hl.bg_spans[0].1), (2, 6));

        let (_, code, _) = style_line("`let x = 1;`", LineState::Normal);
        assert_eq!(code.bg_spans.len(), 1);
        assert_ne!(code.cells[0].unwrap().color, code.cells[1].unwrap().color);
        assert_ne!(
            code.cells[1].unwrap().color,
            palette.token(TokenKind::String)
        );

        let (_, link, _) = style_line("[Plinth](https://example.com)", LineState::Normal);
        assert_ne!(link.cells[0].unwrap().color, link.cells[1].unwrap().color);
        assert_ne!(link.cells[0].unwrap().color, link.cells[8].unwrap().color);
    }

    #[test]
    fn fenced_code_block_sets_rounded_band_and_preserves_inner_tokens() {
        let (_, open, after_open) = style_line("```rust", LineState::Normal);
        assert_eq!(open.block_band.unwrap().1, BandKind::Top);
        assert!(matches!(after_open, LineState::Fence { .. }));

        let (_, inner, after_inner) = style_line("fn main() {}", after_open);
        assert_eq!(inner.block_band.unwrap().1, BandKind::Middle);
        assert!(inner.cells.iter().all(|c| c.is_none()));

        let (_, close, after_close) = style_line("```", after_inner);
        assert_eq!(close.block_band.unwrap().1, BandKind::Bottom);
        assert_eq!(after_close, LineState::Normal);
    }

    #[test]
    fn frontmatter_lines_get_rounded_band_and_yaml_styling() {
        let palette = Palette::for_dark(false);
        let colors = DocColors::default();
        let (_, open, _) = style_line_with(
            "---",
            LineState::Normal,
            palette,
            &colors,
            OverlayContext {
                frontmatter: Some(FrontmatterLine::Opening),
                ..OverlayContext::default()
            },
        );
        assert_eq!(open.block_band.unwrap().1, BandKind::Top);

        let (_, kv, _) = style_line_with(
            "title: https://plinth.md",
            LineState::Normal,
            palette,
            &colors,
            OverlayContext {
                frontmatter: Some(FrontmatterLine::Body),
                ..OverlayContext::default()
            },
        );
        assert_eq!(kv.block_band.unwrap().1, BandKind::Middle);
        assert_eq!(
            kv.cells[0].unwrap().color,
            palette.token(TokenKind::Property)
        );
        assert_eq!(kv.cells[7].unwrap().color, palette.text_muted);

        let (_, close, _) = style_line_with(
            "---",
            LineState::Normal,
            palette,
            &colors,
            OverlayContext {
                frontmatter: Some(FrontmatterLine::Closing),
                ..OverlayContext::default()
            },
        );
        assert_eq!(close.block_band.unwrap().1, BandKind::Bottom);
    }

    #[test]
    fn clipped_lines_preserve_heading_style_and_skip_false_frontmatter_keys() {
        let palette = Palette::for_dark(false);
        let colors = DocColors::default();
        let chars: Vec<char> = "title `flag`".chars().collect();
        let tokens = vec![Token {
            start: 0,
            end: chars.len(),
            kind: TokenKind::Heading,
        }];
        let mut ov = SourceOverlay::default();
        build_overlay(
            &mut ov,
            OverlayInput {
                chars: &chars,
                tokens: &tokens,
                state_before: LineState::Normal,
                state_after: LineState::Normal,
                palette,
                colors: &colors,
                ctx: OverlayContext {
                    col_offset: 4,
                    ..OverlayContext::default()
                },
            },
        );
        assert!(ov.cells[0].unwrap().bold);
        assert_eq!(ov.cells[0].unwrap().color, palette.text);
        assert_eq!(ov.bg_spans.len(), 1);
        assert_eq!((ov.bg_spans[0].0, ov.bg_spans[0].1), (6, 12));

        let fm_chars: Vec<char> = "fake: value".chars().collect();
        build_overlay(
            &mut ov,
            OverlayInput {
                chars: &fm_chars,
                tokens: &[],
                state_before: LineState::Normal,
                state_after: LineState::Normal,
                palette,
                colors: &colors,
                ctx: OverlayContext {
                    frontmatter: Some(FrontmatterLine::Body),
                    col_offset: 5,
                    ..OverlayContext::default()
                },
            },
        );
        assert_eq!(ov.cells[0].unwrap().color, palette.text_muted);
    }

    #[test]
    fn blockquote_and_callouts_style_bars_tags_and_titles() {
        let palette = Palette::for_dark(false);
        let colors = DocColors::default();
        let (_, quote, _) = style_line("> quoted text", LineState::Normal);
        assert_eq!(quote.quote_bars.len(), 1);
        assert_eq!(quote.quote_bars[0].0, 0);
        assert!(quote.cells[2].is_some());
        assert_ne!(quote.cells[0].unwrap().color, quote.cells[2].unwrap().color);

        let (_, callout, _) = style_line("> [!WARNING] Do not edit `foo`", LineState::Normal);
        assert_eq!(callout.quote_bars.len(), 1);
        assert_eq!(callout.cells[4].unwrap().color, palette.warning);
        assert!(callout.cells[4].unwrap().bold);
        assert!(!callout.cells[2].unwrap().bold);
        assert!(callout.cells[13].unwrap().bold);
        assert_eq!(callout.bg_spans.len(), 1);

        let (_, cont, _) = style_line_with(
            "> continued body",
            LineState::Normal,
            palette,
            &colors,
            OverlayContext {
                callout_alert: Some(4),
                ..OverlayContext::default()
            },
        );
        assert_eq!(cont.quote_bars.len(), 1);
        assert_eq!(cont.quote_bars[0].1, palette.error.alpha(0.72));

        let (_, rule, _) = style_line("---", LineState::Normal);
        assert!(rule.cells.iter().all(|c| c.is_some()));
    }

    #[test]
    fn table_column_detection_and_highlight() {
        let row: Vec<char> = "| `a|b` | c\\|d | value |".chars().collect();
        assert_eq!(table_col_at(&row, 2), Some(0));
        assert_eq!(table_col_at(&row, 10), Some(1));
        assert_eq!(table_col_at(&row, 18), Some(2));

        let no_edges: Vec<char> = "one | two | three".chars().collect();
        assert_eq!(table_col_at(&no_edges, 0), Some(0));
        assert_eq!(table_col_at(&no_edges, 6), Some(1));
        assert_eq!(table_col_at(&no_edges, 14), Some(2));

        let palette = Palette::for_dark(false);
        let colors = DocColors::default();
        let (_, header, _) = style_line_with(
            "| Col A | Col B |",
            LineState::Normal,
            palette,
            &colors,
            OverlayContext {
                table: Some(TableLineRole::Active {
                    is_header: true,
                    is_caret_row: false,
                    active_col: 1,
                }),
                ..OverlayContext::default()
            },
        );
        assert!(header.cells[2].unwrap().bold);
        assert_eq!(header.bg_spans.len(), 1);
        assert_eq!((header.bg_spans[0].0, header.bg_spans[0].1), (9, 16));
        assert_ne!(
            header.cells[0].unwrap().color,
            header.cells[8].unwrap().color
        );
    }

    #[test]
    fn caret_line_reveals_markers_and_tasks_get_semantic_styles() {
        let palette = Palette::for_dark(false);
        let colors = DocColors::default();
        let (_, idle, _) = style_line_with(
            "**bold**",
            LineState::Normal,
            palette,
            &colors,
            OverlayContext::default(),
        );
        let (_, active, _) = style_line_with(
            "**bold**",
            LineState::Normal,
            palette,
            &colors,
            OverlayContext {
                is_caret_line: true,
                ..OverlayContext::default()
            },
        );
        assert!(active.cells[0].unwrap().color.a > idle.cells[0].unwrap().color.a);

        let (_, done, _) = style_line("- [x] finished", LineState::Normal);
        assert_eq!(done.cells[3].unwrap().color, palette.git_added);
        assert!(done.cells[3].unwrap().bold);
        assert_eq!(done.strike_spans.len(), 1);
        assert_eq!((done.strike_spans[0].0, done.strike_spans[0].1), (6, 14));

        let (_, open, _) = style_line("- [ ] todo", LineState::Normal);
        assert_eq!(open.cells[2].unwrap().color, palette.accent);
        assert!(open.strike_spans.is_empty());
    }
}

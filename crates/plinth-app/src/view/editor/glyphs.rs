//! 字形：按语法着色绘制一行文字，以及自动换行的分段与显示列的计算。

use plinth_config::RenderWhitespace;

use super::*;

/// 返回代码中 `kind` 类文字使用的字体：注释或主题显式指定斜体时用斜体，其余用正体。
fn token_font(kind: TokenKind, italic: bool) -> FontKind {
    if italic || kind == TokenKind::Comment {
        FontKind::MonoItalic
    } else {
        FontKind::Mono
    }
}

fn dim_factor_at(dimmed: &[(usize, usize, f32)], col: usize) -> f32 {
    let mut factor = 1.0_f32;
    for &(s, e, f) in dimmed {
        if col >= s && col < e {
            factor = factor.min(f);
        }
    }
    factor
}

/// 绘制自动换行时一行中的一段（`range` 范围内的字符），从第 `start` 格开始（后续各段先留出缩进），
/// 返回绘制结束时的格数。
pub(super) fn draw_glyph_run(
    app: &App,
    frame: &mut Frame<'_>,
    (chars, range, tokens): (&[char], Range<usize>, &[plinth_syntax::Token]),
    (origin_x, start, baseline, tab_width): (f32, usize, f32, usize),
    dimmed: &[(usize, usize, f32)],
    overrides: &[Option<super::markdown_source::CellStyle>],
    clip: Rect,
) -> usize {
    let p = &app.palette;
    let cell = app.metrics.cell;
    let mut cells = start;
    let mut token = tokens.partition_point(|t| t.end <= range.start);
    // emoji 序列随首字符整体绘制；`joined` 之前的字符已经绘制。
    let mut joined = range.start;
    let mut behind = text::Behind::before(chars, range.start);
    let mut painter = frame.cell_painter(app.fonts.code, baseline, cell, clip);
    let end_col = range.end;
    for col in range {
        let c = chars[col];
        let width = behind.cells(c, cells, tab_width);
        let x = origin_x + cells as f32 * cell;
        cells += width;
        if c == ' ' || c == '\t' || x > clip.right() || col < joined {
            continue;
        }
        while tokens.get(token).is_some_and(|t| t.end <= col) {
            token += 1;
        }
        let kind = tokens
            .get(token)
            .filter(|t| t.start <= col)
            .map_or(TokenKind::Text, |t| t.kind);
        let factor = dim_factor_at(dimmed, col);
        let ov = overrides.get(col).copied().flatten();
        let (base_color, style) = match ov {
            Some(o) => (o.color, o.faux()),
            None => p.token_style(kind),
        };
        let color = if factor < 1.0 {
            base_color.alpha(base_color.a * factor)
        } else {
            base_color
        };
        let font = match ov {
            Some(o) if o.italic => FontKind::MonoItalic,
            Some(_) => FontKind::Mono,
            None => token_font(kind, style.italic),
        };
        if ov.is_none()
            && let Some(run_len) = try_draw_ligature_run(
                &mut painter,
                (chars, end_col, col),
                (tokens, token),
                (dimmed, factor),
                (kind, style, font, x, color),
            )
        {
            joined = col + run_len;
            continue;
        }
        joined = col
            + draw_painted_grid_char(
                &mut painter,
                font,
                style.bold,
                x,
                width.max(1),
                (chars, col),
                color,
            );
    }
    cells
}

/// 计算自动换行时一行中列 `from..to` 的文本所在的各段，对每段调用 `f(段号, 起点格, 终点格)`。
///
/// 格从行的左边起数（后续各段的缩进计入其中）。非最后一段绘制到该段末尾，而不是下一段的开头；
/// 终点正好落在分段处时计入前一段末尾，下一段开头不会多出一块。
pub(super) fn wrapped_spans(
    chars: &[char],
    breaks: &plinth_core::wrap::Breaks,
    (from, to): (usize, usize),
    tab_width: usize,
    mut f: impl FnMut(usize, usize, usize),
) {
    let to = to.min(chars.len());
    let from = from.min(to);
    let first = breaks.row_of(from);
    let last = if to > from {
        breaks.row_of(to - 1)
    } else {
        first
    };
    for part in first..=last {
        let range = breaks.range(part, chars.len());
        let cell_at = |col: usize| {
            text::slice_cells(&chars[range.start..col], breaks.indent_of(part), tab_width)
        };
        f(
            part,
            cell_at(from.max(range.start)),
            cell_at(to.min(range.end).max(range.start)),
        );
    }
}

/// 第 `col` 个字符（空格或制表符）在 `mode` 下是否显示；`trailing` 是行尾空白开始的列，
/// `selected` 表示该列是否在选区内。
pub(in crate::view) fn whitespace_shown(
    mode: RenderWhitespace,
    col: usize,
    trailing: usize,
    selected: impl FnOnce() -> bool,
) -> bool {
    match mode {
        RenderWhitespace::None => false,
        RenderWhitespace::Selection => selected(),
        RenderWhitespace::Trailing => col >= trailing,
        RenderWhitespace::All => true,
    }
}

/// 返回 `chars` 行尾空白开始的列；行尾没有空白时是行长。
pub(in crate::view) fn trailing_whitespace(chars: &[char]) -> usize {
    chars.len()
        - chars
            .iter()
            .rev()
            .take_while(|c| matches!(c, ' ' | '\t'))
            .count()
}

/// 绘制一个空白符：空格为单元格中央的小圆点，制表符为占满其宽度的箭头。
///
/// `x`、`y` 是该字符的左上角，`width` 是其宽度（逻辑像素）。颜色取自缩进参考线，明显淡于文字。
pub(in crate::view) fn draw_whitespace_mark(
    app: &App,
    frame: &mut Frame<'_>,
    c: char,
    (x, y): (f32, f32),
    width: f32,
    clip: Rect,
) {
    /// 空格圆点的直径（逻辑像素）。
    const DOT: f32 = 2.0;
    /// 制表符箭头两端的留白（逻辑像素）。
    const TAB_PAD: f32 = 2.0;
    let color = app.palette.indent_guide_active;
    let mid = y + app.editor_line_height() / 2.0;
    if c == ' ' {
        let dot = Rect::new(x + width / 2.0 - DOT / 2.0, mid - DOT / 2.0, DOT, DOT);
        frame.rect_clipped(dot, color, DOT / 2.0, clip);
    } else {
        let shaft = Rect::new(
            x + TAB_PAD,
            mid - 0.5,
            (width - 2.0 * TAB_PAD).max(1.0),
            1.0,
        );
        frame.rect_clipped(shaft, color, 0.0, clip);
        let head = (shaft.right() - app.metrics.cell / 4.0, mid);
        crate::icons::chevron(
            frame,
            head,
            app.metrics.cell / 2.0,
            crate::icons::Direction::Right,
            color,
            clip,
        );
    }
}

/// Single-line geometry for [`draw_glyphs`].
#[derive(Clone, Copy)]
pub(in crate::view) struct GlyphLine {
    pub origin_x: f32,
    pub baseline: f32,
    pub tab_width: usize,
    pub clip: Rect,
}

/// 绘制一行的字符，按 `tokens` 着色，返回本行占用的格数。
pub(in crate::view) fn draw_glyphs(
    app: &App,
    frame: &mut Frame<'_>,
    chars: &[char],
    tokens: &[plinth_syntax::Token],
    line: GlyphLine,
) -> usize {
    let GlyphLine {
        origin_x,
        baseline,
        tab_width,
        clip,
    } = line;
    draw_glyphs_dimmed(
        app,
        frame,
        (chars, tokens),
        (origin_x, baseline, tab_width),
        &[],
        &[],
        clip,
    )
}

/// 同 [`draw_glyphs`]，支持按行内字符区间弱化前景对比度（用于专注模式）与 Markdown 源码样式覆盖。
pub(super) fn draw_glyphs_dimmed(
    app: &App,
    frame: &mut Frame<'_>,
    (chars, tokens): (&[char], &[plinth_syntax::Token]),
    (origin_x, baseline, tab_width): (f32, f32, usize),
    dimmed: &[(usize, usize, f32)],
    overrides: &[Option<super::markdown_source::CellStyle>],
    clip: Rect,
) -> usize {
    let p = &app.palette;
    let cell = app.metrics.cell;
    let mut cells = 0;
    let mut token = 0;
    // emoji 序列随首字符整体绘制；`joined` 之前的字符已经绘制。
    let mut joined = 0;
    let mut behind = text::Behind::default();
    let mut painter = frame.cell_painter(app.fonts.code, baseline, cell, clip);

    for (col, &c) in chars.iter().enumerate() {
        let width = behind.cells(c, cells, tab_width);
        let x = origin_x + cells as f32 * cell;
        cells += width;

        if x > clip.right() {
            break;
        }

        if c == ' ' || c == '\t' || col < joined {
            continue;
        }
        // 序列的首字符在裁剪框左侧时仍需绘制：合成的图形可能延伸到裁剪框内。
        let may_extend =
            chars.get(col + 1).is_some_and(|&n| n >= '\u{200d}') || is_ligature_punct(c);
        if x + width as f32 * cell < clip.x && (!may_extend || x + 32.0 * cell < clip.x) {
            continue;
        }

        while tokens.get(token).is_some_and(|t| t.end <= col) {
            token += 1;
        }

        let kind = tokens
            .get(token)
            .filter(|t| t.start <= col)
            .map_or(TokenKind::Text, |t| t.kind);
        let factor = dim_factor_at(dimmed, col);
        let ov = overrides.get(col).copied().flatten();
        let (base_color, style) = match ov {
            Some(o) => (o.color, o.faux()),
            None => p.token_style(kind),
        };
        let color = if factor < 1.0 {
            base_color.alpha(base_color.a * factor)
        } else {
            base_color
        };
        let font = match ov {
            Some(o) if o.italic => FontKind::MonoItalic,
            Some(_) => FontKind::Mono,
            None => token_font(kind, style.italic),
        };
        if ov.is_none()
            && let Some(run_len) = try_draw_ligature_run(
                &mut painter,
                (chars, chars.len(), col),
                (tokens, token),
                (dimmed, factor),
                (kind, style, font, x, color),
            )
        {
            joined = col + run_len;
            continue;
        }
        joined = col
            + draw_painted_grid_char(
                &mut painter,
                font,
                style.bold,
                x,
                width.max(1),
                (chars, col),
                color,
            );
    }
    cells
}

/// 绘制 CSV、TSV 的一行：每个字符绘制在对齐之后的单元格内，每一列使用一种颜色（循环使用
/// `COLORS`），分隔符颜色较淡。
///
/// 返回绘制结束时的格数。
pub(super) fn draw_columns(
    app: &App,
    frame: &mut Frame<'_>,
    (chars, positions, fields, separator): (&[char], &[usize], &[usize], char),
    origin_x: f32,
    baseline: f32,
    clip: Rect,
) -> usize {
    const COLORS: [TokenKind; 6] = [
        TokenKind::Text,
        TokenKind::Keyword,
        TokenKind::String,
        TokenKind::Function,
        TokenKind::Number,
        TokenKind::Builtin,
    ];
    let p = &app.palette;
    let cell = app.metrics.cell;
    let mut joined = 0;
    let mut painter = frame.cell_painter(app.fonts.code, baseline, cell, clip);
    for (col, &c) in chars.iter().enumerate() {
        let (start, end) = (positions[col], positions[col + 1]);
        let x = origin_x + start as f32 * cell;
        if x > clip.right() {
            break;
        }
        if c.is_whitespace() || x + (end - start) as f32 * cell < clip.x || col < joined {
            continue;
        }
        let field = fields[col];
        // 分隔符：其后的字符属于下一列（分隔符是行内最后一个字符时，其后没有字符）。
        let is_separator = c == separator && fields.get(col + 1).is_none_or(|&next| next != field);
        let color = if is_separator {
            p.text_dim
        } else {
            p.token(COLORS[field % COLORS.len()])
        };
        // 按字符自身的宽度绘制，不计入为对齐而留出的空白。
        let cells = text::char_cells(c, 0, 1).max(1);
        joined = col
            + draw_painted_grid_char(
                &mut painter,
                FontKind::Mono,
                false,
                x,
                cells,
                (chars, col),
                color,
            );
    }
    positions.last().copied().unwrap_or(0)
}

impl App {
    /// 为文档 `doc` 第 `line` 行的字符 `chars` 着色，结果写入 `tokens`，返回下一行行首的状态；
    /// 长行的结果跨帧复用（[`LineTokens`]）。
    pub(super) fn highlight_cached(
        &self,
        doc: &plinth_editor::Document,
        line: usize,
        language: &'static plinth_syntax::Language,
        chars: &[char],
        state: LineState,
        tokens: &mut Vec<plinth_syntax::Token>,
    ) -> LineState {
        if chars.len() < LONG_TOKENS_MIN {
            return plinth_syntax::highlight_line(language, chars, state, tokens);
        }
        let key = (doc.id, doc.revision, line, chars.len(), state, language.id);
        let mut cache = self.caches.line_tokens.borrow_mut();
        if let Some(i) = cache.entries.iter().position(|(k, ..)| *k == key) {
            let entry = cache.entries.remove(i);
            tokens.clear();
            tokens.extend_from_slice(&entry.1);
            let next = entry.2;
            cache.entries.push(entry);
            return next;
        }
        let next = plinth_syntax::highlight_line(language, chars, state, tokens);
        if cache.entries.len() >= LONG_TOKENS_LINES {
            cache.entries.remove(0);
        }
        cache.entries.push((key, tokens.clone(), next));
        next
    }
}

/// Whether `c` is an ASCII operator/delimiter character eligible for monospaced ligature runs.
#[inline]
pub(super) fn is_ligature_punct(c: char) -> bool {
    matches!(
        c,
        '!' | '#'
            | '$'
            | '%'
            | '&'
            | '*'
            | '+'
            | '-'
            | '.'
            | '/'
            | ':'
            | ';'
            | '<'
            | '='
            | '>'
            | '?'
            | '@'
            | '\\'
            | '^'
            | '|'
            | '~'
    )
}

/// Computes the exclusive end column of a contiguous ASCII operator run starting at `col`
/// that shares the same syntax token and focus-dimming factor (max 32 characters).
pub(super) fn ligature_run_end(
    chars: &[char],
    end_col: usize,
    col: usize,
    tokens: &[plinth_syntax::Token],
    token_idx: usize,
    dimmed: &[(usize, usize, f32)],
    factor: f32,
) -> usize {
    if col >= end_col || !is_ligature_punct(chars[col]) {
        return col;
    }
    let tok_kind = tokens
        .get(token_idx)
        .filter(|t| t.start <= col && col < t.end)
        .map_or(TokenKind::Text, |t| t.kind);
    let mut tok_i = token_idx;
    let limit = (col + 32).min(end_col);
    let mut end = col + 1;
    while end < limit && is_ligature_punct(chars[end]) {
        while tokens.get(tok_i).is_some_and(|t| t.end <= end) {
            tok_i += 1;
        }
        let next_kind = tokens
            .get(tok_i)
            .filter(|t| t.start <= end && end < t.end)
            .map_or(TokenKind::Text, |t| t.kind);
        if next_kind != tok_kind || (dim_factor_at(dimmed, end) - factor).abs() > 1e-4 {
            break;
        }
        end += 1;
    }
    end
}

#[inline]
fn try_draw_ligature_run(
    painter: &mut plinth_render::CellPainter<'_, '_>,
    (chars, end_col, col): (&[char], usize, usize),
    (tokens, token_idx): (&[plinth_syntax::Token], usize),
    (dimmed, factor): (&[(usize, usize, f32)], f32),
    (_kind, style, font, x, color): (TokenKind, plinth_render::Faux, FontKind, f32, Color),
) -> Option<usize> {
    let run_end = ligature_run_end(chars, end_col, col, tokens, token_idx, dimmed, factor);
    let run_len = run_end.saturating_sub(col);
    if run_len < 2 {
        return None;
    }
    let mut run_text = String::with_capacity(run_len);
    for &ch in &chars[col..run_end] {
        run_text.push(ch);
    }
    painter
        .draw_ligature_run(font, style.bold, x, &run_text, color)
        .then_some(run_len)
}

/// 复用单行 [`plinth_render::CellPainter`] 与调用方已算好的单字列宽 `cells` 绘制 `chars[col]`，
/// 避免非 ASCII 字符重复查询 Unicode 宽度表与裁剪/基线换算。
#[inline]
fn draw_painted_grid_char(
    painter: &mut plinth_render::CellPainter<'_, '_>,
    font: FontKind,
    bold: bool,
    x: f32,
    cells: usize,
    (chars, col): (&[char], usize),
    color: Color,
) -> usize {
    let c = chars[col];
    let next = chars.get(col + 1).copied();
    if !next.is_some_and(|next| plinth_emoji::may_join(c, next)) {
        painter.draw_char_styled(font, bold, x, cells, c, color);
        return 1;
    }
    let len = plinth_emoji::sequence_len(chars[col..].iter().copied());
    let span = text::sequence_cells(chars[col..col + len].iter().copied(), 0, 1).max(1);
    let unit: String = chars[col..col + len].iter().collect();
    if len == 1 || !painter.draw_sequence(font, x, span, &unit, color) {
        painter.draw_char_styled(font, bold, x, span, c, color);
    }
    len
}

/// 在等宽网格上绘制 `chars[col]`，返回已处理的字符数：该字符及其后属于同一 emoji 序列的字符。
///
/// 序列由 emoji 字体合成一个图形，占 [`text::sequence_cells`] 给出的列数；无法合成时只绘制首字符。
/// `(font, size, cell)` 是字体、字号和一格的宽度，`(x, baseline)` 是该字符所在格的左边缘和基线。
pub(in crate::view) fn draw_grid_char(
    frame: &mut Frame<'_>,
    (font, size, cell): (FontKind, f32, f32),
    (x, baseline): (f32, f32),
    (chars, col): (&[char], usize),
    color: Color,
    clip: Rect,
) -> usize {
    let c = chars[col];
    let next = chars.get(col + 1).copied();
    if !next.is_some_and(|next| plinth_emoji::may_join(c, next)) {
        let cells = text::char_cells(c, 0, 1).max(1);
        frame.cell_char(font, size, x, baseline, cell, cells, c, color, clip);
        return 1;
    }
    let len = plinth_emoji::sequence_len(chars[col..].iter().copied());
    let span = text::sequence_cells(chars[col..col + len].iter().copied(), 0, 1).max(1);
    let unit: String = chars[col..col + len].iter().collect();
    if len == 1 || !frame.cell_sequence(font, size, x, baseline, cell, span, &unit, color, clip) {
        frame.cell_char(font, size, x, baseline, cell, span, c, color, clip);
    }
    len
}

/// 返回 `chars` 中各字符在等宽网格上占的格数，制表符按 `tab_width` 计。
///
/// 与 [`text::Behind::cells`] 的区别：控制字符和孤立的组合符号占 1 格，
/// 只有 emoji 序列的后续字符占 0 格。用于输入法组字和定义列表中的预览，其中每个字符都必须可见。
pub(in crate::view) fn loose_cells(chars: &[char], tab_width: usize) -> Vec<usize> {
    let mut behind = text::Behind::default();
    let mut cells = 0;
    (chars.iter().enumerate())
        .map(|(col, &c)| {
            let before = |back: usize| col.checked_sub(back).map(|k| chars[k]);
            let member = plinth_emoji::joined((before(2), before(1)), c);
            let width = behind.cells(c, cells, tab_width);
            let width = if member { width } else { width.max(1) };
            cells += width;
            width
        })
        .collect()
}

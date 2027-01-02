//! 输入框的绘制：会换行的多行输入区、单行的输入条，以及插入点。

use super::*;

/// 多行输入框的行高（逻辑像素）。
pub(super) const AREA_LINE: f32 = 20.0;

/// 多行输入框（[`TextField::multiline`]）按宽度折好的行：[`wrap_area_field`] 排一次，框的高度
/// 按它的行数定，再交给 [`draw_area_field`] 绘制：一帧里只测量一次宽度、只做一次折行。
pub(super) struct AreaWrap {
    font: FontKind,
    size: f32,
    /// 排版用的文字：输入法组字中的文字插在光标处。
    display: String,
    /// 组字中的文字的字节数。
    preedit: usize,
    /// 每个显示行的起点（`display` 里的字节偏移）。
    row_starts: Vec<usize>,
    /// 组字文字的起点和终点：（行，x）；没有组字时都是光标的位置。
    preedit_span: ((u32, f32), (u32, f32)),
    caret_point: (u32, f32),
    /// 每个字素边界的（输入框文字里的字节偏移，x），见 [`FieldView::stops`]。
    stops: Vec<(usize, f32)>,
    /// 每个边界在第几个显示行，见 [`FieldView::rows`]。
    rows: Vec<u32>,
    /// 因宽度不足而折行的各显示行的末尾，见 [`FieldView::ends`]。
    ends: Vec<(u32, usize, f32)>,
}

impl AreaWrap {
    /// 折行以后有几行。
    pub(super) fn lines(&self) -> usize {
        self.row_starts.len()
    }
}

/// 折行过程中的一个字素边界：`display` 中的字节偏移、x 坐标和所在的显示行。
struct Boundary {
    pos: usize,
    x: f32,
    row: u32,
}

/// 把多行输入框 `field` 的文字按 `width` 折行，换行符开始新的一行；记下每个字素边界在哪一行、
/// 哪个位置（供点击、拖选和上下移动）。
///
/// 一行放不下时在最近的可折行处折行，整个词移到下一行；一个词比一行还宽时从放不下的字素处
/// 折行。哪里可以折行与编辑区相同（[`plinth_core::wrap::can_break`]）：`，。）` 不放在行首，`（`
/// 不留在行末。有焦点时输入法组字中的文字插在光标处一起折行。
pub(crate) fn wrap_area_field(
    app: &App,
    frame: &mut Frame<'_>,
    width: f32,
    field: &mut TextField,
    focused: bool,
) -> AreaWrap {
    wrap_area_field_font(
        app,
        frame,
        width,
        field,
        focused,
        FontKind::Ui,
        app.fonts.ui,
    )
}

pub(crate) fn wrap_area_field_font(
    app: &App,
    frame: &mut Frame<'_>,
    width: f32,
    field: &mut TextField,
    focused: bool,
    font: FontKind,
    size: f32,
) -> AreaWrap {
    let preedit = if focused {
        app.ime.field_preedit.as_str()
    } else {
        ""
    };
    let (from, to) = field.selection();
    let caret = field.caret();
    let pl = preedit.len();
    let replacing = pl > 0 && from != to;
    let insert_at = if replacing { from } else { caret };
    let tail_from = if replacing { to } else { caret };
    // 排版用的文字：组字中的文字替换当前选区（无选区时插在光标处），记下的边界都换回输入框文字里的位置。
    let display = {
        let text = field.text();
        format!("{}{preedit}{}", &text[..insert_at], &text[tail_from..])
    };
    let to_field = |pos: usize| {
        if pos <= insert_at {
            pos
        } else {
            tail_from + (pos - insert_at - pl)
        }
    };
    let in_preedit = |pos: usize| pos > insert_at && pos <= insert_at + pl;

    // 复用上一帧的三张表，不必每帧重新分配。
    let mut stops = std::mem::take(&mut field.view.stops);
    let mut rows = std::mem::take(&mut field.view.rows);
    let mut ends = std::mem::take(&mut field.view.ends);
    stops.clear();
    rows.clear();
    ends.clear();
    let (mut x, mut row) = (0.0, 0u32);
    let mut all = vec![Boundary { pos: 0, x, row }];
    // 每个显示行的起点（排版文字里的字节偏移）。
    let mut row_starts = vec![0];
    // 当前行中最近一个可折行的边界在 `all` 中的下标，以及上一个字素的最后一个字符。
    let mut opportunity: Option<usize> = None;
    let mut previous: Option<char> = None;
    for (start, grapheme) in display.grapheme_indices(true) {
        let end = start + grapheme.len();
        if grapheme == "\n" {
            row += 1;
            x = 0.0;
            row_starts.push(end);
            opportunity = None;
            previous = None;
            all.push(Boundary { pos: end, x, row });
            continue;
        }
        let first = grapheme.chars().next().unwrap_or(' ');
        if previous.is_some_and(|p| plinth_core::wrap::can_break(p, first)) {
            opportunity = Some(all.len() - 1);
        }
        previous = grapheme.chars().next_back();
        let w = frame.measure(font, size, grapheme);
        // 放不下：从最近的可折行处起换到下一行；该行没有可折行处时只把这个字素换到下一行。
        // 折行处的边界归入下一行的开头，上一行末尾的位置另记在 `ends` 中。
        while x > 0.0 && x + w > width {
            let last = all.len() - 1;
            let at = opportunity.filter(|&i| all[i].x > 0.0).unwrap_or(last);
            let shift = all[at].x;
            if !in_preedit(all[at].pos) {
                ends.push((row, to_field(all[at].pos), shift));
            }
            row += 1;
            row_starts.push(all[at].pos);
            for boundary in &mut all[at..] {
                boundary.x -= shift;
                boundary.row = row;
            }
            x -= shift;
            opportunity = None;
        }
        x += w;
        all.push(Boundary { pos: end, x, row });
    }
    // 组字文字的起点和终点；没有组字时两者都是光标的位置。
    let place = |pos: usize| {
        let found = all.iter().find(|b| b.pos >= pos).or(all.last());
        found.map_or((0, 0.0), |b| (b.row, b.x))
    };
    let (mut pre_start, mut pre_end) = (place(insert_at), place(insert_at + pl));
    // 光标位于折行处并显示在上一行末尾。
    if pl == 0
        && field.caret_upstream()
        && let Some(&(row, _, x)) = ends.iter().find(|&&(_, pos, _)| pos == caret)
    {
        (pre_start, pre_end) = ((row, x), (row, x));
    }
    for boundary in all.iter().filter(|b| !in_preedit(b.pos)) {
        stops.push((to_field(boundary.pos), boundary.x));
        rows.push(boundary.row);
    }
    AreaWrap {
        font,
        size,
        display,
        preedit: pl,
        row_starts,
        preedit_span: (pre_start, pre_end),
        caret_point: if pl == 0 {
            pre_end
        } else {
            place(insert_at + app.ime.prefix(preedit).len())
        },
        stops,
        rows,
        ends,
    }
}

/// 在 `area` 里绘制多行输入框 `field`：选区、文字、组字的下划线和光标，`wrap` 是按 `area` 的
/// 宽度折好的行（见 [`wrap_area_field`]）。
///
/// 文字超出高度时纵向滚动，使光标所在的行始终可见。
///
/// 有焦点时返回光标的矩形，供输入法候选框定位。
pub(crate) fn draw_area_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    wrap: AreaWrap,
    placeholder: &str,
    focused: bool,
) -> Option<Rect> {
    let focused = focused && app.window_active();
    let p = &app.palette;
    let AreaWrap {
        font,
        size,
        display,
        preedit: pl,
        row_starts,
        preedit_span: (pre_start, pre_end),
        caret_point,
        stops,
        rows,
        ends,
    } = wrap;

    // 纵向滚动：光标或文字变了，光标（组字文字的末尾）所在的行露在区域里；都没变时保持
    // 滚轮设定的滚动量。滚动量不超出文字范围。
    let caret_row = caret_point.0;
    let visible = (area.h / AREA_LINE).floor().max(1.0) as u32;
    let last_row = row_starts.len() as u32 - 1;
    let follow = (field.caret(), display.len());
    let mut scroll = field.view.scroll;
    if field.view.follow != Some(follow) || pl != 0 {
        let caret_top = caret_row as f32 * AREA_LINE;
        if caret_top < scroll {
            scroll = caret_top;
        } else if caret_row >= visible
            && caret_top + AREA_LINE > scroll + visible as f32 * AREA_LINE
        {
            scroll = (caret_row + 1 - visible) as f32 * AREA_LINE;
        }
    }
    let max = (last_row + 1).saturating_sub(visible) as f32 * AREA_LINE;
    let scroll = scroll.clamp(0.0, max);
    let top = area.y - scroll;
    field.view = FieldView {
        area,
        origin: area.x,
        scroll,
        stops,
        rows,
        ends,
        top,
        line_height: AREA_LINE,
        measured: None,
        follow: Some(follow),
        wheeled: None,
    };
    let view = &field.view;
    let band = |row: u32| Rect::new(area.x, top + row as f32 * AREA_LINE, area.w, AREA_LINE);

    if display.is_empty() {
        ui_text(frame, app, area.x, band(0), placeholder, p.text_dim, area);
        // 光标与输入文字后的位置相同，位于文字起点，不向左越出文字区域。
        if focused && app.blink.visible {
            draw_field_caret(frame, p, area.x, band(0), area.inset(-3.0, 0.0));
        }
        return focused.then(|| Rect::new(area.x, area.y + 2.0, 2.0, 16.0));
    }

    // 选区：逐行绘制；正在组字时选区已由组字文字替代显示，不绘制选区底色。
    let (from, to) = field.selection();
    if from != to && pl == 0 {
        let color = if focused {
            p.selection
        } else {
            p.selected_inactive
        };
        let mut start = 0;
        for r in 0..=last_row {
            let end = start + view.rows[start..].partition_point(|&row| row <= r);
            let in_row = &view.stops[start..end];
            start = end;
            let (Some(first), Some(last)) = (in_row.first(), in_row.last()) else {
                continue;
            };
            let (a, b) = (from.max(first.0), to.min(last.0));
            // 这一行里有选中的字，或者选区跨过了这一行末尾的换行符。
            let crosses_end = from <= last.0 && to > last.0;
            if a >= b && !crosses_end {
                continue;
            }
            let x_at = |pos: usize| in_row.iter().find(|s| s.0 >= pos).map_or(last.1, |s| s.1);
            // 选区跨过行尾时多绘制 6 逻辑像素，表示换行符也被选中。
            let tail = if to > last.0 { 6.0 } else { 0.0 };
            let (x0, x1) = (area.x + x_at(a), area.x + x_at(b) + tail);
            let rect = Rect::new(x0, band(r).y + 1.0, (x1 - x0).max(2.0), AREA_LINE - 2.0);
            frame.rect_clipped(rect, color, 3.0, area);
        }
    }

    // 文字：每个显示行一段，从这一行的起点到下一行的起点，去掉行尾的换行符。
    let color = if focused { p.text } else { p.text_muted };
    for (r, &start) in row_starts.iter().enumerate() {
        let end = row_starts.get(r + 1).copied().unwrap_or(display.len());
        let segment = display[start..end].trim_end_matches('\n');
        let line = band(r as u32);
        if line.bottom() > area.y && line.y < area.bottom() {
            if font == FontKind::Mono {
                let metrics = frame.metrics(font, size);
                let baseline = line.y + (line.h + metrics.ascent - metrics.descent) / 2.0;
                frame.text(font, size, area.x, baseline, segment, color, area);
            } else {
                ui_text(frame, app, area.x, line, segment, color, area);
            }
        }
    }

    // 组字文字下面一道强调色的下划线（跨行时每行各绘制一段）。
    if pl > 0 {
        for r in pre_start.0..=pre_end.0 {
            let x0 = if r == pre_start.0 { pre_start.1 } else { 0.0 };
            let x1 = if r == pre_end.0 { pre_end.1 } else { area.w };
            let line = band(r);
            let underline = Rect::new(area.x + x0, line.y + line.h / 2.0 + 8.0, x1 - x0, 1.0);
            frame.rect_clipped(underline, p.accent, 0.0, area);
        }
    }

    let line = band(caret_point.0);
    let x = area.x + caret_point.1;
    if focused && app.blink.visible && (from == to || pl > 0) {
        draw_field_caret(frame, p, x, line, area.inset(-3.0, 0.0));
    }
    focused.then(|| Rect::new(x, line.y + 2.0, 2.0, 16.0))
}

/// 输入光标的宽度（逻辑像素）。
const CARET_W: f32 = 1.5;

/// 绘制输入光标：在 `row` 内垂直居中，不超出 `clip`。
///
/// `x` 是字素边界的横坐标，光标以该边界为中线：两侧的字形都不被光标遮住。
fn draw_field_caret(frame: &mut Frame<'_>, p: &Palette, x: f32, row: Rect, clip: Rect) {
    let x = (x - CARET_W / 2.0).min(clip.right() - CARET_W);
    frame.rect_clipped(
        Rect::new(x, row.y + (row.h - 16.0) / 2.0, CARET_W, 16.0),
        p.caret,
        0.0,
        clip,
    );
}

/// 绘制浮动条中的一个输入框：选区、文本、输入法组字和光标。
///
/// 文本比 `area` 宽时横向滚动，使光标始终可见。同时把本次绘制的几何信息写入 `field.view`，
/// 供点击和拖选时使用。
///
/// 有焦点时返回光标的矩形，供输入法候选框定位。
/// 遮盖输入框中一个圆点占的宽度（逻辑像素）。
const MASK_W: f32 = 10.0;
/// 遮盖输入框中圆点的直径（逻辑像素）：不随字体变化，圆点大小在各平台上一致。
const MASK_DOT: f32 = 6.0;

/// 从 `x` 起绘制 `count` 个圆点，返回末尾的横坐标。
fn draw_mask(frame: &mut Frame<'_>, x: f32, area: Rect, count: usize, color: Color) -> f32 {
    let y = area.y + (area.h - MASK_DOT) / 2.0;
    for i in 0..count {
        let dot_x = x + i as f32 * MASK_W + (MASK_W - MASK_DOT) / 2.0;
        let dot = Rect::new(dot_x, y, MASK_DOT, MASK_DOT);
        frame.rect_clipped(dot, color, MASK_DOT / 2.0, area);
    }
    x + count as f32 * MASK_W
}

pub(in crate::view) fn draw_bar_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
) -> Option<Rect> {
    draw_bar_field_sized(app, frame, area, field, placeholder, focused, app.fonts.ui)
}

/// 使用指定界面字号绘制单行输入框（使未聚焦态与聚焦态严格保持同字号、同基线，不产生点击放大跳动）。
pub(in crate::view) fn draw_bar_field_sized(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
    size: f32,
) -> Option<Rect> {
    let style = BarFieldStyle::ui(app, area, size, &app.palette);
    draw_bar_field_styled(app, frame, area, field, placeholder, focused, style)
}

/// 输入条的字形度量和配色。局部控件可独立指定颜色，无需修改窗口主题。
pub(super) struct BarFieldStyle<'a> {
    pub(super) palette: &'a Palette,
    pub(super) font: FontKind,
    pub(super) size: f32,
    pub(super) baseline: f32,
}

impl<'a> BarFieldStyle<'a> {
    pub(super) fn ui(app: &App, area: Rect, size: f32, palette: &'a Palette) -> Self {
        Self {
            palette,
            font: FontKind::Ui,
            size,
            baseline: ui_baseline(app, area, size),
        }
    }
}

pub(super) fn draw_bar_field_styled(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
    style: BarFieldStyle<'_>,
) -> Option<Rect> {
    draw_bar_field_content(
        frame,
        area,
        field,
        placeholder,
        style,
        (focused && app.window_active()).then_some(&app.ime),
        app.blink.visible,
    )
}

/// 只借用聚焦输入框所需的组字状态，让面板原地绘制输入框，避免临时清空决定列表模式的查询。
pub(super) fn draw_bar_field_content(
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    style: BarFieldStyle<'_>,
    focused_ime: Option<&crate::app::input::ImeState>,
    blink_visible: bool,
) -> Option<Rect> {
    let focused = focused_ime.is_some();
    let BarFieldStyle {
        palette: p,
        font,
        size,
        baseline,
    } = style;
    let preedit = focused_ime.map_or("", |ime| ime.field_preedit.as_str());
    // 遮盖输入框把每个字素绘制为一个圆点，输入法组字中的文本同样遮盖。
    let masked = field.is_masked();
    let count = |text: &str| text.graphemes(true).count();

    // 记录每个字素簇（grapheme）边界相对文本起点的 x 偏移（逻辑像素）。界面字体不做字距调整，
    // 逐个字素量出的宽度之和与整段文本的宽度相同。文字和字号都没变时沿用上一帧量好的结果
    // （`FieldView::measured`）：输入框每帧都画，文字很长时逐个量是主要开销。
    let mut stops = std::mem::take(&mut field.view.stops);
    let fresh = field
        .view
        .measured
        .as_ref()
        .is_some_and(|(text, at)| text == field.text() && *at == size);
    if !fresh || stops.is_empty() {
        stops.clear();
        let mut width = 0.0;
        stops.push((0, 0.0));
        for (start, grapheme) in field.text().grapheme_indices(true) {
            width += if masked {
                MASK_W
            } else {
                frame.measure(font, size, grapheme)
            };
            stops.push((start + grapheme.len(), width));
        }
        field.view.measured = Some((field.text().to_owned(), size));
    }
    let width = stops.last().map_or(0.0, |&(_, x)| x);

    // 仅当光标（连同输入法组字中的文本）超出可见范围时才横向滚动；文本变短时滚动量相应回收。
    let (from, to) = field.selection();
    let replacing = !preedit.is_empty() && from != to;
    let x_at = |pos: usize| stops[stops.partition_point(|&(p, _)| p < pos)].1;
    let caret_x = if replacing {
        x_at(from)
    } else {
        x_at(field.caret())
    };
    let selected_w = if replacing {
        x_at(to) - x_at(from)
    } else {
        0.0
    };
    let preedit_w = if masked {
        count(preedit) as f32 * MASK_W
    } else {
        frame.measure(font, size, preedit)
    };
    let visual_width = (width - selected_w).max(0.0) + preedit_w;
    let room = area.w - 4.0;
    let mut scroll = field.view.scroll;
    // 滚轮滚动之后，光标和文字都未变化时不跟随光标。
    let here = (field.caret(), field.text().len());
    let wheeled = field
        .view
        .wheeled
        .filter(|&at| at == here && preedit.is_empty());

    if wheeled.is_none() {
        if caret_x + preedit_w - scroll > room {
            scroll = caret_x + preedit_w - room;
        }
        scroll = scroll.min(caret_x);
    }

    scroll = scroll.min((visual_width - room).max(0.0)).max(0.0);
    let origin = area.x - scroll;
    field.view = FieldView {
        area,
        origin,
        scroll,
        stops,
        measured: field.view.measured.take(),
        wheeled,
        ..FieldView::default()
    };

    let caret_h = (size * 1.25).round().clamp(12.0, 16.0).min(area.h.max(1.0));
    let caret_y = area.y + (area.h - caret_h) / 2.0;
    let caret_rect = |x: f32| Rect::new(x, caret_y, 2.0, caret_h);
    let draw_caret = |frame: &mut Frame<'_>, x: f32| {
        let clip = area.inset(-3.0, 0.0);
        let cx = (x - CARET_W / 2.0).min(clip.right() - CARET_W);
        frame.rect_clipped(Rect::new(cx, caret_y, CARET_W, caret_h), p.caret, 0.0, clip);
    };

    let text = field.text();
    if text.is_empty() && preedit.is_empty() {
        frame.text(font, size, area.x, baseline, placeholder, p.text_dim, area);

        // 没有文本时，光标绘制在占位文本左侧，不覆盖占位文本的第一个字符。
        if focused && blink_visible {
            draw_caret(frame, area.x - 3.0);
        }

        return focused.then(|| caret_rect(area.x));
    }

    if from != to && preedit.is_empty() {
        let (x0, x1) = (origin + field.view.x_of(from), origin + field.view.x_of(to));
        let sel_h = (caret_h + 4.0).min(area.h);
        let sel_y = (caret_y - 2.0).max(area.y);
        let rect = Rect::new(x0, sel_y, x1 - x0, sel_h);
        let color = if focused {
            p.selection
        } else {
            p.selected_inactive
        };
        frame.rect_clipped(rect, color, 3.0, area);
    }

    // 输入法组字中的文本替换当前选区（无选区时插在光标处），绘制在前后两段文本之间。
    let color = if focused { p.text } else { p.text_muted };
    let (before, after) = if replacing {
        (&text[..from], &text[to..])
    } else {
        text.split_at(field.caret())
    };
    let mut x = if masked {
        draw_mask(frame, origin, area, count(before), color)
    } else {
        frame.text(font, size, origin, baseline, before, color, area)
    };

    let mut caret_at = x;
    if let Some(ime) = focused_ime
        && !preedit.is_empty()
    {
        let start = x;
        x = if masked {
            draw_mask(frame, x, area, count(preedit), p.text)
        } else {
            frame.text(font, size, x, baseline, preedit, p.text, area)
        };
        let underline = Rect::new(
            start,
            (baseline + 2.0).min(area.bottom() - 1.0),
            x - start,
            1.0,
        );
        frame.rect_clipped(underline, p.accent, 0.0, area);
        let prefix = ime.prefix(preedit);
        caret_at = start
            + if masked {
                count(prefix) as f32 * MASK_W
            } else {
                frame.measure(font, size, prefix)
            };
    }

    if masked {
        draw_mask(frame, x, area, count(after), color);
    } else {
        frame.text(font, size, x, baseline, after, color, area);
    }

    // 有选区且不在组字时不显示光标，选区本身已指示位置。
    if focused && blink_visible && (from == to || !preedit.is_empty()) {
        draw_caret(frame, caret_at);
    }

    focused.then(|| caret_rect(caret_at))
}

/// 绘制查找选项的三个开关：区分大小写 `Aa`、全字匹配 `ab`、正则 `.*`。
///
/// 查找条、终端查找条和搜索面板共用这一控件。`toggles` 的每一项依次为：位置、是否开启、鼠标是否悬停。
pub(in crate::view) fn draw_search_options(
    app: &App,
    frame: &mut Frame<'_>,
    toggles: [(Rect, bool, bool); 3],
    clip: Rect,
) {
    for (rect, on, hovered) in toggles {
        draw_toggle(
            frame,
            &app.palette,
            rect,
            clip,
            ButtonState {
                hovered,
                active: on,
            },
        );
    }
    draw_search_option_icons(app, frame, toggles.map(|(r, on, _)| (r, on)), clip);
}

/// 查找条与搜索面板的底色不同，图标和选中状态共用。
pub(in crate::view) fn draw_search_option_icons(
    app: &App,
    frame: &mut Frame<'_>,
    toggles: [(Rect, bool); 3],
    clip: Rect,
) {
    let p = &app.palette;
    for (i, (rect, on)) in toggles.into_iter().enumerate() {
        let color = if on { p.accent } else { p.text_muted };
        let (cx, cy) = center(rect);

        match i {
            0 => {
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, "Aa");
                ui_text_small(frame, app, cx - w / 2.0, rect, "Aa", color, clip);
            }
            1 => {
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, "ab");
                let raised = Rect::new(rect.x, rect.y - 2.0, rect.w, rect.h);
                ui_text_small(frame, app, cx - w / 2.0, raised, "ab", color, clip);
                icons::word_bracket(frame, (cx, cy + 6.0), 13.0, color, clip);
            }
            _ => icons::with_emphasized(on, || {
                icons::regex(frame, (cx, cy), color, clip);
            }),
        }
    }
}

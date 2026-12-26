//! 表格的排版：列宽的分配、单元格的折行和对齐。

use super::*;

/// 表格单列允许调整到的最小宽度（逻辑像素）。
pub const MIN_TABLE_COL_WIDTH: f32 = 48.0;

impl Cx<'_, '_> {
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub(super) fn table(
        &mut self,
        aligns: &[Align],
        rows: &[Vec<Inline>],
        head: bool,
        x: f32,
        y: f32,
        width: f32,
        env: Env,
        record_patch: bool,
        out: &mut Out,
    ) -> Flow {
        // 表格的字号比正文小一级（正文 16 时为 14），表格内信息密度更高；内边距和行高随之缩放。
        let base = (self.base * self.style.table_scale).round();
        let first_item = out.items.len();
        let (pad_x, pad_y) = (
            self.style
                .table_padding_x
                .map_or_else(|| self.base.round(), |em| (base * em).round()),
            (base * self.style.table_padding_y.unwrap_or(0.5)).round(),
        );
        let cols = rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(aligns.len());
        if cols == 0 {
            return Flow::default();
        }
        let direction = self.text_direction;
        let head_text_color = self.colors.elements.table_head_text.unwrap_or(env.color);
        let table_font = match self.style.table_font {
            plinth_theme::TableFont::Body => FontKind::Body,
            plinth_theme::TableFont::Mono => FontKind::Mono,
        };
        let para = |header: bool, col: usize| Para {
            font: table_font,
            weight: if header {
                self.style.table_header_weight
            } else {
                None
            },
            size: base,
            bold: header,
            strike: false,
            color: if header { head_text_color } else { env.color },
            line: self.style.table_line_height,
            letter_spacing: None,
            align: aligns.get(col).copied().unwrap_or(Align::None),
            keep_spaces: false,
            first_line_indent: 0.0,
            direction,
            flush_leading_code: false,
        };
        let live = self.caret_cell();
        // 输入领先于异步解析时，将位于当前编辑单元格之后的静态单元格源码起点按当前长度差平移，
        // 避免刚输入的多字节字符（如中文）与下一列未平移的旧起点撞车导致光标跳列。
        let live_delta = self.raw.as_ref().map_or(0, |raw| raw.source_delta);
        let has_images = rows.iter().flatten().any(|cell| !cell.images.is_empty());
        let custom = self.table_widths.filter(|w| w.len() == cols);
        let (min, max, col_bounds) =
            self.column_bounds_cached(rows, cols, &live, pad_x, has_images, |r, c| {
                para(head && r == 0, c)
            });
        let allow_hscroll = self.horizontal_scroll && out.options.table_horizontal_scroll;
        let readable_size = if allow_hscroll { base } else { 0.0 };
        let widths = column_widths(&min, &max, width, readable_size, has_images, custom);
        let total: f32 = widths.iter().sum::<f32>() + 1.0;
        let default_borders = self.style.table_outer_border_width == 1.0
            && self.style.table_header_border_width == 1.0
            && self.style.table_inner_border_width == 1.0
            && self.style.table_border_style == plinth_theme::BorderStyle::Solid
            && self.style.table_shadow.is_none()
            && !self.style.table_header_uppercase;
        let record = record_patch
            && allow_hscroll
            && custom.is_none()
            && matches!(
                self.style.table,
                plinth_theme::TableStyle::Grid | plinth_theme::TableStyle::Horizontal
            )
            && default_borders
            && rows.len() >= block::HUGE_TABLE_ROWS
            && out.items.is_empty()
            && col_bounds.is_some();
        let mut row_entries = if record {
            Vec::with_capacity(rows.len())
        } else {
            Vec::new()
        };
        let mut top = y;
        let mut first_baseline = None;
        let mut lines = vec![top];
        for (r, row) in rows.iter().enumerate() {
            let item_start = out.items.len() as u32;
            let tb_start = self.text.len();
            let ch_start = self.chars;
            let (row_h, row_baseline) = self.table_row(
                r,
                row,
                head,
                aligns,
                &widths,
                total,
                x,
                top,
                base,
                pad_x,
                pad_y,
                env,
                &live,
                live_delta,
                &mut out.items,
            );
            if r == 0 {
                first_baseline = row_baseline;
            }
            if record {
                let fallback_src = row_entries
                    .last()
                    .map_or(0, |e: &block::TableRowEntry| e.source_start);
                let src = row
                    .iter()
                    .find(|cell| !cell.map.is_empty())
                    .map_or(fallback_src, |cell| cell.source);
                row_entries.push(block::TableRowEntry {
                    items: item_start..out.items.len() as u32,
                    text_bytes: tb_start..self.text.len(),
                    chars: ch_start..self.chars,
                    top,
                    height: row_h,
                    source_start: src,
                    content_hash: block::table_row_content_hash(row),
                });
            }
            top += row_h;
            lines.push(top);
        }
        let lines_start = out.items.len() as u32;
        // 边框：圆角的外框，行之间一道横线，列之间一道细竖线（支持三线表不同线宽）。
        let outer_w = self.style.table_outer_border_width;
        let header_w = self.style.table_header_border_width;
        let inner_w = self.style.table_inner_border_width;
        for (idx, &line_y) in lines[1..lines.len() - 1].iter().enumerate() {
            let line_h = if head && idx == 0 { header_w } else { inner_w };
            if line_h > 0.0 {
                out.items.push(Item::Fill {
                    rect: Rect::new(x + 1.0, line_y, total - 2.0, line_h),
                    color: self.colors.table_line,
                    radius: 0.0,
                });
            }
        }
        if inner_w > 0.0
            && matches!(
                self.style.table,
                plinth_theme::TableStyle::Grid | plinth_theme::TableStyle::GridStriped
            )
        {
            let mut col_x = x;
            for w in &widths[..widths.len().saturating_sub(1)] {
                col_x += w;
                out.items.push(Item::Fill {
                    rect: Rect::new(col_x, y + 1.0, inner_w, (top - y - 1.0).max(0.0)),
                    color: self.colors.table_line,
                    radius: 0.0,
                });
            }
        }
        let table_rect = Rect::new(x, y, total, top - y + 1.0);
        if let Some(shadow) = self.style.table_shadow {
            let default_shadow = if shadow.blur <= 0.5 {
                self.colors.text
            } else {
                Color::hex(0x000000).alpha(if self.dark { 0.35 } else { 0.14 })
            };
            let mut sh =
                block_shadow_items(table_rect, self.style.table_radius, shadow, default_shadow);
            if !sh.is_empty() {
                // 表格主体行背景透明，在投影之上先铺一层纸面底色，只让偏移阴影露在表框外侧。
                sh.push(Item::Fill {
                    rect: table_rect,
                    color: self.colors.surface,
                    radius: self.style.table_radius,
                });
                out.items.splice(first_item..first_item, sh);
            }
        }
        if outer_w > 0.0 {
            if matches!(
                self.style.table,
                plinth_theme::TableStyle::Grid | plinth_theme::TableStyle::GridStriped
            ) || (self.style.table == plinth_theme::TableStyle::Horizontal
                && self.style.table_frame)
            {
                push_styled_border(
                    &mut out.items,
                    table_rect,
                    self.style.table_radius,
                    outer_w,
                    self.style.table_border_style,
                    self.colors.table_frame,
                    self.colors.bevel_light,
                    self.colors.bevel_dark,
                );
            } else if self.style.table == plinth_theme::TableStyle::Horizontal {
                for line_y in [y, top] {
                    out.items.push(Item::Fill {
                        rect: Rect::new(x, line_y, total, outer_w),
                        color: self.colors.table_frame,
                        radius: 0.0,
                    });
                }
            }
        }
        let col_aligns: Vec<Align> = (0..cols)
            .map(|c| aligns.get(c).copied().unwrap_or_default())
            .collect();
        // A quote can share its parent's list depth. Anchor the table to
        // its own contents even when it is the only child of a quote.
        let source = rows
            .iter()
            .flatten()
            .find(|c| !c.map.is_empty())
            .or_else(|| rows.iter().flatten().next())
            .map_or(0, |c| c.source as u32);
        let rel_range = if record_patch {
            0..u32::MAX
        } else {
            source..source
        };
        out.items.push(Item::Table {
            rect: table_rect,
            source,
            align: live
                .as_ref()
                .map(|(_, c, ..)| aligns.get(*c).copied().unwrap_or_default()),
            aligns: col_aligns.into(),
            cols: widths.clone().into(),
            rows: lines.windows(2).map(|w| w[1] - w[0]).collect(),
        });
        self.push_source_target(
            out,
            Rect::new(x, y, total.min(width), top - y + 1.0),
            rel_range,
            SourceBlockKind::Table,
            Arc::from(""),
        );
        let mut height = top - y + 1.0;
        // 比正文宽：记下表格的各项，绘制时横向平移；下方留出滚动条的位置。
        if allow_hscroll && total > width + 0.5 {
            height += SCROLL_BAR_ROOM;
            out.scrolls.push(Scroller {
                items: u32::try_from(first_item).unwrap_or(u32::MAX)
                    ..u32::try_from(out.items.len()).unwrap_or(u32::MAX),
                rect: Rect::new(x, y, width, height),
                content: total,
                clip_to_rect: false,
            });
        }
        if record && let Some(col_bounds) = col_bounds {
            out.patch = Some(Box::new(block::PatchIndex::Table(block::TablePatch {
                head,
                aligns: aligns.into(),
                width,
                base: self.base,
                color: env.color,
                widths,
                total,
                pad_x,
                pad_y,
                live_cell: live.as_ref().map(|(r, c, ..)| (*r, *c)),
                live_row_images: live
                    .as_ref()
                    .and_then(|(r, ..)| block::table_row_images(&rows[*r])),
                live_delta,
                has_images,
                col_bounds,
                row_entries,
                lines_start,
            })));
        }
        Flow {
            height,
            first_baseline,
            first_marker_baseline: None,
        }
    }

    /// 排版表格中的单行，返回该行总高度与第一行基线（用于整表排版与超大表原位单行修补复用）。
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(crate) fn table_row(
        &mut self,
        r: usize,
        row: &[Inline],
        head: bool,
        aligns: &[Align],
        widths: &[f32],
        total: f32,
        x: f32,
        top: f32,
        base: f32,
        pad_x: f32,
        pad_y: f32,
        env: Env,
        live: &Option<CaretCell>,
        live_delta: isize,
        out: &mut Vec<Item>,
    ) -> (f32, Option<f32>) {
        let direction = self.text_direction;
        let head_text_color = self.colors.elements.table_head_text.unwrap_or(env.color);
        let table_font = match self.style.table_font {
            plinth_theme::TableFont::Body => FontKind::Body,
            plinth_theme::TableFont::Mono => FontKind::Mono,
        };
        let para = |header: bool, col: usize| Para {
            font: table_font,
            weight: if header {
                self.style.table_header_weight
            } else {
                None
            },
            size: base,
            bold: header,
            strike: false,
            color: if header { head_text_color } else { env.color },
            line: self.style.table_line_height,
            letter_spacing: None,
            align: aligns.get(col).copied().unwrap_or(Align::None),
            keep_spaces: false,
            first_line_indent: 0.0,
            direction,
            flush_leading_code: false,
        };
        let mono = base * 0.85;
        let raw_row = |room: f32, cx: &mut Self| {
            let m = cx.fonts.metrics(FontKind::Mono, mono);
            Row {
                room: room.max(mono),
                size: mono,
                line_h: base * self.style.table_line_height,
                ascent: m.ascent,
                descent: m.descent,
            }
        };
        let start = out.len();
        let mut cell_x = x;
        let mut row_h: f32 = 0.0;
        let mut first_baseline = None;
        for (c, w) in widths.iter().enumerate() {
            if let Some(cell) = row.get(c) {
                let is_live = live
                    .as_ref()
                    .is_some_and(|(lr, lc, ..)| (*lr, *lc) == (r, c));
                let after_live = live
                    .as_ref()
                    .is_some_and(|(lr, lc, ..)| (r, c) > (*lr, *lc));
                let shift = |src: usize| {
                    if after_live && live_delta != 0 {
                        src.saturating_add_signed(live_delta)
                    } else {
                        src
                    }
                };
                let (cell, cell_source) = match live {
                    Some((lr, lc, source, None)) if (*lr, *lc) == (r, c) => (Err(*source), 0),
                    Some((lr, lc, _, Some(live))) if (*lr, *lc) == (r, c) => {
                        (Ok(live), u32::try_from(live.source).unwrap_or(0))
                    }
                    // 空单元格同样保留一段空的原文，使其可点击，光标也有绘制位置。
                    _ if cell.text.is_empty() => (Err(shift(cell.source)), 0),
                    _ => (Ok(cell), u32::try_from(shift(cell.source)).unwrap_or(0)),
                };
                let flow = match cell {
                    Err(source) => {
                        let row = raw_row(w - pad_x * 2.0, self);
                        let source = u32::try_from(source).unwrap_or(0);
                        let mut state = plinth_syntax::LineState::default();
                        let piece = self.code_piece("", source, "markdown", None, &mut state, row);
                        self.paste(&piece, cell_x + pad_x, top + pad_y, source, out);
                        Flow {
                            height: piece.height,
                            first_baseline: piece.first_baseline.map(|b| top + pad_y + b),
                            first_marker_baseline: None,
                        }
                    }
                    Ok(cell) => {
                        let mut buf = None;
                        let cell = maybe_uppercase_cell(
                            cell,
                            head && r == 0 && self.style.table_header_uppercase && !is_live,
                            &mut buf,
                        );
                        self.flow_at_source(
                            cell,
                            cell_source,
                            cell_x + pad_x,
                            top + pad_y,
                            w - pad_x * 2.0,
                            Para {
                                // Parsing already removed the cell padding. Any
                                // remaining space belongs to the source text.
                                keep_spaces: true,
                                ..para(head && r == 0, c)
                            },
                            out,
                        )
                    }
                };
                row_h = row_h.max(flow.height);
                if r == 0 {
                    first_baseline = first_baseline.or(flow.first_baseline);
                }
            }
            cell_x += w;
        }
        let row_h = row_h.max(base * self.style.table_line_height) + pad_y * 2.0;
        // 表头铺底色（上方两角与外框同为圆角），与正文各行区分；正文各行之间只有横线。
        if head && r == 0 {
            out.insert(
                start,
                Item::Corners {
                    rect: Rect::new(x, top, total, row_h),
                    color: self.colors.table_head,
                    radii: [self.style.table_radius, self.style.table_radius, 0.0, 0.0],
                },
            );
        } else if matches!(
            self.style.table,
            plinth_theme::TableStyle::Striped | plinth_theme::TableStyle::GridStriped
        ) && r % 2 == 1
        {
            out.insert(
                start,
                Item::Fill {
                    rect: Rect::new(x, top, total, row_h),
                    color: self.colors.table_stripe,
                    radius: 0.0,
                },
            );
        }
        (row_h, first_baseline)
    }

    /// 取走并返回光标所在的单元格：（行，列，内容在原文中的起点，按排版显示的内容）。
    ///
    /// 可编辑的预览中该单元格只显示光标接触到的标记，规则同正文；空单元格的内容为 `None`，
    /// 排版时保留一段空的原文，使光标有绘制位置。光标不在这张表中时返回 `None`。
    pub(crate) fn caret_cell(&mut self) -> Option<CaretCell> {
        let (r, c, range) = self.cell.take()?;
        let raw = self.raw.as_ref()?;
        let segment = raw.block.get(range.clone())?;
        let trimmed = segment.trim_ascii();
        let rel_caret = raw.caret.saturating_sub(range.start).min(segment.len());
        // 空单元格的原文位置与解析结果一致（左侧 `|` 之后一个空格处），光标进出时不跳动；
        // 有内容时保留光标所及的首尾空格，使在单元格末尾或开头输入空格都能实时推动光标。
        let (start, content) = if trimmed.is_empty() {
            let start = (range.start + 1).min(range.end);
            (start, "")
        } else {
            let lead = segment.len() - segment.trim_ascii_start().len();
            let trail = segment.trim_ascii_end().len();
            let start_rel = lead.min(rel_caret);
            let end_rel = trail.max(rel_caret);
            (range.start + start_rel, &segment[start_rel..end_rel])
        };
        let cell = (!content.is_empty() || raw.preedit.is_some()).then(|| {
            let caret = raw.caret.saturating_sub(start).min(content.len());
            let preedit = raw.preedit.as_deref();
            let mut inline = if raw.hide_syntax {
                plinth_markdown::reveal::reveal_table_cell_hidden(
                    content,
                    caret,
                    preedit,
                    raw.parse_options,
                )
            } else {
                plinth_markdown::reveal::reveal_table_cell_with_options(
                    content,
                    caret,
                    preedit,
                    raw.parse_options,
                )
            };
            inline.source = start;
            if let Some(selected) = raw.preedit_selection() {
                inline.hide_preedit_selection(raw.caret, selected);
            }
            inline
        });
        self.preedit |= cell.is_some() && raw.preedit.is_some();
        Some((r, c, start, cell))
    }

    /// 返回 `cols` 列各自最窄的宽度和不换行时的宽度（逻辑像素），以及大表格的列宽极值摘要。
    fn column_bounds_cached(
        &mut self,
        rows: &[Vec<Inline>],
        cols: usize,
        live: &Option<CaretCell>,
        pad_x: f32,
        has_images: bool,
        para: impl Fn(usize, usize) -> Para,
    ) -> (Vec<f32>, Vec<f32>, Option<Arc<memo::TableCols>>) {
        if rows.len() >= 32 {
            // 图片载入后尺寸会变：保留本次排版的极值供单行修补，不跨次缓存。
            let cache_key = (!has_images).then(|| {
                memo::key(|h| {
                    (rows.as_ptr() as usize).hash(h);
                    rows.len().hash(h);
                    cols.hash(h);
                    pad_x.to_bits().hash(h);
                    para(0, 0).size.to_bits().hash(h);
                    para(0, 0).bold.hash(h);
                    self.style.table_header_uppercase.hash(h);
                    // 混合首尾行内容，防止内存地址复用误命中不同表格。
                    rows.first().hash(h);
                    rows.last().hash(h);
                })
            });
            let cached = cache_key
                .and_then(|key| self.memo.get_table_cols(key))
                .unwrap_or_else(|| {
                    let mut min = vec![(0.0f32, usize::MAX, 0.0f32); cols];
                    let mut max = vec![(0.0f32, usize::MAX, 0.0f32); cols];
                    for (r, row) in rows.iter().enumerate() {
                        for (c, cell) in row.iter().enumerate() {
                            let mut buf = None;
                            let cell = maybe_uppercase_cell(
                                cell,
                                r == 0 && self.style.table_header_uppercase,
                                &mut buf,
                            );
                            let (lo, hi) = self.measure(cell, para(r, c));
                            let (lo, hi) = (lo + pad_x * 2.0, hi + pad_x * 2.0);
                            if lo >= min[c].0 {
                                min[c] = (lo, r, min[c].0);
                            } else if lo > min[c].2 {
                                min[c].2 = lo;
                            }
                            if hi >= max[c].0 {
                                max[c] = (hi, r, max[c].0);
                            } else if hi > max[c].2 {
                                max[c].2 = hi;
                            }
                        }
                    }
                    let built = Arc::new(memo::TableCols { min, max });
                    if let Some(key) = cache_key {
                        self.memo.insert_table_cols(key, Arc::clone(&built));
                    }
                    built
                });
            let (min, max) = self.apply_live_col_bounds(&cached, cols, live, pad_x, para);
            return (min, max, Some(cached));
        }
        let (mut min, mut max) = (vec![0f32; cols], vec![0f32; cols]);
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let is_live = live
                    .as_ref()
                    .is_some_and(|(lr, lc, ..)| (*lr, *lc) == (r, c));
                let cell = match live {
                    Some((lr, lc, _, live)) if (*lr, *lc) == (r, c) => live.as_ref(),
                    _ => Some(cell),
                };
                let (lo, hi) = match cell {
                    Some(cell) => {
                        let mut buf = None;
                        let cell = maybe_uppercase_cell(
                            cell,
                            r == 0 && self.style.table_header_uppercase && !is_live,
                            &mut buf,
                        );
                        self.measure(cell, para(r, c))
                    }
                    None => (0.0, 0.0),
                };
                min[c] = min[c].max(lo + pad_x * 2.0);
                max[c] = max[c].max(hi + pad_x * 2.0);
            }
        }
        (min, max, None)
    }

    /// 结合大表格已缓存的各列极值与当前编辑单元格 `live`，O(1) 得出精确的 `(min, max)`。
    pub(crate) fn apply_live_col_bounds(
        &mut self,
        cached: &memo::TableCols,
        cols: usize,
        live: &Option<CaretCell>,
        pad_x: f32,
        para: impl Fn(usize, usize) -> Para,
    ) -> (Vec<f32>, Vec<f32>) {
        let mut min: Vec<f32> = cached.min.iter().map(|&(m1, _, _)| m1).collect();
        let mut max: Vec<f32> = cached.max.iter().map(|&(m1, _, _)| m1).collect();
        if let Some((lr, lc, _, live_cell)) = live
            && *lc < cols
        {
            let (lo, hi) = match live_cell {
                Some(cell) => self.measure(cell, para(*lr, *lc)),
                None => (0.0, 0.0),
            };
            let (lo, hi) = (lo + pad_x * 2.0, hi + pad_x * 2.0);
            let base_min = if cached.min[*lc].1 == *lr {
                cached.min[*lc].2
            } else {
                cached.min[*lc].0
            };
            let base_max = if cached.max[*lc].1 == *lr {
                cached.max[*lc].2
            } else {
                cached.max[*lc].0
            };
            min[*lc] = base_min.max(lo);
            max[*lc] = base_max.max(hi);
        }
        (min, max)
    }
}

/// 光标所在的单元格：（行，列，内容在原文中的起点，按排版显示的内容）。
type CaretCell = (usize, usize, usize, Option<Inline>);

/// 把宽度 `width` 分给各列，返回各列的宽度（逻辑像素）。
///
/// 当提供与列数匹配的自定义列宽 `overrides` 时，按各列自定义宽度（不低于
/// [`MIN_TABLE_COL_WIDTH`]）排版，超宽时横向滚动；否则默认占满可用宽度 `width`，
/// 仅在各列最小不可折行宽度之和或含图表格最小宽度仍超过 `width` 时横向滚动。
pub(crate) fn column_widths(
    min: &[f32],
    max: &[f32],
    width: f32,
    font_size: f32,
    has_images: bool,
    overrides: Option<&[f32]>,
) -> Vec<f32> {
    if min.is_empty() {
        return Vec::new();
    }
    if let Some(custom) = overrides.filter(|w| w.len() == min.len()) {
        return custom
            .iter()
            .map(|&w| {
                if w.is_finite() {
                    w.max(MIN_TABLE_COL_WIDTH).round()
                } else {
                    MIN_TABLE_COL_WIDTH
                }
            })
            .collect();
    }
    if has_images && let Some(widths) = fit_image_table(min, max, width) {
        return widths;
    }
    let readable = 10.0 * font_size;
    let min_ceil: Vec<f32> = min
        .iter()
        .zip(max)
        .map(|(&lo, &hi)| lo.max(readable.min(hi)).ceil())
        .collect();
    let max_ceil: Vec<f32> = min_ceil
        .iter()
        .zip(max)
        .map(|(lo, hi)| hi.ceil().max(*lo))
        .collect();
    let sum_min: f32 = min_ceil.iter().sum();
    let sum_max: f32 = max_ceil.iter().sum();
    let target = (width - 1.0).max(0.0).floor();
    if sum_min >= target {
        if font_size > 0.0 {
            return min_ceil;
        }
        return min_ceil
            .iter()
            .zip(&max_ceil)
            .map(|(&lo, &hi)| hi.min(width.max(lo)))
            .collect();
    }
    let mut widths = if sum_max <= target {
        max_ceil
    } else {
        let slack = (sum_max - sum_min).max(1.0);
        let t = ((target - sum_min) / slack).clamp(0.0, 1.0);
        min_ceil
            .iter()
            .zip(&max_ceil)
            .map(|(lo, hi)| (lo + (hi - lo) * t).floor().max(*lo))
            .collect()
    };
    distribute_remainder(&mut widths, target);
    widths
}

fn distribute_remainder(widths: &mut [f32], target: f32) {
    if widths.is_empty() {
        return;
    }
    let current: f32 = widths.iter().sum();
    let rem = (target.floor() - current).round() as i32;
    if rem <= 0 {
        return;
    }
    let n = widths.len();
    let base = rem / n as i32;
    let extra = (rem % n as i32) as usize;
    for (i, w) in widths.iter_mut().enumerate() {
        *w += (base + i32::from(i < extra)) as f32;
    }
}

fn fit_image_table(min: &[f32], max: &[f32], width: f32) -> Option<Vec<f32>> {
    // 为外框留 1 像素，剩余空间按各列的伸展余量分配，并尽量铺满可用宽度。
    let budget = (width - 1.0).max(0.0).floor();
    let min_ceil: Vec<f32> = min.iter().map(|lo| lo.ceil()).collect();
    let sum_min: f32 = min_ceil.iter().sum();
    if sum_min > budget {
        return None;
    }
    let max_ceil: Vec<f32> = min_ceil
        .iter()
        .zip(max)
        .map(|(lo, hi)| hi.ceil().max(*lo))
        .collect();
    if max_ceil.iter().sum::<f32>() <= budget {
        let mut widths = max_ceil;
        distribute_remainder(&mut widths, budget);
        return Some(widths);
    }
    let slack: f32 = min_ceil
        .iter()
        .zip(&max_ceil)
        .map(|(lo, hi)| (hi - lo).max(0.0))
        .sum();
    let mut widths = if slack <= 0.0 {
        min_ceil
    } else {
        let fraction = ((budget - sum_min) / slack).clamp(0.0, 1.0);
        min_ceil
            .iter()
            .zip(&max_ceil)
            .map(|(lo, hi)| (lo + (hi - lo) * fraction).floor().max(*lo))
            .collect()
    };
    distribute_remainder(&mut widths, budget);
    Some(widths)
}

fn maybe_uppercase_cell<'a>(
    cell: &'a Inline,
    uppercase: bool,
    buf: &'a mut Option<Inline>,
) -> &'a Inline {
    if uppercase && cell.text.bytes().any(|b| b.is_ascii_lowercase()) {
        let mut display = cell.clone();
        display.text.make_ascii_uppercase();
        buf.insert(display)
    } else {
        cell
    }
}

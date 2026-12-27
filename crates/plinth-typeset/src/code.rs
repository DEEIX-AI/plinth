//! 代码块的排版：按行切分、着色和折行。

use super::*;

const TOOL_SIZE: f32 = 24.0;
const TOOL_INSET: f32 = 8.0;
/// 浮条跨在代码框的上边缘，正文只需避开框内的部分。
const TOOL_OVERHANG: f32 = 8.0;

/// 代码块右上角复制按钮的绘制和命中区域。语言标签与它等高。
pub fn code_copy_button(code: Rect) -> Rect {
    Rect::new(
        code.right() - TOOL_SIZE - TOOL_INSET,
        code.y - TOOL_OVERHANG,
        TOOL_SIZE,
        TOOL_SIZE,
    )
}

/// 围栏代码块与非围栏代码块的纵向留白：围栏块在正文上下各预留一行围栏槽位，
/// 使聚焦展开 ```` ```lang ```` 与 ```` ``` ```` 时代码正文与卡片高度零位移。
pub(super) fn code_vertical_pads(base: f32, line_h: f32, fenced: bool) -> (f32, f32) {
    if fenced {
        ((base * 0.4).round().max(5.0), line_h)
    } else {
        (base, 0.0)
    }
}

impl Cx<'_, '_> {
    #[allow(
        clippy::too_many_arguments,
        reason = "legacy signature with many parameters; group semantically or convert to a method later"
    )]
    pub(super) fn code(
        &mut self,
        lang: &str,
        text: &str,
        map: &SourceMap,
        fence: Option<u32>,
        x: f32,
        y: f32,
        width: f32,
        out: &mut Out,
    ) -> Flow {
        let pad_x = self
            .style
            .code_padding_x
            .map_or(self.base, |em| (self.base * em).round());
        let pad_y_override = self.style.code_padding_y.map(|em| (self.base * em).round());
        let size = self.base * self.style.code_scale;
        let line_h = (size * self.style.code_line_height).round();
        let m = self.fonts.metrics(FontKind::Mono, size);
        // 行号栏：容得下最大行号的位数，与代码之间隔一个字宽。
        let count = text.split('\n').count();
        let gutter = match self.line_numbers {
            true => (count.to_string().len() + 1) as f32 * m.cell,
            false => 0.0,
        };
        let wrap = out.options.code_word_wrap;
        let code_x = x + pad_x + gutter;
        let room = (width - pad_x * 2.0 - gutter).max(size);
        let header_style = self.style.code_header_style;
        let has_bar_header = matches!(
            header_style,
            plinth_theme::CodeHeaderStyle::Bar | plinth_theme::CodeHeaderStyle::MacDots
        );
        let header_h = if has_bar_header {
            (self.base * 1.75).round()
        } else {
            0.0
        };
        let show_lang = match header_style {
            plinth_theme::CodeHeaderStyle::None => false,
            plinth_theme::CodeHeaderStyle::Default | plinth_theme::CodeHeaderStyle::Label => {
                out.options.code_toolbar && fence.is_some() && !lang.is_empty()
            }
            plinth_theme::CodeHeaderStyle::Bar | plinth_theme::CodeHeaderStyle::MacDots => {
                !lang.is_empty()
            }
        };
        let label_info = show_lang.then(|| {
            let label_size = (size * 0.9).round().max(10.0);
            let label_w = self.fonts.measure(FontKind::Mono, label_size, lang);
            (label_size, label_w)
        });
        let language = plinth_syntax::resolve_fence(lang);
        let mut state = plinth_syntax::LineState::default();
        let bg_at = out.items.len();
        out.items.push(Item::Fill {
            rect: Rect::new(x, y, width, 0.0),
            color: self.colors.code_block,
            radius: self.style.code_radius,
        });
        let (default_outer_pad_y, fence_slot) =
            code_vertical_pads(self.base, line_h, fence.is_some());
        let outer_pad_y = pad_y_override.unwrap_or(default_outer_pad_y);
        let first_row = y + header_h + outer_pad_y + fence_slot;
        let mut top = first_row;
        let mut first_baseline = None;
        let row = Row {
            room: if wrap { room } else { f32::INFINITY },
            size,
            line_h,
            ascent: m.ascent,
            descent: m.descent,
        };
        let mut line_start = 0;
        let mut code_items = Vec::new();
        let mut max_line_w: f32 = 0.0;
        for (n, line) in text.split('\n').enumerate() {
            let source = map.source(line_start).and_then(|s| u32::try_from(s).ok());
            line_start += line.len() + 1;
            let source = source.unwrap_or(0);
            let piece = self.code_piece(line, source, lang, language, &mut state, row);
            if !wrap {
                for item in &piece.items {
                    if let Item::Text {
                        x: item_x,
                        span: Some(span),
                        ..
                    } = item
                    {
                        let end_x = item_x + span.advances.iter().sum::<f32>();
                        max_line_w = max_line_w.max(end_x);
                    }
                }
            }
            let baseline = top + piece.first_baseline.unwrap_or(0.0);
            first_baseline.get_or_insert(baseline);
            if self.line_numbers {
                // 行号右对齐，不属于块文字：不能选中，也不随复制带出。
                let number = (n + 1).to_string();
                let w = number.len() as f32 * m.cell;
                out.items.push(Item::Text {
                    x: code_x - m.cell - w,
                    baseline,
                    text: number.into(),
                    font: FontKind::Mono,
                    faux: Faux::default(),
                    size,
                    // 行号只作定位参考：不透明度取次要色的 60%（取自调参：浅色、深色主题下都能
                    // 看清，又明显淡于代码）。
                    color: self
                        .colors
                        .elements
                        .code_gutter
                        .unwrap_or_else(|| self.colors.muted.alpha(self.colors.muted.a * 0.6)),
                    span: None,
                });
            }
            self.paste(&piece, code_x, top, source, &mut code_items);
            top += piece.height;
        }
        if self.line_numbers {
            let divider = code_x - m.cell * 0.5;
            out.items.push(Item::path(
                vec![Stroke::Line(divider, first_row, divider, top)],
                1.0,
                self.colors
                    .elements
                    .code_gutter_divider
                    .unwrap_or(self.colors.border),
            ));
        }
        let code_start = out.items.len();
        out.items.extend(code_items);
        let code_end = out.items.len();
        let mut height = (top + fence_slot + outer_pad_y) - y;
        let mut pushed_scroller = false;
        if !wrap && self.horizontal_scroll && max_line_w > room + 0.5 {
            height += super::SCROLL_BAR_ROOM;
            out.scrolls.push(Scroller {
                items: u32::try_from(code_start).unwrap_or(u32::MAX)
                    ..u32::try_from(code_end).unwrap_or(u32::MAX),
                rect: Rect::new(code_x, y, room, height),
                content: max_line_w,
                clip_to_rect: true,
            });
            pushed_scroller = true;
        }
        let rect = Rect::new(x, y, width, height);
        out.items[bg_at] = Item::Fill {
            rect,
            color: self.colors.code_block,
            radius: self.style.code_radius,
        };
        if let Some(shadow) = self.style.code_shadow {
            let default_shadow = if shadow.blur <= 0.5 {
                self.colors.text
            } else {
                Color::hex(0x000000).alpha(if self.dark { 0.35 } else { 0.14 })
            };
            let mut sh = block_shadow_items(rect, self.style.code_radius, shadow, default_shadow);
            if !sh.is_empty() && self.colors.code_block.a < 0.99 {
                sh.push(Item::Fill {
                    rect,
                    color: self.colors.surface,
                    radius: self.style.code_radius,
                });
            }
            let added = sh.len() as u32;
            if added > 0 {
                out.items.splice(bg_at..bg_at, sh);
                if pushed_scroller && let Some(scroller) = out.scrolls.last_mut() {
                    scroller.items.start = scroller.items.start.saturating_add(added);
                    scroller.items.end = scroller.items.end.saturating_add(added);
                }
            }
        }
        if has_bar_header {
            let head_bg = self
                .colors
                .elements
                .code_header_bg
                .unwrap_or_else(|| self.colors.text.alpha(if self.dark { 0.05 } else { 0.04 }));
            out.items.push(Item::Corners {
                rect: Rect::new(x, y, width, header_h),
                color: head_bg,
                radii: [self.style.code_radius, self.style.code_radius, 0.0, 0.0],
            });
            out.items.push(Item::Fill {
                rect: Rect::new(x, y + header_h - 1.0, width, 1.0),
                color: self.colors.border,
                radius: 0.0,
            });
            if header_style == plinth_theme::CodeHeaderStyle::MacDots {
                let r = 5.0_f32;
                let cy = y + header_h * 0.5;
                let mut cx = x + pad_x.max(12.0) + r;
                for hex in [0xff5f56_u32, 0xffbd2e, 0x27c93f] {
                    out.items.push(Item::Fill {
                        rect: Rect::new(cx - r, cy - r, r * 2.0, r * 2.0),
                        color: Color::hex(hex),
                        radius: r,
                    });
                    cx += r * 2.0 + 6.0;
                }
            }
        }
        if let Some((label_size, label_w)) = label_info {
            let lang_color = self
                .colors
                .elements
                .code_lang
                .unwrap_or_else(|| (self.token)(TokenKind::Type).alpha(0.85));
            let label_x = (x + width - pad_x - label_w).max(x + pad_x);
            let label_baseline = if has_bar_header {
                let lm = self.fonts.metrics(FontKind::Mono, label_size);
                y + (header_h + lm.ascent - lm.descent) * 0.5
            } else {
                y + outer_pad_y + (line_h - m.ascent - m.descent) * 0.5 + m.ascent
            };
            out.items.push(Item::Text {
                x: label_x,
                baseline: label_baseline,
                text: lang.into(),
                font: FontKind::Mono,
                faux: Faux::default(),
                size: label_size,
                color: lang_color,
                span: None,
            });
        }
        self.code_border(rect, &mut out.items);
        out.items.push(Item::Code {
            rect,
            text: text.into(),
            lang: lang.into(),
            fence,
            diagram: false,
            editing: false,
            label_width: label_info.map_or(0.0, |(_, w)| w),
            slot_cy: if fence.is_some() {
                outer_pad_y + line_h * 0.5
            } else {
                (outer_pad_y + line_h * 0.5).min(20.0)
            },
        });
        Flow {
            height,
            first_baseline,
            first_marker_baseline: None,
        }
    }

    pub(super) fn code_border(&self, rect: Rect, out: &mut Vec<Item>) {
        if self.style.code_border_width > 0.0
            && (self.style.code == plinth_theme::CodeStyle::Outline
                || self.colors.elements.code_border.is_some()
                || self.style.code_border_style != plinth_theme::BorderStyle::Solid)
        {
            push_styled_border(
                out,
                rect,
                self.style.code_radius,
                self.style.code_border_width,
                self.style.code_border_style,
                self.colors
                    .elements
                    .code_border
                    .unwrap_or(self.colors.border),
                self.colors.bevel_light,
                self.colors.bevel_dark,
            );
        }
    }

    /// 排代码的一行（见 [`Cx::code_line`]），按内容、行首的词法状态和排法缓存。
    ///
    /// 长代码块改一行、在显示原文的大块里打字时，只重排改了的那一行。`source` 是这一行在原文
    /// 中的位置，取出后粘贴时按它挪；`state` 换成行末的词法状态。
    pub(super) fn code_piece(
        &mut self,
        line: &str,
        source: u32,
        lang: &str,
        language: Option<&'static plinth_syntax::Language>,
        state: &mut plinth_syntax::LineState,
        row: Row,
    ) -> Arc<memo::Piece> {
        let key = memo::key(|h| {
            line.hash(h);
            state.hash(h);
            lang.hash(h);
            row.room.to_bits().hash(h);
            row.size.to_bits().hash(h);
            row.line_h.to_bits().hash(h);
            self.style.code_letter_spacing.to_bits().hash(h);
            self.code_tab_width.hash(h);
        });
        if let Some((piece, next)) = self.memo.get_line(key) {
            *state = next;
            return piece;
        }
        let mut piece =
            self.isolated(|cx, out| cx.code_line(line, Some(source), language, state, row, out));
        piece.source = source;
        let piece = Arc::new(piece);
        self.memo.insert_line(key, Arc::clone(&piece), *state);
        piece
    }

    /// 排代码块的一行（坐标从 0 起），太长时在字之间折到下一行；`source` 是这一行在原文中的
    /// 位置（相对顶层块），`state` 是行首的词法状态，排完换成行末的。
    pub(super) fn code_line(
        &mut self,
        line: &str,
        source: Option<u32>,
        language: Option<&'static plinth_syntax::Language>,
        state: &mut plinth_syntax::LineState,
        row: Row,
        out: &mut Vec<Item>,
    ) -> Flow {
        // 用空白字形测量 Tab，始终保留一个字宽和两个光标边界。
        let mut chars: Vec<char> = line
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect();
        let text_color = self.colors.text;
        // 每个字的样式：按语法高亮（支持粗体与斜体）。
        let mut styles = vec![(text_color, FontKind::Mono, Faux::default()); chars.len()];
        if let Some(language) = language {
            let mut tokens = Vec::new();
            *state = plinth_syntax::highlight_line(language, &chars, *state, &mut tokens);
            for token in &tokens {
                let (color, faux) = match self.token_style {
                    Some(cb) => cb(token.kind),
                    None => ((self.token)(token.kind), Faux::default()),
                };
                let (font, faux) = if faux.italic {
                    (
                        FontKind::MonoItalic,
                        Faux {
                            bold: faux.bold,
                            italic: false,
                            weight: faux.weight,
                        },
                    )
                } else {
                    (FontKind::Mono, faux)
                };
                for slot in &mut styles[token.start.min(chars.len())..token.end.min(chars.len())] {
                    *slot = (color, font, faux);
                }
            }
        }
        // 同一行统一样式的字合成一段。
        let size = row.size;
        let baseline = |top: f32| top + row.line().above;
        type CodeRun = (
            String,
            Vec<f32>,
            usize,
            f32,
            Option<(Color, FontKind, Faux)>,
            Option<u32>,
        );
        let flush = |out: &mut Vec<Item>, run: &mut CodeRun, top: f32| {
            if !run.0.is_empty() {
                let (color, font, faux) =
                    run.4
                        .unwrap_or((text_color, FontKind::Mono, Faux::default()));
                out.push(Item::Text {
                    x: run.3,
                    baseline: baseline(top),
                    text: std::mem::take(&mut run.0).into(),
                    font,
                    faux,
                    size,
                    color,
                    span: Some(Span {
                        line: row.line(),
                        rise: 0.0,
                        row_size: size,
                        preedit: false,
                        start: run.2,
                        advances: std::mem::take(&mut run.1).into(),
                        lead_shift: 0.0,
                        rtl: false,
                        source: run.5,
                        jumps: None,
                        shaped: None,
                    }),
                });
            }
            run.4 = None;
        };
        let (mut top, mut pen) = (0.0, 0.0);
        let mut run: CodeRun = (String::new(), Vec::new(), 0, 0.0, None, None);
        let mut byte = 0;
        // 仅在存在斜体/粗体差异时逐段测量，默认快路径零额外开销。
        let uniform = styles
            .iter()
            .all(|&(_, font, faux)| font == FontKind::Mono && faux == Faux::default());
        let mut widths = if uniform {
            self.fonts
                .advances_faux(FontKind::Mono, Faux::default(), size, &chars)
        } else {
            let mut out_w = Vec::with_capacity(chars.len());
            let mut idx = 0;
            while idx < chars.len() {
                let (_, font, faux) = styles[idx];
                let mut end = idx + 1;
                while end < chars.len() && styles[end].1 == font && styles[end].2 == faux {
                    end += 1;
                }
                out_w.extend(self.fonts.advances_faux(font, faux, size, &chars[idx..end]));
                idx = end;
            }
            out_w
        };
        if self.style.code_letter_spacing != 0.0 && chars.len() > 1 {
            let extra = self.style.code_letter_spacing * size;
            for w in &mut widths[..chars.len() - 1] {
                *w = (*w + extra).max(0.5);
            }
        }
        if line.contains('\t') {
            use unicode_width::UnicodeWidthStr;
            // 制表位由逻辑列决定。回退字体的汉字未必恰好宽两格，须减去实际排出的
            // 字宽，避免每遇到一个汉字就多积累一份偏差。每个 Tab 重新对齐一次。
            let width = self.code_tab_width.max(1);
            let space = self
                .fonts
                .advance_faux(FontKind::Mono, Faux::default(), size, ' ');
            let step = (space + self.style.code_letter_spacing * size).max(0.5) * width as f32;
            let mut start = 0;
            let mut used = 0.0;
            for (i, (byte, c)) in line.char_indices().enumerate() {
                if c == '\t' {
                    let stop = (line[start..byte].width() / width + 1) as f32 * step;
                    widths[i] = (stop - used).max(0.5);
                    chars[i] = c;
                    start = byte + 1;
                    used = 0.0;
                } else {
                    used += widths[i];
                }
            }
        }
        for (i, &c) in chars.iter().enumerate() {
            let w = widths[i];
            if pen + w > row.room && pen > 0.0 {
                flush(out, &mut run, top);
                top += row.line_h;
                pen = 0.0;
            }
            if run.4.is_some_and(|rc| rc != styles[i]) {
                flush(out, &mut run, top);
            }
            if run.0.is_empty() {
                run.2 = self.chars;
                run.3 = pen;
                run.5 = source.map(|s| s + byte);
            }
            byte += c.len_utf8() as u32;
            run.4 = Some(styles[i]);
            run.0.push(if c == '\t' { ' ' } else { c });
            run.1.push(w);
            self.text.push(c);
            self.chars += 1;
            pen += w;
        }
        flush(out, &mut run, top);
        // 空行留一段没有字的文字：光标在空行上时也有位置可画，块文字里也占一个换行。
        if chars.is_empty() {
            out.push(Item::Text {
                x: 0.0,
                baseline: baseline(0.0),
                text: "".into(),
                font: FontKind::Mono,
                faux: Faux::default(),
                size,
                color: text_color,
                span: Some(Span {
                    line: row.line(),
                    rise: 0.0,
                    row_size: size,
                    preedit: false,
                    start: self.chars,
                    advances: Arc::new([]),
                    lead_shift: 0.0,
                    rtl: false,
                    source,
                    jumps: None,
                    shaped: None,
                }),
            });
        }
        // 块文字里空行也占一个换行。
        self.text.push('\n');
        self.chars += 1;
        Flow {
            height: top + row.line_h,
            first_baseline: Some(baseline(0.0)),
            first_marker_baseline: None,
        }
    }
}

#[cfg(test)]
mod tests;

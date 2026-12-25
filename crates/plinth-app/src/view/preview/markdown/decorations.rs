//! Markdown 预览与实时编辑的装饰层绘制。

use super::*;

#[derive(Clone, Copy)]
struct DecorationDrawOptions {
    cull_y: bool,
    draw_vectors: bool,
}

/// 以 `(left, top)` 为块的左上角绘制 `items` 中的底色和文字，裁剪到 `clip`。
pub(super) fn draw_plain(frame: &mut Frame<'_>, items: &[Item], origin: (f32, f32), clip: Rect) {
    draw_items_inner(
        frame,
        items,
        origin,
        clip,
        DecorationDrawOptions {
            cull_y: false,
            draw_vectors: false,
        },
    );
}

/// 以 `(left, top)` 为原点绘制 `items`（含矢量路径与多边形）；`cull_y` 为真时按纵坐标裁剪。
pub(in crate::view) fn draw_items(
    frame: &mut Frame<'_>,
    items: &[Item],
    origin: (f32, f32),
    clip: Rect,
    cull_y: bool,
) {
    draw_items_inner(
        frame,
        items,
        origin,
        clip,
        DecorationDrawOptions {
            cull_y,
            draw_vectors: true,
        },
    );
}

fn draw_items_inner(
    frame: &mut Frame<'_>,
    items: &[Item],
    (left, top): (f32, f32),
    clip: Rect,
    options: DecorationDrawOptions,
) {
    let DecorationDrawOptions {
        cull_y,
        draw_vectors,
    } = options;
    let at = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
    for item in items {
        if cull_y {
            let (y0, y1) = item.span_y();
            if top + y1 < clip.y || top + y0 > clip.bottom() {
                continue;
            }
        }
        match item {
            Item::Fill {
                rect,
                color,
                radius,
            } => frame.rect_clipped(at(rect), *color, *radius, clip),
            Item::Corners { rect, color, radii } => {
                frame.rect_corners(at(rect), *color, *radii, clip);
            }
            Item::Text {
                x,
                baseline,
                text,
                font,
                faux,
                size,
                color,
                span,
            } => {
                if let Some(span) = span {
                    if span.rtl {
                        frame.directional_text(
                            *font,
                            *faux,
                            *size,
                            (left + x, top + baseline),
                            text,
                            &span.advances,
                            true,
                            *color,
                            clip,
                        );
                        continue;
                    }
                    if let Some(shaped) = span.shaped.as_ref()
                        && frame.paint_shaped_span(
                            *size,
                            (left + x, top + baseline),
                            &span.advances,
                            span.lead_shift,
                            shaped,
                            *color,
                            &[],
                            clip,
                        )
                    {
                        continue;
                    }
                    frame.text_faux_advances(
                        *font,
                        *faux,
                        *size,
                        left + x,
                        top + baseline,
                        text,
                        &span.advances,
                        span.lead_shift,
                        *color,
                        clip,
                    );
                } else {
                    frame.text_faux(
                        *font,
                        *faux,
                        *size,
                        left + x,
                        top + baseline,
                        text,
                        *color,
                        clip,
                    );
                }
            }
            Item::Path {
                strokes,
                width,
                color,
                ..
            } if draw_vectors => {
                let moved: Vec<plinth_render::Stroke> = strokes
                    .iter()
                    .map(|&s| plinth_typeset::shift(s, left, top))
                    .collect();
                frame.stroke(&moved, *width, *color, clip);
            }
            Item::Polygon { points, color, .. } if draw_vectors => {
                let moved: Vec<(f32, f32)> =
                    points.iter().map(|&(x, y)| (x + left, y + top)).collect();
                frame.polygon(&moved, *color, clip);
            }
            _ => {}
        }
    }
}

/// 在矩形 `r` 上按 `style` 绘制非背景类行内装饰（实线/虚线下划线、删除线）。
pub(super) fn draw_mark_overlay(
    frame: &mut Frame<'_>,
    r: Rect,
    style: plinth_richtext::MarkStyle,
    clip: Rect,
) {
    use plinth_richtext::MarkStyle;
    match style {
        MarkStyle::Background(_) | MarkStyle::Dimmed(_) => {}
        MarkStyle::SolidUnderline(color) => {
            frame.rect_clipped(
                Rect::new(r.x, (r.bottom() - 1.5).round(), r.w, 1.5),
                color,
                0.0,
                clip,
            );
        }
        MarkStyle::DashedUnderline(color) => {
            let y = (r.bottom() - 1.5).round();
            let mut x = r.x;
            while x < r.right() {
                let w = 2.0f32.min(r.right() - x);
                frame.rect_clipped(Rect::new(x, y, w, 1.0), color, 0.0, clip);
                x += 4.0;
            }
        }
        MarkStyle::WavyUnderline(color) => {
            let y_mid = (r.bottom() - 1.5).round();
            let step = 2.5f32;
            let amp = 0.85f32;
            let right = r.right();
            if right - r.x >= 1.0 {
                let mut strokes = Vec::with_capacity(((right - r.x) / step).ceil() as usize + 1);
                let mut x = r.x;
                let mut up = false;
                while x < right {
                    let next_x = (x + step).min(right);
                    let y0 = if up { y_mid - amp } else { y_mid + amp };
                    let t = ((next_x - x) / step).clamp(0.0, 1.0);
                    let target_y = if up { y_mid + amp } else { y_mid - amp };
                    let y1 = y0 + (target_y - y0) * t;
                    strokes.push(plinth_render::Stroke::Line(x, y0, next_x, y1));
                    x = next_x;
                    up = !up;
                }
                frame.stroke(&strokes, 1.0, color, clip);
            }
        }
        MarkStyle::Strikethrough(color) => {
            let y = (r.y + r.h * 0.5).round();
            frame.rect_clipped(Rect::new(r.x, y, r.w, 1.0), color, 0.0, clip);
        }
    }
}

/// 按字符级弱化系数分段绘制文字，保持与整段绘制完全相同的字距与字形对齐。
pub(super) fn draw_dimmed_text_slices(
    frame: &mut Frame<'_>,
    (font, faux, size): (FontKind, plinth_render::Faux, f32),
    (origin_x, baseline): (f32, f32),
    text: &str,
    (advances, lead_shift): (&[f32], f32),
    (base_color, dimmed): (Color, &[(usize, usize, f32)]),
    clip: Rect,
) {
    let char_count = advances.len();
    if char_count == 0 {
        return;
    }
    let mut byte_offsets: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
    byte_offsets.push(text.len());
    let usable = char_count.min(byte_offsets.len().saturating_sub(1));
    if usable == 0 {
        return;
    }

    let factor_at = |idx: usize| -> f32 {
        let mut factor = 1.0_f32;
        for &(s, e, f) in dimmed {
            if idx >= s && idx < e {
                factor = factor.min(f);
            }
        }
        factor
    };

    let mut dx = 0.0_f32;
    let mut i = 0;
    while i < usable {
        let f = factor_at(i);
        let mut j = i + 1;
        while j < usable && (factor_at(j) - f).abs() < f32::EPSILON {
            j += 1;
        }
        let slice_w: f32 = advances[i..j].iter().sum();
        let (b0, b1) = (byte_offsets[i], byte_offsets[j]);
        let color = if f < 1.0 {
            base_color.alpha(base_color.a * f)
        } else {
            base_color
        };
        let shift = if i == 0 { lead_shift } else { 0.0 };
        frame.text_faux_advances(
            font,
            faux,
            size,
            origin_x + dx,
            baseline,
            &text[b0..b1],
            &advances[i..j],
            shift,
            color,
            clip,
        );
        dx += slice_w;
        i = j;
    }
}

/// 连写和组合字需要整段整形，因此先确定弱化区间，再裁剪同一排版结果。
pub(super) fn draw_dimmed_directional(
    frame: &mut Frame<'_>,
    (font, faux, size): (FontKind, plinth_render::Faux, f32),
    (x, baseline): (f32, f32),
    text: &str,
    span: &plinth_typeset::Span,
    (color, dimmed): (Color, &[(usize, usize, f32)]),
    clip: Rect,
) {
    let end = span.advances.len();
    let mut bounds = vec![0, end];
    bounds.extend(
        dimmed
            .iter()
            .flat_map(|&(a, b, _)| [a.min(end), b.min(end)]),
    );
    bounds.sort_unstable();
    bounds.dedup();
    for pair in bounds.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let alpha = dimmed
            .iter()
            .filter(|&&(from, to, _)| a >= from && a < to)
            .fold(1.0_f32, |f, &(_, _, opacity)| f.min(opacity));
        let (left, right) = span.visual_range(a, b);
        let left = if left == 0.0 { clip.x } else { x + left };
        let right = if (right - span.x_at(if span.rtl { 0 } else { end })).abs() < 0.001 {
            clip.right()
        } else {
            x + right
        };
        let strip = Rect::new(left, clip.y, (right - left).max(0.0), clip.h).intersect(clip);
        frame.directional_text(
            font,
            faux,
            size,
            (x, baseline),
            text,
            &span.advances,
            span.rtl,
            color.alpha(color.a * alpha),
            strip,
        );
    }
}

/// 取视口和相邻块的原文范围。脚注等块的显示顺序可能与原文不同。
fn visible_mark_range(
    laid: &Laid,
    origin_y: f32,
    clip: Rect,
) -> Option<plinth_richtext::ByteRange> {
    let count = laid.block_count();
    let (vis_start, vis_end) = if count == 0 {
        (0, usize::MAX)
    } else {
        let first = laid.first_visible_block(origin_y, clip.y).min(count - 1);
        let tops = laid.tops();
        let mut last = first;
        while last + 1 < count && origin_y + tops[last + 1] <= clip.bottom() {
            last += 1;
        }
        let lo = first.saturating_sub(1);
        let hi = (last + 1).min(count - 1);
        let mut vis_start = if first == 0 { 0 } else { usize::MAX };
        let mut vis_end = if last + 1 >= count { usize::MAX } else { 0 };
        for idx in lo..=hi {
            if let Some(r) = laid.block_range(idx) {
                vis_start = vis_start.min(r.start);
                vis_end = vis_end.max(r.end);
            }
        }
        (vis_start, vis_end)
    };
    (vis_start < vis_end).then(|| plinth_richtext::ByteOffset::range(vis_start..vis_end))
}

/// 绘制落在块间/文末空行槽位中的区间装饰（按当前视口范围查询，并跳过无需空行槽位绘制的 `Dimmed`）。
pub(super) fn draw_decoration_gaps(
    frame: &mut Frame<'_>,
    laid: &Laid,
    decorations: &plinth_richtext::DecorationSet,
    left: f32,
    origin_y: f32,
    clip: Rect,
) {
    use plinth_richtext::{DecorationKind, MarkStyle};
    let Some(range) = visible_mark_range(laid, origin_y, clip) else {
        return;
    };
    for dec in decorations.in_range(range) {
        let DecorationKind::Mark { style } = dec.kind else {
            continue;
        };
        if matches!(style, MarkStyle::Dimmed(_)) {
            continue;
        }
        for rect in laid.blank_selection_rects(dec.range.start.0, dec.range.end.0) {
            let r = Rect::new(left + rect.x, origin_y + rect.y, rect.w, rect.h);
            if r.bottom() <= clip.y || r.y >= clip.bottom() {
                continue;
            }
            match style {
                MarkStyle::Background(color) => frame.rect_clipped(r, color, 2.0, clip),
                MarkStyle::Dimmed(_) => {}
                other => draw_mark_overlay(frame, r, other, clip),
            }
        }
    }
}

/// 绘制装饰层虚拟挂件所需的几何与排版上下文。
pub(super) struct WidgetDrawCtx<'a> {
    pub(super) palette: &'a Palette,
    pub(super) basis: crate::ui::TextBasis,
    pub(super) base: f32,
    pub(super) small: f32,
    pub(super) left: f32,
    pub(super) origin_y: f32,
    pub(super) clip: Rect,
}

/// 绘制行内虚拟挂件（幽灵补全）与由 `plinth-cpui` 声明式卡片承接的块级虚拟区块（批注、AI 修订建议等）。
pub(super) fn draw_decoration_widgets(
    frame: &mut Frame<'_>,
    laid: &Laid,
    decorations: &plinth_richtext::DecorationSet,
    ctx: &WidgetDrawCtx<'_>,
    widget_actions: &mut Vec<(Rect, (plinth_richtext::DecorationId, std::sync::Arc<str>))>,
) {
    let WidgetDrawCtx {
        palette: p,
        basis,
        base,
        small,
        left,
        origin_y,
        clip,
    } = *ctx;
    let visible = visible_mark_range(laid, origin_y, clip);
    for dec in visible
        .into_iter()
        .flat_map(|range| decorations.in_range(range))
    {
        let plinth_richtext::DecorationKind::InlineWidget { text, style } = &dec.kind else {
            continue;
        };
        if let Some((x, y, h)) = laid.inline_widget_point(dec.range.start.0) {
            let sy = origin_y + laid.content_y(y);
            if sy + h <= clip.y || sy >= clip.bottom() {
                continue;
            }
            let sx = left + x;
            let faux = plinth_render::Faux {
                bold: false,
                italic: style.italic,
                weight: None,
            };
            if let Some(bg) = style.background {
                let w = frame.measure_faux(FontKind::Ui, faux, base, text);
                frame.rect_clipped(Rect::new(sx, sy, w, h), bg, 2.0, clip);
            }
            let baseline = sy + base * 1.05;
            frame.text_faux(
                FontKind::Ui,
                faux,
                base,
                sx,
                baseline,
                text,
                style.color,
                clip,
            );
        }
    }
    for (widget, r) in laid.visible_widgets(left, origin_y, clip) {
        if widget.layer == plinth_richtext::DecorationLayer::Review {
            continue;
        }
        let card = build_widget_card(widget, r, p, base, small);
        let laid_card = crate::ui::layout(frame, basis, (Some(r.w), Some(r.h)), card);
        let hits = laid_card.paint_at(frame, (r.x, r.y), r.intersect(clip));
        for (rect, action_id) in hits.into_entries() {
            widget_actions.push((rect, (widget.id, action_id)));
        }
    }
}

/// 用 `plinth-cpui` 声明式布局构建单个块级装饰挂件卡片（左侧语义色条、标签徽章、摘要与操作按钮）。
fn build_widget_card<'a>(
    widget: &'a plinth_richtext::LaidWidget,
    r: Rect,
    p: &Palette,
    base: f32,
    small: f32,
) -> crate::ui::Node<'a, std::sync::Arc<str>> {
    use crate::ui::{self, widgets};
    use plinth_richtext::DecorationLayer;

    let (tone, tag) = match widget.layer {
        DecorationLayer::AiPreview | DecorationLayer::Attribution => (p.accent, "AI"),
        DecorationLayer::Diagnostic => (p.error, "提示"),
        DecorationLayer::Annotation | DecorationLayer::Review => (p.warning, "批注"),
        DecorationLayer::Search => (p.warning, "查找"),
        DecorationLayer::SpellCheck => (p.error, "拼写"),
    };
    let bg = tone.alpha(if p.dark { 0.12 } else { 0.08 });
    let bar = tone.alpha(0.75);
    let chip_bg = tone.alpha(if p.dark { 0.24 } else { 0.14 });
    let size = (base * 0.85).round().max(11.0);
    let caption = if widget.label.is_empty() {
        &*widget.key
    } else {
        &*widget.label
    };

    let mut card = ui::hstack()
        .w(r.w)
        .h(r.h)
        .pr(10.0)
        .gap(10.0)
        .items_center()
        .bg(bg)
        .rounded(8.0)
        .overflow_hidden()
        .child(
            ui::box_()
                .w(3.0)
                .h((r.h - 8.0).max(0.0))
                .flex_shrink(0.0)
                .bg(bar)
                .rounded(1.5),
        );

    if !widget.actions.is_empty() || r.h >= 40.0 {
        card = card.child(widgets::chip(tag, tone, chip_bg, small, 20.0));
    }

    if !caption.is_empty() {
        card = card.child(
            ui::text(caption)
                .text_size(size)
                .line_height((size + 5.0).min(r.h))
                .color(p.text)
                .wrap()
                .flex_1()
                .min_w(0.0),
        );
    } else if !widget.actions.is_empty() {
        card = card.child(ui::spacer());
    }

    if !widget.actions.is_empty() {
        let buttons = widget.actions.iter().map(|action| {
            let states = if action.primary {
                &p.controls().primary
            } else {
                &p.controls().secondary
            };
            ui::hstack()
                .h(24.0_f32.min((r.h - 6.0).max(16.0)))
                .px(10.0)
                .items_center()
                .justify_center()
                .flex_shrink(0.0)
                .bg(states.normal.background)
                .hover(|s| s.colors(states.hover))
                .active(|s| s.colors(states.pressed))
                .rounded(6.0)
                .hit(std::sync::Arc::clone(&action.id))
                .child(
                    ui::text(action.label.as_ref())
                        .text_size(small)
                        .color(states.normal.foreground)
                        .flex_shrink(0.0),
                )
        });
        card = card.child(
            ui::hstack()
                .gap(6.0)
                .items_center()
                .flex_shrink(0.0)
                .children(buttons),
        );
    }

    card
}

/// 在未被装饰层覆盖的失效链接（如纯图片链接）下方绘制错误色虚线。
pub(super) fn draw_broken_links(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    if app.hits.markdown_links.is_empty() {
        return;
    }
    let color = app.palette.error.alpha(0.7);
    let mut covered: Vec<Rect> = Vec::new();
    if let Some(laid) = app.preview.markdown.session.layout.as_ref() {
        let (left, _) = laid.column_bounds();
        let scroll = app.preview.markdown.drawn.visual_offset();
        let origin_y = laid.origin_y(area.y, scroll);
        // 仅投影视口附近的标记，避免长文每帧做全篇交叉扫描。
        if let Some(range) = visible_mark_range(laid, origin_y, area) {
            let decorations = &app.preview.markdown.session.decorations;
            for dec in decorations
                .in_range(range)
                .filter(|d| d.layer == plinth_richtext::DecorationLayer::Diagnostic)
            {
                for rect in laid.mark_rects(plinth_richtext::ByteOffset::raw_range(&dec.range)) {
                    covered.push(Rect::new(left + rect.x, origin_y + rect.y, rect.w, rect.h));
                }
            }
        }
    }
    // 检查链接需要可变借用 `app`，检查期间暂时移出本帧的链接。
    let links = std::mem::take(&mut app.hits.markdown_links);
    for (rect, url) in &links {
        // 预览控件的地址以 `\u{1}` 开头，不检查。
        if url.is_empty() || url.starts_with('\u{1}') || app.check_markdown_link(url).is_none() {
            continue;
        }
        if covered.iter().any(|c| {
            let hit = c.intersect(*rect);
            hit.w > 0.0 && hit.h > 0.0
        }) {
            continue;
        }
        draw_mark_overlay(
            frame,
            *rect,
            plinth_richtext::MarkStyle::DashedUnderline(color),
            area,
        );
    }
    app.hits.markdown_links = links;
}

/// Paint zero-width find results with source coordinates, including results on blank lines.
pub(super) fn draw_empty_search_matches(
    frame: &mut Frame<'_>,
    laid: &Laid,
    (search, rope): (&plinth_editor::Search, &ropey::Rope),
    (left, top): (f32, f32),
    area: Rect,
    (matched, current): (Color, Color),
) {
    let first = laid.first_visible_block(top, area.y);
    let Some(start) = laid.block_range(first) else {
        return;
    };
    let end = laid
        .iter_blocks()
        .skip(first)
        .take_while(|&(_, y, _)| top + y <= area.bottom())
        .last()
        .and_then(|(i, _, _)| laid.block_range(i))
        .map_or(start.end, |r| r.end);
    let start = rope.byte_to_char(start.start.min(rope.len_bytes()));
    let end = rope.byte_to_char(end.min(rope.len_bytes()));
    let selected = search.current_match();
    for &(a, b) in search.matches_in(start, end.saturating_add(1)) {
        if a == b
            && a <= rope.len_chars()
            && let Some((x, y, h)) = laid.caret_point(rope.char_to_byte(a))
        {
            let color = if selected == Some((a, b)) {
                current
            } else {
                matched
            };
            frame.rect_clipped(Rect::new(left + x, top + y, 2.0, h), color, 1.0, area);
        }
    }
}

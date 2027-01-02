//! 悬浮层中的正文示例。复用编辑器的 Markdown 排版、选区工具栏与任务勾选框，不登记交互区域。
use super::*;
use crate::app::preview::markdown::toolbar::Tool;
use crate::app::settings::preview::{MarkdownSample, SampleLayout};
use crate::view::preview::markdown as editor;
use plinth_preview::markdown::{parse, properties};
use plinth_typeset::{BlockLayoutOptions, Item};

pub(super) fn prepare(
    app: &App,
    frame: &mut Frame<'_>,
    page: &MarkdownSample,
    card: Rect,
    moment: &Moment,
) -> Option<SampleLayout> {
    let available = card.w - 40.0;
    let t = moment.slide(1);
    let width = available;
    let indent = if page.setting == Setting::FirstLineIndent {
        let chars = app.markdown_first_line_indent();
        t * f32::from(if chars == 0 { 2 } else { chars })
    } else {
        0.0
    };
    if page
        .layout
        .as_ref()
        .is_some_and(|l| l.width == width && l.indent == indent && l.theme_rev == app.theme.rev)
    {
        return None;
    }
    let blocks;
    let sample = match page.paragraphs.as_deref() {
        Some(paragraphs) => paragraphs,
        None => {
            blocks = sample_blocks(app, page);
            &blocks
        }
    };
    if sample.is_empty() {
        return None;
    }
    let options = BlockLayoutOptions {
        math_left_align: page.setting == Setting::MarkdownMathEnabled
            && app.markdown_math_align() == plinth_config::MathAlign::Left,
        ..Default::default()
    };
    let size = if page.typography() {
        app.fonts.ui + 0.5
    } else {
        app.fonts.ui + 2.0
    };
    let (blocks, expanded) =
        editor::with_isolated_typesetter(app, &mut frame.measurer(), size, |cx, mut env| {
            if page.typography() {
                cx.line_height = 1.45;
                cx.first_line_indent = indent;
                env.allow_first_line_indent = true;
            }
            cx.line_numbers = page.code && app.markdown_code_line_numbers_on();
            cx.horizontal_scroll = page.setting == Setting::MarkdownTableHorizontalScroll;
            // 开合两种状态各排版一次，展开时只移动视口。
            let expanded = (page.setting == Setting::MarkdownDiagramCollapseTall).then(|| {
                let full = cx.layout_block(&sample[0], width, env, None);
                cx.tall = 96.0;
                Box::new(full)
            });
            let blocks = sample
                .iter()
                .map(|block| cx.layout_block_with_options(block, width, env, None, options))
                .collect();
            (blocks, expanded)
        });
    Some(SampleLayout {
        indent,
        width,
        theme_rev: app.theme.rev,
        blocks,
        expanded,
    })
}

fn sample_blocks(app: &App, page: &MarkdownSample) -> Vec<plinth_preview::markdown::Block> {
    let mut parsed = if page.code {
        parse(&format!("```js\n{}\n```", page.source))
    } else if page.setting == Setting::MarkdownPreserveLineBreaks {
        plinth_preview::markdown::parse_with_line_breaks(page.source, true)
    } else {
        parse(page.source)
    };
    if let Some((_, fields)) = &parsed.properties {
        use plinth_config::FrontMatterView;
        let view = app.markdown_front_matter_view();
        if view == FrontMatterView::Hidden || fields.is_empty() {
            parsed.blocks.remove(0);
        } else {
            let source = (view == FrontMatterView::Source)
                .then(|| properties::source_range(page.source))
                .flatten()
                .map(|range| page.source[range].trim_end().to_owned());
            parsed.blocks[0] = App::localized_property_panel(fields, source, true);
        }
    }
    // 目录由后面的标题生成，只展示展开的目录。脚注则连同正文和分隔线一起排版。
    if parsed.has_toc {
        parsed.blocks.truncate(1);
    }
    parsed.blocks
}

/// 先输入语法，再在原处显示排版结果。
pub(super) fn markdown(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    page: &MarkdownSample,
    m: &Moment,
) {
    let clip = card.inset(20.0, 10.0);
    if let Some(sheet) = &page.layout {
        if page.typography() {
            return typography(app, frame, clip, page.setting, sheet, m);
        }
        if let Some(full) = &sheet.expanded {
            return diagram(app, frame, clip, &sheet.blocks[0], full, m);
        }
        if page.setting == Setting::MarkdownTableHorizontalScroll {
            return table(app, frame, clip, &sheet.blocks[0], m);
        }
        if page.code {
            return code(app, frame, clip, page, sheet, m);
        }
    }
    let reveal = if m.index == 0 || page.layout.is_none() {
        0.0
    } else {
        m.glide()
    };
    if reveal < 1.0 {
        let source = if m.index == 0 {
            page.typing(m.age).0
        } else {
            page.source
        };
        let size = app.fonts.ui + 1.5;
        let font = FontKind::Mono;
        let metrics = frame.metrics(font, size);
        let h = size + 9.0;
        let mut row = Rect::new(
            clip.x,
            center(clip).1 - h * page.source.lines().count() as f32 / 2.0 - reveal * 4.0,
            clip.w,
            h,
        );
        frame.with_opacity((1.0 - reveal) * m.opacity, |frame| {
            let mut lines = source.split('\n').peekable();
            while let Some(line) = lines.next() {
                let x = frame.text(
                    font,
                    size,
                    row.x,
                    baseline_in(row, metrics.ascent, metrics.descent),
                    line,
                    app.palette.text,
                    clip,
                );
                if lines.peek().is_none() {
                    caret(app, frame, x, center(row).1, size + 4.0, clip);
                } else if page.setting == Setting::MarkdownPreserveLineBreaks {
                    label(
                        frame,
                        app,
                        size,
                        (x + 6.0, row),
                        "↵",
                        app.palette.accent,
                        clip,
                    );
                }
                row.y += h;
            }
        });
    }
    if let Some(sheet) = &page.layout
        && reveal > 0.0
    {
        let mut y = center(clip).1 - sheet.height() / 2.0 + (1.0 - reveal) * 5.0;
        frame.with_opacity(reveal * m.opacity, |frame| {
            for block in &sheet.blocks {
                editor::draw_sample_items(frame, block.items(), (clip.x, y), clip, false);
                y += block.height + SampleLayout::GAP;
            }
        });
    }
}

fn typography(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    _setting: Setting,
    sheet: &SampleLayout,
    m: &Moment,
) {
    let gap = SampleLayout::GAP;
    let x = center(clip).0 - sheet.width / 2.0;
    let title = Rect::new(x, clip.y + 4.0, sheet.width, 26.0);
    let p = &app.palette;
    frame.with_opacity(m.opacity, |frame| {
        widgets::label_bold(
            frame,
            app,
            app.fonts.ui + 2.0,
            (x, title),
            t!("settings-demo-heading-word"),
            p.text,
            title,
        );
        let mut y = title.bottom() + 6.0;
        for block in &sheet.blocks {
            editor::draw_sample_items(frame, block.items(), (x, y), clip, false);
            y += block.height + gap;
        }
    });
}

fn table(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    block: &plinth_typeset::LaidBlock,
    m: &Moment,
) {
    let y = center(clip).1 - block.height / 2.0;
    frame.with_opacity(m.opacity, |frame| {
        let scroll = block.scroller(0);
        let off = scroll
            .filter(|_| m.index > 0)
            .map_or(0.0, |s| s.max() * m.travel());
        editor::draw_sample_items(frame, block.items(), (clip.x - off, y), clip, false);
        if let Some(s) = scroll {
            let strip = Rect::new(clip.x + s.rect.x, y + s.rect.y, s.rect.w, s.rect.h);
            editor::table::draw_table_fades(frame, &app.palette, s, strip, off, strip.x, clip);
            if let Some(thumb) = crate::layout::hscrollbar_thumb(strip, off, s.content) {
                frame.rect_clipped(
                    thumb,
                    app.palette.text_muted.alpha(0.65),
                    thumb.h / 2.0,
                    clip,
                );
            }
        }
    });
}

fn diagram(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    folded: &plinth_typeset::LaidBlock,
    full: &plinth_typeset::LaidBlock,
    m: &Moment,
) {
    let y = center(clip).1 - folded.height / 2.0;
    let open = m.stage(2);
    if open < 1.0 {
        frame.with_opacity(m.opacity * (1.0 - open), |frame| {
            editor::draw_sample_items(frame, folded.items(), (clip.x, y), clip, false);
            if m.index == 1
                && let Some(button) = folded.items().iter().find_map(|item| {
                    if let Item::Action {
                        rect,
                        action: plinth_typeset::PreviewAction::ToggleDetails(_),
                    } = item
                    {
                        Some(*rect)
                    } else {
                        None
                    }
                })
            {
                let pressed = Rect::new(clip.x + button.x, y + button.y, button.w, button.h);
                frame.rect_clipped(
                    pressed,
                    app.palette.accent.alpha(0.2 * m.glide()),
                    button.h / 2.0,
                    clip,
                );
            }
        });
    }
    if open > 0.0 {
        use plinth_render::{ColorStop, GradientShape};
        let max = (full.height + y - clip.bottom()).max(0.0);
        let offset = max * m.travel();
        frame.with_opacity(m.opacity * open, |frame| {
            editor::draw_sample_items(frame, full.items(), (clip.x, y - offset), clip, false);
            // 只淡化视口之外仍有内容的一端，首尾节点在停顿时保持完整。
            let bg = app.palette.popup_bg;
            for (top, angle, room) in [
                (clip.y, 180.0, offset),
                (clip.bottom() - 18.0, 0.0, max - offset),
            ] {
                if room <= 0.0 {
                    continue;
                }
                frame.fill_gradient(
                    Rect::new(clip.x, top, clip.w, 18.0),
                    0.0,
                    GradientShape::Linear(angle),
                    &[
                        ColorStop::new(bg.alpha((room / 18.0).min(1.0)), 0.0),
                        ColorStop::new(bg.alpha(0.0), 1.0),
                    ],
                    clip,
                );
            }
        });
    }
}

/// 按排版器给出的字符位置逐字显示。软折行延续同一行号，真正的换行才显示新行号。
fn code(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    page: &MarkdownSample,
    sheet: &SampleLayout,
    m: &Moment,
) {
    let source = if m.index == 0 {
        page.typing(m.age).0
    } else {
        page.source
    };
    let written = source.chars().count();
    let lines = source.split('\n').count();
    let origin = (clip.x, center(clip).1 - sheet.height() / 2.0);
    frame.with_opacity(m.opacity, |frame| {
        let mut cursor = None;
        let mut number = 0;
        for item in sheet.blocks[0].items() {
            let mut visible = clip;
            if let Item::Text {
                x,
                baseline,
                size,
                span,
                ..
            } = item
            {
                if let Some(span) = span {
                    if span.start > written {
                        continue;
                    }
                    let n = written - span.start;
                    if n <= span.advances.len() {
                        let end = origin.0 + x + span.advances[..n].iter().sum::<f32>();
                        let metrics = frame.metrics(FontKind::Mono, *size);
                        let cy = origin.1 + baseline - (metrics.ascent - metrics.descent) / 2.0;
                        cursor = Some((end, cy, *size));
                        visible.w = (end - visible.x).max(0.0);
                    }
                } else {
                    number += 1;
                    if number > lines {
                        continue;
                    }
                }
            }
            editor::draw_sample_items(frame, std::slice::from_ref(item), origin, visible, false);
        }
        if let Some((x, y, size)) = cursor {
            caret(app, frame, x, y, size + 3.0, clip);
        }
    });
}

pub(super) fn bullets(app: &App, frame: &mut Frame<'_>, card: Rect, second: &str, m: &Moment) {
    let marker = app.markdown_bullet_marker().name();
    let p = &app.palette;
    let size = app.fonts.ui + 1.5;
    let metrics = frame.metrics(FontKind::Body, size);
    let clip = card.inset(21.0, 12.0);
    frame.with_opacity(m.opacity, |frame| {
        let mut row = Rect::new(clip.x, clip.y + 10.0, clip.w - 49.0, 30.0);
        let written = second
            .char_indices()
            .nth(m.index.saturating_sub(1))
            .map_or(second.len(), |(i, _)| i);
        for (i, text) in [t!("settings-demo-task-first"), &second[..written]]
            .into_iter()
            .enumerate()
        {
            if i > 0 && m.index == 0 {
                break;
            }
            let baseline = baseline_in(row, metrics.ascent, metrics.descent);
            frame.text(FontKind::Mono, size, row.x, baseline, marker, p.accent, row);
            let start = row.x + 18.0;
            let end = frame.text(FontKind::Body, size, start, baseline, text, p.text, row);
            if i == usize::from(m.index > 0) {
                caret(app, frame, end, center(row).1, size + 4.0, row);
            }
            row.y += row.h;
        }
        let press = if m.index == 1 {
            press_depth(m.age)
        } else {
            0.0
        };
        draw_keycap(app, frame, "↵", press, card);
    });
}

pub(super) fn emphasis(sample: &str) -> (&str, &str, &str) {
    let mut pieces = sample.splitn(3, "**");
    (
        pieces.next().unwrap_or(""),
        pieces.next().unwrap_or(""),
        pieces.next().unwrap_or(""),
    )
}

pub(super) fn selection(app: &App, frame: &mut Frame<'_>, card: Rect, m: &Moment) {
    let p = &app.palette;
    let size = app.fonts.ui + 2.0;
    let font = FontKind::Body;
    let metrics = frame.metrics(font, size);
    let row = Rect::new(card.x + 16.0, card.bottom() - 49.0, card.w - 32.0, 28.0);
    let baseline = baseline_in(row, metrics.ascent, metrics.descent);
    let (a, word, b) = emphasis(t!("settings-demo-selection"));
    let selected = match m.index {
        0 => 0.0,
        1 => m.glide(),
        _ => 1.0,
    };
    let bold = m.index >= 3;
    let face = Faux {
        bold,
        ..Default::default()
    };
    let width = frame.measure_faux(font, face, size, word);
    frame.with_opacity(m.opacity, |frame| {
        let line_w = frame.measure(font, size, a)
            + frame.measure(font, size, word)
            + frame.measure(font, size, b);
        let x = (center(row).0 - line_w * 0.5).max(row.x);
        let left = frame.text(font, size, x, baseline, a, p.text, row);
        let highlight = Rect::new(left, row.y + 2.0, width * selected, row.h - 4.0);
        frame.rect_clipped(highlight, p.selection, 3.0, row);
        let end = frame.text_faux(font, face, size, left, baseline, word, p.text, row);
        frame.text(font, size, end, baseline, b, p.text, row);
        if m.index < 2 {
            caret(
                app,
                frame,
                highlight.right(),
                center(row).1,
                size + 4.0,
                row,
            );
        }
        if m.index >= 2 {
            let (w, h) = editor::toolbar_size(p);
            let shown = if m.index == 2 { m.glide() } else { 1.0 };
            let bar = Rect::new(
                center(card).0 - w / 2.0,
                row.y - h - 9.0 + 5.0 * (1.0 - shown),
                w,
                h,
            );
            let active: &[Tool] = if bold { &[Tool::Bold] } else { &[] };
            frame.with_opacity(shown, |frame| {
                editor::draw_selection_strip(frame, p, bar, active, None, |_, _| {});
            });
        }
    });
}

pub(super) fn tasks(app: &App, frame: &mut Frame<'_>, card: Rect, m: &Moment) {
    let p = &app.palette;
    let font = FontKind::Body;
    let size = app.fonts.ui + 2.0;
    let metrics = frame.metrics(font, size);
    frame.with_opacity(m.opacity, |frame| {
        for (i, text) in [
            t!("settings-demo-task-first"),
            t!("settings-demo-task-second"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = Rect::new(
                card.x + 24.0,
                card.y + 18.0 + 34.0 * i as f32,
                card.w - 48.0,
                34.0,
            );
            let checked = i == 0 && m.index > 0;
            let done = if checked { m.glide() } else { 0.0 };
            let mut mark = Rect::new(row.x, center(row).1 - 7.5, 15.0, 15.0);
            if checked {
                mark = mark.inset(1.2 * (1.0 - done), 1.2 * (1.0 - done));
            }
            editor::draw_task_check(frame, p, mark, checked, row);
            let x = row.x + 25.0;
            let end = frame.text(
                font,
                size,
                x,
                baseline_in(row, metrics.ascent, metrics.descent),
                text,
                p.text.alpha(1.0 - 0.46 * done),
                row,
            );
            if checked {
                frame.rect_clipped(
                    Rect::new(x, center(row).1, (end - x) * done, 1.2),
                    p.text_muted,
                    0.6,
                    row,
                );
            }
        }
    });
}

/// 演示可折叠标题：悬停显现右侧折叠按钮，点击收起正文与子标题并常驻 `[ › ⋯ ]` 徽章，再次展开。
pub(super) fn heading_fold(app: &App, frame: &mut Frame<'_>, card: Rect, m: &Moment) {
    let p = &app.palette;
    let area = card.inset(18.0, 12.0);
    let fold = (m.slide(2) - m.slide(3)).clamp(0.0, 1.0);
    let hover = m.stage(1) * (1.0 - fold * 2.0).max(0.0);
    let h_size = app.fonts.ui + 1.5;
    let body_size = app.fonts.ui_small;
    let body_h = 44.0;

    frame.with_opacity(m.opacity, |frame| {
        // Heading 1 row.
        let h1 = Rect::new(area.x, area.y + 2.0, area.w, 22.0);
        let title_r = Rect::new(h1.x, h1.y, (h1.w - 42.0).max(0.0), h1.h);
        widgets::label_bold(
            frame,
            app,
            h_size,
            (title_r.x, title_r),
            t!("settings-demo-tides"),
            p.text,
            title_r,
        );

        // Trailing hover-revealed downward chevron `⌄`.
        if hover > 0.01 && fold < 0.5 {
            let toggle = Rect::new(area.right() - 20.0, center(h1).1 - 9.0, 20.0, 18.0);
            frame.with_opacity(hover, |frame| {
                frame.rect_clipped(toggle, p.tint_neutral(TintTier::Hover), 4.5, area);
                let (cx, cy) = center(toggle);
                let mut chev = Path::new();
                chev.move_to(cx - 3.4, cy - 1.5)
                    .line_to(cx, cy + 2.1)
                    .line_to(cx + 3.4, cy - 1.5);
                frame.stroke_path(&chev, StrokeStyle::new(1.5), p.text_muted.alpha(0.85), area);
            });
        }

        // Collapsed `[ › ⋯ ]` pill.
        if fold > 0.01 {
            let pill = Rect::new(area.right() - 34.0, center(h1).1 - 9.0, 34.0, 18.0);
            frame.with_opacity(fold, |frame| {
                frame.rect_clipped(pill, p.tint_neutral(TintTier::Soft), pill.h * 0.5, area);
                frame.stroke_rounded(
                    pill,
                    pill.h * 0.5,
                    StrokeStyle::new(1.0),
                    p.text_muted.alpha(if p.dark { 0.22 } else { 0.16 }),
                    area,
                );
                let cy = center(pill).1;
                let cx = pill.x + 9.5;
                let mut chev = Path::new();
                chev.move_to(cx - 1.2, cy - 2.8)
                    .line_to(cx + 1.8, cy)
                    .line_to(cx - 1.2, cy + 2.8);
                frame.stroke_path(
                    &chev,
                    StrokeStyle::new(1.4),
                    p.accent.alpha(if p.dark { 0.90 } else { 0.84 }),
                    area,
                );
                for ox in [17.5_f32, 21.7, 25.9] {
                    frame.rect_clipped(
                        Rect::new(pill.x + ox - 1.1, cy - 1.1, 2.2, 2.2),
                        p.text_muted,
                        1.1,
                        area,
                    );
                }
            });
        }

        // Collapsible body (paragraph + nested subheading).
        let open_h = body_h * (1.0 - fold);
        if open_h > 0.5 {
            let body_clip = Rect::new(area.x, h1.bottom() + 2.0, area.w, open_h);
            frame.with_opacity(1.0 - fold, |frame| {
                let p_row = Rect::new(area.x, h1.bottom() + 2.0, area.w, 20.0);
                label(
                    frame,
                    app,
                    body_size,
                    (p_row.x, p_row),
                    t!("settings-demo-tides-line"),
                    p.text_muted,
                    body_clip,
                );
                let sub_row = Rect::new(area.x, p_row.bottom() + 2.0, area.w, 20.0);
                let marker_w = frame.measure(FontKind::Mono, body_size - 0.5, "### ");
                label(
                    frame,
                    app,
                    body_size - 0.5,
                    (sub_row.x + 8.0, sub_row),
                    "###",
                    p.accent.alpha(0.65),
                    body_clip,
                );
                widgets::label_bold(
                    frame,
                    app,
                    body_size,
                    (sub_row.x + 8.0 + marker_w, sub_row),
                    t!("settings-demo-shore"),
                    p.text.alpha(0.84),
                    body_clip,
                );
            });
        }

        // Following sibling heading slides smoothly up and down.
        let h2 = Rect::new(area.x, h1.bottom() + 6.0 + open_h, area.w, 22.0);
        widgets::label_bold(
            frame,
            app,
            h_size,
            (h2.x, h2),
            t!("settings-demo-tower"),
            p.text,
            area,
        );
        let h2_body = Rect::new(area.x, h2.bottom() + 2.0, area.w, 20.0);
        label(
            frame,
            app,
            body_size,
            (h2_body.x, h2_body),
            t!("settings-demo-tower-line"),
            p.text_muted,
            area,
        );
    });
}

/// 演示拖动标题手柄时连同正文整节移动，并显示插入线与章节标识徽章。
pub(super) fn heading_drag(app: &App, frame: &mut Frame<'_>, card: Rect, m: &Moment) {
    let p = &app.palette;
    let area = card.inset(16.0, 12.0);
    let card_h = 48.0;
    let pitch = 56.0;
    let y0 = area.y + ((area.h - (card_h + pitch)) * 0.5).max(2.0);
    let grab = (m.stage(1) * (1.0 - m.stage(3))).clamp(0.0, 1.0);
    let travel = m.slide(2).clamp(0.0, 1.0);
    let lift = (4.0 * travel * (1.0 - travel)).max(0.0);
    let h_size = app.fonts.ui + 1.0;
    let body_size = app.fonts.ui_small;
    let text_x = area.x + 22.0;
    let text_w = (area.w - 30.0).max(0.0);

    frame.with_opacity(m.opacity, |frame| {
        // Section B drawn first so the dragged section floats cleanly over it.
        let b_y = y0 + pitch * (1.0 - travel);
        let b_h = Rect::new(text_x, b_y + 4.0, text_w, 20.0);
        widgets::label_bold(
            frame,
            app,
            h_size,
            (b_h.x, b_h),
            t!("settings-demo-tower"),
            p.text,
            area,
        );
        let b_p = Rect::new(text_x, b_y + 25.0, text_w, 19.0);
        label(
            frame,
            app,
            body_size,
            (b_p.x, b_p),
            t!("settings-demo-tower-line"),
            p.text_muted,
            area,
        );

        // Accent horizontal insertion line while Section A is in motion.
        if lift > 0.01 {
            let line_y = y0 + card_h + 4.0;
            let lx = area.x + 4.0;
            let lw = (area.w - 8.0).max(16.0);
            frame.with_opacity(lift, |frame| {
                frame.rect_clipped(
                    Rect::new(lx, line_y - 2.5, lw, 5.0),
                    p.accent.alpha(0.18),
                    2.5,
                    area,
                );
                frame.rect_clipped(Rect::new(lx, line_y - 1.0, lw, 2.0), p.accent, 1.0, area);
                frame.rect_clipped(
                    Rect::new(lx - 2.5, line_y - 3.0, 6.0, 6.0),
                    p.accent,
                    3.0,
                    area,
                );
            });
        }

        // Dragged Section A (heading + body move together as one unit).
        let a_y = y0 + pitch * travel;
        let sec = Rect::new(area.x, a_y, area.w, card_h);
        if grab > 0.01 {
            let card_r = p.tab_radius;
            frame.rounded(sec, p.popup_bg, card_r);
            frame.rounded(sec, p.accent.alpha((0.08 + 0.06 * lift) * grab), card_r);
            frame.stroke_rounded(
                sec,
                card_r,
                StrokeStyle::new(1.0),
                p.accent.alpha((0.30 + 0.16 * lift) * grab),
                area,
            );
            // 6-dot drag handle on the left gutter next to the heading.
            let handle_cy = sec.y + 14.0;
            for dx in [8.0_f32, 12.0] {
                for dy in [-4.0_f32, 0.0, 4.0] {
                    frame.rect_clipped(
                        Rect::new(sec.x + dx, handle_cy + dy - 1.0, 2.0, 2.0),
                        p.accent.alpha(grab),
                        1.0,
                        area,
                    );
                }
            }
            // Small `H2` badge pill on the top-right corner of the grabbed section card.
            let badge_size = (body_size - 1.0).max(9.0);
            let badge_text = "H2";
            let bw = frame.measure(FontKind::Mono, badge_size, badge_text) + 10.0;
            let badge = Rect::new(sec.right() - bw - 8.0, sec.y + 6.0, bw, 16.0);
            frame.with_opacity(grab, |frame| {
                frame.rect_clipped(badge, p.tint_accent(TintTier::Hover), badge.h * 0.5, area);
                let bm = frame.metrics(FontKind::Mono, badge_size);
                frame.text(
                    FontKind::Mono,
                    badge_size,
                    badge.x + 5.0,
                    baseline_in(badge, bm.ascent, bm.descent),
                    badge_text,
                    p.accent,
                    badge,
                );
            });
        }
        let a_h = Rect::new(text_x, a_y + 4.0, (text_w - 36.0).max(0.0), 20.0);
        widgets::label_bold(
            frame,
            app,
            h_size,
            (a_h.x, a_h),
            t!("settings-demo-tides"),
            p.text,
            a_h,
        );
        let a_p = Rect::new(text_x, a_y + 25.0, text_w, 19.0);
        label(
            frame,
            app,
            body_size,
            (a_p.x, a_p),
            t!("settings-demo-tides-line"),
            p.text_muted,
            area,
        );
    });
}

/// 演示页内标题大纲：最左侧指示条随悬停展开极简卡片，点击后高亮并跳转对应章节。
pub(super) fn page_outline(app: &App, frame: &mut Frame<'_>, card: Rect, m: &Moment) {
    let p = &app.palette;
    let area = card.inset(14.0, 12.0);
    let open = match m.index {
        0 => 0.0,
        1 => m.glide(),
        _ => 1.0,
    }
    .clamp(0.0, 1.0);
    let jump = if m.index >= 3 {
        m.glide().clamp(0.0, 1.0)
    } else {
        0.0
    };
    let h_size = app.fonts.ui + 1.0;
    let body_size = app.fonts.ui_small;
    let page_x = area.x + 56.0;
    let page_w = (area.right() - page_x - 4.0).max(0.0);
    let sec_y = [area.y + 10.0, area.y + 72.0];
    let tick_x = area.x + 10.0;
    let tick_y = [area.y + 30.0, area.y + 38.0, area.y + 46.0, area.y + 54.0];

    frame.with_opacity(m.opacity, |frame| {
        // 右侧模拟两段正文内容；跳转到第二节时铺一层淡淡的强调色底带。
        if jump > 0.01 {
            let band = Rect::new(page_x - 8.0, sec_y[1] - 4.0, page_w + 12.0, 50.0);
            frame.rect_clipped(band, p.accent.alpha(0.12 * jump), 4.0, area);
        }
        for (idx, (title, line)) in [
            (t!("settings-demo-tides"), t!("settings-demo-tides-line")),
            (t!("settings-demo-tower"), t!("settings-demo-tower-line")),
        ]
        .into_iter()
        .enumerate()
        {
            let hr = Rect::new(page_x, sec_y[idx], page_w, 20.0);
            widgets::label_bold(frame, app, h_size, (hr.x, hr), title, p.text, area);
            let br = Rect::new(page_x, sec_y[idx] + 22.0, page_w, 18.0);
            label(frame, app, body_size, (br.x, br), line, p.text_muted, area);
        }

        // 收起态：最左侧简洁的标题指示条，当前一节更长并使用强调色。
        let active_tick = if jump > 0.5 { 2 } else { 0 };
        frame.with_opacity(1.0 - open, |frame| {
            for (i, &ty) in tick_y.iter().enumerate() {
                let current = i == active_tick;
                let (color, thick, len) = if current {
                    (p.accent, 2.5, 14.0)
                } else {
                    (p.text_dim.alpha(0.75), 1.5, 10.0)
                };
                frame.rect_clipped(
                    Rect::new(tick_x, ty - thick * 0.5, len, thick),
                    color,
                    thick * 0.5,
                    area,
                );
            }
        });

        // 展开态：无头部栏、无竖线的极简浮动卡片（两行标题 + 右上角裸图钉图标）。
        if open > 0.01 {
            let pop_w = (area.w * 0.58).clamp(136.0, 172.0);
            let pop_h = 62.0;
            let seed = Rect::new(tick_x - 4.0, tick_y[0] - 8.0, 26.0, 40.0);
            let target = Rect::new(area.x, area.y + (area.h - pop_h) * 0.5, pop_w, pop_h);
            let grow = |a: f32, b: f32| a + (b - a) * open;
            let card_rect = Rect::new(
                grow(seed.x, target.x),
                grow(seed.y, target.y),
                grow(seed.w, target.w),
                grow(seed.h, target.h),
            );
            frame.with_opacity(open, |frame| {
                super::super::draw_card(frame, p, card_rect, p.popup_radius, p.popup_bg.alpha(1.0));
                let pin_center = (card_rect.right() - 16.0, card_rect.y + 18.0);
                for (i, title) in [t!("settings-demo-tides"), t!("settings-demo-tower")]
                    .into_iter()
                    .enumerate()
                {
                    let row = Rect::new(
                        card_rect.x + 5.0,
                        card_rect.y + 5.0 + i as f32 * 26.0,
                        (card_rect.w - 10.0).max(0.0),
                        26.0,
                    );
                    let active = if i == 0 { 1.0 - jump } else { jump };
                    let dash_w = if active > 0.5 { 14.0 } else { 10.0 };
                    let dash_h = if active > 0.5 { 2.5 } else { 1.5 };
                    let dash_c = if active > 0.5 { p.accent } else { p.text_dim };
                    frame.rect_clipped(
                        Rect::new(row.x + 5.0, center(row).1 - dash_h * 0.5, dash_w, dash_h),
                        dash_c,
                        dash_h * 0.5,
                        card_rect,
                    );
                    let right_pad = if i == 0 { 22.0 } else { 6.0 };
                    let shown =
                        ellipsize(frame, title, body_size, (row.w - 28.0 - right_pad).max(0.0));
                    let ink = if active > 0.5 { p.text } else { p.text_muted };
                    let faux = if active > 0.5 {
                        Faux {
                            weight: Some(580),
                            ..Default::default()
                        }
                    } else {
                        Faux::default()
                    };
                    let baseline = baseline_in(
                        row,
                        frame.metrics(FontKind::Ui, body_size).ascent,
                        frame.metrics(FontKind::Ui, body_size).descent,
                    );
                    frame.text_faux(
                        FontKind::Ui,
                        faux,
                        body_size,
                        row.x + 25.0,
                        baseline,
                        &shown,
                        ink,
                        card_rect,
                    );
                }
                crate::icons::ui(
                    frame,
                    crate::icons::UiIcon::Pin,
                    pin_center,
                    12.0,
                    p.text_dim,
                    card_rect,
                );
            });
        }
    });
}

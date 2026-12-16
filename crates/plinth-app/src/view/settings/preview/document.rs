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
    let width = if page.setting == Setting::ContentWidth {
        // 在同一窗口内缩放正文列。窄栏仍保留足够的可读宽度。
        let window = Rect::new(0.0, 0.0, 1680.0, 1000.0);
        let column = app.markdown_column(window);
        let ratio = column.width / (window.w - 2.0 * column.padding_x);
        let target = (0.35 + 0.65 * ratio) * available;
        let from = if target < available * 0.82 {
            available
        } else {
            available * 0.62
        };
        (from + (target - from) * t).round()
    } else {
        available
    };
    let indent = if page.setting == Setting::FirstLineIndent {
        let chars = app.markdown_first_line_indent();
        t * f32::from(if chars == 0 { 2 } else { chars })
    } else {
        0.0
    };
    if page
        .layout
        .as_ref()
        .is_some_and(|l| l.width == width && l.indent == indent && l.theme_rev == app.theme_rev)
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
    let (blocks, expanded) = editor::with_isolated_typesetter(app, frame, size, |cx, mut env| {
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
        theme_rev: app.theme_rev,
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
    setting: Setting,
    sheet: &SampleLayout,
    m: &Moment,
) {
    let size = app.fonts.ui + 0.5;
    let t = m.slide(1);
    let gap = if setting == Setting::ParagraphSpacing {
        let target = app.markdown_paragraph_gap();
        let from = if target < 0.6 { 1.5 } else { 0.0 };
        size * (from + (target - from) * t)
    } else {
        SampleLayout::GAP
    };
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
        if setting == Setting::ContentWidth {
            for edge in [x - 7.0, x + sheet.width + 6.0] {
                frame.rect_clipped(
                    Rect::new(edge, title.y, 1.0, clip.h - 8.0),
                    p.accent.alpha(0.24),
                    0.5,
                    clip.inset(-9.0, 0.0),
                );
            }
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
                    if let Item::Link { rect, .. } = item {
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
            let (w, h) = editor::toolbar_size();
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

//! 剪贴板与链接手势。只绘制示例，不把选区、点击或输入框注册到应用。
use super::*;
use crate::app::settings::preview::ClipboardSample;
use crate::icons::UiIcon;
use crate::view::preview::markdown as editor;

/// 先选中或指向，再按下，最后原位过渡至结果。
fn reveal(m: &Moment) -> f32 {
    match m.index {
        0..=2 => 0.0,
        3 => m.glide(),
        _ => 1.0,
    }
}

pub(super) fn clipboard(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    sample: &ClipboardSample,
    m: &Moment,
) {
    let p = &app.palette;
    let clip = input_well(app, frame, card);
    let cy = center(clip).1;
    let size = app.fonts.ui + 2.0;
    let shown = reveal(m);
    let x = clip.x + 4.0;
    frame.with_opacity(m.opacity, |frame| {
        let press = if m.index == 2 {
            press_depth(m.age)
        } else {
            0.0
        };
        draw_keycap(app, frame, &sample.key, press, card);
        if shown < 1.0 {
            frame.with_opacity(1.0 - shown, |frame| {
                let font = FontKind::Body;
                let metrics = frame.metrics(font, size);
                let baseline = baseline_in(clip, metrics.ascent, metrics.descent) - shown * 4.0;
                let (a, word, b) = document::emphasis(sample.source);
                let bold = Faux {
                    bold: true,
                    ..Default::default()
                };
                let mut left = x;
                if sample.copy {
                    let width = frame.measure(font, size, a)
                        + frame.measure_faux(font, bold, size, word)
                        + frame.measure(font, size, b);
                    let progress = match m.index {
                        0 => 0.0,
                        1 => m.glide(),
                        _ => 1.0,
                    };
                    let selection = Rect::new(x, cy - 11.0, width * progress, 22.0);
                    frame.rect_clipped(selection, p.selection, 3.0, clip);
                    if m.index < 2 {
                        caret(app, frame, selection.right(), cy, size + 4.0, clip);
                    }
                } else {
                    icons::ui(
                        frame,
                        UiIcon::Clipboard,
                        (x + 7.0, cy),
                        15.0,
                        p.text_muted,
                        clip,
                    );
                    left += 23.0;
                }
                let end = frame.text(font, size, left, baseline, a, p.text, clip);
                let end = frame.text_faux(font, bold, size, end, baseline, word, p.text, clip);
                frame.text(font, size, end, baseline, b, p.text, clip);
            });
        }
        if shown > 0.0 {
            frame.with_opacity(shown, |frame| {
                let metrics = frame.metrics(FontKind::Mono, size);
                let dy = (1.0 - shown) * 4.0;
                let baseline = baseline_in(clip, metrics.ascent, metrics.descent) + dy;
                let mut left = x;
                if sample.copy {
                    icons::ui(
                        frame,
                        UiIcon::Clipboard,
                        (x + 7.0, cy + dy),
                        15.0,
                        p.accent,
                        clip,
                    );
                    left += 23.0;
                }
                for (i, part) in sample.markdown.split("**").enumerate() {
                    if i != 0 {
                        left =
                            frame.text(FontKind::Mono, size, left, baseline, "**", p.accent, clip);
                    }
                    left = frame.text(FontKind::Mono, size, left, baseline, part, p.text, clip);
                }
                if !sample.copy {
                    caret(app, frame, left, cy + dy, size + 4.0, clip);
                }
            });
        }
    });
}

pub(super) fn link(app: &App, frame: &mut Frame<'_>, card: Rect, m: &Moment) {
    let clip = card.inset(20.0, 12.0);
    let p = &app.palette;
    let title = t!("settings-demo-link");
    let shown = reveal(m);
    if shown < 1.0 {
        frame.with_opacity(m.opacity * (1.0 - shown), |frame| {
            let size = app.fonts.ui + 2.0;
            let metrics = frame.metrics(FontKind::Body, size);
            let width = frame.measure(FontKind::Body, size, title);
            let (cx, cy) = center(clip);
            let x = cx - width / 2.0;
            let baseline = baseline_in(clip, metrics.ascent, metrics.descent) - shown * 5.0;
            frame.text(FontKind::Body, size, x, baseline, title, p.accent, clip);
            frame.line(
                (x, baseline + 2.0),
                (x + width, baseline + 2.0),
                1.0,
                p.accent,
                clip,
            );
            if m.index > 0 {
                let glide = if m.index == 1 { m.glide() } else { 1.0 };
                let x = cx + width / 2.0 - 2.0 + 28.0 * (1.0 - glide);
                let y = cy + 2.0 + 18.0 * (1.0 - glide);
                if m.index == 2 {
                    let r = 4.0 + 14.0 * m.glide();
                    frame.stroke_rounded(
                        Rect::new(x - r, y - r, r * 2.0, r * 2.0),
                        r,
                        StrokeStyle::new(1.5),
                        p.accent.alpha(1.0 - m.glide()),
                        clip,
                    );
                }
                frame.with_opacity(glide, |frame| {
                    let mut arrow = Path::new();
                    arrow
                        .move_to(x, y)
                        .line_to(x + 1.0, y + 15.0)
                        .line_to(x + 5.0, y + 11.0)
                        .line_to(x + 8.0, y + 17.0)
                        .line_to(x + 11.0, y + 15.5)
                        .line_to(x + 8.0, y + 10.0)
                        .line_to(x + 13.0, y + 9.0)
                        .close();
                    frame.stroke_path(&arrow, StrokeStyle::new(2.5), p.popup_bg, clip);
                    frame.fill_path(&arrow, FillRule::NonZero, p.text, clip);
                });
            }
        });
    }
    if shown == 0.0 {
        return;
    }
    frame.with_opacity(m.opacity * shown, |frame| {
        let mut area = clip;
        area.y += 5.0 * (1.0 - shown);
        if app.config.markdown_link_click == Some(plinth_config::LinkClickBehavior::Open) {
            checklist(app, frame, area, title);
        } else {
            // 单击只放置光标，随后改写显示文字。隐藏语法时仍在原位编辑。
            let hidden = app.markdown_hide_syntax();
            let (font, size) = if hidden {
                (FontKind::Body, app.fonts.ui + 2.0)
            } else {
                (FontKind::Mono, app.fonts.ui + 1.5)
            };
            let metrics = frame.metrics(font, size);
            let baseline = baseline_in(area, metrics.ascent, metrics.descent);
            let left = if hidden {
                center(area).0 - frame.measure(font, size, title) / 2.0
            } else {
                frame.text(font, size, area.x, baseline, "[", p.text_muted, clip)
            };
            let suffix = match m.index {
                4 => " 0",
                5 => " 01",
                _ => "",
            };
            let x = frame.text(font, size, left, baseline, title, p.accent, clip);
            let end = frame.text(font, size, x, baseline, suffix, p.accent, clip);
            if hidden {
                frame.line(
                    (left, baseline + 2.0),
                    (end, baseline + 2.0),
                    1.0,
                    p.accent,
                    clip,
                );
            } else {
                frame.text(font, size, end, baseline, "](list.md)", p.text_muted, clip);
            }
            caret(app, frame, end, center(area).1, size + 4.0, clip);
        }
    });
}

fn checklist(app: &App, frame: &mut Frame<'_>, area: Rect, title: &str) {
    let p = &app.palette;
    let size = app.fonts.ui + 4.0;
    let metrics = frame.metrics(FontKind::Heading, size);
    let mut row = Rect::new(area.x + 5.0, area.y + 3.0, area.w - 10.0, 28.0);
    frame.text_faux(
        FontKind::Heading,
        Faux {
            bold: true,
            ..Default::default()
        },
        size,
        row.x,
        baseline_in(row, metrics.ascent, metrics.descent),
        title,
        p.text,
        area,
    );
    for text in [
        t!("settings-demo-task-first"),
        t!("settings-demo-task-second"),
    ] {
        row.y += row.h;
        editor::draw_task_check(
            frame,
            p,
            Rect::new(row.x, row.y + 7.0, 14.0, 14.0),
            false,
            area,
        );
        label(
            frame,
            app,
            app.fonts.ui + 1.0,
            (row.x + 23.0, row),
            text,
            p.text,
            area,
        );
    }
}

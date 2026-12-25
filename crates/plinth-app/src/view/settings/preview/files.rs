//! 侧栏及附件示例只绘制本地样本，不接收拖放或按钮事件。
mod image;
use super::*;
use crate::app::settings::preview::{FileSample, strip_markdown_ext};
use crate::icons::UiIcon;
use plinth_config::{DropFileAction, LinkUpdatePolicy};
use plinth_cpui::widgets::{Button, ButtonVariant};
use plinth_cpui::{ButtonVariants, FrameInput, Widget, render_with_input};

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, card: Rect, sample: &FileSample, m: &Moment) {
    let clip = card.inset(20.0, 12.0);
    frame.with_opacity(m.opacity, |frame| match sample {
        FileSample::Compact(name) => compact(app, frame, clip, name, m),
        FileSample::Location { saved, link } => image::location(app, frame, clip, saved, link, m),
        FileSample::NamePrompt { link } => image::name_prompt(app, frame, clip, link, m),
        FileSample::Image { source, target } => image::draw(app, frame, clip, *source, target, m),
        FileSample::Rename { .. } => rename(app, frame, clip, sample, m),
        FileSample::Drop { action, link } => dropped(app, frame, clip, *action, link, m),
        FileSample::Attachment { .. } => attachment(app, frame, clip, sample, m),
    });
}

fn row(clip: Rect, dy: f32) -> Rect {
    Rect::new(clip.x, center(clip).1 + dy - 14.0, clip.w, 28.0)
}

fn icon_text(app: &App, frame: &mut Frame<'_>, r: Rect, icon: UiIcon, text: &str) -> f32 {
    let p = &app.palette;
    icons::ui(
        frame,
        icon,
        (r.x + 10.0, center(r).1),
        16.0,
        p.text_muted,
        r,
    );
    ui_text(frame, app, r.x + 25.0, r, text, p.text, r)
}

/// 两级子目录依次并入父目录，叶子向左上方移动，始终保留在同一棵树中。
fn compact(app: &App, frame: &mut Frame<'_>, clip: Rect, name: &str, m: &Moment) {
    let p = &app.palette;
    let first = m.stage(1);
    let second = m.stage(2);
    let shift = first + second;
    let step = app.tree_row_height().min(clip.h / 4.0);
    let top = (shift - 3.0) * step / 2.0;
    let mut end = clip.x;
    for (i, (name, joined)) in [
        (t!("settings-demo-tree-root"), 0.0),
        ("2026", first),
        (t!("settings-demo-tree-child"), second),
    ]
    .into_iter()
    .enumerate()
    {
        let level = (i as f32 - shift).max(0.0);
        let mut r = row(clip, top + step * level);
        r.x += 18.0 * level;
        r.w = clip.right() - r.x;
        if joined < 1.0 {
            frame.with_opacity(1.0 - joined, |frame| {
                icons::chevron(
                    frame,
                    (r.x + 5.0, center(r).1),
                    7.0,
                    Direction::Down,
                    p.text_muted,
                    r,
                );
                icons::ui(
                    frame,
                    UiIcon::FolderOpen,
                    (r.x + 25.0, center(r).1),
                    16.0,
                    p.accent,
                    r,
                );
            });
        }
        let x = r.x + 39.0;
        if joined > 0.0 {
            frame.with_opacity(joined, |frame| {
                ui_text(
                    frame,
                    app,
                    end + 5.0,
                    row(clip, top),
                    "/",
                    p.text_muted,
                    clip,
                );
            });
        }
        let left = x + (end + 16.0 - x) * joined;
        end = ui_text(frame, app, left, r, name, p.text, clip);
    }
    let mut file = row(clip, top + step * (3.0 - shift));
    file.x += 14.0 + 18.0 * (3.0 - shift);
    file.w = clip.right() - file.x;
    icon_text(
        app,
        frame,
        file,
        UiIcon::FileText,
        app.note_display_name(name),
    );
}

/// 按钮只接受时间轴模拟的指针，鼠标移入浮层也不会产生可点击的反馈。
fn button(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
    variant: ButtonVariant,
    pressed: bool,
) {
    let theme = app.palette.cpui_theme();
    let ctx = app.ui_ctx(theme);
    let node = Button::new(text, ())
        .variant(variant)
        .fixed_width(rect.w)
        .height(rect.h)
        .radius(theme.control_radius())
        .text_size(app.fonts.ui_small)
        .build(ctx);
    let input =
        FrameInput::pointer(pressed.then(|| center(rect))).with_pressed(pressed.then_some(&()));
    #[expect(
        clippy::let_underscore_must_use,
        reason = "preview sample button receives synthetic pointer input only; no interactive hits"
    )]
    let _ = render_with_input(frame, ctx.basis, rect, node, input);
}

fn rename(app: &App, frame: &mut Frame<'_>, clip: Rect, sample: &FileSample, m: &Moment) {
    let FileSample::Rename {
        before,
        after,
        link,
        updated,
        policy,
    } = sample
    else {
        return;
    };
    let p = &app.palette;
    let title = row(clip, -20.0);
    let reference = row(clip, 20.0);
    let name = if m.index < 2 { before } else { after };
    if m.index == 1 {
        let w = frame.measure(FontKind::Ui, app.fonts.ui, strip_markdown_ext(name));
        frame.rect_clipped(
            Rect::new(title.x + 24.0, title.y + 3.0, w + 2.0, 22.0),
            p.selection,
            3.0,
            clip,
        );
    }
    let end = icon_text(app, frame, title, UiIcon::FileText, name);
    if m.index == 2 {
        caret(app, frame, end, center(title).1, app.fonts.ui + 3.0, clip);
    }
    if sample.asks() && matches!(m.index, 3 | 4) {
        ui_text(
            frame,
            app,
            reference.x,
            reference,
            t!("settings-demo-update-links"),
            p.text,
            clip,
        );
        button(
            app,
            frame,
            Rect::new(reference.right() - 78.0, reference.y, 78.0, reference.h),
            t!("settings-demo-update"),
            ButtonVariant::Primary,
            m.index == 4,
        );
        return;
    }
    let stage = if sample.asks() { 5 } else { 3 };
    let replace = *policy != LinkUpdatePolicy::Never && m.index >= stage;
    let ink = if replace { p.accent } else { p.text_muted };
    icons::ui(
        frame,
        UiIcon::Link,
        (clip.x + 10.0, center(reference).1),
        15.0,
        ink,
        clip,
    );
    let text = if replace { updated } else { link };
    if replace {
        let w = frame.measure(FontKind::Mono, app.fonts.ui + 1.0, text);
        frame.rect_clipped(
            Rect::new(clip.x + 22.0, reference.y + 2.0, w + 8.0, 24.0),
            p.accent.alpha(0.16 * (1.0 - m.stage(stage))),
            4.0,
            clip,
        );
    }
    frame.text(
        FontKind::Mono,
        app.fonts.ui + 1.0,
        clip.x + 26.0,
        ui_baseline(app, reference, app.fonts.ui),
        text,
        ink,
        clip,
    );
}

fn dropped(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    action: DropFileAction,
    link: &str,
    m: &Moment,
) {
    let p = &app.palette;
    let progress = m.stage(1);
    let result = m.stage(2);
    let (cx, cy) = center(clip);
    if result < 1.0 {
        frame.with_opacity(1.0 - result, |frame| {
            let area = Rect::new(clip.x + 1.0, cy - 10.0, clip.w - 2.0, 58.0);
            let r = p.pill_tab_radius;
            frame.rounded(area, p.accent.alpha(0.065 * progress), r);
            frame.stroke_rounded(
                area,
                r,
                StrokeStyle::new(1.0),
                widgets::card_border(p),
                clip,
            );
            caret(app, frame, area.x + 18.0, center(area).1, 18.0, area);
            let file = Rect::new(
                cx - 94.0 + progress * 52.0,
                clip.y + 6.0 + progress * 46.0,
                92.0,
                30.0,
            );
            frame.rounded(file, p.popup_bg, r);
            frame.stroke_rounded(file, r, StrokeStyle::new(1.0), p.accent.alpha(0.55), clip);
            icon_text(
                app,
                frame,
                file.inset(6.0, 0.0),
                UiIcon::FileText,
                "list.md",
            );
        });
    }
    if result <= 0.0 {
        return;
    }
    if action == DropFileAction::Open {
        return frame.with_opacity(result, |frame| {
            actions::checklist(app, frame, clip, t!("settings-demo-link"))
        });
    }
    let insert = if action == DropFileAction::Ask {
        m.stage(5)
    } else {
        result
    };
    if action == DropFileAction::Ask && insert < 1.0 {
        frame.with_opacity(result * (1.0 - insert), |frame| {
            icon_text(app, frame, row(clip, -22.0), UiIcon::FileText, "list.md");
            let r = row(clip, 20.0);
            let open = t!("workspace-drop-file-open");
            let width = frame.measure(FontKind::Ui, app.fonts.ui_small, open) + 26.0;
            let a = Rect::new(r.x, r.y, width, r.h);
            let b = Rect::new(a.right() + 8.0, r.y, r.w - width - 8.0, r.h);
            button(app, frame, a, open, ButtonVariant::Secondary, false);
            button(
                app,
                frame,
                b,
                t!("workspace-drop-file-insert-link"),
                ButtonVariant::Primary,
                m.index == 4,
            );
        });
    }
    if insert > 0.0 {
        frame.with_opacity(insert, |frame| {
            let size = app.fonts.ui + 1.0;
            let x = cx - frame.measure(FontKind::Mono, size, link) / 2.0;
            let metrics = frame.metrics(FontKind::Mono, size);
            let start = x + frame.measure(FontKind::Mono, size, "[");
            let w = frame.measure(FontKind::Mono, size, "list.md");
            frame.rect_clipped(Rect::new(start, cy - 11.0, w, 22.0), p.selection, 3.0, clip);
            frame.text(
                FontKind::Mono,
                size,
                x,
                baseline_in(clip, metrics.ascent, metrics.descent),
                link,
                p.text,
                clip,
            );
        });
    }
}

fn attachment(app: &App, frame: &mut Frame<'_>, clip: Rect, sample: &FileSample, m: &Moment) {
    let FileSample::Attachment {
        context,
        input,
        output,
        folder,
        setting,
    } = sample
    else {
        return;
    };
    let p = &app.palette;
    if let Some(path) = folder {
        icon_text(app, frame, row(clip, -42.0), UiIcon::FileText, context);
        for (i, (icon, template, result)) in [
            (UiIcon::FolderOpen, FileSample::FOLDER, path.as_str()),
            (UiIcon::Image, *input, output.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            let line = row(clip, -3.0 + 36.0 * i as f32);
            let inset = 12.0 + 15.0 * i as f32;
            icons::ui(
                frame,
                icon,
                (line.x + inset, center(line).1),
                15.0,
                p.text_muted,
                line,
            );
            let code = Rect::new(line.x + inset + 15.0, line.y, line.w - inset - 15.0, line.h);
            transform(app, frame, code, template, result, m.stage(i + 1), false);
        }
        return;
    }
    icon_text(app, frame, row(clip, -19.0), UiIcon::FileText, context);
    let code = Rect::new(clip.x, center(clip).1 + 1.0, clip.w, 34.0);
    transform(
        app,
        frame,
        code,
        input,
        output,
        m.stage(1),
        *setting == Setting::ImageRelativePath,
    );
}

fn transform(
    app: &App,
    frame: &mut Frame<'_>,
    code: Rect,
    input: &str,
    output: &str,
    t: f32,
    emphasize: bool,
) {
    let p = &app.palette;
    frame.rounded(code, p.tint_neutral(TintTier::Subtle), p.control_radius);
    let size = app.fonts.ui + 0.5;
    let width = frame
        .measure(FontKind::Mono, size, input)
        .max(frame.measure(FontKind::Mono, size, output));
    let size = size * ((code.w - 20.0) / width.max(1.0)).clamp(0.75, 1.0);
    let metrics = frame.metrics(FontKind::Mono, size);
    let baseline = baseline_in(code, metrics.ascent, metrics.descent);
    for (value, alpha, dy, highlight) in [
        (input, 1.0 - t, -4.0 * t, false),
        (output, t, 4.0 * (1.0 - t), emphasize),
    ] {
        if alpha <= 0.0 {
            continue;
        }
        frame.with_opacity(alpha, |frame| {
            let mut x = code.x + 10.0;
            let mut rest = value;
            while !rest.is_empty() {
                let special = if rest.starts_with("${") {
                    rest.find('}').map(|i| i + 1)
                } else if rest.starts_with('%') && rest.get(..3).is_some() {
                    Some(3)
                } else {
                    None
                };
                let n = special.unwrap_or_else(|| {
                    rest.char_indices()
                        .skip(1)
                        .find(|(_, ch)| matches!(ch, '$' | '%'))
                        .map_or(rest.len(), |(i, _)| i)
                });
                let ink = if special.is_some() || highlight {
                    p.accent
                } else {
                    p.text
                };
                x = frame.text(
                    FontKind::Mono,
                    size,
                    x,
                    baseline + dy,
                    &rest[..n],
                    ink,
                    code,
                );
                rest = &rest[n..];
            }
        });
    }
}

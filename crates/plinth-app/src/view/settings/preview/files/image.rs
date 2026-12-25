//! 在同一篇示例笔记里完成拖入或粘贴，落盘位置和 Markdown 链接分开显示。
use super::*;
use crate::app::settings::preview::ImageSource;
use plinth_config::ImageInsertAction;

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    source: ImageSource,
    target: &str,
    m: &Moment,
) {
    let p = &app.palette;
    let note = row(clip, -40.0);
    icon_text(app, frame, note, UiIcon::FileText, ImageSource::NOTE);
    let field = Rect::new(clip.x, center(clip).1 - 19.0, clip.w, 36.0);
    let footer = row(clip, 40.0);
    frame.rounded(field, p.tint_neutral(TintTier::Subtle), p.control_radius);
    let result = m.stage(2);
    // 拖动的文件标签或进度条先退场，再显示引用和路径，避免两层文字相叠。
    let leaving = (1.0 - result * 2.0).max(0.0);
    let entering = (result * 2.0 - 1.0).max(0.0);
    let remote = source == ImageSource::Remote;
    if remote {
        // 只在链接改写时替换目标，保留图片的替代文字。
        link(
            app,
            frame,
            field,
            "![bay](https://a.test/bay.png)",
            target,
            result,
        );
        if m.index != 0 && leaving > 0.0 {
            let track = Rect::new(
                footer.x + 26.0,
                center(footer).1 - 1.5,
                footer.w - 30.0,
                3.0,
            );
            let (progress, alpha) = if m.index == 1 {
                (m.travel(), m.glide())
            } else {
                (1.0, leaving)
            };
            frame.with_opacity(alpha, |frame| {
                icons::ui(
                    frame,
                    UiIcon::Download,
                    (footer.x + 10.0, center(footer).1),
                    15.0,
                    p.accent,
                    footer,
                );
                frame.rounded(track, p.text.alpha(0.08), 1.5);
                frame.rounded(
                    Rect::new(track.x, track.y, track.w * progress, track.h),
                    p.accent,
                    1.5,
                );
            });
        }
    } else {
        if leaving > 0.0 {
            frame.with_opacity(leaving, |frame| {
                let drag = m.stage(1);
                frame.stroke_rounded(
                    field,
                    6.0,
                    StrokeStyle::new(1.0),
                    p.accent.alpha(0.6 * drag),
                    clip,
                );
                caret(app, frame, field.x + 12.0, center(field).1, 17.0, field);
                let w =
                    (frame.measure(FontKind::Ui, app.fonts.ui, source.path()) + 44.0).min(clip.w);
                let chip = Rect::new(
                    (clip.x + 8.0 + drag * 36.0).min(clip.right() - w),
                    footer.y - drag * 40.0,
                    w,
                    footer.h,
                );
                frame.rounded(chip, p.popup_bg, p.control_radius);
                frame.stroke_rounded(
                    chip,
                    p.control_radius,
                    StrokeStyle::new(1.0),
                    p.accent.alpha(0.5),
                    clip,
                );
                icon_text(
                    app,
                    frame,
                    chip.inset(8.0, 0.0),
                    UiIcon::Image,
                    source.path(),
                );
            });
        }
        if entering > 0.0 {
            frame.with_opacity(entering, |frame| link(app, frame, field, "", target, 1.0));
        }
    }
    if entering <= 0.0 {
        return;
    }
    let (icon, status) = match source {
        ImageSource::Remote => (UiIcon::FolderOpen, t!("settings-demo-image-downloaded")),
        ImageSource::Local(ImageInsertAction::KeepPath) => {
            (UiIcon::Link, t!("settings-demo-image-linked"))
        }
        ImageSource::Local(_) => (UiIcon::FolderOpen, t!("settings-demo-image-copied")),
    };
    let size = app.fonts.ui_small;
    let x = footer.right() - frame.measure(FontKind::Ui, size, status);
    let path = Rect::new(
        footer.x,
        footer.y + 4.0 * (1.0 - entering),
        x - footer.x - 6.0,
        footer.h,
    );
    frame.with_opacity(entering, |frame| {
        icon_text(app, frame, path, icon, source.destination());
    });
    frame.with_opacity(if remote { entering } else { m.stage(3) }, |frame| {
        label(frame, app, size, (x, footer), status, p.text_muted, footer);
    });
}

fn link(app: &App, frame: &mut Frame<'_>, field: Rect, before: &str, after: &str, t: f32) {
    let p = &app.palette;
    let size = app.fonts.ui;
    let font = FontKind::Mono;
    let width = frame
        .measure(font, size, before)
        .max(frame.measure(font, size, after));
    let size = size * ((field.w - 18.0) / width).min(1.0);
    let metrics = frame.metrics(font, size);
    let base = baseline_in(field, metrics.ascent, metrics.descent);
    let x = field.x + 9.0;
    let (value, dy) = if t < 0.5 {
        (before, -8.0 * t)
    } else {
        (after, 8.0 * (1.0 - t))
    };
    frame.with_opacity((2.0 * t - 1.0).abs(), |frame| {
        frame.text(font, size, x, base + dy, value, p.accent, field);
    });
}

/// Show the file in the workspace first, then its reference from the nested note.
pub(super) fn location(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    saved: &str,
    target: &str,
    m: &Moment,
) {
    icon_text(
        app,
        frame,
        row(clip, -41.0),
        UiIcon::FileText,
        "day/Trip.md",
    );
    let progress = m.stage(1);
    frame.with_opacity(progress, |frame| {
        icon_text(
            app,
            frame,
            row(clip, -5.0 + 6.0 * (1.0 - progress)),
            UiIcon::Image,
            saved,
        );
    });
    let code = row(clip, 36.0);
    frame.rounded(
        code,
        app.palette.tint_neutral(TintTier::Subtle),
        app.palette.control_radius,
    );
    link(app, frame, code, "", target, m.stage(2));
}

/// Simulate the selected stem, its replacement and the confirmed insertion without opening a prompt.
pub(super) fn name_prompt(app: &App, frame: &mut Frame<'_>, clip: Rect, target: &str, m: &Moment) {
    let p = &app.palette;
    let heading = row(clip, -41.0);
    icon_text(app, frame, heading, UiIcon::FileText, "Trip.md");
    let status = match m.index {
        0 => t!("settings-demo-image-paste"),
        1..=3 => t!("settings-demo-image-confirm"),
        _ => t!("settings-demo-image-inserted"),
    };
    let width = frame.measure(FontKind::Ui, app.fonts.ui_small, status);
    ui_text_small(
        frame,
        app,
        heading.right() - width,
        heading,
        status,
        p.text_muted,
        heading,
    );
    let field = row(clip, -5.0);
    let done = m.stage(4);
    let shown = m.stage(1) * (1.0 - done);
    frame.with_opacity(shown, |frame| {
        frame.rounded(field, p.tint_neutral(TintTier::Subtle), 5.0);
        frame.stroke_rounded(field, 5.0, StrokeStyle::new(1.0), p.accent, clip);
        let x = field.x + 10.0;
        let selected = m.index == 1;
        let stem = if selected { "image" } else { "bay" };
        if selected {
            let w = frame.measure(FontKind::Ui, app.fonts.ui, stem);
            frame.rect_clipped(
                Rect::new(x, field.y + 4.0, w, field.h - 8.0),
                p.selection,
                2.0,
                field,
            );
        }
        let end = ui_text(frame, app, x, field, stem, p.text, field);
        if !selected {
            caret(app, frame, end, center(field).1, app.fonts.ui + 3.0, field);
        }
        let action = Rect::new(field.right() - 46.0, field.y + 3.0, 42.0, field.h - 6.0);
        button(
            app,
            frame,
            action,
            "↵",
            ButtonVariant::Primary,
            m.index == 3,
        );
    });
    let code = row(clip, 36.0 - done * 36.0);
    frame.with_opacity(done, |frame| {
        frame.rounded(code, p.tint_neutral(TintTier::Subtle), p.control_radius);
        link(app, frame, code, "", target, 1.0);
        icon_text(app, frame, row(clip, 36.0), UiIcon::Image, "bay.png");
    });
}

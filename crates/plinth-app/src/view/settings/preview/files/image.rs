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
    frame.rounded(field, p.text.alpha(0.045), 6.0);
    let result = m.stage(2);
    // 拖动的文件标签或进度条先退场，再显示引用和路径，避免两层文字相叠。
    let leaving = (1.0 - result * 2.0).max(0.0);
    let entering = (result * 2.0 - 1.0).max(0.0);
    let remote = source == ImageSource::Remote;
    if remote {
        // 只在链接改写时替换目标，保留图片的替代文字。
        link(app, frame, field, source.path(), target, result);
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
                frame.rounded(chip, p.popup_bg, 6.0);
                frame.stroke_rounded(chip, 6.0, StrokeStyle::new(1.0), p.accent.alpha(0.5), clip);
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
    let width = frame.measure(font, size, "![bay]()")
        + frame
            .measure(font, size, before)
            .max(frame.measure(font, size, after));
    let size = size * ((field.w - 18.0) / width).min(1.0);
    let metrics = frame.metrics(font, size);
    let base = baseline_in(field, metrics.ascent, metrics.descent);
    let x = frame.text(font, size, field.x + 9.0, base, "![bay](", p.text, field);
    let (value, dy) = if t < 0.5 {
        (before, -8.0 * t)
    } else {
        (after, 8.0 * (1.0 - t))
    };
    frame.with_opacity((2.0 * t - 1.0).abs(), |frame| {
        let end = frame.text(font, size, x, base + dy, value, p.accent, field);
        frame.text(font, size, end, base + dy, ")", p.text, field);
    });
}

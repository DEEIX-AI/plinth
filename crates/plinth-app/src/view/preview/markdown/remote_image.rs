//! Inline network image state. Keep the source button clear of the action.
use crate::{icons, theme::Palette};
use plinth_render::{FontKind, Frame, Rect};
use plinth_typeset::RemoteImage;

pub(super) fn draw(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    clip: Rect,
    state: &RemoteImage,
    alt: &str,
    hovered: bool,
) {
    let (status, action) = state.labels();
    let active = hovered && !action.is_empty();
    let tint = if active { p.accent } else { p.text_muted };
    let bg = tint.mix(p.editor_bg, if active { 0.11 } else { 0.065 });
    frame.rect_clipped(
        rect,
        tint.mix(p.editor_bg, if active { 0.42 } else { 0.19 }),
        7.,
        clip,
    );
    frame.rect_clipped(rect.inset(1., 1.), bg, 6., clip);
    let mid = rect.y + rect.h * 0.5;
    let cx = rect.x + 18.;
    icons::ui(frame, icons::UiIcon::Image, (cx, mid), 17., tint, clip);
    if !action.is_empty() {
        frame.line((cx - 8., mid - 8.), (cx + 8., mid + 8.), 4., bg, clip);
        frame.line((cx - 8., mid - 8.), (cx + 8., mid + 8.), 1.5, tint, clip);
    }
    let font = FontKind::Ui;
    let size = 13.;
    let baseline =
        mid + (frame.metrics(font, size).ascent - frame.metrics(font, size).descent) * 0.5;
    let left = rect.x + 34.;
    let right = rect.right() - 41.;
    let action_w = frame.measure(font, size, action);
    let action_x = right - action_w;
    if action_x < left {
        return;
    }
    let status_w = frame.measure(font, size, status);
    let room = (action_x - left - 12.).max(0.);
    let mut x = left;
    if !alt.is_empty() && room > status_w + 32. {
        let label = crate::view::ellipsize(frame, alt, size, room - status_w - 12.);
        frame.text(font, size, x, baseline, &label, p.text, clip);
        x += frame.measure(font, size, &label) + 12.;
    }
    if status_w <= room {
        frame.text(font, size, x, baseline, status, p.text_muted, clip);
    }
    frame.text(font, size, action_x, baseline, action, p.accent, clip);
}

//! Fixed, non-interactive developer overlay. Never add a hit target.
use super::*;
use crate::app::preview::markdown::trace::{CAPACITY, Gesture, State};
use plinth_richtext::lifecycle::Change;

fn action(gesture: Gesture) -> &'static str {
    match gesture {
        Gesture::Key(key) => key,
        Gesture::Menu(action) => action.title(),
        Gesture::Text => t!("markdown-trace-type"),
        Gesture::Shortcut => t!("markdown-trace-command"),
        Gesture::Click => t!("markdown-trace-click"),
        Gesture::DoubleClick => t!("markdown-trace-double"),
        Gesture::MultiClick => t!("markdown-trace-triple"),
        Gesture::Compose => t!("markdown-trace-compose"),
        Gesture::EndPreedit => t!("markdown-trace-clear"),
        Gesture::Commit => t!("markdown-trace-commit"),
    }
}

fn state_label(state: State) -> &'static str {
    match state {
        State::Composing => t!("markdown-trace-compose"),
        State::SelectedRule => t!("markdown-trace-rule"),
        State::TypedRule => t!("markdown-trace-writing"),
        State::HeadingDraft => t!("markdown-trace-heading"),
        State::PendingTask => t!("markdown-trace-task"),
        State::Selection => t!("markdown-trace-span"),
        State::VirtualTail => t!("markdown-trace-tail"),
        State::Caret => t!("markdown-trace-caret"),
    }
}

pub(super) fn draw(app: &App, frame: &mut Frame<'_>) {
    let Some(rect) = app.input_trace_bounds() else {
        return;
    };
    let Some(doc) = app.editor.active() else {
        return;
    };
    let rows = app.recent_markdown_input();
    let count = rows.len();
    if count == 0 || !frame.intersects_damage(rect) {
        return;
    }
    let spare = (CAPACITY - count) as f32 * 25.;
    let rect = Rect::new(rect.x, rect.y + spare, rect.w, rect.h - spare);
    let p = &app.palette;
    frame.rect_clipped(rect, p.popup_border, 12., rect);
    frame.rect_clipped(rect.inset(1., 1.), p.popup_bg.alpha(1.), 11., rect);
    let area = rect.inset(12., 6.);
    let top = Rect::new(area.x, area.y, area.w, 25.);
    label(
        frame,
        app,
        12.,
        (top.x, top),
        t!("markdown-trace-recent"),
        p.text,
        top,
    );
    let session = &app.preview.markdown.session;
    let parsed = session
        .checked_revision
        .filter(|_| session.doc_id == Some(doc.id));
    let info = format!(
        "{} {}    {} {}",
        t!("markdown-trace-source"),
        doc.revision,
        t!("markdown-trace-parser"),
        parsed.map_or_else(|| "—".to_string(), |n| n.to_string())
    );
    let tint = if parsed == Some(doc.revision) {
        p.text_muted
    } else {
        p.accent
    };
    label(frame, app, 11., (top.x + 100., top), &info, tint, top);
    for (i, row) in rows.enumerate() {
        let y = top.bottom() + 25. * i as f32;
        let recent = i + 1 == count;
        if recent {
            frame.rect_clipped(
                Rect::new(area.x - 5., y, area.w + 10., 24.),
                p.accent.alpha(0.12),
                5.,
                rect,
            );
        }
        let effect = match row.change {
            Change::Content => t!("markdown-trace-changed"),
            Change::Selection => t!("markdown-trace-position"),
            Change::LeaveLine => t!("markdown-trace-line"),
            Change::Unchanged => t!("markdown-trace-no-change"),
            Change::SwitchDocument => continue,
        };
        let color = if recent { p.text } else { p.text_muted };
        for (x, width, text) in [
            (0., 96., action(row.gesture)),
            (100., 90., effect),
            (196., 96., state_label(row.state)),
        ] {
            let column = Rect::new(area.x + x, y, width, 24.);
            label(frame, app, 12., (column.x, column), text, color, column);
        }
    }
}

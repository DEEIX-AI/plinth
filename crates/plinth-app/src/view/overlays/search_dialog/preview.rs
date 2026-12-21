//! A short reading area below the results, sharing the list's current selection.
use super::*;

pub(super) fn button(
    app: &App,
    frame: &mut Frame<'_>,
    footer: Rect,
    hits: &mut Vec<(Rect, PickerPart)>,
) -> f32 {
    let p = &app.palette;
    let picker = &app.overlays.picker;
    let active = picker.show_preview;
    let name = if active {
        t!("workspace-search-dialog-hide-preview")
    } else {
        t!("workspace-search-dialog-preview")
    };
    let size = app.fonts.ui_small;
    let key = "Tab";
    let key_w = frame.measure(FontKind::Ui, size, key) + 9.0;
    let w = frame.measure(FontKind::Ui, size, name) + 40.0 + key_w;
    let rect = Rect::new(footer.right() - 8.0 - w, footer.y + 4.0, w, footer.h - 8.0);
    let hover = !picker.folder_dropdown_open
        && picker.type_menu.is_none()
        && app.picker_hovered(rect, footer);
    let color = if active { p.accent } else { p.text_dim };
    if hover || active {
        let bg = if hover {
            p.popup_ui.controls.ghost.hover.background
        } else {
            p.accent.alpha(0.09)
        };
        frame.rect_clipped(rect, bg, 6.0, footer);
    }
    icons::ui(
        frame,
        icons::UiIcon::Eye,
        (rect.x + 14.0, center(rect).1),
        14.0,
        color,
        footer,
    );
    ui_text_small(frame, app, rect.x + 26.0, rect, name, color, footer);
    let cap = Rect::new(
        rect.right() - 7.0 - key_w,
        rect.y + 3.0,
        key_w,
        rect.h - 6.0,
    );
    frame.rect_clipped(
        cap,
        p.popup_ui.controls.secondary.normal.background,
        4.0,
        footer,
    );
    ui_text_small(frame, app, cap.x + 4.5, cap, key, p.text_dim, footer);
    hits.push((rect, PickerPart::ToggleQuickPreview));
    rect.x
}

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, rect: Rect) {
    let picker = &app.overlays.picker;
    let p = &app.palette;
    frame.rect_clipped(
        Rect::new(rect.x + 1.0, rect.y, rect.w - 2.0, 1.0),
        p.popup_ui.divider,
        0.0,
        rect,
    );
    let clip = rect.inset(20.0, 8.0);
    let x = clip.x;
    let Some(file) = picker
        .quick_file(picker.selected)
        .and_then(|i| picker.index.file(i))
    else {
        ui_text_small(
            frame,
            app,
            x,
            clip,
            t!("workspace-search-dialog-preview-select"),
            p.text_muted,
            clip,
        );
        return;
    };
    let detail = picker.quick_detail(picker.selected);
    let size = app.fonts.ui + 2.0;
    let (title, marks) = detail.map_or((display_note_title(file.name), &[][..]), |d| {
        (d.title.text.as_str(), d.title.marks.as_slice())
    });
    let title = truncate_end(frame, title, size, clip.w);
    let heading = Rect::new(x, clip.y, clip.w, 23.0);
    marked_label(frame, app, size, (x, heading), &title, marks, p.text, clip);
    let path = ellipsize(frame, file.path, app.fonts.ui_small, clip.w);
    let source = Rect::new(x, heading.bottom(), clip.w, 18.0);
    ui_text_small(frame, app, x, source, &path, p.text_muted, clip);
    let y = source.bottom() + 5.0;
    let area = Rect::new(x, y, clip.w, (clip.bottom() - y).max(0.0));
    let Some(detail) = detail.filter(|d| !d.body.text.is_empty()) else {
        let message = if picker.notebook_cache.response.is_some()
            && plinth_preview::markdown::is_markdown(std::path::Path::new(file.name))
        {
            t!("workspace-search-dialog-indexing")
        } else {
            t!("workspace-search-dialog-preview-empty")
        };
        ui_text_small(frame, app, x, area, message, p.text_muted, clip);
        return;
    };
    draw_excerpt(app, frame, area, &detail.body.text, &detail.body.marks);
}

fn draw_excerpt(app: &App, frame: &mut Frame<'_>, area: Rect, text: &str, marks: &[usize]) {
    let size = app.fonts.ui;
    let line_h = (size * 1.48).ceil();
    let count = (area.h / line_h).floor().max(1.0) as usize;
    // Preserve offsets across both soft wraps and paragraph boundaries.
    let mut remaining = text;
    let mut offset = 0;
    let lines: Vec<_> = text
        .lines()
        .flat_map(|paragraph| {
            crate::layout::wrap_text(paragraph, area.w, |s| frame.measure(FontKind::Ui, size, s))
        })
        .filter(|line| !line.is_empty())
        .map_while(|line| {
            let skipped = remaining.find(line)?;
            let start = offset + remaining[..skipped].chars().count();
            remaining = &remaining[skipped + line.len()..];
            offset = start + line.chars().count();
            Some((line, start, offset))
        })
        .collect();
    // In a narrow window the lead-in may fill the whole space. Keep the hit visible.
    let hit = marks
        .first()
        .and_then(|m| lines.iter().position(|(_, _, end)| m < end))
        .unwrap_or(0);
    let start = if hit < count {
        0
    } else {
        hit.saturating_sub(count / 3)
    };
    for (i, &(line, offset, end)) in lines.iter().skip(start).take(count).enumerate() {
        let positions: Vec<_> = marks
            .iter()
            .copied()
            .filter(|pos| (offset..end).contains(pos))
            .map(|pos| pos - offset)
            .collect();
        let row = Rect::new(area.x, area.y + i as f32 * line_h, area.w, line_h);
        let tail;
        let shown = if i + 1 == count && lines.len() > start + count {
            tail = format!("{line}…");
            truncate_end(frame, &tail, size, area.w)
        } else {
            std::borrow::Cow::Borrowed(line)
        };
        marked_label(
            frame,
            app,
            size,
            (row.x, row),
            &shown,
            &positions,
            app.palette.text,
            area,
        );
    }
}

//! Show the selected excerpt beside the list, or below it on compact cards.
use super::*;

pub(super) fn button(
    app: &App,
    frame: &mut Frame<'_>,
    footer: Rect,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) -> f32 {
    let p = &app.palette;
    let picker = &app.overlays.picker;
    let active = app.state.quick_search_preview;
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
    let color = if active || hover { p.accent } else { p.text };
    let bg = if hover {
        p.popup_ui.controls.ghost.hover.background
    } else if active {
        p.tint_accent(TintTier::Subtle)
    } else {
        p.popup_ui.controls.secondary.normal.background
    };
    let row_r = p.popup_ui.row_radius;
    frame.rect_clipped(rect, bg, row_r, footer);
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
    frame.rect_clipped(cap, p.popup_bg, p.inner_radius(row_r, 2.0), footer);
    ui_text_small(frame, app, cap.x + 4.5, cap, key, p.text_muted, footer);
    hits.push(rect, PickerPart::ToggleQuickPreview);
    rect.x
}

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, rect: Rect, beside: bool) {
    let picker = &app.overlays.picker;
    let p = &app.palette;
    let rule = if beside {
        Rect::new(rect.x, rect.y, 1.0, rect.h)
    } else {
        Rect::new(rect.x + 1.0, rect.y, rect.w - 2.0, 1.0)
    };
    frame.rect_clipped(rule, p.popup_ui.divider, 0.0, rect);
    let clip = rect.inset(20.0, if beside && rect.h >= 140.0 { 14.0 } else { 8.0 });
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
    marked_label(
        frame,
        app,
        size,
        (x, heading),
        MarkedText {
            text: &title,
            marked: marks,
        },
        p.text,
        clip,
    );
    let path = shorten_path(frame, file.path, app.fonts.ui_small, clip.w);
    let source = Rect::new(x, heading.bottom(), clip.w, 18.0);
    ui_text_small(frame, app, x, source, &path, p.text_muted, clip);
    let y = if beside && clip.h >= 160.0 {
        frame.rect_clipped(
            Rect::new(x, source.bottom() + 8.0, clip.w, 1.0),
            p.popup_ui.divider,
            0.0,
            clip,
        );
        source.bottom() + 17.0
    } else {
        source.bottom() + 5.0
    };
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
    let mut lines = Vec::new();
    let mut hit = None;
    for line in text
        .lines()
        .flat_map(|paragraph| {
            crate::layout::wrap_text(paragraph, area.w, |s| frame.measure(FontKind::Ui, size, s))
        })
        .filter(|line| !line.is_empty())
    {
        let Some(skipped) = remaining.find(line) else {
            break;
        };
        let start = offset + remaining[..skipped].chars().count();
        remaining = &remaining[skipped + line.len()..];
        offset = start + line.chars().count();
        if hit.is_none() && marks.first().is_none_or(|&m| m < offset) {
            hit = Some(lines.len());
        }
        lines.push((line, start, offset));
        // One extra line determines whether the excerpt needs an ellipsis.
        if hit.is_some_and(|i| lines.len() > i + count) {
            break;
        }
    }
    // Keep some context below the match even in a one- or two-line preview.
    let hit = hit.unwrap_or(0);
    let start = hit
        .saturating_sub(count / 3)
        .min(lines.len().saturating_sub(count));
    let mut positions = Vec::new();
    for (i, &(line, offset, end)) in lines.iter().skip(start).take(count).enumerate() {
        positions.clear();
        let range = marks.partition_point(|&m| m < offset)..marks.partition_point(|&m| m < end);
        positions.extend(marks[range].iter().map(|pos| pos - offset));
        let row = Rect::new(area.x, area.y + i as f32 * line_h, area.w, line_h);
        if !positions.is_empty() {
            frame.rect_clipped(
                row,
                app.palette.tint_accent(TintTier::Subtle),
                app.palette.selection_radius,
                area,
            );
        }
        let tail;
        let shown = if i + 1 == count && lines.len() > start + count && positions.is_empty() {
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
            MarkedText {
                text: &shown,
                marked: &positions,
            },
            app.palette.text,
            area,
        );
    }
}

//! 专用快速选择器（语言、主题、本地版本历史、模板）列表行绘制。

use super::*;

/// 绘制语言列表：当前文档的语言前面打勾，名字中命中查询的字标出，右侧淡色写出扩展名。
pub(super) fn draw_language_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    use crate::app::LanguageRow;
    let p = &app.palette;
    let list = parts.list;
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let message = t!("workspace-picker-no-matching-languages");
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            message,
            p.text_dim,
            list,
        );
        return;
    }
    let current = app.editor.active().map(|d| d.highlighter.language().id);
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(language) = LanguageRow::of(app.overlays.picker.hits[i]) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);
        let checked = match language {
            LanguageRow::Language(k) => plinth_syntax::languages().get(k).map(|l| l.id) == current,
            _ => false,
        };
        if checked {
            let cy = icon_center_y(app, row, app.fonts.ui);
            let x = row.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0;
            icons::check(frame, (x, cy), 9.0, p.accent, clip);
        }
        let mut right = row.right() - 14.0;
        let extensions = language.extensions();
        if !extensions.is_empty() {
            right -= frame.measure(FontKind::Ui, app.fonts.ui_small, &extensions);
            ui_text_small(frame, app, right, row, &extensions, p.text_dim, clip);
            right -= 16.0;
        }
        let title = language.title();
        let marked = app.language_matched(i);
        let at = (row.x + PICKER_TEXT_X, row);
        let clip = Rect::new(clip.x, clip.y, (right - clip.x).max(0.0), clip.h);
        marked_label(frame, app, app.fonts.ui, at, title, &marked, p.text, clip);
    }
}

/// Draws the installed themes quick-picker list with polarity and source badges.
pub(super) fn draw_theme_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let message = t!("workspace-picker-no-matching-themes");
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            message,
            p.text_dim,
            list,
        );
        return;
    }
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(&hit) = app.overlays.picker.hits.get(i) else {
            continue;
        };
        let Some(theme) = app.overlays.picker.theme_rows().get(hit) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);
        if app.theme_picker_is_active(theme) {
            let cy = icon_center_y(app, row, app.fonts.ui);
            let x = row.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0;
            icons::check(frame, (x, cy), 9.0, p.accent, clip);
        }
        let mode = if theme.dark {
            t!("settings-theme-dark")
        } else {
            t!("settings-theme-light")
        };
        let source = if theme.custom_index.is_some() {
            t!("workspace-picker-theme-custom")
        } else {
            t!("workspace-picker-theme-builtin")
        };
        let detail = format!("{mode} · {source}");
        let mut right = row.right() - 14.0;
        right -= frame.measure(FontKind::Ui, app.fonts.ui_small, &detail);
        ui_text_small(frame, app, right, row, &detail, p.text_dim, clip);
        right -= 16.0;
        let marked = app.theme_matched(i);
        let at = (row.x + PICKER_TEXT_X, row);
        let clip = Rect::new(clip.x, clip.y, (right - clip.x).max(0.0), clip.h);
        marked_label(
            frame,
            app,
            app.fonts.ui,
            at,
            &theme.name,
            &marked,
            p.text,
            clip,
        );
    }
}

/// 绘制单文档本地版本历史列表：快照时间，其后是淡色的首行内容预览，右端显示快照大小。
pub(super) fn draw_local_history_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let message = t!("workspace-local-history-empty");
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            message,
            p.text_dim,
            list,
        );
        return;
    }

    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(entry) = app
            .overlays
            .picker
            .hits
            .get(i)
            .and_then(|&idx| app.overlays.picker.history_entries().get(idx))
        else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        let right_text = match &entry.author_label {
            Some(author) if !author.is_empty() => format!("{author} · {}", entry.size_label),
            _ => entry.size_label.clone(),
        };
        let right =
            row.right() - 14.0 - frame.measure(FontKind::Ui, app.fonts.ui_small, &right_text);
        ui_text_small(frame, app, right, row, &right_text, p.text_dim, clip);

        let (in_time, in_preview) = app.local_history_matched(i);
        let at = (row.x + PICKER_TEXT_X, row);
        let x = marked_label(
            frame,
            app,
            app.fonts.ui,
            at,
            &entry.time_label,
            &in_time,
            p.text,
            clip,
        );
        let room = (right - x - 10.0).max(0.0);
        if !entry.preview.is_empty() && room > 20.0 {
            let shown = ellipsize(frame, &entry.preview, app.fonts.ui_small, room);
            let marked = if shown.len() == entry.preview.len() {
                in_preview
            } else {
                Vec::new()
            };
            marked_label(
                frame,
                app,
                app.fonts.ui_small,
                (x + 10.0, row),
                &shown,
                &marked,
                p.text_muted,
                clip,
            );
        }
    }
}

/// 绘制「从模板新建…」选择器列表：模板标题，以及右侧来源标签。
pub(super) fn draw_template_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let message = t!("workspace-template-picker-empty");
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            message,
            p.text_dim,
            list,
        );
        return;
    }

    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(entry) = app
            .overlays
            .picker
            .hits
            .get(i)
            .and_then(|&idx| app.overlays.picker.template_entries().get(idx))
        else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        let (in_title, in_source) = app.template_picker_matched(i);
        let source_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &entry.source);
        let right = row.right() - 14.0 - source_w;
        marked_label(
            frame,
            app,
            app.fonts.ui_small,
            (right, row),
            &entry.source,
            &in_source,
            p.text_dim,
            clip,
        );

        let room = (right - (row.x + PICKER_TEXT_X) - 10.0).max(0.0);
        if room > 20.0 {
            let shown = ellipsize(frame, &entry.title, app.fonts.ui, room);
            let marked = if shown.len() == entry.title.len() {
                in_title
            } else {
                Vec::new()
            };
            marked_label(
                frame,
                app,
                app.fonts.ui,
                (row.x + PICKER_TEXT_X, row),
                &shown,
                &marked,
                p.text,
                clip,
            );
        }
    }
}

pub(super) fn draw_picker_badge(
    frame: &mut Frame<'_>,
    app: &App,
    right: f32,
    row: Rect,
    label: &str,
    (fg, bg): (Color, Color),
    clip: Rect,
) -> f32 {
    let tw = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
    let pill_w = tw + 12.0;
    let pill_h = 18.0;
    let pill_x = right - pill_w;
    let pill_y = row.y + (row.h - pill_h) / 2.0;
    let pill = Rect::new(pill_x, pill_y, pill_w, pill_h);
    frame.rect_clipped(pill, bg, 4.0, clip);
    ui_text_small(frame, app, pill_x + 6.0, pill, label, fg, clip);
    pill_x
}

pub(super) fn draw_picker_keycap(
    frame: &mut Frame<'_>,
    app: &App,
    right: f32,
    row: Rect,
    shortcut: &str,
    clip: Rect,
) -> f32 {
    let p = &app.palette;
    let tw = frame.measure(FontKind::Ui, app.fonts.ui_small, shortcut);
    let pill_w = tw + 12.0;
    let pill_h = 18.0;
    let pill_x = right - pill_w;
    let pill_y = row.y + (row.h - pill_h) / 2.0;
    let pill = Rect::new(pill_x, pill_y, pill_w, pill_h);
    let theme = p.cpui_theme();
    crate::ui::widgets::paint_keycap(
        frame,
        theme,
        crate::ui::text_basis(app.fonts.ui, app.metrics.ui),
        pill,
        shortcut,
        app.fonts.ui_small,
        clip,
    );
    pill_x
}

/// 快速打开结果列表。工作区内按最近文档和其余文件分组。
pub(super) fn draw_quick_open_rows(app: &mut App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    let items = &app.overlays.picker.hits;
    for i in parts.visible(scroll, items.len()) {
        let index = items[i];
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        if app.editor.root().is_none() {
            draw_location_row(app, frame, row, index, clip);
            continue;
        }
        let recent = app.overlays.picker.recent;
        let cy = icon_center_y(app, row, app.fonts.ui);
        let mut right = row.right() - 14.0;

        let Some(file) = app.overlays.picker.index.file(index) else {
            continue;
        };
        let (dir, name) = match file.path.rsplit_once('/') {
            Some((dir, name)) => (dir, name),
            None => ("", file.path),
        };
        draw_file_icon(frame, app, (row.x + PICKER_ICON_X, cy), name, clip);

        let matched = app.picker_matched(i);
        let dir_len = file
            .path
            .chars()
            .count()
            .saturating_sub(name.chars().count());
        let in_name: Vec<usize> = matched
            .iter()
            .filter_map(|&c| c.checked_sub(dir_len))
            .collect();
        let x = marked_label(
            frame,
            app,
            app.fonts.ui,
            (row.x + PICKER_TEXT_X, row),
            name,
            &in_name,
            p.text,
            clip,
        );
        if i == 0 || i == recent {
            let label = if i < recent {
                t!("workspace-picker-recently-opened")
            } else {
                t!("workspace-picker-group-files")
            };
            right -= frame.measure(FontKind::Ui, app.fonts.ui_small, label);
            ui_text_small(frame, app, right, row, label, p.text_dim, clip);
            right -= 10.0;
        }
        if !dir.is_empty() {
            let room = (right - x - 8.0).max(0.0);
            if room > 20.0 {
                let shown = ellipsize(frame, dir, app.fonts.ui_small, room);
                let in_dir: Vec<usize> = if shown.len() == dir.len() {
                    matched.iter().copied().filter(|&c| c < dir_len).collect()
                } else {
                    Vec::new()
                };
                marked_label(
                    frame,
                    app,
                    app.fonts.ui_small,
                    (x + 8.0, row),
                    &shown,
                    &in_dir,
                    p.text_muted,
                    clip,
                );
            }
        }
    }
    if let Some((track, content)) = app.picker_scrollbar() {
        super::super::draw_scrollbar(
            app,
            frame,
            crate::app::ScrollArea::Picker,
            0,
            track,
            app.overlays.picker.scroll,
            content,
        );
    }
}

/// 目录与文件共用同一列图标、标题和路径，不在行尾重复标注类型。
pub(super) fn draw_location_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    index: usize,
    clip: Rect,
) {
    let Some(entry) = app.overlays.picker.locations.get(index) else {
        return;
    };
    let path = entry.path();
    let name = app.workspace_name(path);
    let at = (row.x + PICKER_ICON_X + 2.0, center(row).1);
    if matches!(entry, Recent::Folder(_)) {
        draw_folder_icon(frame, app, at, &name, clip);
    } else {
        draw_file_icon(frame, app, at, &name, clip);
    }
    let x = row.x + PICKER_TEXT_X + 2.0;
    let label = Rect::new(x, row.y, (row.right() - x - 18.0).max(0.0), row.h);
    crate::view::workspace::draw_location_label(app, frame, label, &name, path.parent(), clip);
}

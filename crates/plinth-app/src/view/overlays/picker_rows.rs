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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum UnifiedGroup {
    Recent,
    File,
    Command,
    Setting,
}

impl UnifiedGroup {
    pub(super) fn of(hit: UnifiedHit) -> Self {
        match hit {
            UnifiedHit::RecentFile(_) => Self::Recent,
            UnifiedHit::File(_) => Self::File,
            UnifiedHit::Command(_) | UnifiedHit::Template(_) => Self::Command,
            UnifiedHit::Setting { .. } => Self::Setting,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Recent => t!("workspace-picker-recently-opened"),
            Self::File => t!("workspace-picker-group-files"),
            Self::Command => t!("workspace-picker-group-commands"),
            Self::Setting => t!("workspace-picker-group-settings"),
        }
    }
}

/// 绘制重构后的单栏统一 `⌘P` 结果列表：文档、命令与设置在同一列中按分组呈现。
pub(super) fn draw_unified_rows(app: &mut App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    let items = &app.overlays.picker.unified;
    for i in parts.visible(scroll, items.len()) {
        let hit = items[i];
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        let group = UnifiedGroup::of(hit);
        let is_group_head = i == 0 || UnifiedGroup::of(items[i - 1]) != group;
        let cy = icon_center_y(app, row, app.fonts.ui);
        let mut right = row.right() - 14.0;

        if let UnifiedHit::RecentFile(index) | UnifiedHit::File(index) = hit {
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
            if is_group_head
                && (app.overlays.picker.recent > 0 || matches!(hit, UnifiedHit::File(_)))
            {
                let label = group.label();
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
        } else {
            draw_unified_nonfile_row(app, frame, row, i, hit, is_group_head, clip);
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

pub(super) fn draw_unified_nonfile_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    i: usize,
    hit: UnifiedHit,
    is_group_head: bool,
    clip: Rect,
) {
    let p = &app.palette;
    let group = UnifiedGroup::of(hit);
    let cy = icon_center_y(app, row, app.fonts.ui);
    let selected = app.overlays.picker.selected == i;
    let mut right = row.right() - 14.0;
    match hit {
        UnifiedHit::Command(action) => {
            icons::with_emphasized(selected, || {
                icons::ui(
                    frame,
                    icons::UiIcon::Command,
                    (row.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0, cy),
                    13.0,
                    p.text_muted,
                    clip,
                );
            });
            if app.overlays.picker.armed_confirm == Some(i) {
                right = draw_picker_badge(
                    frame,
                    app,
                    right,
                    row,
                    t!("workspace-picker-confirm-enter"),
                    (p.error, p.error.alpha(0.14)),
                    clip,
                );
                right -= 8.0;
            } else if let Some(shortcut) = keymap::shortcut(action) {
                right = draw_picker_keycap(frame, app, right, row, &shortcut, clip);
                right -= 10.0;
            }
            if is_group_head {
                let label = group.label();
                right -= frame.measure(FontKind::Ui, app.fonts.ui_small, label);
                ui_text_small(frame, app, right, row, label, p.text_dim, clip);
                right -= 10.0;
            }
            let title = action.title();
            let marked = app.palette_matched(title);
            let x = marked_label(
                frame,
                app,
                app.fonts.ui,
                (row.x + PICKER_TEXT_X, row),
                title,
                &marked,
                p.text,
                clip,
            );
            let room = (right - x - 8.0).max(0.0);
            if room > 20.0 {
                let english = ellipsize(frame, action.english(), app.fonts.ui_small, room);
                ui_text_small(frame, app, x + 8.0, row, &english, p.text_muted, clip);
            }
        }
        UnifiedHit::Template(ti) => {
            let Some(tpl) = app.extensions.templates.get(ti) else {
                return;
            };
            icons::with_emphasized(selected, || {
                icons::ui(
                    frame,
                    icons::UiIcon::FilePlus,
                    (row.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0, cy),
                    13.0,
                    p.text_muted,
                    clip,
                );
            });
            let marked = app.palette_matched(&tpl.title);
            let x = marked_label(
                frame,
                app,
                app.fonts.ui,
                (row.x + PICKER_TEXT_X, row),
                &tpl.title,
                &marked,
                p.text,
                clip,
            );
            let sub = t!("palette-template-label", id = tpl.extension_id.as_str());
            let room = (right - x - 8.0).max(0.0);
            if room > 20.0 {
                let sub = ellipsize(frame, &sub, app.fonts.ui_small, room);
                ui_text_small(frame, app, x + 8.0, row, &sub, p.text_muted, clip);
            }
        }
        UnifiedHit::Setting { page, setting } => {
            icons::with_emphasized(selected, || {
                icons::ui(
                    frame,
                    icons::UiIcon::Settings,
                    (row.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0, cy),
                    13.0,
                    p.accent,
                    clip,
                );
            });
            if setting.control() == crate::layout::SettingControl::Switch {
                let on = app.switch_on(setting);
                let (badge, fg, bg) = if on {
                    (
                        t!("workspace-picker-setting-on"),
                        p.accent,
                        p.accent.alpha(0.14),
                    )
                } else {
                    (
                        t!("workspace-picker-setting-off"),
                        p.text_dim,
                        p.hover_fill(),
                    )
                };
                right = draw_picker_badge(frame, app, right, row, badge, (fg, bg), clip);
                right -= 10.0;
            }
            if is_group_head {
                let label = group.label();
                right -= frame.measure(FontKind::Ui, app.fonts.ui_small, label);
                ui_text_small(frame, app, right, row, label, p.text_dim, clip);
                right -= 10.0;
            }
            let title = setting.label();
            let marked = app.palette_matched(title);
            let x = marked_label(
                frame,
                app,
                app.fonts.ui,
                (row.x + PICKER_TEXT_X, row),
                title,
                &marked,
                p.text,
                clip,
            );
            let room = (right - x - 8.0).max(0.0);
            if room > 20.0 {
                let page_name = ellipsize(frame, page.title(), app.fonts.ui_small, room);
                ui_text_small(frame, app, x + 8.0, row, &page_name, p.text_muted, clip);
            }
        }
        UnifiedHit::RecentFile(_) | UnifiedHit::File(_) => {}
    }
}

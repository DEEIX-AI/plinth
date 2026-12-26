//! 专用快速选择器（语言、主题、本地版本历史）列表行绘制。

use super::*;

/// 绘制同名双链笔记候选列表：标题与相对目录两行展示。
pub(super) fn draw_wiki_link_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    let Some((notes, _)) = app.overlays.picker.wiki_links() else {
        return;
    };
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            t!("workspace-notebook-search-empty"),
            p.text_dim,
            list,
        );
        return;
    }
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(choice) = app
            .overlays
            .picker
            .hits
            .get(i)
            .and_then(|&idx| notes.get(idx))
        else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);
        let at = (row.x + PICKER_ICON_X + 2.0, center(row).1);
        draw_file_icon(frame, app, at, &choice.title, clip);
        let x = row.x + PICKER_TEXT_X;
        let width = (row.right() - 14.0 - x).max(0.0);
        let (top, bottom) = crate::view::workspace::location_lines(row);
        let title = ellipsize(frame, &choice.title, app.fonts.ui, width);
        ui_text(frame, app, x, top, &title, p.text, clip);
        let folder = ellipsize(frame, &choice.folder, app.fonts.ui_small, width);
        ui_text_small(frame, app, x, bottom, &folder, p.text_muted, clip);
    }
}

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
        marked_label(
            frame,
            app,
            app.fonts.ui,
            at,
            MarkedText {
                text: title,
                marked: &marked,
            },
            p.text,
            clip,
        );
    }
}

/// Draws the document templates picker rows (or actionable empty-folder prompt).
pub(super) fn draw_template_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    let Some(payload) = app.overlays.picker.template_picker() else {
        return;
    };
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let message =
            if payload.entries.is_empty() && app.overlays.picker.input.text().trim().is_empty() {
                t!(
                    "workspace-picker-templates-empty",
                    folder = payload.folder_label.as_str()
                )
            } else {
                t!("workspace-picker-no-matching-templates").to_owned()
            };
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            &message,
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
        let Some(entry) = payload.entries.get(hit) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);
        let (in_name, in_path) = app.template_matched(i);
        let mut right = row.right() - 14.0;
        let path_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &entry.rel_path);
        let show_path = path_w < row.w * 0.55;
        if show_path {
            right -= path_w;
            let path_at = (right, row);
            marked_label(
                frame,
                app,
                app.fonts.ui_small,
                path_at,
                MarkedText {
                    text: &entry.rel_path,
                    marked: &in_path,
                },
                p.text_dim,
                clip,
            );
            right -= 16.0;
        }
        let at = (row.x + PICKER_TEXT_X, row);
        let name_clip = Rect::new(clip.x, clip.y, (right - clip.x).max(0.0), clip.h);
        marked_label(
            frame,
            app,
            app.fonts.ui,
            at,
            MarkedText {
                text: &entry.name,
                marked: &in_name,
            },
            p.text,
            name_clip,
        );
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
            MarkedText {
                text: &theme.name,
                marked: &marked,
            },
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
            MarkedText {
                text: &entry.time_label,
                marked: &in_time,
            },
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
                MarkedText {
                    text: &shown,
                    marked: &marked,
                },
                p.text_muted,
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
    frame.rect_clipped(pill, bg, app.palette.selection_radius, clip);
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
        let Some(hit) = app.overlays.picker.quick_hit(i) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        let QuickHit::File(index) = hit else {
            draw_quick_target(app, frame, row, i, hit, clip);
            continue;
        };
        let recent = app.overlays.picker.recent;
        let cy = icon_center_y(app, row, app.fonts.ui);
        let mut right = row.right() - 14.0;

        let Some(file) = app.overlays.picker.index.file(index) else {
            continue;
        };
        let name = file.path.rsplit('/').next().unwrap_or(file.path);
        icons::with_emphasized(app.overlays.picker.selected == i, || {
            draw_file_icon(frame, app, (row.x + PICKER_ICON_X, cy), name, clip);
        });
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
        let x = row.x + PICKER_TEXT_X;
        let label = Rect::new(x, row.y, (right - x).max(0.0), row.h);
        draw_indexed_file_label(app, frame, label, i, file.path, name, clip);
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

/// 搜索弹窗双行结果行的内紧外松排版：标题 18px + 2.5px 间距 + 副标题 15px，居中于 48px 行高内。
pub(super) fn dialog_row_lines(row: Rect) -> (Rect, Rect) {
    let title_h = 18.0;
    let gap = 2.5;
    let sub_h = 15.0;
    let top_y = (row.y + (row.h - (title_h + gap + sub_h)) * 0.5).round();
    (
        Rect::new(row.x, top_y, row.w, title_h),
        Rect::new(row.x, top_y + title_h + gap, row.w, sub_h),
    )
}

/// 带有指定字重与颜色的文本样式，供加权高亮标签绘制复用。
pub(super) struct WeightedTextStyle {
    pub(super) size: f32,
    pub(super) weight: u16,
    pub(super) color: Color,
}

pub(super) fn marked_label_weighted(
    frame: &mut Frame<'_>,
    app: &App,
    style: WeightedTextStyle,
    (x, row): (f32, Rect),
    marked: MarkedText<'_>,
    clip: Rect,
) {
    let MarkedText { text, marked } = marked;
    let accent = app.palette.accent;
    let baseline = ui_baseline(app, row, style.size);
    let faux = Faux {
        bold: false,
        italic: false,
        weight: Some(style.weight),
    };
    let (mut cur_x, mut start, mut on) = (x, 0, false);
    for (i, (at, _)) in text.char_indices().enumerate() {
        let hit = marked.binary_search(&i).is_ok();
        if hit != on {
            if at > start {
                let c = if on { accent } else { style.color };
                cur_x = frame.text_faux(
                    FontKind::Ui,
                    faux,
                    style.size,
                    cur_x,
                    baseline,
                    &text[start..at],
                    c,
                    clip,
                );
            }
            (start, on) = (at, hit);
        }
    }
    let c = if on { accent } else { style.color };
    frame.text_faux(
        FontKind::Ui,
        faux,
        style.size,
        cur_x,
        baseline,
        &text[start..],
        c,
        clip,
    );
}

/// 两种快速打开面板共用同一套标题、路径和命中标记。索引中的字符位置以相对路径为准。
pub(super) fn draw_indexed_file_label(
    app: &App,
    frame: &mut Frame<'_>,
    label: Rect,
    row_index: usize,
    relative: &str,
    title: &str,
    clip: Rect,
) {
    let (top, bottom) = dialog_row_lines(label);
    let title_size = app.fonts.ui + 0.5;
    let sub_size = (app.fonts.ui_small - 0.5).max(10.5);
    let folder_size = (app.fonts.ui - 2.0).max(10.5);
    let sub_color = app.palette.text_muted.alpha(0.78);
    let matched = app.picker_matched(row_index);
    let dir = relative
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or_default();
    let picker = &app.overlays.picker;
    let heading = picker.quick_heading(row_index);
    let title = heading.map_or(title, |h| h.text.as_str());
    let snippet = picker.quick_snippet(row_index);
    let mut room = label.w;
    // Keep the nearest folder for disambiguation. Never shorten a title to fit it.
    if snippet.is_some()
        && let Some(folder) = dir.rsplit('/').next().filter(|s| !s.is_empty())
    {
        let w = frame.measure(FontKind::Ui, folder_size, folder);
        let title_w = frame.measure_faux(
            FontKind::Ui,
            Faux {
                bold: false,
                italic: false,
                weight: Some(500),
            },
            title_size,
            title,
        );
        if w + 20.0 + title_w < room {
            super::super::label(
                frame,
                app,
                folder_size,
                (label.right() - w, top),
                folder,
                app.palette.text_muted.alpha(0.70),
                clip,
            );
            room -= w + 20.0;
        }
    }
    let shown = if snippet.is_some() {
        truncate_end(frame, title, title_size, room)
    } else {
        ellipsize(frame, title, title_size, room)
    };
    let visible = if snippet.is_none() && shown != title {
        0
    } else {
        shown
            .chars()
            .count()
            .saturating_sub(usize::from(shown != title))
    };
    let mut marks = Vec::new();
    if let Some(h) = heading {
        marks.extend(h.marks.iter().copied().take_while(|&i| i < visible));
    } else {
        let title_start = dir.chars().count() + usize::from(!dir.is_empty());
        marks.extend(
            matched
                .iter()
                .filter_map(|c| c.checked_sub(title_start))
                .filter(|&i| i < visible),
        );
    }
    marked_label_weighted(
        frame,
        app,
        WeightedTextStyle {
            size: title_size,
            weight: 500,
            color: app.palette.text,
        },
        (label.x, top),
        MarkedText {
            text: &shown,
            marked: &marks,
        },
        clip,
    );

    if let Some(snippet) = snippet {
        let shown = truncate_end(frame, &snippet.text, sub_size, label.w);
        let visible = shown
            .chars()
            .count()
            .saturating_sub(usize::from(shown != snippet.text));
        let count = snippet.marks.partition_point(|&i| i < visible);
        marked_label(
            frame,
            app,
            sub_size,
            (label.x, bottom),
            MarkedText {
                text: &shown,
                marked: &snippet.marks[..count],
            },
            sub_color,
            clip,
        );
        return;
    }

    marks.clear();
    let mut path = app.workspace_display_name().unwrap_or_default();
    if !dir.is_empty() {
        if !path.is_empty() {
            path.push_str(" › ");
        }
        // 路径分隔符从一个字符变为三个，目录中的命中也要随之平移。
        let mut offset = path.chars().count();
        for (i, c) in dir.chars().enumerate() {
            if c == '/' {
                path.push_str(" › ");
                offset += 2;
            } else {
                if matched.contains(&i) {
                    marks.push(offset + i);
                }
                path.push(c);
            }
        }
    }
    let shown = ellipsize(frame, &path, sub_size, label.w);
    if shown != path {
        let visible = shown.chars().count().saturating_sub(1);
        marks.retain(|&i| i < visible);
    }
    marked_label(
        frame,
        app,
        sub_size,
        (label.x, bottom),
        MarkedText {
            text: &shown,
            marked: &marks,
        },
        sub_color,
        clip,
    );
}

/// 写作和工程模式使用同一套非索引行。第二行明确回车的目标。
pub(super) fn draw_quick_target(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    row_index: usize,
    hit: QuickHit,
    clip: Rect,
) {
    let picker = &app.overlays.picker;
    let p = &app.palette;
    let (top, bottom) = dialog_row_lines(row);
    let at = (row.x + PICKER_ICON_X + 2.0, top.y + top.h * 0.5 + 0.5);
    let title_size = app.fonts.ui + 0.5;
    let sub_size = (app.fonts.ui_small - 0.5).max(10.5);
    let sub_color = p.text_muted.alpha(0.78);
    let mut right = row.right() - 16.;
    let (title, detail) = match hit {
        QuickHit::Location(i) => {
            let Some(entry) = picker.locations.get(i) else {
                return;
            };
            let path = entry.path();
            let name = app.workspace_name(path);
            let mut parent = path
                .parent()
                .map(|dir| app.workspace_path_label(dir))
                .unwrap_or_default();
            if matches!(entry, Recent::Folder(_)) {
                draw_folder_icon(frame, app, at, &name, clip);
                parent = format!("{} · {parent}", t!("workspace-search-workspace"));
            } else {
                draw_file_icon(frame, app, at, &name, clip);
            }
            (name, parent)
        }
        QuickHit::Open(id) => {
            let Some(doc) = app.editor.document(id) else {
                return;
            };
            let name = doc.name();
            draw_file_icon(frame, app, at, &name, clip);
            (
                name.into_owned(),
                doc.path
                    .as_deref()
                    .and_then(|p| p.parent())
                    .map(|p| app.workspace_path_label(p))
                    .unwrap_or_else(|| t!("workspace-search-open-document").to_owned()),
            )
        }
        QuickHit::Setting(item) => {
            icons::ui(
                frame,
                icons::UiIcon::Settings,
                (at.0 + 7., at.1),
                15.,
                p.text_dim,
                clip,
            );
            let page = item.page().map_or("", |s| s.title());
            (
                item.label().to_owned(),
                format!("{} › {page}", t!("settings-title")),
            )
        }
        QuickHit::Command(action) => {
            icons::ui(
                frame,
                icons::UiIcon::Command,
                (at.0 + 7., at.1),
                15.,
                p.text_dim,
                clip,
            );
            if row.w > 320.
                && let Some(shortcut) = keymap::shortcut(action)
            {
                right = draw_picker_keycap(frame, app, right, row, &shortcut, clip) - 12.;
            }
            (
                action.title().to_owned(),
                t!("workspace-search-command").to_owned(),
            )
        }
        QuickHit::File(_) => return,
    };
    let x = row.x + PICKER_TEXT_X;
    let width = (right - x).max(0.);
    let title = ellipsize(frame, &title, title_size, width);
    let positions = app.picker_matched(row_index);
    marked_label_weighted(
        frame,
        app,
        WeightedTextStyle {
            size: title_size,
            weight: 500,
            color: p.text,
        },
        (x, top),
        MarkedText {
            text: &title,
            marked: positions,
        },
        clip,
    );
    let detail = ellipsize(frame, &detail, sub_size, width);
    super::super::label(frame, app, sub_size, (x, bottom), &detail, sub_color, clip);
}

//! 浮在编辑区上的条和卡片：查找条、跳转条、快速打开卡片和右上角的提示条。
//!
//! 各元素的几何由 `crate::layout` 计算；本模块按当前状态绘制，并把可点击的按钮记入
//! `App` 上对应的 `*_hits` 表，点击处理在 `app` 各模块中。

use plinth_core::Lines;
use plinth_i18n::t;

use super::*;
use crate::app::{
    ConflictAction, DeletedAction, Focus, NoticeAction, NoticeGhost, NoticeKind, PICKER_ICON_X,
    PICKER_ROW, PICKER_TEXT_X, PickerFilter, PickerPart, Recent, UnifiedHit,
};
use crate::icons::Direction;
use crate::layout::{PickerParts, SearchButton};
use crate::ui;

mod picker_rows;
use picker_rows::*;

/// 绘制查找条（⌘F、⌥⌘F）：浮在编辑区右上角，内含查找输入框，展开后含替换输入框。
pub(super) fn draw_search(app: &mut App, frame: &mut Frame<'_>) {
    // 绘制时需要更新输入框中记录的几何信息：先将输入框从 `app` 中取出，绘制后放回。
    let mut find = std::mem::take(&mut app.bars.find.input);
    let mut replace = std::mem::take(&mut app.bars.find.replace_input);
    let caret = draw_search_bar(app, frame, &mut find, &mut replace);
    app.bars.find.input = find;
    app.bars.find.replace_input = replace;

    if caret.is_some() {
        app.ime.cursor = caret;
    }
}

/// 绘制查找条的内容，返回有焦点的输入框的光标矩形（供输入法候选框定位）。
///
/// 第一行：左侧是展开替换的箭头和查找输入框，输入框右端是匹配计数；右侧是区分大小写、全字匹配、
/// 正则三个开关，竖线之后是上一个、下一个、关闭，以及「只显示匹配的行」开关。
/// 展开后第二行是替换输入框和两个替换按钮。
fn draw_search_bar(
    app: &App,
    frame: &mut Frame<'_>,
    find: &mut TextField,
    replace: &mut TextField,
) -> Option<Rect> {
    let p = &app.palette;
    let bar = app.layout.search;
    let parts = SearchParts::new(bar);
    let search = &app.bars.search;
    let hovered = |button| app.pointer.hover == Hover::Search(button);
    let expanded = parts.replace_field.w > 0.0;
    let can_replace = app.can_replace();
    draw_card(frame, p, bar, RADIUS_BAR, p.popup_bg);

    draw_button(
        frame,
        p,
        parts.expand,
        bar,
        can_replace && hovered(SearchButton::Expand),
        false,
    );
    let direction = if expanded {
        Direction::Down
    } else {
        Direction::Right
    };
    icons::chevron(
        frame,
        center(parts.expand),
        8.0,
        direction,
        if can_replace {
            p.text_muted
        } else {
            p.text_dim
        },
        bar,
    );

    let status = search.status();
    let query = status.query;
    let matches = status.matches;
    // 截断了，或有行因正则回溯过多而放弃查找：计数是下限。
    let incomplete = status.incomplete;
    let total = if incomplete {
        format!("{matches}+")
    } else {
        matches.to_string()
    };
    let searching = status.searching;
    let count = match (matches, status.current) {
        (0, _) if query.is_empty() => String::new(),
        _ if status.error.is_some() => t!("workspace-find-regex-invalid").to_owned(),
        (0, _) if searching => t!("workspace-find-searching").to_owned(),
        (0, _) => t!("workspace-find-no-results").to_owned(),
        (_, Some(i)) => format!("{}/{total}{}", i + 1, if searching { "…" } else { "" }),
        (_, None) => {
            let more = if incomplete { "+" } else { "" };
            let count = t!("workspace-find-count", count = matches, more = more);
            format!("{count}{}", if searching { "…" } else { "" })
        }
    };
    let failed = status.error.is_some() || (!query.is_empty() && matches == 0 && !searching);
    let count_color = if failed { p.error } else { p.text_dim };

    // 匹配计数靠查找区域右端，查找输入框使用剩余的宽度。
    let field = parts.field;
    let count_x = field.right() - frame.measure(FontKind::Ui, app.fonts.ui_small, &count);
    ui_text_small(frame, app, count_x, field, &count, count_color, field);

    let text_right = if count.is_empty() {
        field.right()
    } else {
        count_x - 10.0
    };
    let text_area = Rect::new(field.x, field.y, (text_right - field.x).max(0.0), field.h);
    let focused = app.focus == Focus::Search;
    let mut caret = draw_bar_field(
        app,
        frame,
        text_area,
        find,
        t!("workspace-find-placeholder"),
        focused,
    );

    let toggles = [
        (
            parts.case_toggle,
            status.options.case_sensitive,
            hovered(SearchButton::Case),
        ),
        (
            parts.word_toggle,
            status.options.whole_word,
            hovered(SearchButton::Word),
        ),
        (
            parts.regex_toggle,
            status.options.regex,
            hovered(SearchButton::Regex),
        ),
    ];
    fields::draw_search_options(app, frame, toggles, bar);

    frame.rect(parts.divider, p.popup_border);

    // 没有结果时，上一个、下一个、替换按钮都置灰，悬停也不响应。
    let can_step = matches > 0;
    let step = if can_step { p.text_muted } else { p.text_dim };
    for button in [SearchButton::Prev, SearchButton::Next] {
        let rect = parts.rect(button);
        draw_button(frame, p, rect, bar, can_step && hovered(button), false);
    }
    // 「只显示匹配的行」开关：开启时与三个选项开关一样铺强调色底色。差异标签里用不了（两侧
    // 按改动对齐），预览上也用不了（没有「行」），置灰。
    let on = app.bars.find.filter_lines;
    let filter_usable = app.editor.active().is_none_or(|d| d.diff.is_none())
        && !app.markdown_focused()
        && !app.markdown_live();
    draw_toggle(
        frame,
        p,
        parts.filter,
        bar,
        filter_usable && hovered(SearchButton::Filter),
        on,
    );
    let filter_color = match (filter_usable, on) {
        (false, _) => p.text_dim,
        (true, true) => p.accent,
        (true, false) => p.text_muted,
    };
    icons::filter(frame, center(parts.filter), filter_color, bar);
    draw_button(
        frame,
        p,
        parts.close,
        bar,
        hovered(SearchButton::Close),
        false,
    );
    icons::chevron(frame, center(parts.prev), 8.0, Direction::Up, step, bar);
    icons::chevron(frame, center(parts.next), 8.0, Direction::Down, step, bar);
    icons::close(frame, center(parts.close), 7.0, p.text_muted, bar);

    if !expanded {
        return caret;
    }

    let line = Rect::new(
        field.x,
        bar.y + BAR_HEIGHT,
        parts.close.right() - field.x,
        1.0,
    );
    frame.rect(line, p.popup_border);

    let focused = app.focus == Focus::Replace;
    let area = parts.replace_field;
    let placeholder = t!("workspace-find-replace-placeholder");
    let replace_caret = draw_bar_field(app, frame, area, replace, placeholder, focused);
    caret = caret.or(replace_caret);

    // 「替换」「全部替换」是图标按钮，位于「下一个」「关闭」的正下方；没有结果时置灰。
    for button in [SearchButton::ReplaceOne, SearchButton::ReplaceAll] {
        let rect = parts.rect(button);
        draw_button(frame, p, rect, bar, can_step && hovered(button), false);

        if button == SearchButton::ReplaceOne {
            icons::replace_one(frame, center(rect), step, bar);
        } else {
            icons::replace_all(frame, center(rect), step, bar);
        }
    }

    caret
}

/// 绘制跳转条（⌃G）：样式与查找条相同，浮在编辑区顶部居中，右端显示总行数。
pub(super) fn draw_goto(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut field) = app.bars.goto_input.take() else {
        return;
    };

    let caret = {
        let app = &*app;
        let p = &app.palette;
        let bar = app.prompt_bar();

        // 跳转到行、储藏说明，或者输入新标签的名字。
        let (title, placeholder, hint) = match &app.bars.prompt_kind {
            crate::app::PromptKind::GoTo => {
                let total = app.editor.active().map_or(0, |d| d.text().line_count());
                (
                    t!("workspace-goto-title"),
                    t!("workspace-goto-placeholder"),
                    t!("workspace-goto-total", count = total),
                )
            }
        };
        // 右侧的说明最多占一半宽度，保证输入框留有空间。
        let (size, max) = (app.fonts.ui_small, bar.w / 2.0);
        let hint = super::ellipsize(frame, &hint, size, max).into_owned();
        let focused = app.focus == Focus::Prompt;
        let mut caret = None;
        let field_slot: ui::Node<'_, ()> = ui::custom_measured(
            |_, _, _| (0.0, bar.h),
            |frame, area, _| {
                caret = draw_bar_field(app, frame, area, &mut field, placeholder, focused);
            },
        )
        .flex_1()
        .h_full();
        let mut row = ui::hstack()
            .w(bar.w)
            .h(bar.h)
            .px(14.0)
            .gap(10.0)
            .items_center()
            .bg(p.popup_bg)
            .rounded(RADIUS_BAR)
            .card_frame(p.card_frame())
            .child(
                ui::text(title)
                    .text_size(app.fonts.ui)
                    .color(p.text_muted)
                    .flex_shrink(0.0),
            )
            .child(field_slot);
        if !hint.is_empty() {
            row = row.child(
                ui::text(hint)
                    .text_size(app.fonts.ui_small)
                    .color(p.text_dim)
                    .flex_shrink(0.0),
            );
        }
        let basis = ui::text_basis(app.fonts.ui, app.metrics.ui);
        ui::render(frame, basis, bar, row);
        caret
    };

    app.bars.goto_input = Some(field);

    if caret.is_some() {
        app.ime.cursor = caret;
    }
}

/// 绘制面板中第 `i` 条结果所在行 `row` 的底色：选中的那一行铺选中色，鼠标悬停的那一行铺
/// 悬停色。
fn draw_pick_row(app: &App, frame: &mut Frame<'_>, row: Rect, i: usize, clip: Rect) {
    if i == app.overlays.picker.selected {
        return;
    }
    if app.pointer.hover == Hover::PickerRow(i) {
        frame.rect_clipped(row.inset(6.0, 1.0), app.palette.hover, RADIUS_ROW, clip);
    }
}

fn draw_picker_selected_pill(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let picker = &app.overlays.picker;
    if picker.hits.is_empty() || picker.selected >= picker.hits.len() {
        return;
    }
    let special_mode = picker.folders
        || picker.local_history
        || picker.templates
        || picker.languages
        || picker.themes
        || app.picker_lists_commands()
        || app.picker_lists_symbols();
    if !special_mode
        && picker.unified.is_empty()
        && (app.editor.root().is_none() || app.picker_indexing())
    {
        return;
    }

    let mode_key: u64 = if picker.folders {
        1
    } else if picker.local_history {
        2
    } else if picker.templates {
        3
    } else if picker.languages {
        4
    } else if picker.themes {
        5
    } else if app.picker_lists_commands() {
        6
    } else if app.picker_lists_symbols() {
        7
    } else if app.picker_lists_headings() {
        8
    } else {
        9 + picker.filter as u64
    };
    let scroll = drawn_scroll(picker.scroll);
    let target = parts.row(picker.selected, scroll).inset(6.0, 1.0);
    let mut pill = app.motion.picker_pill.get();
    let (y, h) = pill.step(mode_key, target.y, target.h, app.animations_on());
    app.motion.picker_pill.set(pill);
    frame.rect_clipped(
        Rect::new(target.x, y, target.w, h),
        app.palette.selected_inactive,
        RADIUS_ROW,
        parts.list,
    );
}

/// 绘制快速打开卡片（⌘P）：上方是输入框，下方是结果列表，整体是一张带阴影的圆角卡片。
///
/// 文件列表中每条是「文件名 + 淡色的所在目录」，选中项底色高亮，输入框右端显示文件总数。
/// 输入框以 `>` 开头时是命令面板（⇧⌘P），每条是「命令 + 淡色的英文名」，右侧是快捷键；
/// 以 `@` 开头时列出当前文档的符号。列出最近的目录（⌃R）时，每条是「目录名 + 淡色的上级
/// 目录」，输入框右端是在新窗口打开的按键。
///
/// 文件索引尚未建好时，列表区显示「正在索引文件…」。
pub(super) fn draw_picker(app: &mut App, frame: &mut Frame<'_>) {
    if app.overlays.picker.property.is_some() {
        super::note_property::draw(app, frame);
        return;
    }
    if app.overlays.picker.notebook.is_some() {
        super::workspace::note_search::draw(app, frame);
        return;
    }
    let rect = app.layout.picker;
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }

    if app.overlays.picker.places.is_some() {
        if let Some(caret) = super::editor::places::draw_live(app, frame, rect) {
            app.ime.cursor = Some(caret);
        }
        return;
    }

    let parts = PickerParts::new(rect);
    let (bar, list) = (parts.bar, parts.list);

    let (hint_x, filter_hits) = {
        let app_mut = &mut *app;
        let p = &app_mut.palette;

        draw_card(frame, p, rect, RADIUS_BAR, p.popup_bg);

        // 输入框一行：左侧是放大镜，中间是输入区，右侧显示条目总数。放大镜与下方各行的文件
        // 图标处于同一条竖直轴线上。
        let x = bar.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0;
        let cy = bar.y + bar.h / 2.0;
        icons::magnifier(frame, (x, cy), p.text_dim, bar);

        let total = if app_mut.overlays.picker.folders {
            t!("workspace-picker-folders-new-window").to_owned()
        } else if app_mut.overlays.picker.local_history {
            t!(
                "workspace-local-history-count",
                count = app_mut.overlays.picker.hits.len()
            )
        } else if app_mut.overlays.picker.templates {
            t!(
                "workspace-template-picker-count",
                count = app_mut.overlays.picker.hits.len()
            )
        } else if app_mut.overlays.picker.languages {
            let count = plinth_syntax::languages().len();
            t!("workspace-picker-languages", count = count)
        } else if app_mut.overlays.picker.themes {
            t!(
                "workspace-picker-themes",
                count = app_mut.overlays.picker.hits.len()
            )
        } else if app_mut.picker_lists_commands() {
            t!(
                "workspace-picker-commands",
                count = app_mut.overlays.picker.hits.len()
            )
        } else if app_mut.picker_lists_symbols() {
            t!(
                "workspace-picker-symbols",
                count = app_mut.overlays.picker.hits.len()
            )
        } else if app_mut.picker_lists_headings() {
            t!(
                "workspace-picker-headings",
                count = app_mut.overlays.picker.heading_hits.len()
            )
        } else if app_mut.overlays.picker.filter == PickerFilter::Folders {
            t!(
                "workspace-picker-folder-count",
                count = app_mut.overlays.picker.folder_hits.len()
            )
        } else if !app_mut.overlays.picker.unified.is_empty()
            && (!app_mut.overlays.picker.input.text().trim().is_empty()
                || app_mut.editor.root().is_none())
        {
            t!(
                "workspace-picker-unified-results",
                count = app_mut.overlays.picker.unified.len()
            )
        } else {
            // 有查询时写成「命中数 / 总数」，否则只显示总数，无法看出筛选后的数量。
            let total = app_mut.overlays.picker.index.len();
            match app_mut.overlays.picker.index.matches() {
                Some(n) => t!("workspace-picker-files-matched", matched = n, total = total),
                None => t!("workspace-picker-files", count = total),
            }
        };
        let hint_w = frame.measure(FontKind::Ui, app_mut.fonts.ui_small, &total);
        let hint_x = bar.right() - 14.0 - hint_w;
        ui_text_small(frame, app_mut, hint_x, bar, &total, p.text_dim, bar);

        (hint_x, Vec::new())
    };
    app.hits.picker_parts = filter_hits;

    // 输入文本与下方各行的名称从同一个 x 位置开始，右端不伸到输入框右端的文字下面。
    let text_x = bar.x + PICKER_TEXT_X;
    let text_w = (hint_x - 12.0 - text_x).min(bar.w - PICKER_TEXT_X - 100.0);
    let text_area = Rect::new(text_x, bar.y, text_w.max(0.0), bar.h);

    let placeholder = if app.overlays.picker.folders {
        t!("workspace-picker-folders-placeholder")
    } else if app.overlays.picker.local_history {
        t!("workspace-local-history-placeholder")
    } else if app.overlays.picker.templates {
        t!("workspace-template-picker-placeholder")
    } else if app.overlays.picker.languages {
        t!("workspace-picker-languages-placeholder")
    } else if app.overlays.picker.themes {
        t!("workspace-picker-themes-placeholder")
    } else {
        t!("workspace-picker-placeholder")
    };
    let caret = {
        let app_mut = &mut *app;
        let focused = app_mut.focus == Focus::Picker;
        let mut field = std::mem::take(&mut app_mut.overlays.picker.input);
        let caret = draw_bar_field(app_mut, frame, text_area, &mut field, placeholder, focused);
        app_mut.overlays.picker.input = field;
        caret
    };

    if caret.is_some() {
        app.ime.cursor = caret;
    }

    if rect.h <= BAR_HEIGHT {
        return;
    }

    let p = &app.palette;
    frame.rect_clipped(
        Rect::new(bar.x + 1.0, bar.bottom(), bar.w - 2.0, 1.0),
        p.border,
        0.0,
        rect,
    );
    draw_picker_selected_pill(app, frame, &parts);

    if app.overlays.picker.folders {
        app.hits.picker_parts = draw_folder_rows(app, frame, &parts);
        return;
    }
    if app.overlays.picker.local_history {
        draw_local_history_rows(app, frame, &parts);
        return;
    }
    if app.overlays.picker.templates {
        draw_template_rows(app, frame, &parts);
        return;
    }
    if app.overlays.picker.languages {
        draw_language_rows(app, frame, &parts);
        return;
    }
    if app.overlays.picker.themes {
        draw_theme_rows(app, frame, &parts);
        return;
    }
    if app.picker_lists_commands() {
        draw_palette_rows(app, frame, &parts);
        return;
    }
    if app.picker_lists_symbols() {
        draw_symbol_rows(app, frame, &parts);
        return;
    }
    if !app.overlays.picker.unified.is_empty() {
        draw_unified_rows(app, frame, &parts);
        return;
    }
    if app.editor.root().is_none() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let message = t!("workspace-picker-no-folder");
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
    if app.picker_indexing() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            t!("workspace-picker-indexing"),
            p.text_dim,
            list,
        );
        return;
    }

    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let goto = app
            .overlays
            .picker
            .goto
            .as_deref()
            .map(|g| match g.split_once(':') {
                Some((line, col)) => t!(
                    "workspace-picker-goto-line-column",
                    line = line,
                    column = col
                ),
                None => t!("workspace-picker-goto-line", line = g),
            });
        let message = match goto {
            Some(goto) if app.editor.active.is_some() => goto,
            _ if app.overlays.picker.index.is_empty() => {
                t!("workspace-picker-folder-empty").to_owned()
            }
            _ => t!("workspace-picker-no-matching-files").to_owned(),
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

    if app.picker_lists_headings() {
        for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
            let index = app.overlays.picker.hits[i];
            let Some(hit) = app.overlays.picker.heading_hits.get(index) else {
                continue;
            };
            let row = parts.row(i, scroll);
            let clip = row.intersect(list);
            draw_pick_row(app, frame, row, i, clip);

            let badge = format!("H{}", hit.level.clamp(1, 6));
            ui_text_small(
                frame,
                app,
                row.x + PICKER_ICON_X,
                row,
                &badge,
                p.accent,
                clip,
            );

            let right = row.right() - 12.0;
            let room = (right - row.x - PICKER_TEXT_X - 8.0).max(0.0);
            let title = ellipsize(frame, &hit.heading, app.fonts.ui, room * 0.65);
            let x = ui_text(frame, app, row.x + PICKER_TEXT_X, row, &title, p.text, clip);
            let rel_room = (right - x - 8.0).max(0.0);
            if rel_room > 20.0 {
                let rel = ellipsize(frame, &hit.relative, app.fonts.ui_small, rel_room);
                ui_text_small(frame, app, x + 8.0, row, &rel, p.text_muted, clip);
            }
        }
        if let Some((track, content)) = app.picker_scrollbar() {
            super::draw_scrollbar(
                app,
                frame,
                crate::app::ScrollArea::Picker,
                0,
                track,
                app.overlays.picker.scroll,
                content,
            );
        }
        return;
    }

    if app.overlays.picker.filter == PickerFilter::Folders {
        for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
            let index = app.overlays.picker.hits[i];
            let Some((_, rel)) = app.overlays.picker.folder_hits.get(index) else {
                continue;
            };
            let row = parts.row(i, scroll);
            let clip = row.intersect(list);
            draw_pick_row(app, frame, row, i, clip);
            let cy = icon_center_y(app, row, app.fonts.ui);
            let icon_x = row.x + PICKER_ICON_X + (icons::FILE_WIDTH - icons::FOLDER_WIDTH) / 2.0;
            icons::folder(frame, (icon_x, cy - 6.0), false, p.folder, clip);
            let room = (row.right() - 12.0 - row.x - PICKER_TEXT_X).max(0.0);
            let shown = ellipsize(frame, rel, app.fonts.ui, room);
            ui_text(frame, app, row.x + PICKER_TEXT_X, row, &shown, p.text, clip);
        }
        if let Some((track, content)) = app.picker_scrollbar() {
            super::draw_scrollbar(
                app,
                frame,
                crate::app::ScrollArea::Picker,
                0,
                track,
                app.overlays.picker.scroll,
                content,
            );
        }
        return;
    }

    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let index = app.overlays.picker.hits[i];
        let row = parts.row(i, scroll);
        // 滚动时列表上下两端的行只露出一部分，绘制时裁剪到列表区域内。
        let clip = row.intersect(list);

        let Some(file) = app.overlays.picker.index.file(index) else {
            continue;
        };

        draw_pick_row(app, frame, row, i, clip);

        let (dir, name) = match file.path.rsplit_once('/') {
            Some((dir, name)) => (dir, name),
            None => ("", file.path),
        };

        let cy = icon_center_y(app, row, app.fonts.ui);
        draw_file_icon(frame, p, (row.x + PICKER_ICON_X, cy), name, clip);

        // 查询命中的字用强调色标出，文件名和目录名分别标注。
        let matched = app.picker_matched(i);
        let dir_len = file.path.chars().count() - name.chars().count();
        let in_name: Vec<usize> = matched
            .iter()
            .filter_map(|&c| c.checked_sub(dir_len))
            .collect();
        let at = (row.x + PICKER_TEXT_X, row);
        let x = marked_label(frame, app, app.fonts.ui, at, name, &in_name, p.text, clip);

        // 在「最近打开」分组的第一行右侧显示「最近打开」标注。
        let mut right = row.right() - 12.0;
        if i == 0 && app.overlays.picker.recent > 0 {
            let label = t!("workspace-picker-recently-opened");
            right -= frame.measure(FontKind::Ui, app.fonts.ui_small, label);
            ui_text_small(frame, app, right, row, label, p.text_dim, clip);
            right -= 12.0;
        }

        if !dir.is_empty() {
            let room = (right - x - 8.0).max(0.0);
            if room > 20.0 {
                let shown = ellipsize(frame, dir, app.fonts.ui_small, room);
                // 从中间截短了的目录下标对不上，不标。
                let in_dir: Vec<usize> = if shown.len() == dir.len() {
                    matched.iter().copied().filter(|&c| c < dir_len).collect()
                } else {
                    Vec::new()
                };
                let at = (x + 8.0, row);
                let size = app.fonts.ui_small;
                marked_label(frame, app, size, at, &shown, &in_dir, p.text_muted, clip);
            }
        }
    }
    if let Some((track, content)) = app.picker_scrollbar() {
        let scroll = app.overlays.picker.scroll;
        super::draw_scrollbar(
            app,
            frame,
            crate::app::ScrollArea::Picker,
            0,
            track,
            scroll,
            content,
        );
    }
}

/// 绘制命令面板的结果列表：命令名，其后是淡色的英文名，右侧是快捷键；最近执行过的命令
/// 分组的第一行标注「最近使用」。
fn draw_palette_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    if app.overlays.picker.hits.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        ui_text(
            frame,
            app,
            list.x + PICKER_TEXT_X,
            row,
            t!("workspace-picker-no-matching-commands"),
            p.text_dim,
            list,
        );
        return;
    }

    let scroll = drawn_scroll(app.overlays.picker.scroll);
    let builtin_len = crate::app::palette().len();
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let hit = app.overlays.picker.hits[i];
        let Some(&action) = crate::app::palette().get(hit) else {
            let Some(tpl) = app
                .extensions
                .templates
                .get(hit.saturating_sub(builtin_len))
            else {
                continue;
            };
            let row = parts.row(i, scroll);
            let clip = row.intersect(list);
            draw_pick_row(app, frame, row, i, clip);
            let marked = app.palette_matched(&tpl.title);
            let at = (row.x + PICKER_TEXT_X, row);
            let x = marked_label(
                frame,
                app,
                app.fonts.ui,
                at,
                &tpl.title,
                &marked,
                p.text,
                clip,
            );
            let sub = t!("palette-template-label", id = tpl.extension_id.as_str());
            let room = (row.right() - 14.0 - x - 8.0).max(0.0);
            if room > 20.0 {
                let sub = ellipsize(frame, &sub, app.fonts.ui_small, room);
                ui_text_small(frame, app, x + 8.0, row, &sub, p.text_muted, clip);
            }
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        let mut right = row.right() - 14.0;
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
            right -= 12.0;
        }
        if i == 0 && app.overlays.picker.recent > 0 {
            let label = t!("workspace-picker-recently-used");
            right -= frame.measure(FontKind::Ui, app.fonts.ui_small, label);
            ui_text_small(frame, app, right, row, label, p.text_dim, clip);
            right -= 16.0;
        }

        // 查询命中的字用强调色标出来：中文名、英文名谁命中标谁。
        let title = action.title();
        let marked = app.palette_matched(title);
        let at = (row.x + PICKER_TEXT_X, row);
        let x = marked_label(frame, app, app.fonts.ui, at, title, &marked, p.text, clip);
        let room = (right - x - 8.0).max(0.0);
        if room > 20.0 {
            let english = ellipsize(frame, action.english(), app.fonts.ui_small, room);
            let marked = if english.len() == action.english().len() {
                app.palette_matched(&english)
            } else {
                Vec::new()
            };
            let (at, size) = ((x + 8.0, row), app.fonts.ui_small);
            marked_label(frame, app, size, at, &english, &marked, p.text_muted, clip);
        }
    }
}

fn draw_picker_badge(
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

fn draw_picker_keycap(
    frame: &mut Frame<'_>,
    app: &App,
    right: f32,
    row: Rect,
    shortcut: &str,
    clip: Rect,
) -> f32 {
    let p = &app.palette;
    draw_picker_badge(
        frame,
        app,
        right,
        row,
        shortcut,
        (p.text_muted, p.hover),
        clip,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnifiedGroup {
    Recent,
    File,
    Command,
    Setting,
}

impl UnifiedGroup {
    fn of(hit: UnifiedHit) -> Self {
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
fn draw_unified_rows(app: &mut App, frame: &mut Frame<'_>, parts: &PickerParts) {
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

        match hit {
            UnifiedHit::RecentFile(index) | UnifiedHit::File(index) => {
                let Some(file) = app.overlays.picker.index.file(index) else {
                    continue;
                };
                let (dir, name) = match file.path.rsplit_once('/') {
                    Some((dir, name)) => (dir, name),
                    None => ("", file.path),
                };
                draw_file_icon(frame, p, (row.x + PICKER_ICON_X, cy), name, clip);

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
            }
            UnifiedHit::Command(action) => {
                icons::lucide(
                    frame,
                    icons::LucideIcon::Command,
                    (row.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0, cy),
                    13.0,
                    p.text_muted,
                    clip,
                );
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
                    continue;
                };
                icons::lucide(
                    frame,
                    icons::LucideIcon::FilePlus,
                    (row.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0, cy),
                    13.0,
                    p.text_muted,
                    clip,
                );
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
                icons::lucide(
                    frame,
                    icons::LucideIcon::Settings,
                    (row.x + PICKER_ICON_X + icons::FILE_WIDTH / 2.0, cy),
                    13.0,
                    p.accent,
                    clip,
                );
                if setting.control() == crate::layout::SettingControl::Switch {
                    let on = app.switch_on(setting);
                    let (badge, fg, bg) = if on {
                        (
                            t!("workspace-picker-setting-on"),
                            p.accent,
                            p.accent.alpha(0.14),
                        )
                    } else {
                        (t!("workspace-picker-setting-off"), p.text_dim, p.hover)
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
        }
    }
    if let Some((track, content)) = app.picker_scrollbar() {
        super::draw_scrollbar(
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

/// 绘制当前文档的符号列表：名称，其后是淡色的上级符号（所属的类型或标题），右侧是淡色的符号种类。
fn draw_symbol_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    let empty = match &app.overlays.picker.symbols {
        None => Some(t!("workspace-no-open-file")),
        Some(s) if s.too_large => Some(t!("workspace-picker-symbols-too-large")),
        Some(s) if s.items.is_empty() => Some(t!("workspace-picker-no-symbols")),
        Some(_) if app.overlays.picker.hits.is_empty() => {
            Some(t!("workspace-picker-no-matching-symbols"))
        }
        Some(_) => None,
    };
    if let Some(message) = empty {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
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
    let Some(symbols) = app.overlays.picker.symbols.as_ref() else {
        return;
    };

    let scroll = drawn_scroll(app.overlays.picker.scroll);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let Some(symbol) = symbols.items.get(app.overlays.picker.hits[i]) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_pick_row(app, frame, row, i, clip);

        let label = symbol.kind.label();
        let right = row.right() - 14.0 - frame.measure(FontKind::Ui, app.fonts.ui_small, label);
        ui_text_small(frame, app, right, row, label, p.text_dim, clip);

        let room = (right - row.x - PICKER_TEXT_X - 16.0).max(0.0);
        let name = ellipsize(frame, &symbol.name, app.fonts.ui, room);
        let x = ui_text(frame, app, row.x + PICKER_TEXT_X, row, &name, p.text, clip);
        let room = (right - x - 8.0 - 16.0).max(0.0);
        if let Some(container) = &symbol.container
            && room > 20.0
        {
            let container = ellipsize(frame, container, app.fonts.ui_small, room);
            ui_text_small(frame, app, x + 8.0, row, &container, p.text_dim, clip);
        }
    }
}

/// 绘制最近打开的目录和文件：图标、名字，其后是淡色的上级目录；选中或悬停的那一行右端有
/// 「✕」，点击后从最近列表中移除这一项。返回画出的「✕」，点击和悬停按它们判断。
fn draw_folder_rows(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &PickerParts,
) -> Vec<(Rect, PickerPart)> {
    let p = &app.palette;
    let list = parts.list;
    if app.overlays.picker.hits.is_empty() {
        let root = app.editor.root();
        let other = app.state.recent.iter().any(|f| Some(f.as_path()) != root);
        let message = if other || !app.state.recent_files.is_empty() {
            t!("workspace-picker-no-matching-folders")
        } else {
            t!("workspace-picker-no-recent-folders")
        };
        let row = Rect::new(list.x, list.y, list.w, list.h.min(PICKER_ROW));
        let x = list.x + PICKER_TEXT_X;
        ui_text(frame, app, x, row, message, p.text_dim, list);
        return Vec::new();
    }

    let mut hits = Vec::new();
    let scroll = drawn_scroll(app.overlays.picker.scroll);
    let parents = crate::app::parents(&app.state.recent);
    let file_parents = crate::app::parents(&app.state.recent_files);
    for i in parts.visible(scroll, app.overlays.picker.hits.len()) {
        let index = app.overlays.picker.hits[i];
        let entry = app.recent_entry(index);
        let parent = match entry {
            Some(Recent::Folder(_)) => parents.get(index),
            _ => file_parents.get(index - app.state.recent.len()),
        };
        let (Some(entry), Some(parent)) = (entry, parent) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        let forget = PickerPart::ForgetFolder(i);
        let selected = i == app.overlays.picker.selected;
        let hovered = matches!(app.pointer.hover,
            Hover::PickerRow(r) | Hover::PickerPart(PickerPart::ForgetFolder(r)) if r == i);
        draw_pick_row(app, frame, row, i, clip);
        if !selected && app.pointer.hover == Hover::PickerPart(forget) {
            frame.rect_clipped(row.inset(6.0, 1.0), p.hover, RADIUS_ROW, clip);
        }

        // 目录图标与文件列表的文件图标、输入框的放大镜在同一条竖直轴线上。
        let cy = icon_center_y(app, row, app.fonts.ui);
        let x = row.x + PICKER_ICON_X + (icons::FILE_WIDTH - icons::FOLDER_WIDTH) / 2.0;
        let name = match entry {
            Recent::Folder(folder) => {
                if app.recent_group(folder).is_some() {
                    icons::folders(frame, (x, cy - 6.0), p.folder, clip);
                } else {
                    icons::folder(frame, (x, cy - 6.0), false, p.folder, clip);
                }
                app.recent_title(folder)
            }
            Recent::File(file) => {
                let name = plinth_editor::display_name(file).into_owned();
                draw_file_icon(frame, p, (row.x + PICKER_ICON_X, cy), &name, clip);
                name
            }
        };

        // 「✕」只在选中或悬停时显示，但位置始终预留，名称和上级目录不会因它出现而移动。
        let close = Rect::new(
            row.right() - 8.0 - BUTTON_SMALL,
            row.y + 2.0,
            BUTTON_SMALL,
            row.h - 4.0,
        );
        if selected || hovered {
            let over = app.pointer.hover == Hover::PickerPart(forget);
            draw_button(frame, p, close, clip, over, false);
            icons::close(frame, center(close), 6.5, p.text_muted, clip);
            hits.push((close, forget));
        }

        // 查询命中的字用强调色标出；截短了的文字下标对不上，不标。上级目录放不下时截短，同名
        // 目录保留区分彼此的部分（见 `fit_parent`）。
        let (in_name, in_parent) = app.folder_matched(i);
        let room = (close.x - 8.0 - (row.x + PICKER_TEXT_X)).max(0.0);
        let shown = ellipsize(frame, &name, app.fonts.ui, room);
        let marks = if shown.len() == name.len() {
            in_name
        } else {
            Vec::new()
        };
        let at = (row.x + PICKER_TEXT_X, row);
        let x = marked_label(frame, app, app.fonts.ui, at, &shown, &marks, p.text, clip);
        let room = close.x - 8.0 - (x + 8.0);
        if !parent.text.is_empty() && room > 20.0 {
            let shown = fit_parent(frame, parent, app.fonts.ui_small, room);
            let marks = if shown == parent.text {
                in_parent
            } else {
                Vec::new()
            };
            let (at, size) = ((x + 8.0, row), app.fonts.ui_small);
            marked_label(frame, app, size, at, &shown, &marks, p.text_muted, clip);
        }
    }
    hits
}

/// 提示条与所在区域（[`App::overlay_area`]）右上角之间的距离（逻辑像素），上边和右边相同。
const NOTICE_MARGIN: f32 = 8.0;
/// 提示条、冲突卡片左侧图标的中心离卡片左边的距离（逻辑像素）。
const NOTICE_ICON_X: f32 = 16.0;
/// 提示条、冲突卡片中文字离卡片左边的距离（逻辑像素）。
pub(crate) const NOTICE_TEXT_X: f32 = 30.0;
/// 提示条出现时滑动的距离（逻辑像素）：从角上往下滑出来。
const NOTICE_SLIDE: f32 = 6.0;

/// 绘制右上角的提示条（出错、冲突、未保存等需要注意的消息），出现时从角上滑出并淡入；
/// 返回提示条和按钮的矩形，没有按钮时后者为 `None`。
pub(super) fn draw_live_notice(
    app: &App,
    frame: &mut Frame<'_>,
    message: &str,
) -> (Rect, Option<Rect>) {
    let label = app.notice.action.as_ref().map(NoticeAction::label);
    let busy = (app.notice.action.as_ref()).is_some_and(NoticeAction::in_progress);
    let mark = if busy { None } else { Some(app.notice.kind) };
    let (opacity, away) = app.notice.entering.map_or((1.0, 0.0), |clock| {
        let t = clock.linear();
        if app.notice.reentering {
            // 先迅速淡出、轻微上收并短暂留白，再全新滑入，避免连续操作时画面生硬跳变。
            if t < 0.30 {
                let p = t / 0.30;
                (1.0 - p * p, 0.4 * p)
            } else if t < 0.45 {
                (0.0, 1.0)
            } else {
                let u = (t - 0.45) / 0.55;
                (1.0 - (1.0 - u).powi(2), (1.0 - u).powi(3))
            }
        } else {
            (1.0 - (1.0 - t).powi(2), (1.0 - t).powi(3))
        }
    });
    frame.with_opacity(opacity, |frame| {
        draw_notice(app, frame, message, label, mark, -NOTICE_SLIDE * away)
    })
}

/// 绘制当前文档的冲突卡片：靠在右上角，左边是提醒图标和一句「已被其他程序修改」的说明，
/// 右边依次是「比较」「使用磁盘版本」「保留当前修改」。
///
/// 返回卡片和各按钮的矩形；当前文档没有冲突时不绘制，返回 `None`。卡片一直显示到用户选择
/// 为止，不会自动消失。名字太长时从中间截短。
pub(super) fn draw_conflict(
    app: &App,
    frame: &mut Frame<'_>,
) -> Option<(Rect, Vec<(Rect, ConflictAction)>)> {
    let name = app.active_conflict()?;
    let p = &app.palette;
    let area = app.overlay_area();
    let font = app.fonts.ui;

    let labels: Vec<f32> = ConflictAction::ALL
        .iter()
        .map(|a| frame.measure(FontKind::Ui, font, a.label()) + 16.0)
        .collect();
    let buttons_w: f32 = labels.iter().sum::<f32>() + BUTTON_GAP * (labels.len() - 1) as f32;
    let fixed = frame.measure(
        FontKind::Ui,
        font,
        &t!("workspace-conflict-modified", name = ""),
    );
    // 文字与按钮之间留 16，按钮右边留 8。
    let room =
        (area.w - 2.0 * NOTICE_MARGIN - 20.0 - NOTICE_TEXT_X - 16.0 - buttons_w - 8.0 - fixed)
            .max(24.0);
    let name = ellipsize(frame, &name, font, room).into_owned();
    let message = t!("workspace-conflict-modified", name = name);
    let text_w = frame.measure(FontKind::Ui, font, &message);
    let width = NOTICE_TEXT_X + text_w + 16.0 + buttons_w + 8.0;
    let top = app.overlay_top() + NOTICE_MARGIN;
    let card = Rect::new(area.right() - NOTICE_MARGIN - width, top, width, 36.0);
    let icon_cy = text_icon_center_y(app, card, font, &message);
    let basis = ui::text_basis(app.fonts.ui, app.metrics.ui);

    let button_nodes = ConflictAction::ALL.iter().map(|&action| {
        let hovered = app.pointer.hover == Hover::ConflictButton(action);
        let mut button = ui::hstack()
            .h(BUTTON_SMALL)
            .px(8.0)
            .items_center()
            .rounded(RADIUS_ROW)
            .hit(action)
            .child(
                ui::text(action.label())
                    .text_size(font)
                    .color(p.accent)
                    .flex_shrink(0.0),
            );
        if hovered {
            button = button.bg(p.hover);
        }
        button
    });

    let tree = ui::hstack()
        .w(card.w)
        .h(card.h)
        .pr(8.0)
        .items_center()
        .bg(p.popup_bg)
        .rounded(RADIUS_BAR)
        .card_frame(p.card_frame())
        .child(ui::custom(
            (NOTICE_TEXT_X, card.h),
            move |frame, slot, clip| {
                icons::warning(frame, (slot.x + NOTICE_ICON_X, icon_cy), p.warning, clip);
            },
        ))
        .child(
            ui::text(message)
                .text_size(font)
                .color(p.text)
                .flex_shrink(0.0),
        )
        .child(ui::spacer())
        .child(
            ui::hstack()
                .gap(BUTTON_GAP)
                .items_center()
                .flex_shrink(0.0)
                .children(button_nodes),
        );
    let hits = ui::render(frame, basis, card, tree);
    Some((card, hits.into_entries()))
}

/// 绘制当前文档「已从磁盘删除」的提示卡片：靠在右上角（无冲突卡片时显示），
/// 提供「重新创建」与「关闭标签」两个操作按钮。
pub(super) fn draw_deleted(
    app: &App,
    frame: &mut Frame<'_>,
) -> Option<(Rect, Vec<(Rect, DeletedAction)>)> {
    if app.hits.conflict_card.is_some() {
        return None;
    }
    let name = app.active_deleted()?;
    let p = &app.palette;
    let area = app.overlay_area();
    let font = app.fonts.ui;

    let labels: Vec<f32> = DeletedAction::ALL
        .iter()
        .map(|a| frame.measure(FontKind::Ui, font, a.label()) + 16.0)
        .collect();
    let buttons_w: f32 = labels.iter().sum::<f32>() + BUTTON_GAP * (labels.len() - 1) as f32;
    let fixed = frame.measure(
        FontKind::Ui,
        font,
        &t!("workspace-deleted-banner", name = ""),
    );
    let room =
        (area.w - 2.0 * NOTICE_MARGIN - 20.0 - NOTICE_TEXT_X - 16.0 - buttons_w - 8.0 - fixed)
            .max(24.0);
    let name = ellipsize(frame, &name, font, room).into_owned();
    let message = t!("workspace-deleted-banner", name = name);
    let text_w = frame.measure(FontKind::Ui, font, &message);
    let width = NOTICE_TEXT_X + text_w + 16.0 + buttons_w + 8.0;
    let top = app.overlay_top() + NOTICE_MARGIN;
    let card = Rect::new(area.right() - NOTICE_MARGIN - width, top, width, 36.0);
    let icon_cy = text_icon_center_y(app, card, font, &message);
    let basis = ui::text_basis(app.fonts.ui, app.metrics.ui);

    let button_nodes = DeletedAction::ALL.iter().map(|&action| {
        let hovered = app.pointer.hover == Hover::DeletedButton(action);
        let mut button = ui::hstack()
            .h(BUTTON_SMALL)
            .px(8.0)
            .items_center()
            .rounded(RADIUS_ROW)
            .hit(action)
            .child(
                ui::text(action.label())
                    .text_size(font)
                    .color(p.accent)
                    .flex_shrink(0.0),
            );
        if hovered {
            button = button.bg(p.hover);
        }
        button
    });

    let tree = ui::hstack()
        .w(card.w)
        .h(card.h)
        .pr(8.0)
        .items_center()
        .bg(p.popup_bg)
        .rounded(RADIUS_BAR)
        .card_frame(p.card_frame())
        .child(ui::custom(
            (NOTICE_TEXT_X, card.h),
            move |frame, slot, clip| {
                icons::warning(frame, (slot.x + NOTICE_ICON_X, icon_cy), p.warning, clip);
            },
        ))
        .child(
            ui::text(message)
                .text_size(font)
                .color(p.text)
                .flex_shrink(0.0),
        )
        .child(ui::spacer())
        .child(
            ui::hstack()
                .gap(BUTTON_GAP)
                .items_center()
                .flex_shrink(0.0)
                .children(button_nodes),
        );
    let hits = ui::render(frame, basis, card, tree);
    Some((card, hits.into_entries()))
}

/// 绘制到期后正在原地淡出的提示条。
pub(super) fn draw_notice_ghost(app: &App, frame: &mut Frame<'_>, ghost: &NoticeGhost) {
    let t = ghost.clock.linear();
    // 进行中的提示不会到期，淡出的总是带种类图标的提示。
    frame.with_opacity(1.0 - t * t, |frame| {
        draw_notice(
            app,
            frame,
            &ghost.message,
            ghost.label,
            Some(ghost.kind),
            0.0,
        )
    });
}

/// 绘制提示条：靠在所在区域（[`App::overlay_area`]）的右上角，上边和右边留同样的距离；查找条
/// 打开时排在查找条下方。
///
/// `dy` 是动画中相对停靠位置的竖直偏移。左侧是提示种类 `mark` 的图标；为 `None` 时是转动的
/// 图标，表示事情正在进行。
///
/// 消息放不下时从中间截短，使提示条不超出所在区域。带按钮的提示（如「查看输出」）把按钮放在右侧。
/// 返回提示条和按钮的矩形，没有按钮时后者为 `None`。
fn draw_notice(
    app: &App,
    frame: &mut Frame<'_>,
    message: &str,
    label: Option<&str>,
    mark: Option<NoticeKind>,
    dy: f32,
) -> (Rect, Option<Rect>) {
    let p = &app.palette;
    let area = app.overlay_area();
    let button_w = label.map_or(0.0, |label| {
        frame.measure(FontKind::Ui, app.fonts.ui, label) + 16.0 + 8.0
    });
    // 左侧留给图标，文字右边留 16。
    let pad = NOTICE_TEXT_X + 16.0;
    let room = (area.w - 2.0 * NOTICE_MARGIN - 20.0 - pad - button_w).max(0.0);
    let message = ellipsize(frame, message, app.fonts.ui, room);
    let width = frame.measure(FontKind::Ui, app.fonts.ui, &message) + pad + button_w;
    // 冲突卡片或已删除卡片打开时排在其下方。
    let top = match (&app.hits.conflict_card, &app.hits.deleted_card) {
        (Some((card, _)), _) | (_, Some((card, _))) => card.bottom(),
        (None, None) => app.overlay_top(),
    } + NOTICE_MARGIN;
    let x = area.right() - NOTICE_MARGIN - width;
    let rect = Rect::new(x, (top + dy).round(), width, 36.0);

    // 浮层统一用白底卡片，只用图标的颜色区分提示的种类，不整块铺底色。
    let size = app.fonts.ui;
    let icon_cy = text_icon_center_y(app, rect, size, &message);
    let basis = ui::text_basis(app.fonts.ui, app.metrics.ui);
    let icon_slot = ui::custom((NOTICE_TEXT_X, rect.h), move |frame, slot, clip| {
        let icon = (slot.x + NOTICE_ICON_X, icon_cy);
        match mark {
            None => icons::refresh_turned(frame, icon, icons::spin_turn(), p.text_muted, clip),
            Some(NoticeKind::Info) => icons::info(frame, icon, p.accent, clip),
            Some(NoticeKind::Done) => icons::done(frame, icon, p.git_added, clip),
            Some(NoticeKind::Warning) => icons::warning(frame, icon, p.warning, clip),
            Some(NoticeKind::Error) => icons::error(frame, icon, p.error, clip),
        }
    });
    let mut tree = ui::hstack()
        .w(rect.w)
        .h(rect.h)
        .items_center()
        .bg(p.popup_bg)
        .rounded(RADIUS_BAR)
        .card_frame(p.card_frame())
        .child(icon_slot)
        .child(
            ui::text(message.into_owned())
                .text_size(size)
                .color(p.text)
                .flex_shrink(0.0),
        );
    if let Some(label) = label {
        let mut button = ui::hstack()
            .h(BUTTON_SMALL)
            .px(8.0)
            .mr(8.0)
            .items_center()
            .rounded(RADIUS_ROW)
            .flex_shrink(0.0)
            .hit(())
            .child(
                ui::text(label)
                    .text_size(size)
                    .color(p.accent)
                    .flex_shrink(0.0),
            );
        if app.pointer.hover == Hover::NoticeButton {
            button = button.bg(p.hover);
        }
        tree = tree.child(ui::spacer()).child(button);
    }
    let hits = ui::render(frame, basis, rect, tree);
    (rect, hits.rect_of(&()))
}

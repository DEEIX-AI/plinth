//! Notion 风格产品化 `⌘P` 搜索对话框渲染：居中卡片、动态工作区搜索框、「仅搜索标题 / 目录范围」
//! 筛选胶囊、文档与正文摘要列表、底栏快捷键提示以及可搜索文件夹下拉气泡。

use plinth_i18n::t;

use super::picker_rows::{UnifiedGroup, draw_picker_badge, draw_unified_nonfile_row};
use super::*;
use crate::app::{Focus, PickerPart, UnifiedHit};
use crate::layout::{FOLDER_POPOVER_HEADER_H, FOLDER_POPOVER_ROW_H, PickerParts};

const CARD_RADIUS: f32 = 12.0;
const PILL_RADIUS: f32 = 13.0;
const ROW_RADIUS: f32 = 8.0;
const POPOVER_RADIUS: f32 = 8.0;
const PAD_X: f32 = 14.0;
const ICON_CENTER_OFFSET: f32 = 22.0;
const TEXT_OFFSET: f32 = 42.0;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let show_filters = app.product_search_shows_filters();
    let parts = PickerParts::search_dialog(rect, show_filters);
    let p = &app.palette;

    draw_card(frame, p, rect, CARD_RADIUS, p.popup_bg);

    let mut next_hits: Vec<(Rect, PickerPart)> = Vec::new();
    let mut caret = draw_search_bar(app, frame, parts.bar, &mut next_hits);

    let pill2_x = if parts.actions.h > 0.0 {
        draw_filter_bar(app, frame, parts.actions, &mut next_hits)
    } else {
        rect.x + PAD_X + 100.0
    };

    let list_divider_y = if parts.actions.h > 0.0 {
        parts.actions.bottom()
    } else {
        parts.bar.bottom()
    };
    frame.rect_clipped(
        Rect::new(rect.x + 1.0, list_divider_y, rect.w - 2.0, 1.0),
        app.palette.cpui_theme().divider,
        0.0,
        rect,
    );

    draw_results(app, frame, rect, &parts);
    draw_footer(app, frame, parts.footer);

    if app.overlays.picker.folder_dropdown_open
        && let Some(pop_caret) = draw_folder_popover(app, frame, rect, pill2_x, &mut next_hits)
    {
        caret = Some(pop_caret);
    }

    app.hits.picker_parts = next_hits;
    if caret.is_some() {
        app.ime.cursor = caret;
    }
}

fn draw_search_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    bar: Rect,
    hits: &mut Vec<(Rect, PickerPart)>,
) -> Option<Rect> {
    let p = &app.palette;
    let cy = bar.y + bar.h * 0.5;
    icons::ui(
        frame,
        icons::UiIcon::Search,
        (bar.x + ICON_CENTER_OFFSET, cy),
        16.0,
        p.text_muted,
        bar,
    );

    let clear_rect = if !app.overlays.picker.input.text().is_empty() {
        let cr = Rect::new(bar.right() - PAD_X - 22.0, cy - 11.0, 22.0, 22.0);
        let hovered = !app.overlays.picker.folder_dropdown_open && app.picker_hovered(cr, bar);
        let fill = if hovered {
            p.hover
        } else {
            p.tab_strip_hover()
        };
        frame.rect_clipped(cr, fill, cr.h * 0.5, bar);
        icons::close(
            frame,
            center(cr),
            6.5,
            if hovered { p.text } else { p.text_muted },
            bar,
        );
        hits.push((cr, PickerPart::ClearSearchInput));
        Some(cr)
    } else {
        None
    };

    let right_limit = clear_rect.map_or(bar.right() - PAD_X, |r| r.x - 8.0);
    let text_x = bar.x + TEXT_OFFSET;
    let text_area = Rect::new(text_x, bar.y, (right_limit - text_x).max(0.0), bar.h);

    let placeholder = if app.picker_lists_commands() {
        t!("workspace-search-dialog-placeholder-empty").to_owned()
    } else if let Some(ws) = app.workspace_display_name() {
        t!("workspace-search-dialog-placeholder", workspace = ws)
    } else {
        t!("workspace-search-dialog-placeholder-empty").to_owned()
    };

    let caret = {
        let app_mut = &mut *app;
        let focused =
            app_mut.focus == Focus::Picker && !app_mut.overlays.picker.folder_dropdown_open;
        let mut field = std::mem::take(&mut app_mut.overlays.picker.input);
        let size = (app_mut.fonts.ui + 1.0).min(16.0);
        let caret = draw_bar_field_sized(
            app_mut,
            frame,
            text_area,
            &mut field,
            &placeholder,
            focused,
            size,
        );
        app_mut.overlays.picker.input = field;
        caret
    };

    frame.rect_clipped(
        Rect::new(bar.x + 1.0, bar.bottom(), bar.w - 2.0, 1.0),
        app.palette.cpui_theme().divider,
        0.0,
        bar,
    );
    caret
}

fn draw_filter_bar(
    app: &App,
    frame: &mut Frame<'_>,
    actions: Rect,
    hits: &mut Vec<(Rect, PickerPart)>,
) -> f32 {
    let p = &app.palette;
    let pill_h = 26.0;
    let pill_y = (actions.y + (actions.h - pill_h) * 0.5).round();
    let divider = p.cpui_theme().divider;

    // 1. 「Aa 仅搜索标题」开关胶囊
    let title_on = app.overlays.picker.title_only;
    let aa = "Aa";
    let label = t!("workspace-search-dialog-title-only");
    let aa_w = frame.measure(FontKind::Ui, app.fonts.ui_small, aa);
    let label_w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
    let pill1_w = (10.0 + aa_w + 6.0 + label_w + 10.0).min((actions.w - 28.0) * 0.45);
    let pill1 = Rect::new(actions.x + PAD_X, pill_y, pill1_w.max(0.0), pill_h);
    let title_hovered =
        !app.overlays.picker.folder_dropdown_open && app.picker_hovered(pill1, actions);
    draw_filter_pill_bg(frame, p, pill1, title_on, title_hovered, divider, actions);
    let fg1 = if title_on {
        p.accent
    } else if title_hovered {
        p.text
    } else {
        p.text_muted
    };
    let aa_x = pill1.x + 10.0;
    let bold = plinth_render::Faux {
        bold: true,
        italic: false,
        weight: None,
    };
    let aa_base = super::super::text::ui_baseline(app, pill1, app.fonts.ui_small);
    frame.text_faux(
        FontKind::Ui,
        bold,
        app.fonts.ui_small,
        aa_x,
        aa_base,
        aa,
        fg1,
        pill1,
    );
    ui_text_small(frame, app, aa_x + aa_w + 6.0, pill1, label, fg1, pill1);
    hits.push((pill1, PickerPart::ToggleTitleOnly));

    // 2. 「在 {工作区} 中 ⌄ / {scope} ×」目录范围选择胶囊
    let pill2_x = pill1.right() + 8.0;
    let scope = app.overlays.picker.scope_folder.as_deref();
    let scope_text = match scope {
        Some(dir) => dir.to_owned(),
        None => match app.workspace_display_name() {
            Some(ws) => t!("workspace-search-dialog-scope-workspace", workspace = ws),
            None => t!("workspace-search-dialog-scope-all").to_owned(),
        },
    };
    let max_pill2_w = (actions.right() - PAD_X - pill2_x).max(0.0);
    if max_pill2_w < 54.0 {
        return pill2_x;
    }
    let text_max = (max_pill2_w - 48.0).max(20.0);
    let shown = ellipsize(frame, &scope_text, app.fonts.ui_small, text_max);
    let shown_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &shown);
    let pill2_w = (28.0 + shown_w + 22.0).min(max_pill2_w);
    let pill2 = Rect::new(pill2_x, pill_y, pill2_w, pill_h);
    let clear_r = Rect::new(pill2.right() - 20.0, pill2.y + 4.0, 16.0, 18.0);
    let scope_active = scope.is_some() || app.overlays.picker.folder_dropdown_open;
    let clear_hovered = scope.is_some()
        && !app.overlays.picker.folder_dropdown_open
        && app.picker_hovered(clear_r, pill2);
    let scope_hovered = app.picker_hovered(pill2, actions) && !clear_hovered;
    draw_filter_pill_bg(
        frame,
        p,
        pill2,
        scope.is_some(),
        scope_hovered || clear_hovered || app.overlays.picker.folder_dropdown_open,
        divider,
        actions,
    );
    let fg2 = if scope.is_some() {
        p.accent
    } else if scope_active || scope_hovered || clear_hovered {
        p.text
    } else {
        p.text_muted
    };
    icons::with_emphasized(
        scope.is_some() || app.overlays.picker.folder_dropdown_open,
        || {
            icons::ui(
                frame,
                icons::UiIcon::Folder,
                (pill2.x + 14.0, center(pill2).1),
                12.5,
                fg2,
                pill2,
            );
        },
    );
    ui_text_small(frame, app, pill2.x + 26.0, pill2, &shown, fg2, pill2);

    if scope.is_some() {
        if clear_hovered {
            frame.rect_clipped(clear_r, p.hover, 4.0, pill2);
        }
        icons::close(
            frame,
            center(clear_r),
            5.5,
            if clear_hovered { p.text } else { fg2 },
            pill2,
        );
        // 清除按钮命中矩形先注册，优先于整个胶囊下拉触发区。
        hits.push((clear_r, PickerPart::ClearFolderScope));
    } else {
        icons::chevron(
            frame,
            (pill2.right() - 12.0, center(pill2).1 + 0.5),
            5.0,
            crate::icons::Direction::Down,
            fg2,
            pill2,
        );
    }
    hits.push((pill2, PickerPart::ToggleFolderDropdown));
    pill2_x
}

fn draw_filter_pill_bg(
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    active: bool,
    hovered: bool,
    divider: Color,
    clip: Rect,
) {
    let fill = if active {
        p.accent.alpha(if p.dark { 0.20 } else { 0.12 })
    } else if hovered {
        p.hover
    } else {
        Color::hex(0x000000).alpha(0.0)
    };
    if fill.a > 0.001 {
        frame.rect_clipped(rect, fill, PILL_RADIUS, clip);
    }
    let border = if active {
        p.accent.alpha(0.38)
    } else {
        divider
    };
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, PILL_RADIUS);
    frame.stroke(&outline, 1.0, border, clip);
}

fn draw_results(app: &mut App, frame: &mut Frame<'_>, rect: Rect, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    if list.h <= 0.0 {
        return;
    }

    draw_selection_pill(app, frame, parts);

    if app.picker_lists_commands() {
        draw_palette_rows(app, frame, parts);
        return;
    }
    if app.picker_lists_symbols() {
        draw_symbol_rows(app, frame, parts);
        return;
    }

    if app.editor.root().is_none() && app.overlays.picker.unified.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(parts.row_height));
        ui_text(
            frame,
            app,
            list.x + PAD_X + 6.0,
            row,
            t!("workspace-picker-no-folder"),
            p.text_dim,
            list,
        );
        return;
    }
    if app.picker_indexing() && app.overlays.picker.unified.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(parts.row_height));
        ui_text(
            frame,
            app,
            list.x + PAD_X + 6.0,
            row,
            t!("workspace-picker-indexing"),
            p.text_dim,
            list,
        );
        return;
    }

    if app.picker_lists_headings() {
        draw_heading_rows(app, frame, parts);
        return;
    }

    let scroll = drawn_scroll(app.overlays.picker.scroll);
    let items = &app.overlays.picker.unified;
    if items.is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(parts.row_height));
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
        let msg = match goto {
            Some(goto) if app.editor.active.is_some() => goto,
            _ if app.overlays.picker.index.is_empty() => {
                t!("workspace-picker-folder-empty").to_owned()
            }
            _ => t!("workspace-picker-no-matching-files").to_owned(),
        };
        ui_text(
            frame,
            app,
            list.x + PAD_X + 6.0,
            row,
            &msg,
            p.text_dim,
            list,
        );
        return;
    }

    let pinned_paths = app.sidebar_pinned_items();
    let active_path = app.editor.active().and_then(|d| d.path.as_deref());

    for i in parts.visible(scroll, items.len()) {
        let hit = items[i];
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_dialog_row_hover(app, frame, row, i, clip);

        let group = UnifiedGroup::of(hit);
        let is_group_head = i == 0 || UnifiedGroup::of(items[i - 1]) != group;

        match hit {
            UnifiedHit::RecentFile(index) | UnifiedHit::File(index) => {
                draw_file_hit_row(app, frame, row, i, index, &pinned_paths, active_path, clip);
            }
            UnifiedHit::Command(_) | UnifiedHit::Template(_) | UnifiedHit::Setting { .. } => {
                draw_unified_nonfile_row(app, frame, row, i, hit, is_group_head, clip);
            }
        }
    }

    if let Some((track, content)) = app.picker_scrollbar() {
        let track = Rect::new(track.x, track.y, track.w, track.h);
        let _ = rect;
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

#[allow(clippy::too_many_arguments)]
fn draw_file_hit_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    row_index: usize,
    file_index: usize,
    pinned_paths: &[(std::path::PathBuf, bool)],
    active_path: Option<&std::path::Path>,
    clip: Rect,
) {
    let p = &app.palette;
    let Some(file) = app.overlays.picker.index.file(file_index) else {
        return;
    };
    let (dir, raw_name) = match file.path.rsplit_once('/') {
        Some((dir, name)) => (dir, name),
        None => ("", file.path),
    };
    let title = display_note_title(raw_name);
    let abs = app.overlays.picker.index.absolute(file_index);
    let is_current = active_path.is_some() && abs.as_deref() == active_path;
    let is_pinned = abs.as_deref().is_some_and(|path| {
        pinned_paths
            .iter()
            .any(|(pinned, is_dir)| !is_dir && pinned == path)
    });

    let cy = icon_center_y(app, row, app.fonts.ui);
    if is_pinned {
        icons::with_emphasized(true, || {
            icons::ui(
                frame,
                icons::UiIcon::Pin,
                (row.x + ICON_CENTER_OFFSET, cy),
                13.5,
                p.accent,
                clip,
            );
        });
    } else {
        icons::with_emphasized(
            is_current || app.overlays.picker.selected == row_index,
            || {
                draw_file_icon(frame, p, (row.x + PAD_X + 2.0, cy), raw_name, clip);
            },
        );
    }

    let mut right = row.right() - 14.0;
    if is_current {
        right = draw_picker_badge(
            frame,
            app,
            right,
            row,
            t!("workspace-search-dialog-current-doc"),
            (p.accent, p.accent.alpha(if p.dark { 0.18 } else { 0.11 })),
            clip,
        );
        right -= 10.0;
    }

    let matched = app.picker_matched(row_index);
    let dir_len = file
        .path
        .chars()
        .count()
        .saturating_sub(raw_name.chars().count());
    let title_chars = title.chars().count();
    let in_title: Vec<usize> = matched
        .iter()
        .filter_map(|&c| c.checked_sub(dir_len))
        .filter(|&c| c < title_chars)
        .collect();

    let title_x = row.x + TEXT_OFFSET;
    let title_max = (right - title_x).max(0.0);
    let shown_title = ellipsize(frame, title, app.fonts.ui, title_max);
    let title_end = if shown_title == title {
        marked_label(
            frame,
            app,
            app.fonts.ui,
            (title_x, row),
            &shown_title,
            &in_title,
            p.text,
            clip,
        )
    } else {
        ui_text(frame, app, title_x, row, &shown_title, p.text, clip)
    };

    let snippet = app.overlays.picker.body_snippets.get(&file_index);
    let meta = match (dir.is_empty(), snippet) {
        (true, None) => None,
        (false, None) => Some(format!("— {}", dir.replace('/', " / "))),
        (true, Some(snip)) => Some(format!("· {snip}")),
        (false, Some(snip)) => Some(format!("— {} · {snip}", dir.replace('/', " / "))),
    };
    if let Some(meta) = meta {
        let meta_x = title_end + 8.0;
        let room = (right - meta_x).max(0.0);
        if room > 28.0 {
            let shown = ellipsize(frame, &meta, app.fonts.ui_small, room);
            ui_text_small(frame, app, meta_x, row, &shown, p.text_dim, clip);
        }
    }
}

fn display_note_title(filename: &str) -> &str {
    for ext in [".md", ".markdown", ".mdx"] {
        if let Some(stem) = filename.strip_suffix(ext)
            && !stem.is_empty()
        {
            return stem;
        }
    }
    filename
}

fn draw_dialog_row_hover(app: &App, frame: &mut Frame<'_>, row: Rect, i: usize, clip: Rect) {
    if i == app.overlays.picker.selected || app.overlays.picker.folder_dropdown_open {
        return;
    }
    if app.picker_hovered(row, clip) {
        frame.rect_clipped(row.inset(8.0, 2.0), app.palette.hover, ROW_RADIUS, clip);
    }
}

fn draw_selection_pill(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let picker = &app.overlays.picker;
    let empty_unified = !picker.folder_dropdown_open
        && picker.unified.is_empty()
        && !app.picker_lists_commands()
        && !app.picker_lists_symbols()
        && !app.picker_lists_headings();
    if empty_unified || picker.hits.is_empty() || picker.selected >= picker.hits.len() {
        return;
    }
    let scroll = drawn_scroll(picker.scroll);
    let pill = parts.row(picker.selected, scroll).inset(8.0, 2.0);
    frame.rect_clipped(pill, app.palette.selected_inactive, ROW_RADIUS, parts.list);
}

fn draw_footer(app: &App, frame: &mut Frame<'_>, footer: Rect) {
    if footer.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    frame.rect_clipped(
        Rect::new(footer.x + 1.0, footer.y, footer.w - 2.0, 1.0),
        p.cpui_theme().divider,
        0.0,
        footer,
    );
    let hints = [
        ("↑↓", t!("workspace-search-dialog-footer-select")),
        ("↵", t!("workspace-search-dialog-footer-open")),
        ("⌘↵", t!("workspace-search-dialog-footer-new-tab")),
        (">", t!("workspace-search-dialog-footer-commands")),
    ];
    let mut x = footer.x + PAD_X;
    for (key, desc) in hints {
        let key_w = frame.measure(FontKind::Ui, app.fonts.ui_small, key) + 8.0;
        let cap = Rect::new(x, footer.y + (footer.h - 17.0) * 0.5, key_w, 17.0);
        if cap.right() > footer.right() - PAD_X {
            break;
        }
        frame.rect_clipped(cap, p.tab_strip_hover(), 4.0, footer);
        ui_text_small(frame, app, cap.x + 4.0, cap, key, p.text_muted, cap);
        x = cap.right() + 5.0;
        let desc_w = frame.measure(FontKind::Ui, app.fonts.ui_small, desc);
        if x + desc_w > footer.right() - PAD_X {
            break;
        }
        ui_text_small(frame, app, x, footer, desc, p.text_dim, footer);
        x += desc_w + 14.0;
    }
}

fn draw_folder_popover(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    anchor_x: f32,
    hits: &mut Vec<(Rect, PickerPart)>,
) -> Option<Rect> {
    let pop = app.search_dialog_folder_popover_rect(card, anchor_x);
    let p = &app.palette;
    draw_card(frame, p, pop, POPOVER_RADIUS, p.popup_bg);

    let mut pop_hits: Vec<(Rect, PickerPart)> = Vec::new();
    // 保留外层下拉触发按钮本身，使再次点击它可关闭下拉列表。
    for &(r, part) in hits.iter() {
        if part == PickerPart::ToggleFolderDropdown {
            pop_hits.push((r, part));
        }
    }

    let search_bar = Rect::new(pop.x, pop.y, pop.w, FOLDER_POPOVER_HEADER_H);
    let cy = search_bar.y + search_bar.h * 0.5;
    icons::ui(
        frame,
        icons::UiIcon::Search,
        (search_bar.x + 14.0, cy),
        13.0,
        p.text_muted,
        search_bar,
    );
    let field_rect = Rect::new(
        search_bar.x + 28.0,
        search_bar.y,
        (search_bar.w - 38.0).max(0.0),
        search_bar.h,
    );
    let caret = {
        let app_mut = &mut *app;
        let focused = app_mut.focus == Focus::Picker;
        let mut field = std::mem::take(&mut app_mut.overlays.picker.folder_query);
        let placeholder = t!("workspace-search-dialog-scope-search-placeholder");
        let caret = draw_bar_field(app_mut, frame, field_rect, &mut field, placeholder, focused);
        app_mut.overlays.picker.folder_query = field;
        caret
    };
    pop_hits.push((search_bar, PickerPart::FolderDropdownInput));

    let p = &app.palette;
    frame.rect_clipped(
        Rect::new(pop.x + 1.0, search_bar.bottom(), pop.w - 2.0, 1.0),
        p.cpui_theme().divider,
        0.0,
        pop,
    );

    let list = Rect::new(
        pop.x,
        search_bar.bottom() + 4.0,
        pop.w,
        (pop.bottom() - 4.0 - (search_bar.bottom() + 4.0)).max(0.0),
    );
    let options_len = app.overlays.picker.folder_options.len();
    let total_rows = 1 + options_len;
    let scroll = app.overlays.picker.folder_scroll;

    if options_len == 0 && !app.overlays.picker.folder_query.text().trim().is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(FOLDER_POPOVER_ROW_H));
        ui_text_small(
            frame,
            app,
            row.x + 12.0,
            row,
            t!("workspace-search-dialog-scope-no-folders"),
            p.text_dim,
            list,
        );
    }

    for idx in 0..total_rows {
        let y = list.y + idx as f32 * FOLDER_POPOVER_ROW_H - scroll;
        let row = Rect::new(list.x, y, list.w, FOLDER_POPOVER_ROW_H);
        if row.bottom() <= list.y || row.y >= list.bottom() {
            continue;
        }
        let clip = row.intersect(list);
        let part = PickerPart::SelectFolderOption(idx);
        let selected = idx == app.overlays.picker.folder_selected;
        let hovered = app.picker_hovered(row, clip);
        if selected || hovered {
            let fill = if selected {
                p.selected_inactive
            } else {
                p.hover
            };
            frame.rect_clipped(row.inset(6.0, 1.0), fill, 6.0, clip);
        }

        let is_current = match (idx, app.overlays.picker.scope_folder.as_deref()) {
            (0, None) => true,
            (i, Some(cur)) if i > 0 => {
                app.overlays
                    .picker
                    .folder_options
                    .get(i - 1)
                    .map(String::as_str)
                    == Some(cur)
            }
            _ => false,
        };
        let (icon, label_text) = if idx == 0 {
            (
                icons::UiIcon::Globe,
                t!("workspace-search-dialog-scope-all").to_owned(),
            )
        } else {
            let dir = app
                .overlays
                .picker
                .folder_options
                .get(idx - 1)
                .map(String::as_str)
                .unwrap_or("");
            (icons::UiIcon::Folder, dir.to_owned())
        };
        let cy = center(row).1;
        icons::with_emphasized(is_current, || {
            icons::ui(
                frame,
                icon,
                (row.x + 18.0, cy),
                13.0,
                if is_current { p.accent } else { p.text_muted },
                clip,
            );
        });
        let check_w = if is_current { 22.0 } else { 10.0 };
        let label_x = row.x + 32.0;
        let room = (row.right() - check_w - label_x).max(0.0);
        let shown = ellipsize(frame, &label_text, app.fonts.ui_small, room);
        ui_text_small(
            frame,
            app,
            label_x,
            row,
            &shown,
            if is_current { p.accent } else { p.text },
            clip,
        );
        if is_current {
            icons::check(frame, (row.right() - 16.0, cy), 4.0, p.accent, clip);
        }
        pop_hits.push((clip, part));
    }

    // 下拉框其余区域吸收点击，弹框其余空白处关闭下拉框。
    pop_hits.push((pop, PickerPart::FolderDropdownNoop));
    pop_hits.push((card, PickerPart::DismissFolderDropdown));
    *hits = pop_hits;
    caret
}

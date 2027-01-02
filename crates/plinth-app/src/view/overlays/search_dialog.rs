//! Unified centered search dialog: minimal top bar, collapsible filters, grouped results, and live preview card.
mod preview;

use plinth_i18n::t;

use super::picker_rows::{draw_indexed_file_label, draw_picker_badge, draw_quick_target};
use super::*;
use crate::app::workspace::picker::{ModifiedFilter, SearchField, SearchGroup, SearchScope};
use crate::app::{Focus, PickerPart, Recent};
use crate::layout::{FOLDER_POPOVER_HEADER_H, FOLDER_POPOVER_ROW_H, PickerParts};

const PAD_X: f32 = 14.0;
const ICON_CENTER_OFFSET: f32 = 22.0;
const TEXT_OFFSET: f32 = 42.0;
const HEADER_BTN_SIZE: f32 = 28.0;

/// Draw the modal scrim before the animation captures its backdrop.
pub(in crate::view) fn draw_scrim(app: &App, frame: &mut Frame<'_>) {
    let fade = match app.overlays.picker.card.motion {
        Some((true, clock)) => dialog_curve(true, clock).0,
        _ => 1.0,
    };
    let scrim = app.palette.scrim;
    frame.rect(app.layout.window, scrim.alpha(scrim.a * fade));
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let parts = crate::app::workspace::picker::picker_parts(app, rect);
    let p = &app.palette;

    let radius = Card::QuickOpen.radius(p);
    draw_quick_open_frame(frame, p, rect, radius);
    frame.rounded(rect, p.popup_bg, radius);

    let mut next_hits = plinth_cpui::HitMap::default();
    let focused = app.focus == Focus::Picker && !app.overlays.picker.folder_dropdown_open;
    let area = draw_search_bar_controls(app, frame, parts.bar, &mut next_hits, focused);
    let placeholder = search_placeholder(app);
    let size = (app.fonts.ui + 2.0).min(16.0);
    let style = BarFieldStyle::ui(app, area, size, p);
    let focused_ime = (focused && app.window_active()).then_some(&app.ime);
    let mut caret = draw_bar_field_content(
        frame,
        area,
        &mut app.overlays.picker.input,
        &placeholder,
        style,
        focused_ime,
        app.blink.visible,
    );

    let (scope_x, add_filter_x) = if parts.actions.h > 0.0 {
        draw_filter_bar(app, frame, parts.actions, &mut next_hits)
    } else {
        (rect.x + PAD_X + 100.0, rect.x + PAD_X + 200.0)
    };

    let list_divider_y = if parts.actions.h > 0.0 {
        parts.actions.bottom()
    } else {
        parts.bar.bottom()
    };
    let hairline = p.text.alpha(if p.dark { 0.08 } else { 0.06 });
    frame.rect_clipped(
        Rect::new(rect.x + 1.0, list_divider_y, rect.w - 2.0, 1.0),
        hairline,
        0.0,
        rect,
    );

    draw_sections(app, frame, &parts, &mut next_hits);
    draw_results(app, frame, rect, &parts);
    if let Some(preview_rect) = parts.preview {
        preview::draw(
            app,
            frame,
            preview_rect,
            preview_rect.x > parts.list.x,
            &mut next_hits,
        );
    }
    draw_footer(app, frame, &parts);

    if app.overlays.picker.folder_dropdown_open {
        let mut folder_query = std::mem::take(&mut app.overlays.picker.folder_query);
        let pop_caret =
            draw_folder_popover(app, frame, rect, scope_x, &mut next_hits, &mut folder_query);
        app.overlays.picker.folder_query = folder_query;
        if let Some(pop_caret) = pop_caret {
            caret = Some(pop_caret);
        }
    }

    if let Some(at) = app.overlays.picker.add_filter_menu {
        draw_add_filter_popover(
            app,
            frame,
            rect,
            add_filter_x,
            parts.actions.bottom(),
            at,
            &mut next_hits,
        );
    }
    app.hits.picker_parts = next_hits;
    if caret.is_some() {
        app.ime.cursor = caret;
    }
}

fn draw_search_bar_controls(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
    focused: bool,
) -> Rect {
    let p = &app.palette;
    let cy = bar.y + bar.h * 0.5;
    let mut well_right = bar.right() - 10.0;
    let has_popover = app.overlays.picker.has_open_popover();
    let show_filters = app.product_search_shows_filters();
    let show_preview = app.product_search_shows_preview();
    let mut next_right = bar.right() - PAD_X;

    if show_filters {
        let picker = &app.overlays.picker;
        let filter_btn = Rect::new(
            next_right - HEADER_BTN_SIZE,
            cy - HEADER_BTN_SIZE * 0.5,
            HEADER_BTN_SIZE,
            HEADER_BTN_SIZE,
        );
        let filters_active = picker.has_active_filters();
        let filter_on = picker.filters_open || filters_active;
        let filter_hovered = !has_popover && app.picker_hovered(filter_btn, bar);
        draw_button(
            frame,
            p,
            filter_btn,
            bar,
            ButtonState {
                hovered: filter_hovered,
                active: picker.filters_open,
            },
        );
        let filter_fg = if filter_on {
            p.accent
        } else if filter_hovered {
            p.text
        } else {
            p.text_muted
        };
        icons::with_emphasized(picker.filters_open, || {
            icons::ui(
                frame,
                icons::UiIcon::Funnel,
                center(filter_btn),
                14.5,
                filter_fg,
                bar,
            );
        });
        if !picker.filters_open && filters_active {
            frame.rect_clipped(
                Rect::new(filter_btn.right() - 6.0, filter_btn.y + 4.0, 5.0, 5.0),
                p.accent,
                2.5,
                bar,
            );
        }
        hits.push(filter_btn, PickerPart::ToggleFilterBar);
        next_right = filter_btn.x - 4.0;
        well_right = filter_btn.x - 8.0;
    }

    if show_preview {
        let preview_btn = Rect::new(
            next_right - HEADER_BTN_SIZE,
            cy - HEADER_BTN_SIZE * 0.5,
            HEADER_BTN_SIZE,
            HEADER_BTN_SIZE,
        );
        let preview_on = app.state.quick_search_preview;
        let preview_hovered = !has_popover && app.picker_hovered(preview_btn, bar);
        draw_button(
            frame,
            p,
            preview_btn,
            bar,
            ButtonState {
                hovered: preview_hovered,
                active: preview_on,
            },
        );
        let preview_fg = if preview_on {
            p.accent
        } else if preview_hovered {
            p.text
        } else {
            p.text_muted
        };
        icons::with_emphasized(preview_on, || {
            icons::ui(
                frame,
                icons::UiIcon::LayoutRight,
                center(preview_btn),
                15.0,
                preview_fg,
                bar,
            );
        });
        hits.push(preview_btn, PickerPart::ToggleQuickPreview);
        well_right = preview_btn.x - 8.0;
    }

    let input_area = Rect::new(
        bar.x + 8.0,
        bar.y + 8.0,
        (well_right - (bar.x + 8.0)).max(0.0),
        (bar.h - 16.0).max(26.0),
    );
    let area_hovered = !has_popover && app.picker_hovered(input_area, bar);
    hits.push(input_area, PickerPart::SearchInput);

    let icon_color = if focused {
        p.text.alpha(0.75)
    } else if area_hovered {
        p.text.alpha(0.68)
    } else {
        p.text_muted
    };
    icons::ui(
        frame,
        icons::UiIcon::Search,
        (bar.x + ICON_CENTER_OFFSET, cy),
        14.5,
        icon_color,
        bar,
    );

    let mut text_right = well_right - 4.0;
    if !app.overlays.picker.input.text().is_empty() {
        use crate::ui::Widget;
        let cr = Rect::new(well_right - 20.0, cy - 10.0, 20.0, 20.0);
        let theme = &p.popup_ui;
        let ctx = app.ui_ctx(theme);
        let mut clear_input = app.picker_ui_input_in::<PickerPart>(input_area);
        if has_popover {
            clear_input.pointer = None;
        }
        let btn = crate::ui::widgets::IconButton::close(PickerPart::ClearSearchInput)
            .button_size(20.0)
            .icon_size(6.5)
            .build(ctx)
            .bg(p.popup_ui.controls.secondary.normal.background)
            .hover(|s| s.colors(p.popup_ui.controls.secondary.hover))
            .rounded(cr.h * 0.5);
        let clear_hits = crate::ui::render_with_input(frame, ctx.basis, cr, btn, clear_input);
        if let Some(hit_rect) = clear_hits.rect_of(&PickerPart::ClearSearchInput) {
            hits.push(hit_rect, PickerPart::ClearSearchInput);
        }
        text_right = cr.x - 6.0;
    }

    let text_x = bar.x + TEXT_OFFSET;
    Rect::new(
        text_x,
        input_area.y,
        (text_right - text_x).max(0.0),
        input_area.h,
    )
}

fn search_placeholder(app: &App) -> String {
    if app.picker_lists_commands() {
        t!("workspace-search-dialog-placeholder-commands").to_owned()
    } else if app.editor.root().is_none()
        || app.overlays.picker.search_scope == SearchScope::AllWorkspaces
    {
        t!("workspace-search-dialog-placeholder-home").to_owned()
    } else if app.overlays.picker.search_field == SearchField::Body {
        t!("workspace-search-dialog-placeholder-body").to_owned()
    } else if app.overlays.picker.search_field == SearchField::Name
        || app.overlays.picker.search_type.is_some()
        || app.overlays.picker.modified_filter.is_some()
        || matches!(app.overlays.picker.search_scope, SearchScope::Folder(_))
        || app.overlays.picker.filter == PickerFilter::Recent
    {
        t!("workspace-search-dialog-placeholder-empty").to_owned()
    } else if let Some(ws) = app.workspace_display_name() {
        t!("workspace-search-dialog-placeholder", workspace = ws)
    } else {
        t!("workspace-search-dialog-placeholder-empty").to_owned()
    }
}

fn draw_filter_bar(
    app: &App,
    frame: &mut Frame<'_>,
    actions: Rect,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) -> (f32, f32) {
    use crate::ui::Widget;
    let p = &app.palette;
    let theme = &p.popup_ui;
    let ctx = app.ui_ctx(theme);
    let picker = &app.overlays.picker;
    let pill_h = 26.0;
    let has_popover = picker.has_open_popover();
    let folder_open = picker.folder_dropdown_open;
    let add_open = picker.add_filter_menu.is_some();

    let mut input = app.picker_ui_input_in(actions);
    if has_popover {
        input.pointer = None;
    }

    let mut row = crate::ui::hstack()
        .w(actions.w)
        .h(actions.h)
        .px(PAD_X)
        .gap(6.0)
        .items_center();

    // 1. `Aa 仅搜索标题` toggle chip.
    let title_only = picker.search_field == SearchField::Name;
    let aa_fg = if title_only {
        theme.controls.toggle.normal.foreground
    } else {
        p.text_muted
    };
    let aa_lead =
        crate::ui::custom_tinted((18.0, pill_h), aa_fg, move |frame, slot, clip, color| {
            let size = app.fonts.ui_small;
            let baseline = ui_baseline(app, slot, size);
            frame.text_faux(
                FontKind::Ui,
                Faux {
                    bold: false,
                    italic: false,
                    weight: Some(600),
                },
                size,
                slot.x + 1.0,
                baseline,
                "Aa",
                color,
                clip,
            );
        });
    let title_chip = crate::ui::widgets::FilterPill::new(
        t!("workspace-search-dialog-title-only"),
        PickerPart::ToggleTitleOnly,
    )
    .active(title_only)
    .height(pill_h)
    .px(9.0)
    .gap(5.0)
    .leading(aa_lead)
    .build(ctx);
    row = row.child(title_chip);

    // 2. Scope dropdown chip (`在 <工作区> 中 v` / `<子目录> ×` / `全部工作区 ×`).
    let scope_active = picker.search_scope != SearchScope::CurrentWorkspace;
    let scope_text = match &picker.search_scope {
        SearchScope::Folder(dir) => dir.clone(),
        SearchScope::AllWorkspaces => t!("workspace-search-dialog-scope-all-workspaces").to_owned(),
        SearchScope::CurrentWorkspace => match app.workspace_display_name() {
            Some(ws) => t!("workspace-search-dialog-scope-workspace", workspace = ws),
            None => t!("workspace-search-dialog-scope-all-workspaces").to_owned(),
        },
    };
    let scope_max_w = 210.0_f32.min((actions.w * 0.4).max(80.0));
    let shown_scope = ellipsize(
        frame,
        &scope_text,
        app.fonts.ui_small,
        (scope_max_w - 44.0).max(24.0),
    )
    .into_owned();
    let scope_fg = if scope_active {
        theme.controls.toggle.normal.foreground
    } else if folder_open {
        theme.controls.ghost.hover.foreground
    } else {
        p.text_muted
    };
    let scope_icon = if matches!(picker.search_scope, SearchScope::AllWorkspaces) {
        icons::UiIcon::Globe
    } else {
        icons::UiIcon::Folder
    };
    let scope_lead =
        crate::ui::custom_tinted((13.0, pill_h), scope_fg, move |frame, slot, clip, color| {
            icons::with_emphasized(scope_active || folder_open, || {
                icons::ui(frame, scope_icon, center(slot), 12.5, color, clip);
            });
        });
    let scope_trail: crate::ui::Node<'_, PickerPart> = if scope_active {
        crate::ui::widgets::IconButton::close(PickerPart::ClearFolderScope)
            .button_size(16.0)
            .icon_size(5.5)
            .color(scope_fg)
            .build(ctx)
    } else {
        crate::ui::custom_tinted((10.0, pill_h), scope_fg, move |frame, slot, clip, color| {
            let c = center(slot);
            icons::chevron(
                frame,
                (c.0, c.1 + 0.5),
                5.0,
                crate::icons::Direction::Down,
                color,
                clip,
            );
        })
    };
    let scope_chip =
        crate::ui::widgets::FilterPill::new(shown_scope, PickerPart::ToggleFolderDropdown)
            .active(scope_active)
            .opened(folder_open)
            .height(pill_h)
            .max_width(scope_max_w)
            .px(9.0)
            .gap(5.0)
            .leading(scope_lead)
            .trailing(scope_trail)
            .build(ctx);
    row = row.child(scope_chip);

    // 3. Dynamic removable active type chip (when selected).
    if let Some(kind) = picker.search_type {
        let fg = theme.controls.toggle.normal.foreground;
        let trail = crate::ui::widgets::IconButton::close(PickerPart::ClearSearchType)
            .button_size(16.0)
            .icon_size(5.5)
            .color(fg)
            .build(ctx);
        let chip =
            crate::ui::widgets::FilterPill::new(type_label(kind), PickerPart::ToggleAddFilterMenu)
                .active(true)
                .height(pill_h)
                .px(9.0)
                .gap(4.0)
                .trailing(trail)
                .build(ctx);
        row = row.child(chip);
    }

    // 4. Dynamic removable modified-date chip (when selected).
    if let Some(modified) = picker.modified_filter {
        let fg = theme.controls.toggle.normal.foreground;
        let trail = crate::ui::widgets::IconButton::close(PickerPart::ClearModifiedFilter)
            .button_size(16.0)
            .icon_size(5.5)
            .color(fg)
            .build(ctx);
        let chip = crate::ui::widgets::FilterPill::new(
            modified_label(modified),
            PickerPart::ToggleAddFilterMenu,
        )
        .active(true)
        .height(pill_h)
        .px(9.0)
        .gap(4.0)
        .trailing(trail)
        .build(ctx);
        row = row.child(chip);
    }

    // 5. `+ 筛选` menu trigger chip.
    let add_fg = if add_open {
        theme.controls.ghost.hover.foreground
    } else {
        p.text_muted
    };
    let plus_lead =
        crate::ui::custom_tinted((12.0, pill_h), add_fg, move |frame, slot, clip, color| {
            icons::ui(frame, icons::UiIcon::Plus, center(slot), 11.5, color, clip);
        });
    let add_chip = crate::ui::widgets::FilterPill::new(
        t!("workspace-search-dialog-add-filter"),
        PickerPart::ToggleAddFilterMenu,
    )
    .opened(add_open)
    .height(pill_h)
    .px(9.0)
    .gap(4.0)
    .leading(plus_lead)
    .build(ctx);
    row = row.child(add_chip);

    let bar_hits = crate::ui::render_with_input(frame, ctx.basis, actions, row, input);
    if let Some(r) = bar_hits.rect_of(&PickerPart::ToggleTitleOnly) {
        hits.push(r, PickerPart::ToggleTitleOnly);
    }
    let scope_x = if let Some(r) = bar_hits.rect_of(&PickerPart::ToggleFolderDropdown) {
        hits.push(r, PickerPart::ToggleFolderDropdown);
        r.x
    } else {
        actions.x + PAD_X + 100.0
    };
    if let Some(r) = bar_hits.rect_of(&PickerPart::ClearFolderScope) {
        hits.push(r, PickerPart::ClearFolderScope);
    }
    let add_filter_x = if let Some(r) = bar_hits.rect_of(&PickerPart::ToggleAddFilterMenu) {
        hits.push(r, PickerPart::ToggleAddFilterMenu);
        r.x
    } else {
        scope_x + 120.0
    };
    if let Some(r) = bar_hits.rect_of(&PickerPart::ClearSearchType) {
        hits.push(r, PickerPart::ClearSearchType);
    }
    if let Some(r) = bar_hits.rect_of(&PickerPart::ClearModifiedFilter) {
        hits.push(r, PickerPart::ClearModifiedFilter);
    }
    (scope_x, add_filter_x)
}

fn draw_results(app: &mut App, frame: &mut Frame<'_>, rect: Rect, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    if list.h <= 0.0 {
        return;
    }

    draw_selection_pill(app, frame, parts);

    if app.picker_lists_commands() {
        app.overlays.picker.command_rows_pending = false;
        draw_palette_rows(app, frame, parts);
        return;
    }
    if app.picker_lists_symbols() {
        draw_symbol_rows(app, frame, parts);
        return;
    }

    if app.editor.root().is_none()
        && app.overlays.picker.hits.is_empty()
        && app.overlays.picker.goto.is_none()
    {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(parts.row_height));
        ui_text(
            frame,
            app,
            list.x + TEXT_OFFSET,
            row,
            if app.overlays.picker.input.text().trim().is_empty() {
                t!("workspace-start-empty")
            } else {
                t!("workspace-picker-no-results")
            },
            p.text_muted,
            list,
        );
        return;
    }
    if app.picker_indexing_active() {
        if app.picker_show_indexing_skeleton() {
            draw_list_skeleton_rows(app, frame, parts);
        }
        return;
    }

    if app.picker_lists_headings() {
        draw_heading_rows(app, frame, parts);
        return;
    }

    let scroll = drawn_scroll(app.overlays.picker.scroll);
    let items = &app.overlays.picker.hits;
    if items.is_empty() {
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
        let (icon, msg, hint) = match goto {
            Some(goto) if app.editor.active.is_some() => (
                icons::UiIcon::CornerDownLeft,
                goto,
                Some(t!("workspace-search-dialog-goto-hint")),
            ),
            _ if app.overlays.picker.body_search_pending() => (
                icons::UiIcon::Search,
                t!("workspace-search-searching").to_owned(),
                None,
            ),
            _ if !app.overlays.picker.input.text().trim().is_empty() => (
                icons::UiIcon::Search,
                t!("workspace-picker-no-results").to_owned(),
                Some(t!("workspace-search-dialog-no-results-hint")),
            ),
            _ if app.overlays.picker.index.is_empty() => (
                icons::UiIcon::FolderOpen,
                t!("workspace-picker-folder-empty").to_owned(),
                Some(t!("workspace-search-dialog-no-results-hint")),
            ),
            _ => (
                icons::UiIcon::FolderOpen,
                t!("workspace-picker-no-matching-files").to_owned(),
                Some(t!("workspace-search-dialog-no-results-hint")),
            ),
        };
        draw_list_empty_state(app, frame, list, icon, &msg, hint);
        return;
    }

    let pinned_paths = app.sidebar_pinned_items();
    let active_path = app.editor.active().and_then(|d| d.path.as_deref());

    for i in parts.visible(scroll, items.len()) {
        let Some(hit) = app.overlays.picker.quick_hit(i) else {
            continue;
        };
        let row = parts.row(i, scroll);
        let clip = row.intersect(list);
        draw_dialog_row_hover(app, frame, row, i, clip);

        if let QuickHit::File(idx) = hit {
            draw_file_hit_row(
                app,
                frame,
                row,
                i,
                idx,
                FileHitContext {
                    pinned_paths: &pinned_paths,
                    active_path,
                    clip,
                },
            );
        } else {
            draw_quick_target(app, frame, row, i, hit, clip);
        }
    }

    // Soft bottom fade when more rows are scrolled out below.
    let content = parts.extent(items.len());
    if content > list.h && scroll + list.h < content - 1.0 {
        let bg = p.popup_bg;
        for step in 0..4 {
            let alpha = (step + 1) as f32 / 4.0 * 0.85;
            let strip_y = list.bottom() - (4 - step) as f32 * 3.0;
            frame.rect_clipped(
                Rect::new(list.x, strip_y, list.w, 3.0),
                bg.alpha(bg.a * alpha),
                0.0,
                list,
            );
        }
    }

    if let Some((track, content)) = app.picker_scrollbar() {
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

struct FileHitContext<'a> {
    pinned_paths: &'a [(std::path::PathBuf, bool)],
    active_path: Option<&'a std::path::Path>,
    clip: Rect,
}

fn draw_file_hit_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    row_index: usize,
    file_index: usize,
    ctx: FileHitContext<'_>,
) {
    let FileHitContext {
        pinned_paths,
        active_path,
        clip,
    } = ctx;
    let p = &app.palette;
    let Some(file) = app.overlays.picker.index.file(file_index) else {
        return;
    };
    let raw_name = file.path.rsplit('/').next().unwrap_or(file.path);
    let title = display_note_title(raw_name);
    let abs = app.overlays.picker.index.absolute(file_index);
    let is_current = active_path.is_some() && abs.as_deref() == active_path;
    let is_pinned = abs.as_deref().is_some_and(|path| {
        pinned_paths
            .iter()
            .any(|(pinned, is_dir)| !is_dir && pinned == path)
    });

    let (top, _) = super::picker_rows::dialog_row_lines(row);
    let cy = top.y + top.h * 0.5 + 0.5;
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
                draw_file_icon(frame, app, (row.x + PAD_X + 2.0, cy), raw_name, clip);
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
            (p.accent, p.tint_accent(TintTier::Soft)),
            clip,
        );
        right -= 10.0;
    }

    let x = row.x + TEXT_OFFSET;
    let label = Rect::new(x, row.y, (right - x).max(0.0), row.h);
    draw_indexed_file_label(app, frame, label, row_index, file.path, title, clip);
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
    if i == app.overlays.picker.selected || app.overlays.picker.has_open_popover() {
        return;
    }
    if app.picker_hovered(row, clip) {
        let row_r = app.palette.popup_ui.row_radius;
        frame.rect_clipped(
            row.inset(8.0, 2.0),
            app.palette.popup_ui.controls.ghost.hover.background,
            row_r,
            clip,
        );
    }
}

fn draw_list_skeleton_rows(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let p = &app.palette;
    let list = parts.list;
    let label_w = (list.w - TEXT_OFFSET - 20.0).max(40.0);
    let specs: [(f32, f32, f32); 4] = [
        (1.0, 0.54, 0.34),
        (0.80, 0.40, 0.25),
        (0.60, 0.60, 0.38),
        (0.42, 0.46, 0.28),
    ];
    for (i, (fade, title_frac, sub_frac)) in specs.into_iter().enumerate() {
        let row = parts.row(i, 0.0);
        if row.y >= list.bottom() {
            break;
        }
        let (top, bottom) = super::picker_rows::dialog_row_lines(row);
        let icon_rect = Rect::new(row.x + PAD_X + 2.0, top.y + 1.0, 16.0, 16.0);
        frame.rect_clipped(
            icon_rect,
            p.text.alpha((if p.dark { 0.06 } else { 0.05 }) * fade),
            4.0,
            list,
        );
        let title_rect = Rect::new(
            row.x + TEXT_OFFSET,
            top.y + 3.5,
            (label_w * title_frac).max(40.0),
            11.0,
        );
        frame.rect_clipped(
            title_rect,
            p.text.alpha((if p.dark { 0.075 } else { 0.06 }) * fade),
            5.5,
            list,
        );
        let sub_rect = Rect::new(
            row.x + TEXT_OFFSET,
            bottom.y + 3.5,
            (label_w * sub_frac).max(28.0),
            8.0,
        );
        frame.rect_clipped(
            sub_rect,
            p.text.alpha((if p.dark { 0.045 } else { 0.038 }) * fade),
            4.0,
            list,
        );
    }
}

fn draw_list_empty_state(
    app: &App,
    frame: &mut Frame<'_>,
    list: Rect,
    icon: icons::UiIcon,
    title: &str,
    subtitle: Option<&str>,
) {
    let p = &app.palette;
    let cx = list.x + list.w * 0.5;
    let title_size = app.fonts.ui;
    let sub_size = app.fonts.ui_small;
    let icon_box = 44.0;
    let wrapped_sub: Vec<String> = subtitle
        .map(|s| {
            crate::layout::wrap_text(s, (list.w - 40.0).max(80.0), |t| {
                frame.measure(FontKind::Ui, sub_size, t)
            })
            .into_iter()
            .take(2)
            .map(str::to_owned)
            .collect()
        })
        .unwrap_or_default();
    let mut stack_h = icon_box + 12.0 + 21.0;
    if !wrapped_sub.is_empty() {
        stack_h += 4.0 + wrapped_sub.len() as f32 * (sub_size * 1.45);
    }
    let mut y = (list.y + list.h * 0.42 - stack_h * 0.5).max(list.y + 12.0);
    let badge = Rect::new((cx - icon_box * 0.5).round(), y.round(), icon_box, icon_box);
    frame.rect_clipped(badge, p.popup_ui.divider, 12.0, list);
    frame.rect_clipped(
        badge.inset(1.0, 1.0),
        p.text.alpha(if p.dark { 0.055 } else { 0.04 }),
        11.0,
        list,
    );
    icons::ui(frame, icon, center(badge), 20.0, p.text_muted, badge);
    y = badge.bottom() + 12.0;

    let shown_title = truncate_end(frame, title, title_size, (list.w - 28.0).max(40.0));
    let tw = frame.measure(FontKind::Ui, title_size, &shown_title);
    let title_row = Rect::new(list.x, y, list.w, 21.0);
    label(
        frame,
        app,
        title_size,
        ((cx - tw * 0.5).max(list.x + 12.0), title_row),
        &shown_title,
        p.text.alpha(0.88),
        list,
    );
    y = title_row.bottom() + 4.0;
    for line in &wrapped_sub {
        let lw = frame.measure(FontKind::Ui, sub_size, line);
        let row = Rect::new(list.x, y, list.w, sub_size * 1.45);
        ui_text_small(
            frame,
            app,
            (cx - lw * 0.5).max(list.x + 12.0),
            row,
            line,
            p.text_muted,
            list,
        );
        y += row.h;
    }
}

fn draw_selection_pill(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let picker = &app.overlays.picker;
    if picker.selected >= picker.hits.len() {
        return;
    }
    let scroll = drawn_scroll(picker.scroll);
    let pill = parts.row(picker.selected, scroll).inset(8.0, 2.0);
    let row_r = app.palette.popup_ui.row_radius;
    frame.rect_clipped(pill, app.palette.selected_inactive, row_r, parts.list);
}

fn draw_footer(app: &App, frame: &mut Frame<'_>, parts: &PickerParts) {
    let footer = parts.footer;
    use crate::ui::{Sizable, Widget};

    if footer.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let theme = &p.popup_ui;
    let ctx = app.ui_ctx(theme);
    let hairline = p.text.alpha(if p.dark { 0.08 } else { 0.06 });
    frame.rect_clipped(
        Rect::new(footer.x + 1.0, footer.y, footer.w - 2.0, 1.0),
        hairline,
        0.0,
        footer,
    );
    let picker = &app.overlays.picker;
    let selected = app.quick_open_selection();
    let can_open_tab = match selected {
        Some(QuickHit::File(_)) => true,
        Some(QuickHit::Location(index)) => {
            matches!(picker.locations.get(index), Some(Recent::File(_)))
        }
        _ => false,
    };
    let enter = if matches!(selected, Some(QuickHit::Command(_))) || app.picker_lists_commands() {
        t!("workspace-search-run")
    } else {
        t!("workspace-search-dialog-footer-open")
    };
    let hints: [(&str, &str); 2] = if can_open_tab {
        [
            ("↵", enter),
            ("⌘↵", t!("workspace-search-dialog-footer-new-tab")),
        ]
    } else {
        [
            ("↑↓", t!("workspace-search-dialog-footer-select")),
            ("↵", enter),
        ]
    };
    let mut row = crate::ui::hstack::<()>()
        .w(footer.w)
        .h(footer.h)
        .px(PAD_X)
        .gap(14.0)
        .items_center();
    let status = if app.product_search_shows_filters()
        && picker.search_field != SearchField::Name
        && picker.effective_type() != Some(SearchGroup::Attachments)
    {
        if picker.notebook_cache.response.is_some()
            && picker.indexing_delay == crate::app::workspace::picker::IndexingDelay::Shown
        {
            Some(t!("workspace-search-dialog-indexing"))
        } else if picker.body_search_pending() {
            Some(t!("workspace-search-searching"))
        } else if picker
            .notebook_cache
            .index
            .as_ref()
            .is_some_and(|idx| idx.limited())
        {
            Some(t!("workspace-search-dialog-partial"))
        } else {
            None
        }
    } else {
        None
    };
    let right = footer.right() - PAD_X;
    let mut x = footer.x + PAD_X;
    let footer_size = (app.fonts.ui_small - 0.5).max(10.5);
    let footer_color = p.text_muted.alpha(0.82);
    let reserved = status.map_or(0.0, |s| frame.measure(FontKind::Ui, footer_size, s) + 16.0);
    for &(key, desc) in &hints {
        let key_w = frame.measure(FontKind::Ui, footer_size, key) + 8.0;
        let desc_w = frame.measure(FontKind::Ui, footer_size, desc);
        if x + key_w + 5.0 + desc_w > right - reserved {
            break;
        }
        x += key_w + 5.0 + desc_w + 14.0;
        let cap = crate::ui::widgets::Keycap::new(key)
            .small()
            .px(4.0)
            .bg(p.popup_ui.controls.secondary.normal.background)
            .build(ctx);
        let pair = crate::ui::hstack()
            .gap(5.0)
            .items_center()
            .flex_shrink(0.0)
            .child(cap)
            .child(
                crate::ui::text(desc)
                    .text_size(footer_size)
                    .line_height(footer.h)
                    .color(footer_color)
                    .flex_shrink(0.0),
            );
        row = row.child(pair);
    }
    #[expect(
        clippy::let_underscore_must_use,
        reason = "display-only node with no interactive hits"
    )]
    let _ = crate::ui::render(frame, ctx.basis, footer, row);
    let path = picker
        .quick_file(picker.selected)
        .and_then(|i| picker.index.file(i))
        .map(|file| file.path);
    if let Some(info) =
        status.or(path.filter(|_| !picker.sections.is_empty() && parts.preview.is_none()))
    {
        let room = right - x;
        if room > 48.0 {
            let shown = ellipsize(frame, info, app.fonts.ui_small, room);
            let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &shown);
            ui_text_small(frame, app, right - w, footer, &shown, p.text_muted, footer);
        }
    }
}

fn draw_folder_popover(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    anchor_x: f32,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
    folder_query: &mut TextField,
) -> Option<Rect> {
    let pop = app.search_dialog_folder_popover_rect(card, anchor_x);
    let p = &app.palette;
    let inner_r = p.popup_ui.row_radius;
    let pop_r = p.nested_radius(inner_r, 4.0);
    draw_card(frame, p, pop, pop_r, p.popup_bg);

    // Record the pill trigger before rebuilding so we can push it last as highest priority.
    let toggle_rect = hits.rect_of(&PickerPart::ToggleFolderDropdown);
    let mut pop_hits = plinth_cpui::HitMap::default();
    pop_hits.push(card, PickerPart::DismissFolderDropdown);
    pop_hits.push(pop, PickerPart::FolderDropdownNoop);

    let search_bar = Rect::new(pop.x, pop.y, pop.w, FOLDER_POPOVER_HEADER_H);
    let folder_well = search_bar.inset(6.0, 4.0);
    let focused = app.focus == Focus::Picker;
    frame.rect_clipped(
        folder_well,
        if focused {
            p.accent.alpha(if p.dark { 0.48 } else { 0.38 })
        } else {
            p.popup_ui.divider
        },
        6.0,
        search_bar,
    );
    frame.rect_clipped(folder_well.inset(1.0, 1.0), p.editor_bg, 5.0, search_bar);
    let cy = center(folder_well).1;
    icons::ui(
        frame,
        icons::UiIcon::Search,
        (folder_well.x + 12.0, cy),
        13.0,
        if focused { p.accent } else { p.text_muted },
        folder_well,
    );
    let field_rect = Rect::new(
        folder_well.x + 24.0,
        folder_well.y,
        (folder_well.w - 30.0).max(0.0),
        folder_well.h,
    );
    let caret = {
        let placeholder = t!("workspace-search-dialog-scope-search-placeholder");
        draw_bar_field(app, frame, field_rect, folder_query, placeholder, focused)
    };
    pop_hits.push(folder_well, PickerPart::FolderDropdownInput);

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
    let total_rows = 2 + options_len;
    let scroll = app.overlays.picker.folder_scroll;

    let theme = &p.popup_ui;
    let ctx = app.ui_ctx(theme);
    let first = (scroll / FOLDER_POPOVER_ROW_H).floor().max(0.0) as usize;
    let end = (((scroll + list.h) / FOLDER_POPOVER_ROW_H).ceil().max(0.0) as usize).min(total_rows);
    let search_mode = !folder_query.text().trim().is_empty();
    if first < end {
        use crate::ui::{Selectable, Sizable, Widget};

        let top_y = list.y + first as f32 * FOLDER_POPOVER_ROW_H - scroll;
        let rows_rect = Rect::new(
            list.x,
            top_y,
            list.w,
            (end - first) as f32 * FOLDER_POPOVER_ROW_H,
        );
        let row_slot_h = FOLDER_POPOVER_ROW_H - 2.0;
        let row_slot_w = (list.w - 12.0).max(0.0);
        let mut rows_tree = crate::ui::vstack::<PickerPart>().w(list.w);
        let mut emitted: Vec<(PickerPart, Option<Rect>)> = Vec::with_capacity(end - first);
        let mut toggle_parts: Vec<(Rect, PickerPart)> = Vec::new();

        for idx in first..end {
            let (part, is_current, icon, label_text, subtitle, indent, chevron) = match idx {
                0 => (
                    PickerPart::SelectScopeCurrent,
                    app.overlays.picker.search_scope == SearchScope::CurrentWorkspace,
                    icons::UiIcon::Folder,
                    app.workspace_display_name()
                        .map(|ws| t!("workspace-search-dialog-scope-workspace", workspace = ws))
                        .unwrap_or_else(|| t!("workspace-search-dialog-scope-all").to_owned()),
                    String::new(),
                    0.0_f32,
                    None,
                ),
                1 => (
                    PickerPart::SelectScopeAllWorkspaces,
                    app.overlays.picker.search_scope == SearchScope::AllWorkspaces,
                    icons::UiIcon::Globe,
                    t!("workspace-search-dialog-scope-all-workspaces").to_owned(),
                    String::new(),
                    0.0_f32,
                    None,
                ),
                i => {
                    let opt_idx = i - 2;
                    let opt = app.overlays.picker.folder_options.get(opt_idx);
                    let path = opt.map(|o| o.path.as_str()).unwrap_or("");
                    let name = opt.map(|o| o.name.as_str()).unwrap_or("");
                    let parent = opt.map(|o| o.parent.as_str()).unwrap_or("");
                    let depth = opt.map_or(0, |o| o.depth);
                    let has_children = opt.is_some_and(|o| o.has_children);
                    let expanded = opt.is_some_and(|o| o.expanded);
                    let indent = if search_mode {
                        0.0
                    } else {
                        (depth.min(6) as f32) * 14.0
                    };
                    let chevron = (!search_mode).then_some((opt_idx, has_children, expanded));
                    let subtitle = if search_mode && !parent.is_empty() {
                        parent.replace('/', " › ")
                    } else {
                        String::new()
                    };
                    (
                        PickerPart::SelectFolderOption(opt_idx),
                        matches!(
                            &app.overlays.picker.search_scope,
                            SearchScope::Folder(cur) if cur == path
                        ),
                        icons::UiIcon::Folder,
                        name.to_owned(),
                        subtitle,
                        indent,
                        chevron,
                    )
                }
            };
            let row_top = top_y + (idx - first) as f32 * FOLDER_POPOVER_ROW_H + 1.0;
            if let Some((opt_idx, true, _)) = chevron {
                let chev_rect = Rect::new(list.x + 10.0 + indent, row_top, 20.0, row_slot_h);
                let clipped = chev_rect.intersect(list);
                if clipped.w > 0.0 && clipped.h > 0.0 {
                    toggle_parts.push((clipped, PickerPart::ToggleFolderNode(opt_idx)));
                }
            }
            emitted.push((part, None));
            let selected = idx == app.overlays.picker.folder_selected;
            let check_w = if is_current { 22.0 } else { 10.0 };
            let chev_w = if chevron.is_some() { 14.0 } else { 0.0 };
            let lead_w = indent + chev_w + 14.0;
            let room = (row_slot_w - check_w - lead_w - 20.0).max(0.0);
            let display_text = if subtitle.is_empty() {
                ellipsize(frame, &label_text, app.fonts.ui_small, room).into_owned()
            } else {
                let full = format!("{label_text}  {subtitle}");
                ellipsize(frame, &full, app.fonts.ui_small, room).into_owned()
            };
            let icon_color = if is_current { p.accent } else { p.text_muted };
            let chev_color = p.text_muted;
            let leading = crate::ui::custom((lead_w, row_slot_h), move |frame, slot, clip| {
                let mut x = slot.x + indent;
                let cy = center(slot).1;
                if let Some((_, has_children, expanded)) = chevron {
                    if has_children {
                        let dir = if expanded {
                            icons::Direction::Down
                        } else {
                            icons::Direction::Right
                        };
                        icons::chevron(frame, (x + 6.0, cy), 5.0, dir, chev_color, clip);
                    }
                    x += 14.0;
                }
                icons::with_emphasized(is_current, || {
                    icons::ui(frame, icon, (x + 7.0, cy), 13.0, icon_color, clip);
                });
            });
            let mut item = crate::ui::widgets::ListItem::new(display_text, part)
                .small()
                .height(row_slot_h)
                .px(8.0)
                .gap(6.0)
                .radius(inner_r)
                .selected(selected)
                .text_color(if is_current { p.accent } else { p.text })
                .leading(leading);
            if is_current {
                let accent = p.accent;
                item = item.trailing(crate::ui::custom(
                    (12.0, row_slot_h),
                    move |frame, slot, clip| {
                        icons::check(frame, center(slot), 4.0, accent, clip);
                    },
                ));
            }
            rows_tree = rows_tree.child(
                crate::ui::box_()
                    .w_full()
                    .h(FOLDER_POPOVER_ROW_H)
                    .flex_shrink(0.0)
                    .px(6.0)
                    .py(1.0)
                    .child(item.build(ctx)),
            );
        }

        let list_hits = frame.within(list, |frame| {
            crate::ui::render_with_input(
                frame,
                ctx.basis,
                rows_rect,
                rows_tree,
                app.picker_ui_input_in(list),
            )
        });
        for (part, _) in emitted {
            if let Some(hit_rect) = list_hits.rect_of(&part) {
                let clipped_hit = hit_rect.intersect(list);
                if clipped_hit.w > 0.0 && clipped_hit.h > 0.0 {
                    pop_hits.push(clipped_hit, part);
                }
            }
        }
        // Push chevron toggles after row hits so clicking the arrow expands/collapses instead of selecting.
        for (hit_rect, part) in toggle_parts {
            pop_hits.push(hit_rect, part);
        }
    }

    if options_len == 0 && !folder_query.text().trim().is_empty() {
        let row = Rect::new(
            list.x,
            list.y + 2.0 * FOLDER_POPOVER_ROW_H,
            list.w,
            list.h.min(FOLDER_POPOVER_ROW_H),
        );
        if row.h > 0.0 {
            ui_text_small(
                frame,
                app,
                row.x + 12.0,
                row,
                t!("workspace-search-dialog-scope-no-folders"),
                p.text_muted,
                list,
            );
        }
    }

    // Re-add the outer pill trigger last so clicking it again closes the dropdown.
    if let Some(r) = toggle_rect {
        pop_hits.push(r, PickerPart::ToggleFolderDropdown);
    }
    *hits = pop_hits;
    caret
}

fn draw_add_filter_popover(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    anchor_x: f32,
    anchor_bottom: f32,
    selected: usize,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) {
    let p = &app.palette;
    let w = 180.0_f32.min((card.w - 28.0).max(120.0));
    let row_h = 28.0;
    let section_h = 20.0;
    let total_h = 8.0 + section_h + row_h * 2.0 + 7.0 + section_h + row_h * 2.0;
    let pop = Rect::new(
        anchor_x.clamp(card.x + 14.0, (card.right() - 14.0 - w).max(card.x + 14.0)),
        (anchor_bottom + 2.0)
            .min(card.bottom() - total_h - 6.0)
            .max(card.y + 10.0),
        w,
        total_h,
    );
    let inner_r = p.popup_ui.row_radius;
    let pop_r = p.nested_radius(inner_r, 4.0);
    draw_card(frame, p, pop, pop_r, p.popup_bg);

    let trigger_rect = hits.rect_of(&PickerPart::ToggleAddFilterMenu);
    let mut pop_hits = plinth_cpui::HitMap::default();
    pop_hits.push(card, PickerPart::ToggleAddFilterMenu);
    pop_hits.push(pop, PickerPart::FolderDropdownNoop);

    let mut y = pop.y + 4.0;
    let draw_section = |frame: &mut Frame<'_>, y: f32, title: &str| {
        let r = Rect::new(pop.x + 10.0, y, w - 20.0, section_h);
        ui_text_small(frame, app, r.x, r, title, p.text_muted, pop);
    };
    let items: [(usize, &str, bool, PickerPart); 4] = [
        (
            0,
            t!("workspace-search-dialog-only-documents"),
            app.overlays.picker.search_type == Some(SearchGroup::Documents),
            PickerPart::SearchType(Some(SearchGroup::Documents)),
        ),
        (
            1,
            t!("workspace-search-dialog-only-attachments"),
            app.overlays.picker.search_type == Some(SearchGroup::Attachments),
            PickerPart::SearchType(Some(SearchGroup::Attachments)),
        ),
        (
            2,
            modified_label(ModifiedFilter::Days7),
            app.overlays.picker.modified_filter == Some(ModifiedFilter::Days7),
            PickerPart::SetModifiedFilter(Some(ModifiedFilter::Days7)),
        ),
        (
            3,
            modified_label(ModifiedFilter::Days30),
            app.overlays.picker.modified_filter == Some(ModifiedFilter::Days30),
            PickerPart::SetModifiedFilter(Some(ModifiedFilter::Days30)),
        ),
    ];

    draw_section(frame, y, t!("workspace-search-dialog-filter-type"));
    y += section_h;
    for &(idx, label_text, active, part) in &items[..2] {
        let row = Rect::new(pop.x + 4.0, y, w - 8.0, row_h);
        if idx == selected || app.picker_hovered(row, pop) {
            frame.rounded(row, p.selected_inactive, inner_r);
        }
        ui_text_small(
            frame,
            app,
            row.x + 10.0,
            row,
            label_text,
            if active { p.accent } else { p.text },
            pop,
        );
        if active {
            icons::check(
                frame,
                (row.right() - 12.0, center(row).1),
                4.0,
                p.accent,
                pop,
            );
        }
        pop_hits.push(row, part);
        y += row_h;
    }

    frame.rect_clipped(
        Rect::new(pop.x + 8.0, y + 3.0, pop.w - 16.0, 1.0),
        p.cpui_theme().divider,
        0.0,
        pop,
    );
    y += 7.0;

    draw_section(frame, y, t!("workspace-search-dialog-filter-modified"));
    y += section_h;
    for &(idx, label_text, active, part) in &items[2..] {
        let row = Rect::new(pop.x + 4.0, y, w - 8.0, row_h);
        if idx == selected || app.picker_hovered(row, pop) {
            frame.rounded(row, p.selected_inactive, inner_r);
        }
        ui_text_small(
            frame,
            app,
            row.x + 10.0,
            row,
            label_text,
            if active { p.accent } else { p.text },
            pop,
        );
        if active {
            icons::check(
                frame,
                (row.right() - 12.0, center(row).1),
                4.0,
                p.accent,
                pop,
            );
        }
        pop_hits.push(row, part);
        y += row_h;
    }

    if let Some(r) = trigger_rect {
        pop_hits.push(r, PickerPart::ToggleAddFilterMenu);
    }
    *hits = pop_hits;
}

fn type_label(kind: SearchGroup) -> &'static str {
    match kind {
        SearchGroup::Documents => t!("workspace-search-dialog-only-documents"),
        SearchGroup::Attachments => t!("workspace-search-dialog-only-attachments"),
        _ => "",
    }
}

fn modified_label(filter: ModifiedFilter) -> &'static str {
    match filter {
        ModifiedFilter::Days7 => t!("workspace-search-dialog-modified-7d"),
        ModifiedFilter::Days30 => t!("workspace-search-dialog-modified-30d"),
    }
}

fn draw_sections(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &PickerParts,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) {
    let picker = &app.overlays.picker;
    let p = &app.palette;
    for section in &picker.sections {
        let row = parts.row(section.row, drawn_scroll(picker.scroll));
        let header = Rect::new(
            row.x,
            row.y - PickerParts::HEADER_H,
            row.w,
            PickerParts::HEADER_H,
        );
        let clip = header.intersect(parts.list);
        if clip.h <= 0.0 {
            continue;
        }
        let label = match section.group {
            SearchGroup::Recent => t!("workspace-search-dialog-recent"),
            SearchGroup::Documents => t!("workspace-search-dialog-documents"),
            SearchGroup::Attachments => t!("workspace-search-dialog-attachments"),
            SearchGroup::Workspaces => t!("workspace-search-dialog-workspaces"),
            SearchGroup::Other => t!("workspace-search-dialog-other"),
        };
        let section_size = (app.fonts.ui - 2.0).max(10.5);
        let label_rect = Rect::new(
            header.x,
            header.y + 8.0,
            header.w,
            (header.h - 10.0).max(12.0),
        );
        let baseline = ui_baseline(app, label_rect, section_size);
        frame.text_faux(
            FontKind::Ui,
            Faux {
                bold: false,
                italic: false,
                weight: Some(500),
            },
            section_size,
            row.x + PAD_X + 3.0,
            baseline,
            label,
            p.text_muted.alpha(0.76),
            clip,
        );
        if section.more {
            let more = t!("workspace-search-dialog-show-all");
            let width = frame.measure(FontKind::Ui, section_size, more) + 16.0;
            let r = Rect::new(
                header.right() - width - PAD_X,
                label_rect.y,
                width,
                label_rect.h,
            );
            if app.picker_hovered(r, clip) {
                frame.rect_clipped(
                    r.inset(0.0, 0.5),
                    p.popup_ui.controls.ghost.hover.background,
                    5.0,
                    clip,
                );
            }
            super::super::label(
                frame,
                app,
                section_size,
                (r.x + 8.0, r),
                more,
                p.accent,
                clip,
            );
            hits.push(
                r.intersect(clip),
                PickerPart::SearchType(Some(section.group)),
            );
        }
    }
}

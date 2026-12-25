//! Quick search in a writing workspace: scope filters, grouped results and inline excerpts.
mod preview;

use plinth_i18n::t;

use super::picker_rows::{draw_indexed_file_label, draw_picker_badge, draw_quick_target};
use super::*;
use crate::app::workspace::picker::{Picker, SearchField, SearchGroup};
use crate::app::{Focus, PickerPart, Recent};
use crate::layout::{FOLDER_POPOVER_HEADER_H, FOLDER_POPOVER_ROW_H, PickerParts};

const PAD_X: f32 = 14.0;
const ICON_CENTER_OFFSET: f32 = 22.0;
const TEXT_OFFSET: f32 = 42.0;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let parts = crate::app::workspace::picker::picker_parts(app, rect);
    let p = &app.palette;

    let radius = Card::QuickOpen.radius(p);
    draw_quick_open_frame(frame, p, rect, radius);
    frame.rounded(rect, p.popup_bg, radius);

    let mut next_hits = plinth_cpui::HitMap::default();
    let mut input = std::mem::take(&mut app.overlays.picker.input);
    let mut caret = draw_search_bar(app, frame, parts.bar, &mut next_hits, &mut input);
    app.overlays.picker.input = input;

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

    draw_sections(app, frame, &parts, &mut next_hits);
    draw_results(app, frame, rect, &parts);
    if let Some(rect) = parts.preview {
        preview::draw(app, frame, rect, rect.x > parts.list.x);
    }
    draw_footer(app, frame, &parts, &mut next_hits);

    if app.overlays.picker.folder_dropdown_open {
        let mut folder_query = std::mem::take(&mut app.overlays.picker.folder_query);
        let pop_caret =
            draw_folder_popover(app, frame, rect, pill2_x, &mut next_hits, &mut folder_query);
        app.overlays.picker.folder_query = folder_query;
        if let Some(pop_caret) = pop_caret {
            caret = Some(pop_caret);
        }
    }

    if let Some(at) = app.overlays.picker.type_menu {
        draw_types(app, frame, rect, at, &mut next_hits);
    }
    app.hits.picker_parts = next_hits;
    if caret.is_some() {
        app.ime.cursor = caret;
    }
}

fn draw_search_bar(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
    field: &mut TextField,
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
        use crate::ui::Widget;
        let cr = Rect::new(bar.right() - PAD_X - 22.0, cy - 11.0, 22.0, 22.0);
        let theme = &p.popup_ui;
        let ctx = app.ui_ctx(theme);
        let mut clear_input = app.picker_ui_input_in::<PickerPart>(bar);
        if app.overlays.picker.folder_dropdown_open {
            clear_input.pointer = None;
        }
        let btn = crate::ui::widgets::IconButton::close(PickerPart::ClearSearchInput)
            .button_size(22.0)
            .icon_size(6.5)
            .build(ctx)
            .bg(p.popup_ui.controls.secondary.normal.background)
            .hover(|s| s.colors(p.popup_ui.controls.secondary.hover))
            .rounded(cr.h * 0.5);
        let clear_hits = crate::ui::render_with_input(frame, ctx.basis, cr, btn, clear_input);
        if let Some(hit_rect) = clear_hits.rect_of(&PickerPart::ClearSearchInput) {
            hits.push(hit_rect, PickerPart::ClearSearchInput);
        }
        Some(cr)
    } else {
        None
    };

    let right_limit = clear_rect.map_or(bar.right() - PAD_X, |r| r.x - 8.0);
    let text_x = bar.x + TEXT_OFFSET;
    let text_area = Rect::new(text_x, bar.y, (right_limit - text_x).max(0.0), bar.h);

    let placeholder = if app.picker_lists_commands() {
        t!("workspace-search-dialog-placeholder-commands").to_owned()
    } else if app.editor.root().is_none() {
        t!("workspace-search-dialog-placeholder-home").to_owned()
    } else if app.overlays.picker.search_field == SearchField::Body {
        t!("workspace-search-dialog-placeholder-body").to_owned()
    } else if app.overlays.picker.search_field == SearchField::Name
        || app.overlays.picker.search_type.is_some()
        || app.overlays.picker.scope_folder.is_some()
        || app.overlays.picker.filter == PickerFilter::Recent
    {
        t!("workspace-search-dialog-placeholder-empty").to_owned()
    } else if let Some(ws) = app.workspace_display_name() {
        t!("workspace-search-dialog-placeholder", workspace = ws)
    } else {
        t!("workspace-search-dialog-placeholder-empty").to_owned()
    };

    let focused = app.focus == Focus::Picker && !app.overlays.picker.folder_dropdown_open;
    let size = (app.fonts.ui + 1.0).min(16.0);
    draw_bar_field_sized(app, frame, text_area, field, &placeholder, focused, size)
}

fn draw_filter_bar(
    app: &App,
    frame: &mut Frame<'_>,
    actions: Rect,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) -> f32 {
    use crate::ui::{Disableable, Sizable, Widget};
    let p = &app.palette;
    let theme = &p.popup_ui;
    let ctx = app.ui_ctx(theme);
    let picker = &app.overlays.picker;
    let pill_h = 26.0;
    let folder_open = picker.folder_dropdown_open;
    let wrapped = actions.h > 50.0;
    let fields = [SearchField::All, SearchField::Name, SearchField::Body];
    let labels = [
        t!("workspace-search-dialog-all"),
        t!("workspace-search-dialog-filename"),
        t!("workspace-search-dialog-body"),
    ];
    let widths = labels.map(|name| frame.measure(FontKind::Ui, app.fonts.ui_small, name));
    let track_w = if wrapped {
        actions.w - 2.0 * PAD_X
    } else {
        (widths.into_iter().fold(0.0, f32::max) + 23.0) * 3.0
    };
    let track = crate::ui::widgets::Segmented::new(&labels, picker.search_field as usize, |i| {
        PickerPart::SearchField(fields[i])
    })
    .small()
    .build(ctx)
    .w(track_w)
    .flex_shrink(0.0);
    let mut input = app.picker_ui_input_in(actions);
    if folder_open || picker.type_menu.is_some() {
        input.pointer = None;
    }
    let mut row = crate::ui::hstack()
        .w(actions.w)
        .h(if wrapped { 36.0 } else { actions.h })
        .px(PAD_X)
        .gap(8.0)
        .items_center();
    let mut bar = actions;
    if wrapped {
        let area = Rect::new(actions.x + PAD_X, actions.y + 3.0, track_w, 30.0);
        let track_hits = crate::ui::render_with_input(
            frame,
            ctx.basis,
            area,
            track,
            app.picker_ui_input_in(area),
        );
        for field in fields {
            let action = PickerPart::SearchField(field);
            if let Some(r) = track_hits.rect_of(&action) {
                hits.push(r, action);
            }
        }
        bar.y += 36.0;
        bar.h -= 36.0;
    } else {
        row = row.child(track);
    }
    let kind = picker.effective_type();
    let label = type_label(kind);
    let type_w = frame.measure(FontKind::Ui, app.fonts.ui_small, label) + 38.0;
    let body = picker.search_field == SearchField::Body;
    let type_button = crate::ui::widgets::FilterPill::new(label, PickerPart::ToggleSearchTypes)
        .active(kind.is_some() && !body)
        .opened(picker.type_menu.is_some())
        .disabled(body)
        .trailing(crate::ui::custom_tinted(
            (10.0, pill_h),
            p.text_muted,
            |frame, slot, clip, color| {
                icons::chevron(
                    frame,
                    center(slot),
                    5.0,
                    crate::icons::Direction::Down,
                    color,
                    clip,
                );
            },
        ))
        .build(ctx);
    row = row.child(type_button).child(crate::ui::hstack().flex_1());
    let scope = picker.scope_folder.as_deref();
    let max_pill2_w =
        (actions.w - 2.0 * PAD_X - type_w - 20.0 - if wrapped { 0.0 } else { track_w + 8.0 })
            .max(0.0);
    let fallback_pill2_x = actions.right() - PAD_X - max_pill2_w;
    if max_pill2_w >= 54.0 {
        let scope_text = match scope {
            Some(dir) => dir.to_owned(),
            None => match app.workspace_display_name() {
                Some(ws) => t!("workspace-search-dialog-scope-workspace", workspace = ws),
                None => t!("workspace-search-dialog-scope-all").to_owned(),
            },
        };
        let text_max = (max_pill2_w - 48.0).max(20.0);
        let shown = ellipsize(frame, &scope_text, app.fonts.ui_small, text_max).into_owned();
        let scope_active = scope.is_some();
        let fg2 = if scope_active {
            theme.controls.toggle.normal.foreground
        } else if folder_open {
            theme.controls.ghost.hover.foreground
        } else {
            p.text_muted
        };
        let emphasized = scope_active || folder_open;
        let lead_icon =
            crate::ui::custom_tinted((13.0, pill_h), fg2, move |frame, slot, clip, color| {
                icons::with_emphasized(emphasized, || {
                    icons::ui(
                        frame,
                        icons::UiIcon::Folder,
                        center(slot),
                        12.5,
                        color,
                        clip,
                    );
                });
            });
        let trailing: crate::ui::Node<'_, PickerPart> = if scope_active {
            crate::ui::widgets::IconButton::close(PickerPart::ClearFolderScope)
                .button_size(16.0)
                .icon_size(5.5)
                .color(fg2)
                .build(ctx)
        } else {
            crate::ui::custom_tinted((10.0, pill_h), fg2, move |frame, slot, clip, color| {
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
        let pill2_node =
            crate::ui::widgets::FilterPill::new(shown, PickerPart::ToggleFolderDropdown)
                .active(scope_active)
                .opened(folder_open)
                .height(pill_h)
                .max_width(max_pill2_w)
                .px(10.0)
                .gap(5.0)
                .leading(lead_icon)
                .trailing(trailing)
                .build(ctx);
        row = row.child(pill2_node);
    }

    let bar_hits = crate::ui::render_with_input(frame, ctx.basis, bar, row, input);
    for action in fields
        .map(PickerPart::SearchField)
        .into_iter()
        .chain([PickerPart::ToggleSearchTypes])
    {
        if let Some(r) = bar_hits.rect_of(&action) {
            hits.push(r, action);
        }
    }
    let pill2_x = if let Some(r) = bar_hits.rect_of(&PickerPart::ToggleFolderDropdown) {
        hits.push(r, PickerPart::ToggleFolderDropdown);
        r.x
    } else {
        fallback_pill2_x
    };
    // Push ClearFolderScope after ToggleFolderDropdown so it wins on overlap in HitMap::at.
    if let Some(r) = bar_hits.rect_of(&PickerPart::ClearFolderScope) {
        hits.push(r, PickerPart::ClearFolderScope);
    }
    pill2_x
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
    if (app.picker_indexing()
        || app.overlays.picker.notebook_cache.response.is_some() && app.quick_uses_notes())
        && app.overlays.picker.hits.is_empty()
    {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(parts.row_height));
        ui_text(
            frame,
            app,
            list.x + PAD_X + 6.0,
            row,
            t!("workspace-picker-indexing"),
            p.text_muted,
            list,
        );
        return;
    }

    if app.picker_lists_headings() {
        draw_heading_rows(app, frame, parts);
        return;
    }

    let scroll = drawn_scroll(app.overlays.picker.scroll);
    let items = &app.overlays.picker.hits;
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
            _ if app.overlays.picker.body_search_pending() => {
                t!("workspace-search-searching").to_owned()
            }
            _ if !app.overlays.picker.input.text().trim().is_empty() => {
                t!("workspace-picker-no-results").to_owned()
            }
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
            p.text_muted,
            list,
        );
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
    if i == app.overlays.picker.selected
        || app.overlays.picker.folder_dropdown_open
        || app.overlays.picker.type_menu.is_some()
    {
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

fn draw_footer(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &PickerParts,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) {
    let footer = parts.footer;
    use crate::ui::{Sizable, Widget};

    if footer.h <= 0.0 {
        return;
    }
    let p = &app.palette;
    let theme = &p.popup_ui;
    let ctx = app.ui_ctx(theme);
    frame.rect_clipped(
        Rect::new(footer.x + 1.0, footer.y, footer.w - 2.0, 1.0),
        theme.divider,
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
    let hints = [
        ("↑↓", t!("workspace-search-dialog-footer-select")),
        ("↵", enter),
        ("⌘↵", t!("workspace-search-dialog-footer-new-tab")),
    ];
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
        if picker.notebook_cache.response.is_some() {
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
    let right = if app.search_preview_area(parts).is_some() {
        preview::button(app, frame, footer, hits) - 10.0
    } else {
        footer.right() - PAD_X
    };
    let mut x = footer.x + PAD_X;
    let reserved = status.map_or(0.0, |s| {
        frame.measure(FontKind::Ui, app.fonts.ui_small, s) + 16.0
    });
    for &(key, desc) in &hints[..if can_open_tab { 3 } else { 2 }] {
        let key_w = frame.measure(FontKind::Ui, app.fonts.ui_small, key) + 8.0;
        let desc_w = frame.measure(FontKind::Ui, app.fonts.ui_small, desc);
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
                    .text_size(app.fonts.ui_small)
                    .line_height(footer.h)
                    .color(p.text_muted)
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
    // Push background regions first; HitMap::at evaluates in reverse push order.
    pop_hits.push(card, PickerPart::DismissFolderDropdown);
    pop_hits.push(pop, PickerPart::FolderDropdownNoop);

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
        let focused = app.focus == Focus::Picker;
        let placeholder = t!("workspace-search-dialog-scope-search-placeholder");
        draw_bar_field(app, frame, field_rect, folder_query, placeholder, focused)
    };
    pop_hits.push(search_bar, PickerPart::FolderDropdownInput);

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

    if options_len == 0 && !folder_query.text().trim().is_empty() {
        let row = Rect::new(list.x, list.y, list.w, list.h.min(FOLDER_POPOVER_ROW_H));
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

    let theme = &p.popup_ui;
    let ctx = app.ui_ctx(theme);
    let first = (scroll / FOLDER_POPOVER_ROW_H).floor().max(0.0) as usize;
    let end = (((scroll + list.h) / FOLDER_POPOVER_ROW_H).ceil().max(0.0) as usize).min(total_rows);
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

        for idx in first..end {
            let part = PickerPart::SelectFolderOption(idx);
            let selected = idx == app.overlays.picker.folder_selected;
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
            let check_w = if is_current { 22.0 } else { 10.0 };
            let room = (row_slot_w - check_w - 28.0).max(0.0);
            let shown = ellipsize(frame, &label_text, app.fonts.ui_small, room).into_owned();
            let icon_color = if is_current { p.accent } else { p.text_muted };
            let leading = crate::ui::custom((14.0, row_slot_h), move |frame, slot, clip| {
                icons::with_emphasized(is_current, || {
                    icons::ui(frame, icon, center(slot), 13.0, icon_color, clip);
                });
            });
            let mut item = crate::ui::widgets::ListItem::new(shown, part)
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
        for idx in first..end {
            let part = PickerPart::SelectFolderOption(idx);
            if let Some(hit_rect) = list_hits.rect_of(&part) {
                let clipped_hit = hit_rect.intersect(list);
                if clipped_hit.w > 0.0 && clipped_hit.h > 0.0 {
                    pop_hits.push(clipped_hit, part);
                }
            }
        }
    }

    // Re-add the outer pill trigger last so clicking it again closes the dropdown.
    if let Some(r) = toggle_rect {
        pop_hits.push(r, PickerPart::ToggleFolderDropdown);
    }
    *hits = pop_hits;
    caret
}

fn type_label(kind: Option<SearchGroup>) -> &'static str {
    match kind {
        Some(SearchGroup::Documents) => t!("workspace-search-dialog-only-documents"),
        Some(SearchGroup::Attachments) => t!("workspace-search-dialog-only-attachments"),
        _ => t!("workspace-search-dialog-all-types"),
    }
}

fn draw_types(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    selected: usize,
    hits: &mut plinth_cpui::HitMap<PickerPart>,
) {
    let Some(anchor) = hits.rect_of(&PickerPart::ToggleSearchTypes) else {
        return;
    };
    let p = &app.palette;
    let w = Picker::TYPES
        .map(|kind| frame.measure(FontKind::Ui, app.fonts.ui, type_label(kind)))
        .into_iter()
        .fold(108.0, f32::max)
        + 28.0;
    let h = 28.0;
    let pop = Rect::new(
        anchor.x.min(card.right() - w - 8.0),
        anchor.bottom() + 5.0,
        w,
        h * 3.0 + 8.0,
    );
    let inner_r = p.popup_ui.row_radius;
    let pop_r = p.nested_radius(inner_r, 4.0);
    draw_card(frame, p, pop, pop_r, p.popup_bg);
    hits.clear();
    // Push the backdrop dismiss region before the menu rows so rows win on overlap.
    hits.push(card, PickerPart::ToggleSearchTypes);
    for (i, kind) in Picker::TYPES.into_iter().enumerate() {
        let row = Rect::new(pop.x + 4.0, pop.y + 4.0 + h * i as f32, w - 8.0, h);
        if i == selected || app.picker_hovered(row, pop) {
            frame.rounded(row, p.selected_inactive, inner_r);
        }
        let fg = if app.overlays.picker.search_type == kind {
            p.accent
        } else {
            p.text
        };
        ui_text(frame, app, row.x + 10.0, row, type_label(kind), fg, pop);
        hits.push(row, PickerPart::SearchType(kind));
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
            SearchGroup::Documents => t!("workspace-search-dialog-documents"),
            SearchGroup::Attachments => t!("workspace-search-dialog-attachments"),
            SearchGroup::Other => t!("workspace-search-dialog-other"),
        };
        let baseline = ui_baseline(app, header, app.fonts.ui_small);
        frame.text_faux(
            FontKind::Ui,
            Faux {
                bold: false,
                italic: false,
                weight: Some(500),
            },
            app.fonts.ui_small,
            row.x + PAD_X + 3.0,
            baseline,
            label,
            p.text_muted,
            clip,
        );
        if section.more {
            let more = t!("workspace-search-dialog-show-all");
            let width = frame.measure(FontKind::Ui, app.fonts.ui_small, more) + 16.0;
            let r = Rect::new(header.right() - width - PAD_X, header.y, width, header.h);
            if app.picker_hovered(r, clip) {
                frame.rect_clipped(
                    r.inset(0.0, 1.0),
                    p.popup_ui.controls.ghost.hover.background,
                    5.0,
                    clip,
                );
            }
            ui_text_small(frame, app, r.x + 8.0, r, more, p.accent, clip);
            hits.push(
                r.intersect(clip),
                PickerPart::SearchType(Some(section.group)),
            );
        }
    }
}

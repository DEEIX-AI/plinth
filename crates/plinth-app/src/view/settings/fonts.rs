//! 字体链与本地字体库。应用前用同一句样文比较常规体和回退字形。

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect, find_installed_family, installed_fonts};

use super::super::*;
use super::widgets;
use crate::app::Focus;
use crate::app::settings::{FontFilter, missing_count};
use crate::icons::Direction;
use crate::layout::{FontSubpageLayout, Setting, SettingsLayout, settings_thumb};

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    _layout: &SettingsLayout,
    sub: &FontSubpageLayout,
) -> Option<Rect> {
    let chain = app.active_font_chain();
    let clip = sub.scroll_body;
    let caret = frame.within(sub.body, |frame| {
        draw_chain_summary(app, frame, sub, &chain);
        let caret = draw_catalog_section(app, frame, sub, sub.body);
        frame.within(clip, |frame| {
            if !sub.chain_rows.is_empty() {
                draw_chain_section(app, frame, sub, &chain, clip);
            }
            if let Some(state) = app.settings.font_subpage() {
                draw_catalog_rows(app, frame, sub, state, clip);
            }
        });
        caret
    });

    let thumb = settings_thumb(clip, app.settings.scroll, sub.max_scroll());
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        sub.setting.scroll_key(),
        app.settings.scroll,
        thumb.map(|_| clip),
    );
    if let Some(thumb) = thumb {
        let color = look.color(app.palette.scrollbar, app.palette.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }
    caret.filter(|r| r.bottom() >= sub.body.y && r.y <= sub.body.bottom())
}

fn draw_chain_summary(app: &App, frame: &mut Frame<'_>, sub: &FontSubpageLayout, chain: &[String]) {
    let p = &app.palette;
    let rect = sub.chain_summary;
    let clip = sub.body;
    let left = rect.x + 6.0;
    if chain.is_empty() {
        let hint = truncate_end(
            frame,
            t!("settings-font-chain-empty"),
            app.fonts.ui_small,
            rect.w - 12.0,
        );
        ui_text_small(frame, app, left, rect, &hint, p.text_muted, clip);
        return;
    }
    let expanded = !sub.chain_rows.is_empty();
    let hovered = widgets::hovered_rect(app, rect, clip, None);
    let colors = p.controls().ghost.resolve(true, hovered, false);
    frame.rect_clipped(rect, colors.background, RADIUS_ROW, clip);
    let action = if expanded {
        t!("settings-font-chain-collapse")
    } else {
        t!("settings-font-chain-manage")
    };
    let right = rect.right() - 22.0 - frame.measure(FontKind::Ui, app.fonts.ui_small, action);
    let caption = t!("settings-font-chain-count", count = chain.len().to_string());
    let x = ui_text_small(frame, app, left, rect, &caption, p.text_muted, clip) + 10.0;
    let joined = chain.join("  →  ");
    let summary = truncate_end(
        frame,
        &joined,
        app.fonts.ui_small,
        (right - x - 12.0).max(0.0),
    );
    ui_text_small(frame, app, x, rect, &summary, colors.foreground, clip);
    ui_text_small(frame, app, right, rect, action, colors.foreground, clip);
    icons::chevron(
        frame,
        (rect.right() - 10.0, center(rect).1),
        6.0,
        if expanded {
            Direction::Up
        } else {
            Direction::Down
        },
        colors.foreground,
        clip,
    );
}

fn draw_chain_section(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    chain: &[String],
    clip: Rect,
) {
    let p = &app.palette;
    frame.rect_clipped(sub.chain_card, widgets::canvas_bg(p), 0.0, clip);
    let divider = widgets::row_divider(p);
    for &sep in &sub.chain_separators {
        frame.rect_clipped(sep, divider, 0.0, clip);
    }

    if sub.chain_preview.bottom() >= clip.y && sub.chain_preview.y <= clip.bottom() {
        let (kind, size, bold) = match sub.setting {
            Setting::UiFont => (FontKind::Ui, 14.0, false),
            Setting::BodyFont => (FontKind::Body, 14.5, false),
            Setting::HeadingFont => (FontKind::Heading, 16.0, true),
            _ => (FontKind::Mono, 13.0, false),
        };
        let Some(state) = app.settings.font_subpage() else {
            return;
        };
        let sample = state.specimen();
        let preview_room =
            (sub.reset_button.x - 12.0 - (sub.chain_preview.x + SETTINGS_INSET)).max(0.0);
        let specimen_rect = Rect::new(
            sub.chain_preview.x + SETTINGS_INSET,
            sub.chain_preview.y,
            preview_room,
            sub.chain_preview.h,
        );
        let metrics = frame.metrics(kind, size);
        let baseline = baseline_in(specimen_rect, metrics.ascent, metrics.descent);
        let shown = ellipsize(frame, sample, size, specimen_rect.w);
        frame.text_faux(
            kind,
            Faux {
                bold,
                italic: false,
                weight: None,
            },
            size,
            specimen_rect.x,
            baseline,
            &shown,
            widgets::title_color(p),
            specimen_rect.intersect(clip),
        );

        widgets::button_sized(
            app,
            frame,
            sub.reset_button,
            t!("settings-font-reset"),
            app.fonts.ui_small,
            ButtonRole::Normal,
            true,
            clip,
        );
    }

    let len = chain.len();
    for (i, (entry, row_layout)) in chain.iter().zip(&sub.chain_rows).enumerate() {
        let row = row_layout.row;
        if row.bottom() < clip.y || row.y > clip.bottom() {
            continue;
        }
        let rank_label = format!("#{}", i + 1);
        let rank_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &rank_label) + 12.0;
        let rank_rect = Rect::new(
            row.x + SETTINGS_INSET,
            row.y + (row.h - 20.0) / 2.0,
            rank_w,
            20.0,
        );
        draw_rank_pill(app, frame, rank_rect, &rank_label, i == 0, clip);

        draw_chain_icon_btn(
            app,
            frame,
            row_layout.up,
            i > 0,
            clip,
            |frame, center, color, clip| {
                icons::chevron(frame, center, 6.0, Direction::Up, color, clip);
            },
        );
        draw_chain_icon_btn(
            app,
            frame,
            row_layout.down,
            i + 1 < len,
            clip,
            |frame, center, color, clip| {
                icons::chevron(frame, center, 6.0, Direction::Down, color, clip);
            },
        );
        draw_chain_icon_btn(
            app,
            frame,
            row_layout.remove,
            true,
            clip,
            |frame, center, color, clip| {
                icons::close(frame, center, 6.0, color, clip);
            },
        );

        let name_x = rank_rect.right() + 10.0;
        let name_room = (row_layout.up.x - 10.0 - name_x).max(0.0);
        let installed = installed_fonts();
        let latin_name = find_installed_family(entry)
            .and_then(|idx| installed.get(idx))
            .is_none_or(|fam| fam.latin);
        draw_family_label(
            app,
            frame,
            entry,
            latin_name,
            name_x,
            row,
            name_room,
            widgets::title_color(p),
            clip,
        );
    }
}

fn draw_rank_pill(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    primary: bool,
    clip: Rect,
) {
    let p = &app.palette;
    let radius = rect.h / 2.0;
    if primary {
        frame.rect_clipped(
            rect,
            p.accent.alpha(if p.dark { 0.18 } else { 0.11 }),
            radius,
            clip,
        );
        let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, radius);
        frame.stroke(&outline, 1.0, p.accent.alpha(0.38), clip);
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, label);
        let x = rect.x + ((rect.w - w) / 2.0).max(0.0);
        ui_text_small(frame, app, x, rect, label, p.accent, clip);
    } else {
        widgets::badge(app, frame, rect, label, widgets::BadgeTone::Neutral, clip);
    }
}

fn draw_chain_icon_btn(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    enabled: bool,
    clip: Rect,
    icon: impl FnOnce(&mut Frame<'_>, (f32, f32), Color, Rect),
) {
    let p = &app.palette;
    let hovered = enabled && widgets::hovered_rect(app, rect, clip, None);
    if hovered {
        frame.rect_clipped(rect, p.hover_fill(), RADIUS_ROW, clip);
    }
    let color = if !enabled {
        p.text_dim.alpha(p.text_dim.a * 0.35)
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    icon(frame, center(rect), color, clip);
}

fn draw_catalog_section(
    app: &mut App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    clip: Rect,
) -> Option<Rect> {
    let p = &app.palette;
    widgets::card_surface(frame, p, sub.catalog_card, clip);

    let search_focused = app.focus == Focus::FontSearch;
    let mut search_field = std::mem::take(&mut app.settings.font_subpage_mut()?.search);
    let caret = widgets::search_field(
        app,
        frame,
        &mut search_field,
        widgets::SearchField {
            palette: &app.palette,
            rect: sub.search,
            placeholder: t!("settings-font-search-placeholder"),
            focused: search_focused,
            clear: sub.search_clear,
            trailing_limit: sub.search.right() - 8.0,
        },
    );
    app.settings.font_subpage_mut()?.search = search_field;
    let sample_caret = draw_sample_field(app, frame, sub, clip);
    let caret = sample_caret.or(caret);
    let state = app.settings.font_subpage()?;
    draw_catalog_controls(app, frame, sub, state, clip);
    frame.rect_clipped(
        sub.catalog_toolbar_sep,
        widgets::row_divider(&app.palette),
        0.0,
        clip,
    );
    caret
}

fn draw_catalog_controls(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    state: &crate::app::settings::FontSubpageState,
    clip: Rect,
) {
    let p = &app.palette;
    let filters = &state.filters;
    for &(facet, rect) in &sub.facet_rects {
        let selection = filters.selected(facet);
        let expanded = app.font_facet_open(facet);
        let label = selection.map_or_else(|| facet.label(), FontFilter::label);
        draw_filter(
            app,
            frame,
            rect,
            label,
            selection.is_some() || expanded,
            Some(if expanded {
                Direction::Up
            } else {
                Direction::Down
            }),
            clip,
        );
    }
    for &(filter, rect) in &sub.filter_rects {
        draw_filter(
            app,
            frame,
            rect,
            filter.label(),
            filters.active(filter),
            None,
            clip,
        );
    }
    let count = t!(
        "settings-font-results",
        count = sub.catalog_rows.len().to_string()
    );
    ui_text_small(
        frame,
        app,
        sub.count.x,
        sub.count,
        &count,
        p.text_muted,
        clip,
    );
    widgets::button_sized(
        app,
        frame,
        sub.refresh,
        t!("settings-font-refresh"),
        app.fonts.ui_small,
        ButtonRole::Normal,
        true,
        clip,
    );

    if let (Some(err_rect), Some(err)) = (sub.custom_error_rect, state.custom_error.as_deref()) {
        let shown = ellipsize(frame, err, app.fonts.ui_small, err_rect.w);
        ui_text_small(frame, app, err_rect.x, err_rect, &shown, p.error, clip);
    }
}

fn draw_catalog_rows(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    state: &crate::app::settings::FontSubpageState,
    clip: Rect,
) {
    let p = &app.palette;
    let divider = widgets::row_divider(p);
    for &sep in &sub.catalog_separators {
        frame.rect_clipped(sep, divider, 0.0, clip);
    }

    if sub.catalog_rows.is_empty() {
        let empty = sub.empty_row;
        let msg = truncate_end(
            frame,
            t!("settings-font-catalog-empty"),
            app.fonts.ui_small,
            empty.w,
        );
        ui_text_small(
            frame,
            app,
            empty.x,
            empty,
            &msg,
            widgets::desc_color(p),
            clip,
        );
        return;
    }

    let installed = installed_fonts();
    for &(installed_idx, row) in &sub.catalog_rows {
        if row.bottom() < clip.y || row.y > clip.bottom() {
            continue;
        }
        let Some(family) = installed.get(installed_idx) else {
            continue;
        };
        let rank = app.active_font_chain_position(&family.name);
        let hovered = widgets::hovered_rect(app, row, clip, None);
        if hovered {
            frame.rect_clipped(row, p.hover_fill(), RADIUS_ROW, clip);
        } else if rank.is_some() {
            frame.rect_clipped(
                row,
                p.accent.alpha(if p.dark { 0.12 } else { 0.07 }),
                RADIUS_ROW,
                clip,
            );
        }

        let title = Rect::new(
            row.x + SETTINGS_INSET,
            row.y + 5.0,
            row.w - SETTINGS_INSET * 2.0,
            24.0,
        );
        let specimen = Rect::new(title.x, title.bottom(), title.w, 31.0);
        let mut left = title.x;
        if let Some(pos) = rank {
            let label = format!("#{}", pos + 1);
            let pill_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &label) + 12.0;
            let pill = Rect::new(left, title.y + 2.0, pill_w, 20.0);
            draw_rank_pill(app, frame, pill, &label, pos == 0, clip);
            left = pill.right() + 8.0;
        }
        let mut right = title.right();
        let sample = state.specimen();
        let missing = missing_count(family, sample);
        if missing > 0 {
            let label = t!("settings-font-missing", count = missing.to_string());
            let width = frame.measure(FontKind::Ui, app.fonts.ui_small, &label);
            right -= width;
            ui_text_small(frame, app, right, title, &label, p.text_muted, clip);
            right -= 10.0;
        }
        let style = state
            .profiles
            .get(installed_idx)
            .and_then(|profile| profile.style());
        for tag in [
            style.map(FontFilter::label),
            family.monospace.then(|| t!("settings-font-tag-mono")),
            family.serif.then(|| t!("settings-font-tag-serif")),
        ]
        .into_iter()
        .flatten()
        {
            let w = frame.measure(FontKind::Ui, app.fonts.ui_small, tag) + 12.0;
            if right - left < w + 134.0 {
                break;
            }
            let badge = Rect::new(right - w, title.y + 2.0, w, 20.0);
            widgets::badge(app, frame, badge, tag, widgets::BadgeTone::Neutral, clip);
            right = badge.x - 6.0;
        }

        let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;
        let (name, alias) = match family.localized_name.as_deref() {
            Some(loc) if zh => (loc, Some(family.name.as_str())),
            other => (family.name.as_str(), other),
        };
        let shown = truncate_end(frame, name, app.fonts.ui, (right - left - 4.0).max(0.0));
        let end = ui_text(
            frame,
            app,
            left,
            title,
            &shown,
            widgets::title_color(p),
            clip,
        );
        if let Some(alias) = alias
            && right - end > 76.0
        {
            let alt = truncate_end(frame, alias, app.fonts.ui_small, right - end - 12.0);
            ui_text_small(frame, app, end + 8.0, title, &alt, p.text_muted, clip);
        }

        let size = app.fonts.ui + 3.0;
        let metrics = frame.metrics(FontKind::Ui, size);
        let baseline = baseline_in(specimen, metrics.ascent, metrics.descent);
        // 始终为操作图标保留空间，悬停时样文字宽不变。
        let area = Rect::new(
            specimen.x,
            specimen.y,
            (specimen.w - 26.0).max(0.0),
            specimen.h,
        );
        let point = (specimen.right() - 8.0, center(specimen).1);
        let ink = if hovered { p.text } else { p.text_muted };
        match (rank, hovered) {
            (Some(_), true) => icons::close(frame, point, 8.0, ink, clip),
            (Some(_), false) => icons::check(frame, point, 4.5, ink, clip),
            (None, _) => icons::plus(frame, point, 9.0, ink, clip),
        }
        frame.text_family_with_fallback(
            &family.name,
            size,
            area.x,
            baseline,
            sample,
            p.text,
            widgets::desc_color(p),
            area.intersect(clip),
        );
    }
}

fn draw_sample_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    clip: Rect,
) -> Option<Rect> {
    let p = &app.palette;
    let r = sub.sample;
    let state = app.settings.font_subpage_mut()?;
    let placeholder = state.default_sample();
    let mut field = std::mem::take(&mut state.sample);
    let focused = app.focus == Focus::FontSample;
    let hovered = widgets::hovered_rect(app, r, clip, None);
    frame.rect_clipped(r, widgets::pill_bg(p, hovered), RADIUS_ROW, clip);
    if focused {
        let outline = icons::rounded_outline(r.x, r.y, r.w, r.h, RADIUS_ROW);
        frame.stroke(&outline, 1.0, p.accent, clip);
    }
    let start = ui_text_small(
        frame,
        app,
        r.x + 10.0,
        r,
        t!("settings-font-sample-label"),
        p.text_muted,
        clip,
    ) + 12.0;
    let mut end = r.right() - 10.0;
    if let Some(clear) = sub.sample_clear {
        widgets::close_button(app, frame, clear, 8.0, clip, None);
        end = clear.x - 4.0;
    } else if !focused {
        let hint = t!("settings-font-sample-hint");
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, hint);
        if end - start - w > frame.measure(FontKind::Ui, app.fonts.ui, placeholder) + 14.0 {
            ui_text_small(frame, app, end - w, r, hint, widgets::desc_color(p), clip);
            end -= w + 10.0;
        }
    }
    let rect = Rect::new(start, r.y, (end - start).max(0.0), r.h);
    let caret = fields::draw_bar_field(app, frame, rect, &mut field, placeholder, focused);
    app.settings.font_subpage_mut()?.sample = field;
    caret
}

#[allow(clippy::too_many_arguments)]
fn draw_filter(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    direction: Option<Direction>,
    clip: Rect,
) {
    let hovered = widgets::hovered_rect(app, rect, clip, None);
    let colors = app
        .palette
        .controls()
        .filter_button(active)
        .resolve(true, hovered, false);
    frame.rect_clipped(rect, colors.background, RADIUS_ROW, clip);
    let trailing = if direction.is_some() { 18.0 } else { 8.0 };
    let room = (rect.w - trailing - 6.0).max(0.0);
    let shown = truncate_end(frame, label, app.fonts.ui_small, room);
    let x = rect.x
        + 6.0
        + ((room - frame.measure(FontKind::Ui, app.fonts.ui_small, &shown)) / 2.0).max(0.0);
    ui_text_small(
        frame,
        app,
        x,
        rect,
        &shown,
        colors.foreground,
        rect.intersect(clip),
    );
    if let Some(dir) = direction {
        icons::chevron(
            frame,
            (rect.right() - 11.0, center(rect).1),
            6.0,
            dir,
            colors.foreground,
            clip,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_family_label(
    app: &App,
    frame: &mut Frame<'_>,
    family: &str,
    use_family_font: bool,
    x: f32,
    row: Rect,
    max_w: f32,
    color: Color,
    clip: Rect,
) -> f32 {
    let label = family;
    let shown = if label.contains(['/', '\\']) {
        ellipsize(frame, label, app.fonts.ui, max_w)
    } else {
        truncate_end(frame, label, app.fonts.ui, max_w)
    };
    if use_family_font {
        let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
        let y = baseline_in(row, metrics.ascent, metrics.descent);
        frame.text_family(family, app.fonts.ui, x, y, &shown, color, clip)
    } else {
        ui_text(frame, app, x, row, &shown, color, clip)
    }
}

//! 外观页「字体与降级链」二级页面的简化绘制（Obsidian 风格清单 + 渐进展开的降级链预览）。

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect, find_installed_family, installed_fonts};

use super::super::*;
use super::widgets;
use crate::app::Focus;
use crate::app::settings::FontFilter;
use crate::field::TextField;
use crate::icons::Direction;
use crate::layout::fonts::FONT_CATALOG_ROW_H;
use crate::layout::{FontSubpageLayout, Setting, SettingsLayout, SettingsPart, settings_thumb};

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    _layout: &SettingsLayout,
    sub: &FontSubpageLayout,
) -> Option<Rect> {
    let chain = app.font_chain_for(sub.setting);
    let clip = sub.scroll_body;
    let mut caret = frame.within(clip, |frame| {
        draw_chain_section(app, frame, sub, &chain, clip);
        draw_catalog_section(app, frame, sub, clip)
    });

    let thumb = settings_thumb(clip, app.settings.scroll, sub.max_scroll());
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        sub.setting as u64,
        app.settings.scroll,
        thumb.map(|_| clip),
    );
    if let Some(thumb) = thumb {
        let color = look.color(app.palette.scrollbar, app.palette.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }
    caret = caret.filter(|r| r.bottom() >= clip.y && r.y <= clip.bottom());
    caret
}

fn draw_chain_section(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &FontSubpageLayout,
    chain: &[String],
    clip: Rect,
) {
    let p = &app.palette;
    if chain.is_empty() {
        if let Some(hint_rect) = sub.empty_hint
            && hint_rect.bottom() >= clip.y
            && hint_rect.y <= clip.bottom()
        {
            let msg = truncate_end(
                frame,
                t!("settings-font-chain-empty"),
                app.fonts.ui,
                hint_rect.w,
            );
            ui_text(
                frame,
                app,
                hint_rect.x,
                hint_rect,
                &msg,
                widgets::desc_color(p),
                clip,
            );
        }
        return;
    }

    widgets::card_surface(frame, p, sub.chain_card, clip);
    let inner_r = (SETTINGS_CARD_RADIUS - 1.0).max(0.0);
    frame.rect_corners(
        sub.chain_preview.inset(1.0, 0.0),
        widgets::canvas_bg(p),
        [inner_r, inner_r, 0.0, 0.0],
        clip,
    );
    let divider = widgets::row_divider(p);
    for &sep in &sub.chain_separators {
        frame.rect_clipped(sep, divider, 0.0, clip);
    }

    if sub.chain_preview.bottom() >= clip.y && sub.chain_preview.y <= clip.bottom() {
        let (kind, size, bold, sample) = match sub.setting {
            Setting::UiFont => (FontKind::Ui, 14.0, false, "界面排版 · Workspace 0123"),
            Setting::BodyFont => (
                FontKind::Body,
                14.5,
                false,
                "春江潮水连海平 · Typography 0123",
            ),
            Setting::HeadingFont => (FontKind::Heading, 16.0, true, "章节标题 Heading · 2026"),
            _ => (
                FontKind::Mono,
                13.0,
                false,
                "fn fallback(f: &Font) -> Glyph { 0 != O }",
            ),
        };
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

        let reset_hovered = app.settings.hover == Some(SettingsPart::FontChainReset);
        widgets::button_sized(
            app,
            frame,
            sub.reset_button,
            t!("settings-font-reset"),
            app.fonts.ui_small,
            ButtonRole::Normal,
            true,
            reset_hovered,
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
            SettingsPart::FontChainUp(i),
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
            SettingsPart::FontChainDown(i),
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
            SettingsPart::FontChainRemove(i),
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
    part: SettingsPart,
    enabled: bool,
    clip: Rect,
    icon: impl FnOnce(&mut Frame<'_>, (f32, f32), Color, Rect),
) {
    let p = &app.palette;
    let hovered = enabled && app.settings.hover == Some(part);
    if hovered {
        frame.rect_clipped(rect, p.hover, RADIUS_ROW, clip);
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
    let clear_hovered = app.settings.hover == Some(SettingsPart::FontCatalogSearchClear);
    let mut search_field = app
        .settings
        .font_subpage_mut()
        .map(|s| std::mem::take(&mut s.search))
        .unwrap_or_else(|| TextField::with_text("", false));
    let caret = widgets::search_field(
        app,
        frame,
        sub.search,
        &mut search_field,
        t!("settings-font-search-placeholder"),
        search_focused,
        sub.search_clear,
        clear_hovered,
        sub.search.right() - 8.0,
    );
    if let Some(s) = app.settings.font_subpage_mut() {
        s.search = search_field;
    }

    let active_filter = app
        .settings
        .font_subpage()
        .map_or(FontFilter::All, |s| s.filter);
    let hovered_filter = match app.settings.hover {
        Some(SettingsPart::FontCatalogFilter(f)) => Some(f.index()),
        _ => None,
    };
    let segs: Vec<Rect> = sub.filter_rects.iter().map(|(_, r)| *r).collect();
    let labels: Vec<&str> = sub.filter_rects.iter().map(|(f, _)| f.label()).collect();
    widgets::segmented_pills(
        app,
        frame,
        sub.filter_track,
        &segs,
        &labels,
        active_filter.index(),
        hovered_filter,
        None,
        clip,
    );
    let refresh_hovered = app.settings.hover == Some(SettingsPart::FontCatalogRefresh);
    widgets::button_sized(
        app,
        frame,
        sub.refresh,
        t!("settings-font-refresh"),
        app.fonts.ui_small,
        ButtonRole::Normal,
        true,
        refresh_hovered,
        clip,
    );

    let custom_error = app
        .settings
        .font_subpage()
        .and_then(|s| s.custom_error.clone());
    if let (Some(err_rect), Some(err)) = (sub.custom_error_rect, custom_error) {
        let shown = ellipsize(frame, &err, app.fonts.ui_small, err_rect.w);
        ui_text_small(frame, app, err_rect.x, err_rect, &shown, p.error, clip);
    }

    let divider = widgets::row_divider(p);
    frame.rect_clipped(sub.catalog_toolbar_sep, divider, 0.0, clip);
    for &sep in &sub.catalog_separators {
        frame.rect_clipped(sep, divider, 0.0, clip);
    }

    if sub.catalog_rows.is_empty() {
        let empty = Rect::new(
            sub.catalog_card.x + SETTINGS_INSET,
            sub.catalog_toolbar_sep.bottom(),
            (sub.catalog_card.w - SETTINGS_INSET * 2.0).max(0.0),
            FONT_CATALOG_ROW_H,
        );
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
        return caret;
    }

    let installed = installed_fonts();
    for &(installed_idx, row) in &sub.catalog_rows {
        if row.bottom() < clip.y || row.y > clip.bottom() {
            continue;
        }
        let Some(family) = installed.get(installed_idx) else {
            continue;
        };
        let rank = app.font_chain_position(sub.setting, &family.name);
        let hovered = app.settings.hover == Some(SettingsPart::FontCatalogRow(installed_idx));
        if hovered {
            frame.rect_clipped(row, p.hover, RADIUS_ROW, clip);
        } else if rank.is_some() {
            frame.rect_clipped(
                row,
                p.accent.alpha(if p.dark { 0.12 } else { 0.07 }),
                RADIUS_ROW,
                clip,
            );
        }

        let mut name_x = row.x + SETTINGS_INSET;
        if let Some(pos) = rank {
            let label = format!("#{}", pos + 1);
            let pill_w = frame.measure(FontKind::Ui, app.fonts.ui_small, &label) + 12.0;
            let pill = Rect::new(name_x, row.y + (row.h - 20.0) / 2.0, pill_w, 20.0);
            draw_rank_pill(app, frame, pill, &label, pos == 0, clip);
            name_x = pill.right() + 10.0;
        }

        let mut right_edge = row.right() - SETTINGS_INSET;
        for (flag, tag, tone) in [
            (
                family.monospace,
                t!("settings-font-tag-mono"),
                widgets::BadgeTone::Neutral,
            ),
            (
                family.cjk,
                t!("settings-font-tag-cjk"),
                widgets::BadgeTone::Accent,
            ),
        ] {
            if !flag {
                continue;
            }
            let badge_w = frame.measure(FontKind::Ui, app.fonts.ui_small, tag) + 12.0;
            if (right_edge - name_x) > badge_w + 80.0 {
                let badge = Rect::new(
                    right_edge - badge_w,
                    row.y + (row.h - 19.0) / 2.0,
                    badge_w,
                    19.0,
                );
                widgets::badge(app, frame, badge, tag, tone, clip);
                right_edge = badge.x - 6.0;
            }
        }

        let name_room = (right_edge - name_x - 8.0).max(0.0);
        let zh = plinth_i18n::locale() == plinth_i18n::Locale::ZhCn;
        let (primary_label, secondary_label, use_family_font) = match &family.localized_name {
            Some(loc) if zh => (loc.as_str(), Some(family.name.as_str()), family.cjk),
            Some(loc) => (family.name.as_str(), Some(loc.as_str()), family.latin),
            None => (family.name.as_str(), None, family.latin),
        };
        let end_x = draw_catalog_primary(
            app,
            frame,
            &family.name,
            primary_label,
            use_family_font,
            name_x,
            row,
            name_room,
            widgets::title_color(p),
            clip,
        );
        if let Some(alt) = secondary_label {
            let gap = 8.0;
            let alt_room = (right_edge - (end_x + gap)).max(0.0);
            if alt_room >= 56.0 {
                let shown_alt = truncate_end(frame, alt, app.fonts.ui_small, alt_room);
                ui_text_small(frame, app, end_x + gap, row, &shown_alt, p.text_muted, clip);
            }
        } else if family.cjk && family.name.is_ascii() && end_x + 48.0 <= right_edge {
            let sample = "  永字";
            let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
            let y = baseline_in(row, metrics.ascent, metrics.descent);
            frame.text_family(
                &family.name,
                app.fonts.ui,
                end_x,
                y,
                sample,
                p.text_muted,
                clip,
            );
        }
    }
    caret
}

#[allow(clippy::too_many_arguments)]
fn draw_catalog_primary(
    app: &App,
    frame: &mut Frame<'_>,
    family: &str,
    label: &str,
    use_family_font: bool,
    x: f32,
    row: Rect,
    max_w: f32,
    color: Color,
    clip: Rect,
) -> f32 {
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

#[allow(clippy::too_many_arguments)]
fn draw_family_label(
    app: &App,
    frame: &mut Frame<'_>,
    family: &str,
    latin: bool,
    x: f32,
    row: Rect,
    max_w: f32,
    color: Color,
    clip: Rect,
) -> f32 {
    draw_catalog_primary(
        app, frame, family, family, latin, x, row, max_w, color, clip,
    )
}

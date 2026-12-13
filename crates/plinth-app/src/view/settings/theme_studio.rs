//! 「主题工作室」二级页面的绘制：实时文档微缩预览、分层配方、全 token 编辑与同步 TOML 源码编辑器。

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect};

use super::super::*;
use super::widgets;
use crate::app::Focus;
use crate::app::settings::theme_studio::{ThemeStudioPart, ThemeStudioTab};
use crate::icons::Direction;
use crate::layout::theme_studio::{StudioRow, ThemeStudioLayout, swatch_rect};
use crate::layout::{Setting, SettingsLayout, SettingsPart, settings_thumb};

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    _layout: &SettingsLayout,
    sub: &ThemeStudioLayout,
) -> Option<Rect> {
    let clip = sub.scroll_body;
    let mut caret = frame.within(clip, |frame| {
        draw_preview_banner(app, frame, sub.preview_card, clip);
        draw_top_controls(app, frame, sub, clip);
        draw_content(app, frame, sub, clip)
    });

    let thumb = settings_thumb(clip, app.settings.scroll, sub.max_scroll());
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        Setting::ThemeStudio as u64,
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

fn draw_preview_banner(app: &App, frame: &mut Frame<'_>, card: Rect, clip: Rect) {
    if card.bottom() < clip.y || card.y > clip.bottom() {
        return;
    }
    let Some(studio) = app.settings.theme_studio() else {
        return;
    };
    let theme = studio
        .preview_theme
        .as_deref()
        .unwrap_or(app.active_theme.as_ref());
    let Some(variant) = theme.variant(studio.draft.dark) else {
        widgets::card_surface(frame, &app.palette, card, clip);
        return;
    };
    let p = &variant.palette;
    let c = &variant.colors;
    let s = &variant.style;

    frame.rect_clipped(card, p.editor_bg, SETTINGS_CARD_RADIUS, clip);
    let outline = icons::rounded_outline(card.x, card.y, card.w, card.h, SETTINGS_CARD_RADIUS);
    frame.stroke(&outline, 1.0, p.border, clip);

    // 左侧微缩侧栏条
    let sb_w = 56.0;
    let sb_rect = Rect::new(card.x + 1.0, card.y + 1.0, sb_w, (card.h - 2.0).max(0.0));
    let inner_r = (SETTINGS_CARD_RADIUS - 1.0).max(0.0);
    frame.rect_corners(sb_rect, p.sidebar_bg, [inner_r, 0.0, 0.0, inner_r], clip);
    frame.rect_clipped(
        Rect::new(sb_rect.right(), card.y + 1.0, 1.0, (card.h - 2.0).max(0.0)),
        p.group_border,
        0.0,
        clip,
    );
    for (i, w) in [34.0_f32, 28.0, 38.0, 24.0].iter().enumerate() {
        let line_y = card.y + 18.0 + i as f32 * 18.0;
        let active = i == 1;
        if active {
            frame.rect_clipped(
                Rect::new(sb_rect.x + 6.0, line_y - 4.0, sb_w - 12.0, 14.0),
                p.selected,
                3.0,
                clip,
            );
        }
        frame.rect_clipped(
            Rect::new(sb_rect.x + 10.0, line_y, *w, 4.0),
            if active { p.accent } else { p.text_muted },
            2.0,
            clip,
        );
    }

    // 右侧微缩文档正文 + 引用 + 代码块 + WCAG 徽章
    let doc_x = sb_rect.right() + 14.0;
    let doc_w = (card.right() - 14.0 - doc_x).max(0.0);
    let h1_color = c.headings[0].unwrap_or(p.text);
    let link_color = c.link.unwrap_or(p.accent);
    let quote_bar = c.quote_bar.unwrap_or(p.accent);

    let title_y = card.y + 12.0;
    let h1_rect = Rect::new(doc_x, title_y, doc_w, 20.0);
    let h1_m = frame.metrics(FontKind::Heading, 15.0);
    frame.text_faux(
        FontKind::Heading,
        Faux {
            bold: true,
            italic: false,
            weight: s.headings[0].weight,
        },
        15.0,
        doc_x,
        baseline_in(h1_rect, h1_m.ascent, h1_m.descent),
        &studio.draft.name,
        h1_color,
        h1_rect.intersect(clip),
    );

    // 右上角 WCAG 对比度状态胶囊
    let wcag_ok = studio.diagnostics_errors.is_empty();
    let badge_text = if wcag_ok {
        t!("settings-studio-wcag-pass")
    } else {
        t!("settings-studio-wcag-warn")
    };
    let bw = frame.measure(FontKind::Ui, app.fonts.ui_small, badge_text) + 14.0;
    let badge_rect = Rect::new(card.right() - 12.0 - bw, card.y + 11.0, bw, 20.0);
    let badge_bg = if wcag_ok {
        p.accent.alpha(if p.dark { 0.22 } else { 0.12 })
    } else {
        p.error.alpha(if p.dark { 0.24 } else { 0.14 })
    };
    let badge_fg = if wcag_ok { p.accent } else { p.error };
    frame.rect_clipped(badge_rect, badge_bg, 10.0, clip);
    let bx = badge_rect.x + 7.0;
    let bm = frame.metrics(FontKind::Ui, app.fonts.ui_small);
    frame.text_faux(
        FontKind::Ui,
        Faux::default(),
        app.fonts.ui_small,
        bx,
        baseline_in(badge_rect, bm.ascent, bm.descent),
        badge_text,
        badge_fg,
        badge_rect.intersect(clip),
    );

    // 正文与链接
    let body_rect = Rect::new(doc_x, card.y + 36.0, doc_w, 18.0);
    let bm_body = frame.metrics(FontKind::Body, 12.0);
    let end_x = frame.text_faux(
        FontKind::Body,
        Faux::default(),
        12.0,
        doc_x,
        baseline_in(body_rect, bm_body.ascent, bm_body.descent),
        "纸面墨韵 · Typography ",
        p.text,
        body_rect.intersect(clip),
    );
    frame.text_faux(
        FontKind::Body,
        Faux::default(),
        12.0,
        end_x,
        baseline_in(body_rect, bm_body.ascent, bm_body.descent),
        "link",
        link_color,
        body_rect.intersect(clip),
    );

    // 引用与代码块双栏微缩块
    let half_w = ((doc_w - 10.0) * 0.5).max(60.0);
    let quote_rect = Rect::new(doc_x, card.y + 60.0, half_w, 36.0);
    if s.quote == plinth_theme::QuoteStyle::Tinted {
        frame.rect_clipped(
            quote_rect,
            c.quote_bg.unwrap_or(p.group_bg),
            s.quote_radius.min(8.0),
            clip,
        );
    }
    if s.quote != plinth_theme::QuoteStyle::Plain {
        frame.rect_clipped(
            Rect::new(quote_rect.x, quote_rect.y + 2.0, 3.0, quote_rect.h - 4.0),
            quote_bar,
            1.5,
            clip,
        );
    }
    let qm = frame.metrics(FontKind::Body, 11.0);
    frame.text_faux(
        FontKind::Body,
        Faux::default(),
        11.0,
        quote_rect.x + 10.0,
        baseline_in(quote_rect, qm.ascent, qm.descent),
        "引用与段落呼吸",
        c.quote_text.unwrap_or(p.text_muted),
        quote_rect.intersect(clip),
    );

    let code_rect = Rect::new(quote_rect.right() + 10.0, quote_rect.y, half_w, 36.0);
    frame.rect_clipped(
        code_rect,
        c.code_bg.unwrap_or(p.group_bg),
        s.code_radius.min(8.0),
        clip,
    );
    if s.code == plinth_theme::CodeStyle::Outline {
        let co = icons::rounded_outline(
            code_rect.x,
            code_rect.y,
            code_rect.w,
            code_rect.h,
            s.code_radius.min(8.0),
        );
        frame.stroke(&co, 1.0, c.code_border.unwrap_or(p.border), clip);
    }
    let cm = frame.metrics(FontKind::Mono, 11.0);
    let cy = baseline_in(code_rect, cm.ascent, cm.descent);
    let kw_end = frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        11.0,
        code_rect.x + 8.0,
        cy,
        "let ",
        p.syntax_keyword,
        code_rect.intersect(clip),
    );
    let fn_end = frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        11.0,
        kw_end,
        cy,
        "theme ",
        p.syntax_function,
        code_rect.intersect(clip),
    );
    frame.text_faux(
        FontKind::Mono,
        Faux::default(),
        11.0,
        fn_end,
        cy,
        "= \"ok\"",
        p.syntax_string,
        code_rect.intersect(clip),
    );
}

fn draw_top_controls(app: &App, frame: &mut Frame<'_>, sub: &ThemeStudioLayout, clip: Rect) {
    let p = &app.palette;
    for (part, rect, label, primary) in &sub.action_buttons {
        if rect.bottom() < clip.y || rect.y > clip.bottom() {
            continue;
        }
        let hovered = app.settings.hover == Some(SettingsPart::ThemeStudio(*part));
        widgets::button_sized(
            app,
            frame,
            *rect,
            label,
            app.fonts.ui_small,
            if *primary {
                ButtonRole::Primary
            } else {
                ButtonRole::Normal
            },
            true,
            hovered,
            clip,
        );
    }

    if sub.tab_track.bottom() >= clip.y && sub.tab_track.y <= clip.bottom() {
        let active_tab = app
            .settings
            .theme_studio()
            .map_or(ThemeStudioTab::Recipes, |s| s.tab);
        let hovered_idx = match app.settings.hover {
            Some(SettingsPart::ThemeStudio(ThemeStudioPart::Tab(t))) => Some(t.index()),
            _ => None,
        };
        let segs: Vec<Rect> = sub.tab_rects.iter().map(|(_, r)| *r).collect();
        let labels: Vec<&str> = sub.tab_rects.iter().map(|(t, _)| t.label()).collect();
        widgets::segmented_pills(
            app,
            frame,
            sub.tab_track,
            &segs,
            &labels,
            active_tab.index(),
            hovered_idx,
            None,
            clip,
        );
    }

    if let (Some(err_rect), Some(err)) = (
        sub.field_error_rect,
        app.settings
            .theme_studio()
            .and_then(|s| s.field_error.as_deref()),
    ) && err_rect.bottom() >= clip.y
        && err_rect.y <= clip.bottom()
    {
        let shown = ellipsize(frame, err, app.fonts.ui_small, err_rect.w);
        ui_text_small(frame, app, err_rect.x, err_rect, &shown, p.error, clip);
    }
}

fn draw_content(
    app: &mut App,
    frame: &mut Frame<'_>,
    sub: &ThemeStudioLayout,
    clip: Rect,
) -> Option<Rect> {
    let p = &app.palette;
    for (rect, title) in &sub.headings {
        widgets::section_heading(app, frame, *rect, title, clip);
    }
    for &card in &sub.cards {
        widgets::card_surface(frame, p, card, clip);
    }
    let divider = widgets::row_divider(p);
    for &sep in &sub.separators {
        frame.rect_clipped(sep, divider, 0.0, clip);
    }

    let mut caret = None;
    for row in &sub.rows {
        match row {
            StudioRow::Layer {
                dim,
                row,
                lock,
                reroll,
                title,
                summary,
                locked,
            } => {
                if row.bottom() < clip.y || row.y > clip.bottom() {
                    continue;
                }
                let lock_label = if *locked {
                    t!("settings-studio-locked")
                } else {
                    t!("settings-studio-lock")
                };
                widgets::button_sized(
                    app,
                    frame,
                    *lock,
                    lock_label,
                    app.fonts.ui_small,
                    if *locked {
                        ButtonRole::Primary
                    } else {
                        ButtonRole::Normal
                    },
                    true,
                    app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::ToggleLock(*dim))),
                    clip,
                );
                widgets::button_sized(
                    app,
                    frame,
                    *reroll,
                    t!("settings-studio-reroll"),
                    app.fonts.ui_small,
                    ButtonRole::Normal,
                    true,
                    app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::RerollLayer(
                            *dim,
                        ))),
                    clip,
                );
                let text_x = row.x + SETTINGS_INSET;
                let title_w = frame.measure(FontKind::Ui, app.fonts.ui, title);
                let room = (lock.x - 10.0 - text_x).max(0.0);
                let shown_title = truncate_end(frame, title, app.fonts.ui, room);
                let end_x = ui_text(
                    frame,
                    app,
                    text_x,
                    *row,
                    &shown_title,
                    widgets::title_color(p),
                    clip,
                );
                let sum_x = (end_x + 10.0).max(text_x + title_w + 10.0);
                let sum_room = (lock.x - 10.0 - sum_x).max(0.0);
                if sum_room > 24.0 {
                    let shown_sum = truncate_end(frame, summary, app.fonts.ui_small, sum_room);
                    ui_text_small(frame, app, sum_x, *row, &shown_sum, p.text_muted, clip);
                }
            }
            StudioRow::BuiltinGrid { items } => {
                for (idx, rect, name, card_c, accent_c, active) in items {
                    if rect.bottom() < clip.y || rect.y > clip.bottom() {
                        continue;
                    }
                    let hovered = app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::BuiltinPreset(
                            *idx,
                        )));
                    let bg = if *active {
                        p.selected
                    } else if hovered {
                        p.hover
                    } else {
                        widgets::pill_bg(p, false)
                    };
                    frame.rect_clipped(*rect, bg, RADIUS_ROW + 2.0, clip);
                    let border = if *active { p.accent } else { p.border };
                    let outline =
                        icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, RADIUS_ROW + 2.0);
                    frame.stroke(&outline, 1.0, border, clip);

                    let sw1 = Rect::new(rect.x + 10.0, rect.y + (rect.h - 14.0) / 2.0, 14.0, 14.0);
                    let sw2 = Rect::new(sw1.right() - 4.0, sw1.y, 14.0, 14.0);
                    frame.rect_clipped(sw1, *card_c, 7.0, clip);
                    let o1 = icons::rounded_outline(sw1.x, sw1.y, sw1.w, sw1.h, 7.0);
                    frame.stroke(&o1, 1.0, p.border, clip);
                    frame.rect_clipped(sw2, *accent_c, 7.0, clip);

                    let tx = sw2.right() + 8.0;
                    let room = (rect.right() - 8.0 - tx).max(0.0);
                    let shown = truncate_end(frame, name, app.fonts.ui_small, room);
                    ui_text_small(frame, app, tx, *rect, &shown, widgets::title_color(p), clip);
                }
            }
            StudioRow::StyleGrid { items } => {
                for (id, rect, name, desc, active) in items {
                    if rect.bottom() < clip.y || rect.y > clip.bottom() {
                        continue;
                    }
                    let hovered = app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::StylePreset(*id)));
                    let bg = if *active {
                        p.selected
                    } else if hovered {
                        p.hover
                    } else {
                        widgets::pill_bg(p, false)
                    };
                    frame.rect_clipped(*rect, bg, RADIUS_ROW + 2.0, clip);
                    let border = if *active { p.accent } else { p.border };
                    let outline =
                        icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, RADIUS_ROW + 2.0);
                    frame.stroke(&outline, 1.0, border, clip);

                    let top = Rect::new(rect.x + 10.0, rect.y + 5.0, rect.w - 20.0, 18.0);
                    let bot = Rect::new(rect.x + 10.0, rect.y + 23.0, rect.w - 20.0, 16.0);
                    let sname = truncate_end(frame, name, app.fonts.ui_small, top.w);
                    let sdesc = truncate_end(frame, desc, app.fonts.ui_small, bot.w);
                    ui_text_small(
                        frame,
                        app,
                        top.x,
                        top,
                        &sname,
                        widgets::title_color(p),
                        clip,
                    );
                    ui_text_small(frame, app, bot.x, bot, &sdesc, p.text_muted, clip);
                }
            }
            StudioRow::SectionToggle {
                section,
                row,
                label,
                count,
                expanded,
            } => {
                if row.bottom() < clip.y || row.y > clip.bottom() {
                    continue;
                }
                let hovered = app.settings.hover
                    == Some(SettingsPart::ThemeStudio(ThemeStudioPart::ToggleSection(
                        *section,
                    )));
                if hovered {
                    frame.rect_clipped(*row, p.hover, RADIUS_ROW, clip);
                }
                icons::chevron(
                    frame,
                    (row.x + SETTINGS_INSET + 5.0, row.y + row.h / 2.0),
                    5.5,
                    if *expanded {
                        Direction::Down
                    } else {
                        Direction::Right
                    },
                    p.text_muted,
                    clip,
                );
                let shown = truncate_end(frame, label, app.fonts.ui, row.w - 120.0);
                ui_text(
                    frame,
                    app,
                    row.x + SETTINGS_INSET + 18.0,
                    *row,
                    &shown,
                    widgets::title_color(p),
                    clip,
                );
                let cw = frame.measure(FontKind::Ui, app.fonts.ui_small, count);
                ui_text_small(
                    frame,
                    app,
                    row.right() - SETTINGS_INSET - cw,
                    *row,
                    count,
                    p.text_muted,
                    clip,
                );
            }
            StudioRow::HeadingBar { rects } => {
                for (lvl, rect, label) in rects {
                    if rect.bottom() < clip.y || rect.y > clip.bottom() {
                        continue;
                    }
                    let selected = app
                        .settings
                        .theme_studio()
                        .is_some_and(|s| s.selected_heading == *lvl);
                    let hovered = app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::SelectHeading(
                            *lvl,
                        )));
                    widgets::button_sized(
                        app,
                        frame,
                        *rect,
                        label,
                        app.fonts.ui_small,
                        if selected {
                            ButtonRole::Primary
                        } else {
                            ButtonRole::Normal
                        },
                        true,
                        hovered,
                        clip,
                    );
                }
            }
            StudioRow::Field {
                field,
                row,
                field_rect,
                reset_rect,
                cycle_rect,
                swatch,
                label,
                value,
                placeholder,
                is_custom,
            } => {
                if row.bottom() < clip.y || row.y > clip.bottom() {
                    continue;
                }
                let label_room = (field_rect.x - 10.0 - (row.x + SETTINGS_INSET)).max(0.0);
                let shown_label = truncate_end(frame, label, app.fonts.ui, label_room);
                ui_text(
                    frame,
                    app,
                    row.x + SETTINGS_INSET,
                    *row,
                    &shown_label,
                    widgets::title_color(p),
                    clip,
                );

                if let Some(rr) = reset_rect {
                    let hovered = app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldReset(
                            *field,
                        )));
                    if hovered {
                        frame.rect_clipped(*rr, p.hover, RADIUS_ROW, clip);
                    }
                    icons::close(frame, center(*rr), 5.5, p.text_muted, clip);
                }
                if let Some(cr) = cycle_rect
                    && let crate::app::settings::theme_studio::ThemeStudioField::FontSlot(slot) =
                        *field
                {
                    let hovered = app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::FontCycle(slot)));
                    widgets::button_sized(
                        app,
                        frame,
                        *cr,
                        t!("settings-studio-font-cycle"),
                        app.fonts.ui_small,
                        ButtonRole::Normal,
                        true,
                        hovered,
                        clip,
                    );
                }

                let editing_this = app
                    .settings
                    .theme_studio()
                    .and_then(|s| s.editing.as_ref().map(|(f, _)| *f))
                    == Some(*field);
                let hovered = app.settings.hover
                    == Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldEdit(
                        *field,
                    )));
                let radius = RADIUS_ROW + 1.0;
                if editing_this {
                    frame.rect_clipped(*field_rect, widgets::card_bg(p), radius, clip);
                    let outline = icons::rounded_outline(
                        field_rect.x,
                        field_rect.y,
                        field_rect.w,
                        field_rect.h,
                        radius,
                    );
                    frame.stroke(&outline, 1.5, p.accent, clip);
                } else {
                    frame.rect_clipped(*field_rect, widgets::pill_bg(p, hovered), radius, clip);
                    let outline = icons::rounded_outline(
                        field_rect.x,
                        field_rect.y,
                        field_rect.w,
                        field_rect.h,
                        radius,
                    );
                    frame.stroke(&outline, 1.0, p.border, clip);
                }

                let mut text_area = field_rect.inset(8.0, 0.0);
                if let Some(sw) = swatch {
                    let sr = swatch_rect(*field_rect);
                    frame.rect_clipped(sr, *sw, 4.0, clip);
                    let so = icons::rounded_outline(sr.x, sr.y, sr.w, sr.h, 4.0);
                    frame.stroke(&so, 1.0, p.border, clip);
                    text_area = Rect::new(
                        sr.right() + 6.0,
                        field_rect.y,
                        (field_rect.right() - 8.0 - (sr.right() + 6.0)).max(0.0),
                        field_rect.h,
                    );
                }

                if editing_this {
                    let focused = app.focus == Focus::ThemeStudioField;
                    if let Some((_, mut tf)) = app
                        .settings
                        .theme_studio_mut()
                        .and_then(|s| s.editing.take())
                    {
                        let c = super::super::fields::draw_bar_field(
                            app,
                            frame,
                            text_area,
                            &mut tf,
                            placeholder,
                            focused,
                        );
                        if caret.is_none() {
                            caret = c;
                        }
                        if let Some(s) = app.settings.theme_studio_mut() {
                            s.editing = Some((*field, tf));
                        }
                    }
                } else {
                    let (shown, color) = if value.is_empty() {
                        (
                            truncate_end(frame, placeholder, app.fonts.ui_small, text_area.w),
                            p.text_dim,
                        )
                    } else {
                        (
                            ellipsize(frame, value, app.fonts.ui_small, text_area.w),
                            if *is_custom {
                                widgets::title_color(p)
                            } else {
                                p.text_muted
                            },
                        )
                    };
                    ui_text_small(frame, app, text_area.x, text_area, &shown, color, clip);
                }
            }
            StudioRow::Stepper {
                metric,
                row,
                track,
                minus,
                plus,
                label,
                value,
            } => {
                if row.bottom() < clip.y || row.y > clip.bottom() {
                    continue;
                }
                let room = (track.x - 10.0 - (row.x + SETTINGS_INSET)).max(0.0);
                let shown_label = truncate_end(frame, label, app.fonts.ui, room);
                ui_text(
                    frame,
                    app,
                    row.x + SETTINGS_INSET,
                    *row,
                    &shown_label,
                    widgets::title_color(p),
                    clip,
                );
                let radius = RADIUS_ROW + 1.0;
                frame.rect_clipped(*track, widgets::pill_bg(p, false), radius, clip);
                for (rect, dir, corners) in [
                    (*minus, -1_i8, [radius, 0.0, 0.0, radius]),
                    (*plus, 1_i8, [0.0, radius, radius, 0.0]),
                ] {
                    let hovered = app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::MetricStep(
                            *metric, dir,
                        )));
                    if hovered {
                        frame.rect_corners(rect, p.hover, corners, clip);
                    }
                    let col = if hovered { p.text } else { p.text_muted };
                    if dir < 0 {
                        icons::minus(frame, center(rect), 8.0, col, clip);
                    } else {
                        icons::plus(frame, center(rect), 8.0, col, clip);
                    }
                }
                let divider = widgets::row_divider(p);
                frame.rect_clipped(
                    Rect::new(minus.right(), track.y + 5.0, 1.0, track.h - 10.0),
                    divider,
                    0.0,
                    clip,
                );
                frame.rect_clipped(
                    Rect::new(plus.x, track.y + 5.0, 1.0, track.h - 10.0),
                    divider,
                    0.0,
                    clip,
                );
                let vw = frame.measure(FontKind::Ui, app.fonts.ui_small, value);
                let vx = minus.right() + (((plus.x - minus.right()) - vw) * 0.5).max(0.0);
                ui_text_small(frame, app, vx, *track, value, p.text, clip);
            }
            StudioRow::Choice {
                choice,
                row,
                button,
                label,
                value,
            } => {
                if row.bottom() < clip.y || row.y > clip.bottom() {
                    continue;
                }
                let room = (button.x - 10.0 - (row.x + SETTINGS_INSET)).max(0.0);
                let shown_label = truncate_end(frame, label, app.fonts.ui, room);
                ui_text(
                    frame,
                    app,
                    row.x + SETTINGS_INSET,
                    *row,
                    &shown_label,
                    widgets::title_color(p),
                    clip,
                );
                let hovered = app.settings.hover
                    == Some(SettingsPart::ThemeStudio(ThemeStudioPart::ChoiceCycle(
                        *choice,
                    )));
                widgets::button_sized(
                    app,
                    frame,
                    *button,
                    value,
                    app.fonts.ui_small,
                    ButtonRole::Normal,
                    true,
                    hovered,
                    clip,
                );
            }
            StudioRow::Source {
                apply_btn,
                sync_btn,
                open_btn,
                editor_card,
                editor_rect,
                diag_rect,
            } => {
                widgets::button_sized(
                    app,
                    frame,
                    *apply_btn,
                    t!("settings-studio-source-apply"),
                    app.fonts.ui_small,
                    ButtonRole::Primary,
                    true,
                    app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::SourceApply)),
                    clip,
                );
                widgets::button_sized(
                    app,
                    frame,
                    *sync_btn,
                    t!("settings-studio-source-sync"),
                    app.fonts.ui_small,
                    ButtonRole::Normal,
                    true,
                    app.settings.hover
                        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::SourceSync)),
                    clip,
                );
                if let Some(ob) = open_btn {
                    widgets::button_sized(
                        app,
                        frame,
                        *ob,
                        t!("settings-studio-open-editor"),
                        app.fonts.ui_small,
                        ButtonRole::Normal,
                        true,
                        app.settings.hover
                            == Some(SettingsPart::ThemeStudio(ThemeStudioPart::OpenInEditor)),
                        clip,
                    );
                }
                if let Some(dr) = diag_rect {
                    let msg = app
                        .settings
                        .theme_studio()
                        .and_then(|s| {
                            s.source_error
                                .as_deref()
                                .or_else(|| s.diagnostics_errors.first().map(String::as_str))
                        })
                        .unwrap_or("");
                    if !msg.is_empty() {
                        frame.rect_clipped(
                            *dr,
                            p.error.alpha(if p.dark { 0.16 } else { 0.1 }),
                            RADIUS_ROW,
                            clip,
                        );
                        let shown = ellipsize(frame, msg, app.fonts.ui_small, dr.w - 16.0);
                        ui_text_small(frame, app, dr.x + 8.0, *dr, &shown, p.error, clip);
                    }
                }
                let focused = app.focus == Focus::ThemeStudioSource;
                let border = if focused { p.accent } else { p.border };
                let outline = icons::rounded_outline(
                    editor_card.x,
                    editor_card.y,
                    editor_card.w,
                    editor_card.h,
                    SETTINGS_CARD_RADIUS,
                );
                frame.stroke(&outline, if focused { 1.5 } else { 1.0 }, border, clip);

                if let Some(mut source_field) = app
                    .settings
                    .theme_studio_mut()
                    .map(|s| std::mem::take(&mut s.source_editor))
                {
                    let wrap = super::super::fields::wrap_area_field_font(
                        app,
                        frame,
                        editor_rect.w,
                        &mut source_field,
                        focused,
                        FontKind::Mono,
                        app.fonts.code,
                    );
                    let c = super::super::fields::draw_area_field(
                        app,
                        frame,
                        *editor_rect,
                        &mut source_field,
                        wrap,
                        "# theme.toml",
                        focused,
                    );
                    if caret.is_none() {
                        caret = c;
                    }
                    if let Some(s) = app.settings.theme_studio_mut() {
                        s.source_editor = source_field;
                    }
                }
            }
        }
    }
    caret
}

//! 设置中的「打字音效」市场页绘制：概览控制卡、分段音量条、筛选分段槽与分组音效包卡片。

use plinth_i18n::t;
use plinth_render::{Faux, FontKind, Frame, Rect};

use super::*;
use crate::layout::settings::agent::{CARD_PAD_X, CARD_PAD_Y, CARD_RADIUS};
use crate::layout::settings::sound::{
    SoundCardButton, SoundCardButtonKind, SoundCategoryTrack, SoundItemCard, SoundOverviewCard,
    SoundToolbarKind, compute,
};
use crate::layout::{Setting, SettingsPage, SettingsPart, StepperParts, settings_thumb};
use crate::theme::SETTINGS_DESC_LINE;

const BOLD: Faux = Faux {
    bold: true,
    italic: false,
    weight: None,
};

/// 绘制「打字音效」市场页，并记录当前帧全部可点击区域。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, body: Rect) -> Option<Rect> {
    let layout = compute(app, body, &mut |font, size, text| {
        frame.measure(font, size, text)
    });
    let max_scroll = layout.max_scroll();
    app.settings.sound.content_h = layout.content_h;

    draw_overview(app, frame, &layout.overview, body);
    draw_categories(app, frame, &layout.categories, body);
    for heading in &layout.headings {
        if heading.rect.bottom() < body.y || heading.rect.y > body.bottom() {
            continue;
        }
        caps_label(
            frame,
            app,
            app.fonts.ui_small,
            (heading.rect.x, heading.rect),
            &heading.text,
            app.palette.text_dim,
            body,
        );
    }
    if let Some(empty_rect) = layout.empty_card
        && empty_rect.bottom() >= body.y
        && empty_rect.y <= body.bottom()
    {
        draw_card_box(app, frame, empty_rect, false, false, body);
        let msg = t!("settings-sound-empty");
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, msg);
        let tx = empty_rect.x + (empty_rect.w - w) / 2.0;
        ui_text_small(
            frame,
            app,
            tx,
            empty_rect,
            msg,
            app.palette.text_muted,
            body,
        );
    }
    for card in &layout.items {
        draw_item_card(app, frame, card, body);
    }

    let page = SettingsPage::Sound as u64;
    let thumb = settings_thumb(body, app.settings.scroll, max_scroll);
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        page,
        app.settings.scroll,
        thumb.map(|_| body),
    );
    if let Some(thumb) = thumb {
        let color = look.color(app.palette.scrollbar, app.palette.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }

    app.hits.sound_parts = layout.parts;
    None
}

fn draw_card_box(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    active: bool,
    hovered: bool,
    clip: Rect,
) {
    let p = &app.palette;
    let fill = if active {
        super::controls::over(p.editor_bg, p.accent.alpha(0.05))
    } else if hovered {
        super::controls::over(p.editor_bg, p.hover.alpha(0.35))
    } else {
        p.editor_bg
    };
    frame.rect_clipped(rect, fill, CARD_RADIUS, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, CARD_RADIUS);
    let border = if active {
        p.accent
    } else if hovered {
        p.text_dim
    } else {
        p.border
    };
    let stroke = if active { 1.25 } else { 1.0 };
    frame.stroke(&outline, stroke, border, clip);
}

fn draw_pill(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
    accent: bool,
    dot: bool,
    clip: Rect,
) {
    if rect.right() > clip.right() {
        return;
    }
    let p = &app.palette;
    let bg = if accent {
        p.accent.alpha(0.14)
    } else {
        p.group_bg
    };
    let border = if accent { p.accent } else { p.border };
    let fg = if accent { p.accent } else { p.text_muted };
    frame.rect_clipped(rect, bg, rect.h / 2.0, clip);
    let outline = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, rect.h / 2.0);
    frame.stroke(&outline, 1.0, border, clip);
    let text_left = rect.x + if dot { 15.0 } else { 7.0 };
    if dot && rect.w >= 20.0 {
        let dot_r = 2.5;
        let dot_rect = Rect::new(
            rect.x + 7.0,
            rect.y + (rect.h - dot_r * 2.0) / 2.0,
            dot_r * 2.0,
            dot_r * 2.0,
        );
        frame.rect_clipped(dot_rect, p.accent, dot_r, clip);
    }
    let room = (rect.right() - 7.0 - text_left).max(0.0);
    let fitted = truncate_end(frame, text, app.fonts.ui_small, room);
    let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &fitted);
    let x = if dot {
        text_left
    } else {
        rect.x + (rect.w - w) / 2.0
    };
    ui_text_small(frame, app, x, rect, &fitted, fg, clip);
}

fn draw_overview(app: &App, frame: &mut Frame<'_>, card: &SoundOverviewCard, clip: Rect) {
    if card.rect.bottom() < clip.y || card.rect.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    draw_card_box(app, frame, card.rect, false, false, clip);

    let title_row = Rect::new(
        card.rect.x + CARD_PAD_X,
        card.rect.y + CARD_PAD_Y,
        card.rect.w,
        22.0,
    );
    let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
    let title_baseline = baseline_in(title_row, metrics.ascent, metrics.descent);
    frame.text_faux(
        FontKind::Ui,
        BOLD,
        app.fonts.ui,
        title_row.x,
        title_baseline,
        card.title,
        p.text,
        clip,
    );

    draw_pill(
        app,
        frame,
        card.active_badge.1,
        &card.active_badge.0,
        card.switch_on,
        card.switch_on,
        clip,
    );

    let t = match app.settings.switch_slide {
        Some((Setting::TypingSound, clock)) => {
            let on = if card.switch_on { 1.0 } else { 0.0 };
            clock.between(1.0 - on, on)
        }
        _ => {
            if card.switch_on {
                1.0
            } else {
                0.0
            }
        }
    };
    super::controls::switch(frame, p, card.switch_rect, t, clip);

    for (i, line) in card.desc_lines.iter().enumerate() {
        let row = Rect::new(
            card.rect.x + CARD_PAD_X,
            card.desc_top + i as f32 * SETTINGS_DESC_LINE,
            card.rect.w - CARD_PAD_X * 2.0,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
    }

    frame.rect_clipped(card.sep1, p.separator, 0.0, clip);

    // 音量调节行
    let vol_label_color = if card.switch_on { p.text } else { p.text_muted };
    ui_text(
        frame,
        app,
        card.volume_row.x,
        card.volume_row,
        card.volume_label,
        vol_label_color,
        clip,
    );

    // 10 档可点击音量滑条
    if card.volume_bar.w >= 60.0 {
        let track_h = 4.0;
        let track_y = card.volume_bar.y + (card.volume_bar.h - track_h) / 2.0;
        let track = Rect::new(card.volume_bar.x, track_y, card.volume_bar.w, track_h);
        frame.rect_clipped(track, p.switch_off, track_h / 2.0, clip);

        let hovered_level = card.volume_steps.iter().find_map(|&(_, lvl)| {
            (app.settings.hover == Some(SettingsPart::SoundVolumeLevel(lvl))).then_some(lvl)
        });
        let fill_color = if card.switch_on { p.accent } else { p.text_dim };
        let fraction = f32::from(card.volume_level).clamp(10.0, 100.0) / 100.0;
        let fill_w = (track.w * fraction).max(track_h);
        let fill_rect = Rect::new(track.x, track.y, fill_w, track_h);
        frame.rect_clipped(fill_rect, fill_color, track_h / 2.0, clip);

        if let Some(hover_lvl) = hovered_level {
            let hover_w = (track.w * f32::from(hover_lvl) / 100.0).max(track_h);
            let hover_rect = Rect::new(track.x, track.y, hover_w, track_h);
            frame.rect_clipped(hover_rect, fill_color.alpha(0.32), track_h / 2.0, clip);
        }

        let knob_d = if hovered_level.is_some() { 11.0 } else { 9.0 };
        let knob_cx =
            (track.x + fill_w).clamp(track.x + knob_d / 2.0, track.right() - knob_d / 2.0);
        let knob_rect = Rect::new(
            knob_cx - knob_d / 2.0,
            card.volume_bar.y + (card.volume_bar.h - knob_d) / 2.0,
            knob_d,
            knob_d,
        );
        frame.rect_clipped(knob_rect, p.switch_knob, knob_d / 2.0, clip);
        let knob_ring = icons::rounded_outline(
            knob_rect.x,
            knob_rect.y,
            knob_rect.w,
            knob_rect.h,
            knob_d / 2.0,
        );
        frame.stroke(&knob_ring, 1.0, fill_color, clip);
    }

    let parts = StepperParts::new(card.volume_stepper);
    let (ref value, at_min, at_max) = card.volume_value;
    for (button, part, enabled) in [
        (
            parts.minus,
            SettingsPart::Decrease(Setting::TypingSoundVolume),
            !at_min,
        ),
        (
            parts.plus,
            SettingsPart::Increase(Setting::TypingSoundVolume),
            !at_max,
        ),
    ] {
        let hovered = enabled && app.settings.hover == Some(part);
        super::draw_button(frame, p, button, clip, hovered, false);
        let color = if enabled {
            p.text_muted
        } else {
            p.text_dim.alpha(p.text_dim.a * 0.5)
        };
        let c = center(button);
        match part {
            SettingsPart::Decrease(_) => icons::minus(frame, c, 8.0, color, clip),
            _ => icons::plus(frame, c, 8.0, color, clip),
        }
    }
    let w = frame.measure(FontKind::Ui, app.fonts.ui, value);
    let x = (parts.value.x + (parts.value.w - w) / 2.0).round();
    caps_label(
        frame,
        app,
        app.fonts.ui,
        (x, parts.value),
        value,
        p.text,
        clip,
    );

    frame.rect_clipped(card.sep2, p.separator, 0.0, clip);

    // 底部工具栏按钮
    for btn in &card.buttons {
        let hovered = app.settings.hover == Some(btn.part);
        match btn.kind {
            SoundToolbarKind::Web => {
                if hovered {
                    frame.rect_clipped(btn.rect, p.hover, RADIUS_ROW, clip);
                }
                let tx = btn.rect.x + 8.0;
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, btn.label);
                let fg = if hovered { p.text } else { p.text_muted };
                ui_text_small(frame, app, tx, btn.rect, btn.label, fg, clip);
                icons::external(
                    frame,
                    (tx + w + 8.0, btn.rect.y + btn.rect.h / 2.0),
                    p.text_dim,
                    clip,
                );
            }
            SoundToolbarKind::Import | SoundToolbarKind::Directory => {
                let bg = if hovered { p.hover } else { p.group_bg };
                frame.rect_clipped(btn.rect, bg, RADIUS_ROW, clip);
                let border = icons::rounded_outline(
                    btn.rect.x, btn.rect.y, btn.rect.w, btn.rect.h, RADIUS_ROW,
                );
                frame.stroke(&border, 1.0, p.border, clip);
                let icon_c = (btn.rect.x + 14.0, btn.rect.y + btn.rect.h / 2.0);
                if btn.kind == SoundToolbarKind::Import {
                    icons::plus(frame, icon_c, 8.0, p.text_muted, clip);
                } else {
                    icons::folder_small(frame, icon_c, p.text_muted, clip);
                }
                ui_text_small(
                    frame,
                    app,
                    btn.rect.x + 25.0,
                    btn.rect,
                    btn.label,
                    p.text,
                    clip,
                );
            }
        }
    }
}

fn draw_categories(app: &App, frame: &mut Frame<'_>, track: &SoundCategoryTrack, clip: Rect) {
    if track.rect.bottom() < clip.y || track.rect.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    let r = track.rect.h / 2.0;
    frame.rect_clipped(track.rect, p.group_bg, r, clip);
    let track_outline =
        icons::rounded_outline(track.rect.x, track.rect.y, track.rect.w, track.rect.h, r);
    frame.stroke(&track_outline, 1.0, p.border, clip);

    let (raised, edge) = super::controls::segment_colors(p, p.group_bg);
    for pill in &track.pills {
        let seg_r = pill.rect.h / 2.0;
        let hovered = app.settings.hover == Some(pill.part);
        if pill.active {
            frame.rect_clipped(pill.rect, edge, seg_r, clip);
            frame.rect_clipped(pill.rect.inset(0.5, 0.5), raised, seg_r - 0.5, clip);
        } else if hovered {
            frame.rect_clipped(pill.rect, p.hover.alpha(0.65), seg_r, clip);
        }
        let fg = if pill.active {
            p.text
        } else if hovered {
            p.text_muted
        } else {
            p.text_dim
        };
        let label = truncate_end(
            frame,
            pill.label,
            app.fonts.ui_small,
            (pill.rect.w - 8.0).max(0.0),
        );
        let w = frame.measure(FontKind::Ui, app.fonts.ui_small, &label);
        let x = pill.rect.x + (pill.rect.w - w) / 2.0;
        ui_text_small(frame, app, x, pill.rect, &label, fg, clip);
    }
}

fn draw_item_card(app: &App, frame: &mut Frame<'_>, card: &SoundItemCard, clip: Rect) {
    if card.rect.bottom() < clip.y || card.rect.y > clip.bottom() {
        return;
    }
    let p = &app.palette;
    let card_hovered = card.installed
        && !card.active
        && card
            .body_part
            .is_some_and(|bp| app.settings.hover == Some(bp));
    draw_card_box(app, frame, card.rect, card.active, card_hovered, clip);

    let title_row = Rect::new(
        card.rect.x + CARD_PAD_X,
        card.rect.y + CARD_PAD_Y,
        card.title_max_w,
        22.0,
    );
    let fitted_title = truncate_end(frame, &card.title, app.fonts.ui, card.title_max_w);
    let metrics = frame.metrics(FontKind::Ui, app.fonts.ui);
    let title_baseline = baseline_in(title_row, metrics.ascent, metrics.descent);
    frame.text_faux(
        FontKind::Ui,
        BOLD,
        app.fonts.ui,
        title_row.x,
        title_baseline,
        &fitted_title,
        p.text,
        clip,
    );

    for btn in &card.buttons {
        draw_card_button(app, frame, btn, clip);
    }

    for (i, line) in card.desc_lines.iter().enumerate() {
        let row = Rect::new(
            card.rect.x + CARD_PAD_X,
            card.desc_top + i as f32 * SETTINGS_DESC_LINE,
            card.rect.w - CARD_PAD_X * 2.0,
            SETTINGS_DESC_LINE,
        );
        ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
    }

    // 底部元信息行：轴体标签 + 体积/内置标签 + 协议署名（或错误提示）
    draw_pill(
        app,
        frame,
        card.category_badge.1,
        card.category_badge.0,
        false,
        false,
        clip,
    );
    draw_pill(
        app,
        frame,
        card.size_badge.1,
        &card.size_badge.0,
        card.active,
        false,
        clip,
    );

    if card.license_max_w > 24.0 {
        let lic_row = Rect::new(
            card.license_x,
            card.footer_top,
            card.license_max_w,
            card.category_badge.1.h,
        );
        let lic_color = if card.license_is_error {
            p.error
        } else {
            p.text_dim
        };
        let lic = truncate_end(frame, &card.license, app.fonts.ui_small, card.license_max_w);
        ui_text_small(frame, app, lic_row.x, lic_row, &lic, lic_color, clip);
    }
}

fn draw_card_button(app: &App, frame: &mut Frame<'_>, btn: &SoundCardButton, clip: Rect) {
    let p = &app.palette;
    let hovered = btn.enabled && app.settings.hover == Some(btn.part);

    match btn.kind {
        SoundCardButtonKind::Remove => {
            if hovered {
                frame.rect_clipped(btn.rect, p.error.alpha(0.12), RADIUS_ROW, clip);
                let outline = icons::rounded_outline(
                    btn.rect.x, btn.rect.y, btn.rect.w, btn.rect.h, RADIUS_ROW,
                );
                frame.stroke(&outline, 1.0, p.error.alpha(0.45), clip);
            }
            let fg = if hovered { p.error } else { p.text_dim };
            icons::trash(frame, center(btn.rect), fg, clip);
        }
        SoundCardButtonKind::Preview { playing, loading } => {
            let bg = if playing {
                p.accent.alpha(0.14)
            } else if hovered {
                p.hover
            } else {
                p.group_bg
            };
            let border = if playing { p.accent } else { p.border };
            let fg = if playing {
                p.accent
            } else if loading {
                p.text_dim
            } else {
                p.text
            };
            frame.rect_clipped(btn.rect, bg, RADIUS_ROW, clip);
            let outline =
                icons::rounded_outline(btn.rect.x, btn.rect.y, btn.rect.w, btn.rect.h, RADIUS_ROW);
            frame.stroke(&outline, 1.0, border, clip);
            if loading {
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, btn.label);
                let tx = btn.rect.x + (btn.rect.w - w) / 2.0;
                ui_text_small(frame, app, tx, btn.rect, btn.label, fg, clip);
            } else {
                let icon_c = (btn.rect.x + 13.0, btn.rect.y + btn.rect.h / 2.0);
                if playing {
                    icons::sound(frame, icon_c, p.accent, clip);
                } else {
                    icons::play_triangle(frame, icon_c, p.text_muted, clip);
                }
                ui_text_small(frame, app, btn.rect.x + 22.0, btn.rect, btn.label, fg, clip);
            }
        }
        SoundCardButtonKind::Primary {
            active,
            installed,
            downloading,
        } => {
            let accent = active;
            let remote = !installed && !downloading;
            let bg = if accent {
                p.accent.alpha(0.14)
            } else if remote && hovered {
                p.accent.alpha(0.12)
            } else if hovered {
                p.hover
            } else {
                p.group_bg
            };
            let border = if accent || (remote && hovered) {
                p.accent
            } else {
                p.border
            };
            let fg = if accent || (remote && hovered) {
                p.accent
            } else if downloading {
                p.text_dim
            } else {
                p.text
            };
            frame.rect_clipped(btn.rect, bg, RADIUS_ROW, clip);
            let outline =
                icons::rounded_outline(btn.rect.x, btn.rect.y, btn.rect.w, btn.rect.h, RADIUS_ROW);
            frame.stroke(&outline, 1.0, border, clip);
            if active {
                let icon_c = (btn.rect.x + 14.0, btn.rect.y + btn.rect.h / 2.0);
                icons::check(frame, icon_c, 9.0, p.accent, clip);
                ui_text_small(frame, app, btn.rect.x + 24.0, btn.rect, btn.label, fg, clip);
            } else if remote {
                let icon_c = (btn.rect.x + 14.0, btn.rect.y + btn.rect.h / 2.0);
                icons::download(frame, icon_c, fg, clip);
                ui_text_small(frame, app, btn.rect.x + 24.0, btn.rect, btn.label, fg, clip);
            } else {
                let w = frame.measure(FontKind::Ui, app.fonts.ui_small, btn.label);
                let tx = btn.rect.x + (btn.rect.w - w) / 2.0;
                ui_text_small(frame, app, tx, btn.rect, btn.label, fg, clip);
            }
        }
    }
}

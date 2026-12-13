//! 「主题工作室」二级页面的绘制：吸顶解剖预览、6 分页栏、对齐双行表单、交互式拾色器与 TOML 编辑器。

mod preview;

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};
use plinth_theme::{Rgba, contrast};

const WHITE: Rgba = Rgba::hex(0xFFFFFF);

use super::super::*;
use super::widgets;
use crate::app::Focus;
use crate::app::settings::theme_studio::meta::hsv_to_rgba;
use crate::app::settings::theme_studio::{ThemeStudioPart, ThemeStudioTab};
use crate::icons::Direction;
use crate::layout::theme_studio::{ColorPickerLayout, StudioRow, ThemeStudioLayout};
use crate::layout::{Setting, SettingsLayout, SettingsPart, settings_thumb};

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    _layout: &SettingsLayout,
    sub: &ThemeStudioLayout,
) -> Option<Rect> {
    // 1. 顶部固定吸顶区（实时解剖预览 + 操作按钮 + 6 分页 + 错误提示）
    let sticky_clip = Rect::new(
        sub.full_body.x,
        sub.full_body.y,
        sub.full_body.w,
        (sub.scroll_body.y - sub.full_body.y).max(0.0),
    );
    frame.within(sticky_clip, |frame| {
        preview::draw_preview_banner(app, frame, sub.preview_card, sticky_clip);
        draw_top_controls(app, frame, sub, sticky_clip);
    });
    if let Some(div) = sub.sticky_divider {
        frame.rect(div, widgets::hairline(&app.palette));
    }

    // 2. 下方独立可滚动内容区
    let clip = sub.scroll_body;
    let mut caret = frame.within(clip, |frame| draw_content(app, frame, sub, clip));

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

fn draw_top_controls(app: &App, frame: &mut Frame<'_>, sub: &ThemeStudioLayout, clip: Rect) {
    let p = &{ app.palette };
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
    let p = &{ app.palette };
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
                    frame.stroke(&outline, if *active { 1.4 } else { 1.0 }, border, clip);

                    let sw1 = Rect::new(rect.x + 8.0, rect.y + (rect.h - 14.0) / 2.0, 14.0, 14.0);
                    let sw2 = Rect::new(sw1.right() + 4.0, sw1.y + 2.0, 10.0, 10.0);
                    frame.rect_clipped(sw1, *card_c, 3.0, clip);
                    frame.rect_clipped(sw2, *accent_c, 3.0, clip);
                    let tx = sw2.right() + 6.0;
                    let room = (rect.right() - 6.0 - tx).max(0.0);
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
                    frame.stroke(&outline, if *active { 1.4 } else { 1.0 }, border, clip);
                    let top = Rect::new(rect.x + 8.0, rect.y + 5.0, rect.w - 16.0, 18.0);
                    let bot = Rect::new(rect.x + 8.0, rect.y + 23.0, rect.w - 16.0, 16.0);
                    let t_shown = truncate_end(frame, name, app.fonts.ui_small, top.w);
                    let d_shown = truncate_end(frame, desc, 10.5, bot.w);
                    ui_text_small(
                        frame,
                        app,
                        top.x,
                        top,
                        &t_shown,
                        widgets::title_color(p),
                        clip,
                    );
                    let m = frame.metrics(FontKind::Ui, 10.5);
                    frame.text_faux(
                        FontKind::Ui,
                        plinth_render::Faux::default(),
                        10.5,
                        bot.x,
                        baseline_in(bot, m.ascent, m.descent),
                        &d_shown,
                        p.text_muted,
                        bot.intersect(clip),
                    );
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
                let dir = if *expanded {
                    Direction::Down
                } else {
                    Direction::Right
                };
                icons::chevron(
                    frame,
                    (row.x + SETTINGS_INSET + 5.0, row.y + row.h / 2.0),
                    5.5,
                    dir,
                    p.text_muted,
                    clip,
                );
                let lx = row.x + SETTINGS_INSET + 18.0;
                let cw = frame.measure(FontKind::Ui, app.fonts.ui_small, count);
                let cx = row.right() - SETTINGS_INSET - cw;
                ui_text_small(frame, app, cx, *row, count, p.text_muted, clip);
                let room = (cx - 10.0 - lx).max(0.0);
                let shown = truncate_end(frame, label, app.fonts.ui, room);
                widgets::label_bold(
                    frame,
                    app,
                    app.fonts.ui,
                    (lx, *row),
                    &shown,
                    widgets::title_color(p),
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
            StudioRow::ColorField {
                field,
                row,
                swatch_rect,
                field_rect,
                reset_rect,
                swatch,
                picker_open,
                title,
                desc,
                value,
                placeholder,
                is_custom,
            } => {
                if row.bottom() < clip.y || row.y > clip.bottom() {
                    continue;
                }
                draw_two_line_label(
                    app,
                    frame,
                    *row,
                    (swatch_rect.x - 12.0 - (row.x + SETTINGS_INSET)).max(0.0),
                    title,
                    desc,
                    clip,
                );

                // 左侧色块触发器（点击弹出/收起交互式拾色器）
                let sw_hovered = app.settings.hover
                    == Some(SettingsPart::ThemeStudio(ThemeStudioPart::SwatchToggle(
                        *field,
                    )));
                draw_checkerboard(frame, *swatch_rect, clip);
                frame.rect_clipped(*swatch_rect, *swatch, RADIUS_ROW, clip);
                let sw_border = if *picker_open || sw_hovered {
                    p.accent
                } else {
                    p.border
                };
                let sw_outline = icons::rounded_outline(
                    swatch_rect.x,
                    swatch_rect.y,
                    swatch_rect.w,
                    swatch_rect.h,
                    RADIUS_ROW,
                );
                frame.stroke(
                    &sw_outline,
                    if *picker_open { 1.6 } else { 1.0 },
                    sw_border,
                    clip,
                );

                // 中间 Hex / $token 文本框
                let c = draw_inline_text_box(
                    app,
                    frame,
                    *field,
                    *field_rect,
                    value,
                    placeholder,
                    *is_custom,
                    clip,
                );
                if caret.is_none() {
                    caret = c;
                }

                // 最右侧固定位置重置按钮槽
                if let Some(rr) = reset_rect {
                    draw_reset_btn(app, frame, *field, *rr, clip);
                }
            }
            StudioRow::ColorPicker(cp) => {
                if cp.row.bottom() < clip.y || cp.row.y > clip.bottom() {
                    continue;
                }
                draw_color_picker(app, frame, cp, clip);
            }
            StudioRow::TextField {
                field,
                row,
                field_rect,
                reset_rect,
                title,
                desc,
                value,
                placeholder,
                is_custom,
            } => {
                if row.bottom() < clip.y || row.y > clip.bottom() {
                    continue;
                }
                draw_two_line_label(
                    app,
                    frame,
                    *row,
                    (field_rect.x - 12.0 - (row.x + SETTINGS_INSET)).max(0.0),
                    title,
                    desc,
                    clip,
                );
                let c = draw_inline_text_box(
                    app,
                    frame,
                    *field,
                    *field_rect,
                    value,
                    placeholder,
                    *is_custom,
                    clip,
                );
                if caret.is_none() {
                    caret = c;
                }
                if let Some(rr) = reset_rect {
                    draw_reset_btn(app, frame, *field, *rr, clip);
                }
            }
            StudioRow::FontLink {
                slot,
                field,
                row,
                chevron_rect,
                reset_rect,
                title,
                desc,
                value,
                placeholder,
                is_custom,
            } => {
                if row.bottom() < clip.y || row.y > clip.bottom() {
                    continue;
                }
                let hovered = app.settings.hover
                    == Some(SettingsPart::ThemeStudio(ThemeStudioPart::FontOpen(*slot)));
                if hovered {
                    frame.rect_clipped(*row, p.hover, RADIUS_ROW, clip);
                }
                let val_max_x = chevron_rect.x - 6.0;
                let shown_val = if value.is_empty() { placeholder } else { value };
                let vw = frame
                    .measure(FontKind::Ui, app.fonts.ui_small, shown_val)
                    .min(168.0);
                let vx = (val_max_x - vw).max(row.x + SETTINGS_INSET + 150.0);
                draw_two_line_label(
                    app,
                    frame,
                    *row,
                    (vx - 12.0 - (row.x + SETTINGS_INSET)).max(0.0),
                    title,
                    desc,
                    clip,
                );
                let val_trunc = truncate_end(
                    frame,
                    shown_val,
                    app.fonts.ui_small,
                    (val_max_x - vx).max(0.0),
                );
                ui_text_small(
                    frame,
                    app,
                    vx,
                    *row,
                    &val_trunc,
                    if *is_custom {
                        widgets::title_color(p)
                    } else {
                        p.text_muted
                    },
                    clip,
                );
                icons::chevron(
                    frame,
                    center(*chevron_rect),
                    5.5,
                    Direction::Right,
                    if hovered { p.text } else { p.text_muted },
                    clip,
                );
                if let Some(rr) = reset_rect {
                    draw_reset_btn(app, frame, *field, *rr, clip);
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

fn draw_two_line_label(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    room: f32,
    title: &str,
    desc: &str,
    clip: Rect,
) {
    if room <= 12.0 {
        return;
    }
    let p = &{ app.palette };
    let x = row.x + SETTINGS_INSET;
    let top = Rect::new(x, row.y + 5.0, room, 19.0);
    let bot = Rect::new(x, row.y + 24.0, room, 16.0);
    let shown_title = truncate_end(frame, title, app.fonts.ui, room);
    ui_text(
        frame,
        app,
        x,
        top,
        &shown_title,
        widgets::title_color(p),
        clip,
    );

    let shown_desc = truncate_end(frame, desc, 11.0, room);
    let dm = frame.metrics(FontKind::Ui, 11.0);
    frame.text_faux(
        FontKind::Ui,
        plinth_render::Faux::default(),
        11.0,
        x,
        baseline_in(bot, dm.ascent, dm.descent),
        &shown_desc,
        widgets::desc_color(p),
        bot.intersect(clip),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_inline_text_box(
    app: &mut App,
    frame: &mut Frame<'_>,
    field: crate::app::settings::theme_studio::ThemeStudioField,
    field_rect: Rect,
    value: &str,
    placeholder: &str,
    is_custom: bool,
    clip: Rect,
) -> Option<Rect> {
    let p = &{ app.palette };
    let editing_this = app
        .settings
        .theme_studio()
        .and_then(|s| s.editing.as_ref().map(|(f, _)| *f))
        == Some(field);
    let hovered =
        app.settings.hover == Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldEdit(field)));
    let radius = RADIUS_ROW + 1.0;
    if editing_this {
        frame.rect_clipped(field_rect, widgets::card_bg(p), radius, clip);
        let outline = icons::rounded_outline(
            field_rect.x,
            field_rect.y,
            field_rect.w,
            field_rect.h,
            radius,
        );
        frame.stroke(&outline, 1.5, p.accent, clip);
    } else {
        frame.rect_clipped(field_rect, widgets::pill_bg(p, hovered), radius, clip);
        let outline = icons::rounded_outline(
            field_rect.x,
            field_rect.y,
            field_rect.w,
            field_rect.h,
            radius,
        );
        frame.stroke(&outline, 1.0, p.border, clip);
    }

    let text_area = field_rect.inset(8.0, 0.0);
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
            if let Some(s) = app.settings.theme_studio_mut() {
                s.editing = Some((field, tf));
            }
            return c;
        }
        return None;
    }

    let (shown, color) = if value.is_empty() {
        (
            truncate_end(frame, placeholder, app.fonts.ui_small, text_area.w),
            p.text_dim,
        )
    } else {
        (
            ellipsize(frame, value, app.fonts.ui_small, text_area.w),
            if is_custom {
                widgets::title_color(p)
            } else {
                p.text_muted
            },
        )
    };
    ui_text_small(frame, app, text_area.x, text_area, &shown, color, clip);
    None
}

fn draw_reset_btn(
    app: &App,
    frame: &mut Frame<'_>,
    field: crate::app::settings::theme_studio::ThemeStudioField,
    rect: Rect,
    clip: Rect,
) {
    let p = &{ app.palette };
    let hovered = app.settings.hover
        == Some(SettingsPart::ThemeStudio(ThemeStudioPart::FieldReset(
            field,
        )));
    if hovered {
        frame.rect_clipped(rect, p.hover, RADIUS_ROW, clip);
    }
    icons::close(frame, center(rect), 5.5, p.text_muted, clip);
}

fn draw_checkerboard(frame: &mut Frame<'_>, rect: Rect, clip: Rect) {
    let cell = 5.0;
    let cols = (rect.w / cell).ceil() as usize;
    let rows = (rect.h / cell).ceil() as usize;
    let c1 = Rgba::hex(0xCCCCCC);
    let c2 = Rgba::hex(0x999999);
    for r in 0..rows {
        for col in 0..cols {
            let x = rect.x + col as f32 * cell;
            let y = rect.y + r as f32 * cell;
            let w = (rect.right() - x).min(cell);
            let h = (rect.bottom() - y).min(cell);
            if w > 0.0 && h > 0.0 {
                frame.rect_clipped(
                    Rect::new(x, y, w, h),
                    if (r + col).is_multiple_of(2) { c1 } else { c2 },
                    0.0,
                    clip,
                );
            }
        }
    }
}

fn draw_color_picker(app: &App, frame: &mut Frame<'_>, cp: &ColorPickerLayout, clip: Rect) {
    let p = &{ app.palette };
    frame.rect_clipped(cp.card, widgets::card_bg(p), SETTINGS_CARD_RADIUS, clip);
    let outline = icons::rounded_outline(
        cp.card.x,
        cp.card.y,
        cp.card.w,
        cp.card.h,
        SETTINGS_CARD_RADIUS,
    );
    frame.stroke(&outline, 1.0, p.accent.alpha(0.55), clip);

    // 1. 2D 饱和度 × 明度色域格 (20×14 分块采样，零额外缓冲区且顺滑可读)
    let cols = 20usize;
    let rows = 14usize;
    let cw = cp.sv_rect.w / cols as f32;
    let ch = cp.sv_rect.h / rows as f32;
    for r in 0..rows {
        let v = 1.0 - (r as f32 + 0.5) / rows as f32;
        for c in 0..cols {
            let s = (c as f32 + 0.5) / cols as f32;
            let cell = Rect::new(
                cp.sv_rect.x + c as f32 * cw,
                cp.sv_rect.y + r as f32 * ch,
                cw + 0.6,
                ch + 0.6,
            );
            frame.rect_clipped(cell, hsv_to_rgba(cp.state.h, s, v, 1.0), 0.0, clip);
        }
    }
    let svo = icons::rounded_outline(cp.sv_rect.x, cp.sv_rect.y, cp.sv_rect.w, cp.sv_rect.h, 4.0);
    frame.stroke(&svo, 1.0, p.border, clip);
    let tx = cp.sv_rect.x + cp.state.s.clamp(0.0, 1.0) * cp.sv_rect.w;
    let ty = cp.sv_rect.y + (1.0 - cp.state.v.clamp(0.0, 1.0)) * cp.sv_rect.h;
    let thumb = Rect::new(tx - 5.5, ty - 5.5, 11.0, 11.0);
    frame.rect_clipped(thumb, cp.current_color.alpha(1.0), 5.5, clip);
    let to = icons::rounded_outline(thumb.x, thumb.y, thumb.w, thumb.h, 5.5);
    frame.stroke(&to, 1.6, WHITE, clip);

    // 2. 色相条 (36 段彩虹梯度 + 滑动游标)
    let h_segs = 36usize;
    let hsw = cp.hue_rect.w / h_segs as f32;
    for i in 0..h_segs {
        let hue = (i as f32 + 0.5) / h_segs as f32 * 360.0;
        frame.rect_clipped(
            Rect::new(
                cp.hue_rect.x + i as f32 * hsw,
                cp.hue_rect.y,
                hsw + 0.6,
                cp.hue_rect.h,
            ),
            hsv_to_rgba(hue, 1.0, 1.0, 1.0),
            0.0,
            clip,
        );
    }
    let ho = icons::rounded_outline(
        cp.hue_rect.x,
        cp.hue_rect.y,
        cp.hue_rect.w,
        cp.hue_rect.h,
        4.0,
    );
    frame.stroke(&ho, 1.0, p.border, clip);
    let hx = cp.hue_rect.x + (cp.state.h / 360.0).clamp(0.0, 1.0) * cp.hue_rect.w;
    frame.rect_clipped(
        Rect::new(hx - 2.5, cp.hue_rect.y - 1.5, 5.0, cp.hue_rect.h + 3.0),
        WHITE,
        2.5,
        clip,
    );

    // 3. 透明度条 (棋盘格底 + 16 段渐变 + 游标)
    draw_checkerboard(frame, cp.alpha_rect, clip);
    let a_segs = 16usize;
    let asw = cp.alpha_rect.w / a_segs as f32;
    for i in 0..a_segs {
        let alpha = (i as f32 + 0.5) / a_segs as f32;
        frame.rect_clipped(
            Rect::new(
                cp.alpha_rect.x + i as f32 * asw,
                cp.alpha_rect.y,
                asw + 0.6,
                cp.alpha_rect.h,
            ),
            cp.current_color.alpha(alpha),
            0.0,
            clip,
        );
    }
    let ao = icons::rounded_outline(
        cp.alpha_rect.x,
        cp.alpha_rect.y,
        cp.alpha_rect.w,
        cp.alpha_rect.h,
        4.0,
    );
    frame.stroke(&ao, 1.0, p.border, clip);
    let ax = cp.alpha_rect.x + cp.state.a.clamp(0.0, 1.0) * cp.alpha_rect.w;
    frame.rect_clipped(
        Rect::new(ax - 2.5, cp.alpha_rect.y - 1.5, 5.0, cp.alpha_rect.h + 3.0),
        WHITE,
        2.5,
        clip,
    );

    // 右上角关闭拾色器按钮
    let close_hov =
        app.settings.hover == Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerClose));
    if close_hov {
        frame.rect_clipped(cp.close_rect, p.hover, RADIUS_ROW, clip);
    }
    icons::close(frame, center(cp.close_rect), 6.0, p.text_muted, clip);

    // 4. 语义变量快捷绑定胶囊 (`$frame`, `$card`, `$text`, ...)
    for &(idx, rect, label) in &cp.semantic_rects {
        let hovered = app.settings.hover
            == Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerSemantic(
                idx,
            )));
        widgets::button_sized(
            app,
            frame,
            rect,
            label,
            11.0,
            ButtonRole::Normal,
            true,
            hovered,
            clip,
        );
    }

    // 5. 12 个极性协调快速色板圆点 + 与纸面对比度指示
    for &(idx, rect, col) in &cp.swatch_rects {
        let hovered = app.settings.hover
            == Some(SettingsPart::ThemeStudio(ThemeStudioPart::PickerSwatch(
                idx,
            )));
        frame.rect_clipped(rect, col, 4.0, clip);
        let so = icons::rounded_outline(rect.x, rect.y, rect.w, rect.h, 4.0);
        frame.stroke(
            &so,
            if hovered { 1.6 } else { 0.8 },
            if hovered { p.accent } else { p.border },
            clip,
        );
    }
    if let Some((_, last_rect, _)) = cp.swatch_rects.last() {
        let card_c = app
            .settings
            .theme_studio()
            .and_then(|s| s.preview_theme.as_ref())
            .and_then(|t| t.variant(app.palette.dark))
            .map_or(p.editor_bg, |v| v.palette.editor_bg);
        let ratio = contrast(cp.current_color.over(card_c), card_c);
        let rx = last_rect.right() + 10.0;
        let rw = (cp.card.right() - 10.0 - rx).max(0.0);
        if rw > 42.0 {
            let label = format!("{ratio:.1}:1");
            let info_rect = Rect::new(rx, last_rect.y, rw, last_rect.h);
            ui_text_small(frame, app, rx, info_rect, &label, p.text_muted, clip);
        }
    }
}

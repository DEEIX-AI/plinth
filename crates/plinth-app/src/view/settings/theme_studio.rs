//! 「主题工作室」二级页面的绘制：极性分段顶栏、6 分页栏、对齐双行表单、悬浮拾色器与 TOML 编辑器。

pub(super) mod color_picker;

use plinth_i18n::t;
use plinth_render::{FontKind, Frame, Rect};

use super::super::*;
use super::widgets;
use crate::app::Focus;
use crate::app::settings::theme_studio::{ThemeStudioPart, ThemeStudioTab};
use crate::icons::Direction;
use crate::layout::theme_studio::{StudioRow, ThemeStudioLayout};
use crate::layout::{Setting, SettingsLayout, SettingsPart, settings_thumb};
use plinth_cpui::widgets::Stepper;
use plinth_cpui::{Sizable as _, Widget as _, render_with_input};

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    sub: &ThemeStudioLayout,
) -> Option<Rect> {
    let occluder = sub.color_picker.as_ref().map(|cp| cp.card);

    // 1. 顶部固定吸顶区（极性分段切换 + 操作按钮 + 6 分页 + 错误提示）
    let sticky_clip = Rect::new(
        sub.full_body.x,
        sub.full_body.y,
        sub.full_body.w,
        (sub.scroll_body.y - sub.full_body.y).max(0.0),
    );
    let mut hits = plinth_cpui::HitMap::new();
    frame.within(sticky_clip, |frame| {
        draw_top_controls(app, frame, sub, sticky_clip, occluder, &mut hits);
    });
    if let Some(div) = sub.sticky_divider {
        frame.rect(div, widgets::hairline(&app.palette));
    }

    // 2. 下方独立可滚动内容区
    let clip = sub.scroll_body;
    let mut editing = app
        .settings
        .theme_studio_mut()
        .and_then(|s| s.editing.take());
    let mut source_editor = app
        .settings
        .theme_studio_mut()
        .map(|s| std::mem::take(&mut s.source_editor));
    let mut caret = frame.within(clip, |frame| {
        draw_content(
            app,
            frame,
            sub,
            clip,
            occluder,
            &mut StudioDrafts {
                editing: &mut editing,
                source_editor: source_editor.as_mut(),
            },
            &mut hits,
        )
    });
    if let Some(s) = app.settings.theme_studio_mut() {
        s.editing = editing;
        if let Some(source) = source_editor {
            s.source_editor = source;
        }
    }

    let thumb = settings_thumb(clip, app.settings.scroll, sub.max_scroll());
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        Setting::ThemeStudio.scroll_key(),
        app.settings.scroll,
        thumb.map(|_| clip),
    );
    if let Some(thumb) = thumb {
        let color = look.color(app.palette.scrollbar, app.palette.scrollbar_active);
        frame.rounded(thumb, color, 2.0);
    }

    // 3. 最顶层悬浮拾色器弹窗（裁剪到设置卡片区域以便阴影自然羽化）
    if let Some(cp) = &sub.color_picker {
        // Occlude underlying studio controls so clicks inside the popover fall through to ThemeStudioLayout::part_at.
        hits.push_occlude(cp.card);
        let pop_clip = layout.card;
        frame.within(pop_clip, |frame| {
            color_picker::draw_popover(app, frame, cp, pop_clip, &mut hits);
        });
    }
    app.hits.settings_parts.merge(hits);

    caret = caret.filter(|r| r.bottom() >= clip.y && r.y <= clip.bottom());
    caret
}

fn draw_top_controls(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &ThemeStudioLayout,
    clip: Rect,
    occluder: Option<Rect>,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let p = &app.palette.clone();
    if sub.polarity_track.bottom() >= clip.y && sub.polarity_track.y <= clip.bottom() {
        let dark = app.settings.theme_studio().is_some_and(|s| s.draft.dark);
        let segs = [sub.polarity_rects[0].1, sub.polarity_rects[1].1];
        let labels = [t!("settings-theme-light"), t!("settings-theme-dark")];
        widgets::segmented_pills(
            app,
            frame,
            sub.polarity_track,
            widgets::SegmentedPills {
                segs: &segs,
                labels: &labels,
                active: usize::from(dark),
                occluder,
                slot_override: None,
            },
            clip,
        );
    }

    for (part, rect, label, primary, enabled) in &sub.action_buttons {
        if rect.bottom() < clip.y || rect.y > clip.bottom() {
            continue;
        }
        hits.merge(widgets::button_sized(
            app,
            frame,
            *rect,
            widgets::ButtonStyle {
                label,
                font_size: app.fonts.ui_small,
                role: if *primary {
                    ButtonRole::Primary
                } else {
                    ButtonRole::Normal
                },
                enabled: *enabled,
                action: Some(SettingsPart::ThemeStudio(*part)),
            },
            clip,
        ));
    }

    if !sub.tab_rects.is_empty()
        && sub.tab_track.bottom() >= clip.y
        && sub.tab_track.y <= clip.bottom()
    {
        let active_tab = app
            .settings
            .theme_studio()
            .map_or(ThemeStudioTab::Recipes, |s| s.tab);
        let segs: Vec<Rect> = sub.tab_rects.iter().map(|(_, r)| *r).collect();
        let labels: Vec<&str> = sub.tab_rects.iter().map(|(t, _)| t.label()).collect();
        widgets::segmented_pills(
            app,
            frame,
            sub.tab_track,
            widgets::SegmentedPills {
                segs: &segs,
                labels: &labels,
                active: active_tab.index(),
                occluder,
                slot_override: None,
            },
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

struct StudioDrafts<'a> {
    editing: &'a mut Option<(
        crate::app::settings::theme_studio::ThemeStudioField,
        TextField,
    )>,
    source_editor: Option<&'a mut TextField>,
}

fn draw_content(
    app: &App,
    frame: &mut Frame<'_>,
    sub: &ThemeStudioLayout,
    clip: Rect,
    occluder: Option<Rect>,
    drafts: &mut StudioDrafts<'_>,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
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
            StudioRow::Layer { .. }
            | StudioRow::BuiltinGrid { .. }
            | StudioRow::StyleGrid { .. }
            | StudioRow::SectionToggle { .. }
            | StudioRow::HeadingBar { .. } => {
                draw_studio_layer_and_grid_row(app, frame, row, clip, occluder, hits);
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

                // 左侧色块触发器（点击弹出悬浮拾色器；仅半透明色才展示棋盘底纹）
                let sw_hovered = widgets::hovered_rect(app, *swatch_rect, clip, occluder);
                color_picker::draw_swatch(frame, p, *swatch_rect, *swatch, RADIUS_ROW, clip);
                let sw_border = if *picker_open || sw_hovered {
                    p.accent
                } else {
                    widgets::card_border(p)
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
                    InlineTextBox {
                        field: *field,
                        rect: *field_rect,
                        value,
                        placeholder,
                        is_custom: *is_custom,
                    },
                    clip,
                    occluder,
                    drafts.editing,
                );
                if caret.is_none() {
                    caret = c;
                }

                // 最右侧固定位置重置按钮槽
                if let Some(rr) = reset_rect {
                    draw_reset_btn(
                        app,
                        frame,
                        *rr,
                        clip,
                        occluder,
                        SettingsPart::ThemeStudio(ThemeStudioPart::FieldReset(*field)),
                        hits,
                    );
                }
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
                    InlineTextBox {
                        field: *field,
                        rect: *field_rect,
                        value,
                        placeholder,
                        is_custom: *is_custom,
                    },
                    clip,
                    occluder,
                    drafts.editing,
                );
                if caret.is_none() {
                    caret = c;
                }
                if let Some(rr) = reset_rect {
                    draw_reset_btn(
                        app,
                        frame,
                        *rr,
                        clip,
                        occluder,
                        SettingsPart::ThemeStudio(ThemeStudioPart::FieldReset(*field)),
                        hits,
                    );
                }
            }
            StudioRow::FontLink { .. } | StudioRow::Stepper { .. } | StudioRow::Choice { .. } => {
                draw_studio_field_and_control_row(app, frame, row, clip, occluder, hits);
            }
            StudioRow::Source {
                apply_btn,
                sync_btn,
                open_btn,
                editor_card,
                editor_rect,
                diag_rect,
            } => {
                let apply_role = if app.settings.theme_studio().is_some_and(|s| s.source_dirty) {
                    ButtonRole::Primary
                } else {
                    ButtonRole::Normal
                };
                hits.merge(widgets::button_sized(
                    app,
                    frame,
                    *apply_btn,
                    widgets::ButtonStyle {
                        label: if sync_btn.is_none() {
                            t!("settings-theme-copy-preview")
                        } else {
                            t!("settings-studio-source-apply")
                        },
                        font_size: app.fonts.ui_small,
                        role: apply_role,
                        enabled: true,
                        action: Some(SettingsPart::ThemeStudio(ThemeStudioPart::SourceApply)),
                    },
                    clip,
                ));
                if let Some(sync_btn) = sync_btn {
                    hits.merge(widgets::button_sized(
                        app,
                        frame,
                        *sync_btn,
                        widgets::ButtonStyle {
                            label: t!("settings-studio-source-sync"),
                            font_size: app.fonts.ui_small,
                            role: ButtonRole::Normal,
                            enabled: true,
                            action: Some(SettingsPart::ThemeStudio(ThemeStudioPart::SourceSync)),
                        },
                        clip,
                    ));
                } else {
                    let x = apply_btn.right() + 12.0;
                    let hint = ellipsize(
                        frame,
                        t!("settings-theme-copy-hint"),
                        app.fonts.ui_small,
                        (editor_card.right() - x).max(0.0),
                    );
                    ui_text_small(frame, app, x, *apply_btn, &hint, p.text_muted, clip);
                }
                if let Some(ob) = open_btn {
                    hits.merge(widgets::button_sized(
                        app,
                        frame,
                        *ob,
                        widgets::ButtonStyle {
                            label: t!("settings-studio-open-editor"),
                            font_size: app.fonts.ui_small,
                            role: ButtonRole::Normal,
                            enabled: true,
                            action: Some(SettingsPart::ThemeStudio(ThemeStudioPart::OpenInEditor)),
                        },
                        clip,
                    ));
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
                            p.tint_danger(TintTier::Soft),
                            p.control_radius,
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

                if let Some(source_field) = drafts.source_editor.as_deref_mut() {
                    let lh = super::super::fields::AREA_LINE;
                    let snapped_h = ((editor_rect.h / lh).floor() * lh).max(lh);
                    let draw_rect =
                        Rect::new(editor_rect.x, editor_rect.y, editor_rect.w, snapped_h);
                    let wrap = super::super::fields::wrap_area_field_font(
                        app,
                        frame,
                        draw_rect.w,
                        source_field,
                        focused,
                        FontKind::Mono,
                        app.fonts.code,
                    );
                    let c = super::super::fields::draw_area_field(
                        app,
                        frame,
                        draw_rect,
                        source_field,
                        wrap,
                        "# theme.toml",
                        focused,
                    );
                    if caret.is_none() {
                        caret = c;
                    }
                }
            }
        }
    }
    caret
}

fn draw_studio_layer_and_grid_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: &StudioRow,
    clip: Rect,
    occluder: Option<Rect>,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let p = &app.palette;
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
                return;
            }
            let lock_label = if *locked {
                t!("settings-studio-locked")
            } else {
                t!("settings-studio-lock")
            };
            hits.merge(widgets::button_sized(
                app,
                frame,
                *lock,
                widgets::ButtonStyle {
                    label: lock_label,
                    font_size: app.fonts.ui_small,
                    role: if *locked {
                        ButtonRole::Primary
                    } else {
                        ButtonRole::Normal
                    },
                    enabled: true,
                    action: Some(SettingsPart::ThemeStudio(ThemeStudioPart::ToggleLock(*dim))),
                },
                clip,
            ));
            hits.merge(widgets::button_sized(
                app,
                frame,
                *reroll,
                widgets::ButtonStyle {
                    label: t!("settings-studio-reroll"),
                    font_size: app.fonts.ui_small,
                    role: ButtonRole::Normal,
                    enabled: true,
                    action: Some(SettingsPart::ThemeStudio(ThemeStudioPart::RerollLayer(
                        *dim,
                    ))),
                },
                clip,
            ));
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
            for (_idx, rect, name, card_c, accent_c, active) in items {
                if rect.bottom() < clip.y || rect.y > clip.bottom() {
                    continue;
                }
                let hovered = widgets::hovered_rect(app, *rect, clip, occluder);
                let bg = if *active {
                    p.selected
                } else if hovered {
                    p.hover_fill()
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
            for (_id, rect, name, desc, active) in items {
                if rect.bottom() < clip.y || rect.y > clip.bottom() {
                    continue;
                }
                let hovered = widgets::hovered_rect(app, *rect, clip, occluder);
                let bg = if *active {
                    p.selected
                } else if hovered {
                    p.hover_fill()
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
            section: _,
            row,
            label,
            count,
            expanded,
        } => {
            if row.bottom() < clip.y || row.y > clip.bottom() {
                return;
            }
            let hovered = widgets::hovered_rect(app, *row, clip, occluder);
            if hovered {
                frame.rect_clipped(*row, p.hover_fill(), RADIUS_ROW, clip);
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
                hits.merge(widgets::button_sized(
                    app,
                    frame,
                    *rect,
                    widgets::ButtonStyle {
                        label,
                        font_size: app.fonts.ui_small,
                        role: if selected {
                            ButtonRole::Primary
                        } else {
                            ButtonRole::Normal
                        },
                        enabled: true,
                        action: Some(SettingsPart::ThemeStudio(ThemeStudioPart::SelectHeading(
                            *lvl,
                        ))),
                    },
                    clip,
                ));
            }
        }
        _ => {}
    }
}

fn draw_studio_field_and_control_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: &StudioRow,
    clip: Rect,
    occluder: Option<Rect>,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    let p = &app.palette;
    match row {
        StudioRow::FontLink {
            slot: _,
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
                return;
            }
            let hovered = widgets::pointer_in(app, clip, occluder).is_some_and(|(px, py)| {
                row.contains(px, py) && reset_rect.is_none_or(|rr| !rr.contains(px, py))
            });
            if hovered {
                frame.rect_clipped(*row, p.hover_fill(), RADIUS_ROW, clip);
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
                draw_reset_btn(
                    app,
                    frame,
                    *rr,
                    clip,
                    occluder,
                    SettingsPart::ThemeStudio(ThemeStudioPart::FieldReset(*field)),
                    hits,
                );
            }
        }
        StudioRow::Stepper {
            metric,
            row,
            track,
            minus,
            plus: _,
            label,
            value,
        } => {
            if row.bottom() < clip.y || row.y > clip.bottom() {
                return;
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
            let theme = p.cpui_theme();
            let ctx = app.ui_ctx(theme);
            let node = Stepper::new(
                value.as_str(),
                (
                    Some(SettingsPart::ThemeStudio(ThemeStudioPart::MetricStep(
                        *metric, -1,
                    ))),
                    None,
                    Some(SettingsPart::ThemeStudio(ThemeStudioPart::MetricStep(
                        *metric, 1,
                    ))),
                ),
            )
            .small()
            .width(track.w)
            .height(track.h)
            .button_width(minus.w)
            .editable(false)
            .build(ctx);
            let input = widgets::ui_input_excluding(app, clip, occluder);
            let map = frame.within(clip, |frame| {
                render_with_input(frame, ctx.basis, *track, node, input)
            });
            hits.merge(widgets::clip_hits(map, clip));
        }
        StudioRow::Choice {
            choice,
            row,
            button,
            label,
            value,
        } => {
            if row.bottom() < clip.y || row.y > clip.bottom() {
                return;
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
            hits.merge(widgets::button_sized(
                app,
                frame,
                *button,
                widgets::ButtonStyle {
                    label: value,
                    font_size: app.fonts.ui_small,
                    role: ButtonRole::Normal,
                    enabled: true,
                    action: Some(SettingsPart::ThemeStudio(ThemeStudioPart::ChoiceCycle(
                        *choice,
                    ))),
                },
                clip,
            ));
        }
        _ => {}
    }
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
    let p = &app.palette.clone();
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

struct InlineTextBox<'a> {
    field: crate::app::settings::theme_studio::ThemeStudioField,
    rect: Rect,
    value: &'a str,
    placeholder: &'a str,
    is_custom: bool,
}

fn draw_inline_text_box(
    app: &App,
    frame: &mut Frame<'_>,
    input: InlineTextBox<'_>,
    clip: Rect,
    occluder: Option<Rect>,
    editing: &mut Option<(
        crate::app::settings::theme_studio::ThemeStudioField,
        TextField,
    )>,
) -> Option<Rect> {
    let InlineTextBox {
        field,
        rect: field_rect,
        value,
        placeholder,
        is_custom,
    } = input;
    let p = &app.palette;
    let editing_this = editing.as_ref().map(|(f, _)| *f) == Some(field);
    let hovered = widgets::hovered_rect(app, field_rect, clip, occluder);
    let radius = RADIUS_ROW + 1.0;
    if editing_this {
        frame.rect_clipped(
            field_rect.inset(-1.5, -1.5),
            p.accent.alpha(0.85),
            radius + 1.5,
            clip,
        );
        frame.rect_clipped(field_rect, widgets::card_bg(p), radius, clip);
    } else {
        frame.rect_clipped(field_rect, widgets::pill_bg(p, hovered), radius, clip);
        let outline = icons::rounded_outline(
            field_rect.x,
            field_rect.y,
            field_rect.w,
            field_rect.h,
            radius,
        );
        frame.stroke(&outline, 1.0, widgets::card_border(p), clip);
    }

    let text_area = field_rect.inset(8.0, 0.0);
    if editing_this {
        let focused = app.focus == Focus::ThemeStudioField;
        if let Some((_, mut tf)) = editing.take() {
            let c = super::super::fields::draw_bar_field_sized(
                app,
                frame,
                text_area,
                &mut tf,
                placeholder,
                focused,
                app.fonts.ui_small,
            );
            *editing = Some((field, tf));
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
    rect: Rect,
    clip: Rect,
    occluder: Option<Rect>,
    action: SettingsPart,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    hits.merge(widgets::close_button(
        app,
        frame,
        rect,
        5.5,
        clip,
        occluder,
        Some(action),
    ));
}

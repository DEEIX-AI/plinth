//! 外观设置页「主题」顶栏按钮（随机主题 / 保存 / 还原）绘制。

use plinth_i18n::t;
use plinth_render::Frame;

use super::*;
use crate::layout::settings::themes::{ColorwayAction, ColorwayParts};
use crate::layout::{SettingsLayout, SettingsPage, SettingsPart};

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    hits: &mut plinth_cpui::HitMap<SettingsPart>,
) {
    if layout.page != SettingsPage::Appearance || layout.searching {
        return;
    }
    let clip = layout.body;
    let bar = &layout.theme_bar;
    if bar.shuffle.w <= 0.0 || bar.shuffle.bottom() < clip.y || bar.shuffle.y > clip.bottom() {
        return;
    }

    hits.merge(super::widgets::button_sized(
        app,
        frame,
        bar.shuffle,
        super::widgets::ButtonStyle {
            label: t!("settings-theme-mix-shuffle"),
            font_size: app.fonts.ui,
            role: ButtonRole::Normal,
            enabled: true,
            action: Some(SettingsPart::ThemeMixShuffle),
        },
        clip,
    ));
    if let Some(save) = bar.save {
        hits.merge(super::widgets::button_sized(
            app,
            frame,
            save,
            super::widgets::ButtonStyle {
                label: t!("settings-theme-mix-save"),
                font_size: app.fonts.ui,
                role: ButtonRole::Primary,
                enabled: true,
                action: Some(SettingsPart::ThemeMixSave),
            },
            clip,
        ));
    }
    if let Some(reset) = bar.reset {
        hits.merge(super::widgets::button_sized(
            app,
            frame,
            reset,
            super::widgets::ButtonStyle {
                label: t!("settings-theme-mix-reset"),
                font_size: app.fonts.ui,
                role: ButtonRole::Normal,
                enabled: true,
                action: Some(SettingsPart::ThemeMixReset),
            },
            clip,
        ));
    }
}

pub(super) fn draw_colorways(
    app: &App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    dark: bool,
    parts: ColorwayParts,
    clip: Rect,
) {
    let p = &app.palette;
    let (theme, scheme) = app.colorway_scheme(dark);
    let current = app.selected_colorway(&theme);
    let hovered = widgets::pointer_in(app, clip, None).and_then(|(x, y)| parts.at(x, y));
    let shared = !dark
        && app
            .theme
            .registry
            .select(app.configured_theme(true), true)
            .meta
            .id
            == theme.meta.id;
    let title = if shared {
        format!("{} · {}", row.setting.label(), t!("settings-theme-shared"))
    } else if app.settings_searching() {
        format!("{} · {}", theme.meta.name, row.setting.label())
    } else {
        row.setting.label().to_owned()
    };
    let left = row.row.x + SETTINGS_INSET + 16.0;
    let title = truncate_end(
        frame,
        &title,
        app.fonts.ui_small,
        (parts.control.x - left - 8.0).max(0.0),
    );
    ui_text_small(frame, app, left, row.row, &title, p.text_muted, clip);
    for (action, hit) in parts.buttons() {
        let (x, y) = center(hit);
        let hot = hovered == Some(action);
        let square = |r: f32| Rect::new(x - r, y - r, 2.0 * r, 2.0 * r);
        let i = match action {
            ColorwayAction::Select(i) => i,
            ColorwayAction::Saved => app.colorway_index(&theme, true),
            ColorwayAction::Customize => {
                icons::plus(
                    frame,
                    (x, y),
                    12.0,
                    if hot { p.accent } else { p.text_muted },
                    clip,
                );
                continue;
            }
            ColorwayAction::ResetAccent => {
                icons::refresh(
                    frame,
                    (x, y),
                    if hot { p.accent } else { p.text_muted },
                    clip,
                );
                continue;
            }
        };
        let Some(variant) = theme.colorway_variant(i, scheme) else {
            continue;
        };
        let ink = variant.palette.accent;
        let chip = square(10.0);
        if action == ColorwayAction::Saved {
            let [paper, text, accent] = app.saved_swatch(&theme.meta.id, variant.palette);
            frame.rect_clipped(chip, paper, 5.0, clip);
            frame.rect_clipped(Rect::new(x - 5.0, y - 4.0, 10.0, 3.0), text, 1.5, clip);
            frame.rect_clipped(Rect::new(x - 5.0, y + 1.0, 10.0, 3.0), accent, 1.5, clip);
        } else if let Some(backdrop) = variant.backdrop {
            super::super::backdrop::fill(frame, chip, clip.intersect(chip), backdrop, 1.0, 5.0);
        } else {
            frame.rect_clipped(chip, ink, 5.0, clip);
        }
        frame.stroke(
            &icons::rounded_outline(chip.x, chip.y, chip.w, chip.h, 5.0),
            0.8,
            p.text.alpha(0.17),
            clip,
        );
        if current == action || hot {
            let r = square(12.7);
            let color = if current == action {
                ink.readable(p.group_bg, 2.5)
            } else {
                p.text_dim
            };
            frame.stroke(
                &icons::rounded_outline(r.x, r.y, r.w, r.h, 7.5),
                if current == action { 1.6 } else { 1.0 },
                color,
                clip,
            );
        }
    }
}

/// Use the same animated selection track and hit areas as other segmented controls.
pub(super) fn mode_icons(
    app: &App,
    frame: &mut Frame<'_>,
    segs: &[Rect],
    active: usize,
    clip: Rect,
) {
    use plinth_render::Stroke::{Arc, Circle, Line};
    let p = &app.palette;
    let hover = segs
        .iter()
        .position(|r| widgets::hovered_rect(app, *r, clip, None));
    for (i, &seg) in segs.iter().enumerate() {
        let (x, y) = center(seg);
        let ink = if i == active || hover == Some(i) {
            p.text
        } else {
            p.text_muted
        };
        let clip = clip.intersect(seg);
        match i {
            0 => {
                let screen = icons::rounded_outline(x - 7.0, y - 5.8, 14.0, 10.0, 1.8);
                frame.stroke(&screen, 1.35, ink, clip);
                frame.stroke(
                    &[
                        Line(x, y + 4.2, x, y + 6.4),
                        Line(x - 3.2, y + 6.4, x + 3.2, y + 6.4),
                    ],
                    1.35,
                    ink,
                    clip,
                );
            }
            1 => {
                frame.stroke(&[Circle(x, y, 3.45)], 1.3, ink, clip);
                let rays: [_; 8] = std::array::from_fn(|n| {
                    let (dy, dx) = (std::f32::consts::FRAC_PI_4 * n as f32).sin_cos();
                    Line(x + dx * 5.8, y + dy * 5.8, x + dx * 7.4, y + dy * 7.4)
                });
                frame.stroke(&rays, 1.25, ink, clip);
            }
            _ => frame.stroke(
                &[
                    Arc(x, y, 6.6, 0.32, 4.39),
                    Arc(x + 3.8, y - 3.8, 6.4, 1.17, 3.54),
                ],
                1.35,
                ink,
                clip,
            ),
        }
    }
}

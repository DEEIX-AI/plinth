//! 外观设置页「主题」顶栏按钮（随机主题 / 保存 / 还原）绘制。

use plinth_i18n::t;
use plinth_render::Frame;

use super::*;
use crate::layout::settings::themes::{ColorwayAction, ColorwayParts};
use crate::layout::{SettingsLayout, SettingsPage};

pub(super) fn draw(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    if layout.page != SettingsPage::Appearance || layout.searching {
        return;
    }
    let clip = layout.body;
    let bar = &layout.theme_bar;
    if bar.shuffle.w <= 0.0 || bar.shuffle.bottom() < clip.y || bar.shuffle.y > clip.bottom() {
        return;
    }

    super::widgets::button(
        app,
        frame,
        bar.shuffle,
        t!("settings-theme-mix-shuffle"),
        ButtonRole::Normal,
        true,
        clip,
    );
    if let Some(save) = bar.save {
        super::widgets::button(
            app,
            frame,
            save,
            t!("settings-theme-mix-save"),
            ButtonRole::Primary,
            true,
            clip,
        );
    }
    if let Some(reset) = bar.reset {
        super::widgets::button(
            app,
            frame,
            reset,
            t!("settings-theme-mix-reset"),
            ButtonRole::Normal,
            true,
            clip,
        );
    }
}

fn colorway_name(theme: &plinth_theme::Theme, action: ColorwayAction) -> &str {
    let label = match action {
        ColorwayAction::Select(0) => theme.options.base_colorway.as_ref(),
        ColorwayAction::Select(i) => theme
            .options
            .labels(plinth_theme::ThemeOption::Colorway)
            .nth(i - 1),
        ColorwayAction::Saved => return t!("settings-theme-saved-colors"),
        ColorwayAction::Customize => return t!("settings-theme-customize-palette"),
        ColorwayAction::ResetAccent => return t!("settings-theme-reset-accent"),
    };
    label.map_or(t!("settings-theme-option-default"), |l| {
        l.display_name(plinth_i18n::locale() == plinth_i18n::Locale::ZhCn)
    })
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
    let shared =
        !dark && app.themes.select(app.configured_theme(true), true).meta.id == theme.meta.id;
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

/// An inactive scheme previews locally, so moving across a row never flashes the whole window.
pub(super) fn draw_inactive_preview(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let Some(crate::layout::SettingsPart::Colorway(dark, action)) = app.settings.hover else {
        return;
    };
    let Some(hit) = layout.colorways[dark as usize].and_then(|parts| parts.button(action)) else {
        return;
    };
    let clip = layout.body;
    if !widgets::hovered_rect(app, hit, clip, None) {
        return;
    }
    let (theme, scheme) = app.colorway_scheme(dark);
    if scheme == app.palette.dark {
        return;
    }
    let index = match action {
        ColorwayAction::Select(i) => i,
        ColorwayAction::Saved => app.colorway_index(&theme, true),
        _ => return,
    };
    let Some(variant) = theme.colorway_variant(index, scheme) else {
        return;
    };
    let palette = variant.palette;
    let saved = action == ColorwayAction::Saved;
    let [paper, text, accent] = if saved {
        app.saved_swatch(&theme.meta.id, palette)
    } else {
        [palette.editor_bg, palette.text, palette.accent]
    };
    let w = 178.0_f32.min(clip.w - 16.0);
    let h = 76.0;
    if w < 80.0 || clip.h < h + 16.0 {
        return;
    }
    let x = (center(hit).0 - w / 2.0).clamp(clip.x + 8.0, clip.right() - 8.0 - w);
    let y = if hit.y >= clip.y + h + 10.0 {
        hit.y - h - 5.0
    } else {
        hit.bottom() + 5.0
    };
    if y + h > clip.bottom() {
        return;
    }
    let card = Rect::new(x, y, w, h);
    draw_card(frame, &app.palette, card, 11.0, palette.frame_bg.alpha(1.0));
    if let Some(bg) = variant.backdrop {
        super::super::backdrop::fill(frame, card, clip.intersect(card), bg, 1.0, 11.0);
    }
    let page = card.inset(10.0, 10.0);
    frame.rect_clipped(page, paper, 6.0, clip);
    let (top, bottom) = two_lines(page);
    let name = truncate_end(frame, &theme.meta.name, app.fonts.ui, page.w - 20.0);
    widgets::ui_text_medium(frame, app, page.x + 10.0, top, &name, text, page);
    let label = truncate_end(
        frame,
        colorway_name(&theme, action),
        app.fonts.ui_small,
        page.w - 20.0,
    );
    ui_text_small(
        frame,
        app,
        page.x + 10.0,
        bottom,
        &label,
        accent.readable(paper, 3.5),
        page,
    );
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

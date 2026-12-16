//! 外观设置页「主题」顶栏按钮（随机主题 / 保存 / 还原）绘制。

use plinth_i18n::t;
use plinth_render::Frame;

use super::*;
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

/// 指向色样时预览名称，保留行左侧的当前值。
pub(super) fn draw_colorways(
    app: &App,
    frame: &mut Frame<'_>,
    parts: crate::layout::settings::themes::ColorwayParts,
    clip: Rect,
) {
    use crate::app::settings::theme_studio::meta::hsv_to_rgba;
    use crate::layout::settings::themes::ColorwayAction;
    use plinth_render::{ColorStop, GradientShape};
    use plinth_theme::ThemeOption::Colorway;

    let p = &app.palette;
    let theme = app.themes.select(app.configured_theme(p.dark), p.dark);
    let current = app.theme_option_index(Colorway);
    let hovered = widgets::pointer_in(app, clip, None).and_then(|(x, y)| parts.at(x, y));
    for (action, hit) in parts.buttons() {
        let (x, y) = center(hit);
        let circle = |r: f32| Rect::new(x - r, y - r, r * 2.0, r * 2.0);
        let hot = hovered == Some(action);
        if hot {
            frame.rect_clipped(circle(14.0), p.hover_fill(), 14.0, clip);
        }
        match action {
            ColorwayAction::Select(i) => {
                let Some(variant) = theme.colorway_variant(i, p.dark) else {
                    continue;
                };
                let accent = variant.palette.accent;
                if i == current {
                    frame.rect_clipped(circle(14.0), accent, 14.0, clip);
                    frame.rect_clipped(circle(12.0), widgets::card_bg(p), 12.0, clip);
                }
                let radius = if hot && i != current { 11.5 } else { 10.0 };
                frame.rect_clipped(circle(radius + 0.5), p.border, radius + 0.5, clip);
                let inner = circle(radius);
                if let Some(bg) = variant.backdrop {
                    super::super::backdrop::fill(
                        frame,
                        inner,
                        clip.intersect(inner),
                        bg,
                        1.0,
                        radius,
                    );
                } else {
                    frame.rect_clipped(inner, accent, radius, clip);
                }
            }
            ColorwayAction::Customize => {
                let stops = [0.0, 0.25, 0.5, 0.75, 1.0]
                    .map(|u| ColorStop::new(hsv_to_rgba(330.0 - u * 305.0, 0.69, 0.92, 1.0), u));
                let r = if hot { 11.5 } else { 10.5 };
                frame.fill_gradient(circle(r), r, GradientShape::Linear(135.0), &stops, clip);
                frame.rect_clipped(circle(8.0), widgets::card_bg(p), 8.0, clip);
                icons::plus(frame, (x, y), 8.0, p.text, clip);
            }
            ColorwayAction::ResetAccent => icons::refresh(frame, (x, y), p.text, clip),
        }
    }
    if let Some(action) = hovered
        && let Some(hit) = parts.button(action)
    {
        let label = match action {
            ColorwayAction::Select(i) => app.theme_option_name(Colorway, i),
            ColorwayAction::Customize => t!("settings-theme-customize-palette"),
            ColorwayAction::ResetAccent => t!("settings-theme-reset-accent"),
        };
        super::super::tooltip::draw_tip(app, frame, (hit, label, false), 1.0);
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
    let hint = match hover.unwrap_or(active) {
        0 => t!("settings-theme-system"),
        1 => t!("settings-theme-light"),
        _ => t!("settings-theme-dark"),
    };
    let left = segs[0].x - 14.0 - frame.measure(FontKind::Ui, app.fonts.ui_small, hint);
    if left > clip.x + 135.0 {
        ui_text_small(frame, app, left, segs[0], hint, p.text_muted, clip);
    }
}

pub(super) fn draw_color(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    dark: bool,
    role: crate::layout::settings::themes::ColorRole,
    clip: Rect,
) -> Option<Rect> {
    let p = &app.palette;
    let field = row.control;
    let x = row.row.x + SETTINGS_INSET;
    let mut name = role.label().to_owned();
    if app.settings_searching() {
        let section = if dark {
            Setting::DarkTheme
        } else {
            Setting::LightTheme
        };
        name = format!("{} · {name}", section.label());
    }
    let room = (field.x - x - 10.0).max(0.0);
    let name = widgets::truncate_medium_end(frame, &name, app.fonts.ui, room);
    let end = widgets::ui_text_medium(frame, app, x, field, &name, p.text, clip);
    if let Some((setting, message)) = &app.settings.error
        && *setting == row.setting
    {
        let error = ellipsize(
            frame,
            message,
            app.fonts.ui_small,
            (field.x - end - 20.0).max(0.0),
        );
        ui_text_small(frame, app, end + 10.0, field, &error, p.error, clip);
    }
    let color = app.theme_ink(dark, role);
    let value = plinth_theme::format_hex_rgb(color);
    if row.row.h <= SETTINGS_ROW {
        let hot = widgets::hovered_rect(app, field, clip, None);
        frame.rect_clipped(field, widgets::pill_bg(p, hot), 7.0, clip);
        let area = clip.intersect(field);
        let chip = Rect::new(field.x + 9.0, field.y + field.h / 2.0 - 8.0, 16.0, 16.0);
        frame.rect_clipped(chip, color, 4.0, area);
        frame.stroke(
            &icons::rounded_outline(chip.x, chip.y, chip.w, chip.h, 4.0),
            1.0,
            p.text.alpha(0.14),
            area,
        );
        label(
            frame,
            app,
            app.fonts.ui,
            (chip.right() + 8.0, field),
            &value,
            p.text,
            area,
        );
        return None;
    }
    let samples = role.samples(dark);
    for (idx, rect) in crate::layout::settings::themes::swatches(row.row) {
        let Some(i) = idx else {
            widgets::reset_link(app, frame, rect, t!("settings-color-reset"), true, clip);
            continue;
        };
        let (cx, cy) = center(rect);
        let radius = (rect.w / 2.0 - 4.0).clamp(2.0, 10.0);
        let sample = plinth_theme::Rgba::hex(samples[i]);
        let hot = widgets::hovered_rect(app, rect, clip, None);
        let circle = |r: f32| Rect::new(cx - r, cy - r, r * 2.0, r * 2.0);
        if color == sample || hot {
            frame.stroke(
                &[plinth_render::Stroke::Circle(cx, cy, radius + 2.5)],
                1.5,
                if color == sample {
                    p.accent
                } else {
                    p.text_muted
                },
                clip,
            );
        }
        frame.rect_clipped(circle(radius), sample, radius, clip);
        frame.stroke(
            &[plinth_render::Stroke::Circle(cx, cy, radius)],
            1.0,
            p.text.alpha(0.14),
            clip,
        );
    }
    draw_field(app, frame, row, clip)
}

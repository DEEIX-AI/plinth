//! 外观设置页「主题」顶栏按钮（随机主题 / 保存 / 还原）绘制。

use plinth_i18n::t;
use plinth_render::Frame;

use super::*;
use crate::layout::settings::themes::{ColorPanel, ColorRole, PaletteSample, palette_tiles};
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
}

/// Each tile shows real ink on paper, with the accent as a short underline.
pub(super) fn draw_palette(
    app: &App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    dark: bool,
    panel: Option<ColorPanel>,
    clip: Rect,
) {
    let p = &app.palette;
    let x = row.row.x + SETTINGS_INSET;
    let mut name = Cow::Borrowed(row.setting.label());
    if app.settings_searching() {
        let section = if dark {
            Setting::DarkTheme
        } else {
            Setting::LightTheme
        };
        name = Cow::Owned(format!("{} · {name}", section.label()));
    }
    let room = (row.control.x - x - 10.0).max(0.0);
    let name = widgets::truncate_medium_end(frame, &name, app.fonts.ui, room);
    widgets::ui_text_medium(frame, app, x, row.control, &name, p.text, clip);

    let (theme, selected) = app.theme_swatches(dark);
    let mut tip = None;
    for (i, hit) in palette_tiles(row.control).into_iter().enumerate() {
        let sample = PaletteSample::ALL.get(i).copied();
        let active = selected == sample;
        let hot = widgets::hovered_rect(app, hit, clip, panel.map(|p| p.card));
        let (cx, cy) = center(hit);
        let side = (hit.w.min(hit.h) - 7.0).max(1.0);
        let tile = Rect::new(cx - side * 0.5, cy - side * 0.5, side, side);
        let colors = match sample {
            Some(sample) => Some(sample.colors(dark).map_or(theme, |rgb| rgb.map(Color::hex))),
            None if active => {
                // Even with the other appearance active, show the actual custom colors.
                let custom = app.scheme_palette(dark);
                Some([custom.editor_bg, custom.text, custom.accent])
            }
            None => None,
        };
        let [paper, ink, _] = colors.unwrap_or([widgets::pill_bg(p, hot), p.text, p.accent]);
        frame.rect_clipped(tile, paper, 5.0, clip);
        let size = 12.0_f32.min(side * 0.56);
        let w = frame.measure(FontKind::Ui, size, "Aa");
        let content = Rect::new(
            tile.x,
            tile.y,
            side,
            if colors.is_some() { side - 4.0 } else { side },
        );
        if let Some([_, _, accent]) = colors {
            let edge = icons::rounded_outline(tile.x, tile.y, side, side, 5.0);
            frame.stroke(&edge, 1.0, p.text.alpha(0.15), clip);
            frame.rect_clipped(
                Rect::new(cx - w * 0.5, tile.bottom() - 6.0, w, 2.5),
                accent,
                1.25,
                clip,
            );
        }
        if sample.is_some() {
            label(
                frame,
                app,
                size,
                (cx - w * 0.5, content),
                "Aa",
                ink,
                clip.intersect(tile),
            );
        } else {
            icons::ui(
                frame,
                icons::UiIcon::Pencil,
                center(content),
                side.min(14.0),
                ink,
                clip.intersect(tile),
            );
        }
        if active || hot {
            let ring = tile.inset(-2.0, -2.0);
            let edge = icons::rounded_outline(ring.x, ring.y, ring.w, ring.h, 7.0);
            frame.stroke(
                &edge,
                if active { 1.5 } else { 1.0 },
                if active { p.accent } else { p.text_dim },
                clip,
            );
        }
        if hot && panel.is_none() {
            let name = sample.map_or_else(
                || t!("settings-theme-customize-palette"),
                PaletteSample::label,
            );
            tip = Some((tile, name, false));
        }
    }
    if let Some(tip) = tip {
        super::super::tooltip::draw_tip(app, frame, tip, 1.0);
    }
}

/// A white-to-hue ramp under a transparent-to-black ramp gives the continuous HSV plane.
pub(super) fn draw_picker(
    app: &mut App,
    frame: &mut Frame<'_>,
    panel: ColorPanel,
    clip: Rect,
) -> Option<Rect> {
    use super::theme_studio::color_picker::draw_slider_knob;
    use crate::app::settings::theme_studio::meta::hsv_to_rgba;
    use plinth_render::{ColorStop, GradientShape::Linear};
    let (Setting::ThemePalette { dark }, field) = app.settings.editing.as_ref()? else {
        return None;
    };
    let picker = app.settings.color_picker?;
    let role = picker.role;
    let p = &app.palette;
    let ColorPanel {
        card, plane, hue, ..
    } = panel;
    let pure = hsv_to_rgba(picker.h, 1.0, 1.0, 1.0);
    draw_card(frame, p, card, 13.0, p.popup_bg.alpha(1.0));
    widgets::segmented_pills(
        app,
        frame,
        panel.tabs,
        &panel.roles(),
        &ColorRole::ALL.map(ColorRole::label),
        role as usize,
        None,
        None,
        clip,
    );
    frame.fill_gradient(
        plane,
        6.0,
        Linear(90.0),
        &[
            ColorStop::new(Color::hex(0xffffff), 0.0),
            ColorStop::new(pure, 1.0),
        ],
        clip,
    );
    frame.fill_gradient(
        plane,
        6.0,
        Linear(180.0),
        &[
            ColorStop::new(Color::hex(0).alpha(0.0), 0.0),
            ColorStop::new(Color::hex(0), 1.0),
        ],
        clip,
    );
    let spectrum = [
        0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000,
    ];
    let stops: [_; 7] =
        std::array::from_fn(|i| ColorStop::new(Color::hex(spectrum[i]), i as f32 / 6.0));
    frame.fill_gradient(hue, hue.h / 2.0, Linear(90.0), &stops, clip);
    draw_slider_knob(
        frame,
        (
            plane.x + picker.s * plane.w,
            plane.y + (1.0 - picker.v) * plane.h,
        ),
        6.0,
        picker.color(),
        p,
        clip,
    );
    draw_slider_knob(
        frame,
        (hue.x + picker.h / 360.0 * hue.w, hue.y + hue.h / 2.0),
        6.5,
        pure,
        p,
        clip,
    );
    let selected = plinth_theme::parse_hex_rgb(field.text());
    for (hit, rgb) in panel.swatches().zip(role.samples(*dark)) {
        let color = Color::hex(rgb);
        let (x, y) = center(hit);
        let side = (hit.w.min(hit.h) - 4.0).max(2.0);
        let chip = Rect::new(x - side / 2.0, y - side / 2.0, side, side);
        let radius = (side / 4.0).min(4.0);
        let hot = widgets::hovered_rect(app, hit, clip, None);
        let outline = icons::rounded_outline(chip.x, chip.y, chip.w, chip.h, radius);
        frame.rect_clipped(chip, color, radius, clip);
        frame.stroke(&outline, 1.0, p.text.alpha(0.16), clip);
        if hot {
            let outer = chip.inset(-1.5, -1.5);
            let ring = icons::rounded_outline(outer.x, outer.y, outer.w, outer.h, radius + 1.5);
            frame.stroke(&ring, 1.2, p.text_muted, clip);
        }
        if selected == Some(color) {
            let ink = if color.luminance() > 0.18 {
                Color::hex(0x181818)
            } else {
                Color::hex(0xffffff)
            };
            icons::check(frame, (x, y), side * 0.5, ink, clip);
        }
    }

    let error = app.settings.error.as_ref().map(|(_, error)| error);
    let field = panel.hex;
    frame.rect_clipped(field, widgets::pill_bg(p, false), RADIUS_ROW, clip);
    let edge = icons::rounded_outline(field.x, field.y, field.w, field.h, RADIUS_ROW);
    frame.stroke(
        &edge,
        1.0,
        if error.is_some() { p.error } else { p.accent },
        clip,
    );
    let chip = Rect::new(field.x + 8.0, field.y + 6.0, 14.0, 14.0);
    frame.rect_clipped(chip, picker.color(), 3.5, clip);
    let edge = icons::rounded_outline(chip.x, chip.y, chip.w, chip.h, 3.5);
    frame.stroke(&edge, 1.0, p.text.alpha(0.15), clip);
    widgets::reset_link(
        app,
        frame,
        panel.reset,
        t!("settings-color-reset"),
        true,
        clip,
    );
    if let Some(message) = error {
        // Keep the reset button and both picker axes available when validation fails.
        let bottom = Rect::new(
            field.right() + 6.0,
            field.y,
            panel.reset.x - field.right() - 6.0,
            field.h,
        );
        let message = ellipsize(frame, message, app.fonts.ui_small, bottom.w.max(0.0));
        ui_text_small(frame, app, bottom.x, bottom, &message, p.error, clip);
    }
    let (setting, mut input) = app.settings.editing.take()?;
    let rect = Rect::new(
        chip.right() + 6.0,
        field.y,
        (field.right() - chip.right() - 10.0).max(0.0),
        field.h,
    );
    let caret = draw_bar_field(
        app,
        frame,
        rect,
        &mut input,
        "#RRGGBB",
        app.focus == Focus::Setting,
    );
    app.settings.editing = Some((setting, input));
    caret
}

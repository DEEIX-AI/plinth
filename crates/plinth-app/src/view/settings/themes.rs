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

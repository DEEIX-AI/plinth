//! `plinth-cpui` 命中测试单元测试。

use plinth_render::Rect;

use crate::HitMap;

#[test]
fn hit_map_prefers_topmost_entry() {
    let mut hits = HitMap::new();
    hits.push(Rect::new(0.0, 0.0, 100.0, 100.0), "outer");
    hits.push(Rect::new(20.0, 20.0, 40.0, 40.0), "inner");

    assert_eq!(hits.at(10.0, 10.0), Some(&"outer"));
    assert_eq!(hits.at(30.0, 30.0), Some(&"inner"));
    assert_eq!(hits.at(150.0, 10.0), None);
    assert_eq!(
        hits.rect_of(&"inner"),
        Some(Rect::new(20.0, 20.0, 40.0, 40.0))
    );
}

fn sample_theme(dark: bool) -> crate::Theme {
    crate::Theme {
        dark,
        text: Color::hex(if dark { 0xf4f4f5 } else { 0x1e1e1e }),
        text_muted: Color::hex(0x666666),
        text_dim: Color::hex(0x999999),
        accent: Color::hex(0x2563eb),
        accent_fill: Color::hex(0x2563eb),
        text_on_accent: Color::hex(0xffffff),
        error: Color::hex(0xdc2626),
        success: Color::hex(0x16a34a),
        hover: Color::hex(0xe5e7eb),
        selected_inactive: Color::hex(0xd1d5db),
        surface: Color::hex(if dark { 0x222226 } else { 0xffffff }),
        surface_border: Color::hex(0x000000).alpha(0.08),
        divider: Color::hex(0x000000).alpha(0.06),
        switch_off: Color::hex(0xd4d4d8),
        switch_knob: Color::hex(0xffffff),
        control_height: 28.0,
        icon_button_size: 28.0,
        dialog_button_width: 84.0,
        row_radius: 6.0,
        card_radius: 10.0,
        panel_pad: 20.0,
    }
}

use plinth_render::{Color, FontKind, Renderer};

#[test]
fn imperative_widgets_render_offscreen_without_panics() {
    let mut renderer =
        Renderer::offscreen(400.0, 320.0, 1.0, Color::hex(0xf8fafc), None, None).unwrap();
    let theme = sample_theme(false);
    let metrics = renderer.metrics(FontKind::Ui, 13.0);
    let basis = crate::TextBasis {
        ui_size: 13.0,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    };
    let clip = Rect::new(0.0, 0.0, 400.0, 320.0);

    renderer.draw(|frame| {
        crate::widgets::paint_card_surface(
            frame,
            &theme,
            Rect::new(12.0, 12.0, 376.0, 296.0),
            clip,
        );
        crate::widgets::paint_inset_surface(
            frame,
            &theme,
            Rect::new(24.0, 24.0, 352.0, 36.0),
            7.0,
            clip,
        );

        crate::widgets::paint_badge(
            frame,
            &theme,
            basis,
            Rect::new(24.0, 70.0, 72.0, 20.0),
            "Ready",
            11.0,
            crate::widgets::BadgeTone::Success,
            clip,
        );
        crate::widgets::paint_button(
            frame,
            &theme,
            basis,
            Rect::new(110.0, 68.0, 88.0, 28.0),
            "Apply",
            13.0,
            crate::widgets::ButtonKind::Primary,
            true,
            true,
            clip,
        );
        crate::widgets::paint_segment_track(
            frame,
            &theme,
            Rect::new(24.0, 108.0, 180.0, 28.0),
            theme.surface,
            Some(Rect::new(26.0, 110.0, 56.0, 24.0)),
            clip,
        );
        let segs = [
            Rect::new(26.0, 146.0, 70.0, 24.0),
            Rect::new(98.0, 146.0, 70.0, 24.0),
            Rect::new(170.0, 146.0, 72.0, 24.0),
        ];
        crate::widgets::paint_segmented(
            frame,
            &theme,
            basis,
            Rect::new(24.0, 144.0, 220.0, 28.0),
            &segs,
            &["One", "Two", "Three"],
            1,
            Some(0),
            None,
            12.0,
            clip,
        );
        crate::widgets::paint_select(
            frame,
            &theme,
            basis,
            Rect::new(24.0, 182.0, 160.0, 28.0),
            13.0,
            crate::widgets::SelectState {
                swatch: Some(theme.accent),
                hovered: true,
                ..crate::widgets::SelectState::new("System")
            },
            clip,
        );
        let stepper_rect = Rect::new(200.0, 182.0, 128.0, 28.0);
        crate::widgets::paint_stepper_chrome(
            frame,
            &theme,
            basis,
            stepper_rect,
            crate::widgets::StepperParts::new(stepper_rect, 28.0),
            13.0,
            crate::widgets::StepperState {
                value: "16",
                can_decrease: true,
                can_increase: false,
                decrease_hovered: true,
                increase_hovered: false,
                value_hovered: false,
                editing: true,
            },
            clip,
        );
        crate::widgets::paint_search_chrome(
            frame,
            &theme,
            Rect::new(24.0, 224.0, 240.0, 28.0),
            crate::widgets::SearchChromeState {
                focused: true,
                fill: None,
                icon_color: theme.muted_heading_color(),
                clear: Some(Rect::new(240.0, 228.0, 20.0, 20.0)),
                clear_hovered: true,
            },
            clip,
        );
    });

    let ascii_y = basis.caps_baseline(Rect::new(0.0, 0.0, 100.0, 28.0), 13.0, "Hello");
    let cjk_y = basis.caps_baseline(Rect::new(0.0, 0.0, 100.0, 28.0), 13.0, "设置标题");
    assert!(ascii_y > 13.0 && ascii_y < 28.0);
    assert!(cjk_y > 13.0 && cjk_y < 28.0);

    let mut rgba = Vec::new();
    renderer.image().unwrap().write_rgba(&mut rgba);
    assert!(rgba.iter().any(|&b| b != 0 && b != 255));
}

#[test]
fn paint_switch_changes_output_by_progress_and_state() {
    let mut renderer =
        Renderer::offscreen(60.0, 40.0, 1.0, Color::hex(0x18181b), None, None).unwrap();
    let theme = sample_theme(true);
    let clip = Rect::new(0.0, 0.0, 60.0, 40.0);
    let track = Rect::new(10.0, 10.0, 38.0, 20.0);

    let render_switch = |renderer: &mut Renderer, state: crate::widgets::SwitchState| -> Vec<u8> {
        renderer.invalidate();
        renderer.draw(|frame| {
            crate::widgets::paint_switch(frame, &theme, track, state, clip);
        });
        let mut rgba = Vec::new();
        renderer.image().unwrap().write_rgba(&mut rgba);
        rgba
    };

    let off = render_switch(&mut renderer, crate::widgets::SwitchState::new(false));
    let mid = render_switch(
        &mut renderer,
        crate::widgets::SwitchState {
            on: true,
            progress: Some(0.5),
            hovered: false,
            enabled: true,
        },
    );
    let on = render_switch(&mut renderer, crate::widgets::SwitchState::new(true));

    assert_ne!(off, mid);
    assert_ne!(mid, on);
    assert_ne!(off, on);
}

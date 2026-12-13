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
    if dark {
        crate::Theme::default_dark()
    } else {
        crate::Theme::default_light()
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

#[test]
fn hover_refinement_and_keyboard_modality_suppression() {
    let mut renderer =
        Renderer::offscreen(140.0, 60.0, 1.0, Color::hex(0xf8fafc), None, None).unwrap();
    let metrics = renderer.metrics(FontKind::Ui, 13.0);
    let basis = crate::TextBasis {
        ui_size: 13.0,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    };
    let area = Rect::new(0.0, 0.0, 140.0, 60.0);

    let render_with = |renderer: &mut Renderer, input: crate::FrameInput<'_, &str>| -> Vec<u8> {
        renderer.invalidate();
        renderer.draw(|frame| {
            let btn = crate::box_()
                .size(100.0, 32.0)
                .bg(Color::hex(0xe2e8f0))
                .rounded(6.0)
                .hover(|s| s.bg(Color::hex(0x2563eb)))
                .active(|s| s.bg(Color::hex(0x1d4ed8)))
                .focus_visible(|s| s.border(2.0, Color::hex(0xdc2626)))
                .hit("btn");
            let root = crate::vstack().w_full().h_full().p(10.0).child(btn);
            let _ = crate::render_with_input(frame, basis, area, root, input);
        });
        let mut rgba = Vec::new();
        renderer.image().unwrap().write_rgba(&mut rgba);
        rgba
    };

    let idle = render_with(&mut renderer, crate::FrameInput::default());
    let hovered = render_with(
        &mut renderer,
        crate::FrameInput::pointer(Some((30.0, 20.0))),
    );
    let active = render_with(
        &mut renderer,
        crate::FrameInput::pointer(Some((30.0, 20.0))).with_pressed(Some(&"btn")),
    );
    let keyboard_over_pointer = render_with(
        &mut renderer,
        crate::FrameInput::pointer(Some((30.0, 20.0)))
            .with_modality(crate::InputModality::Keyboard),
    );
    let keyboard_focused = render_with(
        &mut renderer,
        crate::FrameInput::pointer(Some((30.0, 20.0)))
            .with_focused(Some(&"btn"))
            .with_modality(crate::InputModality::Keyboard),
    );

    assert_ne!(idle, hovered);
    assert_ne!(hovered, active);
    assert_eq!(idle, keyboard_over_pointer);
    assert_ne!(idle, keyboard_focused);
}

#[test]
fn hit_map_hover_changed_and_dirty_rect_cover_transition() {
    let mut hits = HitMap::new();
    let r1 = Rect::new(10.0, 10.0, 40.0, 20.0);
    let r2 = Rect::new(80.0, 10.0, 40.0, 20.0);
    hits.push(r1, "first");
    hits.push(r2, "second");

    assert!(!hits.hover_changed(Some((20.0, 20.0)), Some((25.0, 20.0))));
    assert_eq!(
        hits.hover_dirty_rect(Some((20.0, 20.0)), Some((25.0, 20.0))),
        None
    );

    assert!(hits.hover_changed(Some((20.0, 20.0)), Some((90.0, 20.0))));
    assert_eq!(
        hits.hover_dirty_rect(Some((20.0, 20.0)), Some((90.0, 20.0))),
        Some(Rect::new(10.0, 10.0, 110.0, 20.0))
    );
}

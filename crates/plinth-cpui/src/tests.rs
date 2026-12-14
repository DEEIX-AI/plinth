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

use plinth_render::{Color, FontKind, Renderer};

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

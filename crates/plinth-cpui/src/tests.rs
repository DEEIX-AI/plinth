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

#[test]
fn hit_map_rects_preserves_order_and_skips_occluders() {
    let mut hits = HitMap::new();
    let r1 = Rect::new(0.0, 0.0, 100.0, 40.0);
    let occ = Rect::new(10.0, 10.0, 80.0, 80.0);
    let r2 = Rect::new(20.0, 20.0, 30.0, 20.0);
    hits.push(r1, "first");
    hits.push_occlude(occ);
    hits.push(r2, "second");
    hits.push(Rect::new(0.0, 0.0, 0.0, 10.0), "empty");

    let rects: Vec<Rect> = hits.rects().collect();
    assert_eq!(rects, vec![r1, r2]);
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

#[test]
fn state_pair_tints_descendants_but_not_nested_buttons() {
    let mut renderer =
        Renderer::offscreen(80.0, 24.0, 1.0, Color::hex(0xffffff), None, None).unwrap();
    let basis = crate::TextBasis {
        ui_size: 13.0,
        x_height: 7.0,
        cap_height: 10.0,
    };
    let area = Rect::new(0.0, 0.0, 80.0, 24.0);
    let pair = plinth_theme::ColorPair {
        background: Color::hex(0x101020),
        foreground: Color::hex(0xffeecc),
    };
    renderer.draw(|frame| {
        let icon = || {
            crate::custom_tinted(
                (20.0, 24.0),
                Color::hex(0x11aa55),
                |frame, rect, _, color| frame.rect(rect, color),
            )
        };
        let row = crate::hstack()
            .size(80.0, 24.0)
            .hover(|s| s.colors(pair))
            .hit("tab")
            .child(crate::hstack().child(icon()))
            .child(icon().hit("close"));
        let input = crate::FrameInput::pointer(Some((60.0, 10.0)));
        let _ = crate::render_with_input(frame, basis, area, row, input);
    });
    let mut rgba = Vec::new();
    renderer.image().unwrap().write_rgba(&mut rgba);
    let pixel = |x: usize| &rgba[(10 * 80 + x) * 4..(10 * 80 + x) * 4 + 3];
    assert_eq!(pixel(60), &[0x10, 0x10, 0x20]);
    assert_eq!(pixel(10), &[0xff, 0xee, 0xcc]);
    assert_eq!(pixel(30), &[0x11, 0xaa, 0x55]);
}

#[test]
fn action_button_repaints_label_and_fill_together_on_hover_and_press() {
    use crate::widgets::{ButtonKind, Theme, action_button};
    let mut theme = Theme::default_light();
    theme.controls.primary.hover = plinth_theme::ColorPair {
        background: Color::hex(0xffffff),
        foreground: Color::hex(0x000000),
    };
    theme.controls.primary.pressed = plinth_theme::ColorPair {
        background: Color::hex(0x000000),
        foreground: Color::hex(0xffffff),
    };
    let mut renderer =
        Renderer::offscreen(100.0, 28.0, 1.0, Color::hex(0xbbbbbb), None, None).unwrap();
    let metrics = renderer.metrics(FontKind::Ui, 18.0);
    let basis = crate::TextBasis {
        ui_size: 18.0,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    };
    let area = Rect::new(0.0, 0.0, 100.0, 28.0);
    for (pressed, bg, fg) in [(false, 255u8, 0u8), (true, 0, 255)] {
        renderer.invalidate();
        renderer.draw(|frame| {
            let btn = action_button(&theme, 18.0, "HHHH", ButtonKind::Primary, "ok").w(100.0);
            let input = crate::FrameInput::pointer(Some((50.0, 14.0)))
                .with_pressed(pressed.then_some(&"ok"));
            let _ = crate::render_with_input(frame, basis, area, btn, input);
        });
        let mut rgba = Vec::new();
        renderer.image().unwrap().write_rgba(&mut rgba);
        assert_eq!(rgba[(14 * 100 + 10) * 4], bg);
        assert!(
            rgba.as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .any(|(i, px)| (25..75).contains(&(i % 100)) && px[0].abs_diff(fg) < 32),
            "label lost its ink, pressed={pressed}"
        );
    }
}

#[test]
fn rendered_state_swatches_keep_contrast_on_all_builtin_editor_surfaces() {
    use plinth_theme::{CONTROL_CONTRAST, ThemeOption, builtin_themes};
    let mut renderer = Renderer::offscreen(2.0, 16.0, 1.0, Color::hex(0), None, None).unwrap();
    for theme in builtin_themes() {
        for index in 0..=theme.options.labels(ThemeOption::Colorway).len() {
            for dark in [false, true] {
                let palette = theme.colorway_variant(index, dark).unwrap().palette;
                let surface = palette.editor_surface();
                let ui = palette.control_colors(surface);
                let pairs = [
                    ui.primary.normal,
                    ui.primary.hover,
                    ui.primary.pressed,
                    ui.secondary.normal,
                    ui.secondary.hover,
                    ui.secondary.pressed,
                    ui.ghost.hover,
                    ui.ghost.pressed,
                    ui.danger.normal,
                    ui.danger.hover,
                    ui.danger.pressed,
                    ui.tab.normal,
                    ui.tab.hover,
                    ui.tab.selected,
                    ui.toggle.hover,
                    ui.toggle.pressed,
                ];
                renderer.invalidate();
                renderer.draw(|frame| {
                    frame.rect(frame.bounds(), surface);
                    for (i, pair) in pairs.iter().enumerate() {
                        frame.rect(Rect::new(0.0, i as f32, 2.0, 1.0), pair.background);
                        frame.rect(Rect::new(1.0, i as f32, 1.0, 1.0), pair.foreground);
                    }
                });
                let mut bytes = Vec::new();
                renderer.image().unwrap().write_rgba(&mut bytes);
                for (i, row) in bytes.as_chunks::<8>().0.iter().enumerate() {
                    let bg = Color::hex(u32::from_be_bytes([0, row[0], row[1], row[2]]));
                    let fg = Color::hex(u32::from_be_bytes([0, row[4], row[5], row[6]]));
                    assert!(
                        fg.contrast(bg) >= CONTROL_CONTRAST,
                        "{} {index} dark={dark} {:?} on {surface:?} got {fg:?} on {bg:?}",
                        theme.meta.name,
                        pairs[i]
                    );
                }
            }
        }
    }
}

#[test]
fn segmented_selection_has_one_physical_pixel_on_each_edge() {
    use crate::widgets::{Theme, paint_segmented};

    let basis = crate::TextBasis {
        ui_size: 13.0,
        x_height: 7.0,
        cap_height: 10.0,
    };
    let track = Rect::new(4.0, 4.0, 160.0, 28.0);
    let first = Rect::new(6.0, 6.0, 68.0, 24.0);
    let sliding = Rect::new(34.375, 6.5, 75.25, 24.0);
    let mut renderer = Renderer::offscreen(168.0, 36.0, 1.0, Color::hex(0), None, None).unwrap();
    for theme in [Theme::default_light(), Theme::default_dark()] {
        renderer.set_background(theme.surface);
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            renderer.resize_offscreen(168.0, 36.0, scale);
            for motion in [None, Some(sliding)] {
                renderer.invalidate();
                renderer.draw(|frame| {
                    let clip = frame.bounds();
                    paint_segmented(
                        frame,
                        &theme,
                        basis,
                        track,
                        &[first],
                        &[""],
                        0,
                        None,
                        motion,
                        13.0,
                        clip,
                    );
                });
                let slot = motion.unwrap_or(first);
                let image = renderer.image().unwrap();
                let px = |v: f32| (v * scale).round() as usize;
                let pixel = |x, y| image.pixels[y * image.width as usize + x];
                let (left, right) = (px(slot.x), px(slot.right()) - 1);
                let (top, bottom) = (px(slot.y), px(slot.bottom()) - 1);
                let (x, y) = ((left + right) / 2, (top + bottom) / 2);
                let ring = |d: usize| {
                    [
                        pixel(left + d, y),
                        pixel(right - d, y),
                        pixel(x, top + d),
                        pixel(x, bottom - d),
                    ]
                };
                let fill = pixel(x, y);
                let edge = pixel(left, y);
                assert_ne!(edge, fill, "missing outline at {scale}x, {slot:?}");
                assert_eq!(ring(0), [edge; 4], "uneven outline at {scale}x, {slot:?}");
                assert_eq!(ring(1), [fill; 4], "thick outline at {scale}x, {slot:?}");
            }
        }
    }
}

#[test]
fn segment_fade_skips_intermediate_tabs_and_respects_themes() {
    use crate::widgets::{SegmentFade, SegmentStyle, Theme};
    let fade = Some(SegmentFade {
        from: 0,
        progress: 0.25,
    });
    let levels = [0, 1, 2, 3].map(|i| SegmentFade::opacity(fade, 3, i));
    assert_eq!(levels, [0.75, 0., 0., 0.25]);
    assert_eq!(SegmentFade::opacity(None, 3, 3), 1.);
    for theme in [Theme::default_light(), Theme::default_dark()] {
        let style = SegmentStyle::new(&theme, theme.surface);
        assert_eq!(style.ink(0., true), style.ink(1., false));
        assert_ne!(style.ink(0., false), style.ink(1., false));
    }
}

#[test]
fn list_row_reserves_counts_and_reports_truncation_in_narrow_panels() {
    use crate::{
        Theme, UiCtx,
        widgets::{CountBadge, ListRow},
    };
    let theme = Theme::default_light();
    let mut renderer = Renderer::offscreen(240., 96., 1., theme.surface, None, None).unwrap();
    let basis = crate::TextBasis {
        ui_size: 13.,
        x_height: 7.,
        cap_height: 10.,
    };
    let ctx = UiCtx::new(&theme, basis, 13., 11.);
    renderer.draw(|frame| {
        let clip = frame.bounds();
        let rect = Rect::new(8., 0., 100., 24.);
        let row = ListRow::new(ctx, rect, clip);
        let count = "128";
        let width = frame.measure(FontKind::Ui, ctx.font_small, count);
        let title = "A very long heading with a count";
        let end = row.heading(
            frame,
            title,
            ctx.font_size,
            theme.text,
            Some((count, theme.text_muted)),
        );
        assert!(end > rect.x && end <= rect.right() - width);
        let body = Rect::new(8., 24., 100., 24.);
        let remaining = ListRow::new(ctx, body, clip).badge(
            frame,
            count,
            CountBadge::Compact,
            theme.surface,
            theme.text,
        );
        assert!(remaining.right() > body.x && remaining.right() < body.right() - width);
        assert!(remaining.label(frame, title, theme.text, true));
        let wide = Rect::new(8., 48., 160., 24.);
        assert!(!ListRow::new(ctx, wide, clip).label(frame, "Notes", theme.text, false));
        let tiny = Rect::new(8., 72., 10., 24.);
        let remaining = ListRow::new(ctx, tiny, clip).badge(
            frame,
            count,
            CountBadge::Pill,
            theme.surface,
            theme.text,
        );
        assert_eq!(remaining.right(), tiny.right());
    });
}

#[test]
fn slider_readout_stays_outside_drag_region_at_narrow_widths() {
    use crate::widgets::SliderParts;
    for width in [12., 72., 180., 320.] {
        let rect = Rect::new(10., 0., width, 28.);
        let parts = SliderParts::with_value(rect);
        assert!(parts.track.right() <= parts.bar.right() && parts.bar.right() <= parts.value.x);
        assert_eq!(parts.knob_x(-1.), parts.track.x);
        assert_eq!(parts.knob_x(2.), parts.track.right());
    }
}

#[test]
fn segmented_widths_follow_label_weights_and_disabled_segments_have_no_hits() {
    use crate::{
        Disableable, FrameInput, Theme, UiCtx, Widget, render_with_input, widgets::Segmented,
    };
    let theme = Theme::default_light();
    let mut renderer = Renderer::offscreen(200., 32., 1., theme.surface, None, None).unwrap();
    let basis = crate::TextBasis {
        ui_size: 13.,
        x_height: 7.,
        cap_height: 10.,
    };
    let ctx = UiCtx::new(&theme, basis, 13., 11.);
    for disabled in [false, true] {
        renderer.invalidate();
        renderer.draw(|frame| {
            let node = Segmented::empty(1)
                .item("All", 0)
                .weighted_item("Current note", 1, 3.)
                .disabled(disabled)
                .build(ctx)
                .w_full();
            let hits = render_with_input(frame, basis, frame.bounds(), node, FrameInput::default());
            assert_eq!(hits.at(20., 14.), (!disabled).then_some(&0));
            assert_eq!(hits.at(80., 14.), (!disabled).then_some(&1));
            assert_eq!(hits.is_empty(), disabled);
        });
    }
}

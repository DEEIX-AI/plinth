//! 复合组件（`ListItem`、`TabItem`/`TabBar`、`Dialog`/`Popover`）契约测试与 `LaidOut` 跨帧非破坏性重绘测试。

use plinth_cpui::headless::{ChangeEvent, ChangeReason, ListNavState};
use plinth_cpui::widgets::{
    Button, Dialog, FilterPill, IconButton, Keycap, ListItem, Popover, TabBar, TabItem,
    paint_keycap,
};
use plinth_cpui::{
    Disableable, FrameInput, HitMap, InputModality, Selectable, Sizable, SurfaceCache, TextBasis,
    Theme, UiCtx, Widget, assert_widget_conformance, box_, custom_tinted, hstack, layout,
    render_with_input, text, vstack,
};
use plinth_render::{Color, FontKind, Rect, Renderer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CompoundAction {
    Row(usize),
    RowClose(usize),
    Tab(usize),
    TabClose(usize),
    TabAdd,
    DialogClose,
    FilterToggle,
    FilterClear,
    PopoverItem(usize),
    BgButton,
    Btn1,
    Btn2,
}

fn setup_renderer(w: f32, h: f32, bg: Color) -> (Renderer, TextBasis) {
    let renderer =
        Renderer::offscreen(w, h, 1.0, bg, None, None).expect("offscreen renderer initializes");
    let m = renderer.metrics(FontKind::Ui, 13.0);
    let basis = TextBasis {
        ui_size: 13.0,
        x_height: m.x_height,
        cap_height: m.cap_height,
    };
    (renderer, basis)
}

#[test]
fn compound_widgets_pass_standard_conformance_contracts() {
    assert_widget_conformance! {
        name: "ListItem",
        action: CompoundAction::Row(0),
        size: (240.0, 48.0),
        enabled: |ctx| ListItem::new("Notebook", CompoundAction::Row(0))
            .subtitle("12 notes")
            .build(ctx),
        controlled: |ctx| {
            let nav = ListNavState::default();
            ListItem::new("Notebook", CompoundAction::Row(0))
                .subtitle("12 notes")
                .selected(nav.highlighted == Some(0))
                .build(ctx)
        },
        disabled: |ctx| ListItem::new("Notebook", CompoundAction::Row(0))
            .subtitle("12 notes")
            .disabled(true)
            .build(ctx),
        cancel: || {
            let mut nav = ListNavState::default();
            let select = |nav: &mut ListNavState, idx: usize, cancel: bool| {
                let mut ev = ChangeEvent::new(ChangeReason::PointerClick);
                if cancel {
                    ev.cancel();
                }
                if !ev.is_canceled() {
                    nav.highlighted = Some(idx);
                }
            };
            select(&mut nav, 0, true);
            let canceled_unchanged = nav.highlighted.is_none();
            select(&mut nav, 0, false);
            (canceled_unchanged, nav.highlighted == Some(0))
        },
    };

    assert_widget_conformance! {
        name: "TabItem",
        action: CompoundAction::Tab(0),
        size: (180.0, 44.0),
        enabled: |ctx| TabItem::new("README.md", CompoundAction::Tab(0)).build(ctx),
        controlled: |ctx| {
            let nav = ListNavState::default();
            TabItem::new("README.md", CompoundAction::Tab(0))
                .selected(nav.highlighted == Some(0))
                .build(ctx)
        },
        disabled: |ctx| TabItem::new("README.md", CompoundAction::Tab(0))
            .disabled(true)
            .build(ctx),
        cancel: || {
            let mut nav = ListNavState {
                highlighted: Some(0),
                ..ListNavState::default()
            };
            let activate = |nav: &mut ListNavState, idx: usize, cancel: bool| {
                let mut ev = ChangeEvent::new(ChangeReason::PointerClick);
                if cancel {
                    ev.cancel();
                }
                if !ev.is_canceled() {
                    nav.highlighted = Some(idx);
                }
            };
            activate(&mut nav, 1, true);
            let canceled_unchanged = nav.highlighted == Some(0);
            activate(&mut nav, 1, false);
            (canceled_unchanged, nav.highlighted == Some(1))
        },
    };

    assert_widget_conformance! {
        name: "FilterPill",
        action: CompoundAction::FilterToggle,
        size: (180.0, 44.0),
        enabled: |ctx| FilterPill::new("Title only", CompoundAction::FilterToggle).build(ctx),
        controlled: |ctx| {
            let nav = ListNavState::default();
            FilterPill::new("Title only", CompoundAction::FilterToggle)
                .active(nav.highlighted == Some(0))
                .build(ctx)
        },
        disabled: |ctx| FilterPill::new("Title only", CompoundAction::FilterToggle)
            .disabled(true)
            .build(ctx),
        cancel: || {
            let mut active = false;
            let toggle = |active: &mut bool, cancel: bool| {
                let mut ev = ChangeEvent::new(ChangeReason::PointerClick);
                if cancel {
                    ev.cancel();
                }
                if !ev.is_canceled() {
                    *active = !*active;
                }
            };
            toggle(&mut active, true);
            let canceled_unchanged = !active;
            toggle(&mut active, false);
            (canceled_unchanged, active)
        },
    };
}

#[test]
fn list_item_group_hover_reveals_trailing_action_and_respects_disabled() {
    let theme = Theme::default_light();
    let (mut renderer, basis) = setup_renderer(280.0, 140.0, theme.surface);
    let ctx = UiCtx::new(&theme, basis, 13.0, 11.5);
    let area = Rect::new(0.0, 0.0, 280.0, 140.0);

    let build_list = || {
        vstack()
            .w_full()
            .p(8.0)
            .gap(4.0)
            .child(
                ListItem::new("Design Notes", CompoundAction::Row(0))
                    .group("list-row")
                    .trailing(
                        IconButton::close(CompoundAction::RowClose(0))
                            .small()
                            .visible_on_group_hover("list-row")
                            .build(ctx),
                    )
                    .build(ctx),
            )
            .child(
                ListItem::new("Archive", CompoundAction::Row(1))
                    .group("list-row")
                    .disabled(true)
                    .trailing(
                        IconButton::close(CompoundAction::RowClose(1))
                            .small()
                            .visible_on_group_hover("list-row")
                            .build(ctx),
                    )
                    .build(ctx),
            )
    };

    let mut idle_hits = HitMap::new();
    renderer.draw(|frame| {
        idle_hits = render_with_input(frame, basis, area, build_list(), FrameInput::default());
    });
    assert!(idle_hits.rect_of(&CompoundAction::Row(0)).is_some());
    assert!(idle_hits.rect_of(&CompoundAction::RowClose(0)).is_none());
    assert!(idle_hits.rect_of(&CompoundAction::Row(1)).is_none());
    assert!(idle_hits.rect_of(&CompoundAction::RowClose(1)).is_none());

    // Hovering enabled row 0 reveals RowClose(0), and pointer over close button hits RowClose(0).
    let row0 = idle_hits.rect_of(&CompoundAction::Row(0)).unwrap();
    let mut row0_hover_hits = HitMap::new();
    renderer.invalidate();
    renderer.draw(|frame| {
        row0_hover_hits = render_with_input(
            frame,
            basis,
            area,
            build_list(),
            FrameInput::pointer(Some((row0.x + 24.0, row0.y + row0.h * 0.5))),
        );
    });
    let close0 = row0_hover_hits
        .rect_of(&CompoundAction::RowClose(0))
        .expect("trailing close button should appear on hovered enabled row");
    assert_eq!(
        row0_hover_hits.at(close0.x + close0.w * 0.5, close0.y + close0.h * 0.5),
        Some(&CompoundAction::RowClose(0))
    );

    // Hovering disabled row 1 neither registers hits nor reveals trailing close button.
    let disabled_pt = (row0.x + 24.0, row0.bottom() + 18.0);
    let mut row1_hover_hits = HitMap::new();
    renderer.invalidate();
    renderer.draw(|frame| {
        row1_hover_hits = render_with_input(
            frame,
            basis,
            area,
            build_list(),
            FrameInput::pointer(Some(disabled_pt)),
        );
    });
    assert!(
        row1_hover_hits
            .rect_of(&CompoundAction::RowClose(1))
            .is_none()
    );
    assert_eq!(row1_hover_hits.at(disabled_pt.0, disabled_pt.1), None);
}

#[test]
fn tab_bar_lays_out_tabs_selection_disabled_and_trailing_slot() {
    let theme = Theme::default_dark();
    let (mut renderer, basis) = setup_renderer(480.0, 60.0, theme.surface);
    let ctx = UiCtx::new(&theme, basis, 13.0, 11.5);
    let area = Rect::new(0.0, 0.0, 480.0, 60.0);

    let bar = TabBar::new()
        .height(36.0)
        .tab(
            TabItem::new("Overview", CompoundAction::Tab(0))
                .selected(true)
                .group("tab-0")
                .close(
                    IconButton::close(CompoundAction::TabClose(0))
                        .small()
                        .build(ctx),
                )
                .build(ctx),
        )
        .tab(TabItem::new("Architecture", CompoundAction::Tab(1)).build(ctx))
        .tab(
            TabItem::new("Locked", CompoundAction::Tab(2))
                .disabled(true)
                .build(ctx),
        )
        .trailing(IconButton::close(CompoundAction::TabAdd).small().build(ctx))
        .build(ctx);

    let mut pending_bar = Some(bar);
    let mut hits = HitMap::new();
    renderer.draw(|frame| {
        if let Some(bar) = pending_bar.take() {
            hits = render_with_input(frame, basis, area, bar, FrameInput::default());
        }
    });

    let t0 = hits.rect_of(&CompoundAction::Tab(0)).unwrap();
    let t1 = hits.rect_of(&CompoundAction::Tab(1)).unwrap();
    let add = hits.rect_of(&CompoundAction::TabAdd).unwrap();
    let close0 = hits.rect_of(&CompoundAction::TabClose(0)).unwrap();

    assert!(t1.x > t0.right());
    assert!(add.x > t1.right());
    assert!(hits.rect_of(&CompoundAction::Tab(2)).is_none());
    assert_eq!(
        hits.at(close0.x + close0.w * 0.5, close0.y + close0.h * 0.5),
        Some(&CompoundAction::TabClose(0))
    );
}

#[test]
fn dialog_and_popover_occlude_background_hits_and_hover() {
    let theme = Theme::default_light();
    let (mut renderer, basis) = setup_renderer(520.0, 360.0, theme.surface);
    let ctx = UiCtx::new(&theme, basis, 13.0, 11.5);
    let area = Rect::new(0.0, 0.0, 520.0, 360.0);

    // Paint background button overlapped by a Dialog card centered at top-left (30, 30).
    let build_scene = |with_popover: bool| {
        let mut root = box_().w_full().h_full();
        root = root.child(
            box_()
                .w_full()
                .h(360.0)
                .p(36.0)
                .child(Button::new("Underneath", CompoundAction::BgButton).build(ctx)),
        );
        if with_popover {
            root = root.child(
                box_().mt(-360.0).p(20.0).child(
                    Popover::new()
                        .width(220.0)
                        .child(ListItem::new("Action 1", CompoundAction::PopoverItem(0)).build(ctx))
                        .build(ctx),
                ),
            );
        } else {
            root = root.child(
                box_().mt(-360.0).p(20.0).child(
                    Dialog::new("Confirm", CompoundAction::DialogClose)
                        .width(260.0)
                        .body(
                            box_()
                                .p(16.0)
                                .child(text("Are you sure?").color(theme.text)),
                        )
                        .footer(
                            box_()
                                .w_full()
                                .h_full()
                                .child(Button::new("OK", CompoundAction::Btn1).build(ctx)),
                        )
                        .build(ctx),
                ),
            );
        }
        root
    };

    for is_popover in [false, true] {
        let mut hits = HitMap::new();
        renderer.invalidate();
        renderer.draw(|frame| {
            hits = render_with_input(
                frame,
                basis,
                area,
                build_scene(is_popover),
                FrameInput::pointer(Some((55.0, 48.0))),
            );
        });
        assert!(
            hits.rect_of(&CompoundAction::BgButton).is_some(),
            "background button is registered beneath overlay"
        );
        // Point (55, 48) falls inside both the hidden background button and the occluding overlay.
        assert_ne!(hits.at(55.0, 48.0), Some(&CompoundAction::BgButton));
    }
}

#[test]
fn laid_out_repaint_with_input_updates_hover_and_focus_across_frames_without_relayout() {
    let theme = Theme::default_light();
    let (mut renderer, basis) = setup_renderer(320.0, 80.0, theme.surface);
    let ctx = UiCtx::new(&theme, basis, 13.0, 11.5);
    let area = Rect::new(0.0, 0.0, 320.0, 80.0);

    let tree = box_().w_full().h_full().p(16.0).child(
        plinth_cpui::hstack()
            .gap(12.0)
            .child(Button::new("First", CompoundAction::Btn1).build(ctx))
            .child(Button::new("Second", CompoundAction::Btn2).build(ctx)),
    );

    let mut pending_tree = Some(tree);
    let mut laid = None;
    let mut frame1_hits = HitMap::new();
    renderer.draw(|frame| {
        if let Some(tree) = pending_tree.take() {
            let mut l = layout(frame, basis, (Some(area.w), Some(area.h)), tree);
            frame1_hits =
                l.repaint_with_input(frame, (area.x, area.y), area, FrameInput::default());
            laid = Some(l);
        }
    });
    let mut laid = laid.expect("LaidOut preserved across frames");
    let mut px_idle = Vec::new();
    renderer.image().unwrap().write_rgba(&mut px_idle);

    let r1 = frame1_hits.rect_of(&CompoundAction::Btn1).unwrap();
    let r2 = frame1_hits.rect_of(&CompoundAction::Btn2).unwrap();

    // Frame 2: reuse the EXACT same LaidOut for mouse hover over Btn1.
    let mut frame2_hits = HitMap::new();
    renderer.invalidate();
    renderer.draw(|frame| {
        frame2_hits = laid.repaint_with_input(
            frame,
            (area.x, area.y),
            area,
            FrameInput::pointer(Some((r1.x + r1.w * 0.5, r1.y + r1.h * 0.5))),
        );
    });
    let mut px_hover1 = Vec::new();
    renderer.image().unwrap().write_rgba(&mut px_hover1);
    assert_ne!(
        px_idle, px_hover1,
        "repaint_with_input should show Btn1 hover"
    );
    assert_eq!(frame2_hits.rect_of(&CompoundAction::Btn1), Some(r1));
    assert_eq!(frame2_hits.rect_of(&CompoundAction::Btn2), Some(r2));

    // Frame 3: reuse the EXACT same LaidOut for keyboard focus-visible on Btn2 + dirty-rect repaint.
    let mut cache = SurfaceCache::default();
    renderer.invalidate();
    renderer.draw(|frame| {
        let _ = laid.repaint_with_input(frame, (area.x, area.y), area, FrameInput::default());
        cache.capture(frame, area, 1u8);
    });

    let mut frame3_hits = HitMap::new();
    renderer.invalidate();
    renderer.draw(|frame| {
        assert!(cache.restore(frame, area, &1u8, Color::hex(0x000000).alpha(0.0)));
        let focused = CompoundAction::Btn2;
        frame3_hits = laid.repaint_dirty_with_input(
            frame,
            (area.x, area.y),
            area,
            r2.inset(-2.0, -2.0),
            FrameInput::default()
                .with_focused(Some(&focused))
                .with_modality(InputModality::Keyboard),
        );
    });
    let mut px_focus2 = Vec::new();
    renderer.image().unwrap().write_rgba(&mut px_focus2);
    assert_ne!(
        px_idle, px_focus2,
        "repaint_dirty_with_input should render keyboard :focus-visible ring on Btn2"
    );
    assert_eq!(frame3_hits.rect_of(&CompoundAction::Btn1), Some(r1));
    assert_eq!(frame3_hits.rect_of(&CompoundAction::Btn2), Some(r2));
}

#[test]
fn filter_pill_nested_clear_precedence_and_keycap_rendering() {
    let theme = Theme::default_light();
    let (mut renderer, basis) = setup_renderer(320.0, 100.0, theme.surface);
    let ctx = UiCtx::new(&theme, basis, 13.0, 11.5);
    let area = Rect::new(0.0, 0.0, 320.0, 100.0);

    let clear_btn = IconButton::close(CompoundAction::FilterClear)
        .button_size(16.0)
        .icon_size(5.5)
        .build(ctx);
    let pill_active = FilterPill::new("guides", CompoundAction::FilterToggle)
        .active(true)
        .trailing(clear_btn)
        .build(ctx);
    let pill_inactive = FilterPill::new("Title only", CompoundAction::FilterToggle)
        .opened(false)
        .build(ctx);

    let tree = vstack()
        .w_full()
        .p(10.0)
        .gap(8.0)
        .child(
            hstack()
                .gap(8.0)
                .items_center()
                .child(pill_inactive)
                .child(pill_active),
        )
        .child(
            hstack()
                .gap(6.0)
                .items_center()
                .child(Keycap::new("⌘P").small().build(ctx))
                .child(Keycap::new("↵").build(ctx)),
        );

    let mut pending_tree = Some(tree);
    let mut hits = HitMap::new();
    renderer.draw(|frame| {
        if let Some(tree) = pending_tree.take() {
            hits = render_with_input(frame, basis, area, tree, FrameInput::default());
        }
        paint_keycap(
            frame,
            &theme,
            basis,
            Rect::new(220.0, 60.0, 34.0, 18.0),
            "Esc",
            11.5,
            area,
        );
    });

    let toggle_rect = hits
        .rect_of(&CompoundAction::FilterToggle)
        .expect("FilterPill registers toggle rect");
    let clear_rect = hits
        .rect_of(&CompoundAction::FilterClear)
        .expect("trailing IconButton registers clear rect");
    assert!(clear_rect.w > 0.0 && clear_rect.h > 0.0);
    assert!(toggle_rect.contains(
        clear_rect.x + clear_rect.w * 0.5,
        clear_rect.y + clear_rect.h * 0.5
    ));
    assert_eq!(
        hits.at(
            clear_rect.x + clear_rect.w * 0.5,
            clear_rect.y + clear_rect.h * 0.5
        ),
        Some(&CompoundAction::FilterClear),
        "nested trailing clear button must take hit precedence over outer FilterPill"
    );
}

#[test]
fn custom_tinted_and_icon_button_brighten_on_hover() {
    let theme = Theme::default_light();
    let (mut renderer, basis) = setup_renderer(160.0, 60.0, theme.surface);
    let ctx = UiCtx::new(&theme, basis, 13.0, 11.5);
    let area = Rect::new(0.0, 0.0, 160.0, 60.0);

    let pill = FilterPill::new("Folder", CompoundAction::FilterToggle)
        .leading(
            custom_tinted((12.0, 26.0), theme.text_dim, |frame, rect, clip, color| {
                frame.rect_clipped(rect.inset(2.0, 8.0), color, 1.0, clip);
            })
            .group_hover("filter-pill", |s| s.text_color(theme.accent)),
        )
        .build(ctx);
    let icon_btn = IconButton::close(CompoundAction::FilterClear)
        .color(theme.text_dim)
        .hover_color(theme.accent)
        .build(ctx);
    let tree = hstack().p(8.0).gap(12.0).child(pill).child(icon_btn);

    let mut laid = None;
    let mut hits = HitMap::new();
    let mut pending = Some(tree);
    renderer.draw(|frame| {
        if let Some(tree) = pending.take() {
            let mut l = layout(frame, basis, (Some(area.w), Some(area.h)), tree);
            hits = l.repaint_with_input(frame, (0.0, 0.0), area, FrameInput::default());
            laid = Some(l);
        }
    });
    let mut laid = laid.unwrap();
    let mut px_idle = Vec::new();
    renderer.image().unwrap().write_rgba(&mut px_idle);

    let toggle_r = hits.rect_of(&CompoundAction::FilterToggle).unwrap();
    let clear_r = hits.rect_of(&CompoundAction::FilterClear).unwrap();

    renderer.invalidate();
    renderer.draw(|frame| {
        let _ = laid.repaint_with_input(
            frame,
            (0.0, 0.0),
            area,
            FrameInput::pointer(Some((toggle_r.x + 6.0, toggle_r.y + toggle_r.h * 0.5))),
        );
    });
    let mut px_pill_hover = Vec::new();
    renderer.image().unwrap().write_rgba(&mut px_pill_hover);
    assert_ne!(
        px_idle, px_pill_hover,
        "hovering FilterPill should repaint custom_tinted leading icon via group_hover"
    );

    renderer.invalidate();
    renderer.draw(|frame| {
        let _ = laid.repaint_with_input(
            frame,
            (0.0, 0.0),
            area,
            FrameInput::pointer(Some((
                clear_r.x + clear_r.w * 0.5,
                clear_r.y + clear_r.h * 0.5,
            ))),
        );
    });
    let mut px_btn_hover = Vec::new();
    renderer.image().unwrap().write_rgba(&mut px_btn_hover);
    assert_ne!(
        px_idle, px_btn_hover,
        "hovering IconButton should repaint close mark with hover_color"
    );
}

//! 以外部消费方视角验证 `plinth-cpui` 全部公开 API 契约的离屏集成测试。

use std::borrow::Cow;
use std::cell::Cell;

use plinth_cpui::widgets::{
    self, Badge, BadgeTone, Button, ButtonKind, ButtonSpec, Card, Checkbox, IconButton, SearchBox,
    Segmented, Select, SelectState, Stepper, StepperState, Switch, SwitchState,
};
use plinth_cpui::{
    ButtonVariants, CardFrame, Disableable, Elevation, FrameInput, HitMap, InputModality,
    PointPlacement, PopoverOptions, ScrollMetrics, ScrollbarSpec, Selectable, Sizable,
    SubmenuPlacement, SurfaceCache, TextBasis, Theme, UiCtx, VisibleWindow, Widget, box_, custom,
    divider, fit_text, hstack, place_at_point, place_below_or_above, place_submenu, render,
    render_dirty, render_with_input, text, truncate_end, truncate_middle, virtual_list, vstack,
    wrap_text,
};
use plinth_render::{Color, FontKind, Rect, Renderer};

fn test_theme() -> Theme {
    Theme::default_light()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Close,
    Row(usize),
    Cancel,
    Confirm,
}

#[test]
fn external_consumer_end_to_end_dialog_virtual_list_cache_and_dirty_paint() {
    let mut renderer = Renderer::offscreen(480.0, 320.0, 1.0, Color::hex(0xf5f5f5), None, None)
        .expect("offscreen renderer initializes");
    let metrics = renderer.metrics(FontKind::Ui, 13.0);
    let basis = TextBasis {
        ui_size: 13.0,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    };
    let theme = test_theme();

    // 1. 弹出层与子菜单定位原语。
    let viewport = Rect::new(0.0, 0.0, 480.0, 320.0);
    let popover = place_below_or_above(
        Rect::new(20.0, 260.0, 2.0, 18.0),
        viewport,
        (220.0, 120.0),
        PopoverOptions {
            margin: 8.0,
            gap: 4.0,
            ..PopoverOptions::default()
        },
    );
    assert_eq!(popover.y, 136.0);

    let menu = place_at_point(
        viewport,
        (160.0, 100.0),
        PointPlacement {
            point: (450.0, 40.0),
            margin: 8.0,
            right_aligned: true,
            anchor_y_offset: 0.0,
        },
    );
    let sub = place_submenu(
        viewport,
        (140.0, 80.0),
        SubmenuPlacement {
            parent_card: menu,
            trigger_row: Rect::new(menu.x, menu.y + 24.0, menu.w, 24.0),
            margin: 8.0,
            overlap: 2.0,
            pad_y: 4.0,
        },
    );
    assert!(sub.x < menu.x);

    // 2. 折行工具与滚动几何原语。
    let wrapped = wrap_text("hello world cpui", 60.0, |s| s.len() as f32 * 8.0);
    assert!(wrapped.len() >= 2);
    let scroll = ScrollMetrics::new(140.0, 240_000.0, 2_400.0);
    assert_eq!(scroll.ensure_visible(2_520.0, 24.0), 2_404.0);
    let spec = ScrollbarSpec {
        thickness: 6.0,
        inset: 3.0,
        end_margin: 4.0,
        min_thumb: 24.0,
    };
    assert!(
        spec.vertical_thumb(Rect::new(0.0, 0.0, 300.0, 140.0), 2_400.0, 240_000.0)
            .is_some()
    );

    // 3. 声明式弹窗 + 10,000 行虚拟列表 + 帧间快照缓存 + 局部脏区重绘。
    let dialog_bounds = Rect::new(40.0, 20.0, 400.0, 260.0);
    let mut cache = SurfaceCache::default();
    let mut built_rows = 0usize;
    let mut hits = HitMap::new();

    renderer.draw(|frame| {
        let window = VisibleWindow::fixed(10_000, 24.0, 140.0, 2_400.0);
        let list = virtual_list(window, |i| {
            built_rows += 1;
            hstack()
                .w_full()
                .h(24.0)
                .px(12.0)
                .items_center()
                .flex_shrink(0.0)
                .hit(Action::Row(i))
                .child(text(format!("条目 #{i}")).text_size(13.0).color(theme.text))
        })
        .h(140.0);

        let dialog = vstack()
            .w_full()
            .h_full()
            .bg(Color::hex(0xffffff))
            .rounded(10.0)
            .card_frame(CardFrame {
                shadow: Color::hex(0x000000).alpha(0.18),
                border_base: Color::hex(0xffffff),
                border: Color::hex(0xd4d4d4),
            })
            .child(box_().w_full().h(44.0).child(widgets::dialog_header(
                &theme,
                13.0,
                "万行列表",
                Action::Close,
            )))
            .child(divider(Color::hex(0xe5e7eb)))
            .child(list)
            .child(divider(Color::hex(0xe5e7eb)))
            .child(
                box_()
                    .w_full()
                    .h(44.0)
                    .px(theme.panel_pad)
                    .child(widgets::dialog_footer(
                        &theme,
                        (13.0, 12.0),
                        None,
                        ButtonSpec {
                            label: Cow::Borrowed("取消"),
                            kind: ButtonKind::Normal,
                            enabled: true,
                            action: Action::Cancel,
                        },
                        ButtonSpec {
                            label: Cow::Borrowed("确定"),
                            kind: ButtonKind::Primary,
                            enabled: true,
                            action: Action::Confirm,
                        },
                    )),
            );

        hits = render(frame, basis, dialog_bounds, dialog);
        cache.capture(frame, viewport, 1u32);
    });

    assert!(built_rows <= 7, "only visible rows built, got {built_rows}");
    assert!(hits.rect_of(&Action::Row(100)).is_some());
    assert!(hits.rect_of(&Action::Confirm).is_some());

    // 下一帧命中快照缓存，并只重绘局部脏区。
    let left_painted = Cell::new(0usize);
    let right_painted = Cell::new(0usize);
    renderer.draw(|frame| {
        assert!(cache.restore(frame, viewport, &1u32, Color::hex(0).alpha(0.0)));
        let strip = hstack::<()>()
            .w(200.0)
            .h(32.0)
            .child(custom((100.0, 32.0), |_, _, _| {
                left_painted.set(left_painted.get() + 1);
            }))
            .child(custom((100.0, 32.0), |_, _, _| {
                right_painted.set(right_painted.get() + 1);
            }));
        let _ = render_dirty(
            frame,
            basis,
            Rect::new(0.0, 0.0, 200.0, 32.0),
            Rect::new(110.0, 0.0, 80.0, 32.0),
            strip,
        );
    });
    assert_eq!(cache.reuses(), 1);
    assert_eq!(left_painted.get(), 0);
    assert_eq!(right_painted.get(), 1);
    cache.clear();
    assert!(!cache.is_valid());
}

#[test]
fn unified_widgets_build_render_and_hit_test() {
    let mut renderer = Renderer::offscreen(420.0, 360.0, 1.0, Color::hex(0xf5f5f5), None, None)
        .expect("offscreen renderer initializes");
    let theme = test_theme();
    let metrics = renderer.metrics(FontKind::Ui, 13.0);
    let basis = TextBasis {
        ui_size: 13.0,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    };
    let area = Rect::new(12.0, 12.0, 396.0, 336.0);

    let trunc_end = truncate_end("abcdefghijklmnop", 60.0, |s| {
        renderer.measure(FontKind::Ui, 13.0, s)
    });
    assert!(trunc_end.ends_with('…'));
    let trunc_mid = truncate_middle("/very/long/nested/workspace/document.md", 110.0, |s| {
        renderer.measure(FontKind::Ui, 13.0, s)
    });
    assert!(trunc_mid.contains('…'));
    let fitted = fit_text("Hello World Extra", 70.0, false, |s| {
        renderer.measure(FontKind::Ui, 13.0, s)
    });
    assert!(fitted.ends_with('…'));

    let input_painted = Cell::new(false);
    let mut hits = HitMap::new();

    renderer.draw(|frame| {
        let root = widgets::card_surface(
            &theme,
            vstack()
                .w_full()
                .p(12.0)
                .gap(10.0)
                .child(
                    hstack()
                        .gap(6.0)
                        .child(widgets::badge(
                            &theme,
                            11.0,
                            20.0,
                            "Neutral",
                            BadgeTone::Neutral,
                        ))
                        .child(widgets::badge(
                            &theme,
                            11.0,
                            20.0,
                            "Accent",
                            BadgeTone::Accent,
                        ))
                        .child(widgets::badge(
                            &theme,
                            11.0,
                            20.0,
                            "Success",
                            BadgeTone::Success,
                        )),
                )
                .child(widgets::switch_row(
                    &theme,
                    13.0,
                    "Auto Save",
                    SwitchState::new(true),
                    "switch",
                ))
                .child(widgets::segmented(
                    &theme,
                    12.0,
                    &["Light", "Dark", "Auto"],
                    1,
                    Some(2),
                    |idx| match idx {
                        0 => "seg-0",
                        1 => "seg-1",
                        _ => "seg-2",
                    },
                ))
                .child(widgets::select(
                    &theme,
                    13.0,
                    180.0,
                    SelectState {
                        swatch: Some(Color::hex(0x2563eb)),
                        ..SelectState::new("Nordic")
                    },
                    "select",
                ))
                .child(widgets::stepper(
                    &theme,
                    13.0,
                    136.0,
                    28.0,
                    StepperState {
                        value: "14px",
                        can_decrease: true,
                        can_increase: true,
                        decrease_hovered: false,
                        increase_hovered: false,
                        value_hovered: false,
                        editing: false,
                    },
                    ("step-dec", "step-edit", "step-inc"),
                ))
                .child(widgets::search_box(
                    &theme,
                    28.0,
                    true,
                    Some("search-clear"),
                    true,
                    |_frame, rect, _clip| {
                        assert!(rect.w > 20.0);
                        input_painted.set(true);
                    },
                )),
        )
        .w(396.0);

        hits = render(frame, basis, area, root);
    });

    let mut rgba = Vec::new();
    renderer
        .image()
        .expect("offscreen image")
        .write_rgba(&mut rgba);
    assert!(rgba.iter().any(|&b| b != 0 && b != 255));
    assert!(input_painted.get());

    for id in [
        "switch",
        "seg-0",
        "seg-1",
        "seg-2",
        "select",
        "step-dec",
        "step-edit",
        "step-inc",
        "search-clear",
    ] {
        let rect = hits.rect_of(&id).expect("missing hit rect for widget");
        assert!(rect.w > 0.0 && rect.h > 0.0);
        assert_eq!(
            hits.at(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
            Some(&id)
        );
    }
}

#[test]
fn group_hover_and_visible_on_hover_are_scoped_to_hovered_sibling() {
    let mut renderer = Renderer::offscreen(240.0, 100.0, 1.0, Color::hex(0xf5f5f5), None, None)
        .expect("offscreen renderer initializes");
    let metrics = renderer.metrics(FontKind::Ui, 13.0);
    let basis = TextBasis {
        ui_size: 13.0,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    };
    let area = Rect::new(0.0, 0.0, 240.0, 100.0);

    let build_tree = || {
        vstack()
            .w_full()
            .p(8.0)
            .gap(4.0)
            .child(
                hstack()
                    .w_full()
                    .h(36.0)
                    .px(8.0)
                    .items_center()
                    .justify_between()
                    .group("row")
                    .group_hover("row", |s| s.bg(Color::hex(0xe5e7eb)))
                    .hit("row-0")
                    .child(text("Folder 0").color(Color::hex(0x111111)))
                    .child(
                        box_()
                            .size(20.0, 20.0)
                            .bg(Color::hex(0xef4444))
                            .visible_on_hover("row")
                            .hit("close-0"),
                    ),
            )
            .child(
                hstack()
                    .w_full()
                    .h(36.0)
                    .px(8.0)
                    .items_center()
                    .justify_between()
                    .group("row")
                    .group_hover("row", |s| s.bg(Color::hex(0xe5e7eb)))
                    .hit("row-1")
                    .child(text("Folder 1").color(Color::hex(0x111111)))
                    .child(
                        box_()
                            .size(20.0, 20.0)
                            .bg(Color::hex(0xef4444))
                            .visible_on_hover("row")
                            .hit("close-1"),
                    ),
            )
    };

    let mut idle_hits = HitMap::new();
    renderer.draw(|frame| {
        idle_hits = render_with_input(frame, basis, area, build_tree(), FrameInput::default());
    });
    assert!(idle_hits.rect_of(&"close-0").is_none());
    assert!(idle_hits.rect_of(&"close-1").is_none());

    let row0 = idle_hits.rect_of(&"row-0").expect("row-0 rect");
    let mut hovered_hits = HitMap::new();
    renderer.invalidate();
    renderer.draw(|frame| {
        hovered_hits = render_with_input(
            frame,
            basis,
            area,
            build_tree(),
            FrameInput::pointer(Some((row0.x + 12.0, row0.y + row0.h / 2.0))),
        );
    });
    assert!(hovered_hits.rect_of(&"close-0").is_some());
    assert!(hovered_hits.rect_of(&"close-1").is_none());
}

#[test]
fn occlude_blocks_underlying_hover_and_hits() {
    let mut renderer = Renderer::offscreen(240.0, 160.0, 1.0, Color::hex(0xf5f5f5), None, None)
        .expect("offscreen renderer initializes");
    let metrics = renderer.metrics(FontKind::Ui, 13.0);
    let basis = TextBasis {
        ui_size: 13.0,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    };
    let area = Rect::new(0.0, 0.0, 240.0, 160.0);

    // 验证手工构建的 HitMap 遮挡语义：铺在底层动作上方但无 `action` 的 `.occlude()` 会屏蔽底层命中。
    let mut layered_hits = HitMap::new();
    layered_hits.push(Rect::new(0.0, 0.0, 200.0, 140.0), "under");
    layered_hits.push_occlude(Rect::new(20.0, 20.0, 160.0, 100.0));
    layered_hits.push(Rect::new(30.0, 30.0, 50.0, 24.0), "over-btn");
    assert_eq!(layered_hits.at(10.0, 10.0), Some(&"under"));
    assert_eq!(layered_hits.at(100.0, 80.0), None);
    assert_eq!(layered_hits.at(40.0, 40.0), Some(&"over-btn"));

    // 再验证 `resolve_hovered_nodes` 在像素级别对覆盖层下方节点的阻断效果。
    let _ = area;
    let modal_area = Rect::new(0.0, 0.0, 200.0, 120.0);
    let render_stacked =
        |renderer: &mut Renderer, overlay_occludes: bool| -> (Vec<u8>, HitMap<&'static str>) {
            let mut hits = HitMap::new();
            renderer.invalidate();
            renderer.draw(|frame| {
                // 底层节点（x=0..200, y=0..40）与紧贴的负边距覆盖卡片重叠。
                let overlay = vstack()
                    .mt(-40.0)
                    .w(200.0)
                    .h(80.0)
                    .bg(Color::hex(0x000000).alpha(0.0))
                    .when(overlay_occludes, |n| n.occlude())
                    .child(box_().size(40.0, 20.0).hit("front-btn"));
                let root = vstack()
                    .w(200.0)
                    .h(120.0)
                    .child(
                        box_()
                            .w(200.0)
                            .h(40.0)
                            .bg(Color::hex(0xe2e8f0))
                            .hover(|s| s.bg(Color::hex(0xef4444)))
                            .hit("back-btn"),
                    )
                    .child(overlay);
                hits = render_with_input(
                    frame,
                    basis,
                    modal_area,
                    root,
                    FrameInput::pointer(Some((120.0, 20.0))),
                );
            });
            let mut rgba = Vec::new();
            renderer.image().unwrap().write_rgba(&mut rgba);
            (rgba, hits)
        };

    let (blocked_pixels, blocked_hits) = render_stacked(&mut renderer, true);
    assert_eq!(blocked_hits.at(120.0, 20.0), None);
    let (leaked_pixels, leaked_hits) = render_stacked(&mut renderer, false);
    assert_eq!(leaked_hits.at(120.0, 20.0), Some(&"back-btn"));
    assert_ne!(blocked_pixels, leaked_pixels);
}

#[test]
fn builder_widgets_conformance_with_ui_ctx_and_semantic_theme() {
    let mut renderer = Renderer::offscreen(560.0, 480.0, 1.0, Color::hex(0xf8fafc), None, None)
        .expect("offscreen renderer initializes");
    let metrics = renderer.metrics(FontKind::Ui, 13.0);
    let basis = TextBasis {
        ui_size: 13.0,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    };
    let light = Theme::default_light();
    let dark = Theme::default_dark();
    assert_eq!(light.elevation_bg(Elevation::Surface), light.surface);
    assert_eq!(
        dark.elevation_bg(Elevation::Elevated),
        dark.surface_elevated
    );
    assert_eq!(dark.element_fill(false, true), dark.element_active);
    assert_eq!(light.ghost_fill(true, false), light.ghost_hover);

    let area = Rect::new(8.0, 8.0, 544.0, 464.0);
    let search_drawn = Cell::new(false);

    let build_panel = |theme: &Theme| {
        let ctx = UiCtx::new(theme, basis, 13.0, 11.5);
        let badges = hstack()
            .gap(6.0)
            .child(Badge::new("Neutral").small().build(ctx))
            .child(Badge::new("Accent").tone(BadgeTone::Accent).build(ctx))
            .child(Badge::new("Success").tone(BadgeTone::Success).build(ctx))
            .child(Badge::new("Warning").tone(BadgeTone::Warning).build(ctx))
            .child(
                Badge::new("Danger")
                    .tone(BadgeTone::Danger)
                    .large()
                    .build(ctx),
            );

        let buttons = hstack()
            .gap(6.0)
            .child(Button::new("Primary", "btn-primary").primary().build(ctx))
            .child(
                Button::new("Secondary", "btn-secondary")
                    .secondary()
                    .build(ctx),
            )
            .child(Button::new("Ghost", "btn-ghost").ghost().small().build(ctx))
            .child(Button::new("Danger", "btn-danger").danger().build(ctx))
            .child(
                Button::new("Disabled", "btn-disabled")
                    .primary()
                    .disabled(true)
                    .build(ctx),
            );

        let folder_row = hstack()
            .w_full()
            .h(28.0)
            .px(8.0)
            .items_center()
            .justify_between()
            .group("folder-row")
            .hit("folder-row")
            .child(text("Workspace").text_size(13.0).color(theme.text))
            .child(
                IconButton::close("folder-close")
                    .small()
                    .visible_on_group_hover("folder-row")
                    .build(ctx),
            );

        let controls = vstack()
            .gap(8.0)
            .child(Checkbox::new("Remember", true, "check").build(ctx))
            .child(
                Checkbox::new("Locked", false, "check-disabled")
                    .disabled(true)
                    .build(ctx),
            )
            .child(
                hstack()
                    .gap(12.0)
                    .items_center()
                    .child(Switch::new(false, "sw-on").selected(true).build(ctx))
                    .child(Switch::new(true, "sw-off").disabled(true).build(ctx)),
            )
            .child(
                Segmented::new(&["One", "Two", "Three"], 1, |i| match i {
                    0 => "seg-a",
                    1 => "seg-b",
                    _ => "seg-c",
                })
                .build(ctx),
            )
            .child(
                Select::new("Theme", "sel")
                    .width(180.0)
                    .swatch(theme.accent)
                    .build(ctx),
            )
            .child(
                Stepper::new("14px", ("s-dec", "s-ed", "s-inc"))
                    .can_decrease(false)
                    .build(ctx),
            )
            .child(
                SearchBox::new(|_frame, _rect, _clip| {
                    search_drawn.set(true);
                })
                .focused(true)
                .clear_action("search-clear")
                .build(ctx),
            );

        Card::new(
            vstack()
                .w_full()
                .gap(10.0)
                .child(badges)
                .child(buttons)
                .child(folder_row)
                .child(controls),
        )
        .elevation(Elevation::Elevated)
        .padding(14.0)
        .occlude(true)
        .build(ctx)
    };

    let mut idle_hits = HitMap::new();
    renderer.draw(|frame| {
        idle_hits = render_with_input(
            frame,
            basis,
            area,
            build_panel(&light),
            FrameInput::default(),
        );
    });
    assert!(search_drawn.get());
    // 禁用态与常态隐藏的组悬停图标均不应暴露命中区。
    for hidden in [
        "btn-disabled",
        "check-disabled",
        "sw-off",
        "s-dec",
        "folder-close",
    ] {
        assert!(
            idle_hits.rect_of(&hidden).is_none(),
            "{hidden} should not register hit rect"
        );
    }
    for visible in [
        "btn-primary",
        "btn-secondary",
        "btn-ghost",
        "btn-danger",
        "folder-row",
        "check",
        "sw-on",
        "seg-a",
        "seg-b",
        "seg-c",
        "sel",
        "s-ed",
        "s-inc",
        "search-clear",
    ] {
        assert!(
            idle_hits.rect_of(&visible).is_some(),
            "{visible} should register hit rect"
        );
    }

    // 悬停 folder-row 时，IconButton 应自动显现并产生命中矩形；在键盘焦点态下绘制焦点环而不残留悬停。
    let row_rect = idle_hits.rect_of(&"folder-row").expect("folder row");
    let primary_rect = idle_hits.rect_of(&"btn-primary").expect("primary button");
    let mut pointer_hits = HitMap::new();
    renderer.invalidate();
    renderer.draw(|frame| {
        pointer_hits = render_with_input(
            frame,
            basis,
            area,
            build_panel(&light),
            FrameInput::pointer(Some((row_rect.x + 8.0, row_rect.y + 8.0)))
                .with_pressed(Some(&"btn-secondary")),
        );
    });
    assert!(pointer_hits.rect_of(&"folder-close").is_some());
    let mut hovered_rgba = Vec::new();
    renderer.image().unwrap().write_rgba(&mut hovered_rgba);

    let mut kbd_hits = HitMap::new();
    renderer.invalidate();
    renderer.draw(|frame| {
        kbd_hits = render_with_input(
            frame,
            basis,
            area,
            build_panel(&light),
            FrameInput::pointer(Some((primary_rect.x + 8.0, primary_rect.y + 8.0)))
                .with_focused(Some(&"btn-primary"))
                .with_modality(InputModality::Keyboard),
        );
    });
    assert!(kbd_hits.rect_of(&"folder-close").is_none());
    let mut kbd_rgba = Vec::new();
    renderer.image().unwrap().write_rgba(&mut kbd_rgba);
    assert_ne!(hovered_rgba, kbd_rgba);
}

#[test]
fn headless_list_nav_typeahead_and_disabled_skipping() {
    use plinth_cpui::headless::{ListNavState, step_index};

    // 全部禁用时返回 None，跳过不可用项并校验闭环/钳位与翻页语义。
    assert_eq!(step_index(None, 1, 0, true, |_| false), None);
    assert_eq!(step_index(Some(0), 1, 3, true, |_| true), None);

    let disabled = |i: usize| matches!(i, 1 | 3);
    let mut nav = ListNavState::with_timeout(800);
    // 可用条目为 0, 2, 4。
    assert_eq!(nav.move_by(1, 5, true, disabled), Some(0));
    assert_eq!(nav.move_by(1, 5, true, disabled), Some(2));
    assert_eq!(nav.move_by(1, 5, true, disabled), Some(4));
    assert_eq!(nav.move_by(1, 5, true, disabled), Some(0));
    assert_eq!(nav.move_by(-1, 5, true, disabled), Some(4));

    // 非闭环模式下到达边界停留在最后一个可用项。
    assert_eq!(nav.move_by(1, 5, false, disabled), Some(4));
    assert_eq!(nav.move_edge(false, 5, disabled), Some(0));
    assert_eq!(nav.move_by(-1, 5, false, disabled), Some(0));
    assert_eq!(nav.move_by(2, 5, false, disabled), Some(2));
    assert_eq!(nav.move_by(10, 5, false, disabled), Some(4));

    // Typeahead 前缀匹配、单字轮换与超时重置。
    let items = ["Alpha", "Beta (disabled)", "Blue", "Banana", "Berry"];
    let item_disabled = |i: usize| i == 1;
    let mut type_nav = ListNavState::with_timeout(500);
    assert_eq!(
        type_nav.on_char('b', 100, items.len(), |i| items[i], item_disabled),
        Some(2)
    );
    // 连续快速再按一次 'b'：没有 "bb" 开头项时在 'b' 开头项间循环。
    assert_eq!(
        type_nav.on_char('b', 200, items.len(), |i| items[i], item_disabled),
        Some(3)
    );
    // 超时后新键入重置前缀并继续精确多字符匹配。
    assert_eq!(
        type_nav.on_char('b', 900, items.len(), |i| items[i], item_disabled),
        Some(4)
    );
    assert_eq!(
        type_nav.on_char('l', 950, items.len(), |i| items[i], item_disabled),
        Some(2)
    );
}

#[test]
fn headless_field_state_sync_and_stale_async_validation() {
    use plinth_cpui::headless::{ChangeReason, ControlFlags, FieldState};

    let mut field = FieldState::new("");
    field.set_required(true);
    assert!(!field.is_dirty());
    assert!(!field.is_filled());
    assert!(!field.is_touched());

    // ChangeEvent::cancel() 阻止受控更改。
    let vetoed = field.set_value("secret", ChangeReason::Programmatic, |_, ev| ev.cancel());
    assert!(!vetoed);
    assert_eq!(field.value(), "");
    assert!(!field.is_dirty());

    // 正常输入更新 dirty / filled 与同步校验。
    assert!(field.set_value("ab", ChangeReason::Keyboard, |_, _| {}));
    assert!(field.is_dirty());
    assert!(field.is_filled());
    assert!(!field.validate_sync(|v| {
        if v.len() >= 3 {
            Ok(())
        } else {
            Err("too short".into())
        }
    }));
    assert_eq!(field.error(), Some("too short"));
    assert!(field.flags().is_invalid());

    // 异步校验防乱序：较早发出的 token_old 在用户输入新值后返回，必须被丢弃。
    let token_old = field.begin_async_validation();
    assert!(field.is_validating());
    assert!(field.set_value("valid_name", ChangeReason::Keyboard, |_, _| {}));
    assert!(!field.is_validating());
    let token_new = field.begin_async_validation();
    assert_ne!(token_old, token_new);

    assert!(!field.commit_async_validation(token_old, Err("stale error".into())));
    assert!(field.is_validating());
    assert!(field.commit_async_validation(token_new, Ok(())));
    assert!(!field.is_validating());
    assert_eq!(field.error(), None);
    assert!(field.validity().valid);

    // 焦点与失焦维护 focus / focus-visible / touched；只读和禁用拒绝修改。
    field.on_focus(true);
    assert!(
        field
            .flags()
            .contains(ControlFlags::FOCUSED | ControlFlags::FOCUS_VISIBLE)
    );
    field.on_blur();
    assert!(field.is_touched());
    assert!(!field.flags().is_focused());

    field.set_read_only(true);
    assert!(!field.set_value("x", ChangeReason::Keyboard, |_, _| {}));
    field.set_read_only(false);
    field.set_disabled(true);
    assert!(!field.set_value("x", ChangeReason::Keyboard, |_, _| {}));

    field.reset();
    assert_eq!(field.value(), "");
    assert!(!field.is_dirty());
    assert!(!field.is_touched());
    assert!(!field.is_filled());
}

#[test]
fn headless_dismiss_stack_and_safe_polygon() {
    use plinth_cpui::headless::{DismissPolicy, DismissStack, SafePolygon};

    let mut stack = DismissStack::new();
    stack.push(
        "menu",
        Rect::new(10.0, 10.0, 120.0, 140.0),
        DismissPolicy::default(),
    );
    stack.push(
        "submenu",
        Rect::new(130.0, 40.0, 110.0, 90.0),
        DismissPolicy::default(),
    );
    stack.push(
        "dialog",
        Rect::new(60.0, 50.0, 260.0, 180.0),
        DismissPolicy::modal(),
    );

    // ChangeEvent::cancel() 拦截顶层 Esc 关闭。
    assert_eq!(
        stack.on_escape(|id, ev| if *id == "dialog" {
            ev.cancel();
        }),
        None
    );
    assert_eq!(stack.len(), 3);

    // 正常 Esc 仅逐层关闭最顶层。
    assert_eq!(stack.on_escape(|_, _| {}), Some("dialog"));
    assert_eq!(stack.len(), 2);

    // 外点点击落在 menu 内、submenu 外：关闭 submenu 后遇 menu 边界停止。
    let closed = stack.on_outside_press((30.0, 30.0), |_, _| {});
    assert_eq!(closed, vec!["submenu"]);
    assert_eq!(stack.top().map(|l| l.id), Some("menu"));

    // 再点到所有层外部，关闭剩余层。
    let closed = stack.on_outside_press((400.0, 400.0), |_, _| {});
    assert_eq!(closed, vec!["menu"]);
    assert!(stack.is_empty());

    // SafePolygon：向右展开子菜单时斜向移动受保护，纯垂直向下移出保护区。
    let submenu = Rect::new(200.0, 80.0, 150.0, 120.0);
    let poly_right = SafePolygon::new((150.0, 100.0), submenu, 6.0);
    assert!(poly_right.contains((175.0, 125.0)));
    assert!(poly_right.contains((220.0, 130.0)));
    assert!(!poly_right.contains((150.0, 135.0)));
    assert!(!poly_right.contains((140.0, 105.0)));

    // 向左翻转展开的子菜单同样适用。
    let poly_left = SafePolygon::new((260.0, 100.0), Rect::new(80.0, 80.0, 140.0, 120.0), 6.0);
    assert!(poly_left.contains((235.0, 120.0)));
    assert!(!poly_left.contains((260.0, 135.0)));
}

#[test]
fn headless_transition_state_and_popup_placement() {
    use plinth_cpui::headless::{
        Alignment, ChangeReason, PopupPlacement, Side, TransitionPhase, TransitionState,
        place_popup,
    };

    let mut anim = TransitionState::new(100.0, 50.0);
    assert_eq!(anim.phase(), TransitionPhase::Unmounted);
    assert_eq!(anim.progress(), 0.0);
    assert!(!anim.is_mounted());

    assert!(!anim.request_open_change(true, ChangeReason::PointerClick, |_, ev| ev.cancel()));
    assert_eq!(anim.phase(), TransitionPhase::Unmounted);

    assert!(anim.request_open_change(true, ChangeReason::PointerClick, |_, _| {}));
    assert_eq!(anim.phase(), TransitionPhase::Starting);
    assert!(anim.is_mounted() && anim.is_open());
    assert_eq!(anim.tick(50.0), TransitionPhase::Starting);
    assert!((anim.progress() - 0.5).abs() < 1e-4);
    assert_eq!(anim.tick(50.0), TransitionPhase::Open);
    assert_eq!(anim.progress(), 1.0);

    anim.close();
    assert_eq!(anim.phase(), TransitionPhase::Ending);
    assert_eq!(anim.tick(25.0), TransitionPhase::Ending);
    assert!((anim.progress() - 0.5).abs() < 1e-4);
    assert_eq!(anim.tick(25.0), TransitionPhase::Unmounted);
    assert!(!anim.is_mounted());

    // 4 方向与对齐/翻转/夹紧校验。
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let bottom_anchor = Rect::new(100.0, 260.0, 80.0, 24.0);
    let flipped = place_popup(
        bottom_anchor,
        viewport,
        (140.0, 90.0),
        PopupPlacement {
            side: Side::Bottom,
            align: Alignment::Center,
            margin: 8.0,
            offset: 4.0,
            flip: true,
            shift: true,
        },
    );
    assert_eq!(flipped.side, Side::Top);
    assert_eq!(flipped.rect.y, 166.0);
    assert_eq!(flipped.rect.x, 70.0);

    let right_anchor = Rect::new(340.0, 100.0, 40.0, 30.0);
    let flipped_left = place_popup(
        right_anchor,
        viewport,
        (120.0, 80.0),
        PopupPlacement {
            side: Side::Right,
            align: Alignment::End,
            margin: 8.0,
            offset: 4.0,
            flip: true,
            shift: true,
        },
    );
    assert_eq!(flipped_left.side, Side::Left);
    assert_eq!(flipped_left.rect.x, 216.0);
    assert_eq!(flipped_left.rect.y, 50.0);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WidgetContractAction {
    Button,
    IconClose,
    Checkbox,
    Switch,
    Select,
    SegFirst,
    SegSecond,
    StepDec,
    StepEdit,
    StepInc,
    SearchClear,
}

#[test]
fn assert_all_standard_widgets_conformance() {
    use plinth_cpui::assert_widget_conformance;
    use plinth_cpui::headless::{ChangeEvent, ChangeReason, FieldState, TransitionState};
    use plinth_cpui::{ButtonVariants, Disableable};

    // 1. Button
    assert_widget_conformance! {
        name: "Button",
        action: WidgetContractAction::Button,
        size: (180.0, 40.0),
        enabled: |ctx| Button::new("Save", WidgetContractAction::Button)
            .primary()
            .build(ctx),
        controlled: |ctx| Button::new("Save", WidgetContractAction::Button)
            .variant(plinth_cpui::ButtonVariant::Primary)
            .build(ctx),
        disabled: |ctx| Button::new("Save", WidgetContractAction::Button)
            .primary()
            .disabled(true)
            .build(ctx),
        cancel: || {
            let mut clicks = 0usize;
            let dispatch = |clicks: &mut usize, cancel: bool| {
                let mut ev = ChangeEvent::new(ChangeReason::PointerClick);
                if cancel {
                    ev.cancel();
                }
                if !ev.is_canceled() {
                    *clicks += 1;
                }
            };
            dispatch(&mut clicks, true);
            let canceled_unchanged = clicks == 0;
            dispatch(&mut clicks, false);
            (canceled_unchanged, clicks == 1)
        },
    };

    // 2. IconButton
    assert_widget_conformance! {
        name: "IconButton",
        action: WidgetContractAction::IconClose,
        size: (60.0, 40.0),
        enabled: |ctx| IconButton::close(WidgetContractAction::IconClose).build(ctx),
        controlled: |ctx| IconButton::close(WidgetContractAction::IconClose).build(ctx),
        disabled: |ctx| IconButton::close(WidgetContractAction::IconClose)
            .disabled(true)
            .build(ctx),
        cancel: || {
            let mut open = true;
            let close = |open: &mut bool, cancel: bool| {
                let mut ev = ChangeEvent::new(ChangeReason::PointerClick);
                if cancel {
                    ev.cancel();
                }
                if !ev.is_canceled() {
                    *open = false;
                }
            };
            close(&mut open, true);
            let canceled_unchanged = open;
            close(&mut open, false);
            (canceled_unchanged, !open)
        },
    };

    // 3. Checkbox
    assert_widget_conformance! {
        name: "Checkbox",
        action: WidgetContractAction::Checkbox,
        size: (180.0, 40.0),
        enabled: |ctx| Checkbox::new("Remember choice", true, WidgetContractAction::Checkbox)
            .build(ctx),
        controlled: |ctx| Checkbox::new("Remember choice", false, WidgetContractAction::Checkbox)
            .selected(true)
            .build(ctx),
        disabled: |ctx| Checkbox::new("Remember choice", true, WidgetContractAction::Checkbox)
            .disabled(true)
            .build(ctx),
        cancel: || {
            let mut checked = false;
            let toggle = |checked: &mut bool, cancel: bool| {
                let mut ev = ChangeEvent::new(ChangeReason::Keyboard);
                if cancel {
                    ev.cancel();
                }
                if !ev.is_canceled() {
                    *checked = !*checked;
                }
            };
            toggle(&mut checked, true);
            let canceled_unchanged = !checked;
            toggle(&mut checked, false);
            (canceled_unchanged, checked)
        },
    };

    // 4. Switch
    assert_widget_conformance! {
        name: "Switch",
        action: WidgetContractAction::Switch,
        size: (80.0, 40.0),
        enabled: |ctx| Switch::new(false, WidgetContractAction::Switch).build(ctx),
        controlled: |ctx| Switch::new(true, WidgetContractAction::Switch)
            .selected(false)
            .build(ctx),
        disabled: |ctx| Switch::new(false, WidgetContractAction::Switch)
            .disabled(true)
            .build(ctx),
        cancel: || {
            let mut on = false;
            let toggle = |on: &mut bool, cancel: bool| {
                let mut ev = ChangeEvent::new(ChangeReason::PointerClick);
                if cancel {
                    ev.cancel();
                }
                if !ev.is_canceled() {
                    *on = true;
                }
            };
            toggle(&mut on, true);
            let canceled_unchanged = !on;
            toggle(&mut on, false);
            (canceled_unchanged, on)
        },
    };

    // 5. Select
    assert_widget_conformance! {
        name: "Select",
        action: WidgetContractAction::Select,
        size: (200.0, 44.0),
        enabled: |ctx| Select::new("System Default", WidgetContractAction::Select).build(ctx),
        controlled: |ctx| {
            let trans = TransitionState::new(100.0, 50.0);
            Select::new("System Default", WidgetContractAction::Select)
                .open(trans.is_open())
                .build(ctx)
        },
        disabled: |ctx| Select::new("System Default", WidgetContractAction::Select)
            .disabled(true)
            .build(ctx),
        cancel: || {
            let mut trans = TransitionState::new(100.0, 50.0);
            let denied = !trans.request_open_change(true, ChangeReason::PointerClick, |_, ev| {
                ev.cancel();
            });
            let canceled_unchanged = denied && !trans.is_open();
            let allowed = trans.request_open_change(true, ChangeReason::PointerClick, |_, _| {});
            (canceled_unchanged, allowed && trans.is_open())
        },
    };

    // 6. Segmented (targets unselected segment 1 so hover highlight is observable)
    assert_widget_conformance! {
        name: "Segmented",
        action: WidgetContractAction::SegSecond,
        size: (200.0, 44.0),
        enabled: |ctx| Segmented::new(&["Grid", "List"], 0, |i| match i {
            0 => WidgetContractAction::SegFirst,
            _ => WidgetContractAction::SegSecond,
        })
        .build(ctx),
        controlled: |ctx| Segmented::empty(0)
            .item("Grid", WidgetContractAction::SegFirst)
            .item("List", WidgetContractAction::SegSecond)
            .build(ctx),
        disabled: |ctx| Segmented::new(&["Grid", "List"], 0, |i| match i {
            0 => WidgetContractAction::SegFirst,
            _ => WidgetContractAction::SegSecond,
        })
        .disabled(true)
        .build(ctx),
        cancel: || {
            use plinth_cpui::headless::ListNavState;
            let mut nav = ListNavState::default();
            nav.move_by(1, 2, false, |_| false);
            let select_next = |nav: &mut ListNavState, cancel: bool| {
                let mut ev = ChangeEvent::new(ChangeReason::PointerClick);
                if cancel {
                    ev.cancel();
                }
                if !ev.is_canceled() {
                    nav.move_by(1, 2, false, |_| false);
                }
            };
            select_next(&mut nav, true);
            let canceled_unchanged = nav.highlighted == Some(0);
            select_next(&mut nav, false);
            (canceled_unchanged, nav.highlighted == Some(1))
        },
    };

    // 7. Stepper
    assert_widget_conformance! {
        name: "Stepper",
        action: WidgetContractAction::StepEdit,
        size: (180.0, 44.0),
        enabled: |ctx| Stepper::new(
            "16",
            (
                WidgetContractAction::StepDec,
                WidgetContractAction::StepEdit,
                WidgetContractAction::StepInc,
            ),
        )
        .build(ctx),
        controlled: |ctx| Stepper::new(
            "16",
            (
                WidgetContractAction::StepDec,
                WidgetContractAction::StepEdit,
                WidgetContractAction::StepInc,
            ),
        )
        .build(ctx),
        disabled: |ctx| Stepper::new(
            "16",
            (
                WidgetContractAction::StepDec,
                WidgetContractAction::StepEdit,
                WidgetContractAction::StepInc,
            ),
        )
        .disabled(true)
        .build(ctx),
        cancel: || {
            let mut field = FieldState::new("16");
            let canceled_unchanged =
                !field.set_value("17", ChangeReason::PointerClick, |_, ev| ev.cancel())
                    && field.value() == "16";
            let accepted = field.set_value("17", ChangeReason::PointerClick, |_, _| {})
                && field.value() == "17";
            (canceled_unchanged, accepted)
        },
    };

    // 8. SearchBox (targets internal clear button action)
    assert_widget_conformance! {
        name: "SearchBox",
        action: WidgetContractAction::SearchClear,
        size: (220.0, 44.0),
        enabled: |ctx| SearchBox::new(|_, _, _| {})
            .clear_action(WidgetContractAction::SearchClear)
            .build(ctx),
        controlled: |ctx| {
            let field = FieldState::new("query");
            SearchBox::new(|_, _, _| {})
                .focused(field.flags().is_focused())
                .clear_action(WidgetContractAction::SearchClear)
                .build(ctx)
        },
        disabled: |ctx| SearchBox::new(|_, _, _| {})
            .clear_action(WidgetContractAction::SearchClear)
            .disabled(true)
            .build(ctx),
        cancel: || {
            let mut field = FieldState::new("query");
            let canceled_unchanged =
                !field.set_value("", ChangeReason::PointerClick, |_, ev| ev.cancel())
                    && field.value() == "query";
            let accepted = field.set_value("", ChangeReason::PointerClick, |_, _| {})
                && field.value().is_empty();
            (canceled_unchanged, accepted)
        },
    };
}

#[test]
fn switch_builder_matches_paint_switch_with_translucent_track() {
    use plinth_cpui::Disableable;
    use plinth_cpui::widgets::paint_switch;

    let mut light = Theme::default_light();
    light.switch_off = Color::hex(0x000000).alpha(0.14);

    let mut dark = Theme::default_dark();
    dark.switch_off = Color::hex(0xFFFFFF).alpha(0.16);

    let track = Rect::new(13.0, 10.0, 34.0, 20.0);
    let pointer = (track.x + track.w * 0.5, track.y + track.h * 0.5);

    let cases = [
        ("off-idle", false, false, false, None),
        ("off-hover", false, false, true, None),
        ("on-disabled", true, true, false, None),
        ("mid-slide", true, false, false, Some(0.5)),
    ];

    for (theme_name, theme) in [("light", light), ("dark", dark)] {
        let mut renderer = Renderer::offscreen(60.0, 40.0, 1.0, theme.surface, None, None)
            .expect("offscreen renderer initializes");
        let metrics = renderer.metrics(FontKind::Ui, 13.0);
        let basis = TextBasis {
            ui_size: 13.0,
            x_height: metrics.x_height,
            cap_height: metrics.cap_height,
        };
        let ctx = UiCtx::new(&theme, basis, 13.0, 11.5);

        for (case_name, on, disabled, hovered, progress) in cases {
            let mut builder = Switch::new(on, ()).disabled(disabled);
            if let Some(p) = progress {
                builder = builder.progress(p);
            }
            let mut pending = Some(builder.build(ctx));
            let input = FrameInput::pointer(hovered.then_some(pointer));

            renderer.invalidate();
            renderer.draw(|frame| {
                if let Some(node) = pending.take() {
                    let _ = render_with_input(frame, basis, track, node, input);
                }
            });
            let mut builder_px = Vec::new();
            renderer.image().unwrap().write_rgba(&mut builder_px);

            let state = SwitchState {
                on,
                progress,
                hovered,
                enabled: !disabled,
            };
            renderer.invalidate();
            renderer.draw(|frame| {
                paint_switch(frame, &theme, track, state, Rect::new(0.0, 0.0, 60.0, 40.0));
            });
            let mut paint_px = Vec::new();
            renderer.image().unwrap().write_rgba(&mut paint_px);

            let max_diff = builder_px
                .iter()
                .zip(paint_px.iter())
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            assert!(
                max_diff <= 10,
                "[{theme_name}/{case_name}] Switch Builder diverged from paint_switch (max_diff={max_diff})"
            );
            // Sample interior track pixel away from AA corners and knob to verify exact composited RGB.
            let sample_x = if on && progress.is_none() {
                (track.x + 6.0) as usize
            } else if progress.is_some() {
                (track.x + 5.0) as usize
            } else {
                (track.x + 28.0) as usize
            };
            let sample_y = (track.y + track.h * 0.5) as usize;
            let idx = (sample_y * 60 + sample_x) * 4;
            let interior_diff = (0..3)
                .map(|c| builder_px[idx + c].abs_diff(paint_px[idx + c]))
                .max()
                .unwrap_or(0);
            assert!(
                interior_diff <= 2,
                "[{theme_name}/{case_name}] interior track RGB diverged (interior_diff={interior_diff})"
            );
        }
    }
}

#[test]
fn stepper_non_editable_suppresses_center_hit_and_hover_while_buttons_remain_active() {
    let theme = test_theme();
    let mut renderer = Renderer::offscreen(180.0, 60.0, 1.0, theme.surface, None, None)
        .expect("offscreen renderer initializes");
    let metrics = renderer.metrics(FontKind::Ui, 13.0);
    let basis = TextBasis {
        ui_size: 13.0,
        x_height: metrics.x_height,
        cap_height: metrics.cap_height,
    };
    let ctx = UiCtx::new(&theme, basis, 13.0, 11.5);
    let rect = Rect::new(16.0, 16.0, 136.0, 28.0);
    let build = || {
        Stepper::new("100%", ("dec", "edit", "inc"))
            .editable(false)
            .build(ctx)
    };

    let mut idle_hits = HitMap::new();
    let mut idle_pending = Some(build());
    renderer.invalidate();
    renderer.draw(|frame| {
        if let Some(node) = idle_pending.take() {
            idle_hits = render_with_input(frame, basis, rect, node, FrameInput::pointer(None));
        }
    });
    let mut idle_px = Vec::new();
    renderer.image().unwrap().write_rgba(&mut idle_px);

    assert!(idle_hits.rect_of(&"dec").is_some());
    assert!(idle_hits.rect_of(&"inc").is_some());
    assert!(idle_hits.rect_of(&"edit").is_none());

    // Hovering center value cell does not highlight or hit.
    let center_pt = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    let mut center_hits = HitMap::new();
    let mut center_pending = Some(build());
    renderer.invalidate();
    renderer.draw(|frame| {
        if let Some(node) = center_pending.take() {
            center_hits = render_with_input(
                frame,
                basis,
                rect,
                node,
                FrameInput::pointer(Some(center_pt)),
            );
        }
    });
    let mut center_hover_px = Vec::new();
    renderer.image().unwrap().write_rgba(&mut center_hover_px);
    assert_eq!(center_hits.at(center_pt.0, center_pt.1), None);
    assert_eq!(idle_px, center_hover_px);

    // Hovering `+` step button both hits `"inc"` and visually highlights the button/glyph.
    let inc_rect = idle_hits.rect_of(&"inc").unwrap();
    let inc_pt = (inc_rect.x + inc_rect.w * 0.5, inc_rect.y + inc_rect.h * 0.5);
    let mut inc_hits = HitMap::new();
    let mut inc_pending = Some(build());
    renderer.invalidate();
    renderer.draw(|frame| {
        if let Some(node) = inc_pending.take() {
            inc_hits =
                render_with_input(frame, basis, rect, node, FrameInput::pointer(Some(inc_pt)));
        }
    });
    let mut inc_hover_px = Vec::new();
    renderer.image().unwrap().write_rgba(&mut inc_hover_px);
    assert_eq!(inc_hits.at(inc_pt.0, inc_pt.1), Some(&"inc"));
    assert_ne!(idle_px, inc_hover_px);
}

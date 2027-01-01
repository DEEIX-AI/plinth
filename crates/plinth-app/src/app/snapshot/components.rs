use crate::theme::Palette;
use crate::ui::widgets::{Button, Checkbox, IconButton, Segmented, Slider, Stepper, Switch};
use crate::ui::{
    ButtonVariants, Disableable, FrameInput, InputModality, UiCtx, Widget, hstack,
    render_with_input, text_basis,
};
use plinth_render::{FontKind, Rect, Renderer};

#[test]
fn controls_only_register_hits_when_enabled() {
    let columns = ["Default", "Hover", "Pressed", "Keyboard", "Disabled"];
    let rows = [
        "Primary",
        "Secondary",
        "Close",
        "Switch",
        "Checkbox",
        "Stepper",
        "Slider",
        "Segmented",
    ];
    let rect = Rect::new(0., 0., 142., 48.);
    let center = (rect.w / 2., rect.h / 2.);
    for dark in [false, true] {
        let theme = Palette::for_dark(dark).cpui_theme();
        let mut renderer =
            Renderer::offscreen(rect.w, rect.h, 2., theme.surface, None, None).unwrap();
        let basis = text_basis(13., renderer.metrics(FontKind::Ui, 13.));
        let ctx = UiCtx::new(theme, basis, 13., 11.5);
        renderer.draw(|frame| {
            // 控件的中心动作都是 1。步进器两端和分段两侧分别使用 0 和 2。
            for (col, title) in columns.iter().enumerate() {
                let disabled = col == 4;
                let controls = [
                    Button::new("Save", 1)
                        .primary()
                        .disabled(disabled)
                        .build(ctx),
                    Button::new("Cancel", 1)
                        .secondary()
                        .disabled(disabled)
                        .build(ctx),
                    IconButton::close(1).disabled(disabled).build(ctx),
                    Switch::new(true, 1).disabled(disabled).build(ctx),
                    Checkbox::new("Auto save", true, 1)
                        .disabled(disabled)
                        .build(ctx),
                    Stepper::new("16", (0, 1, 2))
                        .width(120.)
                        .disabled(disabled)
                        .build(ctx),
                    Slider::new(0.5, 1)
                        .ticks(7)
                        .disabled(disabled)
                        .build(ctx)
                        .w(120.),
                    Segmented::new(&["S", "M", "L"], 0, |i| i)
                        .disabled(disabled)
                        .build(ctx)
                        .w(120.),
                ];
                assert_eq!(controls.len(), rows.len());
                for (row, control) in controls.into_iter().enumerate() {
                    let input = match col {
                        1 => FrameInput::pointer(Some(center)),
                        2 => FrameInput::pointer(Some(center)).with_pressed(Some(&1)),
                        3 => FrameInput::default()
                            .with_modality(InputModality::Keyboard)
                            .with_focused(Some(&1)),
                        _ => FrameInput::default(),
                    };
                    let node = hstack()
                        .w_full()
                        .h_full()
                        .items_center()
                        .justify_center()
                        .child(control);
                    let hits = render_with_input(frame, basis, rect, node, input);
                    assert_eq!(hits.is_empty(), disabled, "{} / {}", rows[row], title);
                    assert_eq!(
                        hits.at(center.0, center.1),
                        (!disabled).then_some(&1),
                        "{} / {}",
                        rows[row],
                        title
                    );
                }
            }
        });
    }
}

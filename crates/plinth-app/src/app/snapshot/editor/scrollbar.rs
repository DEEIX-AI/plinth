//! 滚动条自动隐藏的测试：滚动与悬停时显示、切换文档后隐藏，以及 `Shift` 只影响滚轮的水平滚动。

use super::*;

#[test]
fn shift_turns_only_mouse_wheel_scrolling_sideways() {
    let dir = sample_folder("scrollbar-shift");
    // 每行宽 300 列，远超编辑区宽度，横向滚动有可滚动的范围。
    let long: String = (0..400)
        .map(|i| format!("    line {i} {}\n", "x".repeat(300)))
        .collect();
    let path = dir.join("long.txt");
    std::fs::write(&path, long).unwrap();

    let mut app = app_with(&path, false);
    app.config.word_wrap = Some(false);
    app.relayout();
    let editor = app.layout.editor;
    app.on_mouse_move(editor.x + editor.w / 2.0, editor.y + editor.h / 2.0);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;

    // 触控板（含手指离开后的惯性滚动）：按住 `Shift` 仍然竖直滚动，不会横向移动。
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -200.0,
    )));
    let doc = app.editor.active().unwrap();
    assert!(doc.scroll_line > 0.0);
    assert_eq!(doc.scroll_x, 0.0);

    // 鼠标滚轮：按住 `Shift` 时横向滚动。
    app.on_wheel(MouseScrollDelta::LineDelta(0.0, -1.0));
    assert!(app.editor.active().unwrap().scroll_x > 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn offscreen_scrollbar_holds_until_tick_clears_it() {
    let dir = sample_folder("scrollbar-hold-offscreen");
    let content: String = (0..200).map(|i| format!("line {i}\n")).collect();
    let path = dir.join("long.txt");
    std::fs::write(&path, content).unwrap();

    let mut app = app_with(&path, false);
    let area = app.layout.editor;
    let initial = app.scrollbar_look(ScrollArea::Editor, 1, 0.0, Some(area));
    assert_eq!(initial.opacity, 0.0);

    let scrolled = app.scrollbar_look(ScrollArea::Editor, 1, 10.0, Some(area));
    assert_eq!(scrolled.opacity, 1.0);

    app.scrollbar_tick(web_time::Instant::now() + web_time::Duration::from_secs(2));
    let hidden = app.scrollbar_look(ScrollArea::Editor, 1, 10.0, Some(area));
    assert_eq!(hidden.opacity, 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn scrollbar_heat_activates_on_hover_and_drag_even_outside_track() {
    use crate::layout::{Scrollbar, scrollbar_thumb};

    let dir = sample_folder("scrollbar-heat-drag");
    let content: String = (0..200)
        .map(|i| format!("line {i} for scrollbar width\n"))
        .collect();
    let path = dir.join("long.txt");
    std::fs::write(&path, content).unwrap();

    let mut app = app_with(&path, false);
    app.config.ui_animations = Some(false);
    paint(&mut app);
    let track = app.layout.editor;
    let wrap_before = app.editor.active().unwrap().wrap_width();
    let content_h = crate::layout::editor_content_height(
        app.editor.active().unwrap().text().line_count(),
        track.h,
        app.fonts.line_height,
    );
    let thumb = scrollbar_thumb(track, 0.0, content_h).unwrap();

    // Hovering inside the 12px hit lane heats the thumb to 1.0 immediately.
    app.on_mouse_move(track.right() - 2.0, thumb.y + thumb.h * 0.5);
    let hovered = app.scrollbar_look(ScrollArea::Editor, 1, 0.0, Some(track));
    assert_eq!(hovered.heat, 1.0);

    // Dragging outside the track keeps the thumb widened.
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Editor(EditorDrag::Scrollbar {
            bar: Scrollbar::Editor,
            ..
        })
    ));
    app.on_mouse_move(track.x - 40.0, thumb.y + 40.0);
    let dragging = app.scrollbar_look(ScrollArea::Editor, 1, 0.0, Some(track));
    assert_eq!(dragging.heat, 1.0);

    // Releasing while outside drops heat back to 0.0 without changing editor wrap width.
    app.on_mouse_up(MouseButton::Left);
    let released = app.scrollbar_look(ScrollArea::Editor, 1, 0.0, Some(track));
    assert_eq!(released.heat, 0.0);
    assert_eq!(app.editor.active().unwrap().wrap_width(), wrap_before);

    std::fs::remove_dir_all(&dir).unwrap();
}

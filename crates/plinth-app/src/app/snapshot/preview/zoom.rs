//! Markdown 实时排版 / 预览、分栏、源码与终端的字号缩放及 `Ctrl/Cmd + 滚轮` 测试。

use std::sync::Arc;

use plinth_config::Config;
use plinth_editor::PreviewMode;
use plinth_i18n::t;
use winit::dpi::PhysicalPosition;
use winit::event::{MouseScrollDelta, TouchPhase};
use winit::keyboard::{Key, KeyLocation, PhysicalKey};

use super::*;
use crate::app::preview::markdown::DiagramView;
#[cfg(all(unix, feature = "experimental-modules"))]
use crate::app::snapshot::terminal::show_terminal;
use crate::keymap::Action;

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn wheel_line(app: &mut App, x: f32, y: f32, dx: f32, dy: f32) {
    app.on_mouse_move(x, y);
    app.pointer.modifiers = command_modifiers();
    app.on_wheel_event(MouseScrollDelta::LineDelta(dx, dy), TouchPhase::Moved);
    app.pointer.modifiers = Default::default();
}

fn press_cmd_zero(app: &mut App) {
    app.pointer.modifiers = command_modifiers();
    let stroke = app
        .stroke_of(
            &Key::Character("0".into()),
            "0",
            PhysicalKey::Code(winit::keyboard::KeyCode::Digit0),
            KeyLocation::Standard,
        )
        .expect("primary+0 stroke");
    assert!(app.on_shortcut(stroke));
    app.pointer.modifiers = Default::default();
}

#[test]
fn markdown_live_zoom_keys_and_wheel_adjust_body_font_size_only() {
    let (mut app, dir) = readme("md-live-zoom", false, PreviewMode::Preview);
    assert!(app.markdown_live());
    let default_body = app.markdown_base_size().round();
    app.config.markdown_custom_font_size = Some(false);
    app.config.editor_size = None;
    app.config.ui_zoom = None;

    // Cmd/Ctrl + = scales Markdown body font size without touching source editor size.
    assert!(app.run_action(Action::IncreaseFontSize));
    assert_eq!(app.config.markdown_font_size, Some(default_body + 1.0));
    assert_eq!(app.config.markdown_custom_font_size, None);
    assert_eq!(app.config.editor_size, None);
    assert_eq!(
        app.status.message.as_deref(),
        Some(
            t!(
                "settings-body-font-size",
                size = format!("{:.0}", default_body + 1.0)
            )
            .as_str()
        )
    );

    // Cmd/Ctrl + - scales back down.
    assert!(app.run_action(Action::DecreaseFontSize));
    assert_eq!(app.config.markdown_font_size, Some(default_body));
    assert_eq!(app.config.editor_size, None);

    // Upper and lower bounds flash limit toast and clamp.
    let max = *Config::MARKDOWN_FONT_SIZE_RANGE.end();
    app.config.markdown_font_size = Some(max);
    assert!(app.run_action(Action::IncreaseFontSize));
    assert_eq!(app.config.markdown_font_size, Some(max));
    assert_eq!(
        app.status.message.as_deref(),
        Some(t!("settings-body-font-size-limit", size = format!("{max:.0}")).as_str())
    );

    let min = *Config::MARKDOWN_FONT_SIZE_RANGE.start();
    app.config.markdown_font_size = Some(min);
    assert!(app.run_action(Action::DecreaseFontSize));
    assert_eq!(app.config.markdown_font_size, Some(min));
    assert_eq!(
        app.status.message.as_deref(),
        Some(t!("settings-body-font-size-limit", size = format!("{min:.0}")).as_str())
    );

    // Cmd/Ctrl + 0 resets Markdown body font size to theme default.
    press_cmd_zero(&mut app);
    assert_eq!(app.config.markdown_font_size, None);
    assert_eq!(app.markdown_base_size().round(), default_body);
    assert_eq!(app.config.editor_size, None);
    assert_eq!(
        app.status.message.as_deref(),
        Some(
            t!(
                "settings-body-font-size",
                size = format!("{default_body:.0}")
            )
            .as_str()
        )
    );

    // Ctrl/Cmd + wheel (single notch, Windows 3-line notch, horizontal no-op, pixel gesture).
    let (mx, my) = center(app.preview.markdown.area);
    wheel_line(&mut app, mx, my, 0.0, 1.0);
    assert_eq!(app.config.markdown_font_size, Some(default_body + 1.0));
    assert_eq!(app.config.editor_size, None);

    wheel_line(&mut app, mx, my, 0.0, -3.0);
    assert_eq!(app.config.markdown_font_size, Some(default_body));
    assert_eq!(app.config.editor_size, None);

    // Horizontal wheel with y == 0 must not trigger zoom (even on macOS where 0.0.signum() == 1.0).
    wheel_line(&mut app, mx, my, 1.0, 0.0);
    assert_eq!(app.config.markdown_font_size, Some(default_body));

    // Wheel over Markdown link or margin still zooms body font size.
    let link_pt = app
        .hits
        .markdown_links
        .first()
        .map(|(r, _)| center(*r))
        .unwrap_or((
            app.preview.markdown.area.x + 8.0,
            app.preview.markdown.area.y + 8.0,
        ));
    wheel_line(&mut app, link_pt.0, link_pt.1, 0.0, 1.0);
    assert_eq!(app.config.markdown_font_size, Some(default_body + 1.0));

    let margin_pt = (app.preview.markdown.area.x + 6.0, my);
    wheel_line(&mut app, margin_pt.0, margin_pt.1, 0.0, -1.0);
    assert_eq!(app.config.markdown_font_size, Some(default_body));

    // Trackpad pixel gesture resets zooming flag on Ended.
    let scale = app.frame.renderer.as_ref().unwrap().scale_factor();
    app.on_mouse_move(mx, my);
    app.pointer.modifiers = command_modifiers();
    app.on_wheel_event(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, f64::from(scale * 60.0))),
        TouchPhase::Started,
    );
    assert_eq!(app.config.markdown_font_size, Some(default_body + 1.0));
    app.on_wheel_event(
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 0.0)),
        TouchPhase::Ended,
    );
    assert!(!app.scroll.wheel.zooming);
    assert_eq!(app.scroll.wheel.zoom, 0.0);
    app.pointer.modifiers = Default::default();

    // Window ui.zoom stays isolated from body and source font sizes.
    let body_before = app.config.markdown_font_size;
    assert!(app.run_action(Action::ZoomIn));
    assert_eq!(app.config.ui_zoom, Some(110));
    assert_eq!(app.config.markdown_font_size, body_before);
    assert_eq!(app.config.editor_size, None);
    assert!(app.run_action(Action::ResetZoom));
    assert_eq!(app.config.ui_zoom, None);
    assert_eq!(app.config.markdown_font_size, body_before);

    // Fullscreen diagram viewer receives Ctrl/Cmd + wheel instead of changing body font size.
    let doc_id = app.editor.active().unwrap().id;
    let mut view = DiagramView::mermaid(doc_id, Arc::from("graph TD; A-->B"));
    view.area = app.preview.markdown.area;
    view.fit = 1.0;
    app.preview.markdown.diagram = Some(view);
    wheel_line(&mut app, mx, my, 0.0, 10.0);
    assert!(
        app.preview
            .markdown
            .diagram
            .as_ref()
            .unwrap()
            .zoom
            .is_some()
    );
    assert_eq!(app.config.markdown_font_size, body_before);
    app.preview.markdown.diagram = None;

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_readonly_preview_zooms_body_font_size() {
    let (mut app, dir) = readme("md-readonly-zoom", false, PreviewMode::Preview);
    app.editor.active_mut().unwrap().readonly = true;
    assert!(!app.markdown_live());
    assert!(app.markdown_focused());
    let default_body = app.markdown_base_size().round();

    assert!(app.run_action(Action::IncreaseFontSize));
    assert_eq!(app.config.markdown_font_size, Some(default_body + 1.0));
    assert_eq!(app.config.editor_size, None);

    let (mx, my) = center(app.preview.markdown.area);
    wheel_line(&mut app, mx, my, 0.0, -1.0);
    assert_eq!(app.config.markdown_font_size, Some(default_body));
    assert_eq!(app.config.editor_size, None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_source_and_code_files_zoom_source_font_size_only() {
    let (mut app, dir) = readme("md-source-zoom", false, PreviewMode::Source);
    let default_code = crate::theme::CODE_FONT;

    assert!(app.run_action(Action::IncreaseFontSize));
    assert_eq!(app.config.editor_size, Some(default_code + 1.0));
    assert_eq!(app.config.markdown_font_size, None);
    assert_eq!(
        app.status.message.as_deref(),
        Some(
            t!(
                "settings-font-size",
                size = format!("{:.0}", default_code + 1.0)
            )
            .as_str()
        )
    );

    let (sx, sy) = center(app.layout.editor);
    wheel_line(&mut app, sx, sy, 0.0, 1.0);
    assert_eq!(app.config.editor_size, Some(default_code + 2.0));
    assert_eq!(app.config.markdown_font_size, None);

    press_cmd_zero(&mut app);
    assert_eq!(app.config.editor_size, None);
    assert_eq!(app.config.markdown_font_size, None);
    assert_eq!(
        app.status.message.as_deref(),
        Some(t!("settings-font-size", size = format!("{default_code:.0}")).as_str())
    );

    let code_path = dir.join("main.rs");
    std::fs::write(&code_path, "fn main() {}\n").unwrap();
    app.open_path(&code_path);
    paint(&mut app);
    let (cx, cy) = center(app.layout.editor);
    wheel_line(&mut app, cx, cy, 0.0, 1.0);
    assert_eq!(app.config.editor_size, Some(default_code + 1.0));
    assert_eq!(app.config.markdown_font_size, None);
    assert!(app.run_action(Action::ResetFontSize));
    assert_eq!(app.config.editor_size, None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_split_mode_routes_keys_by_focus_and_wheel_by_hover() {
    let (mut app, dir) = readme("md-split-zoom", false, PreviewMode::Split);
    let default_code = crate::theme::CODE_FONT;
    let left = center(app.layout.editor);
    let right = center(app.preview.markdown.area);

    // Keyboard follows focus: source side first.
    app.preview.markdown.focused = false;
    assert!(app.run_action(Action::IncreaseFontSize));
    assert_eq!(app.config.editor_size, Some(default_code + 1.0));
    assert_eq!(app.config.markdown_font_size, None);

    // Hovering right preview zooms body even while source has keyboard focus.
    // Measure effective markdown_base_size() here because themes without an explicit
    // style.font_size derive it from fonts.code until markdown_font_size is set.
    let body_base = app.markdown_base_size().round();
    wheel_line(&mut app, right.0, right.1, 0.0, 1.0);
    assert_eq!(app.config.markdown_font_size, Some(body_base + 1.0));
    assert_eq!(app.config.editor_size, Some(default_code + 1.0));

    // Clicking right preview moves focus -> keyboard now adjusts/resets body font size.
    click(&mut app, right);
    assert!(app.markdown_focused());
    assert!(app.run_action(Action::IncreaseFontSize));
    assert_eq!(app.config.markdown_font_size, Some(body_base + 2.0));
    assert_eq!(app.config.editor_size, Some(default_code + 1.0));

    // Hovering left source zooms source even while right preview has keyboard focus.
    wheel_line(&mut app, left.0, left.1, 0.0, 1.0);
    assert_eq!(app.config.editor_size, Some(default_code + 2.0));
    assert_eq!(app.config.markdown_font_size, Some(body_base + 2.0));

    // Reset while focused on right preview resets only body font size.
    press_cmd_zero(&mut app);
    assert_eq!(app.config.markdown_font_size, None);
    assert_eq!(app.config.editor_size, Some(default_code + 2.0));

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(all(unix, feature = "experimental-modules"))]
#[test]
fn terminal_zoom_keys_and_wheel_adjust_terminal_font_size_only() {
    let mut app = blank_app(false);
    show_terminal(&mut app, "hello");
    paint(&mut app);
    let default_term = crate::theme::CODE_FONT;

    assert!(app.run_action(Action::IncreaseFontSize));
    assert_eq!(app.config.terminal_size, Some(default_term + 1.0));
    assert_eq!(app.config.editor_size, None);
    assert_eq!(app.config.markdown_font_size, None);
    assert_eq!(
        app.status.message.as_deref(),
        Some(
            t!(
                "settings-terminal-font-size",
                size = format!("{:.0}", default_term + 1.0)
            )
            .as_str()
        )
    );

    let (tx, ty) = center(app.layout.terminal);
    wheel_line(&mut app, tx, ty, 0.0, 1.0);
    assert_eq!(app.config.terminal_size, Some(default_term + 2.0));
    assert_eq!(app.config.editor_size, None);
    assert_eq!(app.config.markdown_font_size, None);

    assert!(app.run_action(Action::ResetFontSize));
    assert_eq!(app.config.terminal_size, None);
    assert_eq!(
        app.status.message.as_deref(),
        Some(
            t!(
                "settings-terminal-font-size",
                size = format!("{default_term:.0}")
            )
            .as_str()
        )
    );
}

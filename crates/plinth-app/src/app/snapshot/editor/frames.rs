//! 窗口连续缩放与光标闪烁的离屏回归测试。

use super::*;
use crate::app::lifecycle::FrameDamage;
use plinth_editor::PreviewMode;

fn source(name: &str, text: &str) -> App {
    let path = sample_folder(name).join("note.md");
    std::fs::write(&path, text).unwrap();
    let mut app = blank_app(false);
    app.window.focused = true;
    app.config.ui_animations = Some(false);
    app.config.word_wrap = Some(true);
    app.open_path(&path);
    app.set_preview_mode(PreviewMode::Source);
    app.focus = Focus::Editor;
    app.relayout();
    app
}

fn resize(app: &mut App, width: f32) {
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(width, 480.0, 1.0);
    app.relayout();
}

fn width(app: &App) -> usize {
    app.editor.active().unwrap().wrap_width().unwrap().0
}

#[test]
fn resize_burst_preserves_text_anchor_and_settles_at_final_width() {
    let text = format!("{}\n", "abc 中文 ".repeat(20)).repeat(2000);
    let mut app = source("resize-wrap", &text);
    let mut now = Instant::now();
    app.frame.resize_wrap_now = Some(now);
    app.set_active_scroll(350.0);
    let doc = app.editor.active_mut().unwrap();
    let top = doc.line_of_row(doc.scroll_line as usize);
    let pos = doc.text().line_start(top + 1);
    doc.selection = plinth_core::Selection {
        anchor: pos,
        head: pos + 3,
    };
    let selection = doc.selection;
    let initial = width(&app);
    resize(&mut app, 1180.0);
    let first = width(&app);
    assert!(first < initial);
    now += Duration::from_millis(16);
    app.frame.resize_wrap_now = Some(now);
    resize(&mut app, 1080.0);
    now += Duration::from_millis(16);
    app.frame.resize_wrap_now = Some(now);
    resize(&mut app, 960.0);
    app.relayout();
    assert_eq!(width(&app), first);
    let wake = app.resize_wrap_tick(now).unwrap();
    app.frame.dirty = false;
    assert_eq!(app.resize_wrap_tick(wake), None);
    assert!(app.frame.dirty);
    app.frame.resize_wrap_now = Some(wake);
    app.relayout();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.line_of_row(doc.scroll_line as usize), top);
    assert_eq!(doc.selection, selection);
    let mut reference = source("resize-reference", &text);
    resize(&mut reference, 960.0);
    let direct = reference.editor.active().unwrap();
    assert_eq!(doc.wrap_width(), direct.wrap_width());
    assert_eq!(doc.row_count(), direct.row_count());
    assert_eq!(doc.line_breaks(top).starts, direct.line_breaks(top).starts);
}

#[test]
fn short_text_and_large_window_jumps_wrap_immediately() {
    let mut app = source("resize-short", "short");
    resize(&mut app, 1200.0);
    let first = width(&app);
    resize(&mut app, 1100.0);
    assert!(width(&app) < first);
    let mut app = source("resize-jump", &"short\n".repeat(2000));
    let mut now = Instant::now();
    app.frame.resize_wrap_now = Some(now);
    resize(&mut app, 1200.0);
    let first = width(&app);
    now += Duration::from_millis(16);
    app.frame.resize_wrap_now = Some(now);
    resize(&mut app, 1100.0);
    assert_eq!(width(&app), first);
    now += Duration::from_millis(16);
    app.frame.resize_wrap_now = Some(now);
    resize(&mut app, 720.0);
    assert!(width(&app) < first);
}

#[test]
fn editing_during_resize_uses_the_current_width() {
    let mut app = source("resize-edit", &"example\n".repeat(2000));
    let mut now = Instant::now();
    app.frame.resize_wrap_now = Some(now);
    resize(&mut app, 1200.0);
    let first = width(&app);
    now += Duration::from_millis(16);
    app.frame.resize_wrap_now = Some(now);
    resize(&mut app, 1050.0);
    assert_eq!(width(&app), first);
    app.run(plinth_editor::Command::Insert("中".into()));
    app.relayout();
    assert!(width(&app) < first);
}

fn image_pixels(app: &App) -> &[u32] {
    &app.frame.renderer.as_ref().unwrap().image().unwrap().pixels
}

#[test]
fn software_blink_matches_full_frames_at_both_scales() {
    for scale in [1.0, 2.0] {
        for mode in [
            "source", "live", "selected", "find", "replace", "goto", "dialog",
        ] {
            let mut app = source("blink", "Hello **editor**\n");
            app.frame.renderer = Some(
                Renderer::offscreen_with_glyphs(
                    880.0,
                    480.0,
                    scale,
                    app.palette.frame_bg,
                    shared_default_glyphs(),
                )
                .with_buffers(3),
            );
            app.measure_fonts();
            match mode {
                "live" => {
                    app.set_preview_mode(PreviewMode::Preview);
                    app.start_live_editing();
                }
                "selected" => app.open_search(false),
                "find" => {
                    app.open_search(false);
                    app.bars
                        .find
                        .input
                        .move_to_edge(crate::field::Direction::Forward, false);
                }
                "replace" => {
                    app.open_search(true);
                    app.focus = Focus::Replace;
                    app.bars.find.replace_input.insert("中文🙂");
                }
                "goto" => app.open_goto(),
                "dialog" => app.show_form_dialog(
                    crate::app::dialog::FormKind::RenameGroup,
                    TextField::default(),
                    crate::layout::DialogPart::Branch,
                ),
                _ => {}
            }
            for _ in 0..4 {
                app.wait_for_markdown();
                app.request_redraw();
                app.redraw();
            }
            let mut references = Vec::new();
            for visible in [false, true] {
                app.blink.visible = visible;
                app.request_redraw();
                app.redraw();
                references.push(image_pixels(&app).to_vec());
            }
            assert!(
                (references[0] != references[1]) == (mode != "selected"),
                "{mode} {scale} unexpected blink"
            );
            for visible in [false, true, false, true] {
                app.blink.visible = visible;
                app.sync_blink_redraw();
                assert!(
                    matches!(&app.frame.damage, FrameDamage::Partial(rects) if rects.len() == 1 && rects[0].w <= 10.0),
                    "{mode} {scale} {:?}",
                    app.frame.damage
                );
                app.redraw();
                assert!(
                    image_pixels(&app) == references[usize::from(visible)],
                    "{mode} {scale} {visible}"
                );
            }
            app.ime.preedit = "拼".into();
            app.sync_blink_redraw();
            assert!(!matches!(app.frame.damage, FrameDamage::Partial(_)));
            app.request_redraw();
            app.ime.preedit.clear();
            app.sync_blink_redraw();
            assert!(matches!(app.frame.damage, FrameDamage::Full));
        }
    }
}

#[test]
fn dialog_chrome_hitmap_drives_part_at() {
    use crate::layout::DialogPart;

    let mut app = blank_app(false);
    // 禁用态（空名称，Confirm 不可用，Close 与 Cancel 可用）
    app.show_form_dialog(
        crate::app::dialog::FormKind::NewWorkspace,
        TextField::default(),
        DialogPart::Branch,
    );
    paint(&mut app);
    assert!(
        !app.form_plan(app.overlays.form_dialog.as_ref().unwrap())
            .enabled
    );
    let close = app.hits.dialog_parts.rect_of(&DialogPart::Close).unwrap();
    let cancel = app.hits.dialog_parts.rect_of(&DialogPart::Cancel).unwrap();
    assert!(
        app.hits
            .dialog_parts
            .rect_of(&DialogPart::Confirm)
            .is_none()
    );
    assert_eq!(
        app.dialog_part_at(close.x + close.w * 0.5, close.y + close.h * 0.5),
        Some(DialogPart::Close)
    );
    // 核对关闭按钮矩形与原手算位置一致（Taffy 右对齐 + 12px 右内边距）
    let header = app.dialog_layout().header;
    let expected_close = Rect::new(
        header.right() - 12.0 - close.w,
        header.y + (header.h - close.h) * 0.5,
        close.w,
        close.h,
    );
    assert_eq!(close, expected_close);
    assert_eq!(
        app.dialog_part_at(cancel.x + cancel.w * 0.5, cancel.y + cancel.h * 0.5),
        Some(DialogPart::Cancel)
    );

    // 启用态（输入有效名称，Close、Cancel 与 Confirm 都应命中）
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .insert("新分组");
    paint(&mut app);
    assert!(
        app.form_plan(app.overlays.form_dialog.as_ref().unwrap())
            .enabled
    );
    let confirm = app.hits.dialog_parts.rect_of(&DialogPart::Confirm).unwrap();
    assert_eq!(
        app.dialog_part_at(confirm.x + confirm.w * 0.5, confirm.y + confirm.h * 0.5),
        Some(DialogPart::Confirm)
    );
}

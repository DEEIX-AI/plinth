//! Stage 4 端到端快照测试：
//! 1. 左侧块级手柄悬停、单击选中、Shift 范围扩选、Esc 退出、Backspace 原子删除与单步 Undo；
//! 2. 拖拽带嵌套子项的列表项跨列表重排，自动适配目标列表标记并带子项整体移动 + Undo；
//! 3. 拖拽顶层 Callout 块跨越段落原子重排 + Undo；
//! 4. 空白边距拉框多选多个块，支持整块 Markdown 复制、原子剪切与单步 Undo。

use winit::event::MouseButton;
use winit::keyboard::{Key, NamedKey};
use winit::window::CursorIcon;

use super::*;

fn hover_block_handle(app: &mut App, x: f32, y: f32) {
    app.on_mouse_move(x, y);
    if let Some(since) = app.preview.markdown.blocks.hover_since.as_mut() {
        *since =
            web_time::Instant::now() - crate::app::preview::markdown::block_ops::HANDLE_HOVER_DELAY;
    }
    let _ = app.block_handle_hover_tick(web_time::Instant::now());
    paint(app);
}

#[test]
fn block_handle_hover_click_shift_range_escape_delete_and_undo() {
    let source = "# Heading\n\nFirst paragraph\n\nSecond paragraph\n";
    let (mut app, dir) = live_doc("stage4-handle-select", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);

    // 悬停第 2 个块的手柄出现抓取指针，单击选中该块。
    let h1 = hits[1].handle;
    let c1 = (h1.x + h1.w * 0.5, h1.y + h1.h * 0.5);
    hover_block_handle(&mut app, c1.0, c1.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Grab);
    super::click(&mut app, c1);
    paint(&mut app);
    assert_eq!(
        app.active_block_selection().unwrap().ranges,
        vec![hits[1].unit.range.clone()]
    );

    // Shift+单击第 3 个块手柄扩展块级范围选区。
    let h2 = hits[2].handle;
    let c2 = (h2.x + h2.w * 0.5, h2.y + h2.h * 0.5);
    hover_block_handle(&mut app, c2.0, c2.1);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    super::click(&mut app, c2);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 2);

    // Esc 退出块选区，文档内容无损。
    let esc = Key::Named(NamedKey::Escape);
    assert!(app.markdown_key(&esc, false));
    assert!(app.active_block_selection().is_none());
    assert_eq!(doc_text(&app), source);

    // 重新选中第 2 个块并按 Backspace 原子删除，单步 Undo 完全还原。
    hover_block_handle(&mut app, c1.0, c1.1);
    super::click(&mut app, c1);
    paint(&mut app);
    let bs = Key::Named(NamedKey::Backspace);
    assert!(app.markdown_key(&bs, false));
    settle(&mut app);
    assert_eq!(doc_text(&app), "# Heading\n\nSecond paragraph\n");

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_handle_drag_reorders_callout_and_paragraph_atomically() {
    let source = "# Title\n\nMiddle paragraph\n\n> [!TIP]\n> Callout moves as one block.\n";
    let (mut app, dir) = live_doc("stage4-callout-drag", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    let src_handle = hits[2].handle;
    let sx = src_handle.x + src_handle.w * 0.5;
    let sy = src_handle.y + src_handle.h * 0.5;
    let target_y = hits[0].rect.y;

    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy - 10.0);
    app.on_mouse_move(sx, target_y);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    assert_eq!(
        doc_text(&app),
        "> [!TIP]\n> Callout moves as one block.\n\n# Title\n\nMiddle paragraph\n"
    );

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn margin_marquee_selects_multiple_blocks_for_copy_cut_and_undo() {
    let source = "Alpha\n\nBeta\n\nGamma\n";
    let (mut app, dir) = live_doc("stage4-margin-marquee", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    let (body_left, body_right) = app.preview.markdown.blocks.body_x.unwrap();
    let area = app.preview.markdown.area;
    let margin_x = if body_left - area.x > 16.0 {
        area.x + 6.0
    } else {
        (body_right + 16.0).min(area.right() - 10.0)
    };
    let y0 = hits[0].rect.y + 2.0;
    let y1 = hits[1].rect.bottom() - 2.0;

    app.on_mouse_move(margin_x, y0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(margin_x, y0 + 12.0);
    app.on_mouse_move(margin_x + 40.0, y1);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);

    let sel = app
        .active_block_selection()
        .expect("marquee selected blocks");
    assert_eq!(sel.ranges.len(), 2);

    // 复制原始 Markdown。
    app.copy(false);
    assert_eq!(app.clipboard.text().as_deref(), Some("Alpha\n\nBeta"));

    // 剪切整段块选区并支持单步 Undo 还原。
    app.copy(true);
    settle(&mut app);
    assert_eq!(app.clipboard.text().as_deref(), Some("Alpha\n\nBeta"));
    assert_eq!(doc_text(&app), "Gamma\n");

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_heading_near_list_never_converts_it_to_list_item() {
    let source = "# 思考·健康\n\n- 关于健康的项\n\n## 思考·心理\n\n- 为什么总是关注他人反馈\n- 什么是安全感\n";
    let (mut app, dir) = live_doc("stage4-heading-keeps-heading", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    let heading = &hits[2];
    let sx = heading.handle.x + heading.handle.w * 0.5;
    let sy = heading.handle.y + heading.handle.h * 0.5;

    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy + 12.0);
    app.on_mouse_move(sx, hits[4].rect.bottom() + 6.0);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    let after = doc_text(&app);
    assert!(
        !after.contains("- ## 思考·心理"),
        "标题不得被误转成列表项: {after:?}"
    );
    assert!(after.trim_end().ends_with("## 思考·心理"), "{after:?}");

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

//! Stage 4 端到端快照测试：
//! 1. 左侧块级手柄悬停、单击选中、Shift 范围扩选、Esc 退出、Backspace 原子删除与单步 Undo；
//! 2. 拖拽带嵌套子项的列表项跨列表重排，自动适配目标列表标记并带子项整体移动 + Undo；
//! 3. 拖拽顶层 Callout 块跨越段落原子重排 + Undo；
//! 4. 空白边距拉框多选多个块，支持整块 Markdown 复制、原子剪切与单步 Undo。

use winit::event::MouseButton;
use winit::keyboard::{Key, NamedKey};
use winit::window::CursorIcon;

use super::*;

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
    app.on_mouse_move(c1.0, c1.1);
    paint(&mut app);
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
    app.on_mouse_move(c2.0, c2.1);
    paint(&mut app);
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
    app.on_mouse_move(c1.0, c1.1);
    paint(&mut app);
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
fn block_handle_drag_moves_list_item_with_child_into_asterisk_list() {
    let source = "- A list item\n  - nested child\n\n* target one\n* target two\n";
    let (mut app, dir) = live_doc("stage4-list-drag", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    // hits[0] = `- A list item\n  - nested child`, hits[1] = `  - nested child`, hits[2] = `* target one`, hits[3] = `* target two`.
    let src_handle = hits[0].handle;
    let sx = src_handle.x + src_handle.w * 0.5;
    let sy = src_handle.y + src_handle.h * 0.5;
    let drop_y = hits[3].rect.bottom();

    app.on_mouse_move(sx, sy);
    paint(&mut app);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy + 12.0);
    app.on_mouse_move(sx, drop_y);
    paint(&mut app);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Grabbing);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    assert_eq!(
        doc_text(&app),
        "* target one\n* target two\n* A list item\n  - nested child\n"
    );

    // 单步 Undo 完整回到原文档（含原始列表标记）。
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

    app.on_mouse_move(sx, sy);
    paint(&mut app);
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
fn m7_4_cross_list_quote_paragraph_selection_replace_and_single_undo() {
    let source = "1. Alpha\n2. Beta\n\n> Quoted line\n\n3. Gamma\n4. Delta\n";
    let (mut app, dir) = live_doc("m7-4-cross-structure", source);
    settle(&mut app);

    let from = source.find("Beta").unwrap();
    let to = source.find("Quoted line").unwrap() + "Quoted line".len();
    let (from_char, to_char) = {
        let doc = app.editor.active().unwrap();
        let rope = doc.text().rope().unwrap();
        (rope.byte_to_char(from), rope.byte_to_char(to))
    };
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(from_char, to_char);
    paint(&mut app);

    app.copy(false);
    assert!(
        app.clipboard
            .text()
            .as_deref()
            .is_some_and(|s| s.contains("Beta"))
    );

    app.run(plinth_editor::Command::Backspace { word: false });
    settle(&mut app);
    let after_del = doc_text(&app);
    assert!(after_del.contains("1. Alpha"), "{after_del}");
    assert!(after_del.contains("2. Gamma"), "{after_del}");
    assert!(after_del.contains("3. Delta"), "{after_del}");
    assert!(!after_del.contains("Quoted line"), "{after_del}");

    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_selection_does_not_reveal_list_marker_and_frontmatter_hides_caret() {
    use plinth_preview::markdown::properties::PROPERTY;

    let source = "---\ntitle: Demo\nreviewed: false\n---\n\n1. First item\n2. **Bold item**\n";
    let (mut app, dir) = live_doc("stage4-caret-and-list-reveal", source);
    settle(&mut app);

    // 1. 光标位于 Frontmatter 内部（字节 0）点击布尔开关时，不得在 `v 属性` 处残留竖线光标。
    app.focus = crate::app::Focus::Editor;
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.ime.cursor = None;
    let bool_idx = app
        .hits
        .markdown_links
        .iter()
        .position(|(_, url)| url == &format!("{PROPERTY}1"))
        .unwrap();
    let r = app.hits.markdown_links[bool_idx].0;
    super::click(&mut app, (r.x + r.w * 0.5, r.y + r.h * 0.5));
    paint(&mut app);
    assert!(doc_text(&app).contains("reviewed: true"));
    assert!(
        app.ime.cursor.is_none(),
        "光标在 Frontmatter 内时不应对着属性表头绘制竖线光标: {:?}",
        app.ime.cursor
    );

    // 2. 通过左侧块句柄选中 `2. **Bold item**` 时，不得展开 `2. ` 或 `**` 原文造成 `2. 2.` 重复。
    let hits = app.preview.markdown.blocks.hits.clone();
    assert!(hits.len() >= 2);
    let second = &hits[1];
    let c = (
        second.handle.x + second.handle.w * 0.5,
        second.handle.y + second.handle.h * 0.5,
    );
    app.on_mouse_move(c.0, c.1);
    paint(&mut app);
    super::click(&mut app, c);
    paint(&mut app);

    assert!(app.active_block_selection().is_some());
    assert!(app.ime.cursor.is_none());
    let rendered = app.preview.markdown.full_text().unwrap();
    assert!(
        !rendered.contains("2. 2.") && !rendered.contains("**Bold item**"),
        "选中有序列表块时不得展开原始语法或重复编号: {rendered:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_drag_back_to_origin_and_escape_cancel_leave_doc_unchanged() {
    let source = "# 思考·健康\n\n- 关于健康的项\n\n## 思考·心理\n\n- 为什么总是关注他人反馈\n- 什么是安全感\n";
    let (mut app, dir) = live_doc("stage4-return-to-origin", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    // hits[0]=# 思考·健康, hits[1]=- 关于..., hits[2]=## 思考·心理, hits[3]=- 为什么..., hits[4]=- 什么是...
    assert_eq!(hits.len(), 5);
    let heading = &hits[2];
    let sx = heading.handle.x + heading.handle.w * 0.5;
    let sy = heading.handle.y + heading.handle.h * 0.5;

    // 1. 开始拖拽 `## 思考·心理` 向下越过第二个列表 -> 出现有效落点线。
    app.on_mouse_move(sx, sy);
    paint(&mut app);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, hits[4].rect.bottom() + 4.0);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_some(),
        "拖过下方列表后应存在目标落点线"
    );

    // 2. 拖回 `## 思考·心理` 自身范围，或下方列表顶边缘（原位邻接边界）-> 落点线消失 (`None`)。
    app.on_mouse_move(sx, heading.rect.y + heading.rect.h * 0.5);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_none(),
        "回到原块中心必须清除落点线以允许原位撤销拖拽"
    );
    app.on_mouse_move(sx, hits[3].rect.y - 1.0);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_none(),
        "回到原块底边与紧邻列表顶部间隙应识别为无操作（不产生落点）"
    );

    // 松开鼠标后原文完全不变。
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 3. 拖拽到有效目标中途按 Esc 取消：状态清空，松开鼠标后原文无损。
    let hits = app.preview.markdown.blocks.hits.clone();
    let heading = &hits[2];
    let sx = heading.handle.x + heading.handle.w * 0.5;
    let sy = heading.handle.y + heading.handle.h * 0.5;
    app.on_mouse_move(sx, sy);
    paint(&mut app);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, hits[4].rect.bottom() + 4.0);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_some()
    );
    assert!(app.cancel_block_drag());
    assert!(app.preview.markdown.blocks.drag.is_none());
    app.on_mouse_up(MouseButton::Left);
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

    app.on_mouse_move(sx, sy);
    paint(&mut app);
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

#[test]
fn multi_block_drag_back_to_origin_is_noop() {
    let source = "Alpha\n\nBeta\n\nGamma\n";
    let (mut app, dir) = live_doc("stage4-multi-noop", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    // 框选/多选 Alpha 与 Beta。
    let c0 = (
        hits[0].handle.x + hits[0].handle.w * 0.5,
        hits[0].handle.y + hits[0].handle.h * 0.5,
    );
    let c1 = (
        hits[1].handle.x + hits[1].handle.w * 0.5,
        hits[1].handle.y + hits[1].handle.h * 0.5,
    );
    app.on_mouse_move(c0.0, c0.1);
    paint(&mut app);
    super::click(&mut app, c0);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    app.on_mouse_move(c1.0, c1.1);
    paint(&mut app);
    super::click(&mut app, c1);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 2);

    // 拖到 Gamma 下方后再拖回 Beta 本体范围：落点应清空，松手无损。
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(c1.0, hits[2].rect.bottom() + 6.0);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_some()
    );
    app.on_mouse_move(c1.0, hits[1].rect.y + hits[1].rect.h * 0.5);
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .blocks
            .drag
            .as_ref()
            .and_then(|d| d.drop.as_ref())
            .is_none(),
        "多块连拖回到所选块范围内应取消落点"
    );
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_handle_converts_with_one_undo_and_preserves_crlf() {
    use crate::app::input::context_menu::MenuCommand;
    use plinth_richtext::commands::BlockConversion;
    let original = "第一段 🦀\r\n\r\n另一段\r\n";
    let (mut app, dir) = live_doc("block-convert-atomic", original);
    let rect = app.preview.markdown.blocks.hits[0].handle;
    super::click(&mut app, (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
    app.run_menu_command(MenuCommand::BlockConvert(BlockConversion::Heading(2)));
    assert_eq!(doc_text(&app), "## 第一段 🦀\r\n\r\n另一段\r\n");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), original);
    std::fs::remove_dir_all(dir).unwrap();
}

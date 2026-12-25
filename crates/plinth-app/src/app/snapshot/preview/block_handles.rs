//! 块级手柄与拉框多选交互测试：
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

    // 悬停第 2 个块的手柄立即出现抓取指针（无需等待计时器），单击选中该块。
    let h1 = hits[1].handle;
    let c1 = (h1.x + h1.w * 0.5, h1.y + h1.h * 0.5);
    app.on_mouse_move(c1.0, c1.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Grab);
    hover_block_handle(&mut app, c1.0, c1.1);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Grab);
    super::click(&mut app, c1);
    paint(&mut app);
    assert_eq!(
        app.active_block_selection().unwrap().raw_ranges(),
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
    app.config.markdown_drag_heading_section = Some(false);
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

#[test]
fn block_handle_width_stays_consistent_and_keeps_caret_safe_gap_across_widths() {
    let source = "# Heading\n\nParagraph text that should stay caret-safe on its left edge.\n";
    let (mut app, dir) = live_doc("stage4-handle-width-consistency", source);

    for (w, h) in [(1280.0_f32, 800.0_f32), (800.0, 800.0), (520.0, 800.0)] {
        let background = app.palette.frame_bg;
        let renderer =
            plinth_render::Renderer::offscreen(w, h, SCALE, background, None, None).unwrap();
        app.frame.renderer = Some(renderer);
        app.relayout();
        app.clamp_scroll();
        settle(&mut app);

        let hits = &app.preview.markdown.blocks.hits;
        assert_eq!(hits.len(), 2, "viewport {w}x{h}");
        let (body_left, _) = app.preview.markdown.blocks.body_x.unwrap();
        for hit in hits {
            assert!(
                (15.5..=16.5).contains(&hit.handle.w),
                "expected fixed ~16px handle width at {w}x{h}, got {}",
                hit.handle.w
            );
            assert!(
                hit.handle.right() <= body_left - 5.5,
                "expected >= 5.5px caret-safe gap at {w}x{h}, handle.right={}, body_left={body_left}",
                hit.handle.right()
            );
        }

        // Clicking inside the caret-safety buffer just left of column 0 must not trigger the handle.
        let para = &hits[1];
        let safe_pt = (body_left - 3.0, para.rect.y + para.rect.h * 0.5);
        app.on_mouse_move(safe_pt.0, safe_pt.1);
        if let Some(since) = app.preview.markdown.blocks.hover_since.as_mut() {
            *since = web_time::Instant::now()
                - crate::app::preview::markdown::block_ops::HANDLE_HOVER_DELAY;
        }
        let _ = app.block_handle_hover_tick(web_time::Instant::now());
        paint(&mut app);
        assert!(
            app.block_handle_at(safe_pt.0, safe_pt.1).is_none(),
            "caret buffer at {w}x{h} should not hit block handle"
        );
        super::click(&mut app, safe_pt);
        paint(&mut app);
        assert!(
            app.active_block_selection().is_none(),
            "clicking caret buffer at {w}x{h} must not select block"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nested_three_level_list_drag_moves_subtree_and_resolves_shared_bottom_depth() {
    let source = "- A\n  - B1\n    - C1\n  - B2\n- D\n";
    let (mut app, dir) = live_doc("stage4-nested-3level-drag", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 5, "expected 5 list-item hits: {hits:?}");

    // 1. 拖动 B1（携带子项 C1）到 B2 下方的第 1 层位置。
    let b1 = &hits[1];
    let b2 = &hits[3];
    let (body_left, _) = app.preview.markdown.blocks.body_x.unwrap();
    let list_indent =
        plinth_typeset::base_list_indent(app.markdown_base_size(), &app.theme_variant().style);
    let sx = b1.handle.x + b1.handle.w * 0.5;
    let sy = b1.handle.y + b1.handle.h * 0.5;
    let target_x_depth1 = body_left + list_indent;
    let target_y = b2.rect.bottom() - 1.0;

    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy + 12.0);
    app.on_mouse_move(target_x_depth1, target_y);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    assert_eq!(doc_text(&app), "- A\n  - B2\n  - B1\n    - C1\n- D\n");
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 2. 拖动 C1 到 B1/C1 共享底边，水平 x 靠近 body_left 时解析为 depth 1（提升到 B1 与 B2 之间）。
    let hits = app.preview.markdown.blocks.hits.clone();
    let c1 = &hits[2];
    let sx = c1.handle.x + c1.handle.w * 0.5;
    let sy = c1.handle.y + c1.handle.h * 0.5;
    let shared_b1_c1_bottom = c1.rect.bottom();

    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy + 10.0);
    app.on_mouse_move(body_left, shared_b1_c1_bottom);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    assert_eq!(doc_text(&app), "- A\n  - B1\n  - C1\n  - B2\n- D\n");
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // 3. 拖动 C1 到 A/B2 共享底边，水平 x 靠近 body_left 时解析为 depth 0（提升为顶层项）。
    let hits = app.preview.markdown.blocks.hits.clone();
    let c1 = &hits[2];
    let b2 = &hits[3];
    let sx = c1.handle.x + c1.handle.w * 0.5;
    let sy = c1.handle.y + c1.handle.h * 0.5;
    let shared_a_b2_bottom = b2.rect.bottom();

    hover_block_handle(&mut app, sx, sy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(sx, sy + 10.0);
    app.on_mouse_move(body_left, shared_a_b2_bottom);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);

    assert_eq!(doc_text(&app), "- A\n  - B1\n  - B2\n- C1\n- D\n");
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_selection_batch_converts_lists_and_toggles_tasks_preserving_selection() {
    use crate::keymap::Action;
    let source = "Alpha\n\nBeta\n\nGamma\n";
    let (mut app, dir) = live_doc("stage4-block-batch-convert", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    let h0 = hits[0].handle;
    let h2 = hits[2].handle;
    let c0 = (h0.x + h0.w * 0.5, h0.y + h0.h * 0.5);
    let c2 = (h2.x + h2.w * 0.5, h2.y + h2.h * 0.5);

    hover_block_handle(&mut app, c0.0, c0.1);
    super::click(&mut app, c0);
    hover_block_handle(&mut app, c2.0, c2.1);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    super::click(&mut app, c2);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 3);

    for (action, expected) in [
        (Action::MarkdownBulletList, "- Alpha\n\n- Beta\n\n- Gamma\n"),
        (
            Action::MarkdownOrderedList,
            "1. Alpha\n\n2. Beta\n\n3. Gamma\n",
        ),
        (
            Action::MarkdownTaskList,
            "- [ ] Alpha\n\n- [ ] Beta\n\n- [ ] Gamma\n",
        ),
        (
            Action::MarkdownToggleTask,
            "- [x] Alpha\n\n- [x] Beta\n\n- [x] Gamma\n",
        ),
    ] {
        assert!(app.run_action(action));
        settle(&mut app);
        assert_eq!(doc_text(&app), expected, "action={action:?}");
        assert_eq!(
            app.active_block_selection()
                .expect("block selection should stay active")
                .ranges
                .len(),
            3,
            "action={action:?}"
        );
    }

    for _ in 0..4 {
        app.run(plinth_editor::Command::Undo);
    }
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_selection_tab_and_shift_tab_indent_and_outdent_selected_list_items() {
    let source = "- a\n- b\n- c\n";
    let (mut app, dir) = live_doc("stage4-block-tab-shift", source);
    settle(&mut app);

    let hits = app.preview.markdown.blocks.hits.clone();
    assert_eq!(hits.len(), 3);
    let h1 = hits[1].handle;
    let h2 = hits[2].handle;
    let c1 = (h1.x + h1.w * 0.5, h1.y + h1.h * 0.5);
    let c2 = (h2.x + h2.w * 0.5, h2.y + h2.h * 0.5);

    hover_block_handle(&mut app, c1.0, c1.1);
    super::click(&mut app, c1);
    hover_block_handle(&mut app, c2.0, c2.1);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    super::click(&mut app, c2);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    paint(&mut app);
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 2);

    let tab = Key::Named(NamedKey::Tab);
    assert!(app.markdown_key(&tab, false));
    settle(&mut app);
    assert_eq!(doc_text(&app), "- a\n  - b\n  - c\n");
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 2);

    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    assert!(app.markdown_key(&tab, false));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    settle(&mut app);
    assert_eq!(doc_text(&app), "- a\n- b\n- c\n");
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 2);

    app.run(plinth_editor::Command::Undo);
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn review_regressions_noncontiguous_shift_raw_block_guard_and_empty_bullet_height() {
    // 1. Non-contiguous block selection Shift only shifts selected items, leaves middle untouched.
    let source = "- a\n\nParagraph\n\n- b\n- c\n";
    let (mut app, dir) = live_doc("review-noncontig-shift", source);
    settle(&mut app);
    let hits = app.preview.markdown.blocks.hits.clone();
    let doc_id = app.editor.active().unwrap().id;
    let rev = app.editor.active().unwrap().revision;
    let first = hits
        .iter()
        .find(|h| &source[h.unit.range.clone()] == "- a")
        .unwrap()
        .unit
        .range
        .clone();
    let last = hits
        .iter()
        .find(|h| &source[h.unit.range.clone()] == "- c")
        .unwrap()
        .unit
        .range
        .clone();
    app.preview.markdown.blocks.selection =
        Some(crate::app::preview::markdown::block_ops::BlockSelection {
            doc: doc_id,
            revision: rev,
            anchor: plinth_richtext::ByteOffset::range(first.clone()),
            ranges: vec![
                plinth_richtext::ByteOffset::range(first),
                plinth_richtext::ByteOffset::range(last),
            ],
        });
    assert!(app.shift_block_selection(false));
    settle(&mut app);
    assert_eq!(doc_text(&app), "- a\n\nParagraph\n\n- b\n  - c\n");
    assert!(app.editor.active().unwrap().selection.is_empty());
    let _ = std::fs::remove_dir_all(&dir);

    // 2. Empty bullet item keeps full line height (not 8px sliver).
    let (mut app2, dir2) = live_doc("review-empty-bullet-height", "- \n");
    settle(&mut app2);
    let h = app2.preview.markdown.blocks.hits[0].rect.h;
    assert!(h >= 16.0, "expected minimum line height, got {h}");
    let _ = std::fs::remove_dir_all(&dir2);

    // 3. apply_paragraph_kind_to_block_selection skips fenced code block and restores caret on redo.
    let mix = "alpha\n\n```rs\nlet x = 1;\n```\n";
    let (mut app3, dir3) = live_doc("review-skip-raw-block", mix);
    settle(&mut app3);
    let hits3 = app3.preview.markdown.blocks.hits.clone();
    let doc_id3 = app3.editor.active().unwrap().id;
    let rev3 = app3.editor.active().unwrap().revision;
    let all_ranges: Vec<_> = hits3
        .iter()
        .map(|h| plinth_richtext::ByteOffset::range(h.unit.range.clone()))
        .collect();
    app3.preview.markdown.blocks.selection =
        Some(crate::app::preview::markdown::block_ops::BlockSelection {
            doc: doc_id3,
            revision: rev3,
            anchor: all_ranges[0].clone(),
            ranges: all_ranges,
        });
    assert!(
        app3.apply_paragraph_kind_to_block_selection(
            plinth_richtext::commands::ParagraphKind::Bullet
        )
    );
    settle(&mut app3);
    assert_eq!(doc_text(&app3), "- alpha\n\n```rs\nlet x = 1;\n```\n");
    app3.run(plinth_editor::Command::Undo);
    app3.run(plinth_editor::Command::Redo);
    settle(&mut app3);
    assert!(app3.editor.active().unwrap().selection.is_empty());
    let _ = std::fs::remove_dir_all(&dir3);
}

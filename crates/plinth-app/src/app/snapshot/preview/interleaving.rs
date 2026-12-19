//! 在解析、排版、输入不同步的窗口执行真实键盘和指针操作。
use super::*;
use plinth_editor::Command;
use winit::{event::Ime, keyboard::NamedKey};

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn task_hit_cannot_toggle_a_new_task_at_the_same_offset() {
    let (mut app, dir) = live_doc("md-late-task", "- [ ] 旧任务\n");
    let first_box = |app: &App| {
        center(
            app.hits
                .markdown_links
                .iter()
                .find(|(_, url)| url.starts_with(crate::app::preview::markdown::laid::TASK))
                .unwrap()
                .0,
        )
    };
    let old = first_box(&app);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste("- [ ] 新任务\n".into()));
    // 解析已经追平，命中区尚未重绘，两项恰好都在字节 2 有合法复选框。
    assert!(app.parse_markdown_inline());
    super::click(&mut app, old);
    assert_eq!(doc_text(&app), "- [ ] 新任务\n- [ ] 旧任务\n");
    settle(&mut app);
    let current = first_box(&app);
    super::click(&mut app, current);
    assert_eq!(doc_text(&app), "- [x] 新任务\n- [ ] 旧任务\n");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn link_release_cannot_execute_a_different_control_after_repaint() {
    let (mut app, dir) = live_doc("md-link-release", "[原链接](#标题)\n\n# 标题\n");
    app.config.markdown_link_click = Some(plinth_config::LinkClickBehavior::Open);
    let (x, y) = center(app.hits.markdown_links[0].0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(app.pointer.drag, Drag::MarkdownLink { .. }));
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste("- [ ] 新任务\n\n".into()));
    settle(&mut app);
    assert!(app.markdown_link_is_control(0));
    app.on_mouse_up(MouseButton::Left);
    assert!(
        doc_text(&app).starts_with("- [ ] 新任务"),
        "{}",
        doc_text(&app)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn link_release_after_scrolling_cannot_open_a_different_url() {
    let source = format!(
        "[链接](#标题)\n\n正文\n\n[链接](target.md)\n\n{}",
        "后文\n\n".repeat(60)
    );
    let (mut app, dir) = live_doc("md-link-scroll", &source);
    std::fs::write(dir.join("target.md"), "另一个文档").unwrap();
    app.config.markdown_link_click = Some(plinth_config::LinkClickBehavior::Open);
    let id = app.editor.active().unwrap().id;
    let (x, y) = center(app.hits.markdown_links[0].0);
    let dy = center(app.hits.markdown_links[1].0).1 - y;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(app.pointer.drag, Drag::MarkdownLink { .. }));
    app.preview.markdown.set_scroll(dy);
    paint(&mut app);
    assert_eq!(app.markdown_link_at(x, y), Some(0));
    assert_eq!(app.hits.markdown_links[0].1, "target.md");
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.editor.active().unwrap().id, id);
    super::click(&mut app, (x, y));
    assert_ne!(app.editor.active().unwrap().id, id);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_resize_cannot_retarget_another_image_after_repaint() {
    let dir = sample_folder("md-late-resize");
    let path = dir.join("images.md");
    let png = plinth_editor::paste::encode_png(48, 40, &[100; 48 * 40 * 4]).unwrap();
    std::fs::write(dir.join("a.png"), png).unwrap();
    std::fs::write(&path, "![旧](a.png)\n").unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let old = app.hits.markdown_images[0];
    app.preview.markdown.menu_image = Some(old);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste("![新](a.png)\n\n".into()));
    settle(&mut app);
    let current = app.hits.markdown_images[0];
    assert_eq!((current.block, current.item), (old.block, old.item));
    let before = doc_text(&app);
    app.resize_image_to(50);
    assert_eq!(doc_text(&app), before);
    app.preview.markdown.menu_image = Some(current);
    app.resize_image_to(50);
    assert!(doc_text(&app).contains("50%"));
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ime_before_an_image_does_not_change_arrow_or_delete_semantics() {
    for key in [NamedKey::ArrowRight, NamedKey::Delete] {
        for redraw in [true, false] {
            let (mut app, dir) = live_doc("md-fast-image", "段落 ![图](missing.png) 结尾");
            put_caret(&mut app, "段落 ", true);
            app.start_live_editing();
            app.on_ime(Ime::Commit("输入".into()));
            if redraw {
                settle(&mut app);
            }
            named_key(&mut app, key);
            app.insert_typed_text("x".into());
            settle(&mut app);
            let expected = if key == NamedKey::ArrowRight {
                "段落 输入![图](missing.png)x| 结尾"
            } else {
                "段落 输入x| 结尾"
            };
            assert_eq!(with_caret(&app), expected, "{key:?} redraw={redraw}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// 不假定一次按键等于一次撤销。按编辑器的实际分组记录每一步，包括替换为相同文本的事务。
fn check_history(app: &mut App, original: &str, seed: u64) {
    let mut states = Vec::new();
    loop {
        let doc = app.editor.active().unwrap();
        let before = doc.text().rope().unwrap().clone();
        let revision = doc.revision;
        app.run(Command::Undo);
        if app.editor.active().unwrap().revision == revision {
            break;
        }
        states.push(before);
        assert!(states.len() < 1024, "撤销未收敛 seed={seed:#x}");
    }
    assert!(!states.is_empty());
    assert_eq!(doc_text(app), original, "撤销 seed={seed:#x}");
    settle(app);
    combination_matrix::assert_parsed_matches_full(app);
    for (step, expected) in states.iter().rev().enumerate() {
        app.run(Command::Redo);
        assert_eq!(
            app.editor.active().unwrap().text().rope().unwrap(),
            expected,
            "重做 seed={seed:#x} step={step}"
        );
    }
    assert!(app.editor.active().unwrap().redo_origin().is_none());
    settle(app);
    combination_matrix::assert_parsed_matches_full(app);
}

#[test]
fn burst_editing_roundtrips_history_and_matches_full_parse() {
    for (seed, original, anchor) in [
        (
            0xd119_1357_u64,
            "# 标题\r\n\r\n- 起点**粗体**👨‍👩‍👧‍👦\r\n- [ ] 任务\r\n",
            "起点",
        ),
        (
            0x7025_abcd,
            "> 引用\n\n| 左 | 右 |\n| --- | --- |\n| 甲 | 乙 |\n\n尾段\n",
            "甲",
        ),
        (
            0x594b_2468,
            "开头\n\n段落 ![图](missing.png) [链接](#标题)\n\n结尾",
            "段落 ",
        ),
    ] {
        let (mut app, dir) = live_doc(&format!("md-burst-{seed:x}"), original);
        put_caret(&mut app, anchor, true);
        app.start_live_editing();
        for (index, action) in replay::generated(seed).take(192).enumerate() {
            let step = index + 1;
            action.apply(&mut app);
            let doc = app.editor.active().unwrap();
            let len = doc.text().rope().unwrap().len_chars();
            assert!(
                doc.selection.head <= len && doc.selection.anchor <= len,
                "seed={seed:#x} step={step} action={action:?}"
            );
            if step % 32 == 0 {
                settle(&mut app);
                combination_matrix::assert_parsed_matches_full(&app);
            } else if step % 7 == 0 {
                paint_once(&mut app);
            }
        }
        check_history(&mut app, original, seed);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn delayed_parses_cannot_replace_a_newer_result_or_consume_its_request() {
    let (mut app, dir) = live_doc("md-parse-order", "旧版\n");
    let old = app.editor.active().unwrap().revision;
    app.run(Command::Paste("新版".into()));
    let doc = app.editor.active().unwrap();
    let (id, rev) = (doc.id, doc.revision);
    let opts = app.markdown_parse_options();
    let mut other = opts;
    other.strict_mode = !opts.strict_mode;
    let md = &mut app.preview.markdown;
    md.pending = Some(rev);
    let serial = md.parse_serial;
    md.queue_parse_result(plinth_editor::DocumentId(id.0 + 1), rev, opts, "其他文档");
    md.queue_parse_result(id, rev, other, "不同选项");
    md.queue_parse_result(id, old, opts, "旧版\n");
    app.poll_markdown();
    assert_eq!(app.preview.markdown.pending, Some(rev));
    assert_eq!(app.preview.markdown.parse_serial, serial);

    let md = &app.preview.markdown;
    md.queue_parse_result(id, rev, opts, &doc_text(&app));
    md.queue_parse_result(id, old, opts, "旧版\n");
    app.poll_markdown();
    assert_eq!(app.preview.markdown.pending, None);
    assert_eq!(app.preview.markdown.parse_serial, serial + 1);
    combination_matrix::assert_parsed_matches_full(&app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn table_handle_release_cannot_click_an_insert_button_at_the_same_index() {
    use crate::app::preview::markdown::TableHover;
    use plinth_richtext::overlay::{ControlHandle, TableControl};
    let original = "前文\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
    let (mut app, dir) = live_doc("md-table-release", original);
    let block = app.hits.markdown_tables[0].block;
    app.preview.markdown.table_hover = Some(TableHover::ColHandle { block, col: 0 });
    paint(&mut app);
    let index = app
        .hits
        .markdown_controls
        .iter()
        .find_map(|(&index, handle)| {
            (*handle
                == ControlHandle::Table {
                    block,
                    action: TableControl::Column(0),
                })
            .then_some(index)
        })
        .unwrap();
    assert!(app.start_table_handle_drag(index, center(app.hits.markdown_links[index].0)));
    app.preview.markdown.table_hover = Some(TableHover::InsertCol { block, at: 1 });
    paint(&mut app);
    assert_eq!(
        app.hits.markdown_controls.get(&index),
        Some(&ControlHandle::Table {
            block,
            action: TableControl::InsertColumn(1)
        })
    );
    app.finish_table_handle_drag();
    assert_eq!(doc_text(&app), original);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn column_resize_cannot_follow_a_reused_block_after_an_edit() {
    let table = "| a | b |\n|---|---|\n| 1 | 2 |\n";
    let (mut app, dir) = live_doc("md-resize-repaint", table);
    let block = app.hits.markdown_tables[0].block;
    assert!(app.start_table_col_resize(block, 0, 100.0));
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste(format!("{table}\n")));
    settle(&mut app);
    assert_eq!(app.hits.markdown_tables[0].block, block);
    app.drag_table_col_resize(120.0);
    assert!(!app.table_has_custom_widths(block));
    assert!(app.start_table_col_resize(block, 0, 100.0));
    app.drag_table_col_resize(120.0);
    assert!(app.table_has_custom_widths(block));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn left_across_an_image_after_typing_to_its_right_skips_the_whole_image() {
    let image = "![图](a.png)";
    let text = format!("~~~md\n围栏内容示例\n~~~\n\n{image} 尾");
    let (mut app, dir) = live_doc("md-late-image-left", &text);
    put_caret(&mut app, image, true);
    app.start_live_editing();
    app.preview.markdown.background_only = true;
    let commit = "输入一段中文";
    app.on_ime(Ime::Commit(commit.into()));
    for _ in 0..=commit.chars().count() {
        named_key(&mut app, NamedKey::ArrowLeft);
    }
    assert_eq!(
        with_caret(&app),
        format!("~~~md\n围栏内容示例\n~~~\n\n|{image}{commit} 尾")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

//! 在解析、排版、输入不同步的窗口执行真实键盘和指针操作。
use super::*;
use plinth_editor::Command;
use winit::{event::Ime, keyboard::NamedKey};

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

fn first_task(app: &App) -> (f32, f32) {
    center(
        app.hits
            .markdown_links
            .iter()
            .find(|(_, url)| url.starts_with(crate::app::preview::markdown::laid::TASK))
            .unwrap()
            .0,
    )
}

#[test]
fn task_undo_keeps_the_same_row_in_the_viewport() {
    let prefix = "上方正文\n\n".repeat(40);
    let text = format!("{prefix}- [ ] 待办\n\n{}", "下方正文\n\n".repeat(40));
    let (mut app, dir) = live_doc("md-task-undo-view", &text);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let top = laid.top(laid.block_at_source(prefix.len() + 2).unwrap());
    app.scroll_markdown_to(top - app.preview.markdown.area.h / 2.0);
    settle(&mut app);
    let before = app.preview.markdown.scroll();
    assert!(before > 0.0 && before < app.preview.markdown.max_scroll());
    let at = first_task(&app);
    for repaint in [false, true] {
        super::click(&mut app, at);
        assert_eq!(doc_text(&app), text.replacen("[ ]", "[x]", 1));
        if repaint {
            settle(&mut app);
        }
        app.run(Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), text);
        assert!(
            (app.preview.markdown.scroll() - before).abs() <= 1.0,
            "scroll {before} -> {}",
            app.preview.markdown.scroll()
        );
        assert!((first_task(&app).1 - at.1).abs() <= 1.0);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wiki_image_uses_only_an_unambiguous_local_reference_in_this_document() {
    let dir = sample_folder("md-wiki-image");
    let path = dir.join("images.md");
    let name = "attack-rate-heatmap.png";
    let png = plinth_editor::paste::encode_png(40, 20, &[100; 40 * 20 * 4]).unwrap();
    for folder in ["images", "other"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(dir.join(folder).join(name), &png).unwrap();
    }
    let source = format!(
        "![[{name}|300]]\n\n![热力图](./images/{name})\n\n![](images/{name})\n\n![标准缺图]({name})\n\n![[缺图.png|别名]]\n"
    );
    std::fs::write(&path, &source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.contains("标准缺图") && shown.contains("缺图.png") && shown.contains("别名"),
        "{shown:?}"
    );
    assert_eq!(app.hits.markdown_images.len(), 3, "{shown:?}");
    let rect = app.hits.markdown_images[0].rect;
    assert_eq!((rect.w, rect.h), (300.0, 150.0));
    // 仅在文末新增同名引用，原先命中的首块也必须重新判定。
    app.editor.active_mut().unwrap().selection =
        plinth_core::Selection::point(source.chars().count());
    app.run(Command::Paste(format!("\n![](other/{name})\n")));
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains(name) && !shown.contains("300"), "{shown:?}");
    assert!(app.hits.markdown_images.iter().all(|i| i.rect.w < 300.0));
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(app.hits.markdown_images[0].rect.w, 300.0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn task_hit_cannot_toggle_a_new_task_at_the_same_offset() {
    let (mut app, dir) = live_doc("md-late-task", "- [ ] 旧任务\n");
    let old = first_task(&app);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste("- [ ] 新任务\n".into()));
    // 解析已经追平，命中区尚未重绘，两项恰好都在字节 2 有合法复选框。
    assert!(app.parse_markdown_inline());
    super::click(&mut app, old);
    assert_eq!(doc_text(&app), "- [ ] 新任务\n- [ ] 旧任务\n");
    settle(&mut app);
    let current = first_task(&app);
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
fn wiki_image_menu_writes_column_pixels_and_keeps_the_local_match() {
    use crate::app::input::context_menu::MenuCommand;
    let dir = sample_folder("md-wiki-image-resize");
    std::fs::create_dir_all(dir.join("images")).unwrap();
    let png = plinth_editor::paste::encode_png(80, 40, &[90; 80 * 40 * 4]).unwrap();
    std::fs::write(dir.join("images/heat.png"), png).unwrap();
    let path = dir.join("images.md");
    let source = "![[heat.png|热力图|300x100]]\n\n![原图](images/heat.png)\n";
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    app.config.markdown_content_width = Some(501);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(app.hits.markdown_images[0].rect.w, 300.0);
    for (percent, px) in [(25, 125), (50, 251), (75, 376), (100, 501), (0, 80)] {
        let at = center(app.hits.markdown_images[0].rect);
        right_click(&mut app, at);
        app.run_menu_command(MenuCommand::ImageWidth(percent));
        settle(&mut app);
        let suffix = if percent == 0 {
            String::new()
        } else {
            format!("|{px}")
        };
        assert_eq!(doc_text(&app), source.replace("|300x100", &suffix));
        assert_eq!(app.hits.markdown_images[0].block, 0);
        assert_eq!(app.hits.markdown_images[0].rect.w, px as f32);
        app.run(Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.hits.markdown_images[0].rect.h, 100.0);
    }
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

#[test]
fn tall_image_scroll_and_lightbox_use_original_pixels_in_bounded_regions() {
    use crate::app::preview::markdown::{ImageSlot, ViewerContent};
    let dir = sample_folder("md-tall-region");
    let path = dir.join("tall.png");
    let doc = dir.join("README.md");
    let (width, height) = (144, 10000);
    let data: Vec<_> = (0..height)
        .flat_map(|y| [if y % 2 == 0 { 255 } else { 0 }, 0, 0, 255].repeat(width))
        .collect();
    std::fs::write(
        &path,
        plinth_editor::paste::encode_png(width, height, &data).unwrap(),
    )
    .unwrap();
    std::fs::write(&doc, "![长图](tall.png)\n").unwrap();
    let mut app = app_with(&doc, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let path = plinth_editor::canonical_path(&path);
    let check = |app: &App| {
        let Some(ImageSlot::Ready {
            pixels, regions, ..
        }) = app.preview.markdown.images.get(&path)
        else {
            panic!("image not loaded")
        };
        assert!(pixels.is_empty());
        assert!(regions.len() <= 2);
        let r = &regions[0];
        assert!(r.pixels.height < r.size.1 / 2);
        assert!(r.pixels.rgba.as_chunks::<4>().0.iter().any(|p| p[0] == 255));
        assert!(r.pixels.rgba.as_chunks::<4>().0.iter().any(|p| p[0] == 0));
        r.origin.1
    };
    assert_eq!(check(&app), 0);
    app.preview.markdown.set_scroll(4200.0);
    settle(&mut app);
    assert!(check(&app) > 0);
    app.open_image_view(app.hits.markdown_images[0]);
    paint(&mut app);
    let view = app.preview.markdown.diagram.as_ref().unwrap();
    assert!(view.fit < 0.1);
    let from = view.fit;
    app.zoom_diagram(1.25, None);
    assert!((app.preview.markdown.diagram.as_ref().unwrap().scale() - from * 1.25).abs() < 0.001);
    app.preview.markdown.diagram.as_mut().unwrap().zoom = Some(1.0);
    app.wait_for_images();
    let ViewerContent::Image(img) = &app.preview.markdown.diagram.as_ref().unwrap().content else {
        panic!("missing lightbox")
    };
    let detail = img.rendered.as_ref().unwrap();
    assert!(detail.origin.1 > 0 && detail.pixels.height < detail.size.1 / 2);
    assert!(
        detail
            .pixels
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] == 255)
    );
    // 超出原图分辨率后继续放大仍用同一块原像素。
    let bounds = (
        detail.origin,
        detail.size,
        detail.pixels.width,
        detail.pixels.height,
    );
    assert_eq!(detail.size, (width as u32, height as u32));
    app.zoom_diagram(2.0, None);
    app.wait_for_images();
    let ViewerContent::Image(img) = &app.preview.markdown.diagram.as_ref().unwrap().content else {
        panic!("missing lightbox")
    };
    let zoomed = img.rendered.as_ref().unwrap();
    assert_eq!(
        (
            zoomed.origin,
            zoomed.size,
            zoomed.pixels.width,
            zoomed.pixels.height
        ),
        bounds
    );
    std::fs::remove_dir_all(dir).unwrap();
}

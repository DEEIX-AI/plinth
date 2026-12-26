//! 链接释放守卫、表格句柄/源码抽屉与浮层所有权。

use super::*;

#[test]
fn link_release_cannot_execute_a_different_control_after_repaint() {
    let (mut app, dir) = live_doc("md-link-release", "[原链接](#标题)\n\n# 标题\n");
    app.config.markdown_link_click = Some(plinth_config::LinkClickBehavior::Open);
    let (x, y) = center(app.hits.markdown_links[0].0);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Markdown(MarkdownDrag::Link { .. })
    ));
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
    assert!(matches!(
        app.pointer.drag,
        Drag::Markdown(MarkdownDrag::Link { .. })
    ));
    app.preview.markdown.set_scroll(dy);
    paint(&mut app);
    assert_eq!(app.markdown_link_at(x, y), Some(0));
    assert_eq!(
        app.hits.link_target(0),
        Some(&plinth_preview::note_links::LinkTarget::LocalPath(
            "target.md".into()
        ))
    );
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.editor.active().unwrap().id, id);
    super::click(&mut app, (x, y));
    assert_ne!(app.editor.active().unwrap().id, id);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn table_handle_release_cannot_click_an_insert_button_at_the_same_index() {
    use crate::app::preview::markdown::TableHover;
    use plinth_richtext::overlay::{ControlHandle, TableControl};
    let original = "前文\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
    let (mut app, dir) = live_doc("md-table-release", original);
    let start = app.hits.markdown_tables[0].range.start;
    app.preview.markdown.table_hover = Some(TableHover::ColHandle { start, col: 0 });
    paint(&mut app);
    let index = app
        .hits
        .markdown_links
        .iter()
        .enumerate()
        .find_map(|(index, (_, hit))| {
            (*hit
                == crate::app::hits::MarkdownHit::Control(ControlHandle::Table {
                    start,
                    action: TableControl::Column(0),
                }))
            .then_some(index)
        })
        .unwrap();
    assert!(app.start_table_handle_drag(index, center(app.hits.markdown_links[index].0)));
    app.preview.markdown.table_hover = Some(TableHover::InsertCol { start, at: 1 });
    paint(&mut app);
    assert_eq!(
        app.hits.control(index),
        Some(&ControlHandle::Table {
            start,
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
fn table_source_does_not_cover_scrolled_headers_and_uses_the_menu_in_narrow_windows() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use plinth_typeset::SourceBlockKind;
    use winit::{dpi::PhysicalPosition, event::MouseScrollDelta};
    let src = format!(
        "| A |{}\n| - |{}\n| B |{}\n",
        " column |".repeat(24),
        " - |".repeat(24),
        " cell |".repeat(24)
    );
    let (mut app, dir) = live_doc("md-table-source-menu", &src);
    app.panels.sidebar.visible = false;
    for w in [1280., 600.] {
        app.frame.renderer = Some(Renderer::offscreen_with_glyphs(
            w,
            650.,
            1.,
            Palette::for_dark(false).frame_bg,
            shared_default_glyphs(),
        ));
        app.measure_fonts();
        app.relayout();
        settle(&mut app);
        let visible = app.hits.markdown_tables[0].visible;
        let before = visible.h;
        app.on_mouse_move(visible.x + 20., visible.y + 20.);
        paint(&mut app);
        let bar = app.hits.markdown_table_bar.unwrap();
        app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            -160., 0.,
        )));
        paint(&mut app);
        assert!(app.markdown_table_scroll(bar.key) > 0.);
        let visible = app.hits.markdown_tables[0].visible;
        assert_eq!(visible.h, before);
        app.on_mouse_move(visible.x + 20., visible.y + 20.);
        paint(&mut app);
        let btn = app
            .hits
            .markdown_source_buttons
            .iter()
            .find(|b| b.target.kind == SourceBlockKind::Table);
        if w > 1000. {
            let rect = btn.unwrap().rect;
            assert!(rect.x >= visible.right());
            assert!(app.table_cell_at(rect.x + 5., rect.y + 5.).is_none());
            app.on_mouse_move(rect.x + 3., rect.y + 4.);
            paint(&mut app);
            assert!(
                app.hits
                    .markdown_source_buttons
                    .iter()
                    .any(|b| b.rect == rect)
            );
            super::click(&mut app, center(rect));
            settle(&mut app);
            let (x, y) = center(rect);
            let close = app.source_button_at(x, y).unwrap();
            assert_eq!(close.button, crate::app::hits::SourceButtonKind::Close);
            assert_eq!(close.rect, rect);
            assert!(close.target.rect.y >= visible.bottom());
            super::click(&mut app, center(rect));
            settle(&mut app);
            assert!(app.preview.markdown.session.drawer.open.is_none());
            let hit = &app.hits.markdown_tables[0];
            let divider = plinth_richtext::table::col_boundaries(hit)
                .into_iter()
                .find(|x| *x > visible.x + 15. && *x < visible.right() - 15.)
                .unwrap();
            let (block, col) = app.table_col_resize_at(divider, visible.y + 16.).unwrap();
            assert!(app.start_table_col_resize(block, col, divider));
            app.drag_table_col_resize(divider + 25.);
            app.finish_table_col_resize();
            assert!(app.table_has_custom_widths(block));
            app.reset_table_col_widths(block);
        } else {
            assert!(btn.is_none(), "{visible:?}");
            let menu = app
                .hits
                .markdown_links
                .iter()
                .find(|(_, hit)| {
                    matches!(
                        hit,
                        crate::app::hits::MarkdownHit::Control(
                            plinth_richtext::overlay::ControlHandle::Table {
                                action: plinth_richtext::overlay::TableControl::Menu,
                                ..
                            }
                        )
                    )
                })
                .unwrap()
                .0;
            super::click(&mut app, center(menu));
            paint(&mut app);
            assert!(
                app.overlays
                    .context_menu
                    .as_ref()
                    .unwrap()
                    .entries
                    .iter()
                    .any(|e| matches!(
                        e,
                        MenuEntry::Item(MenuCommand::Table("source-table"), true)
                    ))
            );
            let delayed = app.overlays.context_menu.clone();
            app.run_menu_command(MenuCommand::Table("source-table"));
            settle(&mut app);
            let open = app
                .hits
                .markdown_source_targets
                .iter()
                .find(|t| t.drawer_open)
                .unwrap();
            assert!(open.rect.y >= visible.bottom());
            assert_eq!(open.preview_rect.unwrap().y, visible.y);
            named_key(&mut app, NamedKey::Escape);
            settle(&mut app);
            assert_eq!(doc_text(&app), src);
            app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
            app.run(Command::Paste("前文\n\n".into()));
            assert!(app.parse_markdown_inline());
            app.overlays.context_menu = delayed;
            app.run_menu_command(MenuCommand::Table("source-table"));
            assert!(app.preview.markdown.session.drawer.open.is_none());
            app.run(Command::Undo);
            settle(&mut app);
        }
    }
    assert_eq!(doc_text(&app), src);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn badge_triggers_reclaim_overlay_ownership_and_reject_stale_keys() {
    use crate::app::input::context_menu::{
        ContextMenu, MenuCommand, MenuEntry, MenuTarget, TableMenuKind,
    };
    use plinth_richtext::overlay::{ActiveOverlay, ControlOverlay};
    use winit::keyboard::{Key, NamedKey};

    let md = "> [!NOTE]\n> body\n\n| a | b |\n|---|---|\n| c | d |\n\n```rust\nlet x = 1;\n```\n";
    let (mut app, dir) = live_doc("md-badge-overlay-ownership", md);
    paint(&mut app);

    let doc_id = app.editor.active().unwrap().id;
    let doc_rev = app.editor.active().unwrap().revision;
    let table = app.hits.markdown_tables[0].clone();
    app.preview.markdown.table_selection = Some(crate::app::preview::markdown::TableSelection {
        doc: doc_id,
        revision: doc_rev,
        block: table.block,
        range: table.range.clone(),
        anchor: (0, 0),
        focus: (0, 0),
    });
    app.overlays.context_menu = Some(ContextMenu {
        target: MenuTarget::TableHandle {
            version: app.hits.markdown_version.unwrap(),
            block: table.block,
            range: table.range.clone(),
            kind: TableMenuKind::Table,
        },
        entries: vec![MenuEntry::Item(MenuCommand::Table("delete"), true)],
        popup: None,
    });
    app.activate_markdown_control(ControlOverlay::Menu, false);
    app.preview.markdown.toolbar = Some((doc_id, plinth_core::Selection::new(0, 2)));
    assert!(app.selection_toolbar().is_none());

    // 徽标触发（代码块语言）清空之前的菜单、选区浮层与表格选区，并成为单一所有者。
    let fence_byte = md.find("```rust").unwrap();
    app.open_code_language_picker(fence_byte, plinth_render::Rect::new(10.0, 10.0, 40.0, 20.0));
    assert!(app.overlays.context_menu.is_none());
    assert!(app.preview.markdown.table_selection.is_none());
    assert!(app.preview.markdown.toolbar.is_none());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::Trigger(_)
    ));

    paint(&mut app);
    assert!(app.hits.suggest_card().is_some());

    // 若文档版本已变化而候选帧未刷新，`suggest_key` 不得盗用旧候选提交。
    app.run(plinth_editor::Command::Insert("!".into()));
    assert!(!app.suggest_key(&Key::Named(NamedKey::Enter)));

    // 若控制浮层接管所有权，即使画面上仍有旧卡片矩形，也不得由 suggest_key 处理按键。
    app.activate_markdown_control(ControlOverlay::Menu, false);
    assert!(!app.suggest_key(&Key::Named(NamedKey::Enter)));
    assert!(app.selection_toolbar().is_none());

    // 撤销测试用插入以恢复合法的 Callout 首行，再验证 Callout 徽标改为打开系统/浮层菜单，
    // 同样清掉旧选区与触发浮层并接管控制所有权。
    app.run(plinth_editor::Command::Undo);
    app.preview.markdown.table_selection = Some(crate::app::preview::markdown::TableSelection {
        doc: doc_id,
        revision: app.editor.active().unwrap().revision,
        block: table.block,
        range: table.range,
        anchor: (0, 0),
        focus: (0, 0),
    });
    app.preview.markdown.toolbar = Some((doc_id, plinth_core::Selection::new(0, 2)));
    app.open_callout_picker(0, plinth_render::Rect::new(10.0, 10.0, 40.0, 20.0));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::CalloutKind { .. })
    ));
    assert!(app.preview.markdown.table_selection.is_none());
    assert!(app.preview.markdown.toolbar.is_none());
    assert!(app.hits.suggest_card().is_none());
    assert!(matches!(
        app.preview.markdown.session.overlays.active,
        ActiveOverlay::Control(control) if control.kind == ControlOverlay::Menu
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

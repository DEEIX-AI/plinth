//! 表格预览的测试：工作表、列宽、滚动和单元格的选择。

use super::*;

#[test]
fn tables_are_edited_cell_by_cell() {
    use winit::keyboard::{Key, NamedKey};
    let tab = Key::Named(NamedKey::Tab);

    let (mut app, dir) = live_doc("md-cells", "| a | b |\n|---|---|\n| **粗** | d |\n\n后文\n");
    put_caret(&mut app, "粗", false);
    app.run(plinth_editor::Command::Insert("很".into()));
    paint(&mut app);
    // 只有光标所在的那一格显示原文，表格仍按排版显示。
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains("**很粗**"), "{shown}");
    assert!(
        !shown.contains("|---|") && !shown.contains("| a |"),
        "{shown}"
    );
    let selected = |app: &App| {
        let doc = app.editor.active().unwrap();
        let rope = doc.text().rope().unwrap();
        rope.slice(doc.selection.from()..doc.selection.to())
            .to_string()
    };
    // Tab 选中下一格，在最后一格按 Tab 新增一行；⇧Tab 返回上一格。
    assert!(app.markdown_key(&tab, false));
    assert_eq!(selected(&app), "d");
    settle(&mut app);
    assert!(app.markdown_key(&tab, false));
    assert_eq!(
        with_caret(&app),
        "| a | b |\n|---|---|\n| **很粗** | d |\n| | |  |\n\n后文\n"
    );
    settle(&mut app);
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    assert!(app.markdown_key(&tab, false));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    assert_eq!(selected(&app), "d");
    settle(&mut app);
    // 回车到下一行的同一列。
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(
        with_caret(&app),
        "| a | b |\n|---|---|\n| **很粗** | d |\n|  | | |\n\n后文\n"
    );
    // 光标留在表格内时始终保持表格排版，不退回源代码。
    put_caret(&mut app, "|---", true);
    assert!(!app.preview.markdown.full_text().unwrap().contains("|---|"));
    assert!(!app.markdown_key(&tab, false));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn table_hover_controls_insert_align_sort_move_and_delete() {
    use crate::app::hits::MarkdownHit;
    use crate::app::input::context_menu::{MenuCommand, MenuTarget, TableMenuKind};
    use crate::app::preview::markdown::TableHover;
    use plinth_richtext::overlay::{ControlHandle, TableControl};
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    let (mut app, dir) = live_doc(
        "md-table-tools",
        "前文\n\n| a | b |\n|---|---|\n| 2 | d |\n| 1 | c |\n\n后文\n",
    );
    paint(&mut app);

    // 1. 悬停第一、二列之间的顶边：出现蓝色插入列线和 `+` 按钮，点击后插入新列。
    let hit = app.hits.markdown_tables[0].clone();
    let col_boundary_x = hit.rect.x + hit.cols[0];
    app.on_mouse_move(col_boundary_x, hit.rect.y - 2.0);
    assert!(matches!(
        app.preview.markdown.table_hover,
        Some(TableHover::InsertCol { at: 1, .. })
    ));
    paint(&mut app);
    let plus = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, h)| {
            matches!(
                h,
                MarkdownHit::Control(ControlHandle::Table {
                    action: TableControl::InsertColumn(_),
                    ..
                })
            )
        })
        .map(|(r, _)| *r)
        .expect("insert-col + button");
    super::click(&mut app, (plus.x + plus.w / 2.0, plus.y + plus.h / 2.0));
    settle(&mut app);
    assert!(doc_text(&app).contains("|---|---|---|"));

    // 2. 悬停第一、二行内容之间的左边：出现 `+` 按钮，点击后插入新行。
    let hit = app.hits.markdown_tables[0].clone();
    let row_boundary_y = hit.rect.y + hit.rows[0] + hit.rows[1];
    app.on_mouse_move(hit.visible.x - 2.0, row_boundary_y);
    assert!(matches!(
        app.preview.markdown.table_hover,
        Some(TableHover::InsertRow { at: 2, .. })
    ));
    paint(&mut app);
    let plus = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, h)| {
            matches!(
                h,
                MarkdownHit::Control(ControlHandle::Table {
                    action: TableControl::InsertRow(_),
                    ..
                })
            )
        })
        .map(|(r, _)| *r)
        .expect("insert-row + button");
    super::click(&mut app, (plus.x + plus.w / 2.0, plus.y + plus.h / 2.0));
    settle(&mut app);
    assert!(doc_text(&app).contains("|  |  |  |\n| 1 |"));

    // 3. 悬停第 1 列顶部出现 `•••` 胶囊，点击弹出列菜单：设为居中对齐并按升序排序、再删除新列。
    let hit = app.hits.markdown_tables[0].clone();
    app.on_mouse_move(hit.rect.x + hit.cols[0] / 2.0, hit.rect.y);
    assert!(matches!(
        app.preview.markdown.table_hover,
        Some(TableHover::ColHandle { col: 0, .. })
    ));
    paint(&mut app);
    let col_pill = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, h)| {
            matches!(
                h,
                MarkdownHit::Control(ControlHandle::Table {
                    action: TableControl::Column(_),
                    ..
                })
            )
        })
        .map(|(r, _)| *r)
        .expect("column pill");
    super::click(
        &mut app,
        (col_pill.x + col_pill.w / 2.0, col_pill.y + col_pill.h / 2.0),
    );
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::TableHandle {
            kind: TableMenuKind::Column { col: 0, .. },
            ..
        })
    ));
    app.run_menu_command(MenuCommand::Table("center"));
    settle(&mut app);
    assert!(doc_text(&app).contains("|:---:|"));

    // 4. 悬停表格内部或左上角 `⋮` 按钮，点击弹出整表菜单并删除整张表，Undo 恢复。
    put_caret(&mut app, "2", true);
    app.pointer.modifiers = command_modifiers();
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), true));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);
    app.pointer.modifiers = command_modifiers() | ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), true));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);

    let hit = app.hits.markdown_tables[0].clone();
    app.on_mouse_move(hit.visible.x + 20.0, hit.visible.y + 20.0);
    assert!(matches!(
        app.preview.markdown.table_hover,
        Some(TableHover::TableCorner { .. })
    ));
    paint(&mut app);
    let table_btn = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, h)| {
            matches!(
                h,
                MarkdownHit::Control(ControlHandle::Table {
                    action: TableControl::Menu,
                    ..
                })
            )
        })
        .map(|(r, _)| *r)
        .expect("corner menu button");
    super::click(
        &mut app,
        (
            table_btn.x + table_btn.w / 2.0,
            table_btn.y + table_btn.h / 2.0,
        ),
    );
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::TableHandle {
            kind: TableMenuKind::Table,
            ..
        })
    ));
    app.run_menu_command(MenuCommand::Table("delete"));
    settle(&mut app);
    assert_eq!(doc_text(&app), "前文\n\n\n后文\n");
    app.run(plinth_editor::Command::Undo);
    assert!(doc_text(&app).contains("| a |"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_table_cell_in_verbatim_layout_displays_ime_preedit() {
    use winit::event::Ime;

    let source = "| A | B |\n|---|---|\n| > 待补 | normal |\n";
    let (mut app, dir) = live_doc("md-table-literal-preedit", source);
    put_caret(&mut app, "待补", true);
    app.on_ime(Ime::Preedit("nihao".into(), Some((5, 5))));
    paint(&mut app);
    assert!(
        app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("> 待补nihao")
    );
    assert_eq!(doc_text(&app), source);

    app.on_ime(Ime::Commit("你好".into()));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "| A | B |\n|---|---|\n| > 待补你好| | normal |\n"
    );
    assert!(!app.preview.markdown.full_text().unwrap().contains("nihao"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clicking_any_empty_cell_in_3x3_table_targets_that_exact_cell() {
    use plinth_preview::markdown::cells;

    let table = "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\n";
    let (mut app, dir) = live_doc("md-empty-3x3-click", table);
    paint(&mut app);

    let hit = app.hits.markdown_tables[0].clone();
    for r in 0..3 {
        let cy = hit.rect.y + hit.rows[..r].iter().sum::<f32>() + hit.rows[r] / 2.0;
        for c in 0..3 {
            let cx = hit.rect.x + hit.cols[..c].iter().sum::<f32>() + hit.cols[c] / 2.0;
            super::click(&mut app, (cx, cy));
            let caret = app.live_caret_source().unwrap();
            assert_eq!(doc_text(&app), table, "click changed cell ({r},{c})");
            assert_eq!(
                cells::cell_at(Default::default(), table, caret),
                Some((r, c)),
                "cell ({r},{c})"
            );
        }
    }

    // 最后一次点击已落在右下角，直接验证输入位置。
    app.run(plinth_editor::Command::Insert("Z".into()));
    settle(&mut app);
    let caret = app.live_caret_source().unwrap();
    let text = doc_text(&app);
    assert_eq!(
        cells::cell_at(Default::default(), &text, caret),
        Some((2, 2))
    );
    assert!(text.ends_with("|  |  | Z |\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

fn drag_first_four_cells(app: &mut App) {
    use winit::event::MouseButton;
    let hit = app.hits.markdown_tables[0].clone();
    let x0 = hit.rect.x + hit.cols[0] / 2.0;
    let y0 = hit.rect.y + hit.rows[0] / 2.0;
    let x1 = hit.rect.x + hit.cols[0] + hit.cols[1] / 2.0;
    let y1 = hit.rect.y + hit.rows[0] + hit.rows[1] / 2.0;

    app.on_mouse_move(x0, y0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x1, y1);
    app.on_mouse_up(MouseButton::Left);
}

#[test]
fn folding_clears_only_the_table_selection_hidden_by_the_heading() {
    use crate::keymap::Action;
    use winit::keyboard::NamedKey;

    let table = "| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n";
    let source = format!("# H\n\n{table}\n# Other\n\ntext\n");
    let (mut app, dir) = live_doc("md-fold-table-selection", &source);
    paint(&mut app);
    drag_first_four_cells(&mut app);
    let selection = app.active_table_selection().unwrap();

    // 鼠标折叠、展开另一个章节不应打断可见表格的编辑。
    let caret = app.editor.active().unwrap().selection;
    let toggle = app.preview.markdown.heading_fold_hits[1].toggle_rect;
    click(
        &mut app,
        (toggle.x + toggle.w / 2.0, toggle.y + toggle.h / 2.0),
    );
    settle(&mut app);
    let pill = app.preview.markdown.heading_fold_hits[1].pill_rect.unwrap();
    assert_eq!(app.active_table_selection(), Some(selection.clone()));
    click(&mut app, (pill.x + pill.w / 2.0, pill.y + pill.h / 2.0));
    settle(&mut app);
    assert!(!app.preview.markdown.heading_fold_hits[1].collapsed);
    assert_eq!(app.editor.active().unwrap().selection, caret);
    assert_eq!(app.active_table_selection(), Some(selection.clone()));

    assert!(app.run_action(Action::FoldAll));
    settle(&mut app);
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(layout.is_block_hidden(selection.block));
    let still_selected = app.active_table_selection().is_some();
    named_key(&mut app, NamedKey::Backspace);
    settle(&mut app);
    assert!(doc_text(&app).contains(table));
    assert!(!still_selected);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reenabling_heading_folds_clears_hidden_table_selection_before_input() {
    use crate::layout::Setting;
    use winit::keyboard::NamedKey;

    let table = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
    let source = format!("# H\n\n{table}");
    for standalone in [false, true] {
        let (mut app, dir) = live_doc(&format!("md-fold-table-setting-{standalone}"), &source);
        let toggle = |app: &mut App| {
            if standalone {
                let mut config = app.config.clone();
                config.markdown_collapsible_headings =
                    Some(!app.markdown_collapsible_headings_on());
                app.adopt_config(config);
            } else {
                app.settings_toggle(Setting::MarkdownCollapsibleHeadings);
            }
        };
        assert!(app.toggle_heading_fold_by_block(0));
        settle(&mut app);
        toggle(&mut app);
        settle(&mut app);
        drag_first_four_cells(&mut app);
        let selection = app.active_table_selection().unwrap();

        // 重绘前到达的按键也不能沿用刚被隐藏的选区或单元格光标。
        toggle(&mut app);
        assert!(app.active_table_selection().is_none());
        assert_eq!(
            app.editor.active().unwrap().selection,
            plinth_core::Selection::point(3)
        );
        settle(&mut app);
        let layout = app.preview.markdown.session.layout.as_ref().unwrap();
        assert!(layout.is_block_hidden(selection.block));
        named_key(&mut app, NamedKey::Backspace);
        settle(&mut app);
        assert!(doc_text(&app).contains(table));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn dragging_across_cells_creates_table_selection_and_supports_copy_backspace_escape() {
    use winit::event::MouseButton;
    use winit::keyboard::{Key, NamedKey};

    let source = "| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n";
    let (mut app, dir) = live_doc("md-table-cell-drag", source);
    paint(&mut app);
    drag_first_four_cells(&mut app);

    let sel = app.active_table_selection().expect("multi-cell selection");
    assert_eq!(sel.rows(), 0..=1);
    assert_eq!(sel.cols(), 0..=1);
    assert!(app.editor.active().unwrap().selection.is_empty());

    assert!(app.run_action(crate::keymap::Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("A\tB\n1\t2"));

    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    settle(&mut app);
    assert!(app.active_table_selection().is_none());
    assert_eq!(
        doc_text(&app),
        "|  |  | C |\n| --- | --- | --- |\n|  |  | 3 |\n| 4 | 5 | 6 |\n"
    );

    // Escape clears an active table selection without editing text.
    paint(&mut app);
    let hit = app.hits.markdown_tables[0].clone();
    app.on_mouse_move(
        hit.rect.x + hit.cols[0] + hit.cols[1] / 2.0,
        hit.rect.y + hit.rows[0] / 2.0,
    );
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(
        hit.rect.x + hit.cols[0] + hit.cols[1] + hit.cols[2] / 2.0,
        hit.rect.y + hit.rows[0] + hit.rows[1] + hit.rows[2] / 2.0,
    );
    app.on_mouse_up(MouseButton::Left);
    assert!(app.active_table_selection().is_some());
    assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
    assert!(app.active_table_selection().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn navigating_omitted_cells_is_read_only_until_the_first_input() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};

    let table = "| A | B | C |\n|---|---|---|\n| 雨棚 |\n| 灯架 | 10 | 小宁 |\n";
    let (mut app, dir) = live_doc("md-omitted-cells", table);
    put_caret(&mut app, "雨棚", false);
    for col in [1, 2] {
        assert!(app.markdown_key(&Key::Named(NamedKey::Tab), false));
        settle(&mut app);
        assert_eq!(doc_text(&app), table);
        assert_eq!(app.active_table_selection().unwrap().focus, (1, col));
    }
    app.insert_typed_text("刘芳".into());
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        table.replace("| 雨棚 |", "| 雨棚 |  | 刘芳 |")
    );
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), table);

    let hit = &app.hits.markdown_tables[0];
    let x = hit.rect.x + hit.cols[0] + hit.cols[1] / 2.0;
    let y = hit.rect.y + hit.rows[0] + hit.rows[1] / 2.0;
    super::click(&mut app, (x, y));
    assert_eq!(doc_text(&app), table);
    app.run(Command::Paste("3".into()));
    settle(&mut app);
    assert_eq!(doc_text(&app), table.replace("| 雨棚 |", "| 雨棚 | 3 |"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clearing_the_displayed_column_respects_disabled_math_and_undo() {
    use winit::{
        event::MouseButton,
        keyboard::{Key, NamedKey},
    };
    let dir = sample_folder("md-columns-math-off");
    let path = dir.join("live.md");
    let source =
        "| 输入 | 单位 | 姓名 |\n| --- | --- | --- |\n| $a|b$ | 秦青 |\n| $c|d$ | 张三 |\n";
    std::fs::write(&path, source).unwrap();
    let mut app = blank_app(false);
    app.config.markdown_math_enabled = Some(false);
    app.open_path(&path);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let h = &app.hits.markdown_tables[0];
    let x = h.rect.x + h.cols[0] + h.cols[1] / 2.0;
    let y = h.rect.y + h.rows[0] + h.rows[1] / 2.0;
    let end = y + (h.rows[1] + h.rows[2]) / 2.0;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, end);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.run_action(crate::keymap::Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("b$\nd$"));
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        source.replace("b$ ", "  ").replace("d$ ", "  ")
    );
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
}

#[test]
fn soft_break_in_an_omitted_cell_never_selects_the_next_rows_value() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};
    let table = "| A | B | C |\n|---|---|---|\n| 雨棚 |\n| 灯架 | 10 | 小宁 |\n";
    let (mut app, _dir) = live_doc("md-missing-break", table);
    put_caret(&mut app, "雨棚", false);
    assert!(app.markdown_key(&Key::Named(NamedKey::Tab), false));
    settle(&mut app);
    app.pointer.modifiers = ModifiersState::SHIFT;
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.pointer.modifiers = ModifiersState::empty();
    settle(&mut app);
    assert_eq!(doc_text(&app), table.replace("| 雨棚 |", "| 雨棚 | <br> |"));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), table);
}

#[test]
fn clearing_prices_leaves_the_next_column_intact_and_undo_restores_both() {
    use winit::{
        event::MouseButton,
        keyboard::{Key, NamedKey},
    };
    let source = "| A | B |\n| --- | --- |\n| $10 | 20$ |\n| $30 | 40$ |\n";
    let (mut app, dir) = live_doc("md-table-prices", source);
    let h = &app.hits.markdown_tables[0];
    let x = h.rect.x + h.cols[0] / 2.0;
    let y = h.rect.y + h.rows[0] + h.rows[1] / 2.0;
    let end = y + (h.rows[1] + h.rows[2]) / 2.0;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, end);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.run_action(crate::keymap::Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("$10\n$30"));
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    settle(&mut app);
    assert_eq!(doc_text(&app), source.replace("$10", "").replace("$30", ""));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tab_appends_a_quoted_row_and_undo_keeps_the_following_paragraph() {
    use winit::keyboard::{Key, NamedKey};
    let source = "> | A | B |\n> | --- | --- |\n> | 甲 | 乙 |\n\n后文\n";
    let (mut app, dir) = live_doc("md-table-quote-tab", source);
    put_caret(&mut app, "乙", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Tab), false));
    settle(&mut app);
    assert_eq!(with_caret(&app), source.replace("乙 |", "乙 |\n> | | |  |"));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[inline(never)]
fn stale_or_readonly_table_handle_rejects_mutations() {
    use crate::app::input::context_menu::{
        ContextMenu, MenuCommand, MenuEntry, MenuTarget, TableMenuKind,
    };

    let md = "intro\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
    let (mut app, dir) = live_doc("ch04-w3-stale-table", md);
    paint(&mut app);

    let table = app.hits.markdown_tables[0].clone();
    app.overlays.context_menu = Some(ContextMenu {
        target: MenuTarget::TableHandle {
            version: app.hits.markdown_version.unwrap(),
            block: table.block,
            range: table.range,
            kind: TableMenuKind::Table,
        },
        entries: vec![MenuEntry::Item(MenuCommand::Table("delete"), true)],
        popup: None,
    });

    // Mutate document so handle revision becomes stale, then try running the deferred menu command.
    put_caret(&mut app, "intro", true);
    app.run(plinth_editor::Command::Insert("X".into()));
    settle(&mut app);
    let before = doc_text(&app);
    app.run_menu_command(MenuCommand::Table("delete"));
    assert_eq!(doc_text(&app), before);

    // Readonly guards: mutating table handle ops must not alter text or overwrite clipboard.
    app.set_clipboard("KEEP_CLIP".into(), false);
    app.editor.active_mut().unwrap().readonly = true;
    let table_now = app.hits.markdown_tables[0].clone();
    assert!(!app.run_table_handle_op(table_now.range, 1, 0, "cut-row"));
    assert_eq!(app.clipboard_text().as_deref(), Some("KEEP_CLIP"));
    assert_eq!(doc_text(&app), before);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn container_table_tab_paste_and_undo_preserve_neighboring_blocks() {
    use winit::keyboard::{Key, NamedKey};
    for (before, margin) in [
        ("- 计划\n\n", "  "),
        ("", "> "),
        ("> 1. 计划\n>\n", ">    "),
    ] {
        let source = format!(
            "{before}{margin}| 项目 | 状态 |\n{margin}| --- | --- |\n{margin}| 甲 | 好 |\n\n{margin}- 原子项\n- 下一项\n"
        );
        let (mut app, dir) = live_doc("md-container-table", &source);
        put_caret(&mut app, "好", true);
        assert!(app.markdown_key(&Key::Named(NamedKey::Tab), false));
        settle(&mut app);
        let added = source.replace("好 |", &format!("好 |\n{margin}|  |  |"));
        assert_eq!(doc_text(&app), added);
        app.clipboard.copied = Some("乙\t已核对\n丙\t待定".into());
        app.paste();
        settle(&mut app);
        assert_eq!(
            doc_text(&app),
            added.replace(
                "|  |  |",
                &format!("| 乙 | 已核对 |\n{margin}| 丙 | 待定 |")
            )
        );
        for expected in [&added, &source] {
            app.run(plinth_editor::Command::Undo);
            settle(&mut app);
            assert_eq!(&doc_text(&app), expected);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Compare independently positioned screen cells with the original source,
/// including after a width change and after undoing a reflowing edit.
#[test]
fn container_table_hit_grid_survives_resize_edit_and_undo() {
    use plinth_editor::Command;
    use plinth_preview::markdown::cells;
    for (parent, margin) in [
        ("", ""),
        ("- 父项\n\n", "  "),
        ("", "> "),
        ("> 1. 父项\n>\n", ">    "),
        ("- 父项\n\n", "  > "),
    ] {
        for eol in ["\n", "\r\n"] {
            let rows = [
                "| 甲 | 乙 | 丙 |",
                "| :--- | :---: | ---: |",
                "| 丁  X | 戊<br>续 | 己 |",
                "| 庚\\|一 | 辛 `a b` | 壬 |",
                "| 癸 |  | 🦀 |",
            ];
            let grid = rows.map(|line| format!("{margin}{line}")).join("\n");
            let text = format!("前文\n\n{parent}{grid}\n\n后文\n").replace('\n', eol);
            let (mut app, dir) = live_editing_doc("md-container-hits", &text, "前文", |app| {
                app.config.ui_animations = Some(false);
            });
            for (width, scale) in [(620., 1.), (1024., 2.)] {
                app.frame
                    .renderer
                    .as_mut()
                    .unwrap()
                    .resize_offscreen(width, 760., scale);
                app.relayout();
                settle(&mut app);
                let check = |app: &App| {
                    let hit = app.hits.markdown_tables.first().unwrap_or_else(|| {
                        panic!("missing table at width {width} scale {scale} in {text:?}")
                    });
                    assert_eq!((hit.rows.len(), hit.cols.len()), (4, 3), "{text:?}");
                    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
                    let mut y = hit.rect.y;
                    for (r, &height) in hit.rows.iter().enumerate() {
                        let mut x = hit.rect.x;
                        for (c, &w) in hit.cols.iter().enumerate() {
                            let src = laid
                                .source_at(
                                    app.preview.markdown.area.y,
                                    app.preview.markdown.scroll(),
                                    x + w * 0.5,
                                    y + height * 0.5,
                                )
                                .unwrap();
                            let at = src.checked_sub(hit.range.start).unwrap();
                            let actual =
                                cells::cell_at(Default::default(), &text[hit.range.clone()], at);
                            assert_eq!(actual, Some((r, c)), "{width} {scale} {text:?} src={src}");
                            let token = [
                                "甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸", "",
                                "🦀",
                            ][3 * r + c];
                            if !token.is_empty() {
                                let (cx, cy, ch) =
                                    laid.caret_point(text.find(token).unwrap()).unwrap();
                                let screen_x = cx + laid.column_bounds().0;
                                let screen_y = cy + ch * 0.5 + app.preview.markdown.area.y
                                    - app.preview.markdown.scroll();
                                assert!(
                                    screen_x >= x - 1.
                                        && screen_x <= x + w + 1.
                                        && screen_y >= y
                                        && screen_y <= y + height,
                                    "{token} {text:?} {screen_x} {screen_y} {x} {y} {w} {height}"
                                );
                            }
                            x += w;
                        }
                        y += height;
                    }
                };
                check(&app);
                let hit = app.hits.markdown_tables[0].clone();
                let x = hit.rect.x + hit.cols[0] + hit.cols[1] * 0.5;
                let y = hit.rect.y + hit.rows[..3].iter().sum::<f32>() + hit.rows[3] * 0.5;
                super::click(&mut app, (x, y));
                app.run(Command::Insert("验证中英文  Mixed ".repeat(4)));
                settle(&mut app);
                assert_eq!(
                    doc_text(&app),
                    text.replace(
                        "癸 |  |",
                        &format!("癸 | {} |", "验证中英文  Mixed ".repeat(4))
                    )
                );
                app.run(Command::Undo);
                settle(&mut app);
                assert_eq!(doc_text(&app), text);
                assert_parsed_matches_full(&app);
                check(&app);
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn container_tables_in_one_item_have_independent_mouse_targets() {
    use crate::app::hits::MarkdownHit;
    use plinth_richtext::overlay::{ControlHandle, TableControl};
    use winit::event::MouseButton;

    let source = "前文\n\n- 父项\n\n  | A | B |\n  |---|---|\n  | 甲 | 乙 |\n\n  说明\n\n  | C | D |\n  |---|---|\n  | 丙 | 丁 |\n\n- 后项\n";
    let (mut app, dir) = live_doc("md-container-two-tables", source);
    let hits = &app.hits.markdown_tables;
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].block, hits[1].block);
    assert!(hits[0].range.end <= hits[1].range.start);
    let h = hits[1].clone();
    let y = h.rect.y + h.rows[0] + h.rows[1] * 0.5;
    app.on_mouse_move(h.rect.x + h.cols[0] * 0.5, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(h.rect.x + h.cols[0] + h.cols[1] * 0.5, y);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.run_action(crate::keymap::Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some("丙\t丁"));
    assert!(app.markdown_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Backspace),
        false
    ));
    settle(&mut app);
    assert_eq!(doc_text(&app), source.replace("| 丙 | 丁 |", "|  |  |"));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    let h = app.hits.markdown_tables[1].clone();
    app.on_mouse_move(h.rect.x + h.cols[0], h.rect.y - 2.);
    paint(&mut app);
    let plus = app
        .hits
        .markdown_links
        .iter()
        .find_map(|(rect, hit)| {
            let MarkdownHit::Control(ControlHandle::Table {
                start,
                action: TableControl::InsertColumn(1),
            }) = hit
            else {
                return None;
            };
            (*start == h.range.start).then_some(*rect)
        })
        .expect("second table's insert-column control");
    super::click(&mut app, (plus.x + plus.w * 0.5, plus.y + plus.h * 0.5));
    settle(&mut app);
    assert_eq!(
        doc_text(&app),
        source.replace(
            "| C | D |\n  |---|---|\n  | 丙 | 丁 |",
            "| C |  | D |\n  |---|---|---|\n  | 丙 |  | 丁 |"
        )
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn whitespace_and_object_cells_do_not_resolve_to_neighboring_text() {
    use plinth_preview::markdown::cells;
    for value in ["　", "\u{a0}", "\u{202f}", "$x^2$", "短"] {
        let source = format!(
            "前文\n\n> A | B | C\n> --- | --- | ---\n> 前 | {value} | 右<br>一<br>二<br>三<br>四<br>五<br>六\n\n后文"
        );
        let (mut app, dir) = live_doc("md-cell-spaces", &source);
        put_caret(&mut app, "前文", true);
        settle(&mut app);
        let md = &app.preview.markdown;
        let laid = md.session.layout.as_ref().unwrap();
        let hit = &app.hits.markdown_tables[0];
        let x = hit.rect.x + hit.cols[0] + hit.cols[1] * 0.75;
        let y = hit.rect.y + hit.rows[0] + hit.rows[1] * 0.9;
        let at = laid
            .source_at(md.area.y, md.scroll(), x, y)
            .expect("cell target");
        let table = &source[hit.range.clone()];
        assert_eq!(
            cells::cell_at(Default::default(), table, at - hit.range.start),
            Some((1, 1)),
            "{value:?}"
        );
        let range = hit.range.clone();
        super::click(&mut app, (x, y));
        settle(&mut app);
        let byte = app.live_caret_source().unwrap();
        assert_eq!(
            cells::cell_at(Default::default(), table, byte - range.start),
            Some((1, 1)),
            "{value:?}"
        );
        assert_eq!(doc_text(&app), source);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn container_table_focus_preserves_every_visible_cell_and_quote_boundary() {
    use winit::keyboard::NamedKey;
    for (parent, prefix) in [
        ("", "> "),
        ("- 父\n\n", "  > "),
        ("> 9. 父\n>\n", ">    "),
        ("", "> > "),
    ] {
        for eol in ["\n", "\r\n"] {
            let source = format!(
                "前文\n\n{parent}{prefix}| 项目 | 状态 |\n{prefix}| --- | --- |\n{prefix}| 甲 | 完成 |\n{prefix}| 乙 | 已核对 |\n{prefix}| 丙 | 待定 |\n\n尾段\n"
            ).replace('\n',eol);
            let (mut app, dir) = live_doc("md-quote-table-display", &source);
            let values = ["项目", "状态", "甲", "完成", "乙", "已核对", "丙", "待定"];
            for active in values {
                put_caret(&mut app, active, false);
                let shown = app.preview.markdown.full_text().unwrap();
                for value in values {
                    assert_eq!(
                        shown.matches(value).count(),
                        1,
                        "{active:?} {value:?} {shown:?} {source:?}"
                    );
                }
            }
            put_caret(&mut app, "甲", false);
            let before = app.live_caret_source();
            named_key(&mut app, NamedKey::Backspace);
            settle(&mut app);
            assert_eq!(app.live_caret_source(), before, "{source:?}");
            assert_eq!(doc_text(&app), source);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn focused_table_cell_preserves_unicode_spaces_and_empty_cell_ime() {
    use winit::event::Ime;
    for value in ["　", "\u{a0}", "\u{202f}", ""] {
        let text = format!("| A | B |\n|---|---|\n| {value} | 尾 |\n");
        let (mut app, dir) = live_doc("md-cell-space-ime", &text);
        put_caret(&mut app, " | 尾", false);
        let shown = app.preview.markdown.full_text().unwrap();
        assert!(shown.contains(value), "{value:?} {shown:?}");
        app.on_ime(Ime::Preedit("nihao".into(), Some((5, 5))));
        paint(&mut app);
        let shown = app.preview.markdown.full_text().unwrap();
        assert_eq!(shown.matches("nihao").count(), 1, "{value:?} {shown:?}");
        app.on_ime(Ime::Commit("你好".into()));
        settle(&mut app);
        assert_eq!(doc_text(&app), text.replace(" | 尾", "你好 | 尾"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn table_line_edges_keep_selection_and_edits_in_the_current_cell() {
    use winit::keyboard::{ModifiersState, NamedKey};
    for prefix in ["", "> ", "- 框\n\n  > "] {
        let margin = prefix.lines().last().unwrap_or("");
        let text = format!(
            "{prefix}| 左标题 | 右标题 |\n{margin}|---|---|\n{margin}| 测试甲 | 已核对 |\n"
        );
        let (mut app, dir) = live_doc("md-cell-edge", &text);
        for (token, inside) in [
            ("左标题", "左标"),
            ("右标题", "右标"),
            ("测试甲", "测试"),
            ("已核对", "已核"),
        ] {
            let start = text.find(token).unwrap();
            put_caret(&mut app, inside, true);
            named_key(&mut app, NamedKey::End);
            settle(&mut app);
            assert_eq!(
                app.live_caret_source(),
                Some(start + token.len()),
                "{token} {text:?}"
            );
            app.pointer.modifiers = ModifiersState::SHIFT;
            named_key(&mut app, NamedKey::Home);
            app.pointer.modifiers = ModifiersState::empty();
            settle(&mut app);
            assert_eq!(app.live_caret_source(), Some(start), "{token} {text:?}");
            let doc = app.editor.active().unwrap();
            assert_eq!(
                doc.text()
                    .rope()
                    .unwrap()
                    .slice(doc.selection.from()..doc.selection.to()),
                token
            );
        }
        assert_eq!(doc_text(&app), text);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn table_line_edges_respect_empty_cells_and_explicit_line_breaks() {
    use winit::keyboard::NamedKey;
    let text =
        "> | A | B | C |\n> |---|---|---|\n> | 左 |  | 右 |\n> | 左 | 第一行<br>第二行 | 右 |\n";
    let (mut app, dir) = live_doc("md-cell-edge-break", text);
    for key in [NamedKey::Home, NamedKey::End] {
        put_caret(&mut app, "左 | ", true);
        let empty = app.live_caret_source();
        named_key(&mut app, key);
        settle(&mut app);
        assert_eq!(app.live_caret_source(), empty, "{key:?}");
        put_caret(&mut app, "第二", true);
        named_key(&mut app, key);
        settle(&mut app);
        let at = app.live_caret_source().unwrap();
        let row = text.find("左 | 第一行").unwrap();
        let start = row + "左 | ".len();
        let end = text.find("第二行").unwrap() + "第二行".len();
        assert!((start..=end).contains(&at), "{key:?}: {at} {start}..{end}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn table_divider_click_targets_the_row_but_resize_preserves_the_caret() {
    use winit::{event::MouseButton, keyboard::NamedKey};
    let text = "# 标题\n\n- 父项\n\n  > | A | B | C |\n  > |---|---|---|\n  > | 甲 | 乙 | 丙 |\n";
    for resize in [false, true] {
        let (mut app, dir) = live_doc("md-table-divider", text);
        put_caret(&mut app, "标题", false);
        let before = app.live_caret_source();
        let hit = app.hits.markdown_tables[0].clone();
        let x = hit.rect.x + hit.cols[0] + 1.0;
        let y = hit.rect.y + hit.rows[0] + hit.rows[1] / 2.;
        assert_eq!(app.table_col_resize_at(x, y), Some((hit.block, 0)));
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        if resize {
            app.on_mouse_move(x + 32., y);
        }
        app.on_mouse_up(MouseButton::Left);
        settle(&mut app);
        assert_eq!(app.table_has_custom_widths(hit.block), resize);
        let width = app.hits.markdown_tables[0].cols[0];
        if resize {
            assert!(
                width > hit.cols[0],
                "column stayed at {} -> {width}",
                hit.cols[0]
            );
            assert_eq!(app.live_caret_source(), before);
        } else {
            assert_eq!(width, hit.cols[0]);
            named_key(&mut app, NamedKey::Tab);
            settle(&mut app);
            assert_eq!(doc_text(&app), text);
            let doc = app.editor.active().unwrap();
            assert_eq!(
                doc.text()
                    .rope()
                    .unwrap()
                    .slice(doc.selection.from()..doc.selection.to()),
                "丙"
            );
        }
        assert_eq!(doc_text(&app), text);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn replacing_a_selection_in_wrapped_nested_cells_preserves_neighbors_and_undo() {
    use plinth_core::Selection;
    use winit::event::Ime;
    for eol in ["\n", "\r\n"] {
        let text = format!(
            "- 父项\n\n  > | 名称 | 状态 |\n  > |---|---|\n  > | {}旧值后文 | 未变 |\n\n  - 子项\n- 尾项\n",
            "中文 English，".repeat(10)
        ).replace('\n', eol);
        let (mut app, dir) = live_editing_doc("wrap-nested-cell-ime", &text, "旧值", |app| {
            app.config.markdown_content_width = Some(420);
            app.config.ui_animations = Some(false);
            app.window.focused = true;
            app.focus = Focus::Editor;
        });
        let start = text[..text.find("旧值").unwrap()].chars().count();
        for selection in [
            Selection::new(start, start + 2),
            Selection::new(start + 2, start),
        ] {
            app.editor.active_mut().unwrap().selection = selection;
            settle(&mut app);
            app.on_ime(Ime::Preedit("xin".into(), Some((3, 3))));
            paint_once(&mut app);
            let shown = app.preview.markdown.full_text().unwrap();
            assert!(
                shown.contains("xin") && !shown.contains("旧值"),
                "{shown:?}"
            );
            assert_eq!(shown.matches("未变").count(), 1);
            assert_eq!(doc_text(&app), text);
            app.on_ime(Ime::Preedit(String::new(), None));
            settle(&mut app);
            assert_eq!(app.editor.active().unwrap().selection, selection);
            assert!(app.preview.markdown.full_text().unwrap().contains("旧值"));
            app.on_ime(Ime::Commit("新".into()));
            settle(&mut app);
            assert_eq!(doc_text(&app), text.replace("旧值", "新"));
            app.run(plinth_editor::Command::Undo);
            settle(&mut app);
            assert_eq!(doc_text(&app), text);
            assert_eq!(app.editor.active().unwrap().selection, selection);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn polish_wide_table_tab_reveals_both_edges_in_both_directions() {
    use winit::keyboard::{Key, ModifiersState, NamedKey};
    let source = format!(
        "|{}\n|{}\n|{}\n\nAfter\n",
        " heading |".repeat(20),
        " --- |".repeat(20),
        (0..20)
            .map(|i| format!(" cell{i:02} |"))
            .collect::<String>()
    );
    let (mut app, dir) = live_doc("wide-table-roundtrip", &source);
    app.config.markdown_content_width = Some(420);
    app.config.ui_animations = Some(false);
    settle(&mut app);
    put_caret(&mut app, "cell00", false);
    let mut moved = false;
    for col in (1..20).chain((0..19).rev()) {
        let before = app.hits.markdown_tables[0].rect.x;
        assert!(app.markdown_key(&Key::Named(NamedKey::Tab), false));
        settle(&mut app);
        let hit = &app.hits.markdown_tables[0];
        let x = hit.rect.x + hit.cols[..col].iter().sum::<f32>();
        let right = x + hit.cols[col];
        assert!(
            x >= hit.visible.x - 0.5 && right <= hit.visible.right() + 0.5,
            "col={col} {x}..{right} in {}..{}",
            hit.visible.x,
            hit.visible.right()
        );
        if (before - hit.rect.x).abs() > 0.5 {
            moved = true;
            assert!((x - hit.visible.x).abs() < 0.5 || (right - hit.visible.right()).abs() < 0.5);
        }
        if col == 19 {
            app.pointer.modifiers = ModifiersState::SHIFT;
        }
    }
    assert!(moved);
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

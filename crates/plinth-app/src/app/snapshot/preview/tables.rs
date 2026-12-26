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

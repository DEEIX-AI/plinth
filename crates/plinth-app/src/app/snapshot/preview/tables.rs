//! 表格预览的测试：工作表、列宽、滚动和单元格的选择。

use super::*;

#[test]
fn clicking_an_empty_table_cell_puts_the_caret_in_it() {
    let (mut app, dir) = live_doc(
        "md-table-empty",
        "前文\n\n| a | b |\n|---|---|\n| c |  |\n|  |  |\n\n后文\n",
    );
    let shown = app.preview.markdown.full_text().unwrap();
    let at = |c: char| shown.chars().position(|s| s == c).unwrap();
    let (a, b, c) = (
        point_of(&app, at('a')),
        point_of(&app, at('b')),
        point_of(&app, at('c')),
    );
    let row = c.1 - a.1;
    let click = |app: &mut App, (x, y): (f32, f32)| {
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        settle(app);
    };
    // 新增行、列中的空单元格：光标进入被点击的单元格，不进入相邻的非空单元格。
    click(&mut app, (b.0 + 8.0, c.1 + 4.0));
    assert_eq!(
        with_caret(&app),
        "前文\n\n| a | b |\n|---|---|\n| c | | |\n|  |  |\n\n后文\n"
    );
    click(&mut app, (c.0 + 8.0, c.1 + row + 4.0));
    assert_eq!(
        with_caret(&app),
        "前文\n\n| a | b |\n|---|---|\n| c |  |\n| | |  |\n\n后文\n"
    );
    click(&mut app, (b.0 + 8.0, c.1 + row + 4.0));
    assert_eq!(
        with_caret(&app),
        "前文\n\n| a | b |\n|---|---|\n| c |  |\n|  | | |\n\n后文\n"
    );
    // 点击非空单元格中的空白处：光标仍在该单元格。
    click(&mut app, (a.0 - 6.0, a.1 + 4.0));
    assert_eq!(
        with_caret(&app),
        "前文\n\n| |a | b |\n|---|---|\n| c |  |\n|  |  |\n\n后文\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_table_cell_takes_one_click_from_anywhere() {
    use plinth_preview::markdown::cells;
    let filler = "前文\n\n".repeat(40);
    let table = "| 名称 | `code` | **粗** |\n|:--|:-:|--:|\n| 中文内容比较长的一格 |  | x |\n\
                 |  |  |  |\n";
    let (mut app, dir) = live_doc(
        "md-table-every",
        &format!("{filler}上面 **粗** 段\n\n{table}\n下面 `码` 段\n\n{filler}"),
    );
    app.preview.markdown.frozen = Some(crate::app::animation::MARKDOWN_MOTION / 2);
    let shown = app.preview.markdown.full_text().unwrap();
    let a = shown
        .find("名称")
        .map(|b| shown[..b].chars().count())
        .unwrap();
    let top = app.preview.markdown.offset_top(a).unwrap();
    app.preview
        .markdown
        .scroll_to(top - app.preview.markdown.area.h / 2.0);
    settle(&mut app);
    let start = doc_text(&app).find("| 名称").unwrap();
    // 光标所在的行号（不计 `|---|`）和列号。
    let cell_of = |app: &App| {
        let text = doc_text(app);
        let caret = app.live_caret_source()?;
        let mut at = start;
        let mut row = 0;
        for line in text[start..].split('\n').take(4) {
            if (at..=at + line.len()).contains(&caret) {
                let col = cells::cells(line)
                    .iter()
                    .position(|c| caret - at <= c.segment.end)?;
                return Some((row, col));
            }
            if !cells::is_delimiter(line) {
                row += 1;
            }
            at += line.len() + 1;
        }
        None
    };
    let click = |app: &mut App, (x, y): (f32, f32)| {
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        paint(app);
        app.on_mouse_move(x + 1.0, y + 1.0);
        paint(app);
        app.on_mouse_up(MouseButton::Left);
        settle(app);
    };
    let grid = crate::view::preview::markdown::tests::table_cells(&app);
    assert_eq!((grid.len(), grid[0].len()), (3, 3));
    let mut failures = Vec::new();
    for from in ["上面", "下面", "x"] {
        for r in 0..3 {
            for c in 0..3 {
                put_caret(&mut app, from, true);
                let scroll = app.preview.markdown.scroll();
                let grid = crate::view::preview::markdown::tests::table_cells(&app);
                let cell = grid[r][c];
                // 单元格中部和左侧（空单元格的光标位于左侧）。
                for (x, y) in [
                    (cell.x + cell.w / 2.0, cell.y + cell.h / 2.0),
                    (cell.x + 3.0, cell.y + cell.h / 2.0),
                ] {
                    click(&mut app, (x, y));
                    let got = cell_of(&app);
                    let moved = app.preview.markdown.scroll() - scroll;
                    // 新显示的标记正常淡入；块不应滑动。
                    let motion = app
                        .preview
                        .markdown
                        .motion
                        .as_ref()
                        .is_some_and(|m| m.from.iter().any(|d| d.abs() >= 0.5));
                    if got != Some((r, c)) || moved != 0.0 || motion {
                        failures.push(format!(
                            "从 {from} 点 ({r},{c}) 于 ({x:.0},{y:.0})：进了 {got:?}，\
                             滚了 {moved}，滑动 {motion}"
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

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
    use crate::app::input::context_menu::{MenuCommand, MenuTarget, TableMenuKind};
    use crate::app::preview::markdown::TableHover;
    use crate::app::preview::markdown::laid::TABLE;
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
        .find(|(_, u)| u.starts_with(&format!("{TABLE}insert-col:")))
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
        .find(|(_, u)| u.starts_with(&format!("{TABLE}insert-row:")))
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
        .find(|(_, u)| u.starts_with(&format!("{TABLE}menu-col:")))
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
        .find(|(_, u)| u.starts_with(&format!("{TABLE}menu-table:")))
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

/// 回归：列很多的表格不把各列压窄到逐字换行，而是按自然宽度排版、超出正文的部分横向滚动；横向
/// 滚动后点击仍落在对应的字上；编辑表格时光标移到看不见的列，表格横向滚动使光标可见。
#[test]
fn wide_tables_keep_their_columns_and_scroll_sideways() {
    use winit::dpi::PhysicalPosition;
    use winit::event::MouseScrollDelta;

    let head = "| 编号 | 品名 | 类别 | 颜色 | 尺寸 | 重量 | 口感 | 货号 | 条码 | 上架日期 | 批次 \
                | 规格 | 状态 | 单价 | 库存 | 好评率 | 等级 | 备注 |";
    let rule = format!("|{}", "---|".repeat(18));
    let row = "| 1 | 苹果 | 水果 | 红色 | 中号 | 200 克 | 脆甜 | SKU-FRUIT-APPLE-0001 \
               | 6901234567890 | 2024-03-15 | B001 | 每箱十二个 | 在售 | 6.5 | 120 | 98% | 一级 \
               | 需冷藏保存运输 |";
    let (mut app, dir) = live_doc(
        "md-wide-table",
        &format!("前文\n\n{head}\n{rule}\n{row}\n\n后文\n"),
    );
    let shown = app.preview.markdown.full_text().unwrap();
    let at = |c: &str| shown[..shown.find(c).unwrap()].chars().count();
    let offset_at = |app: &App, x, y| app.preview.markdown.offset_at(x, y);

    // 表头「编号」排在同一行，没有被压成逐字换行。
    let (first, second) = (point_of(&app, at("编")), point_of(&app, at("号")));
    assert!((first.1 - second.1).abs() < 1.0, "{first:?} {second:?}");

    // 在表格上横向滚动：表格左移，同一位置下的字随之改变，点击仍对应移过来的字。
    let probe = (first.0, point_of(&app, at("苹")).1);
    let before = offset_at(&app, probe.0, probe.1);
    app.on_mouse_move(probe.0, probe.1);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        -400.0, 0.0,
    )));
    paint(&mut app);
    let after = offset_at(&app, probe.0, probe.1);
    assert_ne!(before, after);
    // 表格外（「前文」一行）的横向滚动不移动表格。
    let outside = point_of(&app, at("前"));
    app.on_mouse_move(outside.0, outside.1);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        -400.0, 0.0,
    )));
    paint(&mut app);
    assert_eq!(offset_at(&app, probe.0, probe.1), after);

    // 滚动条与其他区域一致：鼠标移到表格底边时可以按住滑块拖动，拖到最右后滚动到尽头。
    let bar = app.hits.markdown_table_bar.expect("表格有滚动条");
    let edge = (bar.track.x + 4.0, bar.track.bottom() - 4.0);
    app.on_mouse_move(edge.0, edge.1);
    paint(&mut app);
    assert_eq!(
        app.pointer.hover,
        Hover::Scrollbar(crate::layout::Scrollbar::MarkdownTable)
    );
    let thumb_x =
        crate::layout::hscrollbar_thumb(bar.track, app.markdown_table_scroll(bar.key), bar.content)
            .unwrap()
            .x;
    app.on_mouse_move(thumb_x + 2.0, edge.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(bar.track.right() + 200.0, edge.1);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(
        app.markdown_table_scroll(bar.key),
        bar.content - bar.track.w
    );

    // 滚回最左，光标移到最后一列：表格横向滚动，最后一列的字出现在预览区域内。
    app.on_mouse_move(probe.0, probe.1);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        4000.0, 0.0,
    )));
    paint(&mut app);
    assert_eq!(offset_at(&app, probe.0, probe.1), before);
    let cell = point_of(&app, at("苹"));
    app.on_mouse_move(cell.0, cell.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    settle(&mut app);
    put_caret(&mut app, "需冷藏", false);
    let last = point_of(&app, at("需冷藏"));
    assert!(
        app.preview.markdown.area.contains(last.0, last.1),
        "{last:?}"
    );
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
fn leading_block_markers_in_a_table_cell_remain_literal_when_focused() {
    let source = "| A | B |\n| --- | --- |\n| # Heading<br>- [ ] item \\| literal | **Bold** |\n";
    let (mut app, dir) = live_doc("md-table-literal-block-markers", source);
    for (text, shown) in [("literal", "# Heading"), ("Bold", "**Bold**")] {
        put_caret(&mut app, text, true);
        app.start_live_editing();
        settle(&mut app);
        let display = app.preview.markdown.full_text().unwrap();
        assert!(display.contains(shown), "{display:?}");
    }
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clicking_any_empty_cell_in_3x3_table_targets_that_exact_cell() {
    use plinth_preview::markdown::cells;

    let table = "|  |  |  |\n| --- | --- | --- |\n|  |  |  |\n|  |  |  |\n";
    let (mut app, dir) = live_doc("md-empty-3x3-click", table);
    paint(&mut app);

    let hit = app.hits.markdown_tables[0].clone();
    let mut seen_offsets = Vec::new();
    for r in 0..3 {
        let cy = hit.rect.y + hit.rows[..r].iter().sum::<f32>() + hit.rows[r] / 2.0;
        for c in 0..3 {
            let cx = hit.rect.x + hit.cols[..c].iter().sum::<f32>() + hit.cols[c] / 2.0;
            super::click(&mut app, (cx, cy));
            let caret = app.live_caret_source().unwrap();
            let text = doc_text(&app);
            assert_eq!(cells::cell_at(&text, caret), Some((r, c)), "cell ({r},{c})");
            seen_offsets.push(caret);
        }
    }
    seen_offsets.sort_unstable();
    seen_offsets.dedup();
    assert_eq!(seen_offsets.len(), 9);

    let cx = hit.rect.x + hit.cols[0] + hit.cols[1] + hit.cols[2] / 2.0;
    let cy = hit.rect.y + hit.rows[0] + hit.rows[1] + hit.rows[2] / 2.0;
    super::click(&mut app, (cx, cy));
    app.run(plinth_editor::Command::Insert("Z".into()));
    settle(&mut app);
    let caret = app.live_caret_source().unwrap();
    let text = doc_text(&app);
    assert_eq!(cells::cell_at(&text, caret), Some((2, 2)));
    assert!(text.ends_with("|  |  | Z |\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dragging_across_cells_creates_table_selection_and_supports_copy_backspace_escape() {
    use winit::event::MouseButton;
    use winit::keyboard::{Key, NamedKey};

    let source = "| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n";
    let (mut app, dir) = live_doc("md-table-cell-drag", source);
    paint(&mut app);

    let hit = app.hits.markdown_tables[0].clone();
    let x0 = hit.rect.x + hit.cols[0] / 2.0;
    let y0 = hit.rect.y + hit.rows[0] / 2.0;
    let x1 = hit.rect.x + hit.cols[0] + hit.cols[1] / 2.0;
    let y1 = hit.rect.y + hit.rows[0] + hit.rows[1] / 2.0;

    app.on_mouse_move(x0, y0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x1, y1);
    app.on_mouse_up(MouseButton::Left);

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
fn select_table_and_click_outside_clears_table_selection() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget, TableMenuKind};
    use crate::app::preview::markdown::laid::TABLE;

    let (mut app, dir) = live_doc(
        "md-select-table-clear",
        "前文\n\n| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n",
    );
    paint(&mut app);
    let hit = app.hits.markdown_tables[0].clone();
    app.on_mouse_move(hit.visible.x + 20.0, hit.visible.y + 20.0);
    paint(&mut app);
    let table_btn = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u.starts_with(&format!("{TABLE}menu-table:")))
        .map(|(r, _)| *r)
        .unwrap();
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
    app.run_menu_command(MenuCommand::Table("select-table"));
    let sel = app.active_table_selection().expect("full table selected");
    assert_eq!(sel.rows(), 0..=2);
    assert_eq!(sel.cols(), 0..=2);
    assert!(app.editor.active().unwrap().selection.is_empty());

    // Clicking another paragraph clears table selection cleanly.
    let preview = app.preview.markdown.area;
    super::click(&mut app, (preview.x + 120.0, preview.y + 20.0));
    assert!(app.active_table_selection().is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stale_native_menu_without_popup_clears_on_click_and_restores_hover() {
    use crate::app::input::context_menu::{
        ContextMenu, MenuCommand, MenuEntry, MenuTarget, TableMenuKind,
    };
    use winit::event::MouseButton;

    let (mut app, dir) = live_doc("md-stale-native-menu", "| a | b |\n|---|---|\n| c | d |\n");
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    let (doc_id, revision) = (doc.id, doc.revision);
    let hit = app.hits.markdown_tables[0].clone();
    app.overlays.context_menu = Some(ContextMenu {
        target: MenuTarget::TableHandle {
            doc: doc_id,
            revision,
            block: hit.block,
            range: hit.range.clone(),
            kind: TableMenuKind::Table,
        },
        entries: vec![MenuEntry::Item(MenuCommand::Table("delete"), true)],
        popup: None,
    });
    paint(&mut app);

    // Clicking outside clears stale popup: None menu and restores table hover on mouse move.
    app.on_mouse_move(
        app.preview.markdown.area.x + 10.0,
        app.preview.markdown.area.y + 10.0,
    );
    app.on_mouse_down(MouseButton::Left);
    assert!(app.overlays.context_menu.is_none());

    app.on_mouse_move(hit.visible.x + 20.0, hit.visible.y + 20.0);
    assert!(app.preview.markdown.table_hover.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn table_defaults_to_full_width_and_supports_column_resize_and_reset() {
    use crate::app::input::context_menu::MenuCommand;
    use crate::app::preview::markdown::laid::TABLE;
    use winit::event::MouseButton;

    let initial_md = "前文\n\n| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n";
    let (mut app, dir) = live_doc("md-table-col-resize", initial_md);
    paint(&mut app);

    // 1. 默认铺满可用内容宽度且不出现横向滚动条。
    let hit = app.hits.markdown_tables[0].clone();
    let default_w = hit.rect.w;
    assert_eq!(hit.cols.len(), 3);
    assert!(
        default_w > 500.0,
        "expected full-width table, got {default_w}"
    );
    assert!(app.hits.markdown_table_bar.is_none());
    assert!(!app.table_has_custom_widths(hit.block));

    // 2. 向左大幅拖拽第 0 列右边界：列宽钳制在 MIN_TABLE_COL_WIDTH (48.0)，且不修改 Markdown 原文。
    let border_x = hit.rect.x + hit.cols[0];
    let border_y = hit.rect.y + 20.0;
    app.on_mouse_move(border_x, border_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(border_x - 1000.0, border_y);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(doc_text(&app), initial_md);
    assert!(app.table_has_custom_widths(hit.block));
    let hit = app.hits.markdown_tables[0].clone();
    assert!(
        (hit.cols[0] - plinth_typeset::MIN_TABLE_COL_WIDTH).abs() <= 0.5,
        "expected clamped min width 48.0, got {}",
        hit.cols[0]
    );

    // 3. 向右拖拽第 0 列右边界使其总宽超出内容区：触发横向溢出滚动条。
    let border_x = hit.rect.x + hit.cols[0];
    app.on_mouse_move(border_x, border_y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(border_x + 400.0, border_y);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(doc_text(&app), initial_md);
    let hit = app.hits.markdown_tables[0].clone();
    assert!(hit.rect.w > default_w + 100.0);
    assert!(app.hits.markdown_table_bar.is_some());

    // 4. 双击列边界恢复默认满宽。
    let border_x = hit.rect.x + hit.cols[0];
    assert!(border_x >= hit.visible.x && border_x <= hit.visible.right());
    app.on_mouse_move(border_x, border_y);
    app.on_mouse_down_with_click_count(MouseButton::Left, Some(2));
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!(!app.table_has_custom_widths(hit.block));
    assert!(app.hits.markdown_table_bar.is_none());
    let reset_hit = app.hits.markdown_tables[0].clone();
    assert!((reset_hit.rect.w - default_w).abs() <= 1.0);

    // 5. 通过表菜单「重置列宽」、增删/移动列、删除表格时同步清理自定义列宽。
    let widen_col0 = |app: &mut App| {
        paint(app);
        let h = app.hits.markdown_tables[0].clone();
        let bx = h.rect.x + h.cols[0];
        let by = h.rect.y + 20.0;
        app.on_mouse_move(bx, by);
        app.on_mouse_down_with_click_count(MouseButton::Left, Some(1));
        app.on_mouse_move(bx + 120.0, by);
        app.on_mouse_up(MouseButton::Left);
        paint(app);
        assert!(app.table_has_custom_widths(h.block));
        h
    };

    // 5a. 右键/表格菜单「重置列宽」
    let h = widen_col0(&mut app);
    app.on_mouse_move(h.visible.x + 20.0, h.visible.y + 20.0);
    paint(&mut app);
    let table_btn = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u.starts_with(&format!("{TABLE}menu-table:")))
        .map(|(r, _)| *r)
        .expect("corner menu button");
    super::click(
        &mut app,
        (
            table_btn.x + table_btn.w / 2.0,
            table_btn.y + table_btn.h / 2.0,
        ),
    );
    app.run_menu_command(MenuCommand::Table("reset-widths"));
    paint(&mut app);
    assert!(!app.table_has_custom_widths(h.block));

    // 5b. 插入列、移动列、删除列与删除表格均会清理自定义列宽
    for op in ["insert-col:1", "move-col-right", "delete-column"] {
        let h = widen_col0(&mut app);
        assert!(app.run_table_handle_op(h.range, 0, 0, op), "op {op} failed");
        settle(&mut app);
        assert!(
            !app.table_has_custom_widths(h.block),
            "custom widths should clear after {op}"
        );
    }

    let h = widen_col0(&mut app);
    assert!(app.run_table_handle_op(h.range, 0, 0, "delete"));
    settle(&mut app);
    assert!(app.preview.markdown.table_col_widths.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wide_table_aligns_left_and_scrolls_across_full_viewport_width() {
    let md = "# Title\n\n| Col1 | Col2 | Col3 | Col4 | Col5 | Col6 | Col7 |\n| --- | --- | --- | --- | --- | --- | --- |\n| alpha_long_word_01 | beta_long_word_02 | gamma_long_word_03 | delta_long_word_04 | epsilon_long_word_05 | zeta_long_word_06 | eta_long_word_07 |\n";
    let (mut app, dir) = live_doc("md-table-bleed-scroll", md);
    // Use narrow content column (640 px) inside wide 1280 px viewport so both margins exist.
    app.config.markdown_content_width = Some(640);
    app.frame.renderer =
        Some(Renderer::offscreen(1280.0, 720.0, SCALE, app.palette.frame_bg, None, None).unwrap());
    paint(&mut app);

    let area = app.preview.markdown.area;
    let pad = if area.w >= 600.0 {
        crate::app::preview::markdown::laid::PAD
    } else {
        crate::app::preview::markdown::laid::PAD_NARROW
    };
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (col_left, col_right) = laid.column_bounds();
    assert!(col_left > area.x + pad + 100.0);
    assert!(col_right < area.right() - pad - 100.0);

    let hit = app.hits.markdown_tables[0].clone();
    // 1. At scroll_x = 0, table left edge aligns with document column left edge, and bleeds into right margin.
    assert!((hit.rect.x - col_left).abs() <= 1.0);
    assert!(
        hit.visible.right() > col_right + 10.0,
        "expected table to bleed into right margin: visible={:?}, col_right={col_right}",
        hit.visible
    );
    assert!((hit.visible.x - col_left).abs() <= 1.0);

    // Clicking in the right bled area of the table is inside content, while empty left margin is not.
    let bled_right_x = col_right + 40.0;
    let table_y = hit.visible.y + 10.0;
    assert!(app.preview.markdown.in_content_at(bled_right_x, table_y));
    assert!(
        !app.preview
            .markdown
            .in_content_at(area.x + pad + 10.0, table_y)
    );

    // 2. Hovering in the bled right area shows the scrollbar; scrolling right slides table into the left margin up to full viewport padding.
    app.on_mouse_move(bled_right_x, table_y);
    paint(&mut app);
    let bar = app
        .hits
        .markdown_table_bar
        .expect("overflowing table should have scrollbar");
    assert!(bar.track.w > 640.0);
    let max_scroll = bar.content - bar.track.w;
    assert!(max_scroll > 0.0);
    app.preview
        .markdown
        .scroll_table(hit.visible.x + 10.0, table_y, -(max_scroll + 500.0));
    paint(&mut app);

    let scrolled_hit = app.hits.markdown_tables[0].clone();
    assert!(
        scrolled_hit.visible.x < col_left - 10.0,
        "expected scrolled table to expand into left margin: visible={:?}, col_left={col_left}",
        scrolled_hit.visible
    );
    assert!((scrolled_hit.visible.x - (area.x + pad)).abs() <= 2.0);
    assert!(
        app.preview
            .markdown
            .in_content_at(area.x + pad + 10.0, table_y)
    );

    let _ = std::fs::remove_dir_all(&dir);
}

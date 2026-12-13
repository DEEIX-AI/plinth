//! 表格预览的测试：xlsx 以表格打开、切换工作表、滚动、磁盘上改动后重新读、损坏的文件，
//! 以及 csv 的预览和分栏。

use plinth_editor::PreviewMode;

use super::*;

/// 把 `files`（包中路径，内容）原样存成 zip 文件并返回字节，不压缩、CRC 写 0。
///
/// 手写最小的 zip 结构，测试因此不依赖压缩库与外部样本文件；读取端不核对 CRC，写 0 即可。
fn stored_zip(files: &[(&str, String)]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, content) in files {
        let (len, name_len) = (content.len() as u32, name.len() as u16);
        let offset = out.len() as u32;
        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        out.extend(len.to_le_bytes());
        out.extend(len.to_le_bytes());
        out.extend(name_len.to_le_bytes());
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(content.as_bytes());
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        central.extend(len.to_le_bytes());
        central.extend(len.to_le_bytes());
        central.extend(name_len.to_le_bytes());
        central.extend([0; 12]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// 构造一个工作簿的 `.xlsx` 字节内容：工作表「销售」有 `rows` 行（第一行是表头），
/// C2:D3 合并成一格，写着几行长文字；工作表「备注」只有一格 `note`。
///
/// 行数由调用方决定：需要滚动的用例给 300 行，需要完整选中一列时给 30 行，最后一行的行号
/// 因此可以写成断言里的期望值。合并格与带换行的长文字用于卡片与复制的用例。
fn workbook(rows: usize, note: &str) -> Vec<u8> {
    const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let rels = |items: &str| {
        format!(
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
             {items}</Relationships>"
        )
    };
    let mut data = String::from(
        "<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>城市</t></is></c>\
         <c r=\"B1\" t=\"inlineStr\"><is><t>销量</t></is></c></row>",
    );
    // 合并格里的长文字：同一段话重复 60 遍再加两行，必然换行，卡片高度才能超过几行。
    let long = "第一段很长的说明文字，".repeat(60) + "\n第二段\n第三段";
    for row in 2..=rows {
        let extra = if row == 2 {
            format!("<c r=\"C2\" t=\"inlineStr\"><is><t>{long}</t></is></c>")
        } else {
            String::new()
        };
        data.push_str(&format!(
            "<row r=\"{row}\"><c r=\"A{row}\" t=\"inlineStr\"><is><t>城市 {row}</t></is></c>\
             <c r=\"B{row}\"><v>{}</v></c>{extra}</row>",
            row * 10
        ));
    }
    stored_zip(&[
        (
            "_rels/.rels",
            rels(&format!(
                "<Relationship Id=\"r\" Type=\"{REL}/officeDocument\" Target=\"xl/workbook.xml\"/>"
            )),
        ),
        (
            "xl/workbook.xml",
            format!(
                "<workbook xmlns=\"{NS}\" xmlns:r=\"{REL}\"><sheets>\
                 <sheet name=\"销售\" sheetId=\"1\" r:id=\"rId1\"/>\
                 <sheet name=\"备注\" sheetId=\"2\" r:id=\"rId2\"/></sheets></workbook>"
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            rels(&format!(
                "<Relationship Id=\"rId1\" Type=\"{REL}/worksheet\" Target=\"worksheets/a.xml\"/>\
                 <Relationship Id=\"rId2\" Type=\"{REL}/worksheet\" Target=\"worksheets/b.xml\"/>"
            )),
        ),
        (
            "xl/worksheets/a.xml",
            format!(
                "<worksheet xmlns=\"{NS}\"><sheetData>{data}</sheetData>\
                 <mergeCells><mergeCell ref=\"C2:D3\"/></mergeCells></worksheet>"
            ),
        ),
        (
            "xl/worksheets/b.xml",
            format!(
                "<worksheet xmlns=\"{NS}\"><sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\">\
                 <is><t>{note}</t></is></c></row></sheetData></worksheet>"
            ),
        ),
    ])
}

/// 当前标签读好的表格。
fn shown_table(app: &App) -> std::sync::Arc<plinth_preview::table::Table> {
    let view = app.editor.active().unwrap().table.as_deref().unwrap();
    view.table().unwrap().clone()
}

#[test]
fn workbooks_open_as_tables_with_sheet_tabs() {
    let dir = search_folder("table-workbook");
    let path = dir.join("销售.xlsx");
    // 300 行远高于一屏：滚轮与滚动到底的断言才有意义。
    std::fs::write(&path, workbook(300, "第一版")).unwrap();
    let mut app = app_with(&path, false);
    app.wait_for_tables();

    let doc = app.editor.active().unwrap();
    assert!(doc.readonly && !doc.shows_text());
    let table = shown_table(&app);
    assert_eq!(table.sheets.len(), 2);
    assert_eq!(
        table.sheets[0].row(1).take(2).collect::<Vec<_>>(),
        ["城市 2", "20"]
    );
    // 两张工作表：底部有两个标签，表格画在编辑区中。
    assert_eq!(app.preview.table_layout.sheets.len(), 2);
    assert_eq!(app.preview.table_layout.area, app.layout.editor);
    shoot(&mut app, "table-workbook");

    // 滚轮往下滚；不会滚过底部。
    let area = app.layout.editor;
    app.pointer.mouse = (area.x + 200.0, area.y + 200.0);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -120.0,
    )));
    let scroll = |app: &App| app.editor.active().unwrap().table.as_ref().unwrap().scroll;
    assert!(scroll(&app).1 > 0.0);
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0,
        -1_000_000.0,
    )));
    assert_eq!(scroll(&app).1, app.preview.table_layout.max_scroll.1);
    assert!(app.preview.table_layout.max_scroll.1 > 0.0);

    // 点第二个标签：换到「备注」，回到顶上。
    let tab = app.preview.table_layout.sheets[1];
    click(&mut app, (tab.x + tab.w / 2.0, tab.y + tab.h / 2.0));
    let view = app.editor.active().unwrap().table.as_deref().unwrap();
    assert_eq!((view.sheet, view.scroll), (1, (0.0, 0.0)));

    // 其他程序改了文件：重新读，仍停在第二张工作表。
    std::fs::write(&path, workbook(3, "第二版")).unwrap();
    let modified = web_time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    app.editor.active_mut().unwrap().check_disk();
    app.wait_for_tables();
    assert_eq!(
        shown_table(&app).sheets[1].row(0).collect::<Vec<_>>(),
        ["第二版"]
    );
    assert_eq!(
        app.editor.active().unwrap().table.as_ref().unwrap().sheet,
        1
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 回归：没有单元格的表格（空文件、只有空行、只有表头）照常预览并处理键盘、鼠标和滚轮。
#[test]
fn tables_without_cells_are_previewed() {
    use winit::keyboard::{Key, NamedKey};

    let dir = search_folder("table-empty");
    let cases = [
        ("empty.csv", "", 0),
        ("blank.csv", "\n\n\n", 0),
        ("header.csv", "name,count\n", 2),
    ];
    for (name, content, columns) in cases {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        let mut app = app_with(&path, false);
        paint(&mut app);
        for mode in [PreviewMode::Preview, PreviewMode::Split] {
            app.set_preview_mode(mode);
            app.wait_for_tables();
            paint(&mut app);
            let layout = &app.preview.table_layout;
            assert_eq!(layout.size.1, columns, "{name}");
            assert_eq!(layout.edges.len(), columns + 1, "{name}");
            assert_eq!(layout.card, Rect::default(), "{name}");
            let body = layout.body;
            for key in [
                NamedKey::ArrowDown,
                NamedKey::ArrowRight,
                NamedKey::ArrowUp,
                NamedKey::ArrowLeft,
                NamedKey::End,
                NamedKey::Home,
                NamedKey::PageDown,
                NamedKey::Enter,
            ] {
                for shift in [false, true] {
                    app.pointer.modifiers = if shift {
                        winit::keyboard::ModifiersState::SHIFT
                    } else {
                        winit::keyboard::ModifiersState::empty()
                    };
                    app.table_key(&Key::Named(key), false);
                    paint(&mut app);
                }
            }
            app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
            app.run_action(crate::keymap::Action::Copy);
            app.run_action(crate::keymap::Action::SelectAll);
            let (x, y) = (body.x + body.w / 2.0, body.y + body.h / 2.0);
            app.on_mouse_move(x, y);
            app.on_wheel(MouseScrollDelta::LineDelta(2.0, -3.0));
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_move(x + 40.0, y + 40.0);
            app.on_mouse_up(MouseButton::Left);
            // 表头和行号栏。
            app.on_mouse_move(x, body.y - 4.0);
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_up(MouseButton::Left);
            app.on_mouse_move(body.x - 4.0, y);
            app.on_mouse_down(MouseButton::Left);
            app.on_mouse_up(MouseButton::Left);
            paint(&mut app);
        }
    }
    // 没有行的工作簿直接以表格打开。
    let path = dir.join("empty.xlsx");
    std::fs::write(&path, workbook(0, "")).unwrap();
    let mut app = app_with(&path, false);
    app.wait_for_tables();
    paint(&mut app);
    let body = app.preview.table_layout.body;
    app.on_mouse_move(body.x + 20.0, body.y + 20.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    app.table_key(&Key::Named(NamedKey::ArrowDown), false);
    paint(&mut app);
    std::fs::remove_dir_all(&dir).unwrap();
}

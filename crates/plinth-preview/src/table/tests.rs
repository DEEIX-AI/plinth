//! 表格读取的测试：csv 的引号和分隔符、列名、zip 压缩包、xlsx 的共享字符串、内联文字、空单元格、
//! 日期和百分比、隐藏的工作表，以及损坏的文件。

use super::*;

/// 把 `files`（包中路径、文字内容）写成 zip，见 [`crate::zip::build`]。
fn zip(files: &[(&str, &str)], deflate: bool) -> Vec<u8> {
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, c)| (*n, c.as_bytes())).collect();
    crate::zip::build(&files, deflate)
}

const NS: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
    xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn workbook(deflate: bool) -> Vec<u8> {
    let root_rels = format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"xl/workbook.xml\"/>\
         </Relationships>"
    );
    let workbook = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <workbook {NS}><workbookPr/><sheets>\
         <sheet name=\"数据\" sheetId=\"1\" r:id=\"rId1\"/>\
         <sheet name=\"隐藏\" sheetId=\"2\" state=\"hidden\" r:id=\"rId2\"/>\
         <sheet name=\"空表\" sheetId=\"3\" r:id=\"rId3\"/>\
         </sheets></workbook>"
    );
    let workbook_rels = format!(
        "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet2.xml\"/>\
         <Relationship Id=\"rId3\" Type=\"{REL}/worksheet\" Target=\"/xl/worksheets/sheet3.xml\"/>\
         <Relationship Id=\"rId4\" Type=\"{REL}/sharedStrings\" Target=\"sharedStrings.xml\"/>\
         <Relationship Id=\"rId5\" Type=\"{REL}/styles\" Target=\"styles.xml\"/>\
         </Relationships>"
    );
    let shared = format!(
        "<sst {NS} count=\"3\" uniqueCount=\"3\">\
         <si><t>名称</t></si>\
         <si><r><t>富</t></r><r><rPr><b/></rPr><t xml:space=\"preserve\">文本 </t></r>\
         <rPh sb=\"0\" eb=\"1\"><t>フ</t></rPh></si>\
         <si><t>日期</t></si></sst>"
    );
    let styles = format!(
        "<styleSheet {NS}><numFmts count=\"1\">\
         <numFmt numFmtId=\"164\" formatCode=\"yyyy&quot;年&quot;m&quot;月&quot;d&quot;日&quot;\"/>\
         </numFmts><cellXfs count=\"4\">\
         <xf numFmtId=\"0\"/><xf numFmtId=\"14\"/><xf numFmtId=\"10\"/><xf numFmtId=\"164\"/>\
         </cellXfs></styleSheet>"
    );
    // 第 2 行缺 A 列，第 3、4 行整行为空；带公式的单元格只取缓存的结果。
    let sheet1 = format!(
        "<worksheet {NS}><sheetData>\
         <row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"B1\" t=\"s\"><v>2</v></c>\
         <c r=\"C1\" t=\"inlineStr\"><is><t>内联</t></is></c></row>\
         <row r=\"2\"><c r=\"B2\" s=\"1\"><v>45658</v></c><c r=\"C2\" s=\"2\"><v>0.125</v></c>\
         <c r=\"D2\"><f>0.1+0.2</f><v>0.30000000000000004</v></c></row>\
         <row r=\"5\"><c r=\"A5\" t=\"s\"><v>1</v></c><c r=\"B5\" s=\"3\"><v>45658.5</v></c>\
         <c r=\"C5\" t=\"b\"><v>1</v></c><c r=\"D5\" t=\"e\"><v>#DIV/0!</v></c></row>\
         </sheetData><mergeCells count=\"2\"><mergeCell ref=\"A1:B1\"/>\
         <mergeCell ref=\"C5:F9\"/></mergeCells></worksheet>"
    );
    let sheet2 = format!(
        "<worksheet {NS}><sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData></worksheet>"
    );
    let sheet3 = format!("<worksheet {NS}><sheetData/></worksheet>");
    zip(
        &[
            ("_rels/.rels", &root_rels),
            ("xl/workbook.xml", &workbook),
            ("xl/_rels/workbook.xml.rels", &workbook_rels),
            ("xl/sharedStrings.xml", &shared),
            ("xl/styles.xml", &styles),
            ("xl/worksheets/sheet1.xml", &sheet1),
            ("xl/worksheets/sheet2.xml", &sheet2),
            ("xl/worksheets/sheet3.xml", &sheet3),
        ],
        deflate,
    )
}

#[test]
fn workbooks_give_the_visible_sheets_with_formatted_cells() {
    for deflate in [false, true] {
        let table = read_workbook(&workbook(deflate)).unwrap();
        let names: Vec<&str> = table.sheets.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["数据", "空表"]);

        let sheet = &table.sheets[0];
        // 合并区域伸到第 F 列：列数按合并区域算；伸到最后一行之外的截到最后一行。
        assert_eq!((sheet.row_count(), sheet.columns), (5, 6));
        let wide = Area {
            top: 4,
            left: 2,
            bottom: 4,
            right: 5,
        };
        assert_eq!(sheet.merge_at(4, 4), Some(wide));
        assert_eq!(
            sheet.merge_at(0, 1).map(|m| (m.left, m.right)),
            Some((0, 1))
        );
        assert_eq!(sheet.merge_at(1, 1), None);
        assert_eq!(sheet.row(0).collect::<Vec<_>>(), ["名称", "日期", "内联"]);
        // 共享字符串连起各段文字，不含注音；没有文字的单元格和整行都没有文字的行为空。
        assert_eq!(sheet.cell(4, 0), "富文本 ");
        assert_eq!(sheet.cell(1, 0), "");
        assert!(sheet.row(2).next().is_none() && sheet.row(3).next().is_none());
        // 内置的日期格式和百分比格式，以及自定义的日期格式；带时刻的序列号按格式只写日期。
        assert_eq!(sheet.cell(1, 1), "2025-01-01");
        assert_eq!(sheet.cell(1, 2), "12.50%");
        assert_eq!(sheet.cell(1, 3), "0.3");
        assert_eq!(sheet.cell(4, 1), "2025-01-01");
        assert_eq!((sheet.cell(4, 2), sheet.cell(4, 3)), ("TRUE", "#DIV/0!"));
        assert!(!sheet.truncated);

        assert_eq!(table.sheets[1].row_count(), 0);
    }
}

#[test]
fn delimited_text_handles_quotes_and_delimiters() {
    let sheet = read_delimited(
        "\u{feff}名称,备注\r\n\"a,b\",\"第一行\n第二行\"\n\"说\"\"好\"\"\",\n\n",
        false,
    );
    assert_eq!(sheet.row_count(), 3);
    assert_eq!(sheet.row(0).collect::<Vec<_>>(), ["名称", "备注"]);
    assert_eq!(sheet.row(1).collect::<Vec<_>>(), ["a,b", "第一行\n第二行"]);
    // 行末的空单元格和文件末尾的空行不计入。
    assert_eq!(sheet.row(2).collect::<Vec<_>>(), ["说\"好\""]);
    assert_eq!(sheet.columns, 2);

    // 按第一行判断分隔符，逗号是小数点时用分号；扩展名为 tsv 时总是用制表符。
    let semicolons = read_delimited("a;b;c\n1,5;2;3", false);
    assert_eq!(semicolons.row(1).collect::<Vec<_>>(), ["1,5", "2", "3"]);
    let tabs = read_delimited("a,b\tc", true);
    assert_eq!(tabs.row(0).collect::<Vec<_>>(), ["a,b", "c"]);
    assert_eq!(read_delimited("", false).row_count(), 0);
}

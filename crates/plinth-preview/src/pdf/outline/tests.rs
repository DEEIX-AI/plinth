//! 目录读取的测试：测试用的 PDF 由代码生成，覆盖交叉引用表、交叉引用流和对象流、各种标题编码、
//! 按名字查目标位置，以及损坏、循环、加密的文件。

use super::*;

/// 把对象（对象号、内容）写成 PDF，交叉引用表的偏移按 `offsets` 改写后的结果（测试损坏的表）。
fn build(objects: &[(u32, &str)], trailer: &str, shift: isize) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let size = objects.iter().map(|(n, _)| *n).max().unwrap_or(0) + 1;
    let mut offsets = vec![None; size as usize];
    for (n, body) in objects {
        offsets[*n as usize] = Some(out.len());
        out.extend_from_slice(format!("{n} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {size}\n0000000000 65535 f \n").as_bytes());
    for offset in &offsets[1..] {
        let line = match offset {
            Some(at) => format!("{:010} 00000 n \n", (*at as isize + shift).max(0)),
            None => "0000000000 65535 f \n".to_owned(),
        };
        out.extend_from_slice(line.as_bytes());
    }
    out.extend_from_slice(format!("trailer\n{trailer}\nstartxref\n{xref}\n%%EOF\n").as_bytes());
    out
}

/// 三页、两层页树的文档：页对象号 10、11、12，目录从对象 20 起由 `items` 给出。
fn book(items: &[(u32, &str)], extra: &[(u32, &str)], catalog_extra: &str) -> Vec<(u32, String)> {
    let mut objects = vec![
        (
            1,
            format!("<< /Type /Catalog /Pages 2 0 R /Outlines 3 0 R {catalog_extra} >>"),
        ),
        (
            2,
            "<< /Type /Pages /Kids [4 0 R 12 0 R] /Count 3 >>".to_owned(),
        ),
        (3, "<< /Type /Outlines /First 20 0 R >>".to_owned()),
        (
            4,
            "<< /Type /Pages /Kids [10 0 R 11 0 R] /Count 2 >>".to_owned(),
        ),
        (10, "<< /Type /Page /Parent 4 0 R >>".to_owned()),
        (11, "<< /Type /Page /Parent 4 0 R >>".to_owned()),
        (12, "<< /Type /Page /Parent 2 0 R >>".to_owned()),
    ];
    objects.extend(
        items
            .iter()
            .chain(extra)
            .map(|(n, b)| (*n, (*b).to_owned())),
    );
    objects
}

fn pdf(objects: &[(u32, String)], trailer: &str) -> Vec<u8> {
    let borrowed: Vec<(u32, &str)> = objects.iter().map(|(n, b)| (*n, b.as_str())).collect();
    build(&borrowed, trailer, 0)
}

fn item(title: &str, level: usize, page: Option<usize>) -> OutlineItem {
    OutlineItem {
        title: title.to_owned(),
        level,
        page,
        top: None,
    }
}

#[test]
fn outline_reads_titles_levels_and_pages() {
    let objects = book(
        &[
            // 字面字符串、跳到第 1 页；有下级。
            (
                20,
                "<< /Title (Intro \\(1\\)) /Dest [10 0 R /XYZ 0 0 0] /First 21 0 R /Next 22 0 R >>",
            ),
            // UTF-16BE 的标题，`/A` 里的跳转。
            (
                21,
                "<< /Title <FEFF4E2D6587> /A << /S /GoTo /D [11 0 R /Fit] >> >>",
            ),
            // PDFDocEncoding（0x95 是 Ł），按名字查名字树。
            (
                22,
                "<< /Title (\\225\\363d\\274) /Dest (third) /Next 23 0 R >>",
            ),
            // 旧式的 `/Dests` 字典按名字查；网址没有页。
            (23, "<< /Title (Old) /Dest /second /Next 24 0 R >>"),
            (
                24,
                "<< /Title (Web) /A << /S /URI /URI (https://example.com) >> >>",
            ),
        ],
        &[
            (30, "<< /Kids [31 0 R] >>"),
            (
                31,
                "<< /Limits [(a) (z)] /Names [(third) << /D [12 0 R /Fit] >>] >>",
            ),
            (32, "<< /second [11 0 R /Fit] >>"),
        ],
        "/Names << /Dests 30 0 R >> /Dests 32 0 R",
    );
    let items = outline(&pdf(&objects, "<< /Size 33 /Root 1 0 R >>"));
    assert_eq!(
        items,
        [
            item("Intro (1)", 0, Some(0)),
            item("中文", 1, Some(1)),
            item("Łód\u{bc}", 0, Some(2)),
            item("Old", 0, Some(1)),
            item("Web", 0, None),
        ]
    );
}

#[test]
fn malformed_streams_and_cyclic_lengths_do_not_overflow_or_oom() {
    // 自引用 `/Length 1 0 R` 不应递归栈溢出。
    let cyclic = b"%PDF-1.7\n1 0 obj << /Length 1 0 R >>\nstream\nabc\nendstream\nendobj\n";
    assert!(outline(cyclic).is_empty());

    // 超大 `/W` 与超大 `/Columns` 预测参数不应溢出或触发 OOM。
    let huge_xref = b"%PDF-1.7\n\
        1 0 obj << /Type /XRef /Size 2 /W [9223372036854775807 9223372036854775807 3] /Length 4 >>\n\
        stream\n\x01\x00\x00\x00\nendstream\nendobj\n\
        startxref\n9\n%%EOF\n";
    assert!(outline(huge_xref).is_empty());

    let huge_predictor = b"%PDF-1.7\n\
        1 0 obj << /Type /XRef /Size 2 /W [1 1 1] /DecodeParms << /Predictor 12 /Columns 2000000000 >> /Length 4 >>\n\
        stream\n\x00\x01\x02\x03\nendstream\nendobj\n\
        startxref\n9\n%%EOF\n";
    assert!(outline(huge_predictor).is_empty());
}

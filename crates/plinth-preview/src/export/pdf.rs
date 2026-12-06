//! 纯 Rust PDF 1.4 封装器：将光栅化后的高分辨率页面封装为带 `/Outlines` 书签大纲的 PDF 文件。

use std::fmt::Write as _;

/// 单页 PDF 数据：PDF 逻辑尺寸（pt）与光栅后的 RGB8 像素缓冲。
#[derive(Debug, Clone)]
pub struct PdfPage {
    /// 页面逻辑宽度（pt，72 pt = 1 inch）。
    pub width_pt: f32,
    /// 页面逻辑高度（pt，72 pt = 1 inch）。
    pub height_pt: f32,
    /// 像素缓冲宽度（px）。
    pub pixel_width: u32,
    /// 像素缓冲高度（px）。
    pub pixel_height: u32,
    /// 逐行 RGB8 像素（长度须等于 `pixel_width * pixel_height * 3`）。
    pub rgb: Vec<u8>,
}

/// PDF 书签大纲条目。
#[derive(Debug, Clone, PartialEq)]
pub struct PdfOutlineEntry {
    /// 书签显示标题。
    pub title: String,
    /// 目标页索引（从 0 起）。
    pub page_index: usize,
    /// 目标位置距页面底部的纵向坐标（PDF pt）。
    pub top_pt: f32,
}

/// 将页面与书签大纲编码为标准 PDF 1.4 二进制字节流。
pub fn write_pdf(title: &str, pages: &[PdfPage], outlines: &[PdfOutlineEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let has_outlines = !outlines.is_empty() && !pages.is_empty();
    let n_pages = pages.len();
    let catalog_id = 1usize;
    let pages_id = 2usize;
    let info_id = 3usize;
    let first_page_id = 4usize;
    let outlines_root_id = first_page_id + n_pages * 3;
    let first_outline_id = outlines_root_id + 1;
    let total_objects = if has_outlines {
        3 + n_pages * 3 + 1 + outlines.len()
    } else {
        3 + n_pages * 3
    };

    let mut offsets = vec![0usize; total_objects + 1];

    // 1. Catalog
    let mut catalog = format!("{catalog_id} 0 obj\n<< /Type /Catalog /Pages {pages_id} 0 R");
    if has_outlines {
        let _ = write!(
            catalog,
            " /Outlines {outlines_root_id} 0 R /PageMode /UseOutlines"
        );
    }
    catalog.push_str(" >>\nendobj\n");
    write_obj(&mut out, &mut offsets, catalog_id, catalog.as_bytes());

    // 2. Pages
    let mut kids = String::new();
    for i in 0..n_pages {
        let page_id = first_page_id + i * 3;
        let _ = write!(kids, "{page_id} 0 R ");
    }
    let pages_obj = format!(
        "{pages_id} 0 obj\n<< /Type /Pages /Count {n_pages} /Kids [{}] >>\nendobj\n",
        kids.trim_end()
    );
    write_obj(&mut out, &mut offsets, pages_id, pages_obj.as_bytes());

    // 3. Info
    let info_obj = format!(
        "{info_id} 0 obj\n<< /Title {} /Creator {} /Producer {} >>\nendobj\n",
        pdf_utf16_hex(title),
        pdf_utf16_hex("Plinth"),
        pdf_utf16_hex("Plinth Native PDF"),
    );
    write_obj(&mut out, &mut offsets, info_id, info_obj.as_bytes());

    // 4.. 各页 Page / Content / Image XObject
    for (i, page) in pages.iter().enumerate() {
        let page_id = first_page_id + i * 3;
        let content_id = page_id + 1;
        let image_id = page_id + 2;

        let page_obj = format!(
            "{page_id} 0 obj\n<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /XObject << /Im0 {image_id} 0 R >> >> /Contents {content_id} 0 R >>\nendobj\n",
            page.width_pt, page.height_pt
        );
        write_obj(&mut out, &mut offsets, page_id, page_obj.as_bytes());

        let stream_cmd = format!(
            "q {:.2} 0 0 {:.2} 0 0 cm /Im0 Do Q\n",
            page.width_pt, page.height_pt
        );
        let content_obj = format!(
            "{content_id} 0 obj\n<< /Length {} >>\nstream\n{stream_cmd}endstream\nendobj\n",
            stream_cmd.len()
        );
        write_obj(&mut out, &mut offsets, content_id, content_obj.as_bytes());

        let expected_len = page.pixel_width as usize * page.pixel_height as usize * 3;
        let raw = if page.rgb.len() == expected_len {
            page.rgb.as_slice()
        } else {
            &[]
        };
        let compressed = miniz_oxide::deflate::compress_to_vec_zlib(raw, 6);
        let header = format!(
            "{image_id} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            page.pixel_width.max(1),
            page.pixel_height.max(1),
            compressed.len()
        );
        let mut img_bytes = Vec::with_capacity(header.len() + compressed.len() + 16);
        img_bytes.extend_from_slice(header.as_bytes());
        img_bytes.extend_from_slice(&compressed);
        img_bytes.extend_from_slice(b"\nendstream\nendobj\n");
        write_obj(&mut out, &mut offsets, image_id, &img_bytes);
    }

    // 5. Outlines（扁平目录书签树）
    if has_outlines {
        let count = outlines.len();
        let last_outline_id = first_outline_id + count - 1;
        let root_obj = format!(
            "{outlines_root_id} 0 obj\n<< /Type /Outlines /First {first_outline_id} 0 R /Last {last_outline_id} 0 R /Count {count} >>\nendobj\n"
        );
        write_obj(
            &mut out,
            &mut offsets,
            outlines_root_id,
            root_obj.as_bytes(),
        );

        for (idx, entry) in outlines.iter().enumerate() {
            let obj_id = first_outline_id + idx;
            let page_idx = entry.page_index.min(n_pages - 1);
            let page_id = first_page_id + page_idx * 3;
            let mut item = format!(
                "{obj_id} 0 obj\n<< /Title {} /Parent {outlines_root_id} 0 R /Dest [{page_id} 0 R /XYZ 0 {:.2} null]",
                pdf_utf16_hex(&entry.title),
                entry.top_pt,
            );
            if idx > 0 {
                let _ = write!(item, " /Prev {} 0 R", obj_id - 1);
            }
            if idx + 1 < count {
                let _ = write!(item, " /Next {} 0 R", obj_id + 1);
            }
            item.push_str(" >>\nendobj\n");
            write_obj(&mut out, &mut offsets, obj_id, item.as_bytes());
        }
    }

    // 6. xref & trailer
    let xref_offset = out.len();
    let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", total_objects + 1);
    for &offset in &offsets[1..=total_objects] {
        let _ = writeln!(xref, "{offset:010} 00000 n ");
    }
    let _ = write!(
        xref,
        "trailer\n<< /Size {} /Root {catalog_id} 0 R /Info {info_id} 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        total_objects + 1
    );
    out.extend_from_slice(xref.as_bytes());
    out
}

fn write_obj(out: &mut Vec<u8>, offsets: &mut [usize], id: usize, bytes: &[u8]) {
    offsets[id] = out.len();
    out.extend_from_slice(bytes);
}

fn pdf_utf16_hex(text: &str) -> String {
    let mut hex = String::from("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(hex, "{unit:04X}");
    }
    hex.push('>');
    hex
}

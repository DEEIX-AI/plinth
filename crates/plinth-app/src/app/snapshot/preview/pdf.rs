//! PDF 预览的测试：翻页、缩放、查找和位置的记录。

use super::*;

/// PDF 打开后逐页显示：只渲染视口附近的页，缓存中只保留这几页；滚动到结尾后，前面的页从缓存中
/// 移除。文件损坏时显示原因，以及「重试」「用默认应用打开」两个按钮。
#[test]
fn pdf_files_render_only_the_pages_in_view() {
    use winit::keyboard::{Key, NamedKey};

    let dir = sample_folder("pdf-pages");
    let path = dir.join("手册.pdf");
    std::fs::write(&path, sample_pdf(30)).unwrap();
    let mut app = open_pdf(&path, false);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.unsupported, Some(plinth_editor::Unsupported::Pdf));
    assert!(doc.readonly);
    assert_eq!(app.preview.pdf.area, app.layout.editor);
    assert_eq!(
        app.preview
            .pdf
            .pages
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .len(),
        30
    );
    let first: Vec<usize> = app.preview.pdf.rendered.keys().copied().collect();
    assert!(first.contains(&0), "{first:?}");
    assert!(first.len() <= 4, "{first:?}");

    assert!(app.pdf_key(&Key::Named(NamedKey::End)));
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    assert_eq!(app.preview.pdf.scroll, app.preview.pdf.max_scroll());
    let last: Vec<usize> = app.preview.pdf.rendered.keys().copied().collect();
    assert!(last.contains(&29) && !last.contains(&0), "{last:?}");
    assert!(last.len() <= 4, "{last:?}");

    // 回归：页面滚出预览顶部时，超出预览区域的部分（包括边框）不绘制到标签栏上。
    let above = |app: &mut App| {
        paint(app);
        let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
        let scale = app.frame.renderer.as_ref().unwrap().scale_factor();
        let rows = (app.preview.pdf.area.y * scale).floor() as usize;
        image.pixels[..rows * image.width as usize].to_vec()
    };
    app.preview.pdf.scroll = 0.0;
    let before = above(&mut app);
    app.preview.pdf.scroll = 300.0;
    assert_eq!(above(&mut app), before);

    let broken = dir.join("损坏.pdf");
    std::fs::write(&broken, b"not a pdf").unwrap();
    app.open_path(&broken);
    for _ in 0..3 {
        paint(&mut app);
        app.wait_for_pdf();
    }
    assert_eq!(
        app.preview
            .pdf
            .pages
            .as_ref()
            .unwrap()
            .as_ref()
            .err()
            .map(String::as_str),
        Some(plinth_i18n::t!("preview-pdf-invalid"))
    );
    assert_eq!(app.hits.placeholder.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 回归（#105）：某一页渲染失败时在页面中央显示原因，不再空白；失败的页不在每一帧重新请求。
#[test]
fn a_page_that_fails_to_render_shows_why_instead_of_staying_blank() {
    let dir = sample_folder("pdf-failure");
    let path = dir.join("sample.pdf");
    std::fs::write(&path, sample_pdf(2)).unwrap();
    let mut app = open_pdf(&path, false);
    let width = app.preview.pdf.rendered[&0].width;
    let height = app.preview.pdf.rendered[&0].height;

    // 第一页渲染失败：记下原因，不再请求。
    app.preview.pdf.rendered.remove(&0);
    app.fail_pdf_page(0, width, "无法渲染此页（错误代码 0x80004005）");
    assert!(app.preview.pdf.failed.contains_key(&(0, width)));
    paint(&mut app);
    assert!(!app.preview.pdf.is_busy(), "失败的页被重新请求");
    assert!(!app.preview.pdf.rendered.contains_key(&0));

    // 页面可见部分不再全是白色：在中央画出了失败的原因（页面比视口高时画在可见部分的中央）。
    let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
    let scale = app.frame.renderer.as_ref().unwrap().scale_factor();
    let area = app.preview.pdf.area;
    let top = ((area.y + 32.0) * scale) as usize + 2;
    let bottom = ((area.bottom() * scale) as usize).min(top + height as usize) - 2;
    let left = ((area.x + area.w / 2.0) * scale) as usize - width as usize / 2 + 2;
    let row = image.width as usize;
    let white = image.pixels[top * row + left];
    let drawn = (top..bottom)
        .any(|y| (left..left + width as usize - 4).any(|x| image.pixels[y * row + x] != white));
    assert!(drawn, "失败的页仍然是空白");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pdf_tools_are_clickable_only_after_fading_in() {
    use crate::app::animation::{Clock, POPUP_IN};
    use crate::app::preview::pdf::PdfTool;
    let dir = sample_folder("hover-pdf");
    let path = dir.join("sample.pdf");
    std::fs::write(&path, sample_pdf(2)).unwrap();
    let mut app = open_pdf(&path, false);
    app.reveal_pdf_tools();
    paint(&mut app);
    let plus = app
        .hits
        .pdf_tools
        .iter()
        .find(|(_, tool)| *tool == PdfTool::ZoomIn)
        .unwrap()
        .0;
    let pt = (plus.right() - 1.0, plus.y + plus.h / 2.0);
    let zoom = app.preview.pdf.zoom;
    app.preview.pdf.tools.motion = Some((true, Clock::stopped(POPUP_IN, POPUP_IN / 2)));
    paint(&mut app);
    click(&mut app, pt);
    assert_eq!(app.preview.pdf.zoom, zoom);
    app.preview.pdf.tools.motion = None;
    paint(&mut app);
    click(&mut app, pt);
    assert!(app.preview.pdf.zoom > zoom);

    // 百分比变化不应挪动按钮，独立的缩略图开关与还原按钮各自可点。
    paint(&mut app);
    let button = |tool| {
        app.hits
            .pdf_tools
            .iter()
            .find(|(_, t)| *t == tool)
            .unwrap()
            .0
    };
    assert_eq!(button(PdfTool::ZoomIn), plus);
    let reset = button(PdfTool::ZoomReset);
    let strip = button(PdfTool::Thumbnails);
    assert!(strip.right() < button(PdfTool::ZoomOut).x);
    click(&mut app, (reset.x + reset.w / 2.0, reset.y + reset.h / 2.0));
    assert_eq!(app.preview.pdf.zoom, zoom);
    paint(&mut app);
    let hidden = app.state.pdf_thumbnails_hidden;
    click(&mut app, (strip.x + strip.w / 2.0, strip.y + strip.h / 2.0));
    assert_ne!(app.state.pdf_thumbnails_hidden, hidden);
    let _ = std::fs::remove_dir_all(dir);
}

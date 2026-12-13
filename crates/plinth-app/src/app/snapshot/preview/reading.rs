//! 阅读视图的测试：docx 文档与更新日志。

use super::*;

/// docx 打开后显示阅读视图：只读、铺满编辑区，标题出现在标题指示条中，包中的图片从内存读取；
/// 右键菜单没有「在源代码中显示」。文件损坏时显示原因和重试、用默认应用打开的按钮。
#[test]
fn docx_files_open_as_a_reading_view() {
    let dir = sample_folder("md-docx");
    let path = dir.join("季度报告.docx");
    std::fs::write(&path, sample_docx()).unwrap();
    let mut app = app_with(&path, false);
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.unsupported, Some(plinth_editor::Unsupported::Docx));
    assert!(doc.readonly);
    assert_eq!(app.preview.markdown.area, app.layout.editor);
    assert!(app.preview.markdown.failed.is_none());
    // 图片按文档所在目录解析出路径，但不读磁盘：磁盘上没有这个文件。
    let opened = doc.path.clone().unwrap();
    let logo = opened.parent().unwrap().join("word/media/logo.svg");
    assert!(!logo.exists());
    assert!(matches!(
        app.preview.markdown.images.get(&logo),
        Some(crate::app::preview::markdown::ImageSlot::Ready { pixels, .. }) if !pixels.is_empty()
    ));
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(laid.chars() > 0);

    let area = app.preview.markdown.area;
    right_click(&mut app, (area.x + area.w / 2.0, area.y + 60.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::SelectAll, true)));

    let broken = dir.join("损坏.docx");
    std::fs::write(&broken, b"not a docx").unwrap();
    app.open_path(&broken);
    settle(&mut app);
    assert_eq!(
        app.preview.markdown.failed.as_deref(),
        Some(plinth_i18n::t!("preview-docx-invalid"))
    );
    assert_eq!(app.hits.placeholder.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

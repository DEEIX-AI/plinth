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

/// 随包的更新日志直接显示在只读阅读标签中。
#[test]
fn release_notes_open_in_a_reading_tab() {
    use crate::release_notes::Scope;
    let mut app = blank_app(false);
    let tabs = app.editor.documents.len();
    app.open_release_notes(Scope::All);
    settle(&mut app);

    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), plinth_i18n::t!("workspace-release-notes-title"));
    assert!(
        matches!(&doc.reading, Some(plinth_editor::Reading::Ready(notes)) if notes.contains("0.0.1"))
    );
    assert!(doc.readonly && !doc.shows_text() && !doc.can_preview());
    assert_eq!(app.editor.documents.len(), tabs + 1);
    assert_eq!(app.preview.markdown.area, app.layout.editor);

    let area = app.preview.markdown.area;
    right_click(&mut app, (area.x + area.w / 2.0, area.y + 60.0));
    assert!(menu_commands(&app).contains(&(MenuCommand::SelectAll, true)));
}

/// 更新之后的第一次启动提示一次，提示记着上次运行的版本；第一次运行、版本没有变化或变旧时
/// 不提示。每种情况都记下当前版本。
#[test]
fn the_first_launch_after_an_update_offers_the_release_notes() {
    let current = plinth_version::VERSION;
    let launch = |recent: bool, version: Option<&str>| {
        let mut app = blank_app(false);
        app.state = plinth_config::State::default();
        if recent {
            app.state.recent = vec![PathBuf::from("/项目")];
        }
        app.state.version = version.map(str::to_owned);
        app.note_version();
        assert_eq!(app.state.version.as_deref(), Some(current));
        // 更新提示在绘制之前、右上角没有别的提示时才显示。
        assert!(app.notice.text.is_none());
        app.show_update_notice();
        app
    };
    // 全新安装和版本相同时都不显示更新提示。
    assert!(launch(false, None).notice.action.is_none());
    assert!(launch(true, Some(current)).notice.text.is_none());
    // 比当前版本新（换回了旧版本）。
    assert!(launch(true, Some("9999.0.0")).notice.text.is_none());
    // 从旧版本更新而来时提示更新日志。
    let app = launch(true, Some("0.0.0"));
    assert!(app.notice.text.as_deref().unwrap().contains(current));
    assert!(matches!(
        &app.notice.action,
        Some(NoticeAction::ReleaseNotes(Some(previous))) if previous == "0.0.0"
    ));
    // 上次运行的版本不记录版本号。
    assert!(matches!(
        launch(true, None).notice.action,
        Some(NoticeAction::ReleaseNotes(None))
    ));

    // 启动时右上角已有别的提示（例如正在进行的复制）：更新提示等它收起后再显示。
    let mut app = blank_app(false);
    app.state.recent = vec![PathBuf::from("/项目")];
    app.state.version = Some("0.0.0".into());
    app.note_version();
    app.notify_pinned("正在复制", NoticeAction::CancelCopy);
    app.show_update_notice();
    assert_eq!(app.notice.text.as_deref(), Some("正在复制"));
    app.dismiss_notice();
    app.notice.leaving = None;
    app.show_update_notice();
    assert!(matches!(
        &app.notice.action,
        Some(NoticeAction::ReleaseNotes(Some(previous))) if previous == "0.0.0"
    ));
}

#[test]
#[ignore = "截图，手动运行"]
fn shoot_release_notes() {
    for dark in [false, true] {
        let mut app = blank_app(dark);
        app.open_release_notes(crate::release_notes::Scope::All);
        settle(&mut app);
        let theme = if dark { "dark" } else { "light" };
        shoot(&mut app, &format!("release-notes-{theme}"));
    }
}

#[test]
#[ignore = "截图，手动运行"]
fn shoot_docx() {
    for dark in [false, true] {
        let dir = sample_folder("md-docx-shot");
        let path = dir.join("季度报告.docx");
        std::fs::write(&path, sample_docx()).unwrap();
        let mut app = app_with(&path, dark);
        settle(&mut app);
        let theme = if dark { "dark" } else { "light" };
        shoot(&mut app, &format!("md-docx-{theme}"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! 标签栏的测试：宽度与横向滚动、拖动调整顺序、多选与关闭，图片和 SVG 的预览标签，以及
//! 网页的「在浏览器中打开」按钮。

use super::*;

fn tab_rect(app: &App, index: usize) -> Rect {
    app.hits.tabs.iter().find(|h| h.index == index).unwrap().tab
}

#[test]
fn images_open_as_previews_decoded_in_the_background() {
    let dir = sample_folder("image-preview");
    let path = dir.join("red.jpg");
    std::fs::write(
        &path,
        include_bytes!("../../../../../plinth-preview/testdata/red-8x8.jpg"),
    )
    .unwrap();
    let mut app = app_with(&path, false);
    // 标签先打开，图片在后台解码（小图在返回前可能已完成解码）。
    assert!(matches!(
        app.editor.active().unwrap().picture,
        Some(plinth_editor::PictureState::Loading | plinth_editor::PictureState::Ready(_))
    ));
    app.wait_for_images();
    paint(&mut app);

    let doc = app.editor.active().unwrap();
    let picture = doc.picture().expect("打开成图片预览");
    assert_eq!((picture.width, picture.height), (8, 8));
    // 图片没有文本，不能编辑，也不能查找。
    assert!(doc.readonly);
    app.run_action(crate::keymap::Action::Find);
    assert!(!app.bars.find.open);
    // 小图按原大小显示，占 8 个逻辑像素；显示大小不小于解码后的像素，直接绘制，不另存位图。
    let (picture, area) = app.shown_picture().unwrap();
    let rect = app.preview.picture_view.rect(picture, area).unwrap();
    assert_eq!((rect.w, rect.h), (8.0, 8.0));
    assert!(app.preview.picture_cache.is_none());

    // 其他程序替换了图片文件：重新解码。
    std::fs::write(&path, image_bytes_16()).unwrap();
    let later = web_time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let root = app.editor.root().unwrap().to_path_buf();
    app.apply_changes(plinth_editor::Changes {
        paths: vec![root.join("red.jpg")],
        rescan: false,
    });
    app.wait_for_images();
    let picture = app.editor.active().unwrap().picture().unwrap();
    assert_eq!((picture.width, picture.height), (16, 4));

    // 损坏的图片：显示原因，可以重试。
    std::fs::write(dir.join("broken.png"), b"\x89PNG\r\n\x1a\nbroken").unwrap();
    app.open_path(&dir.join("broken.png"));
    app.wait_for_images();
    let doc = app.editor.active().unwrap();
    assert!(doc.picture.is_none());
    assert!(matches!(
        &doc.unsupported,
        Some(plinth_editor::Unsupported::Unreadable(r)) if r.contains("无法解码")
    ));

    // 切换到其他标签：缩放后的缓存图不保留。
    app.new_file();
    paint(&mut app);
    assert!(app.preview.picture_cache.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回一张 16×4 像素的全白 PNG 的字节。
fn image_bytes_16() -> Vec<u8> {
    // 手写最小的 PNG：IHDR、一个 IDAT 块（deflate 存储块，不压缩）、IEND。
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let (w, h) = (16u32, 4u32);
    let mut raw = Vec::new();
    for _ in 0..h {
        raw.push(0);
        raw.extend(std::iter::repeat_n(255u8, (w * 3) as usize));
    }
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
    z.extend_from_slice(&raw);
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    // IHDR 的后五个字节：位深 8、颜色类型 2（RGB）、压缩方法 0、滤波方法 0、不隔行扫描（0）。
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[test]
fn pinned_tabs_stay_left_survive_closes_and_persist_in_session() {
    let dir = sample_folder("tabs-pinned");
    std::fs::write(dir.join("a.md"), "a").unwrap();
    std::fs::write(dir.join("b.md"), "b").unwrap();
    std::fs::write(dir.join("c.md"), "c").unwrap();
    std::fs::write(dir.join("d.md"), "d").unwrap();
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let (a, b, c, d) = (
        dir.join("a.md"),
        dir.join("b.md"),
        dir.join("c.md"),
        dir.join("d.md"),
    );

    let mut app = blank_app(true);
    app.open_path(&dir);
    app.open_file(&a, false);
    app.open_file(&b, false);
    app.open_file(&c, false);
    paint(&mut app);

    let tab_names = |app: &App| -> Vec<String> {
        app.editor
            .tabs()
            .iter()
            .map(|doc| doc.name().into_owned())
            .collect()
    };
    assert_eq!(tab_names(&app), ["a.md", "b.md", "c.md"]);

    // Pinning the third tab (`c.md`) moves it to the front of the tab strip.
    let c_id = app.editor.documents[2].id;
    app.set_tab_pinned(c_id, true);
    paint(&mut app);
    assert_eq!(tab_names(&app), ["c.md", "a.md", "b.md"]);
    assert!(app.editor.documents[0].is_pinned());
    assert!(!app.editor.documents[1].is_pinned());

    // Batch close actions (Action::CloseAllTabs, CloseOtherTabs, CloseLeft, CloseSaved) skip pinned tabs.
    app.activate_tab(0);
    app.run_action(crate::keymap::Action::CloseTab);
    assert_eq!(tab_names(&app), ["c.md", "a.md", "b.md"]);
    app.run_action(crate::keymap::Action::CloseAllTabs);
    assert_eq!(tab_names(&app), ["c.md"]);

    // In writing mode (`replaceable_active_tab`), a clean pinned tab is NOT replaced when opening another file.
    app.panels.sidebar.legacy_chrome = false;
    app.activate_tab(0);
    assert!(app.replaceable_active_tab().is_none());
    app.panels.sidebar.legacy_chrome = true;

    // Middle-click on pinned tab does not close it.
    app.open_file(&d, false);
    paint(&mut app);
    assert_eq!(tab_names(&app), ["c.md", "d.md"]);
    let pin_tab_rect = tab_rect(&app, 0);
    app.on_mouse_move(pin_tab_rect.x + 12.0, pin_tab_rect.y + 8.0);
    app.on_mouse_down(MouseButton::Middle);
    app.on_mouse_up(MouseButton::Middle);
    assert_eq!(tab_names(&app), ["c.md", "d.md"]);

    // Pinned tabs round-trip through state.json Session & restore_tabs_with.
    app.remember_session();
    let session = app.state.session_for(&dir).unwrap().clone();
    assert_eq!(session.pinned_tabs, vec![0]);
    let mut restored = plinth_editor::Editor::default();
    let _ = crate::app::restore_tabs_with(&mut restored, Some(&session), None, true);
    assert_eq!(restored.tabs().len(), 2);
    assert!(restored.documents[0].is_pinned());
    assert!(!restored.documents[1].is_pinned());

    // Clicking the pin icon in the tab's right action slot unpins it.
    let close_rect = app.hits.tabs.iter().find(|h| h.index == 0).unwrap().close;
    app.on_mouse_move(
        close_rect.x + close_rect.w * 0.5,
        close_rect.y + close_rect.h * 0.5,
    );
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.editor.documents[0].is_pinned());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn polish_middle_click_opens_an_additional_tab() {
    let dir = sample_folder("tree-middle");
    for name in ["current.md", "next.md"] {
        std::fs::write(dir.join(name), "# Note").unwrap();
    }
    for (pin, edit) in [(false, false), (true, false), (false, true)] {
        let mut app = app_with(&dir.join("current.md"), false);
        app.panels.sidebar.legacy_chrome = false;
        app.config.auto_save = Some(plinth_config::AutoSave::Off);
        let original = app.editor.active().unwrap().id;
        if pin {
            app.set_tab_pinned(original, true);
        }
        if edit {
            app.run(plinth_editor::Command::Insert("draft".into()));
        }
        paint(&mut app);
        let (x, y) = tree_row_center(&app, row_of(&app, "next.md"));
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Middle);
        app.on_mouse_up(MouseButton::Middle);
        assert_eq!(app.editor.documents.len(), 2);
        assert!(
            app.editor
                .active()
                .unwrap()
                .path
                .as_ref()
                .unwrap()
                .ends_with("next.md")
        );
        let kept = app
            .editor
            .documents
            .iter()
            .find(|doc| doc.id == original)
            .unwrap();
        assert_eq!(kept.is_pinned(), pin);
        assert_eq!(kept.is_dirty(), edit);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

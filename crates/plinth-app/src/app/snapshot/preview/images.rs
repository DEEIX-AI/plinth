//! 图片与 SVG 预览的测试：缩放、拖动和分栏预览。

use super::*;

#[test]
fn remote_images_come_from_the_cache_and_can_be_turned_off() {
    use crate::app::preview::markdown::{ImageSlot, image_path};

    // 一个不会联网的地址：先将已下载的文件放入缓存，预览直接读取缓存。
    let url = format!("https://example.invalid/{}/badge", std::process::id());
    let cached = image_path(None, &url, true).unwrap();
    assert_eq!(image_path(None, &url, false), None);
    std::fs::create_dir_all(cached.parent().unwrap()).unwrap();
    std::fs::write(&cached, LOGO).unwrap();

    let dir = sample_folder("md-remote");
    let path = dir.join("README.md");
    std::fs::write(&path, format!("![徽章]({url})\n")).unwrap();
    let mut app = app_with(&path, false);
    app.config.markdown_remote_images = Some(true);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert!(matches!(
        app.preview.markdown.images.get(&cached),
        Some(ImageSlot::Ready { pixels, .. }) if !pixels.is_empty()
    ));
    assert_eq!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .chars(),
        0
    );

    // 关闭联网：显示替代文字。
    let mut config = app.config.clone();
    config.markdown_remote_images = Some(false);
    app.adopt_config(config);
    assert_eq!(app.config.markdown_remote_images, Some(false));
    settle(&mut app);
    assert!(app.preview.markdown.images.is_empty());
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert_eq!(laid.text(0, laid.chars()), "徽章\n");

    let _ = std::fs::remove_file(&cached);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_image_cache_drops_old_and_partial_files() {
    use crate::app::preview::markdown::{CACHE_AGE, clean_cache};
    use web_time::{Duration, SystemTime};

    let dir = sample_folder("md-cache");
    std::fs::write(dir.join("used.png"), b"x").unwrap();
    std::fs::write(dir.join("old.png"), b"x").unwrap();
    std::fs::write(dir.join("half.part123"), b"x").unwrap();
    // 将时间推后 2 小时：未下载完的临时文件视为过期，图片仍保留。
    let later = SystemTime::now() + Duration::from_secs(2 * 3600);
    clean_cache(&dir, later);
    assert!(!dir.join("half.part123").exists());
    assert!(dir.join("old.png").exists());
    // 刚用过的文件更新过修改时间，保留；超过 30 天未用的删除。
    let file = std::fs::File::options()
        .write(true)
        .open(dir.join("used.png"))
        .unwrap();
    file.set_modified(later + CACHE_AGE).unwrap();
    clean_cache(&dir, later + CACHE_AGE + Duration::from_secs(60));
    assert!(dir.join("used.png").exists());
    assert!(!dir.join("old.png").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remote_images_require_explicit_consent() {
    let app = blank_app(false);
    assert!(!app.switch_on(crate::layout::Setting::RemoteImages));
}

#[test]
fn remote_images_can_be_enabled_after_the_first_layout() {
    use crate::app::preview::markdown::{ImageSlot, image_path};
    let url = format!("https://example.invalid/{}/enabled", std::process::id());
    let cached = image_path(None, &url, true).unwrap();
    std::fs::create_dir_all(cached.parent().unwrap()).unwrap();
    std::fs::write(&cached, LOGO).unwrap();
    let (mut app, dir) = live_doc("md-remote-enable", &format!("![]({url})\n"));
    let config_path = dir.join("config.json");
    app.store.config_path = Some(config_path.clone());
    assert!(app.preview.markdown.images.is_empty());

    // The desktop settings window owns a separate App and propagates the
    // saved preference to the already laid-out document.
    let mut plinth = crate::plinth::Plinth::new(None, None);
    let main = plinth.add_detached(app);
    let settings = plinth.settings_for_test(main, SettingsPage::Images);
    let side = crate::theme::SETTINGS_W;
    settings.frame.renderer = Some(Renderer::offscreen_with_glyphs(
        side,
        side,
        SCALE,
        settings.palette.frame_bg,
        shared_default_glyphs(),
    ));
    settings.measure_fonts();
    // The detached window starts with an empty layout. Size it before scrolling.
    settings.relayout();
    settings.settings_scroll_setting_into_view(Setting::RemoteImages);
    paint(settings);
    let layout = settings.settings_layout();
    let control = layout.row(Setting::RemoteImages).unwrap().control;
    assert!(control.y >= layout.body.y && control.bottom() <= layout.body.bottom());
    click_part(settings, SettingsPart::Switch(Setting::RemoteImages));
    assert!(settings.switch_on(Setting::RemoteImages));
    plinth.settle_for_test();

    let editor = plinth.app(main);
    assert!(editor.config.remote_images_enabled());
    assert!(Config::load_from(&config_path).0.remote_images_enabled());
    paint(editor);
    assert!(matches!(
        editor.hits.markdown_remote_images.as_slice(),
        [(_, plinth_typeset::RemoteImage::Loading(_))]
    ));
    settle(editor);
    assert!(editor.hits.markdown_remote_images.is_empty());
    assert!(matches!(editor.preview.markdown.images.get(&cached),
        Some(ImageSlot::Ready { pixels, .. }) if !pixels.is_empty()
    ));
    assert!(editor.hits.markdown_images.iter().any(|i| i.rect.w > 0.0));
    let _ = std::fs::remove_file(&cached);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remote_images_open_settings_without_consent_or_source_edits() {
    use crate::layout::Setting;
    let source = "Before\n\n![](https://example.invalid/lake.webp)\n\nAfter";
    let (mut app, dir) = live_doc("md-blocked-image", source);
    shoot(&mut app, "remote-blocked");
    let [(rect, plinth_typeset::RemoteImage::Blocked)] = app.hits.markdown_remote_images[..] else {
        panic!("Expected one disabled remote image");
    };
    assert!(rect.w > 120. && rect.h >= 30.);
    let point = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    app.on_mouse_move(point.0, point.1);
    settle_hover(&mut app);
    shoot(&mut app, "remote-hover");
    assert!(matches!(
        app.pointer.hover,
        Hover::Markdown(MarkdownHover::RemoteImage(_))
    ));
    assert!(
        app.hits
            .markdown_source_buttons
            .iter()
            .all(|b| !b.rect.contains(point.0, point.1))
    );
    click(&mut app, point);
    shoot(&mut app, "remote-settings");
    assert!(app.settings.open && app.settings.keyboard);
    assert_eq!(app.settings.selected, Setting::RemoteImages);
    assert!(!app.switch_on(Setting::RemoteImages));
    assert!(app.preview.markdown.images.is_empty());
    assert!(app.preview.markdown.session.drawer.open.is_none());
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remote_images_retry_only_the_failed_entry() {
    use crate::app::preview::markdown::{ImageSlot, image_path};
    let url = format!("https://example.invalid/{}/retry", std::process::id());
    let path = image_path(None, &url, true).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, LOGO).unwrap();
    let source = format!("before ![sample]({url}) after");
    let (mut app, dir) = live_doc("md-retry-image", &source);
    let mut config = app.config.clone();
    config.markdown_remote_images = Some(true);
    app.adopt_config(config);
    app.preview
        .markdown
        .images
        .insert_for_test(path.clone(), ImageSlot::Failed);
    settle(&mut app);
    shoot(&mut app, "remote-retry");
    let [(rect, plinth_typeset::RemoteImage::Failed(ref key))] =
        app.hits.markdown_remote_images[..]
    else {
        panic!("Expected retry");
    };
    assert_eq!(key, &path);
    let other = dir.join("elsewhere.png");
    app.preview
        .markdown
        .images
        .insert_for_test(other.clone(), ImageSlot::Failed);
    click(&mut app, (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5));
    settle(&mut app);
    assert!(app.hits.markdown_remote_images.is_empty());
    assert!(app.hits.markdown_images.iter().any(|i| i.rect.w > 0.));
    assert!(matches!(
        app.preview.markdown.images.get(&other),
        Some(ImageSlot::Failed)
    ));
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remote_images_block_linked_and_html_images_in_split_preview() {
    let source = "[![Link](https://example.invalid/link.png)](https://example.invalid/)\n\n<img alt=\"Example\" src=\"https://example.invalid/inline.png\">\n";
    let (mut app, dir) = live_doc("md-remote-split", source);
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    assert_eq!(app.hits.markdown_remote_images.len(), 2);
    let rect = app.hits.markdown_remote_images[0].0;
    let point = (rect.x + rect.w / 2., rect.y + 12.);
    app.pointer.modifiers = command_modifiers();
    app.on_mouse_move(point.0, point.1);
    assert!(matches!(
        app.pointer.hover,
        Hover::Markdown(MarkdownHover::Link(_))
    ));
    app.pointer.modifiers = Default::default();
    click(&mut app, point);
    assert!(app.settings.open);
    assert_eq!(app.settings.selected, Setting::RemoteImages);
    assert!(app.preview.markdown.images.is_empty());
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[inline(never)]
fn check_disk_reloads_modified_local_images() {
    let dir = sample_folder("ch03-disk-img");
    let png = dir.join("pic.png");
    let mut red = plinth_render::Image {
        width: 16,
        height: 16,
        pixels: vec![0xffff_0000; 16 * 16],
    };
    write_png(&png, &red).unwrap();
    let md = dir.join("doc.md");
    std::fs::write(&md, "text\n\n![pic](pic.png)\n").unwrap();

    let mut app = app_with(&md, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let canon = plinth_editor::canonical_path(&png);
    let first_px = match app.preview.markdown.images.get(&canon) {
        Some(crate::app::preview::markdown::ImageSlot::Ready { pixels, .. }) => pixels
            .first()
            .and_then(|p| p.rgba.get(..4).map(|s| s.to_vec())),
        _ => None,
    };
    assert_eq!(first_px, Some(vec![255, 0, 0, 255]));

    std::thread::sleep(std::time::Duration::from_millis(50));
    red.pixels.fill(0xff00_ff00);
    let green_path = dir.join("pic_new.png");
    write_png(&green_path, &red).unwrap();
    std::fs::rename(&green_path, &png).unwrap();

    app.check_disk();
    settle(&mut app);
    let updated_px = match app.preview.markdown.images.get(&canon) {
        Some(crate::app::preview::markdown::ImageSlot::Ready { pixels, .. }) => pixels
            .first()
            .and_then(|p| p.rgba.get(..4).map(|s| s.to_vec())),
        _ => None,
    };
    assert_eq!(updated_px, Some(vec![0, 255, 0, 255]));
    let _ = std::fs::remove_dir_all(&dir);
}

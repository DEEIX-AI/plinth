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

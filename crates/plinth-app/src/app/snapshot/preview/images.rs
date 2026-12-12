//! 图片与 SVG 预览的测试：缩放、拖动和分栏预览。

use super::*;

#[test]
fn split_sides_scroll_together() {
    // 文档足够长，两侧都能滚动。
    let dir = sample_folder("md-sync");
    let path = dir.join("LONG.md");
    let text: String = (0..60)
        .map(|i| format!("## 第 {i} 节\n\n第 {i} 节的正文。\n\n"))
        .collect();
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    let heading_y = |app: &App, i: usize| {
        app.preview
            .markdown
            .anchor_top(&format!("第-{i}-节"))
            .unwrap()
    };

    // 左侧滚到第 20 节的标题（第 80 行）：右侧的第 20 节也到达顶部。
    app.editor.active_mut().unwrap().scroll_line = 80.0;
    paint(&mut app);
    // 差值来自预览顶部的留白。
    let pad = app.preview.markdown.scroll() - heading_y(&app, 20);
    assert!((19.0..=33.0).contains(&pad), "{pad}");

    // 右侧滚到第 22 节：左侧同步到第 88 行。
    let target = heading_y(&app, 22) + pad;
    app.scroll_markdown(app.preview.markdown.scroll() - target);
    paint(&mut app);
    let line = app.editor.active().unwrap().scroll_line;
    assert!((line - 88.0).abs() < 0.5, "{line}");
    // 左侧没有再次滚动，右侧也不会被恢复到对齐位置。
    assert!((app.preview.markdown.scroll() - target).abs() < 1.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn clicking_an_image_shows_its_source_above_it() {
    let dir = sample_folder("md-image-click");
    std::fs::write(dir.join("logo.svg"), LOGO).unwrap();
    let path = dir.join("LIVE.md");
    std::fs::write(&path, "前\n\n![标志](logo.svg)\n\n后\n").unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    // 直接点击图片打开灯箱预览；关闭后悬停点击底部「编辑源码」按钮，光标进入原文且原文显示在上方。
    let shown = app.preview.markdown.full_text().unwrap();
    let (x, top) = point_of(&app, shown.find('前').unwrap());
    let (_, bottom) = point_of(&app, shown.chars().position(|c| c == '后').unwrap());
    app.on_mouse_move(x + 20.0, (top + bottom) / 2.0 + 20.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.preview.markdown.diagram.is_some());
    app.close_diagram_view();

    let image_hit = app.hits.markdown_images[0];
    app.on_mouse_move(image_hit.rect.x + 12.0, image_hit.rect.y + 12.0);
    paint(&mut app);
    let edit_btn = image_hit
        .overlay_layout(app.preview.markdown.area)
        .unwrap()
        .pill_buttons
        .into_iter()
        .find(|(_, a)| *a == crate::app::preview::markdown::resize::ImageAction::Edit)
        .unwrap()
        .0;
    super::click(
        &mut app,
        (edit_btn.x + edit_btn.w / 2.0, edit_btn.y + edit_btn.h / 2.0),
    );
    settle(&mut app);
    let at = app.live_caret_source().unwrap();
    let text = doc_text(&app);
    let image = text.find("![").unwrap();
    assert!((image..=text.find("后").unwrap() - 2).contains(&at), "{at}");
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains("![标志](logo.svg)\n"), "{shown:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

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

#[test]
fn dragging_the_split_divider_resizes_both_halves() {
    use plinth_editor::PreviewMode;
    use winit::event::MouseButton;

    let dir = sample_folder("split-divider-drag");
    let path = dir.join("a.csv");
    std::fs::write(&path, "a,b\n1,2\n").unwrap();
    let mut app = app_with(&path, false);
    app.choose_preview_mode(PreviewMode::Split);
    paint(&mut app);
    let (left, divider) = (app.layout.editor.w, app.layout.split_divider);
    assert!(divider.w > 0.0);
    let total = left + app.layout.split.w + 1.0;

    // 按住分隔线向右拖 100：源代码一侧变宽，预览一侧变窄，总宽度不变。
    let (x, y) = (divider.x + divider.w / 2.0, divider.y + divider.h / 2.0);
    app.on_mouse_move(x, y);
    assert_eq!(app.pointer.hover, Hover::SplitDivider);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x + 100.0, y);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!((app.layout.editor.w - (left + 100.0)).abs() <= 1.0);
    assert_eq!(app.layout.editor.w + app.layout.split.w + 1.0, total);

    // 拖到最左边：源代码一侧停在最小宽度，不再变窄。
    let divider = app.layout.split_divider;
    let x = divider.x + divider.w / 2.0;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(0.0, y);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(app.layout.editor.w, 240.0);

    // 双击分隔线：恢复为左右各占一半。
    let divider = app.layout.split_divider;
    let x = divider.x + divider.w / 2.0;
    app.on_mouse_move(x, y);
    for _ in 0..2 {
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
    }
    paint(&mut app);
    assert_eq!(app.preview.split_share, None);
    assert_eq!(app.layout.editor.w, left);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_keeps_only_the_images_on_screen() {
    use crate::app::preview::markdown::ImageSlot;

    // 24 张 800 × 600 的图，每张解码后 1.9 MB；图与图之间有文字，一屏放不下几张。
    const COUNT: usize = 24;
    let dir = sample_folder("md-many-images");
    let rgba = vec![200u8; 800 * 600 * 4];
    let png = plinth_editor::paste::encode_png(800, 600, &rgba).unwrap();
    let mut text = String::new();
    for i in 0..COUNT {
        std::fs::write(dir.join(format!("p{i}.png")), &png).unwrap();
        text.push_str(&format!(
            "第 {i} 张图之前的一段文字。\n\n![图 {i}](p{i}.png)\n\n"
        ));
    }
    let path = dir.join("IMAGES.md");
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    // 返回（已知宽高的图片数，留有像素的图片，留有解码后图片的张数）。
    let held = |app: &App| {
        let (mut ready, mut drawn, mut decoded) = (0, Vec::new(), 0);
        for (path, slot) in app.preview.markdown.images.iter() {
            if let ImageSlot::Ready {
                picture, pixels, ..
            } = slot
            {
                ready += 1;
                if !pixels.is_empty() {
                    drawn.push(path.file_name().unwrap().to_string_lossy().into_owned());
                }
                decoded += usize::from(picture.is_some());
            }
        }
        drawn.sort();
        (ready, drawn, decoded)
    };

    // 每张图的宽高都已知（排版需要），只有屏幕上的几张留有像素，解码后的图片全部释放。
    let (ready, top, decoded) = held(&app);
    assert_eq!(ready, COUNT);
    assert!(!top.is_empty() && top.len() < COUNT / 2, "{top:?}");
    assert!(top.contains(&"p0.png".to_owned()), "{top:?}");
    assert_eq!(decoded, 0);

    // 滚动到末尾：换成末尾的几张，开头的像素已经释放。
    let end = app.preview.markdown.height;
    app.preview.markdown.scroll_to(end);
    settle(&mut app);
    let (_, bottom, decoded) = held(&app);
    assert!(!bottom.is_empty() && bottom.len() < COUNT / 2, "{bottom:?}");
    assert!(
        bottom.contains(&format!("p{}.png", COUNT - 1)),
        "{bottom:?}"
    );
    assert!(!bottom.contains(&"p0.png".to_owned()), "{bottom:?}");
    assert_eq!(decoded, 0);

    // 滚回开头：已经释放的图片重新读取并绘制。
    app.preview.markdown.scroll_to(0.0);
    settle(&mut app);
    assert_eq!(held(&app).1, top);
}

#[test]
fn sidebar_splitter_drags_both_ways_while_image_lightbox_is_open() {
    let dir = sample_folder("md-image-sidebar-drag");
    std::fs::write(dir.join("logo.svg"), LOGO).unwrap();
    let path = dir.join("LIVE.md");
    std::fs::write(&path, "前\n\n![标志](logo.svg)\n\n后\n").unwrap();

    let mut app = app_with(&path, false);
    app.set_sidebar(true);
    app.panels.sidebar.width = 240.0;
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    paint(&mut app);

    // 点击 Markdown 中的图片打开灯箱，此时 `view.area` 紧贴侧栏分隔条右缘。
    let image_hit = app.hits.markdown_images[0];
    super::click(&mut app, (image_hit.rect.x + 12.0, image_hit.rect.y + 12.0));
    paint(&mut app);
    let view = app
        .preview
        .markdown
        .diagram
        .as_ref()
        .expect("图片灯箱应已打开");
    assert!(view.area.w > 0.0);

    // 抓住侧栏分隔条先左拖缩小，再不松手向右拖入图片灯箱覆盖区域（`view.area`）。
    let y = app.layout.editor.y + 40.0;
    let start_x = app.layout.splitter.x + app.layout.splitter.w / 2.0;
    app.on_mouse_move(start_x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(start_x - 40.0, y);
    paint(&mut app);
    assert!(app.panels.sidebar.width < 240.0);

    app.on_mouse_move(start_x + 80.0, y);
    assert!(
        app.panels.sidebar.width > 240.0,
        "右拖跨过灯箱区域后宽度应增大: {}",
        app.panels.sidebar.width
    );
    assert_eq!(
        app.pointer.cursor_icon,
        winit::window::CursorIcon::ColResize
    );
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);

    // 缩窄后松手，再重新抓住分隔条直接向右拖入 `view.area`，同样能正常拉宽侧栏。
    let narrowed_x = app.layout.splitter.x + app.layout.splitter.w / 2.0;
    app.on_mouse_move(narrowed_x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(narrowed_x - 60.0, y);
    paint(&mut app);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    let after_shrink = app.panels.sidebar.width;

    let grab_x = app.layout.splitter.x + app.layout.splitter.w / 2.0;
    app.on_mouse_move(grab_x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(grab_x + 70.0, y);
    assert!(
        app.panels.sidebar.width > after_shrink,
        "重新右拖后宽度应从 {after_shrink} 增大，实际为 {}",
        app.panels.sidebar.width
    );
    assert_eq!(
        app.pointer.cursor_icon,
        winit::window::CursorIcon::ColResize
    );
    app.on_mouse_up(MouseButton::Left);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn image_lightbox_bottom_thumbnail_strip_switches_and_scrolls() {
    use crate::app::preview::markdown::{DiagramTool, ThumbState, ViewerContent};
    use winit::dpi::PhysicalPosition;
    use winit::event::MouseScrollDelta;
    use winit::keyboard::{Key, NamedKey};

    // 1. 单图文档打开灯箱时不显示底部缩略图条。
    let single_dir = sample_folder("md-lightbox-single");
    std::fs::write(single_dir.join("logo.svg"), LOGO).unwrap();
    let single_path = single_dir.join("SINGLE.md");
    std::fs::write(&single_path, "![单图](logo.svg)\n").unwrap();
    let mut single_app = app_with(&single_path, false);
    paint(&mut single_app);
    single_app.set_preview_mode(PreviewMode::Preview);
    settle(&mut single_app);
    let hit = single_app.hits.markdown_images[0];
    super::click(
        &mut single_app,
        (hit.rect.x + hit.rect.w / 2.0, hit.rect.y + hit.rect.h / 2.0),
    );
    settle(&mut single_app);
    match &single_app
        .preview
        .markdown
        .diagram
        .as_ref()
        .expect("单图灯箱应已打开")
        .content
    {
        ViewerContent::Image(img) => {
            assert_eq!(img.gallery.len(), 1);
            assert_eq!(img.strip_rect.h, 0.0);
            assert!(img.footer_rect.h > 0.0);
        }
        ViewerContent::Mermaid { .. } => panic!("预期图片灯箱"),
    }
    let _ = std::fs::remove_dir_all(&single_dir);

    // 2. 多图文档打开灯箱时底部显示缩略图条，且信息胶囊位于缩略图条上方。
    const COUNT: usize = 16;
    let dir = sample_folder("md-lightbox-thumbs");
    let mut md = String::new();
    for i in 0..COUNT {
        let mut rgba = Vec::with_capacity(80 * 60 * 4);
        for _ in 0..(80 * 60) {
            rgba.extend_from_slice(&[((i * 17) % 255) as u8, 120, 210, 255]);
        }
        let png = plinth_editor::paste::encode_png(80, 60, &rgba).unwrap();
        std::fs::write(dir.join(format!("p{i}.png")), &png).unwrap();
        md.push_str(&format!("![图{i}](p{i}.png)\n\n"));
    }
    let path = dir.join("GALLERY.md");
    std::fs::write(&path, md).unwrap();

    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    let first = app.hits.markdown_images[0];
    super::click(
        &mut app,
        (
            first.rect.x + first.rect.w / 2.0,
            first.rect.y + first.rect.h / 2.0,
        ),
    );
    settle(&mut app);

    let (thumb0_rect, thumb1_rect, thumb2_rect, strip_rect, footer_rect, view_area) = {
        let view = app
            .preview
            .markdown
            .diagram
            .as_ref()
            .expect("多图灯箱应已打开");
        let ViewerContent::Image(img) = &view.content else {
            panic!("预期图片灯箱");
        };
        assert_eq!(img.gallery.len(), COUNT);
        assert!(img.strip_rect.h > 0.0);
        assert!(img.footer_rect.h > 0.0);
        assert!(img.footer_rect.bottom() <= img.strip_rect.y);

        let btn = |tool: DiagramTool| {
            view.buttons
                .iter()
                .find(|(_, t)| *t == tool)
                .map(|(r, _)| *r)
                .unwrap_or_else(|| panic!("缺少按钮 {tool:?}"))
        };
        let t0 = btn(DiagramTool::Thumb(0));
        let t1 = btn(DiagramTool::Thumb(1));
        let t2 = btn(DiagramTool::Thumb(2));
        match img.thumbs.get(&img.gallery[2].path) {
            Some(ThumbState::Ready(px)) => {
                assert_eq!(px.width, img.thumb_edge);
                assert_eq!(px.height, img.thumb_edge);
                // 圆角遮罩使四角像素完全透明，直接融合底层半透明遮罩。
                assert_eq!(px.rgba[3], 0);
            }
            _ => panic!("可见缩略图应已加载完成"),
        }
        (t0, t1, t2, img.strip_rect, img.footer_rect, view.area)
    };

    // 点击第 3 张缩略图切换图片。
    super::click(
        &mut app,
        (
            thumb2_rect.x + thumb2_rect.w / 2.0,
            thumb2_rect.y + thumb2_rect.h / 2.0,
        ),
    );
    settle(&mut app);
    {
        let view = app.preview.markdown.diagram.as_ref().unwrap();
        let ViewerContent::Image(img) = &view.content else {
            panic!("预期图片灯箱");
        };
        assert_eq!(img.index, 2);
        assert!(view.zoom.is_none());
    }

    // 点击缩略图间距和底部信息胶囊非按钮区域不会误关灯箱。
    let gap_x = (thumb0_rect.right() + thumb1_rect.x) / 2.0;
    let gap_y = strip_rect.y + strip_rect.h / 2.0;
    super::click(&mut app, (gap_x, gap_y));
    assert!(app.preview.markdown.diagram.is_some());

    let pill_mid_x = footer_rect.x + footer_rect.w / 2.0;
    let pill_mid_y = footer_rect.y + footer_rect.h / 2.0;
    super::click(&mut app, (pill_mid_x, pill_mid_y));
    assert!(app.preview.markdown.diagram.is_some());

    // 在缩略图条上滚轮仅横向滚动缩略图，不平移主图。
    app.on_mouse_move(
        strip_rect.x + strip_rect.w / 2.0,
        strip_rect.y + strip_rect.h / 2.0,
    );
    app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
        0.0, -120.0,
    )));
    paint(&mut app);
    {
        let view = app.preview.markdown.diagram.as_ref().unwrap();
        let ViewerContent::Image(img) = &view.content else {
            panic!("预期图片灯箱");
        };
        assert!(img.thumb_scroll > 0.0, "滚轮应推动缩略图横向滚动");
        assert_eq!(view.pan, (0.0, 0.0), "缩略图条内滚轮不应平移主图");
    }

    // 键盘连续向右切换到尾部图片时，缩略图条自动显现目标项。
    for _ in 0..12 {
        assert!(app.diagram_view_key(&Key::Named(NamedKey::ArrowRight), "", false));
    }
    settle(&mut app);
    {
        let view = app.preview.markdown.diagram.as_ref().unwrap();
        let ViewerContent::Image(img) = &view.content else {
            panic!("预期图片灯箱");
        };
        assert_eq!(img.index, 14);
        assert!(img.thumb_scroll > 0.0);
        assert!(
            view.buttons
                .iter()
                .any(|(_, t)| *t == DiagramTool::Thumb(14))
        );
    }

    // 点击遮罩空白处关闭灯箱。
    super::click(&mut app, (view_area.x + 8.0, view_area.y + 8.0));
    assert!(app.preview.markdown.diagram.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

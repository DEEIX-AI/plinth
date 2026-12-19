//! `markdown` 的测试：等待后台解析、读图和绘制完成的辅助方法，以及下载的 SVG 徽章绘制文字。

use super::*;

impl MarkdownPreview {
    /// 按指定顺序投递解析结果，测试真正的接收路径而不依赖线程完成的时机。
    pub(in crate::app) fn queue_parse_result(
        &self,
        doc: DocumentId,
        revision: u64,
        opts: markdown::ParseOptions,
        source: &str,
    ) {
        let parsed = markdown::parse_with_options(source, opts);
        assert!(
            self.sender
                .send(Done::Parsed(
                    doc,
                    revision,
                    opts,
                    parsed,
                    std::time::Duration::ZERO
                ))
                .is_ok()
        );
    }

    /// The revision whose parsed Markdown has been applied to the preview.
    pub(crate) fn parsed_revision(&self) -> Option<u64> {
        self.checked
    }

    /// 测试用：后台还有没做完的解析、读图、画图或灯箱缩略图生成。
    pub fn is_busy(&self) -> bool {
        let viewer_busy = self.diagram.as_ref().is_some_and(|view| {
            matches!(
                &view.content,
                ViewerContent::Image(img)
                    if img.loading || img.thumbs.values().any(|s| matches!(s, ThumbState::Loading))
            )
        });
        self.pending.is_some() || self.images.is_busy() || viewer_busy
    }

    /// 测试用：等一个后台结果，最多等 10 秒。
    fn wait(&self) -> Option<Done> {
        self.receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .ok()
    }
}

impl App {
    /// 测试用：等后台正在做的解析、读图和绘制全部完成并收下结果（绘制一帧可能又提出新的
    /// 任务，调用方再次调用）。
    pub(crate) fn wait_for_markdown(&mut self) {
        self.advance_markdown();
        while self.preview.markdown.is_busy() {
            let done = self.preview.markdown.wait().expect("Markdown 预览超时");
            // 放回通道，按正常路径收下。
            let _ = self.preview.markdown.sender.send(done);
            self.poll_markdown();
            self.advance_markdown();
        }
    }
}

#[test]
fn file_links_stay_local() {
    let doc = Some(Path::new("/repo/docs/README.md"));
    assert_eq!(
        local_target(doc, "file:///Applications/Calculator.app"),
        Some(PathBuf::from("/Applications/Calculator.app"))
    );
    assert_eq!(
        local_target(doc, "file://host/a%20b.md#top"),
        Some(PathBuf::from("/a b.md"))
    );
    assert_eq!(
        local_target(doc, "guide.md"),
        Some(PathBuf::from("/repo/docs/guide.md"))
    );
    let (abs_guide, abs_file_url, abs_app, abs_img, abs_img_url) = if cfg!(windows) {
        (
            "C:/abs/path/guide.md",
            "file:///C:/Applications/Calculator.app",
            "C:/Applications/Calculator.app",
            "C:/abs/img.png",
            "file:///C:/abs/img.png",
        )
    } else {
        (
            "/abs/path/guide.md",
            "file:///Applications/Calculator.app",
            "/Applications/Calculator.app",
            "/abs/img.png",
            "file:///abs/img.png",
        )
    };
    assert_eq!(
        local_target(None, abs_guide),
        Some(PathBuf::from(abs_guide))
    );
    assert_eq!(
        local_target(None, abs_file_url),
        Some(PathBuf::from(abs_app))
    );
    assert_eq!(local_target(None, "guide.md"), None);
    for url in [
        "https://a.dev",
        "smb://host/share",
        "mailto:a@b.c",
        "data:image/png;base64,AA==",
        "",
    ] {
        assert_eq!(local_target(doc, url), None, "{url}");
    }
    assert!(image_path(None, abs_img, false).is_some());
    assert!(image_path(None, abs_img_url, false).is_some());
    assert_eq!(image_path(None, "./rel.png", false), None);
    let data = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    assert!(image_path(None, data, false).is_some());
    assert!(
        matches!(images::parse_data_image_url(data), Some((false, bytes)) if !bytes.is_empty())
    );
    assert!(matches!(
        images::parse_data_image_url("data:image/svg+xml,%3Csvg/%3E"),
        Some((true, bytes)) if bytes == b"<svg/>"
    ));
}

#[test]
fn image_pool_coalesces_loading_batch_and_defers_during_typing() {
    use images::{ImagePool, LoadedImage};
    use plinth_preview::image::Dimensions;

    let mut pool = ImagePool::default();
    let p1 = PathBuf::from("/tmp/a.png");
    let p2 = PathBuf::from("/tmp/b.png");
    pool.insert_for_test(p1.clone(), ImageSlot::Loading);
    pool.insert_for_test(p2.clone(), ImageSlot::Loading);
    assert!(pool.has_loading());

    let t0 = web_time::Instant::now();
    let dims = Dimensions {
        width: 100,
        height: 80,
        density: 1,
    };
    assert!(pool.finish_load(p1.clone(), Ok(LoadedImage::Probed(dims, None)), t0));
    assert!(pool.has_loading());
    assert!(!pool.ready_to_relayout(t0));
    assert!(pool.relayout_due().is_some());
    assert!(pool.begin_layout(t0, false).1.is_empty());

    // 超过合并窗口后即使仍有加载中图片也会触发重排。
    let later = t0 + std::time::Duration::from_millis(60);
    assert!(pool.ready_to_relayout(later));

    // 最后一张加载完成后立即可重排，但在打字帧（defer_loaded=true）期间延后到下一 tick。
    let t1 = t0 + std::time::Duration::from_millis(5);
    assert!(pool.finish_load(p2.clone(), Ok(LoadedImage::Probed(dims, None)), t1));
    assert!(!pool.has_loading());
    assert!(pool.ready_to_relayout(t1));
    assert!(pool.begin_layout(t1, true).1.is_empty());
    assert!(pool.relayout_due().is_some());

    let (_, flushed) = pool.begin_layout(t1, false);
    assert_eq!(flushed, vec![p1, p2]);
    assert!(pool.relayout_due().is_none());
}

#[test]
fn probed_image_with_corrupt_body_transitions_to_failed_on_draw() {
    use images::{ImagePool, LoadedImage};
    use plinth_preview::image::Dimensions;

    let mut pool = ImagePool::default();
    let p = PathBuf::from("/tmp/corrupt-body.png");
    pool.insert_for_test(p.clone(), ImageSlot::Loading);
    let t0 = web_time::Instant::now();
    assert!(pool.finish_load(
        p.clone(),
        Ok(LoadedImage::Probed(
            Dimensions {
                width: 32,
                height: 32,
                density: 1,
            },
            None,
        )),
        t0,
    ));
    assert!(matches!(
        pool.get(&p),
        Some(ImageSlot::Ready { picture: None, .. })
    ));
    assert_eq!(pool.begin_layout(t0, false).1, vec![p.clone()]);

    pool.cancel_draw(&p);
    assert!(matches!(pool.get(&p), Some(ImageSlot::Failed)));
    let (_, loaded) = pool.begin_layout(t0, false);
    assert_eq!(loaded, vec![p]);
}

#[test]
fn svg_sniffer_handles_case_bom_whitespace_and_rejects_binary_headers() {
    assert!(images::looks_like_svg(b"<svg width=\"10\"></svg>"));
    assert!(images::looks_like_svg(b"<SVG></SVG>"));
    assert!(images::looks_like_svg(b"<svg/>"));
    assert!(images::looks_like_svg(
        b"\xEF\xBB\xBF<?xml version=\"1.0\"?>\n<!-- comment -->\n<Svg\n viewBox=\"0 0 1 1\"/>"
    ));

    assert!(!images::looks_like_svg(b""));
    assert!(!images::looks_like_svg(b"<svgfoo></svgfoo>"));
    assert!(!images::looks_like_svg(b"<svg\0></svg>"));
    assert!(!images::looks_like_svg(
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR<svg ></svg>"
    ));
    assert!(!images::looks_like_svg(b"\xFF\xD8\xFF\xE0<svg ></svg>"));
    assert!(!images::looks_like_svg(b"GIF89a<svg ></svg>"));
    assert!(!images::looks_like_svg(b"RIFF\x12\x34\x56\x78WEBP<svg />"));
}

#[test]
fn an_old_region_request_cannot_clear_a_new_request_at_the_same_path() {
    use super::images::{ImagePool, ImageSlot, ImageTarget};
    let path = PathBuf::from("screenshot.png");
    let mut pool = ImagePool::default();
    let target = ImageTarget {
        size: (400, 10000),
        region: Some([0, 100, 400, 900]),
    };
    let current = Arc::new(target);
    let stale = Arc::new(target);
    pool.insert_for_test(
        path.clone(),
        ImageSlot::Ready {
            width: 400,
            height: 10000,
            density: 1,
            stamp: None,
            picture: None,
            pixels: Vec::new(),
            regions: Vec::new(),
            drawing: Some(Arc::clone(&current)),
            last_used: 0,
        },
    );
    pool.set_visible_missing(HashSet::from([path.clone()]));
    assert!(!pool.finish_request(&path, &stale, None));
    assert!(pool.is_busy());
    assert!(pool.finish_request(&path, &current, None));
    assert!(matches!(pool.get(&path), Some(ImageSlot::Failed)));
}

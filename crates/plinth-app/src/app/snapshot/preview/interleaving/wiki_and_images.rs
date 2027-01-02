//! Wiki 图片、笔记嵌入与图像尺寸调整交错编辑。

use super::*;

#[test]
fn wiki_image_uses_only_an_unambiguous_local_reference_in_this_document() {
    let dir = sample_folder("md-wiki-image");
    let path = dir.join("images.md");
    let name = "attack-rate-heatmap.png";
    let png = plinth_editor::paste::encode_png(40, 20, &[100; 40 * 20 * 4]).unwrap();
    for folder in ["images", "other"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(dir.join(folder).join(name), &png).unwrap();
    }
    let source = format!(
        "![[{name}|300]]\n\n![热力图](./images/{name})\n\n![](images/{name})\n\n![标准缺图]({name})\n\n![[缺图.png|别名]]\n"
    );
    std::fs::write(&path, &source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.contains("标准缺图") && shown.contains("缺图.png") && shown.contains("别名"),
        "{shown:?}"
    );
    assert_eq!(app.hits.markdown_images.len(), 3, "{shown:?}");
    let rect = app.hits.markdown_images[0].rect;
    assert_eq!((rect.w, rect.h), (300.0, 150.0));
    // 仅在文末新增同名引用，原先命中的首块也必须重新判定。
    app.editor.active_mut().unwrap().selection =
        plinth_core::Selection::point(source.chars().count());
    app.run(Command::Paste(format!("\n![](other/{name})\n")));
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(shown.contains(name) && !shown.contains("300"), "{shown:?}");
    assert!(app.hits.markdown_images.iter().all(|i| i.rect.w < 300.0));
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(app.hits.markdown_images[0].rect.w, 300.0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wiki_image_menu_writes_column_pixels_and_keeps_the_local_match() {
    use crate::app::input::context_menu::MenuCommand;
    let dir = sample_folder("md-wiki-image-resize");
    std::fs::create_dir_all(dir.join("images")).unwrap();
    let png = plinth_editor::paste::encode_png(80, 40, &[90; 80 * 40 * 4]).unwrap();
    std::fs::write(dir.join("images/heat.png"), png).unwrap();
    let path = dir.join("images.md");
    let source = "![[heat.png|热力图|300x100]]\n\n![原图](images/heat.png)\n";
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    app.config.markdown_content_width = Some(501);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(app.hits.markdown_images[0].rect.w, 300.0);
    for (percent, px) in [(25, 125), (50, 251), (75, 376), (100, 501), (0, 80)] {
        let at = center(app.hits.markdown_images[0].rect);
        right_click(&mut app, at);
        app.run_menu_command(MenuCommand::ImageWidth(percent));
        settle(&mut app);
        let suffix = if percent == 0 {
            String::new()
        } else {
            format!("|{px}")
        };
        assert_eq!(doc_text(&app), source.replace("|300x100", &suffix));
        assert_eq!(app.hits.markdown_images[0].block, 0);
        assert_eq!(app.hits.markdown_images[0].rect.w, px as f32);
        app.run(Command::Undo);
        settle(&mut app);
        assert_eq!(doc_text(&app), source);
        assert_eq!(app.hits.markdown_images[0].rect.h, 100.0);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pending_resize_cannot_retarget_another_image_after_repaint() {
    let dir = sample_folder("md-late-resize");
    let path = dir.join("images.md");
    let png = plinth_editor::paste::encode_png(48, 40, &[100; 48 * 40 * 4]).unwrap();
    std::fs::write(dir.join("a.png"), png).unwrap();
    std::fs::write(&path, "![旧](a.png)\n").unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let old = app.hits.markdown_images[0];
    app.preview.markdown.menu_image = Some(old);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(0);
    app.run(Command::Paste("![新](a.png)\n\n".into()));
    settle(&mut app);
    let current = app.hits.markdown_images[0];
    assert_eq!((current.block, current.item), (old.block, old.item));
    let before = doc_text(&app);
    app.resize_image_to(50);
    assert_eq!(doc_text(&app), before);
    app.preview.markdown.menu_image = Some(current);
    app.resize_image_to(50);
    assert!(doc_text(&app).contains("50%"));
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ime_before_an_image_does_not_change_arrow_or_delete_semantics() {
    for key in [NamedKey::ArrowRight, NamedKey::Delete] {
        for redraw in [true, false] {
            let (mut app, dir) = live_doc("md-fast-image", "段落 ![图](missing.png) 结尾");
            put_caret(&mut app, "段落 ", true);
            app.start_live_editing();
            app.on_ime(Ime::Commit("输入".into()));
            if redraw {
                settle(&mut app);
            }
            named_key(&mut app, key);
            app.insert_typed_text("x".into());
            settle(&mut app);
            let expected = if key == NamedKey::ArrowRight {
                "段落 输入![图](missing.png)x| 结尾"
            } else {
                "段落 输入x| 结尾"
            };
            assert_eq!(with_caret(&app), expected, "{key:?} redraw={redraw}");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[test]
fn left_across_an_image_after_typing_to_its_right_skips_the_whole_image() {
    let image = "![图](a.png)";
    let text = format!("~~~md\n围栏内容示例\n~~~\n\n{image} 尾");
    let (mut app, dir) = live_doc("md-late-image-left", &text);
    put_caret(&mut app, image, true);
    app.start_live_editing();
    app.preview.markdown.background_only = true;
    let commit = "输入一段中文";
    app.on_ime(Ime::Commit(commit.into()));
    for _ in 0..=commit.chars().count() {
        named_key(&mut app, NamedKey::ArrowLeft);
    }
    assert_eq!(
        with_caret(&app),
        format!("~~~md\n围栏内容示例\n~~~\n\n|{image}{commit} 尾")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tall_image_scroll_and_lightbox_use_original_pixels_in_bounded_regions() {
    use crate::app::preview::markdown::{ImageSlot, ViewerContent};
    let dir = sample_folder("md-tall-region");
    let path = dir.join("tall.png");
    let doc = dir.join("README.md");
    let (width, height) = (144, 10000);
    let data: Vec<_> = (0..height)
        .flat_map(|y| [if y % 2 == 0 { 255 } else { 0 }, 0, 0, 255].repeat(width))
        .collect();
    std::fs::write(
        &path,
        plinth_editor::paste::encode_png(width, height, &data).unwrap(),
    )
    .unwrap();
    std::fs::write(&doc, "![长图](tall.png)\n").unwrap();
    let mut app = app_with(&doc, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let path = plinth_editor::canonical_path(&path);
    let check = |app: &App| {
        let Some(ImageSlot::Ready {
            pixels, regions, ..
        }) = app.preview.markdown.images.get(&path)
        else {
            panic!("image not loaded")
        };
        assert!(pixels.is_empty());
        assert!(regions.len() <= 2);
        let r = &regions[0];
        assert!(r.pixels.height < r.size.1 / 2);
        assert!(r.pixels.rgba.as_chunks::<4>().0.iter().any(|p| p[0] == 255));
        assert!(r.pixels.rgba.as_chunks::<4>().0.iter().any(|p| p[0] == 0));
        r.origin.1
    };
    assert_eq!(check(&app), 0);
    app.preview.markdown.set_scroll(4200.0);
    settle(&mut app);
    assert!(check(&app) > 0);
    app.open_image_view(app.hits.markdown_images[0]);
    paint(&mut app);
    // Tall images now open anchored at width-fit; press 0 to switch to fit-to-window first.
    assert!(app.diagram_view_key(&winit::keyboard::Key::Character("0".into()), "0", false));
    paint(&mut app);
    let view = app.preview.markdown.diagram.as_ref().unwrap();
    assert!(view.fit < 0.1);
    let from = view.fit;
    app.zoom_diagram(1.25, None);
    assert!((app.preview.markdown.diagram.as_ref().unwrap().scale() - from * 1.25).abs() < 0.001);
    app.preview.markdown.diagram.as_mut().unwrap().zoom = Some(1.0);
    app.wait_for_images();
    let ViewerContent::Image(img) = &app.preview.markdown.diagram.as_ref().unwrap().content else {
        panic!("missing lightbox")
    };
    let detail = img.rendered.as_ref().unwrap();
    assert!(detail.origin.1 > 0 && detail.pixels.height < detail.size.1 / 2);
    assert!(
        detail
            .pixels
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] == 255)
    );
    // 超出原图分辨率后继续放大仍用同一块原像素。
    let bounds = (
        detail.origin,
        detail.size,
        detail.pixels.width,
        detail.pixels.height,
    );
    assert_eq!(detail.size, (width as u32, height as u32));
    app.zoom_diagram(2.0, None);
    app.wait_for_images();
    let ViewerContent::Image(img) = &app.preview.markdown.diagram.as_ref().unwrap().content else {
        panic!("missing lightbox")
    };
    let zoomed = img.rendered.as_ref().unwrap();
    assert_eq!(
        (
            zoomed.origin,
            zoomed.size,
            zoomed.pixels.width,
            zoomed.pixels.height
        ),
        bounds
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wiki_root_images_use_exact_directories_after_document_relative_paths() {
    let dir = plinth_editor::canonical_path(&sample_folder("md-embedded-images"));
    let root = dir.join("主库");
    let folder = root.join("笔记");
    let attachments = root.join("附件/It's A B");
    std::fs::create_dir_all(&attachments).unwrap();
    std::fs::create_dir_all(folder.join("附件/It's A B")).unwrap();
    let path = folder.join("正文.md");
    let image = |w: usize| plinth_editor::paste::encode_png(w, 40, &vec![99; w * 40 * 4]).unwrap();
    std::fs::write(attachments.join("图.png"), image(80)).unwrap();
    std::fs::write(attachments.join("优先.png"), image(80)).unwrap();
    std::fs::write(folder.join("附件/It's A B/优先.png"), image(40)).unwrap();
    let src = "![[附件%2FIt%27s%20A%20B%2F图.png|160]]\n\n> ![[附件/It's A B/优先.png]]\n\n![[./附件/It's A B/图.png]]\n\n![相对](附件/It%27s%20A%20B/图.png)\n\n![[其他/图.png|别名]]\n";
    std::fs::write(&path, src).unwrap();
    let mut app = app_with(&root, false);
    app.open_path(&path);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let shown = app.preview.markdown.full_text().unwrap();
    let sizes = app
        .hits
        .markdown_images
        .iter()
        .map(|img| (img.rect.w, img.rect.h))
        .collect::<Vec<_>>();
    assert_eq!(sizes, [(160., 80.), (40., 40.)], "{shown:?}");
    assert!(
        shown.contains("其他/图.png") && shown.contains("别名") && shown.contains("相对"),
        "{shown:?}"
    );
    let hit = app.hits.markdown_images[0];
    let (x, y) = center(hit.rect);
    app.markdown_context_target(x, y);
    let expected = attachments.join("图.png");
    assert_eq!(app.preview.markdown.menu_picture.as_ref(), Some(&expected));
    app.open_image_view(hit);
    let crate::app::preview::markdown::ViewerContent::Image(img) =
        &app.preview.markdown.diagram.as_ref().unwrap().content
    else {
        panic!("missing gallery")
    };
    assert_eq!(img.gallery[img.index].path, expected);
    app.preview.markdown.diagram = None;
    let extra = dir.join("第二库");
    std::fs::create_dir_all(extra.join("附件/It's A B")).unwrap();
    std::fs::create_dir_all(extra.join("笔记")).unwrap();
    let other_image = extra.join("附件/It's A B/图.png");
    std::fs::write(&other_image, image(120)).unwrap();
    let other = extra.join("笔记/正文.md");
    std::fs::write(&other,"- ![[附件/It's A B/图.png]]\n\n| 表格 |\n| --- |\n| ![[附件/It's A B/图.png]] |\n\n![[附件/It's A B/优先.png]]\n").unwrap();
    app.add_folder(&extra);
    app.open_path(&other);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    assert_eq!(app.hits.markdown_pictures.len(), 2);
    assert!(
        app.hits
            .markdown_pictures
            .iter()
            .all(|(_, p)| p == &other_image)
    );
    app.open_path(&path);
    settle(&mut app);
    assert_eq!(app.hits.markdown_pictures[0].1, expected);
    assert_eq!(doc_text(&app), src);
    std::fs::remove_dir_all(dir).unwrap();
}

fn indexed_note_preview(path: &std::path::Path) -> App {
    let mut app = app_with(path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    for _ in 0..200 {
        app.poll_note_links();
        if app.note_links.index.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    settle(&mut app);
    assert!(app.note_links.index.is_some());
    app
}

#[test]
fn wiki_relocation_opens_the_moved_note_from_its_rewritten_embed() {
    use crate::app::hits::MarkdownHit;
    use crate::app::workspace::relocate::{disk_note, plan_links};
    use plinth_typeset::PreviewAction;
    let dir = plinth_editor::canonical_path(&sample_folder("md-relocated-embed"));
    std::fs::create_dir(dir.join("A")).unwrap();
    let source = dir.join("Home.md");
    let from = dir.join("Draft.md");
    let to = dir.join("A/Plan.v2.md");
    std::fs::write(&source, "![[Draft#章节|计划]]\n").unwrap();
    std::fs::write(&from, "# 章节").unwrap();
    std::fs::write(dir.join("Plan.v2.md"), "# Other").unwrap();
    std::fs::rename(&from, &to).unwrap();
    let (edits, report) = plan_links(&dir, &from, &to, false, |_| true, disk_note);
    assert!(report.complete());
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].path, source);
    std::fs::write(&source, &edits[0].next_text).unwrap();
    let mut app = indexed_note_preview(&source);
    let card = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, hit)| {
            matches!(
                hit,
                MarkdownHit::Action(PreviewAction::OpenNoteEmbed(t))
                    if t.as_ref() == "A/Plan.v2.md#章节"
            )
        })
        .expect("rewritten reference should still render as a note card")
        .0;
    super::click(&mut app, center(card));
    settle(&mut app);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&to));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wiki_note_embeds_resolve_after_indexing_without_changing_ordinary_links() {
    use crate::app::hits::MarkdownHit;
    use plinth_preview::note_links::LinkTarget;
    use plinth_typeset::PreviewAction;
    let dir = plinth_editor::canonical_path(&sample_folder("md-embedded-notes"));
    std::fs::create_dir_all(dir.join("资料")).unwrap();
    let target = dir.join("资料/目标.md");
    std::fs::write(&target, "# 章节\n\n![[首页]]\n").unwrap();
    for f in ["同名.md", "资料/同名.md"] {
        std::fs::write(dir.join(f), "# 同名").unwrap();
    }
    let src = "[[目标]] 与 [标准链接](资料/目标.md)\n\n![[目标]]\n\n句中 ![[资料/目标.md#章节|别名]] 继续。\n\n![[同名]]\n\n![[不存在]]\n";
    let path = dir.join("首页.md");
    std::fs::write(&path, src).unwrap();
    let mut app = indexed_note_preview(&path);
    let links = &app.hits.markdown_links;
    let embeds = links
        .iter()
        .filter_map(|(r, hit)| match hit {
            MarkdownHit::Action(PreviewAction::OpenNoteEmbed(t)) => Some((center(*r), t.as_ref())),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        embeds.iter().map(|(_, s)| *s).collect::<Vec<_>>(),
        ["目标", "资料/目标.md#章节", "同名"],
        "{links:?}"
    );
    assert!(
        links
            .iter()
            .any(|(_, h)| matches!(h, MarkdownHit::Link(LinkTarget::Wiki(_))))
    );
    assert!(links.iter().any(|(_, h)| matches!(
        h,
        MarkdownHit::Link(LinkTarget::LocalPath(p)) if p.ends_with(".md")
    )));
    assert!(app.hits.markdown_images.is_empty());
    assert_eq!(doc_text(&app), src);
    let (unique, duplicate) = (embeds[0].0, embeds[2].0);
    super::click(&mut app, duplicate);
    assert!(app.overlays.picker.open);
    paint(&mut app);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&path));
    app.overlays.picker.open = false;
    settle(&mut app);
    app.track_navigation();
    super::click(&mut app, unique);
    settle(&mut app);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&target));
    app.navigate(false);
    settle(&mut app);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&path));
    let back = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, h)| {
            matches!(
                h,
                MarkdownHit::Action(PreviewAction::OpenNoteEmbed(t)) if t.as_ref() == "目标"
            )
        })
        .unwrap()
        .0;
    assert!((center(back).1 - unique.1).abs() < 2.);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn clicking_right_after_external_link_icon_lands_on_following_text() {
    let dir = sample_folder("md-ext-link-caret");
    let path = dir.join("links.md");
    let source = "[abc](https://example.com) def\n\nother\n";
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    // Start unfocused on the link line so the collapsed link geometry is active.
    put_caret(&mut app, "other", true);
    settle(&mut app);
    let link_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, h)| {
            matches!(
                h,
                crate::app::hits::MarkdownHit::Link(
                    plinth_preview::note_links::LinkTarget::External(u)
                ) if u == "https://example.com"
            )
        })
        .expect("external link hit")
        .0;
    let y = center(link_rect).1;
    // The icon is included in the hit area and adds no source bytes.
    assert_eq!(
        app.preview.markdown.source_at(link_rect.right() + 1.0, y),
        Some("[abc](https://example.com)".len()),
        "position right after external link should map directly to the space byte"
    );
    // Click at the trailing edge of the icon.
    super::click(&mut app, (link_rect.right() - 1.0, y));
    settle(&mut app);
    let at_end = with_caret(&app);
    assert!(
        at_end.starts_with("[abc](https://example.com)| def")
            || at_end.starts_with("[abc|](https://example.com) def"),
        "caret right at external link edge drifted: {at_end:?}"
    );
    // Click the text immediately following the icon.
    put_caret(&mut app, "other", true);
    settle(&mut app);
    let link_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, h)| {
            matches!(
                h,
                crate::app::hits::MarkdownHit::Link(
                    plinth_preview::note_links::LinkTarget::External(u)
                ) if u == "https://example.com"
            )
        })
        .expect("external link hit")
        .0;
    super::click(&mut app, (link_rect.right() + 6.0, center(link_rect).1));
    settle(&mut app);
    let after_link = with_caret(&app);
    assert!(
        after_link.starts_with("[abc](https://example.com) |def")
            || after_link.starts_with("[abc](https://example.com) d|ef"),
        "caret just after external link drifted: {after_link:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn html_image_resize_preserves_unicode_spacing_and_undo_restores_the_caret() {
    let dir = sample_folder("md-resize-unicode");
    let path = dir.join("images.md");
    let png = plinth_editor::paste::encode_png(48, 40, &[100; 48 * 40 * 4]).unwrap();
    std::fs::write(dir.join("a.png"), png).unwrap();
    // A standalone malformed tag is literal Markdown. An HTML block exposes it to the menu.
    let source = "前文\n\n<p><img src=\"a.png\" alt=\"示例\" /　></p>\n\n后文\n";
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    put_caret(&mut app, "后文", true);
    app.preview.markdown.menu_image = Some(app.hits.markdown_images[0]);
    app.resize_image_to(50);
    assert_eq!(
        doc_text(&app),
        source.replace(" /　>", " width=\"50%\" /　>")
    );
    app.run(Command::Undo);
    assert_eq!(with_caret(&app), source.replace("后文", "后文|"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tall_image_lightbox_preserves_reading_position_on_open_pan_and_close() {
    use crate::app::preview::markdown::{ViewerContent, image_stage};

    let dir = sample_folder("md-tall-lightbox-anchor");
    let path = dir.join("note.md");
    let w = 600usize;
    let h = 12000usize;
    let tall_png = plinth_editor::paste::encode_png(w, h, &vec![180; w * h * 4]).unwrap();
    let short_png = plinth_editor::paste::encode_png(300, 200, &vec![120; 300 * 200 * 4]).unwrap();
    std::fs::write(dir.join("report.png"), tall_png).unwrap();
    std::fs::write(dir.join("short.png"), short_png).unwrap();
    std::fs::write(&path, "上文。\n\n![逐行清单](report.png)\n\n下文。\n").unwrap();

    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    app.wait_for_images();
    settle(&mut app);

    // Scroll so the middle of the tall image sits centered in the document viewport.
    let img_hit = app.hits.markdown_images[0];
    let img_top = app.preview.markdown.scroll() + img_hit.rect.y - app.preview.markdown.area.y;
    let viewport_h = app.preview.markdown.area.h;
    let mid_scroll = (img_top + img_hit.rect.h * 0.5 - viewport_h * 0.5).max(0.0);
    app.preview.markdown.set_scroll(mid_scroll);
    settle(&mut app);

    let hit_mid = app.hits.markdown_images[0];
    let viewport = app.preview.markdown.area;
    let vis = hit_mid.rect.intersect(viewport);
    let expected_ratio = ((vis.y + vis.h * 0.5) - hit_mid.rect.y) / hit_mid.rect.h;
    assert!(
        (expected_ratio - 0.5).abs() < 0.05,
        "ratio={expected_ratio}"
    );

    app.open_image_view(hit_mid);
    paint(&mut app);

    let view = app.preview.markdown.diagram.as_ref().unwrap();
    let stage = image_stage(view.area, false);
    let fit_w = (stage.w / w as f32).min(1.0);
    assert!(
        view.fit < fit_w * 0.2,
        "expected tall image fit < width fit"
    );
    assert!(
        (view.scale() - fit_w).abs() < 0.001,
        "expected width-fit zoom {fit_w}, got {}",
        view.scale()
    );
    let ViewerContent::Image(img) = &view.content else {
        panic!("expected image lightbox");
    };
    let stage_center_y = stage.y + stage.h * 0.5;
    let shown_ratio = (stage_center_y - img.shown_rect.y) / img.shown_rect.h;
    assert!(
        (shown_ratio - expected_ratio).abs() * img.shown_rect.h <= 2.0,
        "lightbox center drifted: shown_ratio={shown_ratio}, expected={expected_ratio}"
    );

    // Zoom to 200% and pan down one screen; document scroll must stay untouched.
    app.zoom_diagram(2.0 / view.scale(), None);
    let scroll_before_pan = app.preview.markdown.scroll();
    app.pointer.mouse = (stage.x + stage.w * 0.5, stage.y + stage.h * 0.5);
    assert!(app.diagram_view_wheel(0.0, -stage.h));
    assert_eq!(app.preview.markdown.scroll(), scroll_before_pan);

    // Fit to window resets zoom and pan to center the whole image.
    assert!(app.diagram_view_key(&winit::keyboard::Key::Character("0".into()), "0", false));
    paint(&mut app);
    let view = app.preview.markdown.diagram.as_ref().unwrap();
    assert!(view.zoom.is_none());
    assert_eq!(view.pan, (0.0, 0.0));

    // Close lightbox via Esc; document returns to pre-open reading line within 2 pt.
    app.close_diagram_view();
    settle(&mut app);
    assert!(
        (app.preview.markdown.scroll() - mid_scroll).abs() <= 2.0,
        "scroll drifted: {} -> {}",
        mid_scroll,
        app.preview.markdown.scroll()
    );

    // Opening from top keeps the visible slice centered on the stage without dead space above.
    app.preview.markdown.set_scroll(0.0);
    settle(&mut app);
    let top_hit = app.hits.markdown_images[0];
    let top_vis = top_hit.rect.intersect(app.preview.markdown.area);
    let top_expected_ratio = ((top_vis.y + top_vis.h * 0.5) - top_hit.rect.y) / top_hit.rect.h;
    app.open_image_view(top_hit);
    paint(&mut app);
    let view = app.preview.markdown.diagram.as_ref().unwrap();
    let stage = image_stage(view.area, false);
    let ViewerContent::Image(img) = &view.content else {
        panic!("expected image lightbox");
    };
    let top_shown_ratio = ((stage.y + stage.h * 0.5) - img.shown_rect.y) / img.shown_rect.h;
    assert!(
        img.shown_rect.y <= stage.y + 1.0
            && (top_shown_ratio - top_expected_ratio).abs() * img.shown_rect.h <= 2.0,
        "top open should keep visible center aligned without dead space: shown_y={} stage_y={} shown_ratio={top_shown_ratio} expected={top_expected_ratio}",
        img.shown_rect.y,
        stage.y
    );
    app.close_diagram_view();

    // Resizing window width while lightbox is open restores proportional image position on close.
    app.preview.markdown.set_scroll(mid_scroll);
    settle(&mut app);
    let hit_before_resize = app.hits.markdown_images[0];
    let vp_before = app.preview.markdown.area;
    let vis_before = hit_before_resize.rect.intersect(vp_before);
    let ratio_before =
        ((vis_before.y + vis_before.h * 0.5) - hit_before_resize.rect.y) / hit_before_resize.rect.h;
    app.open_image_view(hit_before_resize);
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(760.0, 800.0, 1.0);
    app.relayout();
    app.close_diagram_view();
    settle(&mut app);
    let hit_after = app.hits.markdown_images[0];
    let vp_after = app.preview.markdown.area;
    let vis_after = hit_after.rect.intersect(vp_after);
    let ratio_after = ((vis_after.y + vis_after.h * 0.5) - hit_after.rect.y) / hit_after.rect.h;
    assert!(
        (ratio_after - ratio_before).abs() * hit_after.rect.h <= 4.0,
        "proportional restore drifted: {ratio_before} -> {ratio_after}"
    );

    // Short image opens centered with fit zoom and zero pan.
    let short_path = dir.join("short.md");
    std::fs::write(&short_path, "上文。\n\n![短图](short.png)\n\n下文。\n").unwrap();
    app.open_path(&short_path);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    app.wait_for_images();
    settle(&mut app);
    app.open_image_view(app.hits.markdown_images[0]);
    paint(&mut app);
    let view = app.preview.markdown.diagram.as_ref().unwrap();
    assert!(view.zoom.is_none());
    assert_eq!(view.pan, (0.0, 0.0));

    let _ = std::fs::remove_dir_all(&dir);
}

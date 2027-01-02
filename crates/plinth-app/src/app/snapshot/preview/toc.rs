//! Markdown 预览左侧标题指示条与可展开/钉住目录的快照与交互测试。

use plinth_editor::PreviewMode;
use winit::dpi::PhysicalPosition;
use winit::event::{MouseButton, MouseScrollDelta};
use winit::keyboard::NamedKey;
use winit::window::CursorIcon;

use super::*;
use crate::app::preview::markdown::TocTarget;
use crate::app::{Hover, MarkdownHover};
use crate::layout::Setting;

fn heading_tops(app: &App) -> Vec<f32> {
    let parsed = app.preview.markdown.session.parsed.as_ref().unwrap();
    let laid = markdown_layout(app);
    parsed
        .render_index
        .heading_blocks()
        .iter()
        .map(|&i| laid.top(i))
        .collect()
}

fn find_toc(app: &App, target: TocTarget) -> Option<Rect> {
    app.hits.markdown_toc.rect_of(&target)
}

fn rest_on_toc(app: &mut App, x: f32, y: f32) {
    app.on_mouse_move(x, y);
    paint(app);
    let since = web_time::Instant::now() - crate::theme::TOC_HOVER_DELAY;
    app.preview.markdown.toc.set_rest_for_test(since);
    let clock = app.clock(crate::app::animation::TOC_FADE);
    app.preview
        .markdown
        .toc
        .poll_reveal(web_time::Instant::now(), || clock);
    app.preview.markdown.toc.set_fade_for_test(None);
}

#[test]
fn toc_updates_after_heading_edit_and_undo() {
    let source = "intro\n\n# A\n\nBody\n\nTail\n";
    let (mut app, dir) = live_doc("md-toc-edit", source);
    put_caret(&mut app, "Body", false);
    assert!(find_toc(&app, TocTarget::Bars).is_none());
    app.insert_typed_text("## ".into());
    put_caret(&mut app, "Tail", true);
    assert_eq!(heading_tops(&app).len(), 2);
    assert!(find_toc(&app, TocTarget::Bars).is_some());
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
    assert!(find_toc(&app, TocTarget::Bars).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn toc_respects_heading_count_and_setting_toggle() {
    let (single, dir1) = live_doc("md-toc-single", "# Only One Heading\n\nSome body text.\n");
    assert!(single.hits.markdown_toc.is_empty());
    let _ = std::fs::remove_dir_all(&dir1);

    let (mut app, dir2) = readme("md-toc-toggle", false, PreviewMode::Preview);
    assert_eq!(heading_tops(&app).len(), 2);
    assert!(find_toc(&app, TocTarget::Bars).is_some());

    app.settings_toggle(Setting::MarkdownOutline);
    assert_eq!(app.config.markdown_outline, Some(false));
    paint(&mut app);
    assert!(app.hits.markdown_toc.is_empty());

    app.settings_toggle(Setting::MarkdownOutline);
    assert_eq!(app.config.markdown_outline, Some(true));
    paint(&mut app);
    assert_eq!(heading_tops(&app).len(), 2);
    assert!(find_toc(&app, TocTarget::Bars).is_some());

    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn toc_hover_reveal_alignment_cursor_jump_and_split_mode() {
    let (mut app, dir) = readme("md-toc-hover", false, PreviewMode::Preview);
    app.pointer.cursor_inside = true;
    let bars = find_toc(&app, TocTarget::Bars).unwrap();
    assert!(find_toc(&app, TocTarget::Heading(0)).is_none());

    // 刚移入指示条时保持收起，光标使用默认箭头（INTERACTION.md P1）。
    app.on_mouse_move(bars.x + 12.0, bars.y + 10.0);
    paint(&mut app);
    assert_eq!(
        app.pointer.hover,
        Hover::Markdown(MarkdownHover::Toc(TocTarget::Bars))
    );
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    assert!(find_toc(&app, TocTarget::Heading(0)).is_none());

    // 停留满 TOC_HOVER_DELAY 后展开，第一行中心与指示条第一条对齐。
    rest_on_toc(&mut app, bars.x + 12.0, bars.y + 10.0);
    paint(&mut app);
    let first = find_toc(&app, TocTarget::Heading(0)).unwrap();
    assert!((first.y + first.h / 2.0 - (bars.y + 8.0 + 0.75)).abs() < 0.5);

    // 悬停标题行和图钉时均使用默认箭头，不显示手形指针。
    let row = find_toc(&app, TocTarget::Heading(1)).unwrap();
    app.on_mouse_move(row.x + 16.0, row.y + row.h / 2.0);
    paint(&mut app);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);

    // 悬停卡片内边距时列表不收起，且卡片始终固定在预览最左侧。
    let area = app.preview.markdown.area;
    let card = app
        .hits
        .markdown_toc
        .entries()
        .filter(|(_, t)| **t == TocTarget::Bars)
        .map(|(r, _)| r)
        .max_by(|a, b| a.w.total_cmp(&b.w))
        .unwrap();
    assert!((card.x - (area.x + 4.0)).abs() < 0.5, "{card:?} {area:?}");
    assert!(card.contains(bars.x + 12.0, bars.y + 10.0));
    app.on_mouse_move(card.x + 1.0, row.y);
    paint(&mut app);
    assert!(find_toc(&app, TocTarget::Heading(1)).is_some());

    // 点击第二项跳转到对应标题，并标记当前节。
    click(&mut app, (row.x + 16.0, row.y + row.h / 2.0));
    settle(&mut app);
    let max = (app.preview.markdown.height - app.preview.markdown.area.h).max(0.0);
    assert!(
        (app.preview.markdown.scroll() - heading_tops(&app)[1].min(max)).abs() < 1.0,
        "scroll={} top={} max={max}",
        app.preview.markdown.scroll(),
        heading_tops(&app)[1]
    );
    paint(&mut app);
    assert_eq!(app.preview.markdown.toc.current_heading(), Some(1));

    // 分栏模式下同样为指示条预留左侧留白，不与正文重叠。
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    let left = markdown_layout(&app).column_bounds().0;
    let area = app.preview.markdown.area;
    let bars = find_toc(&app, TocTarget::Bars).expect("分栏时也有指示条");
    assert!(bars.right() <= left && bars.x >= area.x, "{bars:?} {left}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn toc_pin_clears_handles_and_prevents_wide_table_left_bleed() {
    let md = "# Heading 1\n\n## Heading 2\n\n| A | B | C | D | E | F | G | H |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n| 1111111111 | 2222222222 | 3333333333 | 4444444444 | 5555555555 | 6666666666 | 7777777777 | 8888888888 |\n";
    let (mut app, dir) = live_doc("md-toc-pin", md);
    app.panels.sidebar.visible = false;
    app.relayout();
    app.config.markdown_line_numbers = Some(false);
    app.pointer.cursor_inside = true;
    settle(&mut app);

    let bars = find_toc(&app, TocTarget::Bars).unwrap();
    rest_on_toc(&mut app, bars.x + 12.0, bars.y + 10.0);
    paint(&mut app);
    let pin = find_toc(&app, TocTarget::Pin).unwrap();
    app.on_mouse_move(pin.x + pin.w / 2.0, pin.y + pin.h / 2.0);
    paint(&mut app);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);

    click(&mut app, (pin.x + pin.w / 2.0, pin.y + pin.h / 2.0));
    assert!(app.state.markdown_toc_pinned);
    settle(&mut app);

    // 鼠标移到正文上，钉住的列表仍保持展开，且始终固定在最左侧。
    let area = app.preview.markdown.area;
    app.on_mouse_move(area.x + area.w * 0.6, area.y + area.h * 0.5);
    paint(&mut app);
    let pinned_row = find_toc(&app, TocTarget::Heading(0)).unwrap();
    assert!(
        (pinned_row.x - (area.x + 9.0)).abs() < 0.5,
        "{pinned_row:?} {area:?}"
    );

    // Wide / Full 模式下正文为钉住目录让出一列，且不覆盖实时块手柄槽位（22px）。
    let handle_gutter = 22.0;
    for width in [
        plinth_config::TextWidth::Wide,
        plinth_config::TextWidth::Full,
    ] {
        app.set_markdown_text_width(width);
        settle(&mut app);
        let laid = markdown_layout(&app);
        let left = laid.column_bounds().0;
        let row = find_toc(&app, TocTarget::Heading(0)).expect("钉住列表保持展开");
        assert!(
            row.right() <= left - handle_gutter + 0.5,
            "{width:?}: row={row:?} left={left}"
        );
        // 宽表格不向左侧留白溢出覆盖钉住的目录。
        if let Some(bar) = app.hits.markdown_table_bar {
            assert!(
                bar.track.x >= left - 0.5,
                "{width:?}: table track={:?} left={left}",
                bar.track
            );
        }
    }

    // 分栏后若让出一列导致正文窄于阈值，则收成指示条。
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    assert!(find_toc(&app, TocTarget::Heading(0)).is_none());

    app.set_preview_mode(PreviewMode::Preview);
    app.set_markdown_text_width(plinth_config::TextWidth::Standard);
    settle(&mut app);

    let pin = find_toc(&app, TocTarget::Pin).unwrap();
    click(&mut app, (pin.x + pin.w / 2.0, pin.y + pin.h / 2.0));
    assert!(!app.state.markdown_toc_pinned);
    app.on_mouse_move(area.x + area.w * 0.6, area.y + area.h * 0.5);
    paint(&mut app);
    assert!(find_toc(&app, TocTarget::Heading(0)).is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn toc_long_list_isolates_wheel_and_cancels_scrollbar_drag_on_esc() {
    let dir = sample_folder("md-toc-scroll");
    let path = dir.join("book.md");
    let text: String = (0..120)
        .map(|i| format!("## Chapter {i}\n\nText of chapter {i}.\n\n"))
        .collect();
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.set_preview_mode(PreviewMode::Preview);
    app.panels.sidebar.visible = false;
    app.set_markdown_text_width(plinth_config::TextWidth::Full);
    app.relayout();
    settle(&mut app);

    let listed = |app: &App| {
        app.hits
            .markdown_toc
            .entries()
            .filter_map(|(_, t)| match t {
                TocTarget::Heading(i) => Some(*i),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    let bars = find_toc(&app, TocTarget::Bars).unwrap();
    rest_on_toc(&mut app, bars.x + 10.0, bars.y + 10.0);
    paint(&mut app);
    let first = listed(&app);
    assert!(first.len() < 120 && first[0] == 0, "{first:?}");

    let row = find_toc(&app, TocTarget::Heading(0)).unwrap();
    let scale = app.frame.renderer.as_ref().unwrap().scale_factor();
    app.on_mouse_move(row.x + 24.0, row.y + row.h / 2.0);
    let wheel = |app: &mut App, dy: f64| {
        app.on_wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            0.0,
            dy * f64::from(scale),
        )));
        paint(app);
    };
    wheel(&mut app, -3.0 * f64::from(row.h));
    assert_eq!(listed(&app)[0], 3);
    assert_eq!(app.preview.markdown.scroll(), 0.0);

    // 拖动目录滚动条到轨道外仍钳制到底部，移回轨道内再按 Esc 取消并恢复拖动前的偏移。
    let before_shift = app.preview.markdown.toc.shift_rows();
    let track = app.preview.markdown.toc.track_rect();
    let x = track.right() - 4.0;
    app.on_mouse_move(x, track.y + track.h * 0.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, track.bottom() + 40.0);
    paint(&mut app);
    assert_eq!(listed(&app).last(), Some(&119));
    app.on_mouse_move(x, track.bottom() - 2.0);
    paint(&mut app);
    assert_eq!(listed(&app).last(), Some(&119));
    named_key(&mut app, NamedKey::Escape);
    paint(&mut app);
    assert_eq!(app.preview.markdown.toc.shift_rows(), before_shift);
    assert_eq!(listed(&app)[0], 3);

    // 第一个可点击行现对应第 4 个标题，跳转使用原文档序号。
    let target = find_toc(&app, TocTarget::Heading(3)).unwrap();
    let top = heading_tops(&app)[3];
    click(&mut app, (target.x + 18.0, target.y + target.h / 2.0));
    settle(&mut app);
    assert!((app.preview.markdown.scroll() - top).abs() < 1.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn toc_stays_open_over_table_scrollbar_and_unfolds_hidden_heading() {
    let head = format!("|{}", " 很长的列标题 |".repeat(24));
    let rule = format!("|{}", "---|".repeat(24));
    let row = format!("|{}", " 单元格 |".repeat(24));
    let headings: String = (1..=12)
        .map(|i| format!("## Section {i}\n\nBody paragraph {i}.\n\n"))
        .collect();
    let (mut app, dir) = live_doc(
        "md-toc-table-fold",
        &format!("# Chapter 1\n\n{head}\n{rule}\n{row}\n\n{headings}"),
    );
    app.panels.sidebar.visible = false;
    app.set_markdown_text_width(plinth_config::TextWidth::Full);
    app.relayout();
    settle(&mut app);

    // 激活宽表格滚动条后展开目录卡片，鼠标落在两者重叠处时目录仍保持打开。
    let shown = app.preview.markdown.full_text().unwrap();
    let cell = point_of(&app, shown[..shown.find("单元格").unwrap()].chars().count());
    app.on_mouse_move(cell.0, cell.1);
    paint(&mut app);
    let bars = find_toc(&app, TocTarget::Bars).unwrap();
    rest_on_toc(&mut app, bars.x + 6.0, bars.y + 10.0);
    paint(&mut app);
    let bar = app.hits.markdown_table_bar.expect("表格有滚动条");
    let card = app
        .hits
        .markdown_toc
        .entries()
        .filter(|(_, t)| **t == TocTarget::Bars)
        .map(|(rect, _)| rect)
        .max_by(|a, b| a.w.total_cmp(&b.w))
        .unwrap();
    let edge = (bar.track.x + 4.0, bar.track.bottom() - 4.0);
    assert!(card.contains(edge.0, edge.1), "{card:?} {:?}", bar.track);
    app.on_mouse_move(edge.0, edge.1);
    paint(&mut app);
    assert!(matches!(
        app.pointer.hover,
        Hover::Markdown(MarkdownHover::Toc(_))
    ));
    assert!(find_toc(&app, TocTarget::Heading(1)).is_some());

    // 折叠 # Chapter 1 后，子标题被隐藏且不会被标记为当前节；点击目录项会自动展开并跳转。
    assert!(app.toggle_heading_fold_by_block(0));
    settle(&mut app);
    assert!(markdown_layout(&app).is_block_hidden(2));
    rest_on_toc(&mut app, bars.x + 6.0, bars.y + 10.0);
    paint(&mut app);
    let target_row = find_toc(&app, TocTarget::Heading(2)).unwrap();
    click(
        &mut app,
        (target_row.x + 12.0, target_row.y + target_row.h / 2.0),
    );
    settle(&mut app);
    assert!(!markdown_layout(&app).is_block_hidden(2));
    assert_eq!(app.preview.markdown.toc.current_heading(), Some(2));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn toc_pinned_and_unpinned_preserve_scroll_blitting_pixel_exactness() {
    fn image_pixels(app: &App) -> &[u32] {
        &app.frame.renderer.as_ref().unwrap().image().unwrap().pixels
    }
    let body: String = (0..30)
        .map(|i| {
            format!(
                "## Section {i}\n\nParagraph {i} with **bold** text and readable prose for scroll blitting.\n\n"
            )
        })
        .collect();
    let dir = sample_folder("md-toc-scroll-blit");
    let path = dir.join("TOC_BLIT.md");
    std::fs::write(&path, &body).unwrap();

    let setup = |dir_path: &Path| {
        let mut app = app_with(dir_path, false);
        app.panels.sidebar.legacy_chrome = false;
        let palette = app.palette.clone();
        app.frame.renderer = Some(
            Renderer::offscreen_with_glyphs(
                SIZE.0,
                SIZE.1,
                SCALE,
                palette.frame_bg,
                shared_default_glyphs(),
            )
            .with_buffers(3),
        );
        app.pointer.mouse = (-10.0, -10.0);
        app.set_preview_mode(PreviewMode::Preview);
        app.wait_for_markdown();
        app.redraw();
        app.wait_for_markdown();
        app.redraw();
        app
    };

    let mut blitted = setup(&path);
    let mut reference = setup(&path);
    assert_eq!(image_pixels(&blitted), image_pixels(&reference));

    let check_scroll = |blitted: &mut App, reference: &mut App, label: &str| {
        let mut moved = 0usize;
        for (step, delta) in [-60.0f32, -84.0, -96.0, 48.0].into_iter().enumerate() {
            blitted.scroll_markdown(delta);
            blitted.redraw();
            let did_move = blitted.frame.renderer.as_ref().unwrap().last_frame_moved();
            if did_move {
                moved += 1;
            }
            if step >= 2 {
                assert!(did_move, "{label}: expected scroll blit at step {step}");
            }

            reference.scroll_markdown(delta);
            reference.frame.renderer.as_mut().unwrap().invalidate();
            reference.redraw();
            assert_eq!(
                image_pixels(blitted),
                image_pixels(reference),
                "{label}: scroll blit mismatch at step {step} delta {delta}"
            );
        }
        assert!(
            moved >= 2,
            "{label}: expected >= 2 moved frames, got {moved}"
        );
    };

    // Unpinned indicator dashes.
    assert!(blitted.preview.markdown.toc.painted_right().is_some());
    check_scroll(&mut blitted, &mut reference, "unpinned");

    // Switching to pinned must suppress scroll blitting on the toggle frame and match full redraw.
    blitted.state.markdown_toc_pinned = true;
    reference.state.markdown_toc_pinned = true;
    blitted.scroll_markdown(-24.0);
    blitted.redraw();
    reference.scroll_markdown(-24.0);
    reference.frame.renderer.as_mut().unwrap().invalidate();
    reference.redraw();
    assert!(
        !blitted.frame.renderer.as_ref().unwrap().last_frame_moved(),
        "toggling markdown_toc_pinned must suppress scroll blit"
    );
    assert_eq!(image_pixels(&blitted), image_pixels(&reference));

    // Warm up and verify pinned docked TOC keeps scroll blitting pixel-exact.
    for _ in 0..2 {
        blitted.scroll_markdown(-24.0);
        blitted.redraw();
        reference.scroll_markdown(-24.0);
        reference.frame.renderer.as_mut().unwrap().invalidate();
        reference.redraw();
        assert_eq!(image_pixels(&blitted), image_pixels(&reference));
    }
    check_scroll(&mut blitted, &mut reference, "pinned");

    let _ = std::fs::remove_dir_all(&dir);
}

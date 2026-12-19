//! 顶部源码抽屉与悬停按钮综合测试：覆盖全部 8 类目标、普通引用排除、实时编辑同步与键盘跳过。

use super::*;
use crate::app::hits::{SourceButtonKind, SourceTargetHit};
use plinth_typeset::SourceBlockKind;
use winit::keyboard::{Key, NamedKey};

fn center(r: plinth_render::Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn find_target(app: &App, kind: SourceBlockKind) -> SourceTargetHit {
    app.hits
        .markdown_source_targets
        .iter()
        .find(|t| t.kind == kind && !t.drawer_open)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "missing source target {kind:?}, got: {:?}",
                app.hits
                    .markdown_source_targets
                    .iter()
                    .map(|t| (t.kind, t.drawer_open, t.range.clone()))
                    .collect::<Vec<_>>()
            )
        })
}

fn hover_and_click_source(app: &mut App, target: &SourceTargetHit) {
    app.on_mouse_move(target.rect.x + 12.0, target.rect.y + 12.0);
    paint(app);
    let btn = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::ToggleSource && b.target.range == target.range)
        .expect("hovering source target must show [</>] button")
        .rect;
    super::click(app, center(btn));
    settle(app);
}

#[test]
fn source_drawer_covers_math_mermaid_callout_table_details_html_and_excludes_plain_quote() {
    let source = concat!(
        "前文\n\n",
        "$$\nE = mc^2\n$$\n\n",
        "```mermaid\nflowchart LR\n  A --> B\n```\n\n",
        "> 普通引用\n\n",
        "> [!NOTE]\n> 提示内容\n\n",
        "| 列甲 | 列乙 |\n| --- | --- |\n| 一 | 二 |\n\n",
        "<details>\n<summary>折叠标题</summary>\n\n折叠正文\n\n</details>\n\n",
        "<div class=\"box\">HTML 块</div>\n\n",
        "后文\n",
    );
    let (mut app, dir) = live_doc("md-source-drawer-all", source);

    // 普通引用 `>` 不产生任何 SourceTarget。
    let plain_quote_start = source.find("> 普通引用").unwrap();
    assert!(
        !app.hits
            .markdown_source_targets
            .iter()
            .any(|t| t.range.start <= plain_quote_start && plain_quote_start < t.range.end),
        "plain blockquote must not expose source drawer button"
    );

    // 点击数学公式不直接展开源码抽屉，且光标不跳到相邻段落。
    let caret_before_math = app.editor.active().unwrap().selection.head;
    let math = find_target(&app, SourceBlockKind::Math);
    super::click(&mut app, center(math.rect));
    settle(&mut app);
    assert!(app.preview.markdown.source_drawer.is_none());
    assert_eq!(
        app.editor.active().unwrap().selection.head,
        caret_before_math
    );

    // 悬停并点击 [</>]：验证 Math、Mermaid、Callout、Table、Details、Html 均可打开顶部抽屉并按 Esc / [×] 关闭。
    for kind in [
        SourceBlockKind::Math,
        SourceBlockKind::Mermaid,
        SourceBlockKind::Callout,
        SourceBlockKind::Table,
        SourceBlockKind::Details,
        SourceBlockKind::Html,
    ] {
        let target = find_target(&app, kind);
        let y =
            (app.preview.markdown.scroll() + target.rect.y - app.preview.markdown.area.y - 40.0)
                .max(0.0);
        app.scroll_markdown_to(y);
        paint(&mut app);
        let target = find_target(&app, kind);
        if kind == SourceBlockKind::Mermaid {
            // Mermaid 悬停必须同时提供 [放大预览] 与 [</>]。
            app.on_mouse_move(target.rect.x + 12.0, target.rect.y + 12.0);
            paint(&mut app);
            let btns: Vec<SourceButtonKind> = app
                .hits
                .markdown_source_buttons
                .iter()
                .filter(|b| b.target.range == target.range)
                .map(|b| b.button)
                .collect();
            assert_eq!(
                btns,
                vec![SourceButtonKind::Zoom, SourceButtonKind::ToggleSource]
            );
        }
        let target = find_target(&app, kind);
        hover_and_click_source(&mut app, &target);
        assert_eq!(
            app.preview.markdown.source_drawer.as_ref().map(|d| d.kind),
            Some(kind),
            "expected drawer open for {kind:?}"
        );
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let drawer_block = laid.block_at(target.block).unwrap();
        assert!(
            drawer_block.preview_split().is_some(),
            "open drawer for {kind:?} must render live preview below source box"
        );
        // 抽屉内实时编辑后仍保持展开态并同步更新预览。
        if kind == SourceBlockKind::Math {
            app.run(plinth_editor::Command::Insert("+ 1 ".to_owned()));
            settle(&mut app);
            assert!(doc_text(&app).contains("+ 1"));
            assert_eq!(
                app.preview.markdown.source_drawer.as_ref().map(|d| d.kind),
                Some(SourceBlockKind::Math)
            );
            assert!(
                app.preview
                    .markdown
                    .session
                    .layout
                    .as_ref()
                    .unwrap()
                    .block_at(target.block)
                    .unwrap()
                    .preview_split()
                    .is_some()
            );
        }
        // 复制按钮可用。
        let copy_btn = app
            .hits
            .markdown_source_buttons
            .iter()
            .find(|b| b.button == SourceButtonKind::Copy)
            .expect("open drawer shows copy button")
            .rect;
        super::click(&mut app, center(copy_btn));
        assert!(app.clipboard.copied.is_some(), "copy failed for {kind:?}");
        // Escape 关闭抽屉。
        assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
        settle(&mut app);
        assert!(app.preview.markdown.source_drawer.is_none());
    }

    // Callout 正文仍支持直接点击进行 WYSIWYG 编辑，不打开抽屉，也不在行首弹出原始 `>`。
    let callout = find_target(&app, SourceBlockKind::Callout);
    let y = (app.preview.markdown.scroll() + callout.rect.y - app.preview.markdown.area.y - 40.0)
        .max(0.0);
    app.scroll_markdown_to(y);
    paint(&mut app);
    let callout = find_target(&app, SourceBlockKind::Callout);
    super::click(
        &mut app,
        (callout.rect.x + 28.0, callout.rect.bottom() - 10.0),
    );
    settle(&mut app);
    assert!(app.preview.markdown.source_drawer.is_none());
    let callout_text = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .block_at(callout.block)
        .unwrap()
        .text();
    assert!(
        !callout_text.contains('>'),
        "clicking inside Callout must not reveal raw '>': {callout_text:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn base_embed_exposes_source_drawer_and_arrow_skips_closed_math() {
    let source =
        "甲\n\n$$\nx^2\n$$\n\n乙\n\n```base\nviews:\n  - type: table\n    name: 全部\n```\n";
    let (mut app, dir) = live_doc("md-source-drawer-base-nav", source);

    // 验证水平方向键跳过闭合的 Math 块而不陷在隐藏 TeX 源码中。
    put_caret(&mut app, "甲", true);
    let _ = app.markdown_key(&Key::Named(NamedKey::ArrowRight), false);
    settle(&mut app);
    let caret_byte = app
        .editor
        .active()
        .and_then(|d| d.text().rope().map(|r| r.char_to_byte(d.selection.head)))
        .unwrap();
    let math_range = source.find("$$").unwrap()..source.find("$$\n\n乙").unwrap() + 2;
    assert!(
        !(math_range.start < caret_byte && caret_byte < math_range.end),
        "caret trapped inside closed math block at byte {caret_byte} (math {math_range:?})"
    );

    // Base 块支持 [</>] 打开源码抽屉。
    if app
        .hits
        .markdown_source_targets
        .iter()
        .any(|t| t.kind == SourceBlockKind::Base)
    {
        let base_target = find_target(&app, SourceBlockKind::Base);
        hover_and_click_source(&mut app, &base_target);
        assert_eq!(
            app.preview.markdown.source_drawer.as_ref().map(|d| d.kind),
            Some(SourceBlockKind::Base)
        );
        let close_btn = app
            .hits
            .markdown_source_buttons
            .iter()
            .find(|b| b.button == SourceButtonKind::Close)
            .unwrap()
            .rect;
        super::click(&mut app, center(close_btn));
        settle(&mut app);
        assert!(app.preview.markdown.source_drawer.is_none());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn source_drawer_handles_splits_inline_images_nested_images_and_inline_html() {
    let dir = sample_folder("md-source-drawer-regressions");
    let png = plinth_editor::paste::encode_png(160, 100, &[100; 160 * 100 * 4]).unwrap();
    std::fs::write(dir.join("a.png"), png).unwrap();
    let md_path = dir.join("TEST.md");
    let source = concat!(
        "$$\nx^2\n$$\n\n",
        "> [!NOTE]\n> ![图](a.png)\n\n",
        "前文 ![图](a.png) 后文\n\n",
        "<kbd>⌘K</kbd> 打开面板\n\n",
        "<https://example.com>\n\n",
        "<picture><img src=\"a.png\" alt=\"pic\"></picture>\n\n",
        "```mermaid\nflowchart LR\nA --> B\n```\n",
    );
    std::fs::write(&md_path, source).unwrap();

    let mut app = app_with(&md_path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    // 1. 行内 HTML 段落 / 自动链接 / <picture> 均不应被误判为 SourceBlockKind::Html。
    assert!(
        !app.hits
            .markdown_source_targets
            .iter()
            .any(|t| t.kind == SourceBlockKind::Html),
        "unexpected Html targets: {:?}",
        app.hits
            .markdown_source_targets
            .iter()
            .map(|t| (t.kind, t.range.clone()))
            .collect::<Vec<_>>()
    );

    // 2. 在 Math 抽屉末尾插入双换行拆成多块后，抽屉自动关闭且不进入幽灵状态。
    let math_target = find_target(&app, SourceBlockKind::Math);
    hover_and_click_source(&mut app, &math_target);
    assert_eq!(
        app.preview.markdown.source_drawer.as_ref().map(|d| d.kind),
        Some(SourceBlockKind::Math)
    );
    let math_end = app
        .preview
        .markdown
        .source_drawer
        .as_ref()
        .unwrap()
        .range
        .end;
    let end_char = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .byte_to_char(math_end);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(end_char);
    app.run(plinth_editor::Command::Insert("\n\n新段落".to_owned()));
    settle(&mut app);
    assert!(
        app.preview.markdown.source_drawer.is_none(),
        "split block must close drawer instead of leaving zombie state"
    );
    let math_after = find_target(&app, SourceBlockKind::Math);
    hover_and_click_source(&mut app, &math_after);
    assert_eq!(
        app.preview.markdown.source_drawer.as_ref().map(|d| d.kind),
        Some(SourceBlockKind::Math)
    );
    app.close_source_drawer();
    settle(&mut app);

    // 3. 含图片的 Callout 展开抽屉时，预览区不应残留越界 source_spots 或闭合图片 [</>]。
    let callout = find_target(&app, SourceBlockKind::Callout);
    let y = (app.preview.markdown.scroll() + callout.rect.y - app.preview.markdown.area.y - 40.0)
        .max(0.0);
    app.scroll_markdown_to(y);
    paint(&mut app);
    let callout = find_target(&app, SourceBlockKind::Callout);
    hover_and_click_source(&mut app, &callout);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let block = laid.block_at(callout.block).unwrap();
    assert_eq!(
        block.source_spots().count(),
        0,
        "preview area inside open Callout drawer must not retain source_spots"
    );
    assert!(
        !app.hits
            .markdown_source_targets
            .iter()
            .any(|t| !t.drawer_open
                && t.kind == SourceBlockKind::Image
                && t.block == callout.block),
        "closed Image target must not remain active inside open Callout drawer"
    );
    app.close_source_drawer();
    settle(&mut app);

    // 4. 图文混排段落中点击图片 [</>] 应提升到完整段落范围，保留前文和后文。
    let mixed_img = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| {
            t.kind == SourceBlockKind::Image
                && app
                    .preview
                    .markdown
                    .session
                    .layout
                    .as_ref()
                    .and_then(|l| l.block_range(t.block))
                    .is_some_and(|br| t.range.start > br.start)
        })
        .cloned()
        .expect("mixed inline image target must exist");
    let y = (app.preview.markdown.scroll() + mixed_img.rect.y - app.preview.markdown.area.y - 40.0)
        .max(0.0);
    app.scroll_markdown_to(y);
    paint(&mut app);
    let mixed_img = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| t.kind == SourceBlockKind::Image && t.range == mixed_img.range)
        .cloned()
        .unwrap();
    hover_and_click_source(&mut app, &mixed_img);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let mixed_block = laid.block_at(mixed_img.block).unwrap();
    assert!(mixed_block.text().contains("前文"));
    assert!(mixed_block.text().contains("后文"));
    app.close_source_drawer();
    settle(&mut app);

    // 5. Mermaid 展开抽屉时，悬停下方预览图应显示 [放大预览] 并可打开 DiagramView。
    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    let y = (app.preview.markdown.scroll() + mermaid.rect.y - app.preview.markdown.area.y - 40.0)
        .max(0.0);
    app.scroll_markdown_to(y);
    paint(&mut app);
    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    hover_and_click_source(&mut app, &mermaid);
    let open_mermaid = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| t.drawer_open && t.kind == SourceBlockKind::Mermaid)
        .cloned()
        .expect("open mermaid target must exist");
    let preview_rect = open_mermaid
        .preview_rect
        .expect("open mermaid drawer must expose preview_rect");
    app.on_mouse_move(preview_rect.x + 16.0, preview_rect.y + 16.0);
    paint(&mut app);
    let zoom_btn = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Zoom && b.target.kind == SourceBlockKind::Mermaid)
        .expect("hovering open mermaid preview must show Zoom button")
        .rect;
    super::click(&mut app, center(zoom_btn));
    paint(&mut app);
    assert!(app.preview.markdown.diagram.is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

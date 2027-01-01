//! 源码抽屉与悬停按钮综合测试：覆盖全部 8 类目标、普通引用排除、实时编辑同步与键盘跳过。

use super::*;
use crate::app::hits::{SourceButtonKind, SourceTargetHit};
use plinth_typeset::SourceBlockKind;
use winit::keyboard::{Key, KeyCode, NamedKey};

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

fn hover_and_click_source(app: &mut App, target: &SourceTargetHit) -> plinth_render::Rect {
    app.on_mouse_move(target.rect.x + 12.0, target.rect.y + 12.0);
    settle_hover(app);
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
    btn
}

fn assert_close_at(app: &App, rect: plinth_render::Rect) {
    let (x, y) = center(rect);
    let hit = app
        .source_button_at(x, y)
        .expect("original source button must stay clickable");
    assert_eq!(hit.button, SourceButtonKind::Close);
    assert_eq!(hit.rect, rect);
    let lower: Vec<_> = app
        .hits
        .markdown_source_buttons
        .iter()
        .filter(|b| b.target.drawer_open && b.rect.y >= hit.target.rect.y)
        .map(|b| b.button)
        .collect();
    assert_eq!(lower, [SourceButtonKind::Copy, SourceButtonKind::Close]);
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
    assert!(app.preview.markdown.session.drawer.open.is_none());
    assert_eq!(
        app.editor.active().unwrap().selection.head,
        caret_before_math
    );

    // 悬停并点击 [</>]：验证 Math、Mermaid、Callout、Table、Details、Html 均可打开抽屉并按 Esc / [×] 关闭。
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
            // Mermaid 悬停必须按「源码、复制、预览」顺序提供三个按钮。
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
                vec![
                    SourceButtonKind::ToggleSource,
                    SourceButtonKind::Copy,
                    SourceButtonKind::Zoom
                ]
            );
        }
        let target = find_target(&app, kind);
        let source_btn = hover_and_click_source(&mut app, &target);
        assert_eq!(
            app.preview.markdown.session.drawer.as_ref().map(|d| d.kind),
            Some(kind),
            "expected drawer open for {kind:?}"
        );
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let drawer_block = laid.block_at(target.block).unwrap();
        let (_, preview_y) = drawer_block.preview_split().unwrap();
        if matches!(
            kind,
            SourceBlockKind::Math | SourceBlockKind::Mermaid | SourceBlockKind::Table
        ) {
            assert_eq!(preview_y, 0.0);
            if kind == SourceBlockKind::Mermaid {
                let open = app
                    .hits
                    .markdown_source_targets
                    .iter()
                    .find(|t| t.drawer_open)
                    .unwrap();
                let preview = open.preview_rect.unwrap();
                let drawer_btns: Vec<_> = app
                    .hits
                    .markdown_source_buttons
                    .iter()
                    .filter(|b| b.target.drawer_open && b.rect.y >= open.rect.y)
                    .map(|b| b.button)
                    .collect();
                assert_eq!(
                    drawer_btns,
                    [
                        SourceButtonKind::ToggleSplit,
                        SourceButtonKind::Copy,
                        SourceButtonKind::Close
                    ]
                );
                assert!(open.rect.y >= preview.bottom());
                assert!(
                    (preview.y - target.rect.y).abs() <= 1.0,
                    "{kind:?}: {:?} -> {preview:?}",
                    target.rect
                );
            } else {
                assert_close_at(&app, source_btn);
                let open = app
                    .hits
                    .markdown_source_targets
                    .iter()
                    .find(|t| t.drawer_open)
                    .unwrap();
                let preview = open.preview_rect.unwrap();
                assert!(open.rect.y >= preview.bottom());
                assert!(
                    (preview.y - target.rect.y).abs() <= 1.0,
                    "{kind:?}: {:?} -> {preview:?}",
                    target.rect
                );
            }
        } else {
            assert!(preview_y > 0.0);
        }
        // 抽屉内实时编辑后仍保持展开态并同步更新预览。
        if kind == SourceBlockKind::Math {
            app.run(plinth_editor::Command::Insert("+ 1 ".to_owned()));
            settle(&mut app);
            assert!(doc_text(&app).contains("+ 1"));
            assert_eq!(
                app.preview.markdown.session.drawer.as_ref().map(|d| d.kind),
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
        assert!(app.preview.markdown.session.drawer.open.is_none());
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
    assert!(app.preview.markdown.session.drawer.open.is_none());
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
fn source_below_preview_scrolls_only_to_the_caret_and_closes_from_the_drawer() {
    let prefix = "前文\n\n".repeat(40);
    let source = format!("{prefix}$$\nx+y\n$$\n\n{}", "后文\n\n".repeat(40));
    let (mut app, dir) = live_doc("md-drawer-scroll", &source);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let top = laid.top(laid.block_at_source(prefix.len() + 3).unwrap());
    app.scroll_markdown_to(top - app.preview.markdown.area.h + 55.0);
    settle(&mut app);
    let before = app.preview.markdown.scroll();
    let math = find_target(&app, SourceBlockKind::Math);
    hover_and_click_source(&mut app, &math);
    let caret = app.live_caret_source().unwrap();
    let md = &app.preview.markdown;
    let (_, y, h) = md
        .session
        .layout
        .as_ref()
        .unwrap()
        .caret_point(caret)
        .unwrap();
    assert!(md.scroll() > before);
    assert!((md.scroll() - (y + h - md.area.h)).abs() <= 1.0);
    let close = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Close && b.rect.y >= b.target.rect.y)
        .unwrap()
        .rect;
    super::click(&mut app, center(close));
    settle(&mut app);
    assert!(app.preview.markdown.session.drawer.open.is_none());
    assert!(app.markdown_live());
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn mermaid_pointer_click_to_open_outside_close_copy_and_split_modes() {
    let source = "前文段落\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\n后文段落\n";
    let (mut app, dir) = live_doc("md-mermaid-ux", source);

    // 1. 悬停闭合态 Mermaid 图表：光标为 Default，按钮顺序为「源码、复制、预览」。
    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    app.on_mouse_move(mermaid.rect.x + 16.0, mermaid.rect.y + 16.0);
    settle_hover(&mut app);
    paint(&mut app);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Default);
    let btns: Vec<SourceButtonKind> = app
        .hits
        .markdown_source_buttons
        .iter()
        .filter(|b| b.target.range == mermaid.range)
        .map(|b| b.button)
        .collect();
    assert_eq!(
        btns,
        vec![
            SourceButtonKind::ToggleSource,
            SourceButtonKind::Copy,
            SourceButtonKind::Zoom
        ]
    );

    // 2. 点击悬停态的复制按钮直接复制 Mermaid 源码并记录反馈。
    let copy_rect = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Copy)
        .unwrap()
        .rect;
    super::click(&mut app, center(copy_rect));
    assert!(app.clipboard.copied.is_some());
    assert!(app.preview.markdown.session.drawer.open.is_none());

    // 3. 单击 Mermaid 图表主体展开源码模式（默认上下分栏）。
    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    super::click(&mut app, center(mermaid.rect));
    settle(&mut app);
    assert_eq!(
        app.preview.markdown.session.drawer.as_ref().map(|d| d.kind),
        Some(SourceBlockKind::Mermaid)
    );
    assert_eq!(
        app.preview.markdown.session.drawer.layout,
        plinth_typeset::SourceDrawerLayout::Stacked
    );
    let open = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| t.drawer_open)
        .cloned()
        .unwrap();
    let preview = open.preview_rect.unwrap();
    assert!(open.rect.y >= preview.bottom());

    // 4. 展开态下预览侧光标为 Default，源码编辑器侧光标为 Text。
    app.on_mouse_move(preview.x + 16.0, preview.y + 16.0);
    settle_hover(&mut app);
    paint(&mut app);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Default);
    app.on_mouse_move(open.rect.x + 16.0, open.rect.y + 20.0);
    settle_hover(&mut app);
    paint(&mut app);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Text);

    // 5. 切换为左右分栏：源码在左、预览在右且顶边对齐；再次点击回到上下分栏。
    let split_rect = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::ToggleSplit)
        .unwrap()
        .rect;
    super::click(&mut app, center(split_rect));
    settle(&mut app);
    assert_eq!(
        app.preview.markdown.session.drawer.layout,
        plinth_typeset::SourceDrawerLayout::SideBySide
    );
    let side = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| t.drawer_open)
        .cloned()
        .unwrap();
    let side_preview = side.preview_rect.unwrap();
    assert!(side.rect.right() <= side_preview.x);
    assert!((side.rect.y - side_preview.y).abs() <= 1.0);

    let split_rect = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::ToggleSplit)
        .unwrap()
        .rect;
    super::click(&mut app, center(split_rect));
    settle(&mut app);
    assert_eq!(
        app.preview.markdown.session.drawer.layout,
        plinth_typeset::SourceDrawerLayout::Stacked
    );

    // 6. 单击预览侧关闭源码模式。
    let open = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| t.drawer_open)
        .cloned()
        .unwrap();
    super::click(&mut app, center(open.preview_rect.unwrap()));
    settle(&mut app);
    assert!(app.preview.markdown.session.drawer.open.is_none());

    // 7. 再次展开后单击下方普通段落，关闭源码模式并将光标留在点击的段落上。
    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    super::click(&mut app, center(mermaid.rect));
    settle(&mut app);
    assert!(app.preview.markdown.session.drawer.open.is_some());
    let tail_at = source.find("后文段落").unwrap();
    let (left, (tx, ty, th)) = {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        (laid.column_bounds().0, laid.caret_point(tail_at).unwrap())
    };
    let screen_x = left + tx + 8.0;
    let screen_y = app.preview.markdown.drawn.screen_y(ty + th * 0.5);
    super::click(&mut app, (screen_x, screen_y));
    settle(&mut app);
    assert!(app.preview.markdown.session.drawer.open.is_none());
    let caret = app.live_caret_source().unwrap();
    assert!(caret >= tail_at, "caret={caret} tail_at={tail_at}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn image_drawer_is_scoped_to_one_image_in_a_list() {
    let image = "![示意图](logo.svg)";
    let source = format!("1. 甲\n\n2. 乙\n\n3. 丙\n4. 丁\n5. 戊\n6. {image}\n7. 下一项");
    let mut app = image_doc(&source);
    let target = find_target(&app, SourceBlockKind::Image);
    assert_eq!(&source[target.range.clone()], image);
    hover_and_click_source(&mut app, &target);
    shoot(&mut app, "list-image-drawer");
    let drawer = app.preview.markdown.session.drawer.as_ref().unwrap();
    assert_eq!(
        &source[plinth_richtext::ByteOffset::raw_range(&drawer.range)],
        image
    );
    assert_eq!(app.live_caret_source(), Some(target.range.start + 2));
    let open = open_image(&app);
    assert_eq!(open.preview_rect, Some(target.rect));
    assert_eq!(open.range, target.range);
    assert!(open.rect.y >= target.rect.bottom());
    let copy = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Copy && b.target.range == target.range)
        .unwrap()
        .rect;
    super::click(&mut app, center(copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some(image));
    let md = &app.preview.markdown;
    let laid = md.session.layout.as_ref().unwrap();
    let (x, y, h) = laid.caret_point(source.find("下一项").unwrap()).unwrap();
    let y = md.area.y + y - md.scroll();
    assert!(y >= open_image(&app).rect.bottom());
    let point = (laid.left() + x, y + h * 0.5);
    super::click(&mut app, point);
    settle(&mut app);
    assert_eq!(with_caret(&app), source.replace("下一项", "|下一项"));
    app.insert_typed_text("新".into());
    assert_eq!(doc_text(&app), source.replace("下一项", "新下一项"));
}

fn open_image(app: &App) -> &SourceTargetHit {
    app.hits
        .markdown_source_targets
        .iter()
        .find(|hit| hit.drawer_open && hit.kind == SourceBlockKind::Image)
        .expect("image source drawer")
}

fn image_doc(source: &str) -> App {
    let dir = sample_folder("md-image-drawer");
    std::fs::write(dir.join("logo.svg"), LOGO).unwrap();
    let path = dir.join("TEST.md");
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    app
}

#[test]
fn switching_image_drawers_keeps_the_other_image_and_surrounding_text() {
    let left = "![左](logo.svg)";
    let right = "![右](logo.svg)";
    let source = format!("前文{left}中间{right}后文");
    let mut app = image_doc(&source);
    for syntax in [left, right, left] {
        let target = find_target(&app, SourceBlockKind::Image);
        assert_eq!(&source[target.range.clone()], syntax);
        hover_and_click_source(&mut app, &target);
        assert_eq!(open_image(&app).range, target.range);
        assert_eq!(open_image(&app).preview_rect, Some(target.rect));
        assert_eq!(doc_text(&app), source);
    }
    app.insert_typed_text("修改".into());
    settle(&mut app);
    let current = doc_text(&app);
    assert_eq!(current, source.replace('左', "修改左"));
    assert_eq!(
        &current[open_image(&app).range.clone()],
        "![修改左](logo.svg)"
    );
    let other = find_target(&app, SourceBlockKind::Image);
    assert_eq!(&current[other.range], right);
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
    assert_eq!(&source[open_image(&app).range.clone()], left);
}

#[test]
fn image_drawer_leaves_container_syntax_outside() {
    for (prefix, image, suffix) in [
        ("> - [ ] ", "![[logo.svg|80]]", "\r\n> - [ ] 另一项"),
        ("> [!NOTE]\n> 前文 ", "![图](logo.svg)", " 后文"),
        (
            "| 左 | 右 |\n| --- | --- |\n| 甲 | ",
            "![图](logo.svg)",
            " |\n",
        ),
        ("前文 ", r#"<img src="logo.svg" alt="图">"#, " 后文"),
    ] {
        let source = format!("{prefix}{image}{suffix}");
        let mut app = image_doc(&source);
        let target = find_target(&app, SourceBlockKind::Image);
        hover_and_click_source(&mut app, &target);
        let open = open_image(&app);
        assert_eq!(&source[open.range.clone()], image);
        assert_eq!(open.preview_rect, Some(target.rect));
        assert!(open.rect.y >= target.rect.bottom());
        assert_eq!(doc_text(&app), source);
    }
}

#[test]
fn image_source_editing_respects_both_edges() {
    let image = "![图](logo.svg)";
    let source = format!("前文{image}后文");
    let mut app = image_doc(&source);
    let target = find_target(&app, SourceBlockKind::Image);
    hover_and_click_source(&mut app, &target);
    assert!(app.live_select_all());
    assert_eq!(
        app.editor.active().unwrap().selection.range(),
        2..2 + image.chars().count()
    );
    for (after, key) in [(false, NamedKey::Backspace), (true, NamedKey::Delete)] {
        put_caret(&mut app, image, after);
        let drawer = open_image(&app).rect;
        let md = &app.preview.markdown;
        let (_, y, h) = md
            .session
            .layout
            .as_ref()
            .unwrap()
            .caret_point(app.live_caret_source().unwrap())
            .unwrap();
        let mid = md.area.y + y + h * 0.5 - md.scroll();
        assert!(
            drawer.y <= mid && mid < drawer.bottom(),
            "after={after} y={mid} {drawer:?}"
        );
        named_key(&mut app, key);
        assert_eq!(doc_text(&app), source);
    }
    // 删至行首、按词退格和按词向前删除也必须留在当前图片源码内。
    put_caret(&mut app, "![", true);
    app.run(plinth_editor::Command::DeleteToLineStart);
    settle(&mut app);
    assert_eq!(doc_text(&app), "前文图](logo.svg)后文");
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    put_caret(&mut app, "![", true);
    app.run(plinth_editor::Command::Backspace { word: true });
    settle(&mut app);
    assert!(
        doc_text(&app).starts_with("前文"),
        "word backspace escaped image drawer: {}",
        doc_text(&app)
    );
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    put_caret(&mut app, "logo.svg", true);
    app.run(plinth_editor::Command::Delete { word: true });
    settle(&mut app);
    assert_eq!(doc_text(&app), "前文![图](logo.svg后文");
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    named_key(&mut app, NamedKey::Escape);
    settle(&mut app);
    assert!(app.preview.markdown.session.drawer.open.is_none());
    assert!(!app.virtual_tail_active());
    app.insert_typed_text("新".into());
    assert_eq!(doc_text(&app), format!("前文{image}新后文"));
}

#[test]
fn image_source_delete_to_line_start_preserves_list_prefix() {
    let image = "![示意图](logo.svg)";
    let source = format!("1. 甲\n6. {image}\n7. 下一项");
    let mut app = image_doc(&source);
    let target = find_target(&app, SourceBlockKind::Image);
    hover_and_click_source(&mut app, &target);
    assert_eq!(app.live_caret_source(), Some(target.range.start + 2));
    app.run(plinth_editor::Command::DeleteToLineStart);
    settle(&mut app);
    assert_eq!(doc_text(&app), "1. 甲\n6. 示意图](logo.svg)\n7. 下一项");
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);
}

#[test]
fn closing_a_single_tall_image_does_not_follow_the_old_drawer_to_the_bottom() {
    let dir = sample_folder("md-drawer-tall-image");
    let png = plinth_editor::paste::encode_png(2, 8, &[80; 2 * 8 * 4]).unwrap();
    std::fs::write(dir.join("tall.png"), png).unwrap();
    let path = dir.join("image.md");
    std::fs::write(&path, "![[tall.png|300]]").unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let image = find_target(&app, SourceBlockKind::Image);
    hover_and_click_source(&mut app, &image);
    assert_eq!(app.live_caret_source(), Some(3));
    let before = app.preview.markdown.scroll();
    assert!(before > 0.0);
    assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
    settle(&mut app);
    assert!(app.virtual_tail_active());
    assert!((app.preview.markdown.scroll() - before).abs() <= 1.0);
    std::fs::remove_dir_all(dir).unwrap();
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
    assert_eq!(caret_byte, source.find("乙").unwrap());
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .caret_point(caret_byte)
            .is_some()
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
            app.preview.markdown.session.drawer.as_ref().map(|d| d.kind),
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
        assert!(app.preview.markdown.session.drawer.open.is_none());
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
        app.preview.markdown.session.drawer.as_ref().map(|d| d.kind),
        Some(SourceBlockKind::Math)
    );
    let math_end = app
        .preview
        .markdown
        .session
        .drawer
        .as_ref()
        .unwrap()
        .range
        .end
        .0;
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
        app.preview.markdown.session.drawer.open.is_none(),
        "split block must close drawer instead of leaving zombie state"
    );
    let math_after = find_target(&app, SourceBlockKind::Math);
    hover_and_click_source(&mut app, &math_after);
    assert_eq!(
        app.preview.markdown.session.drawer.as_ref().map(|d| d.kind),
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

    // 4. 图文混排只展开图片标记，前后文字保留在正文中。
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
                    .is_some_and(|br| doc_text(&app)[br.clone()].starts_with("前文 "))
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
    let open = mixed_block
        .source_targets()
        .iter()
        .find(|t| t.drawer_open)
        .unwrap();
    assert!(open.rect.y >= open.preview_rect.unwrap().bottom());
    assert_eq!(mixed_block.preview_split().unwrap().1, 0.0);
    assert_eq!(&*open.text, "![图](a.png)");
    assert_eq!(
        plinth_richtext::ByteOffset::raw_range(
            &app.preview.markdown.session.drawer.as_ref().unwrap().range
        ),
        mixed_img.range
    );
    assert!(mixed_block.text().contains("前文"));
    assert!(mixed_block.text().contains("后文"));
    app.close_source_drawer();
    settle(&mut app);

    // 5. Mermaid 展开抽屉时，悬停上方预览图应显示 [放大预览] 并可打开 DiagramView。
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
    let view = app.preview.markdown.diagram.as_ref().unwrap();
    let close = view
        .buttons
        .iter()
        .find(|(_, tool)| *tool == crate::app::preview::markdown::DiagramTool::Close)
        .unwrap()
        .0;
    super::click(&mut app, center(close));
    assert!(app.preview.markdown.diagram.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

fn press(app: &mut App, key: Key, code: KeyCode, text: &str) {
    use winit::event::ElementState;
    use winit::keyboard::{KeyLocation, PhysicalKey};
    let event = crate::app::input::keyboard::KeyPress {
        state: ElementState::Pressed,
        logical_key: key,
        physical_key: PhysicalKey::Code(code),
        location: KeyLocation::Standard,
        text: (!text.is_empty()).then(|| text.to_owned()),
        repeat: false,
    };
    app.on_key_press(&event, text, None);
    settle(app);
}

#[test]
fn stale_copy_click_before_redraw_does_not_slice_the_new_revision() {
    let (mut app, dir) = live_doc("md-drawer-stale", "top\n\n$$\nx+y\n$$\n\nbottom");
    let target = find_target(&app, SourceBlockKind::Math);
    hover_and_click_source(&mut app, &target);
    let rect = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Copy)
        .unwrap()
        .rect;
    app.run(plinth_editor::Command::Insert("A中文".to_owned()));
    super::click(&mut app, center(rect));
    assert!(app.clipboard.copied.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn code_line_ends_stay_editable_and_closed_math_is_skipped_in_both_directions() {
    let (mut app, dir) = live_doc("md-drawer-code", "top\n\n~~~rust\nabc\ndef\n~~~\n\nbottom");
    put_caret(&mut app, "ab", true);
    press(
        &mut app,
        Key::Named(NamedKey::ArrowRight),
        KeyCode::ArrowRight,
        "",
    );
    assert!(with_caret(&app).contains("abc|\ndef"));
    put_caret(&mut app, "def", false);
    press(
        &mut app,
        Key::Named(NamedKey::ArrowLeft),
        KeyCode::ArrowLeft,
        "",
    );
    assert!(with_caret(&app).contains("abc|\ndef"));
    let _ = std::fs::remove_dir_all(dir);

    let (mut app, dir) = live_doc("md-drawer-arrows", "top\n\n$$\nx+y\n$$\n\nbottom");
    put_caret(&mut app, "top", true);
    press(
        &mut app,
        Key::Named(NamedKey::ArrowRight),
        KeyCode::ArrowRight,
        "",
    );
    assert!(with_caret(&app).ends_with("|bottom"));
    press(
        &mut app,
        Key::Named(NamedKey::ArrowLeft),
        KeyCode::ArrowLeft,
        "",
    );
    assert!(with_caret(&app).starts_with("top|"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn closing_drawer_moves_typing_outside_hidden_source_and_pure_mode_has_no_toggle() {
    let (mut app, dir) = live_doc("md-drawer-close", "top\n\n$$\nx+y\n$$\n\nbottom");
    let target = find_target(&app, SourceBlockKind::Math);
    hover_and_click_source(&mut app, &target);
    press(&mut app, Key::Named(NamedKey::Escape), KeyCode::Escape, "");
    press(&mut app, Key::Character("w".into()), KeyCode::KeyW, "w");
    assert_eq!(doc_text(&app), "topw\n\n$$\nx+y\n$$\n\nbottom");
    let target = find_target(&app, SourceBlockKind::Math);
    hover_and_click_source(&mut app, &target);
    app.config.markdown_hide_syntax = Some(true);
    app.on_markdown_hide_syntax_changed();
    settle(&mut app);
    let target = find_target(&app, SourceBlockKind::Math);
    app.on_mouse_move(target.rect.x + 12.0, target.rect.y + 12.0);
    paint(&mut app);
    assert!(app.preview.markdown.session.drawer.open.is_none());
    assert!(
        !app.hits
            .markdown_source_buttons
            .iter()
            .any(|b| b.button == SourceButtonKind::ToggleSource)
    );
    let _ = std::fs::remove_dir_all(dir);

    let (mut app, dir) = live_doc("md-drawer-only-block", "$$\nx+y\n$$");
    let target = find_target(&app, SourceBlockKind::Math);
    hover_and_click_source(&mut app, &target);
    let close = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Close)
        .unwrap()
        .rect;
    super::click(&mut app, center(close));
    settle(&mut app);
    assert_eq!(doc_text(&app), "$$\nx+y\n$$");
    assert!(app.virtual_tail_active());
    press(&mut app, Key::Character("w".into()), KeyCode::KeyW, "w");
    assert_eq!(doc_text(&app), "$$\nx+y\n$$\n\nw");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn table_drawer_edits_raw_lines_including_the_delimiter() {
    let (mut app, dir) = live_doc(
        "md-drawer-raw-table",
        "top\n\n| A | B |\n| --- | --- |\n| C | D |\n\nbottom",
    );
    let target = find_target(&app, SourceBlockKind::Table);
    hover_and_click_source(&mut app, &target);
    put_caret(&mut app, "| ---", false);
    let start = app.live_caret_source().unwrap();
    press(
        &mut app,
        Key::Named(NamedKey::ArrowRight),
        KeyCode::ArrowRight,
        "",
    );
    assert_eq!(app.live_caret_source(), Some(start + 1));
    put_caret(&mut app, "A", true);
    assert!(app.markdown_paste("a|b\nc|d").is_none());
    app.clipboard.copied = Some("x\ty".to_owned());
    app.paste();
    settle(&mut app);
    assert!(doc_text(&app).contains("| Ax\ty | B |"));
    put_caret(&mut app, "A", true);
    press(&mut app, Key::Named(NamedKey::Enter), KeyCode::Enter, "");
    assert!(
        doc_text(&app).contains("| A\nx\ty | B |"),
        "{:?}",
        doc_text(&app)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn small_and_missing_images_have_source_controls_and_inline_edits_are_atomic() {
    let dir = sample_folder("md-drawer-small-images");
    let png = plinth_editor::paste::encode_png(16, 16, &[100; 16 * 16 * 4]).unwrap();
    std::fs::write(dir.join("sm.png"), png).unwrap();
    let source = "top\n\nbefore ![pic](sm.png) after\n\n![missing](bad.png)\n\n![](https://example.invalid/image.png)\n\nbottom";
    let md_path = dir.join("TEST.md");
    std::fs::write(&md_path, source).unwrap();
    let mut app = app_with(&md_path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    for syntax in [
        "![pic](sm.png)",
        "![missing](bad.png)",
        "![](https://example.invalid/image.png)",
    ] {
        let target = app
            .hits
            .markdown_source_targets
            .iter()
            .find(|t| t.kind == SourceBlockKind::Image && &source[t.range.clone()] == syntax)
            .unwrap_or_else(|| panic!("missing source controls for {syntax}"))
            .clone();
        let rect = hover_and_click_source(&mut app, &target);
        assert!(app.caret_in_source_drawer());
        assert_close_at(&app, rect);
        super::click(&mut app, center(rect));
        assert!(app.preview.markdown.session.drawer.open.is_none());
        settle(&mut app);
    }
    put_caret(&mut app, "before ", true);
    press(
        &mut app,
        Key::Named(NamedKey::ArrowRight),
        KeyCode::ArrowRight,
        "",
    );
    assert!(with_caret(&app).contains("![pic](sm.png)| after"));
    press(
        &mut app,
        Key::Named(NamedKey::ArrowLeft),
        KeyCode::ArrowLeft,
        "",
    );
    assert!(with_caret(&app).contains("before |![pic]"));
    press(&mut app, Key::Named(NamedKey::Delete), KeyCode::Delete, "");
    assert!(with_caret(&app).contains("before | after"));
    put_caret(&mut app, "![missing](bad.png)", true);
    press(
        &mut app,
        Key::Named(NamedKey::Backspace),
        KeyCode::Backspace,
        "",
    );
    assert!(!doc_text(&app).contains("bad.png"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn same_point_toggles_source_without_opening_the_viewer() {
    let dir = sample_folder("md-source-same-point");
    let png = plinth_editor::paste::encode_png(128, 80, &[120; 128 * 80 * 4]).unwrap();
    std::fs::write(dir.join("photo.png"), png).unwrap();
    let source = concat!(
        "起\n\n![左](photo.png) ![右](photo.png)\n\n",
        "```mermaid\nflowchart LR\nA --> B\n```\n\n",
        "$$\nx + y\n$$\n\n",
        "| A | B |\n| --- | --- |\n| 1 | 2 |\n\n尾",
    );
    let path = dir.join("TEST.md");
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    for kind in [
        SourceBlockKind::Image,
        SourceBlockKind::Mermaid,
        SourceBlockKind::Math,
        SourceBlockKind::Table,
    ] {
        let target = app
            .hits
            .markdown_source_targets
            .iter()
            .filter(|t| t.kind == kind && !t.drawer_open)
            .max_by_key(|t| t.range.start)
            .unwrap()
            .clone();
        let before = app.preview.markdown.scroll();
        let rect = hover_and_click_source(&mut app, &target);
        assert_eq!(before, app.preview.markdown.scroll(), "{kind:?}");
        if kind == SourceBlockKind::Mermaid {
            let (x, y) = center(rect);
            let hit = app
                .source_button_at(x, y)
                .expect("original source button slot must stay clickable");
            assert_eq!(hit.button, SourceButtonKind::ToggleSplit);
            assert_eq!(hit.rect, rect);
            let zoom = app
                .hits
                .markdown_source_buttons
                .iter()
                .find(|b| b.button == SourceButtonKind::Zoom)
                .unwrap();
            assert!(zoom.rect.x > rect.right());
            let drawer_buttons: Vec<_> = app
                .hits
                .markdown_source_buttons
                .iter()
                .filter(|b| b.target.drawer_open && b.rect.y >= hit.target.rect.y)
                .collect();
            let drawer_kinds: Vec<_> = drawer_buttons.iter().map(|b| b.button).collect();
            assert_eq!(
                drawer_kinds,
                [
                    SourceButtonKind::ToggleSplit,
                    SourceButtonKind::Copy,
                    SourceButtonKind::Close,
                ]
            );
            let close_rect = drawer_buttons
                .iter()
                .find(|b| b.button == SourceButtonKind::Close)
                .unwrap()
                .rect;
            super::click(&mut app, center(close_rect));
        } else {
            assert_close_at(&app, rect);
            if kind.has_preview_zoom() {
                let zoom = app
                    .hits
                    .markdown_source_buttons
                    .iter()
                    .find(|b| b.button == SourceButtonKind::Zoom)
                    .unwrap();
                assert!(zoom.rect.right() < rect.x);
            }
            super::click(&mut app, center(rect));
        }
        settle(&mut app);
        assert!(
            app.preview.markdown.session.drawer.open.is_none(),
            "{kind:?}"
        );
        assert!(app.preview.markdown.diagram.is_none());
        assert_eq!(doc_text(&app), source);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn side_by_side_mermaid_stays_in_preview_pane_and_viewer_zoom_keeps_line_count() {
    let dir = sample_folder("md-mermaid-split-and-zoom");
    let source = concat!(
        "```mermaid\n",
        "flowchart LR\n",
        "    A[\"1. 字体文件 (.ttf / .otf / .ttc)\"] --> B[\"2. 找字体 & 读数据 (font.rs / face.rs + skrifa)\"]\n",
        "    B --> C[\"3. 排字形 & 算间距 (shaper.rs / complex.rs + harfrust)\"]\n",
        "    C --> D[\"4. 断行 & 排版几何 (plinth-typeset)\"]\n",
        "    D --> E[\"5. 矢量涂成像素图 (glyphs.rs + zeno / CoreText)\"]\n",
        "    E --> F[\"6. 叠到屏幕画布 (canvas.rs)\"]\n",
        "```\n",
    );
    let path = dir.join("TEST.md");
    std::fs::write(&path, source).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);

    let target = find_target(&app, SourceBlockKind::Mermaid);
    hover_and_click_source(&mut app, &target);
    app.toggle_source_drawer_layout();
    settle(&mut app);

    let drawer = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| t.kind == SourceBlockKind::Mermaid && t.drawer_open)
        .unwrap()
        .clone();
    let preview_rect = drawer.preview_rect.expect("side-by-side preview rect");
    assert!(preview_rect.x > drawer.rect.right());

    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    let (split_idx, _) = laid
        .block_at(drawer.block)
        .unwrap()
        .preview_split()
        .expect("preview split marker");
    let preview_rel_x = preview_rect.x - laid.left();
    for item in &laid.block_at(drawer.block).unwrap().items()[split_idx as usize..] {
        let (x0, x1) = item.span_x();
        assert!(
            x0 >= preview_rel_x - 2.5,
            "preview item spilled left over source drawer: span_x=({x0}, {x1}), preview_rel_x={preview_rel_x}"
        );
    }

    // Open fullscreen Mermaid viewer and zoom repeatedly: line count must never change.
    let zoom_btn = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Zoom && b.target.kind == SourceBlockKind::Mermaid)
        .unwrap()
        .clone();
    app.run_source_button(zoom_btn);
    paint(&mut app);

    let line_count = |app: &App| {
        let view = app.preview.markdown.diagram.as_ref().unwrap();
        let crate::app::preview::markdown::ViewerContent::Mermaid {
            laid: Some(laid), ..
        } = &view.content
        else {
            panic!("expected laid mermaid viewer");
        };
        laid.items
            .iter()
            .filter(|it| matches!(it, plinth_typeset::Item::Text { .. }))
            .count()
    };
    let initial_lines = line_count(&app);
    assert!(initial_lines > 0);
    for factor in [1.25, 0.8, 0.8, 0.75, 1.5, 1.5, 1.25] {
        app.zoom_diagram(factor, None);
        paint(&mut app);
        assert_eq!(line_count(&app), initial_lines, "factor={factor}");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn side_by_side_mermaid_preference_does_not_leak_to_other_block_drawers() {
    let source = concat!(
        "```mermaid\nflowchart LR\n  A --> B\n```\n\n",
        "| 列甲 | 列乙 |\n| --- | --- |\n| 一 | 二 |\n\n",
        "$$\nE = mc^2\n$$\n\n",
        "> [!NOTE]\n> 提示内容\n\n",
        "<details>\n<summary>折叠标题</summary>\n\n折叠正文\n\n</details>\n\n",
        "后文\n",
    );
    let (mut app, dir) = live_doc("md-source-drawer-split-scope", source);

    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    hover_and_click_source(&mut app, &mermaid);
    let split_rect = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::ToggleSplit)
        .expect("Mermaid drawer exposes split toggle")
        .rect;
    super::click(&mut app, center(split_rect));
    settle(&mut app);
    let open_mermaid = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| t.drawer_open && t.kind == SourceBlockKind::Mermaid)
        .cloned()
        .unwrap();
    let mermaid_preview = open_mermaid.preview_rect.unwrap();
    assert!(open_mermaid.rect.right() <= mermaid_preview.x);
    app.close_source_drawer();
    settle(&mut app);

    for kind in [
        SourceBlockKind::Table,
        SourceBlockKind::Math,
        SourceBlockKind::Callout,
        SourceBlockKind::Details,
    ] {
        let target = find_target(&app, kind);
        let y =
            (app.preview.markdown.scroll() + target.rect.y - app.preview.markdown.area.y - 40.0)
                .max(0.0);
        app.scroll_markdown_to(y);
        paint(&mut app);
        let target = find_target(&app, kind);
        hover_and_click_source(&mut app, &target);

        let open = app
            .hits
            .markdown_source_targets
            .iter()
            .find(|t| t.drawer_open && t.kind == kind)
            .cloned()
            .unwrap_or_else(|| panic!("expected open drawer for {kind:?}"));
        let half_w = app.preview.markdown.area.w * 0.5;
        assert!(
            open.rect.w > half_w,
            "{kind:?} drawer should stay full width, got {:?} in {:?}",
            open.rect,
            app.preview.markdown.area
        );
        if kind.preview_first() {
            let preview = open.preview_rect.expect("preview-first drawer rect");
            assert!(
                open.rect.y >= preview.bottom(),
                "{kind:?} drawer should stack below preview: drawer={:?}, preview={preview:?}",
                open.rect
            );
            assert!(
                app.editing_below_preview(),
                "{kind:?} should report editing_below_preview() in stacked mode"
            );
        }
        let drawer_btns: Vec<_> = app
            .hits
            .markdown_source_buttons
            .iter()
            .filter(|b| b.target.drawer_open && b.rect.y >= open.rect.y)
            .map(|b| b.button)
            .collect();
        assert_eq!(
            drawer_btns,
            [SourceButtonKind::Copy, SourceButtonKind::Close],
            "unexpected buttons for {kind:?}"
        );
        app.close_source_drawer();
        settle(&mut app);
    }

    // Reopening Mermaid still remembers the user's SideBySide preference.
    app.scroll_markdown_to(0.0);
    paint(&mut app);
    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    hover_and_click_source(&mut app, &mermaid);
    let reopened = app
        .hits
        .markdown_source_targets
        .iter()
        .find(|t| t.drawer_open && t.kind == SourceBlockKind::Mermaid)
        .cloned()
        .unwrap();
    assert!(reopened.rect.right() <= reopened.preview_rect.unwrap().x);

    let _ = std::fs::remove_dir_all(&dir);
}

fn details_link_rect(app: &App) -> Option<(plinth_render::Rect, u64)> {
    app.hits
        .markdown_links
        .iter()
        .find_map(|(r, hit)| match hit {
            crate::app::hits::MarkdownHit::Action(
                plinth_typeset::PreviewAction::ToggleDetails(id),
            ) => Some((*r, *id)),
            _ => None,
        })
}

#[test]
fn scrolling_keeps_open_details_after_a_folded_duplicate() {
    fn laid(app: &App) -> &plinth_richtext::Laid {
        app.preview.markdown.session.layout.as_ref().unwrap()
    }
    let details = "<details>\n<summary>More</summary>\n\ninside\n\n</details>";
    let tail = "\n\nbody".repeat(plinth_richtext::SHED_BLOCKS);
    let text = format!("# A\n\n{details}\n\n# B\n\n{details}{tail}\n\nend");
    let (mut app, dir) = live_editing_doc("folded-duplicate", &text, "end", |app| {
        app.config.ui_animations = Some(false);
    });
    assert!(app.toggle_heading_fold_by_block(0));
    settle(&mut app);
    app.scroll_markdown_to(0.);
    settle(&mut app);
    assert!(laid(&app).is_block_hidden(1));
    let (rect, id) = details_link_rect(&app).unwrap();
    assert_eq!(laid(&app).details_box(id).unwrap().0, 3);
    let closed = laid(&app).block_at(3).unwrap().height;
    super::click(&mut app, center(rect));
    settle(&mut app);
    let opened = laid(&app).block_at(3).unwrap().height;
    let next = laid(&app).top(4);
    assert!(opened > closed);

    let middle = laid(&app).top(laid(&app).block_count() / 2);
    app.scroll_markdown_to(middle);
    settle(&mut app);
    assert!(laid(&app).block_at(3).unwrap().is_shed());
    app.scroll_markdown_to(0.);
    settle(&mut app);
    assert!(!laid(&app).block_at(3).unwrap().is_shed());
    assert_eq!(laid(&app).top(4), next, "滚回后，详情下方的正文不应跳动");
    assert_eq!(details_link_rect(&app).unwrap().1, id);

    // 重新展开第一节，原来藏在标题下的那一份不能继承第二份的开合状态。
    assert!(app.toggle_heading_fold_by_block(0));
    settle(&mut app);
    assert_eq!(laid(&app).details_box(id).unwrap().0, 3);
    assert_eq!(laid(&app).block_at(1).unwrap().height, closed);
    assert_eq!(laid(&app).block_at(3).unwrap().height, opened);
    assert_eq!(doc_text(&app), text);
    std::fs::remove_dir_all(dir).unwrap();
}

fn diagram_block_texts(app: &App, block: usize) -> Vec<String> {
    app.preview
        .markdown
        .session
        .layout
        .as_ref()
        .and_then(|laid| laid.block_at(block))
        .map(|b| {
            b.items()
                .iter()
                .filter_map(|it| match it {
                    plinth_typeset::Item::Text { text, .. } => Some(text.to_string()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn expanded_tall_mermaid_stays_open_while_editing_source_drawer_and_after_close() {
    let mut source = String::from("```mermaid\nflowchart TD\n");
    for i in 1..20 {
        source.push_str(&format!("  N{i}[步骤{i}] --> N{}\n", i + 1));
    }
    source.push_str("```\n\n后文\n");
    let (mut app, dir) = live_doc("md-tall-mermaid-drawer-expand", &source);

    let expand_label = plinth_i18n::t!("preview-markdown-diagram-expand");
    let collapse_label = plinth_i18n::t!("preview-markdown-diagram-collapse");
    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    let block_idx = mermaid.block;
    let initial_texts = diagram_block_texts(&app, block_idx);
    assert!(
        initial_texts.iter().any(|t| t == expand_label),
        "expected tall Mermaid diagram to start collapsed: {initial_texts:?}"
    );
    let (expand_rect, _) = details_link_rect(&app).expect("collapsed tall Mermaid pill link");
    super::click(&mut app, center(expand_rect));
    settle(&mut app);

    let expanded_texts = diagram_block_texts(&app, block_idx);
    assert!(
        expanded_texts.iter().any(|t| t == collapse_label),
        "expected tall Mermaid diagram to expand: {expanded_texts:?}"
    );

    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    let y = (app.preview.markdown.scroll() + mermaid.rect.y - app.preview.markdown.area.y).max(0.0);
    app.scroll_markdown_to(y);
    paint(&mut app);
    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    assert!(
        mermaid.toggle_id.is_some(),
        "expected toggle_id on tall Mermaid target"
    );
    hover_and_click_source(&mut app, &mermaid);

    // Move caret inside the first node label so edits keep the Mermaid diagram valid.
    let label_byte = doc_text(&app).find("步骤1").unwrap() + "步骤1".len();
    let label_char = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .byte_to_char(label_byte);
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(label_char);

    for edit in ["改", "动", "标", "签"] {
        app.run(plinth_editor::Command::Insert(edit.to_owned()));
        settle(&mut app);
        let texts = diagram_block_texts(&app, block_idx);
        assert!(
            texts.iter().any(|t| t == collapse_label) && !texts.iter().any(|t| t == expand_label),
            "diagram re-collapsed after typing {edit:?}: {texts:?}"
        );
    }

    assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
    settle(&mut app);
    assert!(app.preview.markdown.session.drawer.open.is_none());
    let after_close = diagram_block_texts(&app, block_idx);
    assert!(
        after_close.iter().any(|t| t == collapse_label)
            && !after_close.iter().any(|t| t == expand_label),
        "diagram re-collapsed after closing drawer: {after_close:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn invalid_mermaid_edit_shows_stale_preview_notice_and_clears_when_replaced() {
    let source = concat!(
        "```mermaid\n",
        "flowchart LR\n",
        "  A[起草] --> B[校对]\n",
        "  B --> C[发布]\n",
        "```\n\n后文\n",
    );
    let (mut app, dir) = live_doc("md-mermaid-stale-preview", source);

    let stale_notice = plinth_i18n::t!("preview-mermaid-stale-notice");
    let mermaid = find_target(&app, SourceBlockKind::Mermaid);
    let block_idx = mermaid.block;
    hover_and_click_source(&mut app, &mermaid);

    let texts = diagram_block_texts(&app, block_idx);
    assert!(texts.iter().any(|t| t.contains("发布")), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains(stale_notice)));

    // 1. Temporarily break `flowchart` -> `flowchar` and change `发布` -> `归档`.
    let replace_text = |app: &mut App, from: &str, to: &str| {
        let current = doc_text(app);
        let s_byte = current.find(from).unwrap();
        let e_byte = s_byte + from.len();
        let rope = app.editor.active().unwrap().text().rope().unwrap();
        let s_char = rope.byte_to_char(s_byte);
        let e_char = rope.byte_to_char(e_byte);
        app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(s_char, e_char);
        app.run(plinth_editor::Command::Insert(to.to_owned()));
        settle(app);
    };
    replace_text(&mut app, "flowchart", "flowchar");
    replace_text(&mut app, "发布", "归档");

    let stale_texts = diagram_block_texts(&app, block_idx);
    assert!(
        stale_texts.iter().any(|t| t.contains(stale_notice)),
        "expected stale notice in preview: {stale_texts:?}"
    );
    assert!(
        stale_texts.iter().any(|t| t.contains("发布")),
        "expected last valid diagram node `发布` to remain visible: {stale_texts:?}"
    );
    // Copy must still return the current edited source.
    let copy_btn = app
        .hits
        .markdown_source_buttons
        .iter()
        .find(|b| b.button == SourceButtonKind::Copy && b.target.drawer_open)
        .expect("open drawer exposes Copy button")
        .rect;
    super::click(&mut app, center(copy_btn));
    let copied = app.clipboard.copied.as_deref().unwrap_or("");
    assert!(
        copied.contains("flowchar") && copied.contains("归档"),
        "copy must use current edited source, got: {copied:?}"
    );

    // 2. Restore `flowchar` -> `flowchart`: notice clears and diagram updates to `归档`.
    replace_text(&mut app, "flowchar", "flowchart");
    let fixed_texts = diagram_block_texts(&app, block_idx);
    assert!(
        !fixed_texts.iter().any(|t| t.contains(stale_notice)),
        "stale notice should clear after fix: {fixed_texts:?}"
    );
    assert!(
        fixed_texts.iter().any(|t| t.contains("归档")),
        "expected updated diagram node `归档`: {fixed_texts:?}"
    );

    // 3. Delete the fence and replace with plain prose: fallback clears so a new broken fence does not inherit `归档`.
    let old_fence = "```mermaid\nflowchart LR\n  A[起草] --> B[校对]\n  B --> C[归档]\n```";
    replace_text(&mut app, old_fence, "普通段落");
    assert_eq!(
        app.preview
            .markdown
            .session
            .drawer
            .open
            .as_ref()
            .and_then(|d| d.last_valid_mermaid.as_deref()),
        None,
        "replacing fence with prose must clear last_valid_mermaid"
    );
    replace_text(&mut app, "普通段落", "```mermaid\nflowchar\n```");
    let fresh_broken = diagram_block_texts(&app, block_idx);
    assert!(
        !fresh_broken.iter().any(|t| t.contains("归档"))
            && !fresh_broken.iter().any(|t| t.contains(stale_notice)),
        "new broken diagram must not inherit replaced diagram: {fresh_broken:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn collapsing_tall_mermaid_keeps_toggle_button_and_next_section_in_place() {
    let mut source = String::new();
    for i in 1..=25 {
        source.push_str(&format!("前文段落 {i} 用于提供足够的上方滚动空间。\n\n"));
    }
    source.push_str("```mermaid\nflowchart TD\n");
    for i in 1..18 {
        source.push_str(&format!("  N{i}[步骤 {i}] --> N{}\n", i + 1));
    }
    source.push_str("```\n\n## 下一节\n\n从这里继续阅读。\n\n");
    for i in 1..=25 {
        source.push_str(&format!("后文段落 {i} 用于提供足够的下方滚动空间。\n\n"));
    }
    let (mut app, dir) = live_doc("md-collapse-mermaid-anchor", &source);
    let initial_rev = app.editor.active().unwrap().revision;

    let find_next_heading_screen_y = |app: &App| -> f32 {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let next_byte = source.find("## 下一节").unwrap();
        let (_, y, _) = laid
            .caret_point(next_byte)
            .expect("next heading caret point");
        app.preview.markdown.drawn.screen_y(y)
    };

    let scroll_button_to_center = |app: &mut App| -> (plinth_render::Rect, f32, f32) {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let url = details_link_rect(app).map(|(_, u)| u).or_else(|| {
            // Scroll near the mermaid block if the pill link is currently offscreen.
            let at = source.find("```mermaid").unwrap();
            let (_, y, _) = laid.caret_point(at)?;
            let target = (y - app.preview.markdown.area.h * 0.4).max(0.0);
            let _ = target;
            None
        });
        let _ = url;
        // Locate the active ToggleDetails action directly in the laid block so it works even when offscreen.
        let (block_idx, details_id) = laid
            .iter_blocks()
            .find_map(|(i, _, b)| {
                b.items().iter().find_map(|it| match it {
                    plinth_typeset::Item::Action {
                        action: plinth_typeset::PreviewAction::ToggleDetails(id),
                        ..
                    } => Some((i, *id)),
                    _ => None,
                })
            })
            .expect("tall mermaid block must expose ToggleDetails action");
        let _ = block_idx;
        let (_, link_y, link_h) = laid.details_box(details_id).unwrap();
        let pad = laid.origin_y(0.0, 0.0);
        let center_scroll =
            (pad + link_y + link_h * 0.5 - app.preview.markdown.area.h * 0.5).max(0.0);
        app.scroll_markdown_to(center_scroll);
        paint(app);
        let (rect, _) = details_link_rect(app).expect("DETAILS button visible after scroll");
        let next_y = find_next_heading_screen_y(app);
        (rect, rect.y + rect.h * 0.5, next_y)
    };

    for round in 0..4 {
        if round == 3 {
            app.frame
                .renderer
                .as_mut()
                .unwrap()
                .resize_offscreen(680.0, 560.0, 1.0);
            app.relayout();
            paint(&mut app);
        }
        // Expand
        let (expand_rect, _, _) = scroll_button_to_center(&mut app);
        super::click(&mut app, center(expand_rect));
        settle(&mut app);

        // Scroll to the bottom collapse button and record screen positions.
        let (collapse_rect, btn_cy_before, next_y_before) = scroll_button_to_center(&mut app);
        super::click(&mut app, center(collapse_rect));
        settle(&mut app);

        let (after_rect, _) = details_link_rect(&app).expect("expand button stays visible");
        let btn_cy_after = after_rect.y + after_rect.h * 0.5;
        let next_y_after = find_next_heading_screen_y(&app);
        assert!(
            (btn_cy_after - btn_cy_before).abs() <= 2.0,
            "round {round}: toggle button jumped from {btn_cy_before} to {btn_cy_after}"
        );
        assert!(
            (next_y_after - next_y_before).abs() <= 2.0,
            "round {round}: next section jumped from {next_y_before} to {next_y_after}"
        );
    }

    assert_eq!(
        app.editor.active().unwrap().revision,
        initial_rev,
        "expanding/collapsing diagram must not modify document"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn svg_drawer_edits_keep_later_blocks_and_anchor() {
    use crate::app::hits::MarkdownHit;
    use plinth_preview::note_links::LinkTarget;
    use std::fs;
    let source = r#"![折线](line.svg)

<img src="grid.png" width="260" alt="网格">

[![查看表格](grid.png)](#表格)

## 表格

| 项目 | 数值 |
| --- | ---: |
| 甲 | 3.14 |

$$
x^2+y^2=z^2
$$

```mermaid
gantt
  dateFormat YYYY-MM-DD
  起草 :a, 2026-03-01, 2d
  校对 :b, after a, 1d
```
"#;
    let dir = sample_folder("md-svg-mixed");
    let path = dir.join("mixed.md");
    fs::write(&path, source).unwrap();
    fs::write(dir.join("line.svg"), LOGO).unwrap();
    let png = plinth_editor::paste::encode_png(400, 40, &vec![255; 400 * 40 * 4]).unwrap();
    fs::write(dir.join("grid.png"), png).unwrap();
    let open = || {
        let mut app = app_with(&path, false);
        app.config.ui_animations = Some(false);
        app.frame
            .renderer
            .as_mut()
            .unwrap()
            .resize_offscreen(1024., 1600., 1.);
        app.relayout();
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        app
    };
    let check = |app: &App, expected: &str| {
        assert_eq!(doc_text(app), expected);
        assert_parsed_matches_full(app);
        assert_eq!(app.hits.markdown_images.len(), 3);
        assert!((app.hits.markdown_images[1].rect.w - 260.).abs() < 1.);
        assert!(app.hits.markdown_links.iter().any(
            |(_, link)| matches!(link,MarkdownHit::Link(LinkTarget::Anchor(id)) if id=="表格")
        ));
        for kind in [
            SourceBlockKind::Table,
            SourceBlockKind::Math,
            SourceBlockKind::Mermaid,
        ] {
            find_target(app, kind);
        }
    };
    let mut app = open();
    check(&app, source);
    let target = find_target(&app, SourceBlockKind::Image);
    hover_and_click_source(&mut app, &target);
    put_caret(&mut app, "line.svg", false);
    app.insert_typed_text("./".into());
    settle(&mut app);
    app.close_source_drawer();
    settle(&mut app);
    check(&app, &source.replace("line.svg", "./line.svg"));
    app.run(plinth_editor::Command::Undo);
    settle(&mut app);
    check(&app, source);
    app.save_active();
    app.wait_for_saves();
    drop(app);
    let mut reopened = open();
    check(&reopened, source);
    reopened
        .frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(1024., 480., 1.);
    reopened.relayout();
    settle(&mut reopened);
    let index = reopened
        .hits
        .markdown_links
        .iter()
        .position(
            |(_, link)| matches!(link, MarkdownHit::Link(LinkTarget::Anchor(id)) if id == "表格"),
        )
        .unwrap();
    let top = reopened.preview.markdown.anchor_box("表格").unwrap().0;
    reopened.open_markdown_link(index);
    settle(&mut reopened);
    let expected = top.min(reopened.preview.markdown.max_scroll());
    assert!(expected > 0. && (reopened.preview.markdown.scroll() - expected).abs() < 1.);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn architecture_preview_opens_source_without_rewriting_ports_or_math() {
    let source = r#"```mermaid
architecture-beta
    group api(cloud)[应用服务]
    service server(server)[应用] in api
    service db(database)[数据库] in api
    service client(internet)[浏览器]
    client:R -[HTTPS]-> L:server{group}
    server:R <--> L:db
```

```mermaid
flowchart LR
    A[输入 $$x$$] -->|变换| B[输出 $$\frac{1}{x}$$]
    style B stroke:#2c9066,stroke-width:2px
    linkStyle 0 stroke:#2c9066,stroke-width:3px
```

$$
\begin{array}{c|cc}
 & A & B \\ \hline
 x & 1 & 2 \\
 y & 3 & 4
\end{array}
$$
"#;
    let (mut app, dir) = live_doc("architecture-preview", source);
    let target = find_target(&app, SourceBlockKind::Mermaid);
    let labels = diagram_block_texts(&app, target.block).concat();
    assert!(
        labels.contains("HTTPS") && labels.contains("数据库"),
        "{labels}"
    );
    shoot(&mut app, "architecture-preview");
    hover_and_click_source(&mut app, &target);
    assert!(
        app.hits
            .markdown_source_targets
            .iter()
            .any(|hit| hit.drawer_open && hit.range == target.range)
    );
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn selection_stays_visible_over_inline_and_image_source_backgrounds() {
    let source = "Before ==highlight== and `inline` after.\n\n![Example](logo.svg)";
    for theme in ["plinth.default", "plinth.github", "plinth.newsprint"] {
        let mut app = image_doc(source);
        app.config.light_theme = Some(theme.into());
        app.apply_theme(plinth_config::ThemeChoice::Light);
        app.config.ui_animations = Some(false);
        settle(&mut app);
        for word in ["ghli", "nlin", "ore ==highli", "ogo.s"] {
            if word == "ogo.s" {
                let image = find_target(&app, SourceBlockKind::Image);
                hover_and_click_source(&mut app, &image);
            }
            let start = source.find(word).unwrap();
            let end = start + word.len();
            // The cross-run selection extends forward. The three partial selections extend back.
            let (anchor, head) = if word.contains("==") {
                (start, end)
            } else {
                (end, start)
            };
            app.select(anchor, head);
            settle(&mut app);
            let md = &app.preview.markdown;
            let layout = md.session.layout.as_ref().unwrap();
            let (x, y, h) = layout.caret_point(start).unwrap();
            let (right, _, _) = layout.caret_point(end).unwrap();
            let left = app.markdown_column(md.area).left + x;
            let top = md.area.y - md.drawn.visual_offset() + y;
            let sample = |app: &App, from: f32, to: f32| {
                let renderer = app.frame.renderer.as_ref().unwrap();
                let image = renderer.image().unwrap();
                let scale = renderer.scale_factor();
                let mut pixels = Vec::new();
                for row in ((top + 2.) * scale) as usize..((top + h - 2.) * scale) as usize {
                    let base = row * image.width as usize;
                    pixels.extend_from_slice(
                        &image.pixels[base + ((left + from) * scale) as usize
                            ..base + ((left + to) * scale) as usize],
                    );
                }
                pixels
            };
            let samples = |app: &App| {
                (
                    sample(app, 1., right - x - 1.),
                    sample(app, -5., -2.),
                    sample(app, right - x + 2., right - x + 5.),
                )
            };
            // Only the selection pigment changes between renders, so glyphs
            // and opaque theme backgrounds cannot produce a false positive.
            let before = samples(&app);
            let original = app.palette.clone();
            let mut base = app.palette.base;
            base.selection = plinth_render::Color::hex(0xff00ff);
            app.palette =
                crate::theme::Palette::resolve(base, app.theme_variant(), &app.theme.active.layout);
            paint(&mut app);
            let after = samples(&app);
            assert!(
                before
                    .0
                    .iter()
                    .zip(&after.0)
                    .filter(|(a, b)| a != b)
                    .count()
                    > before.0.len() / 4,
                "{theme} {word}"
            );
            assert_eq!(before.1, after.1, "{theme} {word} left");
            assert_eq!(before.2, after.2, "{theme} {word} right");
            app.palette = original;
        }
    }
}

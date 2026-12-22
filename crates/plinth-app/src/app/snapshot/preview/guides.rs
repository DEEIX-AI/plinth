//! 排版标尺的开关、指针和键盘路径，检查像素、几何与编辑历史。
use super::*;
use winit::keyboard::ModifiersState;

fn pixels(app: &App) -> Vec<u32> {
    app.frame
        .renderer
        .as_ref()
        .unwrap()
        .image()
        .unwrap()
        .pixels
        .clone()
}
fn point(app: &App, text: &str, word: &str) -> (f32, f32) {
    let md = &app.preview.markdown;
    let laid = md.session.layout.as_ref().unwrap();
    let (x, y, h) = laid.caret_point(text.find(word).unwrap()).unwrap();
    (
        app.markdown_column(md.area).left + x + 2.0,
        md.area.y - md.drawn.visual_offset() + y + h * 0.5,
    )
}

#[test]
fn markdown_layout_guides_are_opt_in_and_do_not_change_text_or_geometry() {
    let text = "# 排版观察\n\n正文中的 **粗体**、`行内代码` 和 [链接](#列表)。\n\n## 列表\n\n- 第一项\n- 第二项\n  - 嵌套一层\n\n> 引用里的文字也有自己的基线。\n\n| 区域 | 示例 |\n| --- | --- |\n| 表格 | 单元格里的文字 |\n\n```rust\nlet height = 24;\n```\n\n下一段正文";
    let (mut app, dir) = live_doc("md-layout-guides", text);
    app.config.ui_animations = Some(false);
    app.config.ui_developer_mode = Some(true);
    assert!(!app.markdown_layout_guides());
    assert!(app.performance_bounds().is_some());
    app.config.ui_developer_mode = Some(false);
    app.config.ui_markdown_layout_guides = Some(true);
    assert!(!app.markdown_layout_guides());
    let geometry = |app: &App| {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        (
            laid.tops().to_vec(),
            laid.height(),
            laid.full_text(),
            text.char_indices()
                .map(|(i, _)| laid.caret_point(i))
                .collect::<Vec<_>>(),
        )
    };
    for mode in [PreviewMode::Preview, PreviewMode::Split] {
        app.set_preview_mode(mode);
        settle(&mut app);
        let (x, y) = point(&app, text, "单元格");
        app.on_mouse_move(x, y);
        settle(&mut app);
        let expected = geometry(&app);
        let clean = pixels(&app);
        app.config.ui_developer_mode = Some(true);
        assert!(app.markdown_layout_guides());
        assert!(app.performance_bounds().is_none());
        shoot(
            &mut app,
            if mode == PreviewMode::Preview {
                "layout-guides-table"
            } else {
                "layout-guides-split"
            },
        );
        assert_eq!(geometry(&app), expected);
        let focus = pixels(&app);
        assert!(clean != focus);
        // 表格悬停不会给标题、段落或列表的每个样式片段套框。
        let stride = app.frame.renderer.as_ref().unwrap().image().unwrap().width as usize;
        let untouched = (point(&app, text, "第二项").1 * SCALE) as usize * stride;
        assert!(
            clean[..untouched] == focus[..untouched],
            "unrelated blocks must stay clean"
        );
        app.pointer.modifiers = ModifiersState::ALT;
        shoot(
            &mut app,
            if mode == PreviewMode::Preview {
                "layout-guides-table-detail"
            } else {
                "layout-guides-split-detail"
            },
        );
        assert!(focus != pixels(&app));
        assert_eq!(geometry(&app), expected);
        app.pointer.modifiers = ModifiersState::empty();
        paint(&mut app);
        assert!(
            focus == pixels(&app),
            "releasing Alt must restore the same target"
        );
        app.config.ui_developer_mode = Some(false);
        paint(&mut app);
        assert!(
            clean == pixels(&app),
            "turning off guides must restore the original pixels"
        );
        if mode == PreviewMode::Preview {
            app.config.ui_developer_mode = Some(true);
            app.pointer.mouse = point(&app, text, "第二项");
            shoot(&mut app, "layout-guides-list");
            app.pointer.mouse = point(&app, text, "let height");
            shoot(&mut app, "layout-guides-code");
            app.pointer.modifiers = ModifiersState::ALT;
            shoot(&mut app, "layout-guides-code-detail");
            app.pointer.modifiers = ModifiersState::empty();
            app.cursor_left();
            paint(&mut app);
            let idle = pixels(&app);
            app.config.ui_developer_mode = Some(false);
            paint(&mut app);
            assert!(
                idle == pixels(&app),
                "leaving the window should clear inspection"
            );
        }
    }
    app.set_preview_mode(PreviewMode::Source);
    app.config.ui_developer_mode = Some(true);
    settle(&mut app);
    assert!(!app.markdown_layout_guides());
    assert!(app.performance_bounds().is_some());
    assert_eq!(doc_text(&app), text);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn markdown_layout_guides_show_live_blank_rows_without_changing_history() {
    let (mut app, dir) = live_doc("md-guides-enter", "# 标题\n\n下段");
    app.config.ui_developer_mode = Some(true);
    app.config.ui_markdown_layout_guides = Some(true);
    app.config.ui_animations = Some(false);
    put_caret(&mut app, "标题", true);
    app.start_live_editing();
    let enter = super::replay::Action::Key(winit::keyboard::NamedKey::Enter);
    enter.apply(&mut app);
    enter.apply(&mut app);
    settle(&mut app);
    let layout = app.preview.markdown.session.layout.as_ref().unwrap();
    let rows: Vec<_> = layout.blank_row_tops(0.0..layout.height).collect();
    assert_eq!(rows.len(), 2);
    assert!(rows[1] - rows[0] >= layout.body_line.height() - 0.01);
    app.pointer.mouse = (-1.0, -1.0);
    shoot(&mut app, "layout-guides-blanks");
    super::replay::Action::Commit("字").apply(&mut app);
    settle(&mut app);
    assert!(with_caret(&app).contains("字|"));
    for _ in 0..3 {
        super::replay::Action::Undo.apply(&mut app);
    }
    settle(&mut app);
    assert_eq!(with_caret(&app), "# 标题|\n\n下段");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn markdown_layout_guides_follow_one_visual_line_and_measure_gaps() {
    let text = r#"## 行高与段落间距

正文中的 **粗体**、*斜体*、`inline code` 和 [链接](#表格) 共用一个行框。如果一段文字自然折行，指针移到下一行时，只改变当前行的底色。

### 同一行里的多种样式

- **第一项**包含 `line_height`、`padding` 和 $a+b$。当文字跨越多个样式时，沿着这一行左右移动鼠标。
- **第二项**可以继续编辑。按回车新增一项，再按一次退出列表。
  - 缩进一层，比较基线和上下间隔。

> [!TIP]
> 移动鼠标查看块高，按住 Option 查看上下间距。直接指向两个段落之间的留白，可以单独测量它的高度。

### 代码块

```rust
fn row_height(line: f32, padding: f32) -> f32 {
    let content = line.max(1.0);
    content + 2.0 * padding
}
```

### 表格

| 对象 | 观察位置 |
| --- | --- |
| 单元格 | 文字行高与上下留白 |
| 整个表格 | 行高与边框 |

### 标题后的空段

尝试在标题末尾连续回车，再输入一个汉字。观察空段变成正文时，行高和下方段落的位置是否改变。
"#;
    let (mut app, dir) = live_doc("md-guides-mixed", text);
    app.config.ui_animations = Some(false);
    app.config.markdown_custom_font_size = Some(true);
    app.config.markdown_font_size = Some(14.0);
    app.panels.sidebar.legacy_chrome = false;
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(1121.0, 925.0, SCALE);
    app.config.ui_developer_mode = Some(true);
    app.config.ui_markdown_layout_guides = Some(true);
    settle(&mut app);
    let (x, y) = point(&app, text, "let content");
    app.on_mouse_move(x, y);
    shoot(&mut app, "layout-guides-mixed");
    let row = pixels(&app);
    let (x2, y2) = point(&app, text, "line.max");
    app.on_mouse_move(x2, y2);
    paint(&mut app);
    assert!(
        row == pixels(&app),
        "token boundaries must not move the line guide"
    );
    app.pointer.modifiers = ModifiersState::ALT;
    shoot(&mut app, "layout-guides-mixed-detail");
    assert!(row != pixels(&app));
    app.pointer.modifiers = ModifiersState::empty();
    let (x, y) = point(&app, text, "第二项");
    let (_, y2) = point(&app, text, "缩进一层");
    app.on_mouse_move(x, (y + y2) / 2.0);
    shoot(&mut app, "layout-guides-gap");
    let gap = pixels(&app);
    app.on_mouse_move(x, y);
    paint(&mut app);
    assert!(gap != pixels(&app));
    app.select_theme(true);
    app.pointer.modifiers = ModifiersState::ALT;
    shoot(&mut app, "layout-guides-dark");
    assert_eq!(doc_text(&app), text);
    std::fs::remove_dir_all(dir).unwrap();
}

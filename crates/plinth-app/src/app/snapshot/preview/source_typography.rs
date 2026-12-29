//! 写作模式 Markdown 源码排版与可读性测试（居中阅读栏、稀疏行号、行高、语法降噪与代码文件隔离）。

use plinth_editor::PreviewMode;

use super::*;

#[test]
fn writing_markdown_source_uses_centered_column_and_comfortable_line_height() {
    let dir = sample_folder("md-source-typography");
    let path = dir.join("note.md");
    let text = "\
# Heading One

Paragraph with **bold**, *italic*, ***both***, ~~strike~~, ==highlight==, `inline()`, and [Plinth](https://example.com).

> Quoted line that is long enough to test hanging indentation in soft wrap mode across the reading column.

- List item that is long enough to verify soft-wrap hanging indentation aligns continuation lines neatly beneath text.
- [x] Task item with checkbox wrapping across multiple visual lines neatly.

```rust
fn main() {
    println!(\"hello\");
}
```

---

Line 10
";
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    app.panels.sidebar.legacy_chrome = false;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(1200.0, 800.0, SCALE);
    app.set_preview_mode(PreviewMode::Source);
    app.relayout();
    paint(&mut app);

    assert!(app.writing_markdown_source());
    let doc = app.editor.active().unwrap();
    assert!(app.markdown_source_styled(doc));

    // Centered reading column aligns text origin with markdown_column().left.
    let col = app.markdown_column(app.layout.editor);
    assert!(
        (app.layout.text.x + TEXT_PAD - col.left).abs() <= 1.0,
        "text.x+TEXT_PAD={} vs col.left={}",
        app.layout.text.x + TEXT_PAD,
        col.left
    );
    assert!(app.layout.gutter.x > app.layout.editor.x);

    // Comfortable line height exceeds base code line height.
    let lh = app.editor_line_height();
    assert!(lh > app.fonts.line_height);

    // Clicking row N hits the exact line under the pointer with comfortable line height.
    let y_line_2 = app.layout.text.y + 2.5 * lh;
    let pos = app.pos_at(app.layout.text.x + TEXT_PAD, y_line_2).unwrap();
    let (line, _) = app.editor.active().unwrap().text().pos_to_line_col(pos);
    assert_eq!(line, 2);

    // Light & dark renders succeed with sparse line numbers and with all/off modes.
    app.set_theme_choice(ThemeChoice::Dark);
    paint(&mut app);
    app.config.line_numbers = Some(plinth_config::LineNumbers::All);
    app.relayout();
    paint(&mut app);
    app.config.line_numbers = Some(plinth_config::LineNumbers::Off);
    app.relayout();
    paint(&mut app);
    app.config.line_numbers = None;

    // Switching to Split mode leaves writing_markdown_source() false while keeping syntax styling.
    app.set_preview_mode(PreviewMode::Split);
    app.relayout();
    paint(&mut app);
    assert!(!app.writing_markdown_source());
    assert!(app.markdown_source_styled(app.editor.active().unwrap()));
    assert_eq!(app.editor_line_height(), app.fonts.line_height);

    // Switching back to Source restores centered column.
    app.set_preview_mode(PreviewMode::Source);
    app.relayout();
    paint(&mut app);
    assert!(app.writing_markdown_source());
    let wrapped_right = app.layout.text.right();

    // Disabling word wrap releases the right edge so wide tables are not clipped mid-screen.
    app.config.word_wrap = Some(false);
    app.relayout();
    paint(&mut app);
    assert!(app.layout.text.right() > wrapped_right);
    app.config.word_wrap = None;
    app.relayout();
    paint(&mut app);

    // Sticky hit-testing ignores blank margins outside the centered reading column.
    app.hits.sticky = vec![crate::app::StickyRow {
        line: 0,
        depth: 0,
        y: 0.0,
    }];
    let sticky_y = app.layout.text.y + 4.0;
    assert!(app.sticky_at(app.layout.editor.x + 4.0, sticky_y).is_none());
    let band = app.editor_row_band(app.layout.text.y, app.editor_line_height());
    assert!(app.sticky_at(band.x + 8.0, sticky_y).is_some());
    app.hits.sticky.clear();

    // Non-Markdown code file keeps classic left-aligned layout and default line height.
    let code_path = dir.join("main.rs");
    std::fs::write(&code_path, "fn main() {}\n").unwrap();
    app.open_path(&code_path);
    app.relayout();
    paint(&mut app);
    assert!(!app.writing_markdown_source());
    assert!(!app.markdown_source_styled(app.editor.active().unwrap()));
    assert_eq!(app.layout.gutter.x, app.layout.editor.x);
    assert_eq!(app.editor_line_height(), app.fonts.line_height);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_source_mode_is_per_document_and_default_view_is_a_setting() {
    use crate::keymap::Action;
    use crate::layout::Setting;
    use plinth_editor::PreviewKind;

    let dir = sample_folder("md-source-mode-per-doc");
    let a = dir.join("a.md");
    let b = dir.join("b.md");
    let c = dir.join("c.md");
    let d = dir.join("d.md");
    let e = dir.join("e.md");
    let json = dir.join("data.json");
    for (p, body) in [
        (&a, "# A\n"),
        (&b, "# B\n"),
        (&c, "# C\n"),
        (&d, "# D\n"),
        (&e, "# E\n"),
        (&json, "{}\n"),
    ] {
        std::fs::write(p, body).unwrap();
    }

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    App::apply_preview_state(&mut app.editor, &app.state);
    App::apply_markdown_default_view(&mut app.editor, &app.config, &app.state);

    let mode = |app: &App| app.editor.active().unwrap().preview_mode();
    app.open_path(&a);
    paint(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);

    app.open_path(&b);
    paint(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);

    // 切换到 a.md 并开启源码模式：只影响当前文档，不改写全局默认或已打开的 b.md。
    app.open_path(&a);
    paint(&mut app);
    app.run_action(Action::MarkdownSourceMode);
    assert_eq!(mode(&app), PreviewMode::Source);
    assert!(!app.state.preview_modes.contains_key("markdown"));
    assert_eq!(
        app.editor.preview_default(PreviewKind::Markdown),
        PreviewMode::Preview
    );

    // 新标签打开 b.md / c.md / 新建笔记 / 双链打开 d.md / 外部打开 e.md 均保持富文本预览。
    app.open_file_with(&b, crate::app::workspace::OpenTabOptions::NEW_TAB);
    paint(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);

    app.open_file_with(&c, crate::app::workspace::OpenTabOptions::NEW_TAB);
    paint(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);

    app.new_file();
    paint(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);

    app.open_path(&b);
    paint(&mut app);
    app.open_markdown_file(&d, "d.md");
    paint(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);

    app.open_external_file(&e, false);
    paint(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);

    // 通过双链切回仍处于打开状态且为源码模式的 a.md，保留其单文档状态。
    let a_canon = plinth_editor::canonical_path(&a);
    assert!(
        app.open_document(&a_canon).is_some(),
        "a.md should remain open in a background tab"
    );
    app.open_markdown_file(&a, "a.md");
    paint(&mut app);
    assert_eq!(mode(&app), PreviewMode::Source);

    // 在设置中将默认写作视图设为源码：持久化到 config，后续新建/打开及重启后均默认进入源码。
    app.set_segmented_choice(Setting::MarkdownDefaultView, 1);
    assert_eq!(
        app.config.markdown_default_view,
        Some(plinth_config::MarkdownDefaultView::Source)
    );
    assert_eq!(app.preferred_markdown_mode(), PreviewMode::Source);
    assert_eq!(
        app.editor.preview_default(PreviewKind::Markdown),
        PreviewMode::Source
    );

    let json_cfg = app.config.to_json();
    let (reloaded_cfg, problems) = plinth_config::Config::parse(&json_cfg);
    assert!(problems.is_empty(), "{problems:?}");
    let mut fresh = blank_app(false);
    fresh.panels.sidebar.legacy_chrome = false;
    fresh.config = reloaded_cfg;
    App::apply_preview_state(&mut fresh.editor, &fresh.state);
    App::apply_markdown_default_view(&mut fresh.editor, &fresh.config, &fresh.state);
    assert_eq!(
        fresh.editor.preview_default(PreviewKind::Markdown),
        PreviewMode::Source
    );
    fresh.open_path(&c);
    paint(&mut fresh);
    assert_eq!(mode(&fresh), PreviewMode::Source);
    fresh.new_file();
    paint(&mut fresh);
    assert_eq!(mode(&fresh), PreviewMode::Source);

    // 打开非 Markdown 文件不影响默认写作视图。
    fresh.open_path(&json);
    paint(&mut fresh);
    assert_eq!(
        fresh.editor.preview_default(PreviewKind::Markdown),
        PreviewMode::Source
    );

    // 在 a.md 切回排版视图，不影响其他文档的默认值。
    app.open_path(&a);
    paint(&mut app);
    app.run_action(Action::MarkdownSourceMode);
    assert_eq!(mode(&app), PreviewMode::Preview);
    assert_eq!(
        app.editor.preview_default(PreviewKind::Markdown),
        PreviewMode::Source
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn line_numbers_modes_hover_reveal_and_settings_preview() {
    use crate::layout::Setting;
    use plinth_config::LineNumbers;

    let dir = sample_folder("md-line-numbers-modes");
    let path = dir.join("note.md");
    let body: String = (1..=25).map(|i| format!("Line {i}\n")).collect();
    std::fs::write(&path, body).unwrap();

    let mut app = app_with(&path, false);
    app.panels.sidebar.legacy_chrome = false;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(1200.0, 800.0, SCALE);
    app.set_preview_mode(PreviewMode::Source);
    app.relayout();
    paint(&mut app);

    // 默认稀疏模式，移入行号栏前不显影、移入后显影并记录悬停行。
    assert_eq!(app.line_numbers_mode(), LineNumbers::Sparse);
    assert_eq!(app.segmented_index(Setting::LineNumbers), 0);
    assert_eq!(app.gutter_reveal(), 0.0);

    let gx = app.layout.gutter.x + 8.0;
    let gy = app.layout.text.y + app.editor_line_height() * 2.5;
    app.on_mouse_move(gx, gy);
    assert_eq!(app.motion.gutter_hover_line, Some(2));
    assert!(app.gutter_reveal() > 0.0);
    paint(&mut app);

    // 移出后清除悬停行。
    app.on_mouse_move(app.layout.text.x + 40.0, gy);
    assert_eq!(app.motion.gutter_hover_line, None);

    // 分段控件切换三档与快捷键 toggle。
    app.set_segmented_choice(Setting::LineNumbers, 1);
    assert_eq!(app.line_numbers_mode(), LineNumbers::All);
    assert_eq!(app.segmented_index(Setting::LineNumbers), 1);
    app.set_segmented_choice(Setting::LineNumbers, 2);
    assert_eq!(app.line_numbers_mode(), LineNumbers::Off);
    assert_eq!(app.segmented_index(Setting::LineNumbers), 2);
    app.toggle_line_numbers();
    assert_eq!(app.line_numbers_mode(), LineNumbers::Sparse);

    // 设置页动画演示在三种模式下均可正常绘制。
    assert!(Setting::LineNumbers.has_preview());
    app.open_settings();
    for mode in LineNumbers::ALL {
        app.set_line_numbers_mode(mode);
        app.show_hover_preview(Setting::LineNumbers);
        paint(&mut app);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn word_wrap_defaults_on_source_diff_resets_and_table_column_paints() {
    use crate::layout::{Setting, SettingsPage};
    use plinth_config::LineNumbers;

    let dir = sample_folder("md-source-polish-final");
    let path = dir.join("table.md");
    std::fs::write(
        &path,
        "\
| Name | Status | Note |
| :--- | :---: | :--- |
| alpha | `ok` | first row |
| beta | `warn` | second row |
",
    )
    .unwrap();

    let mut app = app_with(&path, false);
    app.panels.sidebar.legacy_chrome = false;
    app.frame
        .renderer
        .as_mut()
        .unwrap()
        .resize_offscreen(1200.0, 800.0, SCALE);
    app.set_preview_mode(PreviewMode::Source);
    app.relayout();
    paint(&mut app);

    // 默认开启自动换行。
    assert!(app.switch_on(Setting::WordWrap));
    assert!(app.source_diff_is_default());

    // 将光标移到表格第 2 列（Status），浅色与深色模式均可正常绘制。
    let pos = app.editor.active().unwrap().text().line_start(2) + 10;
    app.select(pos, pos);
    paint(&mut app);
    app.set_theme_choice(ThemeChoice::Dark);
    paint(&mut app);

    // 源码与差异「恢复默认」按钮把被修改项一次性重置回默认。
    app.config.editor_size = Some(16.0);
    app.config.tab_width = Some(2);
    app.config.line_numbers = Some(LineNumbers::Off);
    app.config.word_wrap = Some(false);
    app.config.diff_inline = Some(true);
    app.config.markdown_shortcuts = Some(false);
    assert!(!app.source_diff_is_default());
    app.open_settings();
    app.settings_show_page(SettingsPage::Editor);
    app.open_detail_subpage(Setting::SourceDiffSettings);
    paint(&mut app);
    assert!(app.settings_layout().source_diff_reset.is_some());
    app.reset_source_diff_settings();
    assert!(app.source_diff_is_default());
    assert!(app.switch_on(Setting::WordWrap));
    assert_eq!(app.line_numbers_mode(), LineNumbers::Sparse);

    let _ = std::fs::remove_dir_all(&dir);
}

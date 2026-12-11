//! Markdown 预览的显示选项：正文宽度、钉住标题列表、可编辑预览的原文行号和代码块的行号。

use plinth_editor::PreviewMode;

use crate::app::input::context_menu::MenuCommand;
use crate::app::preview::markdown::laid::{MAX_WIDTH, WIDE_WIDTH};
use crate::layout::Setting;

use super::*;

/// 三个标题、一段两行的段落和一个三行的代码块；原文第 0、2、4、5、7、11、13 行有文字。
const DOC: &str = "# 第一节\n\n正文第一行\n\n第二段第一行\n第二段第二行\n\n```rust\nfn a() {}\nlet b = 1;\nlet c = 2;\n```\n\n## 第二节\n\n## 第三节\n";

/// 打开写有 [`DOC`] 的 `NOTES.md`，以 `mode` 显示预览。
fn notes(name: &str, mode: PreviewMode) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let path = dir.join("NOTES.md");
    std::fs::write(&path, DOC).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(mode);
    settle(&mut app);
    (app, dir)
}

/// 正文宽度：最宽的一块（标题下的横线与正文同宽）。
fn text_width(app: &App) -> f32 {
    app.preview
        .markdown
        .session
        .layout
        .as_ref()
        .unwrap()
        .key
        .width
}

/// 正文宽度默认为主题宽度，可在预览右键菜单「正文宽度」中选择预设档位或「全宽」，
/// 选中的一项打勾，并写回配置。
#[test]
fn the_text_width_has_three_levels() {
    use plinth_config::TextWidth;
    let (mut app, dir) = notes("md-width", PreviewMode::Preview);
    app.toggle_sidebar();
    settle(&mut app);
    assert_eq!(text_width(&app), MAX_WIDTH);
    assert!(app.menu_checked(MenuCommand::ContentWidth(None)));

    let area = app.preview.markdown.area;
    let choose = |app: &mut App, cmd: MenuCommand| {
        right_click(app, (area.x + area.w / 2.0, area.y + 40.0));
        app.run_menu_command(cmd);
        settle(app);
    };
    choose(&mut app, MenuCommand::ContentWidth(Some(2))); // LG (1024 px)
    assert_eq!(app.config.markdown_content_width, Some(1024));
    // 已移除主区目录导航：不再在左侧为指示条预留列宽，左右各自保留 32 逻辑像素留白。
    let room = |app: &App| {
        let left = app
            .preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .column_bounds()
            .0;
        (area.right() - 32.0 - left).floor()
    };
    assert_eq!(text_width(&app), 1024.0_f32.min(room(&app)));
    assert!(app.menu_checked(MenuCommand::ContentWidth(Some(2))));
    choose(&mut app, MenuCommand::ContentWidthFull);
    assert_eq!(app.config.markdown_text_width, Some(TextWidth::Full));
    assert!(app.menu_checked(MenuCommand::ContentWidthFull));
    assert_eq!(text_width(&app), room(&app));
    assert_eq!(room(&app), (area.w - 64.0).floor());
    choose(&mut app, MenuCommand::ContentWidth(None));
    assert_eq!(text_width(&app), MAX_WIDTH);
    let _ = WIDE_WIDTH;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "manual light/dark writing layout comparison"]
fn shoot_writing_page() {
    let dir = sample_folder("md-writing-page");
    let path = dir.join("Writing.md");
    std::fs::write(&path, "# 写作样稿\n\n一段中英文混排的正文，mixed English and 中文。这里用两句话看折行、字间距与阅读宽度。\n\n第二段包含 **加粗**、*强调* 和 [相对链接](其他笔记.md)。\n\n## 小标题\n\n- [x] 第一项已经完成\n- 第二项继续写\n\n### 更细的说明\n\n> 一段引用，不改变原始 Markdown 的格式。\n\n| 项目 | 数量 |\n| --- | --- |\n| 茶 | 2 |\n").unwrap();
    for (name, dark, width) in [("light-wide", false, 1100.0), ("dark-narrow", true, 580.0)] {
        let mut app = app_with(&path, dark);
        app.frame.renderer = Some(
            Renderer::offscreen(width, 720.0, SCALE, app.palette.frame_bg, None, None).unwrap(),
        );
        paint(&mut app);
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let area = app.preview.markdown.area;
        assert!(
            laid.key.width <= MAX_WIDTH
                && laid.column_bounds().0 >= area.x
                && laid.column_bounds().0 + laid.key.width <= area.right()
        );
        shoot(&mut app, &format!("writing-page-{name}"));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 可编辑的预览按原文编行号：从原文一行的开头排起的显示行写该行的行号，空行和代码块的围栏
/// 没有；开启普通换行保留时续行单独编号，关闭后折叠为一段只写首行。代码块里不再另编行号。
#[test]
fn the_editable_preview_numbers_source_lines() {
    let (mut app, dir) = notes("md-numbers", PreviewMode::Preview);
    assert!(app.markdown_live());
    assert!(!app.markdown_line_numbers_on());
    let lines = |app: &App| {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let rope = app.editor.active().unwrap().text().rope().unwrap();
        let found = laid.source_lines(rope, 0.0..laid.height);
        found.into_iter().map(|(line, _)| line).collect::<Vec<_>>()
    };
    assert_eq!(lines(&app), [0, 2, 4, 5, 8, 9, 10, 13, 15]);
    assert!(app.run_action(crate::keymap::Action::MarkdownPreserveLineBreaks));
    settle(&mut app);
    assert_eq!(lines(&app), [0, 2, 4, 8, 9, 10, 13, 15]);
    // 可编辑的预览在左侧编行号，代码块里不再另编。
    assert!(
        !app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .key
            .numbers
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// 两种预览中的代码块从 1 起编行号，带分隔竖线；行号不属于正文，不随复制带出。
/// 代码块开关独立于原文行号，在右键菜单中关闭后不再编号。
#[test]
fn code_blocks_have_independent_line_numbers() {
    use plinth_render::Stroke;
    use plinth_typeset::Item;

    let key = |app: &App| {
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .key
            .numbers
    };
    for (name, mode) in [
        ("md-code-numbers-live", PreviewMode::Preview),
        ("md-code-numbers-split", PreviewMode::Split),
    ] {
        let (mut app, dir) = notes(name, mode);
        assert!(!key(&app));
        app.settings_toggle(Setting::MarkdownCodeLineNumbers);
        settle(&mut app);
        assert_eq!(app.config.markdown_code_line_numbers, Some(true));
        assert!(key(&app));
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let code = laid.block_at(3).unwrap();
        let numbers: Vec<_> = code
            .items()
            .iter()
            .filter_map(|item| match item {
                Item::Text {
                    text, span: None, ..
                } => Some(text.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(numbers, ["1", "2", "3"]);
        assert!(code.items().iter().any(|item| matches!(item,
            Item::Path { strokes, .. } if matches!(strokes.as_ref(),
                [Stroke::Line(x1, y1, x2, y2)] if x1 == x2 && y2 > y1))));
        let text = app.preview.markdown.full_text().unwrap();
        assert!(text.contains("fn a() {}\nlet b = 1;\nlet c = 2;"), "{text}");
        assert!(!text.contains("1fn") && !text.contains("2let"));
        if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
            shoot(&mut app, name);
        }

        app.settings_toggle(Setting::LineNumbers);
        app.settings_toggle(Setting::MarkdownLineNumbers);
        settle(&mut app);
        assert!(key(&app));
        assert!(app.menu_checked(MenuCommand::MarkdownCodeLineNumbers));
        let area = app.preview.markdown.area;
        right_click(&mut app, (area.x + area.w / 2.0, area.y + 40.0));
        assert!(menu_commands(&app).contains(&(MenuCommand::MarkdownCodeLineNumbers, true)));
        app.run_menu_command(MenuCommand::MarkdownCodeLineNumbers);
        settle(&mut app);
        assert_eq!(app.config.markdown_code_line_numbers, Some(false));
        assert!(!key(&app) && !app.menu_checked(MenuCommand::MarkdownCodeLineNumbers));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 截图：可编辑预览的原文行号与钉住的标题列表；分栏右侧代码块的行号；正文铺满。
#[test]
#[ignore = "截图，手动运行"]
fn shoot_preview_options() {
    let (mut app, dir) = notes("md-options-shot", PreviewMode::Preview);
    app.settings_toggle(Setting::MarkdownLineNumbers);
    app.settings_toggle(Setting::MarkdownCodeLineNumbers);
    app.toggle_sidebar();
    settle(&mut app);
    shoot(&mut app, "md-options-live");
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    shoot(&mut app, "md-options-split");
    app.set_preview_mode(PreviewMode::Preview);
    app.set_markdown_content_width_full();
    settle(&mut app);
    shoot(&mut app, "md-options-full");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 能否预览取决于文档当前的语言：未保存的新文件和扩展名不符的文件在状态栏中选择语言后可以预览；
/// 预览中换成不可预览的语言时回到源代码。
#[test]
fn the_preview_follows_the_chosen_language() {
    use plinth_editor::PreviewKind;
    let language = |id: &str| plinth_syntax::find(id).unwrap();
    let dir = sample_folder("preview-by-language");
    let mut app = app_with(&dir.join("short.rs"), false);
    let kind = |app: &App| app.editor.active().unwrap().preview_kind();
    let mode = |app: &App| app.editor.active().unwrap().preview_mode();

    // 已保存的普通文本可以选择用 Markdown 排版。
    app.open_path(&dir.join("a.txt"));
    assert_eq!(kind(&app), None);
    app.use_language(language("markdown"));
    assert_eq!(kind(&app), Some(PreviewKind::Markdown));
    app.run(Command::Insert(
        "# 标题\n\n正文 ![图](a.png)\n\n## 小节\n".into(),
    ));
    settle(&mut app);
    assert_eq!(mode(&app), PreviewMode::Preview);
    let text = app.preview.markdown.full_text().unwrap();
    assert!(text.contains("标题") && text.contains("小节"), "{text}");

    // 预览中换成不可预览的语言：回到源代码，文字正常显示。
    app.use_language(plinth_syntax::detect("plain.unknown"));
    settle(&mut app);
    assert_eq!((kind(&app), mode(&app)), (None, PreviewMode::Source));
    assert!(app.editor.active().unwrap().shows_text());

    // 分栏时换成另一种可预览的语言：先回到源代码，之后按新语言预览。
    app.use_language(language("markdown"));
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    app.use_language(language("csv"));
    assert_eq!(
        (kind(&app), mode(&app)),
        (Some(PreviewKind::Table), PreviewMode::Source)
    );
    app.use_language(language("svg"));
    assert_eq!(kind(&app), Some(PreviewKind::Svg));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 很长的文档改变宽度时分帧排版：这一帧只排看得见的块，其余的留到以后的帧里补排；补排期间
/// 预览顶边所在的块不动，排完后与一次排完的结果相同。
#[test]
fn a_long_document_is_laid_out_over_several_frames_after_its_width_changes() {
    let dir = sample_folder("md-catch-up");
    let path = dir.join("long.md");
    let text: String = (0..400)
        .map(|i| {
            format!(
                "Paragraph {i} {}\n\n",
                "with enough words to wrap. ".repeat(6)
            )
        })
        .collect();
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    app.set_markdown_content_width_full();
    settle(&mut app);
    let laid = |app: &App| {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        (laid.key.width, laid.height, laid.stale_count())
    };
    let (wide, wide_height, waiting) = laid(&app);
    assert_eq!(waiting, 0);

    // 滚到中间，记下顶边所在的块。
    app.preview.markdown.scroll_to(wide_height / 2.0);
    paint(&mut app);
    let top = |app: &App| {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        laid.place_at(laid.content_y(app.preview.markdown.scroll()))
            .unwrap()
    };
    let (held, _) = top(&app);

    // 不给补排的时间：收起侧栏使正文变宽，这一帧只排了看得见的块。
    app.preview
        .markdown
        .set_catch_up_budget(Some(std::time::Duration::ZERO));
    app.toggle_sidebar();
    paint(&mut app);
    let (width, _, waiting) = laid(&app);
    assert!(width > wide && waiting > 300, "{width} {waiting}");
    assert!(app.preview.markdown.is_catch_up_pending() && app.animating());
    assert_eq!(top(&app).0, held);
    let area = app.preview.markdown.area;
    let shown = {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let y = laid.content_y(app.preview.markdown.scroll());
        laid.blocks_in(y, y + area.h)
    };
    let laid_now = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(shown.clone().all(|i| !laid_now.is_stale(i)), "{shown:?}");

    // 给足时间：下一帧排完，顶边所在的块仍是那一块。
    app.preview.markdown.set_catch_up_budget(None);
    paint(&mut app);
    let (_, height, waiting) = laid(&app);
    assert_eq!(waiting, 0);
    assert!(!app.preview.markdown.is_catch_up_pending());
    assert_eq!(top(&app).0, held);

    // 与一次排完的结果相同：换回原来的宽度再换回来，高度一致。
    app.toggle_sidebar();
    paint(&mut app);
    assert_eq!(laid(&app), (wide, wide_height, 0));
    app.toggle_sidebar();
    paint(&mut app);
    assert_eq!(laid(&app), (width, height, 0));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 很长的文档只保留视口附近的块的排版结果：其余的块释放要画的项，滚动、查找、移动光标到
/// 那里时重新排版，文档的总高度不变。
#[test]
fn a_long_document_keeps_layout_only_near_the_viewport() {
    let dir = sample_folder("md-shed");
    let path = dir.join("long.md");
    let text: String = (0..1500)
        .map(|i| {
            format!(
                "Paragraph {i} [link](#p{i}) {}\n\n",
                "with some more words. ".repeat(5)
            )
        })
        .collect();
    std::fs::write(&path, text).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    // （释放了要画的项的块数，视口内是否都排好了，总高度）
    let state = |app: &App| {
        let laid = app.preview.markdown.session.layout.as_ref().unwrap();
        let y = laid.content_y(app.preview.markdown.scroll());
        let seen = laid.blocks_in(y, y + app.preview.markdown.area.h);
        let shed = laid.iter_blocks().filter(|(_, _, b)| b.is_shed()).count();
        let drawn = seen.clone().all(|i| !laid.block_at(i).unwrap().is_shed());
        (shed, drawn, laid.height, seen)
    };
    let (shed, drawn, height, seen) = state(&app);
    assert!(shed > 1000 && drawn && seen.start == 0, "{shed} {seen:?}");
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(
        laid.block_at(1400).unwrap().is_shed() && laid.block_at(1400).unwrap().links_to("#p1400")
    );
    assert!(app.preview.markdown.memo.len() < 600);

    // 滚到中间：视口内的块重新排好，开头的块释放，总高度不变。
    app.preview.markdown.scroll_to(height / 2.0);
    paint(&mut app);
    let (shed, drawn, now, seen) = state(&app);
    assert!(shed > 1000 && drawn && seen.start > 500, "{shed} {seen:?}");
    assert_eq!(now, height);
    assert!(
        app.preview
            .markdown
            .session
            .layout
            .as_ref()
            .unwrap()
            .block_at(0)
            .unwrap()
            .is_shed()
    );

    // 查找跳到靠后的一处：选中的文字所在的块排好，滚动到它附近。
    let full = app.preview.markdown.full_text().unwrap();
    let at = full
        .find("Paragraph 1450 ")
        .map(|byte| full[..byte].chars().count())
        .unwrap();
    app.select_in_markdown(at, at + 14);
    settle(&mut app);
    let (_, drawn, now, seen) = state(&app);
    assert!(drawn && seen.contains(&1450), "{seen:?}");
    assert_eq!(now, height);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(!laid.block_at(1450).unwrap().is_shed());

    // 改变宽度后分帧重排，排完后离视口远的块仍然释放。
    app.set_markdown_content_width_full();
    settle(&mut app);
    let (shed, drawn, _, seen) = state(&app);
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(
        shed > 1000 && drawn,
        "{shed} {seen:?}; retained: {:?}; pending: {}",
        laid.near().map(|near| &near.rows),
        laid.pending()
    );
    assert!(!app.preview.markdown.is_catch_up_pending());

    // 可编辑的预览里光标跳到文末：光标所在的块排好，预览滚动到那里；回到开头同样如此。
    assert!(app.markdown_live());
    app.focus = Focus::Editor;
    app.run(plinth_editor::Command::DocEnd { extend: false });
    settle(&mut app);
    let (_, drawn, _, seen) = state(&app);
    assert!(drawn && seen.end >= 1499, "{seen:?}");
    let laid = app.preview.markdown.session.layout.as_ref().unwrap();
    assert!(!laid.block_at(1499).unwrap().is_shed() && laid.block_at(0).unwrap().is_shed());
    app.run(plinth_editor::Command::DocStart { extend: false });
    settle(&mut app);
    let (shed, drawn, _, seen) = state(&app);
    assert!(shed > 1000 && drawn && seen.start == 0, "{shed} {seen:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

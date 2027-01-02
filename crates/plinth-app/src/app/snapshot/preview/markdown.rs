//! Markdown 预览的测试：各类块的排版、目录、链接和滚动。

use super::*;

#[test]
fn clicking_a_task_box_toggles_it() {
    let (mut app, dir) = live_doc("md-task", "开头\n\n- [ ] 甲\n- [x] 乙\n");
    let boxes = |app: &App| -> Vec<plinth_render::Rect> {
        app.hits
            .markdown_links
            .iter()
            .filter(|(_, hit)| matches!(hit, crate::app::hits::MarkdownHit::Task(_)))
            .map(|(r, _)| *r)
            .collect()
    };
    let caret = app.editor.active().unwrap().selection;
    let first = boxes(&app)[0];
    super::click(&mut app, (first.x + first.w / 2.0, first.y + first.h / 2.0));
    settle(&mut app);
    assert_eq!(doc_text(&app), "开头\n\n- [x] 甲\n- [x] 乙\n");
    // 光标不移动，也不因此进入编辑状态：列表仍按排版显示，勾选框保留。
    assert_eq!(app.editor.active().unwrap().selection, caret);
    let second = boxes(&app)[1];
    super::click(&mut app, (second.x + 2.0, second.y + 2.0));
    settle(&mut app);
    assert_eq!(doc_text(&app), "开头\n\n- [x] 甲\n- [ ] 乙\n");
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), "开头\n\n- [x] 甲\n- [x] 乙\n");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cross_file_heading_in_source_follows_the_buffer_once() {
    for existing in [true, false] {
        let dir = sample_folder("md-heading-source");
        let from = dir.join("from.md");
        let to = dir.join("target.md");
        std::fs::write(&from, "[跳转](target.md#%E7%94%A8%E6%B3%95-1)\n").unwrap();
        let before = format!("# 用法\n\n~~~\n## 用法\n~~~\n\n{}\n", "正文\n".repeat(80));
        let target = format!("{before}## **用法**\n\n结尾\n");
        let disk = if existing { before.as_str() } else { &target };
        std::fs::write(&to, disk).unwrap();
        let mut app = app_with(&from, false);
        app.config.auto_save = Some(plinth_config::AutoSave::Off);
        if existing {
            // 已打开的源码标签，第二个同名标题只在未保存的缓冲区中。
            app.open_path(&to);
            app.set_preview_mode(PreviewMode::Source);
            set_caret(&mut app, &before, true);
            app.run(plinth_editor::Command::Insert(
                target[before.len()..].into(),
            ));
            app.select(0, 0);
            app.open_path(&from);
        } else {
            app.config.markdown_default_view = Some(plinth_config::MarkdownDefaultView::Source);
            App::apply_markdown_default_view(&mut app.editor, &app.config, &app.state);
        }
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        let rect = app.hits.markdown_links[0].0;
        command_click(&mut app, (rect.x + 2.0, rect.y + 2.0));
        settle(&mut app);
        let doc = app.editor.active().unwrap();
        assert!(doc.path.as_ref().unwrap().ends_with("target.md"));
        assert_eq!(doc.preview_mode(), PreviewMode::Source);
        assert_eq!(doc_text(&app), target);
        assert_eq!(std::fs::read_to_string(&to).unwrap(), disk);
        assert_eq!(
            doc.selection,
            plinth_core::Selection::point(before.chars().count())
        );
        assert!(doc.scroll_line > 0.0);
        assert!(app.preview.markdown.pending_anchor.is_none());

        // 自己挪到文首后切回预览，不应再消费上一次的标题跳转。
        app.go_to(0, 0, 0);
        app.switch_editor_mode(PreviewMode::Preview);
        settle(&mut app);
        assert!(app.preview.markdown.anchor_flash.is_none());
        assert_eq!(app.editor.active().unwrap().selection.head, 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn links_to_headings_in_other_files_open_there() {
    let dir = sample_folder("md-other-file");
    let path = dir.join("README.md");
    std::fs::write(&path, "见 [用法](docs/guide.md#用法)。\n").unwrap();
    let mut guide = String::from("# 指南\n\n");
    for i in 0..80 {
        guide.push_str(&format!("第 {i} 段。\n\n"));
    }
    guide.push_str("## 用法\n\n照着做。\n");
    std::fs::create_dir_all(dir.join("docs")).unwrap();
    let target = dir.join("docs/guide.md");
    std::fs::write(&target, &guide).unwrap();
    let mut app = app_with(&path, false);
    paint(&mut app);
    app.set_preview_mode(PreviewMode::Preview);
    settle(&mut app);
    let (rect, _) = app.hits.markdown_links[0].clone();
    command_click(&mut app, (rect.x + 2.0, rect.y + 2.0));
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    assert!(doc.path.as_ref().unwrap().ends_with("docs/guide.md"));
    assert_eq!(doc.preview_mode(), PreviewMode::Preview);
    let top = app.preview.markdown.anchor_top("用法").unwrap();
    assert!(top > 0.0);
    assert!(app.preview.markdown.pending_anchor.is_none());
    let max = app.preview.markdown.height - app.preview.markdown.area.h;
    assert_eq!(app.preview.markdown.scroll(), top.min(max));

    // 已经在目标文档里滚动时，下一帧不能把阅读位置拉回标题。
    app.open_markdown_file(&target, "guide.md#用法");
    assert!(app.preview.markdown.pending_anchor.is_some());
    app.scroll_markdown_to(80.0);
    settle(&mut app);
    assert_eq!(app.preview.markdown.scroll(), 80.0);

    // 刚从编辑中的段落跳到大纲时，也要等重新排版，适用同样的规则。
    app.start_live_editing();
    let line = guide.lines().position(|s| s == "## 用法").unwrap();
    app.jump_to_markdown_heading(line, 0, 0);
    assert!(app.preview.markdown.pending_source_jump.is_some());
    app.scroll_markdown_to(160.0);
    let selected = app.editor.active().unwrap().selection;
    settle(&mut app);
    assert_eq!(app.preview.markdown.scroll(), 160.0);
    assert_eq!(app.editor.active().unwrap().selection, selected);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 块的开头按删除键、块的末尾按向前删除键：隔着空行的两段正文合并为一段；上一块是代码块时
/// 不合并，光标移到代码的末尾。
#[test]
fn deleting_at_a_block_edge_joins_the_neighbouring_block() {
    use winit::keyboard::{Key, NamedKey};
    let text = "甲\n\n乙\n\n```\nc\n```\n\n丙\n";
    let (mut app, dir) = live_doc("md-join-blocks", text);
    put_caret(&mut app, "乙", false);
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    settle(&mut app);
    assert!(
        with_caret(&app).starts_with("甲|乙\n\n```"),
        "{}",
        with_caret(&app)
    );
    app.run(plinth_editor::Command::Undo);
    assert_eq!(doc_text(&app), text);
    put_caret(&mut app, "甲", true);
    assert!(app.markdown_key(&Key::Named(NamedKey::Delete), false));
    settle(&mut app);
    assert!(
        with_caret(&app).starts_with("甲|乙\n\n```"),
        "{}",
        with_caret(&app)
    );
    app.run(plinth_editor::Command::Undo);
    put_caret(&mut app, "丙", false);
    assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "甲\n\n乙\n\n```\nc|\n```\n\n丙\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Tab、⇧Tab 调整列表项的层级时，子项和续行随该项移动。
#[test]
fn tab_moves_a_list_item_with_its_children() {
    use winit::keyboard::{Key, NamedKey};
    let tab = Key::Named(NamedKey::Tab);
    let text = "- 一\n- 二\n  - 子\n\n    续行\n- 三\n";
    let (mut app, dir) = live_doc("md-tab-subtree", text);
    put_caret(&mut app, "二", true);
    assert!(app.markdown_key(&tab, false));
    settle(&mut app);
    assert_eq!(
        with_caret(&app),
        "- 一\n  - 二|\n    - 子\n\n      续行\n- 三\n"
    );
    app.pointer.modifiers = winit::keyboard::ModifiersState::SHIFT;
    assert!(app.markdown_key(&tab, false));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    settle(&mut app);
    assert_eq!(with_caret(&app), text.replace("二", "二|"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// 代码块的新建与删除：输入第三个反引号即补上闭围栏；回车进入代码块；空的代码块按一次删除键
/// 整块删除；有内容时在开围栏上删除只移除两行围栏；⌘↩ 在代码块之后另起一段。
#[test]
fn code_blocks_are_created_and_removed_as_a_whole() {
    use winit::keyboard::{Key, NamedKey};
    let tick = Key::Character("`".into());
    let back = Key::Named(NamedKey::Backspace);
    let (mut app, dir) = live_doc("md-code-whole", "前文\n\n\n\n后文\n");
    let doc = app.editor.active_mut().unwrap();
    doc.selection = plinth_core::Selection::point(4);
    settle(&mut app);
    assert!(app.markdown_key(&tick, false));
    assert!(app.markdown_key(&tick, false));
    paint(&mut app);
    app.preview.markdown.cost = Some(std::time::Duration::MAX);
    assert!(app.markdown_key(&tick, false));
    paint(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n```|\n```\n\n后文\n");
    // 后文没有成为代码。
    let shown = app.preview.markdown.full_text().unwrap();
    assert!(
        shown.ends_with("后文\n") || shown.ends_with("后文"),
        "{shown}"
    );
    assert!(!app.markdown_key(&Key::Named(NamedKey::Enter), false));
    app.run(plinth_editor::Command::Newline);
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n```\n|\n```\n\n后文\n");
    // 有内容：在内容开头按删除键不删除；⌘↩ 到代码块之后。
    app.run(plinth_editor::Command::Insert("x".into()));
    app.run(plinth_editor::Command::MoveLeft {
        word: false,
        extend: false,
    });
    settle(&mut app);
    assert!(app.markdown_key(&back, false));
    assert_eq!(with_caret(&app), "前文\n\n```\n|x\n```\n\n后文\n");
    app.pointer.modifiers = command_modifiers();
    assert!(app.markdown_key(&Key::Named(NamedKey::Enter), true));
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n```\nx\n```\n\n|\n\n后文\n");
    app.run(plinth_editor::Command::Undo);
    // 在开围栏上删除：移除两行围栏，保留内容。
    put_caret(&mut app, "```", true);
    assert!(app.markdown_key(&back, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n|x\n\n后文\n");
    app.run(plinth_editor::Command::Undo);
    // 空的代码块：按一次删除键整块删除。
    put_caret(&mut app, "x\n", false);
    app.run(plinth_editor::Command::Delete { word: false });
    settle(&mut app);
    assert!(app.markdown_key(&back, false));
    settle(&mut app);
    assert_eq!(with_caret(&app), "前文\n\n|\n\n后文\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn leaving_code_accepts_a_closer_at_least_as_long_as_its_fence() {
    use plinth_editor::Command;
    use winit::keyboard::{Key, NamedKey};
    for (name, source, expected) in [
        (
            "long-backticks",
            "````md\n```\n内容\n````",
            "````md\n```\n内容\n````\n\n下文",
        ),
        (
            "longer-tildes-crlf",
            "~~~text\r\n内容\r\n~~~~~",
            "~~~text\r\n内容\r\n~~~~~\r\n\r\n下文",
        ),
        (
            "quoted",
            "> ````text\n> 内容\n> `````",
            "> ````text\n> 内容\n> `````\n\n下文",
        ),
    ] {
        let (mut app, dir) = live_doc(&format!("md-fence-leave-{name}"), source);
        put_caret(&mut app, "内容", true);
        assert!(
            app.markdown_key(&Key::Named(NamedKey::Enter), true),
            "{name}"
        );
        app.run(Command::Insert("下文".into()));
        settle(&mut app);
        assert_eq!(doc_text(&app), expected);
        use plinth_preview::markdown::Block;
        let parsed = app.preview.markdown.session.parsed.as_ref().unwrap();
        assert!(matches!(parsed.blocks.last(), Some(Block::Paragraph(_))));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_false_closing_fence_cannot_be_used_to_leave_open_code() {
    use winit::keyboard::{Key, NamedKey};
    for (name, source) in [
        ("too-short", "````md\n内容\n```"),
        ("trailing-text", "```text\n内容\n```>"),
    ] {
        let (mut app, dir) = live_doc(&format!("md-open-fence-{name}"), source);
        put_caret(&mut app, "内容", true);
        assert!(
            !app.markdown_key(&Key::Named(NamedKey::Enter), true),
            "{name}"
        );
        app.run(plinth_editor::Command::DocEnd { extend: false });
        settle(&mut app);
        assert!(app.markdown_key(&Key::Named(NamedKey::ArrowDown), false));
        assert_eq!(doc_text(&app), source, "{name}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_fence_with_a_literal_quote_marker_is_not_empty() {
    use winit::keyboard::{Key, NamedKey};
    for (name, source) in [
        ("standalone", "```\n>\n```"),
        ("quoted", "> ```\n> >\n> ```"),
    ] {
        let (mut app, dir) = live_doc(&format!("md-fence-literal-greater-{name}"), source);
        app.run(plinth_editor::Command::DocEnd { extend: false });
        settle(&mut app);
        assert!(app.markdown_key(&Key::Named(NamedKey::Backspace), false));
        assert_eq!(doc_text(&app), source);
        assert!(with_caret(&app).contains(">|\n"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

const THEME_SAMPLE: &str = include_str!("../../../../testdata/theme-reading.md");

fn theme_reading_workspace(folder: &str) -> App {
    let sample = THEME_SAMPLE;
    let root = sample_folder(folder).join("主题试读");
    for name in ["参考资料", "样稿"] {
        std::fs::create_dir_all(root.join(name)).unwrap();
    }
    let path = root.join("外观检验样稿.md");
    std::fs::write(&path, sample).unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_animations = Some(false);
    app.config.ui_hide_markdown_extension = Some(false);
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(900.0, 1048.0, SCALE, app.palette.frame_bg, None, None)
            .unwrap(),
    );
    app.apply_theme(ThemeChoice::Light);
    app.open_path(&root);
    app.open_path(&path);
    app.set_preview_mode(PreviewMode::Preview);
    app.panels.sidebar.width = 250.0;
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.relayout();
    settle(&mut app);
    app
}

#[test]
fn document_tab_and_nested_close_show_two_distinct_hover_states() {
    let mut app = theme_reading_workspace("tab-state-colors");
    let path = app
        .editor
        .active()
        .unwrap()
        .path
        .as_ref()
        .unwrap()
        .with_file_name("校对清单.md");
    std::fs::write(&path, "# 校对清单\n\n- [ ] 文字\n- [ ] 图片\n").unwrap();
    app.open_file_with(&path, crate::app::workspace::OpenTabOptions::NEW_TAB);
    app.pointer.cursor_inside = true;
    let sample = |app: &App, x: f32, y: f32| {
        let renderer = app.frame.renderer.as_ref().unwrap();
        let img = renderer.image().unwrap();
        let scale = renderer.scale_factor();
        img.pixels[(y * scale) as usize * img.width as usize + (x * scale) as usize]
    };
    for (id, choice) in [
        ("github", ThemeChoice::Light),
        ("pastel", ThemeChoice::Light),
        ("ignorance", ThemeChoice::Dark),
    ] {
        app.config.light_theme = Some(format!("plinth.{id}"));
        app.config.dark_theme = app.config.light_theme.clone();
        app.apply_theme(choice);
        settle(&mut app);
        app.on_mouse_move(550.0, 360.0);
        paint(&mut app);
        let hit = app
            .hits
            .tabs
            .iter()
            .find(|h| Some(h.index) != app.editor.active)
            .unwrap();
        let (tab, close) = (hit.tab, hit.close);
        let (x, y) = (close.x + 2.0, close.y + close.h / 2.0);
        let idle = sample(&app, x, y);
        app.on_mouse_move(tab.x + 16.0, y);
        paint(&mut app);
        let hover = sample(&app, x, y);
        assert_ne!(idle, hover, "{id} tab");
        app.on_mouse_move(close.x + close.w / 2.0, y);
        shoot(&mut app, &format!("{id}-close-hover"));
        assert_ne!(hover, sample(&app, x, y), "{id} close button");
    }
}

#[test]
fn random_theme_preview_keeps_geometry_and_document_in_both_modes() {
    let mut app = theme_reading_workspace("mixer-catalog");
    let initial = app.theme.active.meta.id.clone();
    for (seed, name) in [
        (4_u64, "book"),
        (1, "manual"),
        (0, "field"),
        (3, "wash"),
        (2, "desk"),
        (9, "journal"),
    ] {
        app.settings.theme_mixer.seed = seed.wrapping_sub(0x9E37_79B9_7F4A_7C15);
        app.shuffle_theme_mix();
        let recipe = app.settings.theme_mixer.recipe.as_ref().unwrap();
        assert_eq!(recipe.seed, seed);
        if let Some(dir) = std::env::var_os("PLINTH_SNAPSHOT_DIR").filter(|v| !v.is_empty()) {
            // 每张样张都有可复现的主题包，包含本次实际匹配到的本地字族。
            let id = format!("custom.mix-{name}");
            let folder = PathBuf::from(dir).join(&id);
            std::fs::create_dir_all(&folder).unwrap();
            let source = recipe.to_toml(&id, &recipe.summary(true).title);
            std::fs::write(folder.join("theme.toml"), source).unwrap();
        }
        assert_eq!(
            app.theme_dropdown_label(false),
            app.theme_dropdown_label(true)
        );
        let mut geometry = None;
        for (choice, mode) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            app.set_theme_choice(choice);
            settle(&mut app);
            assert_eq!(app.theme.active.meta.id, "custom.preview");
            assert_eq!(app.palette.dark, mode == "dark");
            assert_eq!(doc_text(&app), THEME_SAMPLE);
            let current = (
                app.layout.card,
                app.layout.tree,
                app.preview.markdown.height,
            );
            assert_eq!(geometry.get_or_insert(current), &current);
            shoot(&mut app, &format!("mix-{name}-{mode}"));
        }
    }
    app.reset_theme_mix();
    assert_eq!(app.theme.active.meta.id, initial);
}

#[test]
fn adaptive_catalog_renders_both_modes_without_changing_the_document() {
    use crate::app::workspace::notebook::SidebarTarget;

    let mut app = theme_reading_workspace("adaptive-catalog");
    let selection = app.editor.active().unwrap().selection;
    for theme in plinth_theme::builtin_themes() {
        app.config.light_theme = Some(theme.meta.id.clone());
        app.config.dark_theme = app.config.light_theme.clone();
        for (choice, mode) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            app.apply_theme(choice);
            settle(&mut app);
            assert_eq!(app.theme.active.meta.id, theme.meta.id);
            assert_eq!(app.palette.dark, mode == "dark");
            let name = theme.meta.id.trim_start_matches("plinth.");
            shoot(&mut app, &format!("{name}-{mode}"));
            let nav = &app.panels.sidebar.navigation;
            assert_eq!(nav.search.y, nav.folder_menu.y);
            assert_eq!(nav.search.y, nav.tree_menu.y);
            assert!(nav.search.x >= nav.folder_menu.right());
            assert!(nav.search.right() <= nav.tree_menu.x);
            for (button, target) in [
                (nav.folder_menu, SidebarTarget::FolderMenu),
                (nav.search, SidebarTarget::Search),
                (nav.tree_menu, SidebarTarget::TreeMenu),
            ] {
                assert_eq!(
                    app.notebook_sidebar_at(button.x + button.w / 2.0, button.y + button.h / 2.0),
                    Some(target),
                    "{name}-{mode}"
                );
            }
            if name == "ignorance" {
                let (card, radius) = app.sidebar_card().unwrap();
                assert_eq!(card, app.layout.sidebar.inset(8.0, 8.0));
                assert_eq!(radius, 14.0);
                assert_eq!(app.layout.tree.x, card.x);
                assert_eq!(app.layout.tree.right(), card.right());
            } else {
                assert!(app.sidebar_card().is_none());
            }
            assert!(app.preview.markdown.height > 0.0);
            assert_eq!(app.editor.active().unwrap().selection, selection);
            assert_eq!(doc_text(&app), THEME_SAMPLE);
        }
        if theme.meta.id == "plinth.ignorance" {
            app.select_theme_option(plinth_theme::ThemeOption::Colorway, 2, app.theme.rev);
            assert_eq!(app.config.theme_colorways["plinth.ignorance"], "book");
            for (choice, mode) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
                app.apply_theme(choice);
                settle(&mut app);
                shoot(&mut app, &format!("ignorance-book-{mode}"));
            }
        }
    }
    app.open_theme_picker();
    let rows = app.overlays.picker.theme_rows();
    assert_eq!(
        rows.iter()
            .filter_map(|row| row.builtin_index.map(|i| (i, row.id.as_str())))
            .collect::<Vec<_>>(),
        plinth_theme::builtin_themes()
            .iter()
            .map(|theme| theme.meta.id.as_str())
            .enumerate()
            .collect::<Vec<_>>()
    );
}

#[test]
fn pastel_workspace_surfaces_follow_the_theme_without_altering_text_or_selection() {
    use plinth_theme::ThemeOption::Colorway;
    let sample = THEME_SAMPLE;
    let mut app = theme_reading_workspace("pastel-workspace");
    app.config.light_theme = Some("plinth.pastel".into());
    app.config.dark_theme = app.config.light_theme.clone();
    app.apply_theme(ThemeChoice::Light);
    settle(&mut app);
    let selection = app.editor.active().unwrap().selection;
    let initial_height = app.preview.markdown.height;
    let card = app.layout.card;
    shoot(&mut app, "pastel-lavender");
    assert_eq!(app.tree_row_height(), 34.0);
    app.config.ui_sidebar_density = Some(plinth_config::UiDensity::Compact);
    assert_eq!(app.tree_row_height(), 23.0);
    app.config.ui_sidebar_density = None;
    assert_eq!(card.x, app.layout.sidebar.right() + 8.0);
    assert_eq!(card.y, 8.0);
    assert_eq!(card.right(), 892.0);
    assert_eq!(card.bottom(), 1040.0);
    assert_eq!(app.layout.card_radius, 8.0);
    assert!(app.layout.editor.x >= card.x && app.layout.editor.right() <= card.right());
    for (index, name) in [(1, "mint"), (2, "sky"), (3, "rose")] {
        app.select_theme_option(Colorway, index, app.theme.rev);
        settle(&mut app);
        assert_eq!(app.layout.card, card);
        assert_eq!(app.preview.markdown.height, initial_height);
        shoot(&mut app, &format!("pastel-{name}"));
    }
    app.apply_theme(ThemeChoice::Dark);
    settle(&mut app);
    shoot(&mut app, "pastel-rose-dark");
    app.select_theme_option(Colorway, 0, app.theme.rev);
    settle(&mut app);
    shoot(&mut app, "pastel-lavender-dark");
    app.set_sidebar(false);
    app.panels.sidebar.motion = None;
    app.relayout();
    settle(&mut app);
    assert_eq!(app.layout.card, app.layout.window);
    assert_eq!(app.editor.active().unwrap().selection, selection);
    assert_eq!(doc_text(&app), sample);
}

#[test]
fn successive_notches_keep_elapsed_motion_between_frames() {
    use std::time::Duration;
    let ms = Duration::from_millis;
    let first = |at| Clock::stopped(ms(125), ms(at));
    let (mut app, dir) = live_doc("md-wheel-interval", &"一段正文\n\n".repeat(160));
    let area = app.preview.markdown.area;
    app.pointer.mouse = (area.x + area.w / 2., area.y + area.h / 2.);
    assert!(app.preview.markdown.max_scroll() > 320.);
    // 上一帧、第二格到达时间、第二格方向与距离、到达时与停止时的位移。
    for (last_frame, arrival, delta, expected, end) in [
        (0, 25, -100., 48.8, 200.),
        (17, 25, -100., 48.8, 200.),
        (25, 25, -100., 48.8, 200.),
        (0, 25, 100., 48.8, 0.),
        (0, 125, -100., 100., 200.),
    ] {
        app.preview.markdown.set_scroll(120.);
        app.start_wheel_glide((0., -100.), first(last_frame));
        app.advance_wheel_glide();
        app.scroll.wheel.glide.as_mut().unwrap().clock = first(arrival);
        app.start_wheel_glide((0., delta), Clock::stopped(ms(50), ms(0)));
        app.advance_wheel_glide();
        let offset = app.preview.markdown.scroll();
        assert!(
            (offset - 120. - expected).abs() < 0.01,
            "last_frame={last_frame}, arrival={arrival}, scroll={offset}"
        );
        app.scroll.wheel.glide.as_mut().unwrap().clock = Clock::stopped(ms(50), ms(50));
        app.advance_wheel_glide();
        assert!((app.preview.markdown.scroll() - 120. - end).abs() < 0.01);
        assert!(app.scroll.wheel.glide.is_none());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reversing_a_notch_only_carries_motion_that_fits_in_the_document() {
    use std::time::Duration;
    let ms = Duration::from_millis;
    let (mut app, dir) = live_doc("md-wheel-edge", &"一段正文\n\n".repeat(160));
    let area = app.preview.markdown.area;
    app.pointer.mouse = (area.x + area.w / 2., area.y + area.h / 2.);
    let bottom = app.preview.markdown.max_scroll();
    assert!(bottom > 320.);
    // 向边界滚一格，25 ms 时反向一格。余下的动画不能滚出文档。
    for (edge, sign) in [(0., 1.), (bottom, -1.)] {
        for gap in [10., 0., 65., 120.] {
            app.preview.markdown.set_scroll(edge + sign * gap);
            app.start_wheel_glide((0., sign * 100.), Clock::stopped(ms(125), ms(25)));
            app.start_wheel_glide((0., -sign * 100.), Clock::stopped(ms(50), ms(50)));
            app.advance_wheel_glide();
            let offset = (app.preview.markdown.scroll() - edge) * sign;
            assert!(
                (offset - gap.max(100.)).abs() < 0.01,
                "edge={edge}, gap={gap}, offset={offset}"
            );
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wheel_motion_cannot_follow_another_markdown_tab() {
    use std::time::Duration;
    let ms = Duration::from_millis;
    let content = "一段正文\n\n".repeat(160);
    let (mut app, dir) = live_doc("md-wheel-owner", &content);
    let other = dir.join("SECOND.md");
    std::fs::write(&other, content).unwrap();
    for (next, paint_first) in [(other, false), (dir.join("LIVE.md"), true)] {
        let area = app.preview.markdown.area;
        app.pointer.mouse = (area.x + area.w / 2., area.y + area.h / 2.);
        app.start_wheel_glide((0., -100.), Clock::stopped(ms(125), ms(0)));
        let first = app.editor.active().unwrap().id;
        app.open_path(&next);
        app.set_preview_mode(PreviewMode::Preview);
        settle(&mut app);
        assert_ne!(app.editor.active().unwrap().id, first);
        assert!(app.preview.markdown.max_scroll() > 200.);
        assert_eq!(app.preview.markdown.scroll(), 0.);
        if let Some(glide) = &mut app.scroll.wheel.glide {
            glide.clock = Clock::stopped(ms(125), ms(125));
        }
        if paint_first {
            app.advance_wheel_glide();
            assert_eq!(app.preview.markdown.scroll(), 0.);
        }
        app.start_wheel_glide((0., -30.), Clock::stopped(ms(50), ms(50)));
        app.advance_wheel_glide();
        assert!(
            (app.preview.markdown.scroll() - 30.).abs() < 0.01,
            "scroll={}",
            app.preview.markdown.scroll()
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn edge_pull_never_changes_the_saved_reading_position() {
    use crate::app::ScrollTarget;
    use winit::event::{MouseScrollDelta, TouchPhase};
    let (mut app, dir) = live_doc("rubber-band", &"标题与正文\n\n".repeat(160));
    let area = app.preview.markdown.area;
    let (x, y) = super::point_of(&app, 1);
    assert!(app.preview.markdown.max_scroll() > 0.0);
    app.pointer.mouse = (area.x + area.w * 0.5, area.y + area.h * 0.5);
    let pixel = |dy| MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, dy));
    app.config.ui_animations = Some(true);
    app.on_wheel_event(pixel(160.0), TouchPhase::Started);
    assert_eq!(app.edge_offset(ScrollTarget::Markdown), 0.0);
    app.config
        .ui_motion
        .set(plinth_config::Motion::ScrollBounce, Some(true));
    app.on_wheel_event(pixel(160.0), TouchPhase::Started);
    assert!(app.edge_offset(ScrollTarget::Markdown) > 0.0);
    assert_eq!(app.edge_offset(ScrollTarget::Tree), 0.0);
    paint(&mut app);
    assert_eq!(app.preview.markdown.scroll(), 0.0);
    let moved = y + app.edge_offset(ScrollTarget::Markdown);
    assert_eq!(
        app.preview.markdown.offset_at(x, moved),
        Some(plinth_richtext::VisualOffset(1))
    );
    app.on_wheel_event(pixel(-280.0), TouchPhase::Moved);
    assert!(app.preview.markdown.scroll() > 0.0);
    // 新输入已经改变逻辑位置，下一帧提交前仍应命中屏幕上看到的字。
    assert_eq!(
        app.preview.markdown.offset_at(x, moved),
        Some(plinth_richtext::VisualOffset(1))
    );
    paint(&mut app);
    assert_ne!(
        app.preview.markdown.offset_at(x, moved),
        Some(plinth_richtext::VisualOffset(1))
    );
    assert_eq!(app.edge_offset(ScrollTarget::Markdown), 0.0);
    app.config.ui_animations = Some(false);
    app.on_wheel_event(pixel(500.0), TouchPhase::Started);
    assert_eq!(app.preview.markdown.scroll(), 0.0);
    assert_eq!(app.edge_offset(ScrollTarget::Markdown), 0.0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn markdown_drag_released_before_paint_reaches_the_scrolled_edge() {
    let (mut app, dir) = live_doc("drag-scroll-edge", &"abcdefghijk\n\n".repeat(100));
    let (x, y) = super::point_of(&app, 1);
    let bottom = app.preview.markdown.area.bottom();
    let before = app.preview.markdown.source_at(x, bottom - 1.0).unwrap();
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    app.pointer.drag_scrolled_at = Some(Instant::now() - Duration::from_millis(100));
    app.on_mouse_move(x, bottom + 500.0);
    app.on_mouse_up(MouseButton::Left);
    let selected = app.markdown_caret_source().unwrap();
    paint_once(&mut app);
    let after = app.preview.markdown.source_at(x, bottom - 1.0).unwrap();
    assert!(after > before);
    assert_eq!(selected, after);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sidebar_thumb_drag_and_elastic_rows_keep_distinct_hit_targets() {
    use crate::layout::{Scrollbar, scrollbar_thumb};
    use winit::event::TouchPhase;
    let root = sample_folder("sidebar-scroll").join("沿岸观察");
    std::fs::create_dir_all(&root).unwrap();
    let names = [
        "候鸟观察",
        "冬季的海岛",
        "沿岸航迹",
        "旧港测绘",
        "海风与潮汐",
        "芦苇与水杉",
        "灯塔修缮",
        "观鸟路线",
    ];
    for i in 0..80 {
        let name = names[i % names.len()];
        std::fs::write(
            root.join(format!("{i:02}  {name}.md")),
            format!("# {name}\n"),
        )
        .unwrap();
    }
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_animations = Some(false);
    app.apply_theme(ThemeChoice::Light);
    app.open_path(&root);
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    app.pointer.cursor_inside = true;
    settle(&mut app);
    let tree = app.layout.tree;
    let x = tree.x + tree.w * 0.45;
    let pixel = |dy| MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, dy));
    app.on_mouse_move(x, tree.y + 100.0);
    app.on_wheel_event(pixel(-480.0), TouchPhase::Started);
    let row = app.tree_row_at(tree.y + 100.0).unwrap();
    assert_eq!(
        app.pointer.hover,
        Hover::Sidebar(SidebarHover::TreeRow(row))
    );
    app.cursor_left();
    app.on_wheel_event(pixel(-20.0), TouchPhase::Moved);
    assert_eq!(app.pointer.hover, Hover::None);
    app.on_mouse_move(x, tree.y + 100.0);
    shoot(&mut app, "tree-scroll");
    let scroll = app.panels.tree.scroll;
    assert!(scroll > 0.0);
    let content = app.tree_content_height(app.editor.workspace.as_ref().unwrap().rows().len());
    let thumb = scrollbar_thumb(tree, scroll, content).unwrap();
    let mid = thumb.y + thumb.h / 2.0;
    app.on_mouse_move(tree.right() - 5.0, mid);
    shoot(&mut app, "tree-hover");
    assert_eq!(
        app.pointer.hover,
        Hover::Editor(EditorHover::Scrollbar(Scrollbar::Tree))
    );
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, mid + 50.0);
    assert!(app.panels.tree.scroll > scroll);
    assert!(matches!(
        app.pointer.drag,
        Drag::Editor(EditorDrag::Scrollbar {
            bar: Scrollbar::Tree,
            ..
        })
    ));
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(
        app.hover_at(app.layout.splitter.x + 1.0, mid),
        Hover::Editor(EditorHover::Splitter)
    );
    app.config.ui_animations = Some(true);
    app.config
        .ui_motion
        .set(plinth_config::Motion::ScrollBounce, Some(true));
    app.on_wheel_event(pixel(3000.0), TouchPhase::Started);
    shoot(&mut app, "tree-pull");
    let offset = app.edge_offset(ScrollTarget::Tree);
    assert!(offset > app.tree_row_height());
    assert_eq!(app.panels.tree.scroll, 0.0);
    assert_eq!(app.tree_row_at(tree.y + offset * 0.5), None);
    let y = tree.y + offset + app.tree_row_height() * 0.5;
    assert_eq!(app.tree_row_at(y), Some(0));
    // 两种视图共用侧栏，但不能继承对方的越界位置。
    use crate::app::workspace::SidebarFileMode;
    app.panels.sidebar.file_mode = SidebarFileMode::FlatList;
    app.sync_flat_notes();
    assert_eq!(app.flat_row_at(tree.y + 1.0), Some(0));
    app.panels.sidebar.file_mode = SidebarFileMode::Tree;
    let first = app.editor.workspace.as_ref().unwrap().rows()[0]
        .path
        .clone();
    click(&mut app, (x, y));
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&first));
    assert_eq!(app.edge_offset(ScrollTarget::Tree), 0.0);
}

#[test]
fn live_markdown_reserves_bottom_whitespace_when_nearly_filling_page() {
    // 极短文档：即使加上底部留白区也不足一屏，不出现滚动空间。
    let (short_app, short_dir) = live_doc("overscroll-short", "只有一行\n");
    assert_eq!(short_app.preview.markdown.max_scroll(), 0.0);
    let _ = std::fs::remove_dir_all(&short_dir);

    // 逐步增加段落直到原始内容落在 60%~100% 屏高区间。
    let make_body = |n: usize| {
        (0..n)
            .map(|i| format!("第 {i} 行内容\n\n"))
            .collect::<String>()
    };
    let (mut app, dir) = live_doc("overscroll-near-full", &make_body(1));
    let area_h = app.preview.markdown.area.h;
    let overscroll = area_h * crate::layout::OVERSCROLL;
    let mut found = None;
    for n in 2..80 {
        let doc = app.editor.active_mut().unwrap();
        let end = doc.text().end_pos();
        doc.selection = plinth_core::Selection::new(0, end);
        app.run(Command::Insert(make_body(n)));
        settle(&mut app);
        let raw_h = app.preview.markdown.height - overscroll;
        if raw_h > area_h * 0.7 && raw_h < area_h * 0.98 {
            found = Some(raw_h);
            break;
        }
    }
    let raw_h = found.expect("should reach nearly-full single page");
    let max_live = app.preview.markdown.max_scroll();
    assert!(max_live > 0.0, "raw_h={raw_h}, area_h={area_h}");
    assert!((max_live - (raw_h + overscroll - area_h)).abs() < 1.0);
    app.scroll_markdown_to(max_live);
    assert!((app.preview.markdown.scroll() - max_live).abs() < 0.5);

    // 只读分栏预览不追加留白区。
    app.set_preview_mode(PreviewMode::Split);
    settle(&mut app);
    assert!(!app.markdown_live());
    assert_eq!(app.preview.markdown.max_scroll(), 0.0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn standalone_mermaid_is_laid_out_from_the_file() {
    let (mut app, dir) = super::writing::source_doc("mermaid-alone", "");
    let path = dir.join("chart.mmd");
    std::fs::write(&path, "flowchart LR\n A-->B\n").unwrap();
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&path);
    settle(&mut app);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.preview_kind(),
        Some(plinth_editor::PreviewKind::Mermaid)
    );
    assert_eq!(doc.preview_mode(), PreviewMode::Preview);
    paint(&mut app);
    let (_, _, view) = app.preview.markdown.standalone_diagram.as_ref().unwrap();
    assert!(matches!(
        view.content,
        crate::app::preview::markdown::ViewerContent::Mermaid { laid: Some(_), .. }
    ));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn polish_heading_navigation_marks_the_destination() {
    let source = format!(
        "[Go](#target)\n\n{}## Target\n\n{}",
        "before\n\n".repeat(42),
        "after\n\n".repeat(32)
    );
    let (mut app, dir) = live_doc("anchor-feedback", &source);
    app.config.ui_animations = Some(true);
    let (rect, _) = app.hits.markdown_links[0].clone();
    assert!(app.preview.markdown.anchor_flash.is_none());
    command_click(&mut app, (rect.x + 2., rect.y + 2.));
    let expected = app.preview.markdown.anchor_box("target").unwrap();
    assert_eq!(
        app.preview.markdown.anchor_flash.map(|(bounds, _)| bounds),
        Some(expected)
    );
    assert_eq!(doc_text(&app), source);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn polish_anchor_edit_does_not_flash_and_direct_open_expires() {
    use crate::app::animation::{Clock, TOC_FLASH};
    let source = format!(
        "Start\n\n[Go](#target)\n\n{}## Target\n\n{}",
        "before\n\n".repeat(35),
        "after\n\n".repeat(25)
    );
    for direct in [false, true] {
        let (mut app, dir) = live_editing_doc("heading-link-mode", &source, "Start", |app| {
            app.config.ui_animations = Some(false);
            app.config.markdown_link_click =
                direct.then_some(plinth_config::LinkClickBehavior::Open);
        });
        let (rect, _) = app.hits.markdown_links[0].clone();
        super::click(&mut app, (rect.x + 2., rect.y + 2.));
        assert_eq!(app.preview.markdown.anchor_flash.is_some(), direct);
        if let Some((bounds, clock)) = &mut app.preview.markdown.anchor_flash {
            let top = bounds.0;
            *clock = Clock::stopped(TOC_FLASH, TOC_FLASH);
            app.preview.markdown.settle_animations();
            assert!(app.preview.markdown.anchor_flash.is_none());
            assert!((app.preview.markdown.scroll() - top).abs() < 1.);
        }
        assert_eq!(doc_text(&app), source);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn escape_collapses_fenced_code_block_without_vertical_shift_or_blank_lines() {
    use plinth_editor::Command;
    use plinth_typeset::Item;
    use winit::keyboard::{Key, NamedKey};

    fn text_baseline(app: &App, needle: &str) -> Option<f32> {
        let laid = app.preview.markdown.session.layout.as_ref()?;
        for (_, y, block) in laid.iter_blocks() {
            for item in block.items() {
                if let Item::Text { text, baseline, .. } = item
                    && text.contains(needle)
                {
                    return Some(y + *baseline);
                }
            }
        }
        None
    }

    let source = "```rust\nlet page_width = 720;\nprintln!(\"{page_width}\");\n```\n\n## 段落间距\n\n正文。\n";
    let (mut app, dir) = live_editing_doc("code-esc-collapse", source, "page_width", |_| {});
    settle(&mut app);

    // Edit and undo inside the code block; fences remain visible while focused.
    app.run(Command::Insert("0".into()));
    app.run(Command::Undo);
    settle(&mut app);
    assert!(app.live_editing());
    assert!(
        app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("```rust")
    );
    let let_y_before = text_baseline(&app, "let").expect("let line baseline");
    let heading_y_before = text_baseline(&app, "段落间距").expect("heading baseline");

    // Layered Esc: selection clears first while keeping fences open.
    let sel_start = source.find("page_width").unwrap();
    let sel_end = sel_start + "page_width".len();
    {
        let doc = app.editor.active_mut().unwrap();
        let rope = doc.text().rope().unwrap();
        doc.selection =
            plinth_core::Selection::new(rope.byte_to_char(sel_start), rope.byte_to_char(sel_end));
    }
    assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
    settle(&mut app);
    assert!(app.editor.active().unwrap().selection.is_empty());
    assert!(app.live_editing());
    assert!(
        app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("```rust")
    );

    // Active IME preedit consumes Esc without collapsing fences.
    app.ime.preedit = "dai".into();
    assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
    app.ime.preedit.clear();
    assert!(app.live_editing());

    // Plain Esc collapses the fences back to reading style with 0 pt vertical shift.
    assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
    settle(&mut app);
    assert!(!app.live_editing());
    assert!(
        !app.preview
            .markdown
            .full_text()
            .unwrap()
            .contains("```rust")
    );
    let let_y_after = text_baseline(&app, "let").expect("let line baseline after Esc");
    let heading_y_after = text_baseline(&app, "段落间距").expect("heading baseline after Esc");
    assert!(
        (let_y_after - let_y_before).abs() < 0.01,
        "let shifted: {let_y_before} -> {let_y_after}"
    );
    assert!(
        (heading_y_after - heading_y_before).abs() < 0.01,
        "heading shifted: {heading_y_before} -> {heading_y_after}"
    );
    assert_eq!(doc_text(&app), source);

    // Subsequent typing edits inside the code block at the preserved caret position.
    app.insert_typed_text("X".into());
    settle(&mut app);
    assert!(doc_text(&app).contains("let page_widthX = 720;"));
    assert!(doc_text(&app).contains("## 段落间距\n\n正文。\n"));
    app.run(Command::Undo);
    settle(&mut app);
    assert_eq!(doc_text(&app), source);

    // Caret on opening or closing fence collapses and lands safely inside the code body.
    for fence_target in ["```rust", "```"] {
        let byte = if fence_target == "```" {
            source.rfind("```").unwrap()
        } else {
            source.find("```rust").unwrap()
        };
        let pos = app
            .editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .byte_to_char(byte);
        app.editor.active_mut().unwrap().selection = plinth_core::Selection::point(pos);
        app.start_live_editing();
        settle(&mut app);
        assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
        settle(&mut app);
        assert!(!app.live_editing());
        app.insert_typed_text("Y".into());
        settle(&mut app);
        let text = doc_text(&app);
        assert!(
            text.starts_with("```rust\n"),
            "opening fence mutated: {text}"
        );
        assert!(
            text.contains("\n```\n\n## 段落间距"),
            "closing fence mutated: {text}"
        );
        app.run(Command::Undo);
        settle(&mut app);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn escape_closes_suggest_before_collapsing_fenced_code_block() {
    use winit::keyboard::{Key, NamedKey};

    let source = "```rust\nlet x = 1;\n```\n";
    let (mut app, dir) = live_editing_doc("code-esc-suggest", source, "let x", |_| {});
    settle(&mut app);
    assert!(app.live_editing());

    // Open the real completion/suggest popup inside the code block.
    app.open_code_language_picker(0, plinth_render::Rect::new(20.0, 20.0, 40.0, 18.0));
    paint(&mut app);
    assert!(app.preview.markdown.suggest.at.is_some());
    assert!(app.suggest_key(&Key::Named(NamedKey::Escape)));
    assert!(app.preview.markdown.suggest.at.is_none());
    assert!(app.live_editing(), "first Esc should only close suggest");

    // Second Esc collapses the fenced code block.
    assert!(app.markdown_key(&Key::Named(NamedKey::Escape), false));
    settle(&mut app);
    assert!(!app.live_editing());
    let _ = std::fs::remove_dir_all(&dir);
}

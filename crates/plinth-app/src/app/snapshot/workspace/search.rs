//! 侧栏全局搜索面板与查找条行筛选的测试：搜索与结果行、单个与全部替换、「只显示匹配的
//! 行」、结果菜单、滚动条，以及悬停与按下的目标一致。

use super::*;
use crate::keymap::Action;

#[test]
fn regex_search_seed_matches_selected_text_literally() {
    let path = sample_folder("regex-search-seed").join("sample.txt");
    std::fs::write(&path, "[ab] a b").unwrap();
    let mut app = app_with(&path, false);
    let selected = plinth_core::Selection::new(0, 4);
    app.editor.active_mut().unwrap().selection = selected;
    app.bars.search.toggle_regex();
    app.open_search(false);
    assert_eq!(app.bars.find.input.text(), r"\[ab\]");
    assert_eq!(app.bars.search.status().matches, 1);

    app.bars.find.input.select_all();
    app.edit_field(|field| field.insert("[ab]"));
    assert_eq!(app.bars.search.status().matches, 4);

    app.close_search();
    app.bars.search.clear_query();
    app.editor.active_mut().unwrap().selection = selected;
    app.find_again(false);
    assert_eq!(app.bars.search.status().query, r"\[ab\]");

    app.editor.active_mut().unwrap().selection = selected;
    app.open_global_search(false);
    assert_eq!(app.panels.global.query.text(), "[ab]");
    app.panels.global.regex = true;
    app.open_global_search(true);
    assert_eq!(app.panels.global.query.text(), r"\[ab\]");
}

#[test]
fn grabbing_a_variable_height_search_thumb_keeps_the_visible_result_still() {
    use crate::layout::{Scrollbar, scrollbar_thumb};
    let mut app = blank_app(false);
    app.config.ui_animations = Some(false);
    app.panels.sidebar.legacy_chrome = false;
    app.set_sidebar(true);
    app.set_sidebar_view(SidebarView::Search);
    app.relayout();
    let panel = &mut app.panels.global;
    panel.notebook_cards = true;
    panel.engine.results = (0..60)
        .map(|i| {
            let relative = if i % 2 == 0 {
                format!("notes/{i}.md")
            } else {
                format!("{i}.md")
            };
            plinth_editor::FileResult {
                source: plinth_editor::SearchVersion::Unversioned,
                path: relative.clone().into(),
                relative,
                matches: vec![],
                open_document: None,
                lossy: false,
            }
        })
        .collect();
    panel.rebuild_rows();
    let list = app.panel_parts().results;
    let content = app.panels.global.content_height;
    let max = content - list.h;
    let before = max * 0.61;
    app.panels.global.scroll = before;
    let thumb = scrollbar_thumb(list, before, content).unwrap();
    let x = thumb.x + thumb.w * 0.5;
    let y = thumb.y + thumb.h * 0.3;
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert!(matches!(
        app.pointer.drag,
        Drag::Editor(EditorDrag::Scrollbar {
            bar: Scrollbar::Panel,
            ..
        })
    ));
    assert!((app.panels.global.scroll - before).abs() < 0.01);
    app.on_mouse_move(x, list.bottom());
    assert!((app.panels.global.scroll - max).abs() < 0.01);
    app.on_mouse_up(MouseButton::Left);
}

#[test]
fn first_search_hits_are_visible_on_the_next_draw_before_the_wake_event() {
    let dir = search_folder("first-search-frame");
    let mut app = app_with(&dir, false);
    paint(&mut app);
    app.open_global_search(false);
    app.panels.global.query.set_text("config");
    let query = app.global_query();
    let (sent, ready) = std::sync::mpsc::channel();
    app.panels
        .global
        .engine
        .start(&dir, &query, vec![], move || {
            let _ = sent.send(());
        });
    // 先让后台送达第一批结果，刻意不派发 Searched 事件。
    ready
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    assert!(app.panels.global.engine.results.is_empty());
    app.redraw();
    assert!(!app.panels.global.rows().is_empty());
    finish_search(&mut app);
    assert_eq!(app.panels.global.engine.total(), 8);
}

#[test]
fn global_search_finds_opens_and_replaces() {
    let dir = search_folder("global");
    let mut app = app_with(&dir, false);
    paint(&mut app);

    // 点击侧栏顶部的「搜索」：侧栏切换为搜索面板，焦点在查找输入框，文件树高度变为 0。
    let (search_tab, _) = app.sidebar_tabs()[1];
    app.on_mouse_move(search_tab.x + 4.0, search_tab.y + 4.0);
    assert_eq!(
        app.pointer.hover,
        Hover::Sidebar(SidebarHover::ViewTab(SidebarView::Search))
    );
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.sidebar.view, SidebarView::Search);
    assert_eq!(app.focus, Focus::GlobalQuery);
    assert_eq!(app.layout.tree.h, 0.0);

    // 输入后延迟一段时间才搜索（`due` 记录触发时间）；回车（这里直接调用）立即搜索。
    app.edit_field(|f| f.insert("config"));
    assert!(app.panels.global.due.is_some());
    app.run_global_search();
    finish_search(&mut app);
    let files: Vec<_> = app
        .panels
        .global
        .engine
        .results
        .iter()
        .map(|f| f.relative.as_str())
        .collect();
    assert_eq!(files, ["Cargo.toml", "src/config.rs", "src/main.rs"]);
    assert_eq!(app.panels.global.engine.total(), 8);
    assert_eq!(app.panels.global.rows().len(), 3 + 8);

    // 点击文件行收起其下的匹配，再次点击展开。
    let file_row = app.result_row_rect(0);
    app.on_mouse_move(file_row.x + 40.0, file_row.y + 10.0);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.global.rows().len(), 3 + 7);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.global.rows().len(), 3 + 8);

    // 点击一处匹配：打开文件并选中该匹配，焦点仍在结果列表。
    let index = app
        .panels
        .global
        .rows()
        .iter()
        .position(|&r| r == ResultRow::Match(1, 1))
        .unwrap();
    let row = app.result_row_rect(index);
    app.on_mouse_move(row.x + 60.0, row.y + 10.0);
    assert_eq!(
        app.pointer.hover,
        Hover::Sidebar(SidebarHover::Result(index))
    );
    app.on_mouse_down(MouseButton::Left);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "config.rs");
    let selected = doc
        .text_range(doc.selection.from(), doc.selection.to())
        .unwrap();
    assert_eq!(selected, "config");
    assert_eq!(doc.text().line_of(doc.selection.head), 2);
    assert_eq!(app.focus, Focus::Results);

    // F4 跳到下一处匹配。
    app.next_result(false);
    let doc = app.editor.active().unwrap();
    assert_eq!(
        doc.text_range(doc.selection.from(), doc.selection.to())
            .unwrap(),
        "Config"
    );

    // 从结果中移除 `Cargo.toml`（不改动文件），再全部替换：未打开的文件直接写盘，
    // 已打开的文件在文档中修改。
    let cargo = app.result_row_rect(0);
    paint(&mut app);
    let (_, dismiss) = row_actions(cargo, false);
    app.on_mouse_move(dismiss.x + 4.0, dismiss.y + 4.0);
    assert_eq!(
        app.pointer.hover,
        Hover::Sidebar(SidebarHover::RowAction(0, RowAction::Dismiss))
    );
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.global.engine.results.len(), 2);

    // 弹出确认框后替换文本变化时不替换，等待用户重新确认。
    app.panels.global.replace_open = true;
    app.panels.global.replace.set_text("settings");
    let total = app.panels.global.engine.total();
    app.ask_replace_all();
    let detail = &app.overlays.alert.as_ref().unwrap().detail;
    assert_eq!(detail.matches('1').count(), 2, "{detail}");
    app.panels.global.replace.set_text("unconfirmed");
    accept_replacement(&mut app);
    app.panels.global.replace.set_text("settings");
    assert_eq!(app.panels.global.engine.total(), total);
    assert!(
        std::fs::read_to_string(dir.join("src/main.rs"))
            .unwrap()
            .contains("config")
    );

    app.ask_replace_all();
    accept_replacement(&mut app);

    assert_eq!(
        std::fs::read_to_string(dir.join("src/main.rs")).unwrap(),
        "fn main() {\n    let settings = load_settings();\n    println!(\"{settings:?}\");\n}\n"
    );
    assert!(
        std::fs::read_to_string(dir.join("Cargo.toml"))
            .unwrap()
            .contains("config-demo")
    );
    // `config.rs` 已打开：替换发生在文档中，可以撤销；尚未保存，磁盘上的文件不变。
    let config = app.editor.active().unwrap();
    assert!(config.is_dirty());
    assert!(
        config
            .text()
            .substring(0, config.text().end_pos())
            .contains("load_settings")
    );
    assert!(
        std::fs::read_to_string(dir.join("src/config.rs"))
            .unwrap()
            .contains("load_config")
    );
    // 替换后重新搜索：被移除（因而未被替换）的 `Cargo.toml` 仍有匹配，其余文件已没有匹配。
    let left: Vec<_> = app
        .panels
        .global
        .engine
        .results
        .iter()
        .map(|f| f.relative.as_str())
        .collect();
    assert_eq!(left, ["Cargo.toml"]);

    // 点击「文件」回到文件树，焦点在文件树。
    let (files_tab, _) = app.sidebar_tabs()[0];
    app.on_mouse_move(files_tab.x + 4.0, files_tab.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert_eq!(app.focus, Focus::Tree);
    assert!(app.layout.tree.h > 0.0);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn showing_only_matching_lines_hides_the_rest_until_turned_off() {
    let dir = std::env::temp_dir().join(format!("plinth-filter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("app.git.log");
    // 样本：200 行日志，第 7、57、107、157 行（从 0 起）为 `ERROR`，其余为 `INFO`。
    let mut log = String::new();
    for i in 0..200 {
        let level = if i % 50 == 7 { "ERROR" } else { "INFO" };
        log.push_str(&format!("{i:03} {level} message\n"));
    }
    std::fs::write(&file, &log).unwrap();
    let mut app = app_with(&file, false);
    let rows = |app: &App| app.editor.active().unwrap().row_count();

    // ⌘F 搜索 `ERROR` 并开启「只显示匹配的行」：只剩四行。
    app.run_action(Action::Find);
    app.bars.find.input.set_text("ERROR");
    app.bars.search.set_query("ERROR");
    app.search_changed();
    app.run_action(Action::FilterLines);
    app.advance_search();
    paint(&mut app);
    assert!(app.bars.find.filter_lines);
    assert_eq!(rows(&app), 4);
    let doc = app.editor.active().unwrap();
    let shown: Vec<usize> = (0..4).map(|r| doc.line_of_row(r)).collect();
    assert_eq!(shown, [7, 57, 107, 157]);

    // 修改查询：显示的行随之变化；清空查询：显示全部行（200 行加末尾的空行，共 201 行）。
    app.bars.search.set_query("157");
    app.search_changed();
    app.advance_search();
    paint(&mut app);
    assert_eq!(rows(&app), 1);
    app.bars.search.clear_query();
    app.search_changed();
    app.advance_search();
    paint(&mut app);
    assert_eq!(rows(&app), 201);

    // 筛选状态下修改文本：等重新搜索完成后再筛选，被修改的行仍有匹配时保持显示。
    app.bars.search.set_query("ERROR");
    app.search_changed();
    app.advance_search();
    paint(&mut app);
    app.focus = Focus::Editor;
    let end = app.editor.active().unwrap().text().line_end(7);
    app.select(end, end);
    app.run(Command::Insert("!".into()));
    app.advance_search();
    paint(&mut app);
    assert_eq!(rows(&app), 4);

    // 关闭查找条：取消筛选，恢复显示全部行。
    app.close_search();
    app.advance_search();
    paint(&mut app);
    assert!(!app.bars.find.filter_lines);
    assert_eq!(rows(&app), 201);

    let _ = std::fs::remove_dir_all(&dir);
}

fn start_replacement(app: &mut App) {
    app.focus_global_search(true, Some("p1needle".into()));
    app.panels.global.replace.set_text("changed");
    app.run_global_search();
    finish_search(app);
}

fn accept_replacement(app: &mut App) {
    use winit::keyboard::{Key, NamedKey};
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    app.poll_replace_all();
    finish_search(app);
}

#[test]
fn replace_all_preserves_workspace_metadata_in_attached_folders() {
    let (mut app, a, b) = attached_workspace("replace-metadata");
    let config = a.join(".plinth/config.json");
    let legacy = b.join("nested/.PLINTH/history/old.txt");
    let setting = r#"{"markdown":{"imageFolder":"p1needle"}}"#;
    for path in [&config, &legacy] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, setting).unwrap();
    }
    app.open_path(&config);
    app.panels.global.include_ignored = true;
    start_replacement(&mut app);
    assert_eq!(app.panels.global.engine.total(), 2);
    app.ask_replace_all();
    accept_replacement(&mut app);
    for root in [a, b] {
        assert_eq!(
            std::fs::read_to_string(root.join("note.md")).unwrap(),
            "changed\n"
        );
    }
    assert_eq!(std::fs::read_to_string(&config).unwrap(), setting);
    assert_eq!(std::fs::read_to_string(legacy).unwrap(), setting);
    assert!(!app.editor.active().unwrap().is_dirty());
}

#[test]
fn attached_replace_row_and_batch_respect_each_root_independently() {
    let (mut app, a, b) = attached_workspace("replace-owner");
    start_replacement(&mut app);
    let path = b.join("note.md");
    let lock = plinth_config::WorkspaceLayout::new(&b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    let index = app
        .panels
        .global
        .engine
        .results
        .iter()
        .position(|file| file.path == path)
        .unwrap();
    let row = app
        .panels
        .global
        .rows()
        .iter()
        .position(|row| *row == ResultRow::File(index))
        .unwrap();
    app.press_row_action(row, RowAction::Replace);
    app.poll_replace_all();
    finish_search(&mut app);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "p1needle\n");
    start_replacement(&mut app);
    app.ask_replace_all();
    accept_replacement(&mut app);
    assert_eq!(
        std::fs::read_to_string(a.join("note.md")).unwrap(),
        "changed\n"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "p1needle\n");
    drop(lock);
    let _a = plinth_config::WorkspaceLayout::new(&a)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    start_replacement(&mut app);
    app.ask_replace_all();
    accept_replacement(&mut app);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "changed\n");
}

#[test]
fn replace_preview_expires_even_if_the_match_count_does_not_change() {
    for change in [
        "refresh",
        "identical-refresh",
        "edited",
        "query",
        "replacement",
        "scope",
        "position",
        "opened",
    ] {
        let (mut app, a, b) = attached_workspace(change);
        if change == "edited" {
            app.open_path(&b.join("note.md"));
        }
        start_replacement(&mut app);
        assert_eq!(app.panels.global.engine.total(), 2);
        app.ask_replace_all();
        assert!(app.overlays.alert.is_some());
        let path = b.join("note.md");
        match change {
            "refresh" => {
                std::fs::write(&path, "new line\np1needle\n").unwrap();
                app.panels
                    .global
                    .engine
                    .refresh_files([(path.clone(), None)]);
                finish_search(&mut app);
            }
            "identical-refresh" => {
                app.panels
                    .global
                    .engine
                    .refresh_files([(path.clone(), None)]);
                finish_search(&mut app);
            }
            "edited" => {
                app.run(plinth_editor::Command::Insert("prefix ".into()));
            }
            "query" => app.panels.global.query.set_text("something else"),
            "replacement" => app.panels.global.replace.set_text("unseen"),
            "scope" => {
                assert!(app.editor.workspace.as_mut().unwrap().remove_folder(&b));
            }
            "position" => {
                app.panels.global.engine.results[0].matches[0].line += 1;
            }
            "opened" => app.open_path(&path),
            _ => unreachable!(),
        }
        assert_eq!(app.panels.global.engine.total(), 2);
        accept_replacement(&mut app);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            if change == "refresh" {
                "new line\np1needle\n"
            } else {
                "p1needle\n"
            },
            "{change}"
        );
        assert_eq!(
            std::fs::read_to_string(a.join("note.md")).unwrap(),
            "p1needle\n",
            "{change}"
        );
    }
}

#[test]
fn binary_attachments_do_not_block_replace_all_across_folders() {
    let (mut app, a, b) = attached_workspace("replace-with-attachment");
    let image = b.join("image.png");
    let bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rp1needle";
    std::fs::write(&image, bytes).unwrap();
    start_replacement(&mut app);
    assert!(!app.panels.global.engine.incomplete());
    app.ask_replace_all();
    accept_replacement(&mut app);
    for root in [a, b] {
        assert_eq!(
            std::fs::read_to_string(root.join("note.md")).unwrap(),
            "changed\n"
        );
    }
    assert_eq!(std::fs::read(image).unwrap(), bytes);
}

#[test]
fn incomplete_search_never_confirms_replace_all() {
    let (mut app, a, b) = attached_workspace("incomplete-replace");
    std::fs::remove_dir_all(&b).unwrap();
    start_replacement(&mut app);
    assert!(app.panels.global.engine.incomplete());
    app.ask_replace_all();
    assert!(app.overlays.alert.is_none());
    assert_eq!(
        std::fs::read_to_string(a.join("note.md")).unwrap(),
        "p1needle\n"
    );
}

#[test]
fn attached_locked_open_buffer_is_not_edited_by_replace_all() {
    let (mut app, a, b) = attached_workspace("locked-open-replace");
    let path = b.join("note.md");
    app.open_path(&path);
    start_replacement(&mut app);
    app.ask_replace_all();
    let held = plinth_config::WorkspaceLayout::new(&b)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    accept_replacement(&mut app);
    assert_eq!(
        std::fs::read_to_string(a.join("note.md")).unwrap(),
        "changed\n"
    );
    let doc = app.editor.active().unwrap();
    assert!(!doc.is_dirty());
    assert_eq!(doc.text().rope().unwrap(), "p1needle\n");
    drop(held);
    start_replacement(&mut app);
    app.ask_replace_all();
    accept_replacement(&mut app);
    assert_eq!(
        app.editor.active().unwrap().text().rope().unwrap(),
        "changed\n"
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), "p1needle\n");
}

#[test]
fn copy_search_line_preserves_indent_and_rejects_a_refreshed_menu() {
    use crate::app::input::context_menu::MenuCommand;
    let dir = empty_folder("copy-result");
    let path = dir.join("note.md");
    std::fs::write(&path, "first\r  needle here\nlast").unwrap();
    let mut app = app_with(&dir, false);
    app.focus_global_search(false, Some("needle".into()));
    app.run_global_search();
    finish_search(&mut app);
    let row = app.result_row_rect(1);
    app.context_click(row.x + 30.0, row.y + 8.0);
    app.run_menu_command(MenuCommand::Copy);
    assert_eq!(app.clipboard.copied.as_deref(), Some("  needle here"));

    app.context_click(row.x + 30.0, row.y + 8.0);
    std::fs::write(&path, "needle moved").unwrap();
    app.panels.global.engine.refresh_files([(path, None)]);
    finish_search(&mut app);
    assert!(app.overlays.context_menu.is_some());
    app.run_menu_command(MenuCommand::Copy);
    assert_eq!(app.clipboard.copied.as_deref(), Some("  needle here"));
}

#[test]
fn copy_search_line_keeps_the_clipboard_when_the_document_shrinks() {
    use crate::app::input::context_menu::MenuCommand;
    use crate::app::workspace::global::ResultOpen;
    let mut app = blank_app(false);
    app.new_file();
    app.run(plinth_editor::Command::Insert("first\nneedle".into()));
    app.focus_global_search(false, Some("needle".into()));
    app.run_global_search();
    finish_search(&mut app);
    let path = app.panels.global.engine.results[0].path.clone();
    app.open_result(1, ResultOpen::FocusEditor);
    app.run(plinth_editor::Command::SelectAll);
    app.run(plinth_editor::Command::Insert("short".into()));
    app.clipboard.copied = Some("previous".into());
    app.run_search_result_command(MenuCommand::Copy, path, Some(0));
    assert_eq!(app.clipboard.copied.as_deref(), Some("previous"));
}

#[test]
fn replace_preview_context_menu_cannot_retarget_the_same_match_index() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    let (mut app, _, _) = attached_workspace("row-menu");
    start_replacement(&mut app);
    let index = app
        .panels
        .global
        .rows()
        .iter()
        .position(|row| matches!(row, ResultRow::Match(_, 0)))
        .unwrap();
    let row = app.result_row_rect(index);
    app.context_click(row.x + 30.0, row.y + 8.0);
    let MenuTarget::SearchResult(path, Some(0), ..) =
        &app.overlays.context_menu.as_ref().unwrap().target
    else {
        panic!("expected a search match menu");
    };
    let path = path.clone();
    std::fs::write(&path, "moved\np1needle\n").unwrap();
    app.panels
        .global
        .engine
        .refresh_files([(path.clone(), None)]);
    finish_search(&mut app);
    assert!(app.overlays.context_menu.is_some());
    app.run_menu_command(MenuCommand::ReplaceResult(false));
    app.poll_replace_all();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "moved\np1needle\n");
}

#[test]
fn consistency_replace_binds_the_whole_file_even_when_the_preview_line_is_unchanged() {
    let (mut app, a, b) = attached_workspace("batch-same-hit");
    let path = b.join("note.md");
    std::fs::write(&path, "p1needle\nbase\n").unwrap();
    let stamp = path.metadata().unwrap().modified().unwrap();
    start_replacement(&mut app);
    app.ask_replace_all();
    std::fs::write(&path, "p1needle\nlate\n").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    accept_replacement(&mut app);
    assert_eq!(std::fs::read(&path).unwrap(), b"p1needle\nlate\n");
    assert_eq!(std::fs::read(a.join("note.md")).unwrap(), b"changed\n");
}

#[test]
fn consistency_row_replacement_cannot_apply_to_a_new_format_with_the_same_preview() {
    let (mut app, _, b) = attached_workspace("row-same-hit");
    let path = b.join("note.md");
    start_replacement(&mut app);
    let file = app
        .panels
        .global
        .engine
        .results
        .iter()
        .position(|file| file.path == path)
        .unwrap();
    let row = app
        .panels
        .global
        .rows()
        .iter()
        .position(|r| *r == ResultRow::File(file))
        .unwrap();
    let external = b"\xef\xbb\xbfp1needle\n";
    std::fs::write(&path, external).unwrap();
    app.press_row_action(row, RowAction::Replace);
    app.poll_replace_all();
    finish_search(&mut app);
    assert_eq!(std::fs::read(path).unwrap(), external);
}

#[test]
fn search_without_workspace_does_not_offer_or_execute_disk_replacements() {
    use crate::app::workspace::global::ResultRow;
    use crate::layout::{PanelButton, RowAction};
    let mut app = blank_app(false);
    app.new_file();
    app.run(plinth_editor::Command::Insert("needle in a draft".into()));
    let draft = app.editor.active().unwrap().id;
    app.focus_global_search(false, Some("needle".into()));
    app.panels.global.engine.wait();
    app.poll_global();
    app.panels.global.rebuild_rows();

    app.press_panel_button(PanelButton::Expand);
    assert!(!app.panels.global.replace_open);
    assert_eq!(app.panel_parts().expand.w, 0.0);
    app.panels.global.replace.set_text("changed");
    let index = app
        .panels
        .global
        .rows()
        .iter()
        .position(|row| matches!(row, ResultRow::Match(..)))
        .unwrap();
    app.press_row_action(index, RowAction::Replace);
    app.ask_replace_all();
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.panels.global.engine.total(), 1);
    let doc = app.editor.document(draft).unwrap();
    assert_eq!(doc.text().rope().unwrap().to_string(), "needle in a draft");
}

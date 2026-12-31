//! 编辑区窗格的测试：拆分、点击换前台、拖动分隔线、关掉窗格最后一个标签时合并，以及随现场保存
//! 和恢复。

use super::*;
use crate::keymap::Action;
use plinth_editor::panes::PaneId;

#[test]
fn panes_take_focus_on_click_resize_and_close_with_their_last_tab() {
    let dir = sample_folder("panes-split");
    let mut app = app_with(&dir.join("short.rs"), false);
    paint(&mut app);
    let whole = app.layout.editor;

    app.run_action(Action::SplitRight);
    paint(&mut app);
    let [left, right] = app.panes.rects[..] else {
        panic!("{:?}", app.panes.rects);
    };
    assert_eq!(app.editor.panes.focused, right.id);
    assert_eq!(app.layout.editor, right.editor);
    assert!(left.editor.right() < right.editor.x);
    assert_eq!(app.editor.tab_count(), 1);
    // 两个窗格的标签栏都在顶栏上，各占自己那一列。
    assert_eq!(left.tabs.y, right.tabs.y);
    assert!(left.tabs.right() <= right.tabs.x);

    // 点另一个窗格：它换到前台。
    click(&mut app, (left.editor.x + 120.0, left.editor.y + 60.0));
    assert_eq!(app.editor.panes.focused, left.id);
    assert_eq!(app.layout.editor, left.editor);

    // 拖动分隔线：左边变窄。
    let line = app.panes.dividers[0].line;
    let y = line.y + 80.0;
    app.on_mouse_move(line.x, y);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(line.x - 120.0, y);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.panes.rects[0].whole.w < whole.w / 2.0 - 100.0);

    // 关掉右边窗格唯一的标签：文件在左边还开着，不询问，右边的窗格合并掉。
    app.focus_pane(right.id);
    app.run_action(Action::CloseTab);
    assert!(!app.editor.panes.is_split());
    assert!(app.panes.rects.is_empty());
    assert_eq!(app.editor.tab_count(), 1);
    assert_eq!(app.layout.editor, whole);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn splits_are_saved_with_the_session_and_restored() {
    let dir = sample_folder("panes-session");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    app.run_action(Action::SplitDown);
    app.save_session();
    let root = app.editor.root().unwrap().to_path_buf();
    let session = app.state.session_for(&root).cloned().unwrap();
    let panes = session.panes.clone().unwrap();
    assert_eq!(panes.panes.len(), 2);
    assert_eq!(panes.focused, 1);
    assert_eq!(panes.panes[1].tabs.len(), 1);

    let mut editor = plinth_editor::Editor::default();
    editor.open_folder(&root).unwrap();
    crate::app::lifecycle::backup::restore_tabs(&mut editor, Some(&session), None);
    assert!(editor.panes.is_split());
    assert_eq!(editor.panes.focused, PaneId(1));
    assert_eq!(editor.tab_count(), 1);
    assert!(
        editor
            .active()
            .unwrap()
            .path
            .as_ref()
            .unwrap()
            .ends_with("src/main.rs")
    );
    editor.focus_pane(PaneId(0));
    assert_eq!(editor.tab_count(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_a_document_removes_it_from_every_pane() {
    let dir = sample_folder("panes-close");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    let main = app.editor.active().unwrap().id;
    // 左边留着 short.rs 和 main.rs，右边只开 short.rs。
    app.editor.active = app.editor.index_of(app.editor.tabs()[0].id);
    app.run_action(Action::SplitRight);
    let right = app.editor.panes.focused;
    // 文件删掉了：只在左边开着的 main.rs 也关掉。
    app.close_documents(&[main]);
    assert!(app.editor.document(main).is_none());
    assert!(app.editor.panes.is_split());
    assert_eq!(app.editor.panes.focused, right);
    // 左边唯一剩下的 short.rs 也关掉：两边都去掉，只剩一个空的窗格。
    let short = app.editor.active().unwrap().id;
    app.close_documents(&[short]);
    assert!(app.editor.documents.is_empty());
    assert!(!app.editor.panes.is_split());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reopening_closed_tab_restores_untitled_draft_and_origin_pane() {
    let dir = sample_folder("panes-reopen-closed");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.open_path(&dir.join("src/main.rs"));
    let left_pane = app.editor.panes.focused;

    // 左边保留 short.rs，右边拆出一个窗格并新建带内容的未命名草稿和已保存文件。
    app.run_action(Action::SplitRight);
    let right_pane = app.editor.panes.focused;
    assert_ne!(left_pane, right_pane);
    app.open_path(&dir.join("a.txt"));

    // 切回左窗格并在其中新建一个带文本的未命名草稿，随后直接移除（模拟不保存或关闭）。
    app.focus_pane(left_pane);
    app.new_file();
    app.run(Command::Insert("left draft text".into()));
    let draft_index = app.editor.active.unwrap();
    if let Some(doc) = app.editor.active_mut() {
        doc.selection = plinth_core::Selection::point(5);
    }
    app.close_tab(draft_index);
    app.answer_save_prompt(crate::app::SaveChoice::Discard);

    // 空白未命名草稿不应计入关闭历史。
    app.new_file();
    let empty_index = app.editor.active.unwrap();
    app.close_tab(empty_index);

    // 在右侧窗格聚焦的情况下执行「重新打开已关闭标签」：应自动切回左侧来源窗格并恢复草稿文本和光标。
    app.focus_pane(right_pane);
    assert_eq!(app.editor.panes.focused, right_pane);
    app.reopen_closed();
    assert_eq!(app.editor.panes.focused, left_pane);
    let reopened = app.editor.active().unwrap();
    assert!(reopened.path.is_none());
    assert_eq!(
        reopened.text().rope().unwrap().to_string(),
        "left draft text"
    );
    assert_eq!(reopened.selection.head, 5);

    // 若来源窗格已不存在，则优雅回退到当前激活窗格重新打开，不会崩溃。
    let a_path = plinth_editor::canonical_path(&dir.join("a.txt"));
    app.focus_pane(right_pane);
    let a_idx = app
        .editor
        .tabs()
        .iter()
        .position(|d| d.path.as_deref() == Some(a_path.as_path()))
        .unwrap();
    app.close_tab(a_idx);
    app.run_action(Action::Unsplit);
    assert!(!app.editor.panes.is_split());
    app.reopen_closed();
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(a_path.as_path())
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn auto_save_follows_a_real_pane_switch_but_not_layout_or_paint() {
    let root = sample_folder("save-pane");
    let mut app = app_with(&root.join("a.txt"), false);
    app.config.auto_save = Some(plinth_config::AutoSave::OnFocusChange);
    let left = app.editor.panes.focused;
    app.run_action(Action::SplitRight);
    let right = root.join("short.rs");
    let original = std::fs::read_to_string(&right).unwrap();
    app.open_path(&right);
    app.run(Command::Insert("right ".into()));
    paint(&mut app);
    app.with_pane(left, |_| {});
    assert_eq!(std::fs::read_to_string(&right).unwrap(), original);
    app.focus_pane(left);
    app.wait_for_saves();
    assert_eq!(
        std::fs::read_to_string(&right).unwrap(),
        format!("right {original}")
    );
}

#[test]
fn selection_marks_follow_their_pane_across_repaints() {
    let dir = sample_folder("pane-occurrences");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.run_action(Action::SplitRight);
    app.open_path(&dir.join("src/main.rs"));
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(0, 2);
    paint(&mut app);
    let left = app.panes.rects[0].id;
    assert!(app.caches.ruler_cache.is_some());
    app.with_pane(left, |app| assert!(app.caches.ruler_cache.is_none()));
    assert!(app.caches.ruler_cache.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

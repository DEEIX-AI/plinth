//! 文件树多选的测试：⌘ 单击、⇧ 单击、⇧↑↓ 选中多项，对选中的各项删除、复制、复制路径、
//! 拖动移动（按着 ⌥ 时复制），剪切后粘贴移动，一起打开，比较两个文件。

use winit::keyboard::ModifiersState;

use super::*;

/// 返回文件树里选中的各项的名字，按显示顺序。
fn selected_names(app: &App) -> Vec<String> {
    app.editor
        .workspace
        .as_ref()
        .unwrap()
        .selection()
        .iter()
        .map(|p| plinth_editor::display_name(p).into_owned())
        .collect()
}

/// 按着 `modifiers` 单击文件树第 `index` 行。
fn click_row_with(app: &mut App, index: usize, modifiers: ModifiersState) {
    app.pointer.modifiers = modifiers;
    let at = tree_row_center(app, index);
    click(app, at);
    app.pointer.modifiers = ModifiersState::empty();
}

#[test]
fn delete_key_trashes_the_selection_and_a_selected_folder_covers_its_children() {
    let dir = sample_folder("tree-multi-delete-key");
    let mut app = app_with(&dir, false);
    app.trash = delete_for_test;
    app.config.confirm_delete = Some(false);
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    // 展开 `src`，连同其中的 `main.rs` 一起选中：只删除 `src` 一次，不会再删除已不存在的
    // `main.rs`。
    let src = row_of(&app, "src");
    click_row_with(&mut app, src, ModifiersState::empty());
    let main = row_of(&app, "main.rs");
    click_row_with(&mut app, main, ModifiersState::SHIFT);
    let a = row_of(&app, "a.txt");
    click_row_with(&mut app, a, command_modifiers());
    assert_eq!(selected_names(&app), ["src", "main.rs", "a.txt"]);
    assert_eq!(app.tree_targets(), [root.join("src"), root.join("a.txt")]);

    app.run_action(crate::keymap::Action::DeleteFile);
    assert!(!root.join("src").exists());
    assert!(!root.join("a.txt").exists());
    let moved = format!("已将 2 项移到{}", crate::app::snapshot::trash_name());
    assert_eq!(app.status.message.as_deref(), Some(moved.as_str()));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn permanent_delete_skips_the_trash() {
    let dir = sample_folder("tree-permanent-delete");
    let mut app = app_with(&dir, false);
    // 用到废纸篓就失败。
    app.trash = |_| Err(std::io::Error::other("trash"));
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    // 确认框说明无法恢复，按钮是「永久删除」；平常的删除是移到废纸篓。
    let file = [root.join("a.txt")];
    app.state.set_file_readonly(file[0].clone(), true);
    use winit::keyboard::{Key, NamedKey};
    let a = row_of(&app, "a.txt");
    click_row_with(&mut app, a, ModifiersState::empty());
    app.run_action(crate::keymap::Action::DeleteFile);
    let alert = app.overlays.alert.as_ref().unwrap();
    assert!(alert.suppression.is_some());
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    app.config.confirm_delete = Some(false);
    app.run_action(crate::keymap::Action::DeleteFilePermanently);
    assert!(file[0].exists());
    assert_eq!(
        app.overlays.alert.as_ref().unwrap().message,
        "要永久删除「a.txt」吗？"
    );
    assert!(app.overlays.alert.as_ref().unwrap().suppression.is_none());
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert!(file[0].exists());
    assert!(app.state.readonly_files.contains(&file[0]));
    app.run_action(crate::keymap::Action::DeleteFilePermanently);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(!root.join("a.txt").exists());
    assert!(!app.state.readonly_files.contains(&file[0]));
    assert_eq!(app.status.message.as_deref(), Some("已删除：a.txt"));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn permanent_delete_requires_confirmation_inside_trash_and_by_default() {
    use plinth_config::TrashDestination::*;
    use winit::keyboard::{Key, NamedKey};
    let dir = sample_folder("delete-in-trash");
    let mut app = app_with(&dir, false);
    app.trash = |_| panic!("unexpected system trash");
    app.config.confirm_delete = Some(false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let live = root.join("a.txt");
    let trashed = root.join(".trash/b.txt");
    std::fs::create_dir_all(trashed.parent().unwrap()).unwrap();
    std::fs::write(&trashed, "b").unwrap();
    for (dest, path) in [(Permanent, &live), (WorkspaceTrash, &trashed)] {
        app.config.trash_destination = Some(dest);
        app.ask_delete_all(vec![path.clone()], false);
        assert!(path.exists());
        assert!(app.overlays.alert.as_ref().unwrap().suppression.is_none());
        assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
        assert!(path.exists());
    }
    app.ask_delete_all(vec![live.clone(), trashed.clone()], false);
    assert!(app.overlays.alert.is_none());
    assert!(live.exists() && trashed.exists());
    app.ask_delete_all(vec![trashed.clone()], false);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(live.exists() && !trashed.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn permanent_delete_rejects_same_path_replacement_after_confirmation_opens() {
    use winit::keyboard::{Key, NamedKey};
    let dir = sample_folder("delete-replaced");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let path = root.join("a.txt");
    let original = root.join("original.txt");
    std::fs::write(&path, b"old").unwrap();
    app.ask_delete_all(vec![path.clone()], true);
    assert!(app.overlays.alert.is_some());
    std::fs::rename(&path, &original).unwrap();
    std::fs::write(&path, b"new").unwrap();
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(std::fs::read(&original).unwrap(), b"old");
    assert_eq!(
        std::fs::read(&path).as_deref().ok(),
        Some(b"new".as_slice())
    );
    assert!(app.notice.text.as_deref().unwrap().contains("条目已变化"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn permanent_delete_inside_trash_does_not_remove_a_replacement_directory() {
    use winit::keyboard::{Key, NamedKey};
    let dir = sample_folder("trash-replaced-directory");
    let mut app = app_with(&dir, false);
    app.config.status_bar_mode = Some(plinth_config::StatusBarMode::Hidden);
    app.config.trash_destination = Some(plinth_config::TrashDestination::WorkspaceTrash);
    let trash = app.editor.workspace.as_ref().unwrap().root.join(".trash");
    std::fs::create_dir_all(&trash).unwrap();
    let replaced = trash.join("a");
    let untouched = trash.join("b");
    std::fs::write(&replaced, "old").unwrap();
    std::fs::write(&untouched, "delete").unwrap();
    app.ask_delete_all(vec![replaced.clone(), untouched.clone()], false);
    std::fs::rename(&replaced, trash.join("original")).unwrap();
    std::fs::create_dir(&replaced).unwrap();
    std::fs::write(replaced.join("keep"), "new").unwrap();
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(replaced.join("keep").exists());
    assert!(!untouched.exists());
    assert!(app.notice.text.as_deref().unwrap().contains("条目已变化"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn workspace_trash_is_local_to_each_folder_and_detaching_cancels_a_pending_delete() {
    use winit::keyboard::{Key, NamedKey};
    let dir = sample_folder("trash-primary");
    let second = sample_folder("trash-secondary");
    let mut app = app_with(&dir, false);
    let workspace = app.editor.workspace.as_mut().unwrap();
    let root = workspace.root.clone();
    let extra = workspace.add_folder(&second).unwrap();
    app.trash = |_| panic!("unexpected system trash");
    app.config.confirm_delete = Some(false);
    app.config.trash_destination = Some(plinth_config::TrashDestination::WorkspaceTrash);
    app.ask_delete_all(vec![root.join("a.txt"), extra.join("a.txt")], false);
    assert!(root.join(".trash/a.txt").is_file());
    assert!(extra.join(".trash/a.txt").is_file());
    app.ask_delete_all(vec![extra.join(".trash/a.txt")], false);
    assert!(app.editor.workspace.as_mut().unwrap().remove_folder(&extra));
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(extra.join(".trash/a.txt").is_file());
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(second).unwrap();
}

#[test]
fn dragging_a_selected_row_moves_the_whole_selection() {
    let dir = sample_folder("tree-multi-drag");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    let a = row_of(&app, "a.txt");
    let short = row_of(&app, "short.rs");
    click_row_with(&mut app, a, ModifiersState::empty());
    click_row_with(&mut app, short, command_modifiers());

    // 按在选区里的一行上拖到 lib：两项一起移过去，移过去以后仍选中这两项。
    let lib = row_of(&app, "lib");
    let (x, y) = tree_row_center(&app, short);
    app.on_mouse_move(x, y);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(selected_names(&app), ["a.txt", "short.rs"]);
    let (_, lib_y) = tree_row_center(&app, lib);
    app.on_mouse_move(x + 10.0, lib_y);
    assert_eq!(app.tree_dragging().unwrap().paths.len(), 2);
    app.on_mouse_up(MouseButton::Left);
    assert!(root.join("lib/a.txt").is_file());
    assert!(root.join("lib/short.rs").is_file());
    assert!(!root.join("a.txt").exists());
    assert_eq!(selected_names(&app), ["a.txt", "short.rs"]);

    // 在选区里的一行上按下又松开（没有拖动）：只选这一行并打开它。
    let moved = row_of(&app, "short.rs");
    click_row_with(&mut app, moved, ModifiersState::empty());
    assert_eq!(selected_names(&app), ["short.rs"]);
    assert_eq!(app.editor.active().unwrap().name(), "short.rs");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn cut_and_paste_in_the_tree_moves_the_selection_once() {
    let dir = sample_folder("tree-multi-cut");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let mut app = app_with(&dir, false);
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    let a = row_of(&app, "a.txt");
    let short = row_of(&app, "short.rs");
    click_row_with(&mut app, a, ModifiersState::empty());
    click_row_with(&mut app, short, command_modifiers());
    app.focus = Focus::Tree;
    app.run_action(crate::keymap::Action::Cut);
    assert_eq!(
        *app.link.shared.cut_files.borrow(),
        [root.join("a.txt"), root.join("short.rs")]
    );
    assert_eq!(
        app.clipboard.copied_files,
        *app.link.shared.cut_files.borrow()
    );
    assert_eq!(app.status.message.as_deref(), Some("已剪切 2 项"));

    // 粘贴到 lib：两项移过去，剪切的记录清掉，移过去的两项选中。
    let lib = row_of(&app, "lib");
    click_row_with(&mut app, lib, ModifiersState::empty());
    app.focus = Focus::Tree;
    app.run_action(crate::keymap::Action::Paste);
    assert!(root.join("lib/a.txt").is_file());
    assert!(root.join("lib/short.rs").is_file());
    assert!(!root.join("a.txt").exists() && !root.join("short.rs").exists());
    assert!(app.link.shared.cut_files.borrow().is_empty());
    assert_eq!(selected_names(&app), ["a.txt", "short.rs"]);

    // 先前剪切过的文件不参与这次复制：按普通复制处理。
    let docker = row_of(&app, "Dockerfile");
    click_row_with(&mut app, docker, ModifiersState::empty());
    app.focus = Focus::Tree;
    app.run_action(crate::keymap::Action::Cut);
    app.run_action(crate::keymap::Action::Copy);
    assert!(app.link.shared.cut_files.borrow().is_empty());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn consistency_delete_rechecks_same_stamp_bytes_and_still_finishes_stable_siblings() {
    use winit::keyboard::{Key, NamedKey};
    for permanent in [true, false] {
        let (mut app, a, b) = attached_workspace(if permanent {
            "delete-bytes"
        } else {
            "trash-bytes"
        });
        app.config.confirm_delete = Some(true);
        app.config.trash_destination = Some(plinth_config::TrashDestination::WorkspaceTrash);
        let changed = b.join("note.md");
        let stable = a.join("note.md");
        let stamp = changed.metadata().unwrap().modified().unwrap();
        app.ask_delete_all(vec![stable.clone(), changed.clone()], permanent);
        assert!(app.overlays.alert.is_some());
        std::fs::write(&changed, "p2needle\n").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&changed)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
        assert!(!stable.exists());
        assert_eq!(
            std::fs::read(&changed).ok().as_deref(),
            Some(b"p2needle\n".as_slice())
        );
        assert!(!b.join(".trash/note.md").exists());
        assert!(
            app.notice
                .text
                .as_deref()
                .is_some_and(|s| s.contains("note.md"))
        );
    }
}

#[test]
fn consistency_workspace_trash_does_not_move_a_later_replacement() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, a, _) = attached_workspace("trash-replace");
    app.config.confirm_delete = Some(true);
    app.config.trash_destination = Some(plinth_config::TrashDestination::WorkspaceTrash);
    let target = a.join("note.md");
    app.ask_delete(&target);
    std::fs::rename(&target, a.join("prior.md")).unwrap();
    std::fs::write(&target, "replacement").unwrap();
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(
        std::fs::read(&target).ok().as_deref(),
        Some(b"replacement".as_slice())
    );
    assert!(!a.join(".trash/note.md").exists());
}

#[test]
fn consistency_permanent_folder_delete_rechecks_nested_changes() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, a, _) = attached_workspace("delete-changed-child");
    let folder = a.join("folder");
    let file = folder.join("sub/note.md");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "previous").unwrap();
    app.ask_delete_all(vec![folder], true);
    std::fs::write(&file, "new data").unwrap();
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(
        std::fs::read(&file).ok().as_deref(),
        Some(b"new data".as_slice())
    );
}

#[test]
fn consistency_delete_skips_the_folder_containing_a_new_draft() {
    use winit::keyboard::{Key, NamedKey};
    let (mut app, a, _) = attached_workspace("delete-dirty-child");
    let folder = a.join("drafts");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("note.md");
    std::fs::write(&path, "prior").unwrap();
    app.open_path(&path);
    app.ask_delete_all(vec![folder], true);
    app.run(plinth_editor::Command::Insert("draft ".into()));
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(
        std::fs::read(&path).ok().as_deref(),
        Some(b"prior".as_slice())
    );
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "draft prior"
    );
}

#[test]
fn polish_delete_stays_with_siblings_then_parent() {
    let dir = sample_folder("delete-siblings");
    std::fs::create_dir(dir.join("drafts")).unwrap();
    for name in ["A.md", "B.md", "C.md"] {
        std::fs::write(dir.join("drafts").join(name), "note").unwrap();
    }
    let mut app = app_with(&dir, false);
    app.trash = delete_for_test;
    app.config.confirm_delete = Some(false);
    paint(&mut app);
    let row = row_of(&app, "drafts");
    click_row_with(&mut app, row, ModifiersState::empty());
    let row = row_of(&app, "B.md");
    app.editor.workspace.as_mut().unwrap().select(Some(row));
    app.focus = Focus::Tree;
    for name in ["C.md", "A.md", "drafts"] {
        app.run_action(crate::keymap::Action::DeleteFile);
        assert_eq!(selected_names(&app), [name]);
        assert_eq!(app.focus, Focus::Tree);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn polish_confirmed_workspace_trash_preserves_a_new_selection() {
    use winit::keyboard::{Key, NamedKey};
    let dir = sample_folder("delete-focus-change");
    let mut app = app_with(&dir, false);
    app.config.confirm_delete = Some(true);
    app.config.trash_destination = Some(plinth_config::TrashDestination::WorkspaceTrash);
    let root = app.editor.root().unwrap().to_owned();
    let first = row_of(&app, "a.txt");
    let other = row_of(&app, "src");
    app.focus = Focus::Tree;
    app.editor.workspace.as_mut().unwrap().select(Some(first));
    app.ask_delete(&root.join("a.txt"));
    app.editor.workspace.as_mut().unwrap().select(Some(other));
    app.focus = Focus::Editor;
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(root.join(".trash/a.txt").is_file());
    assert_eq!(selected_names(&app), ["src"]);
    assert_eq!(app.focus, Focus::Editor);
    std::fs::remove_dir_all(dir).unwrap();
}

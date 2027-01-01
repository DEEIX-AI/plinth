//! 右键菜单与关闭标签的测试：文件树和标签栏菜单的目标与菜单项、重命名同步已打开文档、
//! 删除后标签的取舍、有未保存修改时的保存提示。

use super::*;

#[test]
fn closing_unsaved_tabs_asks_save_discard_or_cancel() {
    let dir = search_folder("closing");
    let mut app = app_with(&dir, false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let main = root.join("src/main.rs");
    let original = std::fs::read_to_string(&main).unwrap();
    app.open_path(&main);
    app.run(Command::Insert("// x\n".into()));

    // 取消：标签和修改都保留。
    app.close_tab(0);
    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(app.closing.prompt.as_ref().unwrap().dirty.len(), 1);
    app.answer_save_prompt(SaveChoice::Cancel);
    assert!(app.closing.prompt.is_none());
    assert!(app.editor.active().unwrap().is_dirty());

    // 不保存：关闭标签，磁盘上的文件保持原样。
    app.close_tab(0);
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(app.editor.documents.is_empty());
    assert_eq!(std::fs::read_to_string(&main).unwrap(), original);

    // ⇧⌘T 重新打开，光标回到关闭时的位置。
    app.reopen_closed();
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(main.as_path())
    );
    assert_eq!(app.editor.active().unwrap().selection.head, 5);
    assert!(app.history.closed.is_empty());

    // 保存：先保存，再关闭。
    app.run(Command::Insert("// y\n".into()));
    app.close_tab(0);
    app.answer_save_prompt(SaveChoice::Save);
    assert!(app.editor.documents.is_empty());
    assert!(std::fs::read_to_string(&main).unwrap().contains("// y"));

    // 未命名的文档：先弹出「另存为」，在面板上取消则不关闭任何标签。
    app.new_file();
    app.run(Command::Insert("draft".into()));
    let id = app.editor.active().unwrap().id;
    app.close_tab(0);
    app.answer_save_prompt(SaveChoice::Save);
    assert!(app.closing.continuation.is_some());
    app.on_picked(Pick::SaveAs(id), None);
    assert!(app.closing.continuation.is_none());
    assert_eq!(app.editor.documents.len(), 1);

    // 再次关闭并这次选定保存位置：文件写入磁盘，标签关闭。
    app.close_tab(0);
    app.answer_save_prompt(SaveChoice::Save);
    let draft = root.join("draft.txt");
    app.on_picked(Pick::SaveAs(id), Some(draft.clone()));
    assert_eq!(std::fs::read_to_string(&draft).unwrap(), "draft");
    assert!(app.editor.documents.is_empty());

    // 一次关闭多个标签：没有修改的直接关闭，有修改的合并成一次询问。
    app.open_path(&root.join("Cargo.toml"));
    app.open_path(&root.join("a.txt"));
    app.run(Command::Insert("1".into()));
    app.open_path(&main);
    app.run(Command::Insert("2".into()));
    let ids: Vec<_> = app.editor.documents.iter().map(|d| d.id).collect();
    app.close_tabs(ids);
    assert_eq!(app.editor.documents.len(), 2);
    assert_eq!(app.closing.prompt.as_ref().unwrap().dirty.len(), 2);
    // 提示框已显示时再请求关闭，不会再次询问。
    app.request_quit();
    assert_eq!(app.closing.prompt.as_ref().unwrap().dirty.len(), 2);
    app.answer_save_prompt(SaveChoice::Cancel);

    // 退出：有修改时先询问，选择不保存则直接退出；没有修改时不询问，直接退出。
    app.request_quit();
    assert!(!app.closing.quit_requested);
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(app.closing.quit_requested);
    let mut clean = app_with(&dir, false);
    clean.request_quit();
    assert!(clean.closing.quit_requested && clean.closing.prompt.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tree_context_menu_targets_the_clicked_row() {
    let dir = search_folder("ctx-tree");
    let mut app = app_with(&dir.join("Cargo.toml"), false);
    app.trash = delete_for_test;
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    // 在文件上右键：先选中该文件，菜单中没有「在目录中查找」。
    let cargo = row_of(&app, "Cargo.toml");
    let at = tree_row_center(&app, cargo);
    right_click(&mut app, at);
    assert_eq!(app.editor.workspace.as_ref().unwrap().selected, Some(cargo));
    assert_eq!(app.focus, Focus::Tree);
    let commands = menu_commands(&app);
    assert!(commands.contains(&(MenuCommand::Rename, true)));
    assert!(
        !commands
            .iter()
            .any(|(c, _)| *c == MenuCommand::FindInFolder)
    );

    app.run_menu_command(MenuCommand::CopyRelativePath);
    assert_eq!(app.clipboard.copied.as_deref(), Some("Cargo.toml"));
    assert!(app.overlays.context_menu.is_none());

    // 在空白处右键：目标是根目录，不能重命名，也不能删除。
    let below = app.layout.tree.bottom() - 10.0;
    let at = (app.layout.tree.x + 80.0, below);
    right_click(&mut app, at);
    assert_eq!(app.editor.workspace.as_ref().unwrap().selected, None);
    let commands = menu_commands(&app);
    assert!(!commands.iter().any(|(c, _)| *c == MenuCommand::Delete));
    app.run_menu_command(MenuCommand::CopyPath);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some(root.to_str().unwrap())
    );
    // 菜单已经使用过，再次执行菜单命令不产生任何效果。
    app.run_menu_command(MenuCommand::Delete);
    assert!(root.is_dir());

    // 在 `src` 上「新建文件」：输入行插入到 `src` 的子树中。
    let src = row_of(&app, "src");
    let at = tree_row_center(&app, src);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::NewFile);
    let entry = app.panels.name_input.as_ref().unwrap();
    assert_eq!(entry.dir, root.join("src"));
    app.close_name_input();

    // 在 `src` 上「在目录中查找」：全局搜索的范围限定为 `./src`。
    let src = row_of(&app, "src");
    let at = tree_row_center(&app, src);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::FindInFolder);
    assert_eq!(app.panels.sidebar.view, SidebarView::Search);
    assert_eq!(app.panels.global.include.text(), "./src");
    assert!(app.panels.global.details_open);
    assert_eq!(app.focus, Focus::GlobalQuery);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn notebook_new_file_suggests_the_next_unused_name_without_creating_it() {
    let dir = sample_folder("notebook-untitled-name");
    std::fs::write(dir.join("Untitled.md"), "Keep this note.").unwrap();
    std::fs::create_dir(dir.join("Untitled 1.md")).unwrap();
    std::fs::write(dir.join("Untitled 3.md"), "").unwrap();
    std::fs::write(dir.join("src/Zebra.md"), "").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&dir);
    app.open_path(&dir.join("Untitled.md"));
    paint(&mut app);
    let active = app.editor.active().unwrap().id;
    let pending = dir.join("Untitled 2.md");
    let next = row_of(&app, "Untitled 3.md");

    for confirm in [false, true] {
        let blank = (app.layout.tree.x + 20.0, app.layout.tree.bottom() - 10.0);
        right_click(&mut app, blank);
        app.run_menu_command(MenuCommand::NewFile);
        let input = app.panels.name_input.as_ref().unwrap();
        assert_eq!(
            input.index, next,
            "the input belongs immediately before Untitled 3.md"
        );
        let field = &input.field;
        assert_eq!(field.text(), "Untitled 2.md");
        assert_eq!(field.selected_text(), "Untitled 2");
        assert!(!pending.exists());
        assert_eq!(app.editor.active().unwrap().id, active);
        if confirm {
            app.submit_name_input();
        } else {
            app.close_name_input();
            assert!(!pending.exists());
        }
    }

    let current = app.editor.active().unwrap().path.as_deref().unwrap();
    assert_eq!(
        current,
        plinth_config::files::canonicalize(&pending).unwrap()
    );
    assert_eq!(row_of(&app, "Untitled 2.md"), next);
    assert_eq!(
        std::fs::read_to_string(dir.join("Untitled.md")).unwrap(),
        "Keep this note."
    );

    paint(&mut app);
    let src = row_of(&app, "src");
    let at = tree_row_center(&app, src);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::NewFile);
    let input = app.panels.name_input.as_ref().unwrap();
    assert_eq!(input.field.text(), "Untitled.md");
    let ws = app.editor.workspace.as_ref().unwrap();
    assert!(ws.rows()[src].expanded);
    assert_eq!(Some(input.index), ws.row_of(&input.dir.join("Zebra.md")));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rename_in_the_tree_moves_open_documents() {
    use crate::app::dialog::FormKind;
    use plinth_editor::EntryKind;
    use plinth_i18n::t;
    use winit::keyboard::{Key, NamedKey};

    let dir = search_folder("ctx-rename");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    // 先修改内容，用于验证重命名之后修改仍然保留。
    app.run(Command::Insert("// x\n".into()));
    assert!(app.editor.active().unwrap().is_dirty());

    // 右键文件 → 重命名：在可见文件树中原地打开输入框，填入原来的名字，选中扩展名之前的部分。
    let main = row_of(&app, "main.rs");
    let rows_before = app.editor.workspace.as_ref().unwrap().rows().len();
    let at = tree_row_center(&app, main);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::Rename);
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(app.focus, Focus::Prompt);
    let input = app.panels.name_input.as_ref().unwrap();
    assert_eq!(
        input.renaming.as_deref(),
        Some(root.join("src/main.rs").as_path())
    );
    assert_eq!(input.index, main);
    assert_eq!(input.field.text(), "main.rs");
    assert_eq!(input.field.selected_text(), "main");
    assert_eq!(app.inserted_row(), None);
    paint(&mut app);
    // 重命名期间文件树本身不变。
    assert_eq!(
        app.editor.workspace.as_ref().unwrap().rows().len(),
        rows_before
    );

    // 空白或纯空格名称：回车直接取消原地重命名，不改动文件。
    app.edit_field(|f| {
        f.select_all();
        f.insert("   ")
    });
    app.submit_name_input();
    assert!(app.panels.name_input.is_none());
    assert_eq!(app.focus, Focus::Tree);
    assert!(root.join("src/main.rs").is_file());

    // 重新打开原地重命名，输入非法名称：保留输入行并显示原因；继续编辑清除错误。
    app.start_rename(&root.join("src/main.rs"));
    app.edit_field(|f| {
        f.select_all();
        f.insert("a/b.rs")
    });
    app.submit_name_input();
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().error.as_deref(),
        Some(t!("workspace-tree-invalid-name"))
    );

    // 继续编辑输入框：上一次的错误提示随之清除。
    app.edit_field(|f| {
        f.select_all();
        f.insert("config.rs")
    });
    assert_eq!(app.panels.name_input.as_ref().unwrap().error, None);

    // 名称已存在：保留输入行，并显示原因。
    app.submit_name_input();
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().error.as_deref(),
        Some(t!("workspace-tree-name-taken"))
    );

    // 换用新名称：回车提交，磁盘文件改名，标签路径同步更新，未保存的修改仍然保留。
    app.edit_field(|f| {
        f.select_all();
        f.insert("app.rs")
    });
    app.submit_name_input();
    assert!(app.panels.name_input.is_none());
    assert!(root.join("src/app.rs").is_file() && !root.join("src/main.rs").exists());
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(root.join("src/app.rs").as_path()));
    assert!(doc.is_dirty());
    assert_eq!(app.focus, Focus::Tree);

    // 目录原地重命名：选中完整名称，提交后已打开文件路径同步更新。
    let src = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().selected = Some(src);
    app.focus = Focus::Tree;
    app.start_rename(&root.join("src"));
    let dir_input = app.panels.name_input.as_ref().unwrap();
    assert_eq!(
        dir_input.renaming.as_deref(),
        Some(root.join("src").as_path())
    );
    assert_eq!(dir_input.field.selected_text(), "src");
    app.edit_field(|f| {
        f.select_all();
        f.insert("lib")
    });
    app.submit_name_input();
    assert!(app.panels.name_input.is_none());
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(root.join("lib/app.rs").as_path()));
    assert_eq!(app.focus, Focus::Tree);

    // 名称未变直接提交：关闭输入行，不报错也不改动磁盘。
    app.start_rename(&root.join("Cargo.toml"));
    app.submit_name_input();
    assert!(app.panels.name_input.is_none());
    assert!(root.join("Cargo.toml").is_file());

    // Esc / 点击树外部（切换焦点关闭输入）放弃：不做任何修改并还原焦点。
    app.start_rename(&root.join("Cargo.toml"));
    app.edit_field(|f| {
        f.select_all();
        f.insert("Other.toml")
    });
    app.close_name_input();
    assert!(app.panels.name_input.is_none());
    assert!(root.join("Cargo.toml").is_file() && !root.join("Other.toml").exists());

    // 侧栏折叠隐藏时：回退到重命名对话框。
    app.panels.sidebar.visible = false;
    app.start_rename(&root.join("Cargo.toml"));
    assert_eq!(app.focus, Focus::Dialog);
    let dialog = app.overlays.form_dialog.as_ref().unwrap();
    assert_eq!(
        dialog.kind,
        FormKind::RenameEntry {
            path: root.join("Cargo.toml"),
            kind: EntryKind::File,
        }
    );
    app.close_form_dialog();
    app.panels.sidebar.visible = true;
    paint(&mut app);

    // 焦点在编辑区且文件所在目录已折叠时：仍能打开改名对话框，改名后焦点回到编辑区。
    let lib = row_of(&app, "lib");
    app.editor.workspace.as_mut().unwrap().toggle(lib);
    assert_eq!(
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .row_of(&root.join("lib/app.rs")),
        None
    );
    app.focus = Focus::Editor;
    assert!(app.run_action(crate::keymap::Action::RenameFile));
    assert_eq!(app.focus, Focus::Dialog);
    app.edit_field(|f| {
        f.select_all();
        f.insert("entry.rs")
    });
    assert!(app.dialog_key(&Key::Named(NamedKey::Enter), "", false));
    assert!(app.overlays.form_dialog.is_none());
    assert_eq!(app.focus, Focus::Editor);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(root.join("lib/entry.rs").as_path())
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delete_from_the_tree_closes_clean_tabs_and_keeps_dirty_ones() {
    let dir = search_folder("ctx-delete");
    let mut app = app_with(&dir, false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.open_path(&dir.join("src/main.rs"));
    app.trash = delete_for_test;
    app.open_path(&dir.join("src/config.rs"));
    app.run(Command::Insert("// x\n".into()));
    app.open_path(&dir.join("Cargo.toml"));
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();

    // 删除目录 `src`：没有修改的 `main.rs` 关闭，有修改的 `config.rs` 保留。
    let src = row_of(&app, "src");
    let at = tree_row_center(&app, src);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::Delete);
    assert!(app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
        false
    ));
    assert!(!root.join("src").exists());
    let names: Vec<String> = app
        .editor
        .documents
        .iter()
        .map(|d| d.name().into_owned())
        .collect();
    assert_eq!(names, ["config.rs", "Cargo.toml"]);
    assert!(
        app.status
            .message
            .as_deref()
            .is_some_and(|m| m.contains(&format!("已移到{}", super::trash_name())))
    );
    // 选中原位置上的行（即原先排在 `src` 之后的那一行）。
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(ws.selected, Some(src));
    assert_eq!(ws.selected_entry().unwrap().name, ws.rows()[src].name);

    // 保留的 `config.rs` 仍可恢复。只有确认重建后才创建已删除的目录。
    let config = app.editor.documents[0].id;
    assert!(!app.save_document(config, None));
    assert!(!root.join("src").exists());
    app.recreate_deleted(config);
    assert!(root.join("src/config.rs").is_file());
    assert!(
        std::fs::read_to_string(root.join("src/config.rs"))
            .unwrap()
            .starts_with("// x\n")
    );

    // 焦点在文件树时按 ⌘⌫ 走同一流程；根目录本身不能删除。
    app.ask_delete(&root);
    assert!(root.is_dir());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tab_context_menu_closes_others_right_and_saved() {
    let dir = search_folder("ctx-tabs");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    app.open_path(&dir.join("src/config.rs"));
    app.open_path(&dir.join("Cargo.toml"));
    app.new_file();
    paint(&mut app);
    let names = |app: &App| -> Vec<String> {
        app.editor
            .documents
            .iter()
            .map(|d| d.name().into_owned())
            .collect()
    };
    let tab = |app: &App, i: usize| {
        let rect = app.hits.tabs.iter().find(|h| h.index == i).unwrap().tab;
        (rect.x + 20.0, rect.y + rect.h / 2.0)
    };

    // 未命名的标签：与路径相关的菜单项都置灰。
    let at = tab(&app, 3);
    right_click(&mut app, at);
    let commands = menu_commands(&app);
    assert!(commands.contains(&(MenuCommand::CopyPath, false)));
    assert!(commands.contains(&(MenuCommand::CloseRight, false)));
    app.run_menu_command(MenuCommand::CopyPath);
    assert!(app.clipboard.copied.is_none());

    // 在 `config.rs` 上「关闭右侧」：右侧的两个标签关闭。
    let at = tab(&app, 1);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::CloseRight);
    assert_eq!(names(&app), ["main.rs", "config.rs"]);

    // 有未保存修改的标签不会被「关闭其他」直接关闭，而是弹出保存提示。
    app.activate_tab(0);
    app.run(Command::Insert("// x\n".into()));
    paint(&mut app);
    let at = tab(&app, 1);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::CloseOthers);
    assert_eq!(names(&app), ["main.rs", "config.rs"]);
    assert_eq!(app.closing.prompt.as_ref().unwrap().dirty.len(), 1);
    app.answer_save_prompt(SaveChoice::Cancel);

    // 「关闭已保存」只保留有未保存修改的标签。
    paint(&mut app);
    let at = tab(&app, 0);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::CloseSaved);
    assert_eq!(names(&app), ["main.rs"]);

    // 「在文件树中显示」：侧栏切回文件树，并选中该文件。
    app.set_sidebar_view(SidebarView::Search);
    paint(&mut app);
    let at = tab(&app, 0);
    right_click(&mut app, at);
    app.run_menu_command(MenuCommand::RevealInTree);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    let ws = app.editor.workspace.as_ref().unwrap();
    assert_eq!(ws.selected_entry().unwrap().name, "main.rs");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 二进制文件「以文本打开」以后，编码菜单里「通过编码重新打开」的各项可用，选了 UTF-16 LE 就按它
/// 显示，不再只读。
#[test]
fn a_binary_file_can_be_reopened_with_an_encoding() {
    use crate::app::PlaceholderAction;
    use crate::app::status::status_bar::StatusItem;
    use plinth_editor::Encoding;
    use plinth_editor::encoding::CHOICES;
    let dir = sample_folder("reopen-binary-menu");
    let path = dir.join("wide.txt");
    let wide: Vec<u8> = "中文 ok\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&path, wide).unwrap();
    let mut app = app_with(&path, false);
    app.run_placeholder_action(PlaceholderAction::OpenAsText);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.encoding, Encoding::Binary);
    let id = doc.id;

    paint(&mut app);
    app.open_status_menu(StatusItem::Encoding);
    let reopen = (menu_commands(&app).into_iter())
        .filter(|(command, _)| matches!(command, MenuCommand::ReopenEncoding(_)));
    assert!(reopen.into_iter().all(|(_, enabled)| enabled));
    app.overlays.context_menu = None;

    let le = (CHOICES.iter())
        .position(|(e, _)| *e == Encoding::Utf16Le)
        .unwrap();
    app.run_status_command(MenuCommand::ReopenEncoding(le), id);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.encoding, Encoding::Utf16Le);
    assert_eq!(doc.text().rope().unwrap().to_string(), "中文 ok\n");
    assert!(doc.readonly_reason().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// `#230`：侧栏底部工作目录弹出菜单中，其余目录行仅在悬停时显现右侧关闭按钮，
/// 点击后从常用工作目录列表移除并保持弹出菜单开启，且不删除磁盘目录。
#[test]
fn notebook_workspace_popup_shows_hover_close_and_removes_unused_folder() {
    let base = search_folder("notebook-menu-close");
    let current = base.join("current");
    let folder_a = base.join("folder_a");
    let folder_b = base.join("folder_b");
    for d in [&current, &folder_a, &folder_b] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("note.md"), "# Note\n").unwrap();
    }

    let mut app = app_with(&current.join("note.md"), false);
    app.state.notebook_workspaces = vec![folder_a.clone(), folder_b.clone()];
    app.state.pinned_folders = vec![folder_a.clone()];
    paint(&mut app);

    let btn = app.panels.sidebar.navigation.folder_menu;
    app.open_notebook_workspaces((btn.x + 8.0, btn.y - 4.0));
    paint(&mut app);

    let current_root = app
        .editor
        .root()
        .expect("active library root")
        .to_path_buf();
    let (idx_current, idx_a) = {
        let target = &app
            .overlays
            .context_menu
            .as_ref()
            .expect("notebook menu open")
            .target;
        let crate::app::MenuTarget::NotebookWorkspaces { items } = target else {
            panic!("expected NotebookWorkspaces target");
        };
        let cur = items
            .iter()
            .position(|item| item.path == current_root)
            .expect("current workspace present");
        let a = items
            .iter()
            .position(|item| item.path == folder_a)
            .expect("folder_a workspace present");
        (cur, a)
    };

    let find_row = |app: &App, cmd_idx: usize| {
        let popup = app.popup().expect("notebook workspace popup open");
        let entries = &app.overlays.context_menu.as_ref().unwrap().entries;
        popup.levels[0]
            .rows
            .iter()
            .position(|row| {
                matches!(
                    row,
                    crate::app::PopupRow::Item { tag, .. }
                        if crate::app::MenuEntry::command_at(entries, *tag)
                            == Some(MenuCommand::SwitchNotebookWorkspace(cmd_idx))
                )
            })
            .expect("workspace row present")
    };

    let popup = app.popup().expect("notebook workspace popup open");
    assert!(
        popup.levels[0]
            .hits
            .rect_of(&crate::app::PopupHit::RemoveWorkspace(idx_a))
            .is_none(),
        "close button stays hidden before row hover"
    );

    // 悬停当前激活工作区行，不得显现关闭按钮。
    let row_cur = find_row(&app, idx_current);
    let cur_rect = popup.levels[0].row_rects[row_cur];
    app.on_mouse_move(cur_rect.x + 24.0, cur_rect.y + cur_rect.h / 2.0);
    paint(&mut app);
    assert!(
        app.popup().expect("popup open").levels[0]
            .hits
            .rect_of(&crate::app::PopupHit::RemoveWorkspace(idx_current))
            .is_none(),
        "active workspace row must not reveal a remove close button"
    );

    // 找到 `folder_a`（`SwitchNotebookWorkspace(idx_a)`）所在行，将指针移至该行内部后重绘。
    let row_a = find_row(&app, idx_a);
    let row_rect = app.popup().expect("popup").levels[0].row_rects[row_a];
    app.on_mouse_move(row_rect.x + 24.0, row_rect.y + row_rect.h / 2.0);
    paint(&mut app);

    let close_rect = app.popup().expect("popup still open").levels[0]
        .hits
        .rect_of(&crate::app::PopupHit::RemoveWorkspace(idx_a))
        .expect("close button reveals on hovered folder row");

    app.on_mouse_move(
        close_rect.x + close_rect.w / 2.0,
        close_rect.y + close_rect.h / 2.0,
    );
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);

    assert!(!app.state.notebook_workspaces.contains(&folder_a));
    assert!(app.state.notebook_workspaces.contains(&folder_b));
    assert!(
        folder_a.is_dir(),
        "removing workspace entry must not delete disk directory"
    );

    let target = &app
        .overlays
        .context_menu
        .as_ref()
        .expect("popup stays open")
        .target;
    let crate::app::MenuTarget::NotebookWorkspaces { items } = target else {
        panic!("expected NotebookWorkspaces target");
    };
    let rows = &app.popup().unwrap().levels[0].rows;
    for (row, item) in rows.iter().zip(items) {
        let root = &item.path;
        let PopupRow::Item { label, checked, .. } = row else {
            panic!("missing row")
        };
        assert_eq!(
            label.tooltip.as_deref(),
            Some(plinth_editor::display_path(root, None).as_str())
        );
        assert_eq!(*checked, root == &current_root);
    }
    assert!(!items.iter().any(|item| item.path == folder_a));
    assert!(items.iter().any(|item| item.path == folder_b));

    let _ = std::fs::remove_dir_all(&base);
}

/// 验证级联子菜单开启后，`SafePolygon` 安全走廊允许从触发行斜向移向子菜单而不误收起，
/// 而一旦垂直移往同级兄弟行则立即退出保护区并切换悬停行。
#[test]
fn popup_submenu_safe_polygon_protects_diagonal_move_only() {
    let dir = search_folder("popup-submenu-safepolygon");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nhello\n").unwrap();
    let mut app = app_with(&note, false);
    paint(&mut app);

    // 打开桌面主菜单（内含「文件」「编辑」等纵向相邻的级联子菜单触发行）。
    app.open_context_menu(MenuTarget::AppMenu, (40.0, 40.0));
    paint(&mut app);

    let (sub_idx, sib_idx, sub_rect, sibling_rect) = {
        let popup = app.popup().expect("app popup open");
        let level0 = &popup.levels[0];
        let sub_idx = level0
            .rows
            .iter()
            .position(|r| matches!(r, crate::app::PopupRow::Submenu { .. }))
            .expect("app menu has submenu row");
        let sib_idx = ((sub_idx + 1)..level0.rows.len())
            .find(|&i| level0.rows[i].selectable())
            .expect("selectable sibling row below submenu");
        (
            sub_idx,
            sib_idx,
            level0.row_rects[sub_idx],
            level0.row_rects[sib_idx],
        )
    };

    // 悬停在子菜单触发行中左区，展开二级子菜单并绘制一次记录其 rect。
    let origin_x = sub_rect.x + sub_rect.w * 0.45;
    let origin_y = sub_rect.y + sub_rect.h / 2.0;
    app.on_mouse_move(origin_x, origin_y);
    paint(&mut app);

    let child_rect = app.popup().expect("popup").levels[1].rect;
    assert!(child_rect.w > 0.0);
    assert_eq!(app.popup().expect("popup").levels[1].parent, Some(sub_idx));

    // 从触发行起点斜向滑向子菜单，中间经过 sibling 行内部：SafePolygon 保持原二级子菜单不切换。
    let diag_x = if child_rect.x >= sub_rect.x {
        (origin_x + child_rect.x) / 2.0
    } else {
        (origin_x + child_rect.right()) / 2.0
    }
    .clamp(sibling_rect.x + 4.0, sibling_rect.right() - 4.0);
    let sibling_y = sibling_rect.y + sibling_rect.h / 2.0;
    app.on_mouse_move(diag_x, sibling_y);
    assert_eq!(
        app.popup()
            .expect("popup")
            .levels
            .get(1)
            .and_then(|l| l.parent),
        Some(sub_idx),
        "diagonal glide into child submenu must keep original submenu open"
    );

    // 先回到触发行重置锚点，再保持 X 不变垂直向下移到兄弟行：不在三角形内，立即切离原子菜单。
    app.on_mouse_move(origin_x, origin_y);
    app.on_mouse_move(origin_x, sibling_y);
    assert_ne!(
        app.popup()
            .expect("popup")
            .levels
            .get(1)
            .and_then(|l| l.parent),
        Some(sub_idx),
        "vertical move onto sibling row must collapse or switch away from previous submenu"
    );
    assert_eq!(app.popup().expect("popup").levels[0].hover, Some(sib_idx));

    let _ = std::fs::remove_dir_all(&dir);
}

/// 验证浮动自动唤出侧栏（peek sheet）开启时，位于 `layout.sidebar` 内的指针会屏蔽下层
/// 编辑器/顶栏宽裁剪区域悬停，而保留侧栏内部按钮及 `sidebar_button` 的正常悬停。
#[test]
fn peek_sheet_suppresses_underlying_chrome_hover_outside_sheet_only() {
    let dir = search_folder("peek-sheet-occlusion");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nhello\n").unwrap();
    let mut app = app_with(&note, false);
    paint(&mut app);

    app.panels.sidebar.visible = false;
    app.panels.sidebar.peek = true;
    app.layout.sidebar = plinth_render::Rect::new(8.0, 8.0, 250.0, 500.0);
    app.layout.sidebar_button = plinth_render::Rect::new(14.0, 14.0, 28.0, 28.0);

    // 指针落在 peek sheet 内部：底层宽裁剪区的悬停必须被屏蔽，而侧栏内部与开关按钮保留悬停。
    let inner = plinth_render::Rect::new(20.0, 90.0, 180.0, 28.0);
    let underlying = plinth_render::Rect::new(0.0, 0.0, 600.0, 160.0);
    app.on_mouse_move(100.0, 100.0);
    assert!(
        !app.shell_hovered(underlying, app.layout.window),
        "peek sheet must block hover on underlying window-clipped chrome"
    );
    assert!(
        app.shell_hovered(inner, app.layout.sidebar),
        "peek sheet must allow hover on controls clipped inside sidebar"
    );

    let sb = app.layout.sidebar_button;
    app.on_mouse_move(sb.x + sb.w / 2.0, sb.y + sb.h / 2.0);
    assert!(
        app.shell_hovered(sb, app.layout.window),
        "peek sheet must keep sidebar_button hoverable"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 验证提示框在鼠标悬停移动时通过 [`crate::ui::LaidOut::repaint_with_input`] 直接复用布局缓存，
/// 仅在勾选状态等布局关键字段变化时才重新运行 Taffy 布局。
#[test]
fn alert_caches_laid_out_across_hover_and_rebuilds_on_checkbox_toggle() {
    use crate::app::{AlertButton, AlertPart};

    let dir = search_folder("alert-laidout-cache");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nhello\n").unwrap();
    let mut app = app_with(&note, false);
    paint(&mut app);

    assert!(app.present_alert(
        "Unsaved changes",
        "Discard edits?",
        vec![AlertButton::new("Discard"), AlertButton::cancel("Cancel"),],
        Some(("Don't ask again", false)),
        |_, _| None,
    ));

    // 第 1 帧首次构造布局缓存。
    paint(&mut app);
    let builds_after_frame1 = app.overlays.alert.as_ref().unwrap().layout_builds;
    assert_eq!(builds_after_frame1, 1);

    let btn0 = app
        .overlays
        .alert
        .as_ref()
        .unwrap()
        .hits
        .rect_of(&AlertPart::Button(0))
        .expect("alert primary button hit registered");
    let check_rect = app
        .overlays
        .alert
        .as_ref()
        .unwrap()
        .hits
        .rect_of(&AlertPart::Checkbox)
        .expect("alert checkbox hit registered");

    // 第 2 帧指针悬停到按钮：复用已有 LaidOut，不得触发二次 Taffy 布局。
    app.on_mouse_move(btn0.x + btn0.w * 0.5, btn0.y + btn0.h * 0.5);
    paint(&mut app);
    assert_eq!(
        app.overlays.alert.as_ref().unwrap().layout_builds,
        1,
        "hover repaint must reuse cached LaidOut without relayout"
    );
    assert_eq!(
        app.overlays
            .alert
            .as_ref()
            .unwrap()
            .hits
            .rect_of(&AlertPart::Button(0)),
        Some(btn0)
    );

    // 点击勾选框改变 checked 状态：缓存键失效，触发重建。
    app.on_mouse_move(
        check_rect.x + check_rect.w * 0.5,
        check_rect.y + check_rect.h * 0.5,
    );
    app.on_mouse_down(MouseButton::Left);
    assert!(app.overlays.alert.as_ref().unwrap().checked);
    paint(&mut app);
    assert_eq!(
        app.overlays.alert.as_ref().unwrap().layout_builds,
        2,
        "checkbox state change should rebuild alert LaidOut once"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn confirm_dialogs_support_dont_ask_and_reset_warnings() {
    use crate::layout::Setting;
    use plinth_i18n::t;
    use winit::keyboard::{Key, NamedKey};

    let dir = search_folder("confirm-dont-ask");
    let root = dir.join("work");
    std::fs::create_dir_all(&root).unwrap();
    let keep = root.join("keep.md");
    let remove = root.join("remove.md");
    std::fs::write(&keep, "# Keep\n").unwrap();
    std::fs::write(&remove, "# Remove\n").unwrap();

    let mut app = app_with(&root, false);
    app.config.confirm_close = Some(true);
    app.config.confirm_delete = Some(true);
    app.config.terminal_confirm_close = Some(true);

    // 1. 勾选后修改默认去向，确认仍应使用弹窗中承诺的工作区回收站。
    let folder = app.editor.workspace.as_ref().unwrap().root.clone();
    app.config.trash_destination = Some(plinth_config::TrashDestination::WorkspaceTrash);
    app.ask_delete(&folder.join("keep.md"));
    assert_eq!(
        app.overlays.alert.as_ref().unwrap().suppression.as_deref(),
        Some(t!("common-dont-ask"))
    );
    assert!(app.alert_key(&Key::Named(NamedKey::Space), false));
    app.config.trash_destination = Some(plinth_config::TrashDestination::Permanent);
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert!(root.join(".trash/keep.md").exists());
    assert_eq!(app.config.confirm_delete, Some(false));
    app.ask_delete(&folder.join("remove.md"));
    assert!(app.overlays.alert.as_ref().unwrap().suppression.is_none());
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert!(remove.exists());

    // 2. 关闭窗口确认：显示「不再询问」；勾选后点取消不应修改设置。
    app.request_close_window();
    let alert = app
        .overlays
        .alert
        .as_ref()
        .expect("close confirmation alert shown");
    assert_eq!(alert.suppression.as_deref(), Some(t!("common-dont-ask")));
    assert!(!alert.checked);
    assert!(app.alert_key(&Key::Named(NamedKey::Space), false));
    assert!(app.overlays.alert.as_ref().unwrap().checked);
    assert!(app.alert_key(&Key::Named(NamedKey::Escape), false));
    assert!(app.overlays.alert.is_none());
    assert_eq!(app.config.confirm_close, Some(true));

    // 勾选「不再询问」并确认后，持久化关闭该确认。
    app.request_close_window();
    assert!(app.alert_key(&Key::Named(NamedKey::Space), false));
    assert!(app.alert_key(&Key::Named(NamedKey::Enter), false));
    assert_eq!(app.config.confirm_close, Some(false));

    // 3. 终端关闭/退出确认：取消不改设置，确认且勾选「不再询问」关闭 terminal.confirmClose。
    app.handle_event(
        TerminalEvent::Quit {
            decision: ConfirmDecision::Cancel,
            ask: AskAgain::No,
        }
        .into(),
    );
    assert_eq!(app.config.terminal_confirm_close, Some(true));
    app.handle_event(
        TerminalEvent::Quit {
            decision: ConfirmDecision::Confirm,
            ask: AskAgain::No,
        }
        .into(),
    );
    assert_eq!(app.config.terminal_confirm_close, Some(false));

    app.config.terminal_confirm_close = Some(true);
    app.handle_event(
        TerminalEvent::Close {
            id: 999,
            scope: TerminalCloseScope::PaneOnly,
            ask: AskAgain::No,
        }
        .into(),
    );
    assert_eq!(app.config.terminal_confirm_close, Some(false));

    // 4. 设置中的「重置所有警告」恢复已抑制的确认提示。
    app.config.confirm_drag_and_drop = Some(false);
    app.config.markdown_drop_file_action = Some(plinth_config::DropFileAction::Open);
    app.settings_open_menu(Setting::ResetWarnings);
    assert_eq!(app.config.confirm_delete, None);
    assert_eq!(app.config.terminal_confirm_close, None);
    assert_eq!(app.config.confirm_drag_and_drop, None);
    assert_eq!(app.config.markdown_drop_file_action, None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_rename_replaces_selected_stem_immediately_including_ime_preedit() {
    use crate::app::input::keyboard::KeyPress;
    use winit::event::{ElementState, Ime};
    use winit::keyboard::{Key, KeyLocation, PhysicalKey};

    let dir = search_folder("rename-ime-replace");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("very-long-original-file-name.md"), "# Long\n").unwrap();
    std::fs::write(work.join("旧名.md"), "# Short\n").unwrap();

    let mut app = app_with(&work, false);
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let long_file = root.join("very-long-original-file-name.md");
    let short_file = root.join("旧名.md");

    // 1. 重命名长文件名：进入后选中主名，组字时从选区起点视觉替换（不再拼在旧名后面）。
    app.start_rename(&long_file);
    assert_eq!(app.focus, Focus::Prompt);
    {
        let input = app.panels.name_input.as_ref().unwrap();
        assert_eq!(input.field.text(), "very-long-original-file-name.md");
        assert_eq!(input.field.selected_text(), "very-long-original-file-name");
    }
    paint(&mut app);
    let initial_ime_x = app
        .ime
        .cursor
        .expect("focused rename field reports IME rect")
        .x;
    let field_left = app.panels.name_input.as_ref().unwrap().field.view.area.x;

    app.on_ime(Ime::Preedit("a".into(), Some((1, 1))));
    paint(&mut app);
    let preedit_ime_x = app
        .ime
        .cursor
        .expect("composing rename field reports IME rect")
        .x;
    assert!(
        preedit_ime_x < initial_ime_x - 40.0,
        "IME preedit should visually replace the selected stem near field start (field_left={field_left}, preedit_x={preedit_ime_x}, initial_x={initial_ime_x})"
    );
    assert!(
        preedit_ime_x >= field_left,
        "preedit cursor should stay inside field area (field_left={field_left}, preedit_x={preedit_ime_x})"
    );
    // 取消组字后，原始主名仍保持选中。
    app.on_ime(Ime::Preedit(String::new(), None));
    paint(&mut app);
    assert_eq!(
        app.panels
            .name_input
            .as_ref()
            .unwrap()
            .field
            .selected_text(),
        "very-long-original-file-name"
    );

    // 输入法提交中文：直接替换主名并保留 `.md` 扩展名。
    app.on_ime(Ime::Preedit("xin".into(), Some((3, 3))));
    paint(&mut app);
    app.on_ime(Ime::Commit("新笔记".into()));
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().field.text(),
        "新笔记.md"
    );
    assert_eq!(
        app.panels
            .name_input
            .as_ref()
            .unwrap()
            .field
            .selected_text(),
        ""
    );
    app.close_name_input();

    // 2. 直接键入 ASCII 字符：同样立即替换选中的主名并保留 `.md`。
    app.start_rename(&short_file);
    let key = KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Character("n".into()),
        physical_key: PhysicalKey::Code(winit::keyboard::KeyCode::KeyN),
        location: KeyLocation::Standard,
        text: Some("n".into()),
        repeat: false,
    };
    app.on_key_press(&key, "n", None);
    assert_eq!(app.panels.name_input.as_ref().unwrap().field.text(), "n.md");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_rename_and_new_file_focus_tab_and_error_recovery() {
    use crate::app::input::keyboard::KeyPress;
    use crate::app::workspace::SidebarFileMode;
    use crate::layout::SidebarView;
    use winit::event::ElementState;
    use winit::keyboard::{Key, KeyCode, KeyLocation, NamedKey, PhysicalKey};

    let dir = search_folder("inline-naming-polish");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let main_path = root.join("src/main.rs");

    let named_key = |logical: NamedKey, physical: KeyCode| KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Named(logical),
        physical_key: PhysicalKey::Code(physical),
        location: KeyLocation::Standard,
        text: None,
        repeat: false,
    };

    // 1. 从编辑区发起内联重命名后按 Esc 取消：焦点回到编辑区。
    app.focus = Focus::Editor;
    app.start_rename(&main_path);
    assert_eq!(app.focus, Focus::Prompt);
    assert!(app.panels.name_input.is_some());
    app.on_key_press(&named_key(NamedKey::Escape, KeyCode::Escape), "", None);
    assert!(app.panels.name_input.is_none());
    assert_eq!(app.focus, Focus::Editor);

    // 2. 从编辑区发起内联重命名并回车确认：改名成功且焦点回到编辑区。
    app.focus = Focus::Editor;
    app.start_rename(&main_path);
    app.edit_field(|f| {
        f.select_all();
        f.insert("core.rs")
    });
    app.submit_name_input();
    assert!(app.panels.name_input.is_none());
    assert_eq!(app.focus, Focus::Editor);
    let core_path = root.join("src/core.rs");
    assert!(core_path.is_file());

    // 3. 在内联输入中按 Tab：直接提交并关闭输入框，不留下失焦幽灵输入行。
    app.focus = Focus::Tree;
    app.start_rename(&core_path);
    app.edit_field(|f| {
        f.select_all();
        f.insert("renamed.rs")
    });
    app.on_key_press(&named_key(NamedKey::Tab, KeyCode::Tab), "\t", None);
    assert!(app.panels.name_input.is_none());
    let renamed_path = root.join("src/renamed.rs");
    assert!(renamed_path.is_file());

    // 4. 输入重名触发错误后点击输入框外部：退出内联输入，不再卡死用户。
    app.start_rename(&renamed_path);
    app.edit_field(|f| {
        f.select_all();
        f.insert("config.rs")
    });
    app.submit_name_input();
    assert!(app.panels.name_input.as_ref().unwrap().error.is_some());
    paint(&mut app);
    let outside = (app.layout.editor.x + 40.0, app.layout.editor.y + 40.0);
    click(&mut app, outside);
    assert!(app.panels.name_input.is_none());
    assert!(renamed_path.is_file());

    // 5. 侧栏隐藏或停留在搜索/平铺模式时新建文件：自动展开侧栏并切回文件树视图。
    app.focus = Focus::Editor;
    app.panels.sidebar.visible = false;
    app.panels.sidebar.view = SidebarView::Search;
    app.panels.sidebar.file_mode = SidebarFileMode::FlatList;
    app.start_new_entry(false);
    assert!(app.panels.sidebar.visible);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert_eq!(app.panels.sidebar.file_mode, SidebarFileMode::Tree);
    assert!(app.panels.name_input.is_some());
    // 按 Esc 取消新建：同样恢复到触发前的编辑区焦点。
    app.on_key_press(&named_key(NamedKey::Escape, KeyCode::Escape), "", None);
    assert!(app.panels.name_input.is_none());
    assert_eq!(app.focus, Focus::Editor);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn notebook_new_file_respects_default_file_extension() {
    let dir = sample_folder("notebook-default-ext");
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.default_file_extension = Some(plinth_config::DefaultNoteExt::Markdown);
    app.open_path(&dir);
    paint(&mut app);

    app.start_new_entry(false);
    let input = app.panels.name_input.as_ref().unwrap();
    assert_eq!(input.field.text(), "Untitled.markdown");
    assert_eq!(input.field.selected_text(), "Untitled");

    // 输入无扩展名的自定义名称：提交时按配置的默认扩展名补齐。
    app.edit_field(|f| {
        f.select_all();
        f.insert("journal")
    });
    app.submit_name_input();
    assert!(app.panels.name_input.is_none());
    assert!(dir.join("journal.markdown").is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_naming_handles_collapsed_docs_search_scroll_sheet_and_right_click() {
    use crate::app::workspace::SidebarFileMode;
    use crate::layout::SidebarView;

    let dir = sample_folder("inline-naming-review");
    std::fs::write(dir.join("alpha.md"), "# Alpha\n").unwrap();
    std::fs::write(dir.join("beta.md"), "# Beta\n").unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&dir);
    app.open_path(&dir.join("alpha.md"));
    app.set_sidebar(true);
    app.panels.sidebar.motion = None;
    paint(&mut app);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let alpha = root.join("alpha.md");

    // 1. 处于平铺或大纲视图时发起重命名：回退到重命名对话框，避免打开不可见的内联输入框。
    app.panels.sidebar.file_mode = SidebarFileMode::Outline;
    app.relayout();
    paint(&mut app);
    app.start_rename(&alpha);
    assert!(app.panels.name_input.is_none());
    assert!(app.overlays.form_dialog.is_some());
    assert_eq!(app.focus, Focus::Dialog);
    app.close_form_dialog();

    // 2. 停留在搜索视图且不在文件树模式时新建文件：自动切回文件树并滚动，输入行落在可视区域内。
    app.panels.sidebar.view = SidebarView::Search;
    app.panels.sidebar.file_mode = SidebarFileMode::FlatList;
    app.relayout();
    assert_eq!(app.layout.tree.h, 0.0);
    app.start_new_entry(false);
    assert_eq!(app.panels.sidebar.view, SidebarView::Files);
    assert_eq!(app.panels.sidebar.file_mode, SidebarFileMode::Tree);
    assert!(app.layout.tree.h > 0.0);
    assert!(
        app.name_input_rect().is_some(),
        "new entry input row should remain visible after switching from Search"
    );

    // 3. 报错态下右键点击输入框外部：与左键一致直接放弃关闭，不残留报错输入行。
    app.edit_field(|f| {
        f.select_all();
        f.insert("beta.md")
    });
    app.submit_name_input();
    assert!(app.panels.name_input.as_ref().unwrap().error.is_some());
    paint(&mut app);
    let outside = (app.layout.editor.x + 40.0, app.layout.editor.y + 40.0);
    right_click(&mut app, outside);
    assert!(app.panels.name_input.is_none());
    app.overlays.context_menu = None;

    // 4. 窄窗写作模式下新建文件打开浮动 Sheet；报错后点 Sheet 外部同时收口 Sheet 与输入行，不残留孤儿 Prompt。
    app.frame.renderer = Some(
        plinth_render::Renderer::offscreen(680.0, 600.0, SCALE, app.palette.frame_bg, None, None)
            .unwrap(),
    );
    app.panels.sidebar.visible = false;
    app.panels.sidebar.peek = false;
    app.panels.sidebar.motion = None;
    app.relayout();
    paint(&mut app);
    assert!(app.sidebar_uses_sheet());
    app.start_new_entry(false);
    assert!(!app.panels.sidebar.visible);
    assert!(app.panels.sidebar.peek);
    assert!(app.panels.name_input.is_some());
    app.edit_field(|f| {
        f.select_all();
        f.insert("beta.md")
    });
    app.submit_name_input();
    assert!(app.panels.name_input.as_ref().unwrap().error.is_some());
    paint(&mut app);
    let outside_sheet = (
        app.layout.sidebar.right() + 60.0,
        app.layout.sidebar.y + 40.0,
    );
    click(&mut app, outside_sheet);
    assert!(!app.panels.sidebar.peek);
    assert!(app.panels.name_input.is_none());
    assert_ne!(app.focus, Focus::Prompt);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn desktop_interaction_primitives_regression() {
    use crate::app::input::context_menu::{MenuTarget, PopupRow};
    use crate::app::input::keyboard::KeyPress;
    use crate::app::{AlertButton, AlertPart};
    use winit::event::ElementState;
    use winit::keyboard::{Key, ModifiersState, NamedKey};
    use winit::window::CursorIcon;

    let dir = search_folder("interaction-primitives-regression");
    let first = dir.join("first.md");
    let second = dir.join("second.md");
    std::fs::write(&first, "See [Plinth](https://example.com) here.\n").unwrap();
    std::fs::write(&second, "# Second\n").unwrap();

    let mut app = app_with(&first, false);
    app.open_path(&second);
    assert_eq!(app.editor.documents.len(), 2);
    paint(&mut app);

    // (a) InAppAlert: press + drag-off cancels; press + release inside commits.
    let chosen = std::rc::Rc::new(std::cell::Cell::new(None));
    let chosen_cb = chosen.clone();
    assert!(app.present_alert(
        "Confirm",
        "Proceed?",
        vec![AlertButton::new("Apply"), AlertButton::cancel("Cancel")],
        None,
        move |i, _| {
            chosen_cb.set(Some(i));
            None
        },
    ));
    paint(&mut app);
    let btn0 = app
        .overlays
        .alert
        .as_ref()
        .unwrap()
        .hits
        .rect_of(&AlertPart::Button(0))
        .unwrap();
    app.on_mouse_move(btn0.x + btn0.w * 0.5, btn0.y + btn0.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.overlays.alert.is_some());
    app.on_mouse_move(btn0.x + btn0.w + 80.0, btn0.y + btn0.h + 80.0);
    app.on_mouse_up(MouseButton::Left);
    assert!(
        app.overlays.alert.is_some(),
        "drag-off must cancel alert press"
    );
    assert_eq!(chosen.get(), None);
    app.on_mouse_move(btn0.x + btn0.w * 0.5, btn0.y + btn0.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.overlays.alert.is_none());
    assert_eq!(chosen.get(), Some(0));

    // (b) FormDialog: first Esc clears IME preedit without closing; second Esc closes.
    let mut field = crate::app::TextField::default();
    field.insert("group");
    app.show_form_dialog(
        crate::app::dialog::FormKind::RenameGroup,
        field,
        crate::layout::DialogPart::Branch,
    );
    app.ime.field_preedit = "zhong".to_owned();
    let esc = KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Named(NamedKey::Escape),
        physical_key: winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Escape),
        location: winit::keyboard::KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&esc, "", None);
    assert!(app.ime.field_preedit.is_empty());
    assert!(app.overlays.form_dialog.is_some());
    app.on_key_press(&esc, "", None);
    assert!(app.overlays.form_dialog.is_none());

    // (c) TabDrag reorder + Esc restores initial tab order and active tab.
    let initial_ids: Vec<_> = app.editor.documents.iter().map(|d| d.id).collect();
    let initial_active = app.editor.active.map(|i| app.editor.documents[i].id);
    paint(&mut app);
    let tab0 = app.hits.tabs[0].tab;
    let tab1 = app.hits.tabs[1].tab;
    let start = (tab0.x + tab0.w * 0.5, tab0.y + tab0.h * 0.5);
    app.on_mouse_move(start.0, start.1);
    app.press_tab(0, start);
    app.drag_tab((tab1.right() - 4.0, tab1.y + tab1.h * 0.5));
    assert!(app.cancel_active_drag_session());
    let restored_ids: Vec<_> = app.editor.documents.iter().map(|d| d.id).collect();
    assert_eq!(restored_ids, initial_ids);
    assert_eq!(
        app.editor.active.map(|i| app.editor.documents[i].id),
        initial_active
    );

    // (d) Live preview link cursor refreshes on modifier change with 0px movement.
    let live = dir.join("live.md");
    std::fs::write(&live, "See [Plinth](https://example.com) here.\n").unwrap();
    app.config.markdown_default_view = Some(plinth_config::MarkdownDefaultView::Rich);
    App::apply_markdown_default_view(&mut app.editor, &app.config, &app.state);
    app.open_path(&live);
    app.parse_markdown_inline();
    paint(&mut app);
    if !app.markdown_live() {
        app.set_preview_mode(plinth_editor::PreviewMode::Preview);
        app.parse_markdown_inline();
        paint(&mut app);
    }
    assert!(app.markdown_live());
    let (rect, _) = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, hit)| matches!(hit, crate::app::hits::MarkdownHit::Link(_)))
        .cloned()
        .expect("live preview should render the markdown link hit");
    let (lx, ly) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    app.on_mouse_move(lx, ly);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    app.pointer.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    app.refresh_pointer_hover();
    app.update_cursor_icon();
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Pointer);
    app.pointer.modifiers = ModifiersState::empty();
    app.refresh_pointer_hover();
    app.update_cursor_icon();
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);

    // (e) Inactive window focus flips window_active().
    assert!(app.window_active());
    app.set_window_focused(false);
    assert!(!app.window_active());
    app.set_window_focused(true);
    assert!(app.window_active());

    // (f) PopupMenu dual mode: stationary release keeps open; slide >= 4px executes target item.
    let origin = (120.0, 120.0);
    app.on_mouse_move(origin.0, origin.1);
    app.open_context_menu(MenuTarget::Tab(initial_ids[0]), origin);
    paint(&mut app);
    assert!(app.popup().is_some());
    app.on_mouse_up(MouseButton::Right);
    assert!(
        app.popup().is_some(),
        "stationary click must keep popup open"
    );
    app.dismiss_popup();

    app.on_mouse_move(origin.0, origin.1);
    app.open_context_menu(MenuTarget::Tab(initial_ids[0]), origin);
    paint(&mut app);
    let target_rect = {
        let popup = app.popup().unwrap();
        let level = &popup.levels[0];
        let idx = level
            .rows
            .iter()
            .position(|r| matches!(r, PopupRow::Item { enabled: true, .. }))
            .unwrap();
        level.row_rects[idx]
    };
    app.on_mouse_move(
        target_rect.x + target_rect.w * 0.5,
        target_rect.y + target_rect.h * 0.5,
    );
    app.on_mouse_up(MouseButton::Right);
    assert!(
        app.popup().is_none(),
        "slide-release must execute popup item"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn native_menus_setting_routes_popups_and_keeps_search_pickers_custom() {
    use crate::app::PopupRow;
    use crate::layout::{QuickFont, Setting, SettingsPage};

    let mut app = blank_app(false);
    assert_eq!(app.native_menus_enabled(), cfg!(target_os = "macos"));
    assert!(App::menu_uses_custom_popover(&MenuTarget::AppMenu));
    assert!(!App::menu_uses_custom_popover(&MenuTarget::LightTheme));
    assert!(!App::menu_uses_custom_popover(&MenuTarget::DarkTheme));
    assert!(App::menu_uses_custom_popover(&MenuTarget::Font(
        Setting::QuickFont(QuickFont::BodyLatin)
    )));
    assert!(App::menu_uses_custom_popover(
        &MenuTarget::NotebookWorkspaces { items: Vec::new() }
    ));
    assert!(!App::menu_uses_custom_popover(
        &MenuTarget::SettingsLanguage
    ));
    assert!(!App::menu_uses_custom_popover(
        &MenuTarget::ExternalFileOpen
    ));
    assert!(!App::menu_uses_custom_popover(&MenuTarget::SidebarNew));

    assert!(App::menu_is_popup_select(&MenuTarget::SettingsLanguage));
    assert!(App::menu_is_popup_select(&MenuTarget::ExternalFileOpen));
    assert!(App::menu_is_popup_select(&MenuTarget::FileIconThemes));
    assert!(App::menu_is_popup_select(&MenuTarget::LightTheme));
    assert!(App::menu_is_popup_select(&MenuTarget::DarkTheme));
    assert!(!App::menu_is_popup_select(&MenuTarget::Font(
        Setting::QuickFont(QuickFont::BodyLatin)
    )));
    assert!(!App::menu_is_popup_select(&MenuTarget::SidebarNew));

    // Theme dropdown no longer shows a permanent search header.
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);
    app.settings_open_menu(Setting::LightTheme);
    paint(&mut app);
    {
        let popup = app.popup().expect("light theme popup open");
        assert!(!popup.picker_style);
        assert_eq!(popup.anchor, crate::app::MenuAnchor::Checked);
        assert!(!matches!(
            popup.levels[0].rows.first(),
            Some(PopupRow::Query(_))
        ));
    }
    app.dismiss_popup();

    // Toggle off NativeMenus in Appearance settings and verify search hits it.
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);
    app.settings_toggle(Setting::NativeMenus);
    assert_eq!(app.config.ui_native_menus, Some(false));
    assert!(!app.native_menus_enabled());
    assert!(!app.should_use_native_popup_menu(&MenuTarget::SettingsLanguage));
    app.settings_toggle(Setting::NativeMenus);
    assert_eq!(app.config.ui_native_menus, Some(true));
    assert_eq!(app.native_menus_enabled(), cfg!(target_os = "macos"));

    // Setting::NativeMenus is searchable in both Chinese and English.
    let set_search = |app: &mut App, query: &str| {
        app.focus_settings_search();
        app.edit_field(|f| {
            f.set_text(query);
            true
        });
    };
    set_search(&mut app, "原生菜单");
    assert_eq!(
        app.settings_layout()
            .rows
            .iter()
            .any(|r| r.setting == Setting::NativeMenus),
        cfg!(target_os = "macos")
    );
    set_search(&mut app, "native menus");
    assert_eq!(
        app.settings_layout()
            .rows
            .iter()
            .any(|r| r.setting == Setting::NativeMenus),
        cfg!(target_os = "macos")
    );
    set_search(&mut app, "");

    // Single-choice pop-up selects overlay the checked row's center onto the trigger control.
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);
    let ctrl = app
        .settings_layout()
        .row(Setting::ExternalFileOpen)
        .expect("ExternalFileOpen row")
        .control;
    app.settings_open_menu(Setting::ExternalFileOpen);
    paint(&mut app);
    let (checked_rect, hover_pt) = {
        let popup = app.popup().expect("custom popup open in headless test");
        assert_eq!(popup.anchor, crate::app::MenuAnchor::Checked);
        let level0 = &popup.levels[0];
        let checked_idx = level0
            .rows
            .iter()
            .position(|r| matches!(r, PopupRow::Item { checked: true, .. }))
            .expect("checked row");
        let unchecked_idx = level0
            .rows
            .iter()
            .position(|r| {
                matches!(
                    r,
                    PopupRow::Item {
                        checked: false,
                        enabled: true,
                        ..
                    }
                )
            })
            .expect("unchecked row");
        let r = level0.row_rects[unchecked_idx];
        (
            level0.row_rects[checked_idx],
            (r.x + r.w * 0.5, r.y + r.h * 0.5),
        )
    };
    let checked_cy = checked_rect.y + checked_rect.h * 0.5;
    let ctrl_cy = ctrl.y + ctrl.h * 0.5;
    assert!(
        (checked_cy - ctrl_cy).abs() <= 2.0,
        "checked row center {checked_cy} must align over trigger center {ctrl_cy}"
    );
    let checked_text_x = checked_rect.x + crate::app::CHECK_COLUMN;
    let ctrl_text_x = ctrl.x + plinth_cpui::widgets::SELECT_TEXT_INSET;
    assert!(
        (checked_text_x - ctrl_text_x).abs() <= 0.5,
        "checked row text x {checked_text_x} must match trigger text x {ctrl_text_x}"
    );
    app.on_mouse_move(hover_pt.0, hover_pt.1);
    paint(&mut app);
    shoot(&mut app, "popup-hig-select-light");

    // Capture the same hovered pop-up select in dark mode.
    app.select_theme(true);
    paint(&mut app);
    shoot(&mut app, "popup-hig-select-dark");
    app.dismiss_popup();
}

#[test]
fn custom_popup_menu_supports_press_drag_release_drag_cancel_alternate_and_submenu_delay() {
    use crate::app::PopupRow;
    use crate::layout::{Setting, SettingsPage};
    use plinth_config::ExternalFileOpen;
    use winit::keyboard::ModifiersState;

    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::General);
    paint(&mut app);

    // 1. One-gesture press-drag-release selects the item under MouseUp.
    let initial = app.config.external_file_open.unwrap_or_default();
    let ctrl = app
        .settings_layout()
        .row(Setting::ExternalFileOpen)
        .expect("ExternalFileOpen row")
        .control;
    app.pointer.mouse = (ctrl.x + ctrl.w * 0.5, ctrl.y + ctrl.h * 0.5);
    app.settings_open_menu(Setting::ExternalFileOpen);
    paint(&mut app);
    let target_pt = {
        let level0 = &app.popup().expect("popup open").levels[0];
        let idx = level0
            .rows
            .iter()
            .position(|r| {
                matches!(
                    r,
                    PopupRow::Item {
                        checked: false,
                        enabled: true,
                        ..
                    }
                )
            })
            .expect("unchecked item");
        let r = level0.row_rects[idx];
        (r.x + r.w * 0.5, r.y + r.h * 0.5)
    };
    app.on_mouse_move(target_pt.0, target_pt.1);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.popup().is_none());
    let after_drag: ExternalFileOpen = app.config.external_file_open.unwrap_or_default();
    assert_ne!(
        after_drag, initial,
        "press-drag-release must commit hovered item"
    );

    // 2. After menu is open, pressing on an item and dragging outside cancels without committing.
    app.settings_open_menu(Setting::ExternalFileOpen);
    paint(&mut app);
    let (item_pt, outside_pt) = {
        let level0 = &app.popup().expect("popup open").levels[0];
        let idx = level0
            .rows
            .iter()
            .position(|r| {
                matches!(
                    r,
                    PopupRow::Item {
                        checked: false,
                        enabled: true,
                        ..
                    }
                )
            })
            .expect("unchecked item");
        let r = level0.row_rects[idx];
        (
            (r.x + r.w * 0.5, r.y + r.h * 0.5),
            (level0.rect.x - 40.0, level0.rect.y - 40.0),
        )
    };
    app.on_mouse_move(item_pt.0, item_pt.1);
    app.on_mouse_down(MouseButton::Left);
    assert!(
        app.popup().is_some(),
        "closing menu item must wait until MouseUp before committing"
    );
    app.on_mouse_move(outside_pt.0, outside_pt.1);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(
        app.config.external_file_open.unwrap_or_default(),
        after_drag,
        "releasing outside menu must cancel without executing item"
    );
    app.dismiss_popup();

    // 3. Submenu hover debounce waits until due instant before expanding.
    let now = web_time::Instant::now();
    app.open_context_menu(MenuTarget::AppMenu, (40.0, 40.0));
    paint(&mut app);
    let sub_idx = app.popup().expect("app menu open").levels[0]
        .rows
        .iter()
        .position(|r| matches!(r, PopupRow::Submenu { .. }))
        .expect("submenu row");
    if let Some(popup) = app
        .overlays
        .context_menu
        .as_mut()
        .and_then(|m| m.popup.as_mut())
    {
        popup.pending_submenu = Some((0, sub_idx, now + web_time::Duration::from_millis(130)));
    }
    assert!(
        app.popup_submenu_tick(now + web_time::Duration::from_millis(50))
            .is_some()
    );
    assert_eq!(app.popup().unwrap().levels.len(), 1);
    assert!(
        app.popup_submenu_tick(now + web_time::Duration::from_millis(130))
            .is_none()
    );
    assert_eq!(app.popup().unwrap().levels.len(), 2);
    app.dismiss_popup();

    // 4. Holding Option (macOS) swaps MenuEntry::Alternate over the preceding primary item.
    #[cfg(target_os = "macos")]
    {
        use crate::app::input::context_menu::{ContextMenu, MenuCommand, MenuEntry, PopupMenu};
        let entries = vec![
            MenuEntry::Item(MenuCommand::OpenFolder, true),
            MenuEntry::Alternate(MenuCommand::OpenInNewWindow, true),
        ];
        app.overlays.context_menu = Some(ContextMenu {
            target: MenuTarget::Project,
            entries,
            popup: Some(PopupMenu::new(
                Vec::new(),
                (20.0, 20.0),
                crate::app::MenuAnchor::Auto,
                false,
            )),
        });
        app.pointer.modifiers = ModifiersState::empty();
        app.sync_popup_alternate_modifiers();
        let normal_tag = match &app.popup().unwrap().levels[0].rows[0] {
            PopupRow::Item { tag, .. } => *tag,
            other => panic!("expected item row, got {other:?}"),
        };
        assert_eq!(normal_tag, 1);

        app.pointer.modifiers = ModifiersState::ALT;
        app.sync_popup_alternate_modifiers();
        let alt_tag = match &app.popup().unwrap().levels[0].rows[0] {
            PopupRow::Item { tag, .. } => *tag,
            other => panic!("expected alternate item row, got {other:?}"),
        };
        assert_eq!(alt_tag, 2);
        app.pointer.modifiers = ModifiersState::empty();
        app.dismiss_popup();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = ModifiersState::empty();
}

#[test]
fn popup_search_field_supports_select_all_copy_cut_paste_undo_and_ime() {
    use crate::app::PopupRow;
    use crate::keymap::Action;
    use crate::layout::{QuickFont, Setting, SettingsPage};
    use winit::event::Ime;
    use winit::keyboard::{Key, NamedKey};

    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Appearance);
    paint(&mut app);

    let setting = Setting::QuickFont(QuickFont::BodyLatin);
    app.open_context_menu(MenuTarget::Font(setting), (420.0, 260.0));
    paint(&mut app);
    assert!(app.has_popup_search_field());
    assert!(app.desktop_menu_state(Action::SelectAll).enabled);
    assert!(app.desktop_menu_state(Action::Copy).enabled);
    assert!(app.desktop_menu_state(Action::Paste).enabled);

    // Type into font picker search field.
    assert!(app.popup_logical_key(&Key::Character("Inter".into())));
    assert_eq!(app.popup().unwrap().query(), "Inter");
    assert!(matches!(
        app.popup().unwrap().levels[0].rows.first(),
        Some(PopupRow::Query(q)) if q == "Inter"
    ));

    // Select All + Copy + Cut + Undo + Redo.
    assert!(app.run_field_edit_action(Action::SelectAll));
    assert_eq!(app.popup().unwrap().query_field.selected_text(), "Inter");
    assert!(app.run_field_edit_action(Action::Copy));
    assert_eq!(app.clipboard_text().as_deref(), Some("Inter"));
    assert!(app.run_field_edit_action(Action::Cut));
    assert_eq!(app.popup().unwrap().query(), "");
    assert!(app.run_field_edit_action(Action::Undo));
    assert_eq!(app.popup().unwrap().query(), "Inter");
    assert!(app.run_field_edit_action(Action::Redo));
    assert_eq!(app.popup().unwrap().query(), "");

    // Paste restores clipboard text and filters again.
    assert!(app.run_field_edit_action(Action::Paste));
    assert_eq!(app.popup().unwrap().query(), "Inter");

    // ArrowLeft + mid-string insert keeps caret inside the TextField.
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowLeft)));
    assert!(app.popup_logical_key(&Key::Character("X".into())));
    assert_eq!(app.popup().unwrap().query(), "InteXr");

    // SelectAll + IME Preedit/Commit replaces selection.
    assert!(app.run_field_edit_action(Action::SelectAll));
    assert!(app.popup_ime(&Ime::Preedit("字体".into(), Some((0, 6)))));
    assert_eq!(app.ime.field_preedit, "字体");
    assert!(app.popup_ime(&Ime::Commit("霞鹜".into())));
    assert_eq!(app.popup().unwrap().query(), "霞鹜");
    assert!(app.ime.field_preedit.is_empty());

    // Upward-flipped FontPicker stays docked above its trigger button while filtering.
    app.dismiss_popup();
    app.open_context_menu(MenuTarget::Font(setting), (720.0, 740.0));
    paint(&mut app);
    assert!(app.popup().unwrap().flipped_above_trigger_h.is_some());
    let bottom_before = app.popup().unwrap().levels[0].rect.bottom();
    assert!(app.popup_logical_key(&Key::Character("Inter".into())));
    paint(&mut app);
    let bottom_after = app.popup().unwrap().levels[0].rect.bottom();
    assert!(
        (bottom_after - bottom_before).abs() <= 1.0,
        "flipped FontPicker must stay docked above trigger (before={bottom_before}, after={bottom_after})"
    );
    app.dismiss_popup();

    // AppMenu search also uses the same TextField pipeline, supports double-click word
    // selection, and dismissing via outside click does not pollute click_count.
    app.dismiss_popup();
    app.close_settings();
    let dir = empty_folder("popup-click-count");
    let note = dir.join("note.md");
    std::fs::write(&note, "hello world\n").unwrap();
    app.open_path(&note);
    app.open_context_menu(MenuTarget::AppMenu, (40.0, 40.0));
    paint(&mut app);
    assert!(app.has_popup_search_field());
    assert!(app.popup_logical_key(&Key::Character("save".into())));
    assert!(app.run_field_edit_action(Action::SelectAll));
    assert_eq!(app.popup().unwrap().query_field.selected_text(), "save");

    // Clear selection, then double-click inside PopupRow::Query to select the word.
    assert!(app.popup_logical_key(&Key::Named(NamedKey::ArrowLeft)));
    assert_eq!(app.popup().unwrap().query_field.selected_text(), "");
    paint(&mut app);
    let query_rect = app.popup().unwrap().levels[0].row_rects[0];
    let qx = query_rect.x + 36.0;
    let qy = query_rect.y + query_rect.h * 0.5;
    app.pointer.last_click = None;
    app.on_mouse_move(qx, qy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.popup().unwrap().query_field.selected_text(), "save");

    // Clicking outside on the editor dismisses the popup without advancing last_click;
    // a subsequent single left-click at the same position must stay count == 1.
    let menu_rect = app.popup().unwrap().levels[0].rect;
    let outside = (
        (menu_rect.right() + 40.0).max(app.layout.editor.x + 40.0),
        app.layout.editor.y + 40.0,
    );
    app.pointer.last_click = None;
    app.on_mouse_move(outside.0, outside.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.popup().is_none());
    assert_eq!(app.pointer.last_click.map(|c| c.count), None);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.pointer.last_click.map(|c| c.count), Some(1));
}

#[test]
fn popup_menu_paging_and_keyboard_context_menu_trigger() {
    use crate::app::PopupRow;
    use winit::keyboard::{Key, NamedKey};

    let mut app = blank_app(true);
    let dir = empty_folder("ctx-menu-kbd");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Title\n\nBody text\n").unwrap();
    app.open_path(&note);
    let doc_id = app.editor.active().unwrap().id;
    app.focus = Focus::Editor;
    paint(&mut app);

    // ContextMenu key opens editor context menu with first actionable item highlighted.
    app.on_key_press(
        &crate::app::input::keyboard::KeyPress {
            state: winit::event::ElementState::Pressed,
            logical_key: Key::Named(NamedKey::ContextMenu),
            physical_key: winit::keyboard::PhysicalKey::Unidentified(
                winit::keyboard::NativeKeyCode::Unidentified,
            ),
            location: winit::keyboard::KeyLocation::Standard,
            text: None,
            repeat: false,
        },
        "",
        false_cmd(),
    );
    let target = app.overlays.context_menu.as_ref().map(|m| m.target.clone());
    assert_eq!(target, Some(MenuTarget::Editor(doc_id)));
    let hover = app.popup().and_then(|p| p.levels[0].hover);
    assert!(hover.is_some());
    app.dismiss_popup();

    // Home / End / PageDown / PageUp navigate selectable rows without wrapping.
    app.open_context_menu(MenuTarget::Editor(doc_id), (120.0, 120.0));
    paint(&mut app);
    let selectable: Vec<usize> = app.popup().unwrap().levels[0]
        .rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.selectable().then_some(i))
        .collect();
    assert!(selectable.len() >= 3);
    assert!(app.popup_logical_key(&Key::Named(NamedKey::End)));
    assert_eq!(
        app.popup().unwrap().levels[0].hover,
        selectable.last().copied()
    );
    assert!(app.popup_logical_key(&Key::Named(NamedKey::Home)));
    assert_eq!(
        app.popup().unwrap().levels[0].hover,
        selectable.first().copied()
    );
    assert!(app.popup_logical_key(&Key::Named(NamedKey::PageDown)));
    assert!(app.popup().unwrap().levels[0].hover.is_some());
    assert!(app.popup_logical_key(&Key::Named(NamedKey::PageUp)));
    assert_eq!(
        app.popup().unwrap().levels[0].hover,
        selectable.first().copied()
    );
    assert!(matches!(
        app.popup().unwrap().levels[0].rows[selectable[0]],
        PopupRow::Item { .. }
    ));
    app.dismiss_popup();
}

fn false_cmd() -> Option<&'static winit::event::KeyEvent> {
    None
}

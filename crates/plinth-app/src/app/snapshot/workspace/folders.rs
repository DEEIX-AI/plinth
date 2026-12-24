//! 附加目录的测试：添加和移除、文件树的顶层行、菜单、相对路径、随会话恢复。

use super::*;

/// 把目录拖到编辑区或文件树：写作工作区下同样按设置添加到窗口或按落点处理；已在窗口中的目录
/// 和文件直接打开。
#[test]
fn a_dropped_folder_is_added_or_opened_as_configured() {
    use plinth_config::FolderDrop;

    let main = plinth_config::files::canonicalize(sample_folder("folders-drop-main")).unwrap();
    let other = plinth_config::files::canonicalize(search_folder("folders-drop-other")).unwrap();
    let third = plinth_config::files::canonicalize(search_folder("folders-drop-third")).unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&main);
    app.open_path(&main.join("short.rs"));
    paint(&mut app);
    assert!(app.writing_workspace());
    assert!(app.notebook_sidebar());

    let editor = app.layout.editor;
    let (x, y) = (editor.x + editor.w / 2.0, editor.y + editor.h / 2.0);

    // 设为添加：拖入的目录成为附加目录，打开的目录不变。
    app.config.drop_folder = Some(FolderDrop::Add);
    app.drop_file_at(&other, x, y);
    assert_eq!(app.extra_folders(), std::slice::from_ref(&other));
    assert_eq!(app.editor.root(), Some(main.as_path()));

    // 已在窗口中的目录不能再添加：和以前一样打开它。文件始终是打开。
    app.drop_file_at(&other.join("src/main.rs"), x, y);
    assert_eq!(app.editor.root(), Some(main.as_path()));
    assert_eq!(app.editor.active().unwrap().name(), "main.rs");

    // 询问中选择添加并记住：写入设置，之后不再询问。
    app.config.drop_folder = Some(FolderDrop::Ask);
    app.folder_drop_chosen(&third, None, DroppedFolderAction::AttachRoot, AskAgain::No);
    assert_eq!(app.extra_folders(), [other.clone(), third.clone()]);
    assert_eq!(app.config.drop_folder, Some(FolderDrop::Add));

    // 拖到文件树上同样按设置处理：设为添加时成为附加目录，不复制进去。
    let fourth = plinth_config::files::canonicalize(search_folder("folders-drop-fourth")).unwrap();
    let tree = app.layout.tree;
    app.drop_file_at(&fourth, tree.x + 20.0, tree.bottom() - 6.0);
    assert!(app.extra_folders().contains(&fourth));
    assert!(!main.join("folders-drop-fourth").exists());
    app.remove_folder(&fourth);

    // 询问中选择复制：复制进落点所在的目录，不成为附加目录。
    app.folder_drop_chosen(
        &fourth,
        Some(main.clone()),
        DroppedFolderAction::HandleAtTarget,
        AskAgain::Yes,
    );
    assert!(main.join("folders-drop-fourth/src/main.rs").is_file());
    assert!(!app.extra_folders().contains(&fourth));
    let _ = std::fs::remove_dir_all(&fourth);

    // 设为不添加：拖到编辑区的目录替换打开的目录。
    app.remove_folder(&third);
    app.config.drop_folder = Some(FolderDrop::Open);
    app.drop_file_at(&third, x, y);
    assert_eq!(app.editor.root(), Some(third.as_path()));
    assert!(app.extra_folders().is_empty());

    // 设置页中暴露拖入文件夹与拖放移动前确认。
    assert_eq!(Setting::OpenFolder.page(), Some(SettingsPage::Files));
    assert_eq!(Setting::DropFolder.page(), Some(SettingsPage::Files));
    assert_eq!(
        Setting::FileSwitch(crate::layout::FileSwitch::ConfirmDragAndDrop).page(),
        Some(SettingsPage::Files)
    );
    for dir in [&main, &other, &third] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// 附加目录中的笔记可被统一笔记搜索索引到，折叠/不在当前视图中的附加目录文件右键仍弹出文件菜单，
/// 且 `move_paths_to_dir` 能把工作区文件移动到工作区外的目录并同步更新已打开文档。
#[test]
fn extra_folder_search_menu_and_external_move_work_end_to_end() {
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};

    let base = plinth_config::files::canonicalize(sample_folder("folders-extra-ops")).unwrap();
    let main = base.join("main");
    let extra = base.join("extra");
    let outside = base.join("outside");
    std::fs::create_dir_all(&main).unwrap();
    std::fs::create_dir_all(extra.join("sub")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let main_note = main.join("origin.md");
    let extra_note = extra.join("sub/guide.md");
    std::fs::write(&main_note, "# Origin\n").unwrap();
    std::fs::write(&extra_note, "# Guide\n\nneedle_extra_body\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&main);
    app.open_path(&main_note);
    paint(&mut app);

    // 1. 预先填充旧单目录缓存，再添加附加目录后缓存应被失效并索引到附加目录笔记。
    app.overlays.picker.notebook_cache.folders = vec![main.clone()];
    app.overlays.picker.notebook_cache.dirty = false;
    app.add_folder(&extra);
    assert!(app.overlays.picker.notebook_cache.folders.is_empty());
    let idx = crate::app::workspace::note_search::index_notes_in(
        &[main.clone(), extra.clone()],
        app.effective_file_filters().1,
    );
    let guide_hit = idx
        .notes
        .iter()
        .find(|n| n.path == extra_note)
        .expect("extra folder note should be indexed");
    assert_eq!(guide_hit.folder, "extra/sub");
    assert!(guide_hit.preview.contains("needle_extra_body"));

    // 2. 附加目录内的文件即使未展开到 ws.rows() 中，右键菜单仍应识别为文件菜单而非根目录菜单。
    let entries = app.tree_menu_entries(Some(&extra_note));
    assert!(
        entries.iter().any(|e| matches!(
            e,
            MenuEntry::Item(MenuCommand::Rename | MenuCommand::Delete, _)
        )),
        "extra folder file should resolve to file context menu: {entries:?}"
    );

    // 3. move_paths_to_dir 移向工作区外部目录时必须真正移出并更新已打开文档路径。
    app.move_paths_to_dir(vec![main_note.clone()], outside.clone());
    let moved_note = outside.join("origin.md");
    assert!(!main_note.exists());
    assert!(moved_note.is_file());
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(moved_note.as_path())
    );

    let _ = std::fs::remove_dir_all(&base);
}

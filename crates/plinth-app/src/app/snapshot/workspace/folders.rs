//! 附加目录的测试：添加和移除、文件树的顶层行、菜单、相对路径、随会话恢复。

use super::*;

/// 把目录拖到编辑区：按设置添加到窗口或打开它；已在窗口中的目录和文件直接打开。
#[test]
fn a_dropped_folder_is_added_or_opened_as_configured() {
    use plinth_config::FolderDrop;

    let main = plinth_config::files::canonicalize(sample_folder("folders-drop-main")).unwrap();
    let other = plinth_config::files::canonicalize(search_folder("folders-drop-other")).unwrap();
    let third = plinth_config::files::canonicalize(search_folder("folders-drop-third")).unwrap();
    let mut app = app_with(&main.join("short.rs"), false);
    paint(&mut app);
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
    app.folder_drop_chosen(&third, None, true, true);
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
    app.folder_drop_chosen(&fourth, Some(main.clone()), false, false);
    assert!(main.join("folders-drop-fourth/src/main.rs").is_file());
    assert!(!app.extra_folders().contains(&fourth));
    let _ = std::fs::remove_dir_all(&fourth);

    // 设为不添加：拖到编辑区的目录替换打开的目录。
    app.remove_folder(&third);
    app.config.drop_folder = Some(FolderDrop::Open);
    app.drop_file_at(&third, x, y);
    assert_eq!(app.editor.root(), Some(third.as_path()));
    assert!(app.extra_folders().is_empty());

    // 写作窗口不再在设置页列出拖入目录和预览标签页，保留 OpenFolder 页归属与配置行为。
    assert_eq!(Setting::OpenFolder.page(), Some(SettingsPage::Workspace));
    for dir in [&main, &other, &third] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

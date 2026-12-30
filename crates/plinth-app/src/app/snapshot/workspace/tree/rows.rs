//! 文件树各行的测试：合并的目录、过长的名称和悬停时的展开。

use super::*;

#[cfg(target_os = "macos")]
#[test]
fn system_file_icons_align_with_rename_and_keep_disclosure_targets() {
    use plinth_config::FileIcons;

    let root = sample_folder("system-file-icons");
    let note = root.join("周报.md");
    std::fs::write(&note, "# 周报\n").unwrap();
    let mut app = app_with(&note, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.ui_file_icons = Some(FileIcons::Hidden);
    app.relayout();
    shoot(&mut app, "workspace-file-icons-none");
    assert!(app.notebook_sidebar());
    let before = app.tree_columns(app.layout.tree.x, 0);
    assert!(before.icon_x.is_none());
    app.config.ui_file_icons = None;
    shoot(&mut app, "workspace-file-icons-plinth");
    let defaults = app.tree_columns(app.layout.tree.x, 0);
    assert!(defaults.icon_x.is_some());
    app.config.ui_file_icons = Some(FileIcons::System);
    shoot(&mut app, "workspace-file-icons");
    let icons = app.tree_columns(app.layout.tree.x, 0);
    assert_eq!(defaults.label_x, icons.label_x);
    let x = icons.icon_x.unwrap();
    assert_eq!(icons.disclosure_x, before.disclosure_x);
    assert!(icons.hits_disclosure(icons.disclosure_x));
    assert!(!icons.hits_disclosure(x));
    assert!(icons.label_x >= x + 16.0);
    let note = app.editor.active().unwrap().path.clone().unwrap();
    app.start_rename(&note);
    paint(&mut app);
    let input = app.panels.name_input.as_ref().unwrap();
    assert_eq!(input.field.view.area.x, icons.label_x);
    app.close_name_input();
    app.panels.sidebar.file_mode = crate::app::workspace::SidebarFileMode::FlatList;
    paint(&mut app);
    assert!(app.sidebar_flat_list());
    app.panels.sidebar.file_mode = crate::app::workspace::SidebarFileMode::Tree;
    app.config.ui_file_icons = Some(FileIcons::Plinth);
    assert_eq!(
        app.tree_columns(app.layout.tree.x, 0).label_x,
        defaults.label_x
    );
}

#[test]
fn new_entry_row_follows_the_selection_and_reports_errors() {
    let dir = sample_folder("new-row-dir");
    let mut app = app_with(&dir.join("a.txt"), false);
    paint(&mut app);

    // 选中目录 `src`：输入行插在 `src` 的子树第一行，缩进比 `src` 深一级。
    let src = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().selected = Some(src);
    app.run_tree_tool(TreeTool::NewFile);
    let entry = app.panels.name_input.as_ref().unwrap();
    assert_eq!((entry.index, entry.depth), (src + 1, 1));
    assert_eq!(
        app.name_input_rect().unwrap().y,
        app.layout.tree.y + (src as f32 + 1.0) * TREE_ROW
    );

    // 名称输入框的起点与普通行的名称相同，且横向滚动始终固定在 0。
    let name_x = |app: &App, depth: usize| {
        let tree = app.layout.tree;
        tree.x + 48.0 + depth as f32 * TREE_INDENT
    };
    paint(&mut app);
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().field.view.area.x,
        name_x(&app, 1)
    );
    app.panels.tree.scroll_x = 12.0;
    paint(&mut app);
    assert_eq!(app.panels.tree.scroll_x, 0.0);
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().field.view.area.x,
        name_x(&app, 1)
    );

    // 收起的目录：先展开，输入行落在子行的第一行；展开走动画流程（离屏测试中直接到位）。
    app.close_name_input();
    let target = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().selected = Some(target);
    app.editor.workspace.as_mut().unwrap().toggle(target);
    assert!(!app.editor.workspace.as_ref().unwrap().rows()[target].expanded);
    app.run_tree_tool(TreeTool::NewFolder);
    assert!(app.editor.workspace.as_ref().unwrap().rows()[target].expanded);
    assert_eq!(app.panels.name_input.as_ref().unwrap().index, target + 1);

    // 名称已存在：输入行保留，原因显示在右侧，磁盘上不做修改。
    app.edit_field(|f| f.insert("main.rs"));
    app.submit_name_input();
    assert_eq!(
        app.panels.name_input.as_ref().unwrap().error.as_deref(),
        Some("已存在同名项")
    );
    assert_eq!(app.focus, Focus::Prompt);

    // 换用新名称再提交，即可创建成功。
    app.edit_field(|f| {
        f.select_all();
        f.insert("helper.rs")
    });
    app.submit_name_input();
    assert!(dir.join("src/helper.rs").exists());
    assert!(app.panels.name_input.is_none());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn renaming_a_merged_folder_changes_only_that_level() {
    let (mut app, root, row) = compact_app("compact-rename");
    let main = root.join("src/main");

    app.start_rename(&main);
    let dialog = app.overlays.form_dialog.as_mut().unwrap();
    assert_eq!(dialog.name.text(), "main");
    dialog.name.set_text("core");
    app.submit_form_dialog();
    assert!(app.overlays.form_dialog.is_none());
    assert!(root.join("src/core/java/a").is_dir());
    assert_eq!(
        app.editor.workspace.as_ref().unwrap().rows()[row].label(),
        "src/core/java"
    );
}

#[test]
fn narrow_sidebar_name_input_error_preserves_editable_field_width() {
    let dir = sample_folder("narrow-name-error");
    let mut app = app_with(&dir.join("a.txt"), false);
    app.panels.sidebar.width = 160.0;
    app.relayout();
    paint(&mut app);

    let src = row_of(&app, "src");
    app.editor.workspace.as_mut().unwrap().selected = Some(src);
    app.run_tree_tool(TreeTool::NewFile);
    paint(&mut app);
    let initial_x = app.panels.name_input.as_ref().unwrap().field.view.area.x;

    app.edit_field(|f| f.insert("main.rs"));
    app.submit_name_input();
    assert!(app.panels.name_input.as_ref().unwrap().error.is_some());
    paint(&mut app);

    let area = app.panels.name_input.as_ref().unwrap().field.view.area;
    assert_eq!(
        area.x, initial_x,
        "error text must not push field left over icon"
    );
    assert!(
        area.w >= 56.0,
        "editable field width should remain usable in narrow sidebar (got {})",
        area.w
    );

    let _ = std::fs::remove_dir_all(&dir);
}

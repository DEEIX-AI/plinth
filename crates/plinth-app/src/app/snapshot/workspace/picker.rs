//! 快速打开面板（⌘P）的测试：匹配与排序、最近打开、`文件:行:列` 跳转、选中项的移动、
//! 滚动与卡片高度动画。

use super::*;

#[test]
fn picker_lists_recent_files_first_and_jumps_to_a_line() {
    let dir = search_folder("picker-recent");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.open_path(&root.join("src/config.rs"));
    app.open_path(&root.join("Cargo.toml"));
    app.open_path(&root.join("src/main.rs"));

    // 查询为空时：最近打开的文件排在最前（当前文件除外），第一条是上一个文件，回车即可切回。
    app.open_picker();
    assert_eq!(app.overlays.picker.recent, 2);
    let path = |app: &App, i: usize| {
        app.overlays
            .picker
            .index
            .file(app.overlays.picker.hits[i])
            .unwrap()
            .path
            .to_owned()
    };
    assert_eq!(path(&app, 0), "Cargo.toml");
    assert_eq!(path(&app, 1), "src/config.rs");
    // 其后是其余文件，按路径排序，且不与最近列表重复。
    let rest: Vec<String> = (2..app.overlays.picker.hits.len())
        .map(|i| path(&app, i))
        .collect();
    assert!(!rest.contains(&"Cargo.toml".to_owned()));
    // 排序不区分大小写：`a.txt` 与 `Cargo.toml` 按字母顺序排列，大写开头的文件不会全部排在前面。
    assert!(
        rest.windows(2)
            .all(|w| w[0].to_lowercase() <= w[1].to_lowercase()),
        "{rest:?}"
    );
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().name(), "Cargo.toml");

    // 查询非空时按匹配度排序，不显示「最近打开」分组。
    app.open_picker();
    app.overlays.picker.input.set_text("main");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.recent, 0);

    // `文件:行:列`：打开文件并跳转到该位置（输入的行号、列号从 1 起）。
    app.overlays.picker.input.set_text("main.rs:2:5");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.goto.as_deref(), Some("2:5"));
    assert_eq!(path(&app, 0), "src/main.rs");
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "main.rs");
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 4));

    // 只写 `:行`：在当前文件中跳转。
    app.open_picker();
    app.overlays.picker.input.set_text(":3");
    app.picker_refresh();
    assert!(app.overlays.picker.hits.is_empty());
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (2, 0));

    // 窗口失去焦点期间在外部新增了文件，回到窗口后按 ⌘P 即可搜到。
    std::fs::write(root.join("added.rs"), "").unwrap();
    app.check_disk();
    app.open_picker();
    app.overlays.picker.input.set_text("added");
    app.picker_refresh();
    assert_eq!(path(&app, 0), "added.rs");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn workspace_excludes_update_the_tree_picker_and_search() {
    let dir = plinth_editor::canonical_path(&search_folder("workspace-excludes"));
    std::fs::create_dir_all(dir.join("generated")).unwrap();
    std::fs::write(dir.join("generated/output.txt"), "specificneedle").unwrap();
    std::fs::write(dir.join("editable.txt"), "specificneedle").unwrap();
    let mut app = app_with(&dir, false);
    app.open_picker();
    assert!(
        app.overlays
            .picker
            .index
            .position_of(&dir.join("generated/output.txt"))
            .is_some()
    );
    let mut config = app.config.clone();
    config.files_exclude = vec!["generated".into()];
    app.adopt_config(config);
    assert!(
        !app.editor
            .workspace
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .any(|item| item.name == "generated")
    );
    assert!(
        app.overlays
            .picker
            .index
            .position_of(&dir.join("generated/output.txt"))
            .is_none()
    );
    app.close_picker();
    app.focus_global_search(false, Some("specificneedle".into()));
    app.panels.global.engine.wait();
    assert_eq!(app.panels.global.engine.results.len(), 1);
    assert_eq!(app.panels.global.engine.results[0].relative, "editable.txt");
    let mut config = app.config.clone();
    config.files_exclude.clear();
    app.adopt_config(config);
    app.panels.global.engine.wait();
    assert_eq!(app.panels.global.engine.results.len(), 2);
    assert!(
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .rows()
            .iter()
            .any(|item| item.name == "generated")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unified_picker_searches_files_commands_settings_and_confirms_dangerous_actions() {
    let dir = search_folder("picker-unified");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.open_path(&root.join("src/main.rs"));

    // 1. Unified search without `>` finds commands and settings alongside files.
    app.open_picker();
    app.overlays.picker.input.set_text("word wrap");
    app.picker_refresh();
    assert!(app.overlays.picker.unified.iter().any(|h| matches!(
        h,
        UnifiedHit::Setting {
            setting: crate::layout::Setting::WordWrap,
            ..
        }
    )));

    // 2. Boolean settings toggle inline when accepted from `⌘P`.
    let before = app.switch_on(crate::layout::Setting::WordWrap);
    let wrap_idx = app
        .overlays
        .picker
        .unified
        .iter()
        .position(|h| {
            matches!(
                h,
                UnifiedHit::Setting {
                    setting: crate::layout::Setting::WordWrap,
                    ..
                }
            )
        })
        .unwrap();
    app.overlays.picker.selected = wrap_idx;
    app.picker_accept();
    assert!(!app.overlays.picker.open);
    assert_eq!(app.switch_on(crate::layout::Setting::WordWrap), !before);

    // 3. `>` prefix preserves command-only mode and double-Enter confirmation for destructive actions.
    app.open_picker();
    app.overlays.picker.input.set_text(">Close All");
    app.picker_refresh();
    assert!(app.picker_lists_commands());
    let close_all_pos = app.overlays.picker.hits.iter().position(|&hi| {
        crate::app::palette().get(hi) == Some(&crate::keymap::Action::CloseAllTabs)
    });
    if let Some(pos) = close_all_pos {
        app.overlays.picker.selected = pos;
        app.picker_accept();
        assert_eq!(app.overlays.picker.armed_confirm, Some(pos));
        assert!(app.overlays.picker.open);
        app.picker_accept();
        assert!(!app.overlays.picker.open);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

//! 最近打开的目录（`⌃R`）的测试：列出与筛选、再按一次往下选、打开、移除、已不存在的目录，
//! 按住 `⌥` 在新窗口打开，以及同名目录的区分。

use super::*;
use crate::keymap::Action;

/// 返回 `path` 规范化后的路径，与最近列表中记录的形式相同。
fn canonical(path: &Path) -> PathBuf {
    plinth_config::files::canonicalize(path).unwrap()
}

#[test]
fn recent_file_path_line_opens_the_same_entry_as_its_title() {
    use crate::app::workspace::picker::picker_parts;
    let (mut app, root) = note_app("recent-file-rows");
    app.config.ui_animations = Some(false);
    let tea = root.join("Recipes/茶.md");
    let mint = root.join("薄荷.md");
    app.state.recent.clear();
    app.state.recent_files = vec![tea.clone(), mint.clone()];
    app.run_action(Action::OpenRecent);
    shoot(&mut app, "recent-items");
    let parents = app.recent_parents(&app.state.recent_files);
    assert_eq!(parents[0].text, "Notebook › Recipes");
    assert_eq!(parents[1].text, "Notebook");
    let parts = picker_parts(&app, app.picker_rect());
    let first = parts.row(0, 0.0);
    assert!(first.h >= 34.0);
    assert!(parts.list.h >= 2.0 * first.h);
    click(&mut app, (first.x + 64.0, first.bottom() - 9.0));
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&tea));

    app.open_path(&mint);
    app.open_recent_files();
    shoot(&mut app, "recent-workspace");
    let parts = picker_parts(&app, app.picker_rect());
    let picker = &app.overlays.picker;
    let index = (0..picker.hits.len())
        .position(|row| {
            picker
                .quick_file(row)
                .and_then(|i| picker.index.absolute(i))
                .as_ref()
                == Some(&tea)
        })
        .unwrap();
    let row = parts.row(index, 0.0);
    assert!(row.h >= 34.0);
    click(&mut app, (row.x + 64.0, row.bottom() - 9.0));
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&tea));
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn recent_folders_are_listed_filtered_and_opened_from_the_keyboard() {
    let alpha = search_folder("recent-alpha");
    let bravo = sample_folder("recent-bravo");
    let charlie = sample_folder("nest-recent/charlie");
    let mut app = app_with(&alpha, false);
    app.state.recent = vec![canonical(&alpha), canonical(&charlie), canonical(&bravo)];

    // 列出当前目录以外的目录，按最近列表的顺序；第一条是上一次打开的目录，回车即可切回。
    app.run_action(Action::OpenRecent);
    assert!(app.overlays.picker.open && app.overlays.picker.is_folders());
    assert_eq!(app.focus, Focus::Picker);
    assert_eq!(app.overlays.picker.hits, [1, 2]);
    assert_eq!(app.overlays.picker.selected, 0);

    // 列表打开时再按一次：选中下一条。
    app.run_action(Action::OpenRecent);
    assert_eq!(app.overlays.picker.selected, 1);

    // 按目录名筛选，命中的字标在目录名上。
    app.overlays.picker.input.set_text("bravo");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits.first(), Some(&2));
    let (in_name, in_parent) = app.folder_matched(0);
    assert_eq!(in_name, [7, 8, 9, 10, 11]);
    assert!(in_parent.is_empty());

    // 也按上级目录筛选；目录名命中的排在上级目录命中的前面，与最近列表中的先后无关。
    app.overlays.picker.input.set_text("recent");
    app.picker_refresh();
    assert_eq!(app.overlays.picker.hits, [2, 1]);
    let (in_name, in_parent) = app.folder_matched(1);
    assert!(in_name.is_empty() && !in_parent.is_empty());

    // 输入 `>`、`@` 不会换成命令或符号列表。
    app.overlays.picker.input.set_text(">");
    app.picker_refresh();
    assert!(app.overlays.picker.is_folders() && !app.picker_lists_commands());
    app.overlays.picker.input.set_text("@");
    app.picker_refresh();
    assert!(app.overlays.picker.is_folders() && !app.picker_lists_symbols());

    // `⌘P` 换成文件列表，`⌃R` 再换回来。
    app.run_action(Action::QuickOpen);
    assert!(app.overlays.picker.open && !app.overlays.picker.is_folders());
    app.run_action(Action::OpenRecent);
    assert!(app.overlays.picker.is_folders());
    assert!(app.overlays.picker.input.text().is_empty());

    // 回车在此窗口打开选中的目录，面板关闭。
    app.picker_accept();
    assert!(!app.overlays.picker.open && !app.overlays.picker.is_folders());
    assert_eq!(app.editor.root(), Some(canonical(&charlie).as_path()));

    let _ = std::fs::remove_dir_all(&alpha);
    let _ = std::fs::remove_dir_all(&bravo);
    let _ = std::fs::remove_dir_all(charlie.parent().unwrap());
}

#[test]
fn forgetting_one_recent_file_removes_it_from_the_session_and_persisted_history() {
    use crate::app::workspace::picker::PickerPart;
    let (mut app, root) = note_app("recent-forget-file");
    let state_path = root.parent().unwrap().join("state.json");
    app.store.state_path = Some(state_path.clone());
    app.state.recent.clear();
    let tea = root.join("Recipes/茶.md");
    let mint = root.join("薄荷.md");
    app.open_path(&tea);
    app.open_path(&mint);
    assert!(app.history.files.contains(&mint));
    app.run_action(Action::OpenRecent);
    app.press_picker_part(PickerPart::ForgetFolder(0));
    assert!(app.overlays.picker.open);
    assert_eq!(app.overlays.picker.selected, 0);
    assert_eq!(app.recent_file_paths().collect::<Vec<_>>(), [tea.as_path()]);
    assert_eq!(
        plinth_config::State::load_from(&state_path).recent_files,
        [tea]
    );
    assert!(mint.is_file());
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

//! 快速打开面板（⌘P）的测试：匹配与排序、最近打开、`文件:行:列` 跳转、选中项的移动、
//! 滚动与卡片高度动画。

use super::*;
use crate::app::workspace::picker::SearchField;

mod quick_search;
mod ranking;

#[test]
fn quick_open_without_a_workspace_respects_line_numbers_and_cleared_history() {
    let mut app = blank_app(false);
    let dir = plinth_config::files::canonicalize(sample_folder("quick-open-line")).unwrap();
    let path = dir.join("target.txt");
    std::fs::write(&path, "first\nsecond\n").unwrap();
    app.state.recent_files = vec![path.clone()];
    app.open_picker();
    app.overlays.picker.input.set_text("word wrap");
    app.picker_refresh();
    assert!(matches!(
        app.overlays.picker.quick_hit(0),
        Some(crate::app::workspace::picker::QuickHit::Setting(
            crate::layout::Setting::WordWrap
        ))
    ));
    app.overlays.picker.input.set_text("target.txt:2:3");
    app.picker_refresh();
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.path.as_ref(), Some(&path));
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 2));
    app.open_picker();
    assert_eq!(app.overlays.picker.hits.len(), 1);
    app.overlays.picker.input.set_text("does-not-exist.txt:1");
    app.picker_refresh();
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.goto.is_none());
    app.clear_recent();
    assert!(!app.overlays.picker.open);
    assert!(app.overlays.picker.locations.is_empty());
    app.open_picker();
    assert!(app.overlays.picker.hits.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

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
            .file(app.overlays.picker.quick_file(i).unwrap())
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
fn quick_open_finds_settings_but_dangerous_commands_require_explicit_mode_and_confirmation() {
    let dir = search_folder("picker-unified");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.open_path(&root.join("src/main.rs"));

    app.open_picker();
    app.overlays.picker.input.set_text("word wrap");
    app.picker_refresh();
    let word_wrap =
        crate::app::workspace::picker::QuickHit::Setting(crate::layout::Setting::WordWrap);
    assert!(app.overlays.picker.quick_hits().any(|hit| hit == word_wrap));
    for query in ["Clear Recent", "Close All", "Replace All in Files"] {
        app.overlays.picker.input.set_text(query);
        app.picker_refresh();
        assert!(app.overlays.picker.hits.is_empty());
    }

    // The dedicated command palette still requires confirmation for destructive actions.
    app.open_palette();
    app.overlays.picker.input.set_text(">Close All");
    app.picker_refresh();
    assert!(app.picker_lists_commands());
    let close_all_pos = app.overlays.picker.hits.iter().position(|&hi| {
        crate::app::palette().get(hi) == Some(&crate::keymap::Action::CloseAllTabs)
    });
    let pos = close_all_pos.expect("close all is still available through >");
    app.overlays.picker.selected = pos;
    app.picker_accept();
    assert_eq!(app.overlays.picker.armed_confirm, Some(pos));
    assert!(app.overlays.picker.open);
    app.picker_accept();
    assert!(!app.overlays.picker.open);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn product_search_dialog_supports_title_only_folder_scope_and_body_matches() {
    use crate::app::PickerPart;

    let dir = search_folder("product-search-dialog");
    let root = dir.join("Garden");
    let guides = root.join("guides");
    let notes = root.join("notes");
    std::fs::create_dir_all(&guides).unwrap();
    std::fs::create_dir_all(&notes).unwrap();
    let welcome = root.join("Welcome.md");
    let setup = guides.join("setup.md");
    let diary = notes.join("diary.md");
    std::fs::write(&welcome, "# Welcome\nOverview page\n").unwrap();
    std::fs::write(
        &setup,
        "# Setup\nContains secret nebula_magic keyword inside body text\n",
    )
    .unwrap();
    std::fs::write(&diary, "# Diary\nQuiet afternoon note\n").unwrap();

    let mut app = app_with(&root, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&welcome);
    app.relayout();
    paint(&mut app);

    app.open_picker();
    assert!(app.product_search_dialog());
    assert!(app.product_search_shows_filters());
    let (send, receive) = std::sync::mpsc::channel();
    send.send(crate::app::workspace::note_search::index_notes(&root, &[]))
        .unwrap();
    app.overlays.picker.notebook_cache.folders = vec![root];
    app.overlays.picker.notebook_cache.response = Some(receive);
    app.overlays.picker.notebook_cache.dirty = false;
    app.poll_notebook_search();
    paint(&mut app);

    // 1. Body full-text search finds setup.md and extracts a readable snippet.
    app.overlays.picker.input.set_text("nebula_magic");
    app.picker_refresh();
    paint(&mut app);
    let picker = &app.overlays.picker;
    let setup_row = (0..picker.hits.len())
        .find(|&row| {
            picker
                .quick_file(row)
                .and_then(|i| picker.index.file(i))
                .is_some_and(|file| file.path == "guides/setup.md")
        })
        .expect("body keyword match should include setup.md");
    assert!(picker.quick_snippet(setup_row).is_some());

    // 2. 仅搜索标题时，正文和目录名都不参与匹配。
    app.press_picker_part(PickerPart::ToggleTitleOnly);
    assert_eq!(app.overlays.picker.search_field, SearchField::Name);
    assert!(app.overlays.picker.hits.is_empty());

    app.overlays.picker.input.set_text("guides");
    app.picker_refresh();
    assert!(app.overlays.picker.hits.is_empty());

    app.press_picker_part(PickerPart::ToggleTitleOnly);
    assert_eq!(app.overlays.picker.search_field, SearchField::All);
    assert!(!app.overlays.picker.hits.is_empty());

    // 3. Opening searchable folder popover, filtering/selecting `guides`, scopes results to guides/.
    app.overlays.picker.input.set_text("");
    app.picker_refresh();
    app.press_picker_part(PickerPart::ToggleFolderDropdown);
    paint(&mut app);
    assert!(app.overlays.picker.folder_dropdown_open);
    assert!(
        app.overlays
            .picker
            .folder_options
            .iter()
            .any(|opt| opt.path == "guides")
    );

    let guides_opt = app
        .overlays
        .picker
        .folder_options
        .iter()
        .position(|opt| opt.path == "guides")
        .unwrap();
    app.press_picker_part(PickerPart::SelectFolderOption(guides_opt));
    assert_eq!(app.overlays.picker.scope_folder(), Some("guides"));
    assert!(!app.overlays.picker.hits.is_empty());
    assert!(app.overlays.picker.hits.iter().all(|idx| {
        app.overlays
            .picker
            .index
            .file(app.overlays.picker.quick_file(*idx).unwrap())
            .is_some_and(|f| f.path.starts_with("guides/"))
    }));

    // 4. `picker_copy_selected_path` flashes and copies relative path, `picker_accept_in_new_tab` promotes to multi-tab.
    assert!(app.picker_copy_selected_path());
    app.picker_accept_in_new_tab();
    assert!(!app.overlays.picker.open);
    assert_eq!(app.editor.documents.len(), 2);

    let _ = std::fs::remove_dir_all(&dir);
}

/// 验证产品化 `⌘P` 搜索弹窗默认收起筛选栏，展开后经由 `plinth-cpui` `FilterPill`、`IconButton` 与 `ListItem`
/// 注册筛选胶囊、优先清除按钮及目录下拉列表命中矩形，并通过真实鼠标点击驱动状态切换。
#[test]
fn product_search_dialog_cpui_widgets_register_hits_and_prioritize_clear_button() {
    use crate::app::PickerPart;

    let dir = search_folder("product-search-dialog-cpui");
    let root = dir.join("Garden");
    let guides = root.join("guides");
    std::fs::create_dir_all(&guides).unwrap();
    let welcome = root.join("Welcome.md");
    let setup = guides.join("setup.md");
    std::fs::write(&welcome, "# Welcome\nOverview page\n").unwrap();
    std::fs::write(&setup, "# Setup\nGuide page\n").unwrap();

    let mut app = app_with(&root, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_path(&welcome);
    app.relayout();
    paint(&mut app);

    app.open_picker();
    let (send, receive) = std::sync::mpsc::channel();
    send.send(crate::app::workspace::note_search::index_notes(&root, &[]))
        .unwrap();
    app.overlays.picker.notebook_cache.folders = vec![root];
    app.overlays.picker.notebook_cache.response = Some(receive);
    app.overlays.picker.notebook_cache.dirty = false;
    app.poll_notebook_search();
    paint(&mut app);

    // 默认收起筛选栏。
    assert!(!app.overlays.picker.filters_open);
    let filter_btn = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleFilterBar)
        .expect("ToggleFilterBar button registered");
    press(&mut app, filter_btn);
    paint(&mut app);
    assert!(app.overlays.picker.filters_open);

    let title_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleTitleOnly)
        .expect("ToggleTitleOnly FilterPill rect registered");
    let scope_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleFolderDropdown)
        .expect("ToggleFolderDropdown FilterPill rect registered");

    // 1. 点击 `FilterPill` 开启「仅搜索标题」。
    app.on_mouse_move(
        title_rect.x + title_rect.w * 0.5,
        title_rect.y + title_rect.h * 0.5,
    );
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.overlays.picker.search_field, SearchField::Name);

    // 2. 点击目录范围 `FilterPill` 打开下拉列表，再点击 `ListItem` 行选择 `guides`。
    app.on_mouse_move(
        scope_rect.x + scope_rect.w * 0.5,
        scope_rect.y + scope_rect.h * 0.5,
    );
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    assert!(app.overlays.picker.folder_dropdown_open);

    let guides_idx = app
        .overlays
        .picker
        .folder_options
        .iter()
        .position(|opt| opt.path == "guides")
        .expect("guides option present");
    let guides_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::SelectFolderOption(guides_idx))
        .expect("ListItem SelectFolderOption rect registered");
    app.on_mouse_move(
        guides_rect.x + guides_rect.w * 0.5,
        guides_rect.y + guides_rect.h * 0.5,
    );
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    assert!(!app.overlays.picker.folder_dropdown_open);
    assert_eq!(app.overlays.picker.scope_folder(), Some("guides"));

    // 3. 选中目录后，内嵌清除按钮 `ClearFolderScope` 优先于外层 `ToggleFolderDropdown`。
    let clear_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ClearFolderScope)
        .expect("ClearFolderScope rect registered");
    let dropdown_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleFolderDropdown)
        .expect("ToggleFolderDropdown rect registered");
    let (cx, cy) = (
        clear_rect.x + clear_rect.w * 0.5,
        clear_rect.y + clear_rect.h * 0.5,
    );
    assert!(dropdown_rect.contains(cx, cy));
    assert_eq!(
        app.hits.picker_parts.at(cx, cy),
        Some(&PickerPart::ClearFolderScope),
        "ClearFolderScope must beat ToggleFolderDropdown on overlap"
    );

    app.on_mouse_move(cx, cy);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.overlays.picker.scope_folder(), None);
    assert!(!app.overlays.picker.folder_dropdown_open);

    // 4. `+ 筛选` 菜单与修改时间筛选芯片可以展开、选中并单独清除。
    paint(&mut app);
    let add_filter_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleAddFilterMenu)
        .expect("ToggleAddFilterMenu FilterPill rect registered");
    press(&mut app, add_filter_rect);
    paint(&mut app);
    assert!(app.overlays.picker.add_filter_menu.is_some());

    let days7_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::SetModifiedFilter(Some(
            crate::app::workspace::picker::ModifiedFilter::Days7,
        )))
        .expect("Days7 menu row rect registered");
    press(&mut app, days7_rect);
    paint(&mut app);
    assert_eq!(
        app.overlays.picker.modified_filter,
        Some(crate::app::workspace::picker::ModifiedFilter::Days7)
    );
    assert!(!app.overlays.picker.hits.is_empty());

    let clear_modified_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ClearModifiedFilter)
        .expect("ClearModifiedFilter rect registered");
    press(&mut app, clear_modified_rect);
    assert_eq!(app.overlays.picker.modified_filter, None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_dialog_closes_on_blank_and_blocked_clicks_and_dismisses_popovers_first() {
    use crate::app::PickerPart;
    use crate::app::StartAction as Entry;

    // 1. 无工作区起始页空白处点击（Target::None）与顶栏点击（Target::TitleBar）均关闭弹窗。
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.relayout();
    paint(&mut app);
    assert!(app.is_start_home());

    app.run_start_action(Entry::QuickOpen);
    paint(&mut app);
    assert!(app.overlays.picker.open);

    // 点击窗口左下角空白画布区域（不在任何 StartAction 按钮或弹窗内）。
    let blank = (40.0, app.layout.window.h - 60.0);
    assert!(!app.layout.picker.contains(blank.0, blank.1));
    assert!(app.hits.start.at(blank.0, blank.1).is_none());
    click(&mut app, blank);
    assert!(!app.overlays.picker.open);

    // 再次打开后点击顶栏空白区域。
    app.run_start_action(Entry::QuickOpen);
    paint(&mut app);
    assert!(app.overlays.picker.open);
    let top_mid = (app.layout.window.w * 0.5, 14.0);
    click(&mut app, top_mid);
    assert!(!app.overlays.picker.open);

    // 2. 二级筛选气泡打开时，首次外部点击仅收起气泡，再次点击才关闭弹窗。
    let dir = search_folder("popover-first-dismiss");
    let root = dir.join("WS");
    std::fs::create_dir_all(root.join("notes")).unwrap();
    std::fs::write(root.join("notes/a.md"), "# A").unwrap();
    let mut ws_app = app_with(&root, false);
    ws_app.panels.sidebar.legacy_chrome = false;
    ws_app.open_picker();
    ws_app.press_picker_part(PickerPart::ToggleFilterBar);
    ws_app.press_picker_part(PickerPart::ToggleFolderDropdown);
    paint(&mut ws_app);
    assert!(ws_app.overlays.picker.folder_dropdown_open);

    let outside = (20.0, ws_app.layout.window.h - 20.0);
    click(&mut ws_app, outside);
    assert!(ws_app.overlays.picker.open);
    assert!(!ws_app.overlays.picker.folder_dropdown_open);

    click(&mut ws_app, outside);
    assert!(!ws_app.overlays.picker.open);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_dialog_list_height_aligns_to_whole_rows_and_isolates_workspace_scope() {
    use crate::app::PickerPart;
    use crate::app::workspace::picker::{SearchScope, picker_parts};

    let dir = search_folder("scope-and-height");
    let ws_a = dir.join("WorkspaceA");
    let ws_b = dir.join("WorkspaceB");
    std::fs::create_dir_all(ws_a.join("sub")).unwrap();
    std::fs::create_dir_all(&ws_b).unwrap();
    for i in 0..15 {
        std::fs::write(ws_a.join(format!("note-{i}.md")), format!("# Note {i}")).unwrap();
    }
    let other_file = ws_b.join("secret-other.md");
    std::fs::write(&other_file, "# Other").unwrap();

    let mut app = app_with(&ws_a, false);
    app.panels.sidebar.legacy_chrome = false;
    app.state.recent = vec![ws_a, ws_b];
    app.state.recent_files = vec![other_file.clone()];
    app.open_picker();
    paint(&mut app);

    // 列表高度必须严格等于「分组标题高度 + 整数个行高」，防止最后一行副标题被截断。
    for open_filters in [false, true] {
        if open_filters != app.overlays.picker.filters_open {
            app.press_picker_part(PickerPart::ToggleFilterBar);
            paint(&mut app);
        }
        let parts = picker_parts(&app, app.layout.picker);
        let header_h =
            app.overlays.picker.sections.len() as f32 * crate::layout::PickerParts::HEADER_H;
        let rem = (parts.list.h - header_h) % parts.row_height;
        assert!(
            rem.abs() < 0.01,
            "filters={open_filters}: list.h={} header_h={header_h} row_h={} rem={rem}",
            parts.list.h,
            parts.row_height
        );
    }

    // 默认作用域为当前工作区：空查询与关键词查询都不应混入其他工作区文件。
    assert_eq!(
        app.overlays.picker.search_scope,
        SearchScope::CurrentWorkspace
    );
    assert!(
        app.overlays
            .picker
            .quick_hits()
            .all(|h| !matches!(h, crate::app::workspace::picker::QuickHit::Location(_)))
    );
    app.overlays.picker.input.set_text("secret-other");
    app.picker_refresh();
    assert!(app.overlays.picker.hits.is_empty());

    // 显式切换到「全部工作区」后，可以检索到其他工作区文件与目录。
    app.press_picker_part(PickerPart::SelectScopeAllWorkspaces);
    assert!(!app.overlays.picker.hits.is_empty());

    // 过滤系统临时截图路径。
    let ephemeral = std::path::PathBuf::from(
        "/private/var/folders/xx/yy/T/TemporaryItems/NSIRD_screencaptureui_abc/clip.mov",
    );
    assert!(crate::app::workspace::picker::is_ephemeral_temp_path(
        &ephemeral
    ));
    assert!(!crate::app::workspace::picker::is_ephemeral_temp_path(
        &other_file
    ));

    let _ = std::fs::remove_dir_all(&dir);
}

fn ranked_garden(root: &Path) -> App {
    let mut app = app_with(root, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    app
}

fn first_file<'a>(app: &'a mut App, text: &str) -> Option<&'a str> {
    app.overlays.picker.input.set_text(text);
    app.picker_refresh();
    let p = &app.overlays.picker;
    Some(p.index.file(p.quick_file(0)?)?.name)
}

#[test]
fn folder_dropdown_hides_dotfiles_and_collapses_nested_folders_into_a_tree() {
    let dir = search_folder("picker-folder-tree");
    std::fs::create_dir_all(dir.join(".obsidian")).unwrap();
    std::fs::create_dir_all(dir.join(".plinth")).unwrap();
    std::fs::create_dir_all(dir.join("notes/sub/deep")).unwrap();
    std::fs::create_dir_all(dir.join("projects")).unwrap();
    std::fs::write(dir.join(".obsidian/workspace.json"), "{}").unwrap();
    std::fs::write(dir.join(".plinth/config.json"), "{}").unwrap();
    std::fs::write(dir.join("notes/top.md"), "# Top").unwrap();
    std::fs::write(dir.join("notes/sub/deep/leaf.md"), "# Leaf").unwrap();
    std::fs::write(dir.join("projects/app.rs"), "fn main() {}").unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.files_show_hidden = Some(false);
    app.open_picker();
    app.press_picker_part(PickerPart::ToggleFolderDropdown);
    paint(&mut app);

    // 默认树形视图：不包含 .obsidian / .plinth，且子目录默认折叠。
    let paths: Vec<_> = app
        .overlays
        .picker
        .folder_options
        .iter()
        .map(|o| (o.path.as_str(), o.depth, o.has_children, o.expanded))
        .collect();
    assert!(!paths.iter().any(|(p, ..)| p.starts_with('.')));
    assert!(paths.contains(&("notes", 0, true, false)));
    assert!(paths.contains(&("projects", 0, false, false)));
    assert!(!paths.iter().any(|(p, ..)| p.starts_with("notes/")));

    // 点击渲染出来的折叠箭头 ToggleFolderNode(0) 展开 notes -> 显示 notes/sub（但 notes/sub/deep 仍折叠）。
    let notes_idx = app
        .overlays
        .picker
        .folder_options
        .iter()
        .position(|o| o.path == "notes")
        .unwrap();
    let chev_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleFolderNode(notes_idx))
        .expect("ToggleFolderNode rect registered");
    app.on_mouse_move(
        chev_rect.x + chev_rect.w * 0.5,
        chev_rect.y + chev_rect.h * 0.5,
    );
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    let paths: Vec<_> = app
        .overlays
        .picker
        .folder_options
        .iter()
        .map(|o| (o.path.as_str(), o.depth))
        .collect();
    assert!(paths.contains(&("notes", 0)));
    assert!(paths.contains(&("notes/sub", 1)));
    assert!(!paths.iter().any(|(p, _)| *p == "notes/sub/deep"));

    // 展开 notes/sub -> 显示 notes/sub/deep。
    let sub_idx = app
        .overlays
        .picker
        .folder_options
        .iter()
        .position(|o| o.path == "notes/sub")
        .unwrap();
    app.press_picker_part(PickerPart::ToggleFolderNode(sub_idx));
    assert!(
        app.overlays
            .picker
            .folder_options
            .iter()
            .any(|o| o.path == "notes/sub/deep" && o.depth == 2)
    );

    // 搜索模式扁平匹配并保留父路径面包屑。
    app.overlays.picker.folder_query.set_text("deep");
    app.refresh_folder_dropdown_options();
    assert_eq!(app.overlays.picker.folder_options.len(), 1);
    assert_eq!(app.overlays.picker.folder_options[0].path, "notes/sub/deep");
    assert_eq!(app.overlays.picker.folder_options[0].name, "deep");
    assert_eq!(app.overlays.picker.folder_options[0].parent, "notes/sub");
    assert_eq!(app.overlays.picker.folder_options[0].depth, 0);

    // 快捷菜单「隐藏代码与配置文件」同步隐藏 projects/（仅含 app.rs）。
    app.overlays.picker.folder_query.set_text("");
    app.open_context_menu(
        crate::app::input::context_menu::MenuTarget::TreeTools,
        (20.0, 30.0),
    );
    app.run_menu_command(crate::app::input::context_menu::MenuCommand::NotebookHideCodeAndConfig);
    let paths: Vec<_> = app
        .overlays
        .picker
        .folder_options
        .iter()
        .map(|o| o.path.as_str())
        .collect();
    assert!(!paths.contains(&"projects"));
    assert!(paths.contains(&"notes"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_dialog_preview_reuses_markdown_typesetter_and_scrolls_without_note_index() {
    let dir = search_folder("picker-md-preview");
    let rich_md = dir.join("rich.md");
    let mut body = String::from(
        "---\ntitle: rich\n---\n\n# rich\n\n## Section\n\n**Bold** and `inline` text.\n\n![missing](missing.png)\n\n- First item\n- Second item\n\n- [x] Done\n- [ ] Todo\n\n> Quoted line\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n",
    );
    for i in 0..20 {
        body.push_str(&format!("Paragraph {i} with enough content to exceed the preview card height and require scrolling.\n\n"));
    }
    std::fs::write(&rich_md, body).unwrap();
    std::fs::write(dir.join("code.rs"), "pub fn answer() -> u32 {\n    42\n}\n").unwrap();
    std::fs::write(dir.join("blank.md"), "").unwrap();
    std::fs::write(dir.join("resume.pdf"), b"%PDF-1.4\n%fake\n").unwrap();
    // Valid 1x1 PNG image bytes.
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8,
        0xCF, 0xC0, 0xF0, 0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    std::fs::write(dir.join("dot.png"), TINY_PNG).unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.state.quick_search_preview = true;
    app.open_picker();
    app.overlays.picker.notebook_cache.index = None;
    app.overlays.picker.input.set_text("rich.md");
    app.picker_refresh();
    paint(&mut app);

    let cache = app
        .overlays
        .picker
        .preview_cache
        .as_ref()
        .expect("preview cache should be built without note index");
    assert_eq!(cache.path, plinth_editor::canonical_path(&rich_md));
    match &cache.content {
        crate::app::workspace::picker::PreviewContent::Blocks {
            blocks,
            total_height,
            ..
        } => {
            assert!(!blocks.is_empty());
            assert!(*total_height > 0.0);
            // Ensure no broken standalone image pill ("missing.png") leaked into blocks.
            assert!(
                !blocks.iter().any(|b| b.text().contains("missing.png")),
                "standalone image-only paragraph should be pruned in preview"
            );
            // Ensure loose list (First item, Second item, Done, Todo -> 4 items) uses em-scale
            // spacing (~20px line + ~6px gap ≈ 99px) rather than giant pixel-unit gaps (> 300px).
            let list_block = blocks
                .iter()
                .find(|b| b.text().contains("First item") && b.text().contains("Second item"))
                .expect("bullet list block should exist");
            assert!(
                list_block.height < 140.0,
                "expected compact 4-item list height (< 140px), got {}",
                list_block.height
            );
        }
        _ => panic!("expected rich.md to render PreviewContent::Blocks"),
    }

    // Ensure portrait preview card proportions when window height allows.
    app.layout.window = Rect::new(0.0, 0.0, 1280.0, 840.0);
    app.relayout();
    paint(&mut app);
    let parts = crate::app::workspace::picker::picker_parts(&app, app.picker_rect());
    let preview = parts.preview.expect("preview rect should exist");
    assert!(
        preview.h > preview.w,
        "expected portrait preview pane (h > w), got {}x{}",
        preview.w,
        preview.h
    );
    let before = app.overlays.picker.preview_scroll;
    app.on_mouse_move(preview.x + 24.0, preview.y + 80.0);
    app.on_wheel(winit::event::MouseScrollDelta::PixelDelta(
        winit::dpi::PhysicalPosition::new(0.0, -120.0),
    ));
    assert!(app.overlays.picker.preview_scroll > before);

    // Copying path while preview is open triggers inline checkmark state without bottom status flash.
    app.status.message = None;
    app.press_picker_part(PickerPart::PreviewCopyPath);
    assert!(app.overlays.picker.preview_copied.is_some());
    assert!(app.status.message.is_none());

    // Copying path when preview is closed falls back to top-right Done toast without status flash.
    app.state.quick_search_preview = false;
    app.relayout();
    app.status.message = None;
    app.notice.text = None;
    assert!(app.picker_copy_selected_path());
    assert!(app.overlays.picker.preview_copied.is_none());
    assert!(app.notice.text.is_some());
    assert_eq!(app.notice.kind, crate::app::NoticeKind::Done);
    assert!(app.status.message.is_none());
    app.state.quick_search_preview = true;
    app.relayout();

    app.overlays.picker.input.set_text("code.rs");
    app.picker_refresh();
    paint(&mut app);
    let code_cache = app
        .overlays
        .picker
        .preview_cache
        .as_ref()
        .expect("code preview cache should be built");
    assert_eq!(
        code_cache.path,
        plinth_editor::canonical_path(&dir.join("code.rs"))
    );
    assert!(matches!(
        &code_cache.content,
        crate::app::workspace::picker::PreviewContent::Blocks { blocks, .. } if !blocks.is_empty()
    ));
    assert_eq!(app.overlays.picker.preview_scroll, 0.0);

    // Blank markdown note -> EmptyNote state with size 0.
    app.overlays.picker.input.set_text("blank.md");
    app.picker_refresh();
    paint(&mut app);
    let blank_cache = app.overlays.picker.preview_cache.as_ref().unwrap();
    assert_eq!(blank_cache.file_size, Some(0));
    assert!(matches!(
        blank_cache.content,
        crate::app::workspace::picker::PreviewContent::EmptyNote
    ));

    // PDF attachment -> Attachment state with file_size.
    app.overlays.picker.input.set_text("resume.pdf");
    app.picker_refresh();
    paint(&mut app);
    let pdf_cache = app.overlays.picker.preview_cache.as_ref().unwrap();
    assert_eq!(pdf_cache.file_size, Some(b"%PDF-1.4\n%fake\n".len() as u64));
    assert!(matches!(
        pdf_cache.content,
        crate::app::workspace::picker::PreviewContent::Attachment
    ));

    // Small PNG image -> Image thumbnail decoded cleanly.
    app.overlays.picker.input.set_text("dot.png");
    app.picker_refresh();
    paint(&mut app);
    let img_cache = app.overlays.picker.preview_cache.as_ref().unwrap();
    assert!(matches!(
        &img_cache.content,
        crate::app::workspace::picker::PreviewContent::Image(px) if px.width == 1 && px.height == 1
    ));

    // Empty search results render both left & right luxury empty states without panicking.
    app.overlays.picker.input.set_text("zzz_no_such_file_xyz");
    app.picker_refresh();
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn hover_preview_switches_selected_row_immediately() {
    let dir = search_folder("picker-hover-instant");
    for name in ["a.md", "b.md", "c.md", "d.md"] {
        std::fs::write(dir.join(name), format!("# {name}\n\nbody")).unwrap();
    }

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.state.quick_search_preview = true;
    app.open_picker();
    paint(&mut app);

    let parts = crate::app::workspace::picker::picker_parts(&app, app.picker_rect());
    let preview = parts.preview.expect("split preview expected");
    assert!(preview.x > parts.list.x);
    assert!(app.overlays.picker.hits.len() >= 3);

    let r0 = parts.row(0, app.overlays.picker.scroll);
    let r1 = parts.row(1, app.overlays.picker.scroll);
    let r2 = parts.row(2, app.overlays.picker.scroll);
    app.on_mouse_move(r0.x + 60.0, r0.y + r0.h * 0.5);
    assert_eq!(app.overlays.picker.selected, 0);

    // Moving to row 1 switches selection immediately with no dwell delay.
    app.on_mouse_move(r1.x + 60.0, r1.y + r1.h * 0.5);
    assert_eq!(app.overlays.picker.selected, 1);

    // Moving to row 2 switches immediately as well.
    app.on_mouse_move(r2.x + 60.0, r2.y + r2.h * 0.5);
    assert_eq!(app.overlays.picker.selected, 2);

    // Moving into the preview card keeps the current row selected.
    app.on_mouse_move(preview.x + 40.0, preview.y + 80.0);
    assert_eq!(app.overlays.picker.selected, 2);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_input_shows_text_cursor_and_clicks_place_caret_and_refocus() {
    use winit::window::CursorIcon;

    let dir = search_folder("picker-input-cursor");
    std::fs::create_dir_all(dir.join("notes")).unwrap();
    std::fs::write(dir.join("notes/hello.md"), "# Hello").unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    app.overlays.picker.input.set_text("hello");
    app.picker_refresh();
    paint(&mut app);

    let input_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::SearchInput)
        .expect("SearchInput well registered");
    let clear_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ClearSearchInput)
        .expect("ClearSearchInput button registered");
    let preview_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleQuickPreview)
        .expect("ToggleQuickPreview button registered");
    let filter_rect = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::ToggleFilterBar)
        .expect("ToggleFilterBar button registered");

    // Hovering input well gives Text (I-beam) cursor; buttons keep Default arrow cursor.
    app.on_mouse_move(input_rect.x + 40.0, input_rect.y + input_rect.h * 0.5);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    for btn in [clear_rect, preview_rect, filter_rect] {
        app.on_mouse_move(btn.x + btn.w * 0.5, btn.y + btn.h * 0.5);
        assert_eq!(app.pointer.cursor_icon, CursorIcon::Default);
    }

    // Clicking inside the text area places caret and starts EditorDrag::Field.
    app.on_mouse_move(input_rect.x + 30.0, input_rect.y + input_rect.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.focus, Focus::Picker);
    assert_eq!(
        app.pointer.drag,
        crate::app::Drag::Editor(crate::app::EditorDrag::Field)
    );
    assert!(app.overlays.picker.input.caret() <= "hello".len());
    app.on_mouse_up(MouseButton::Left);

    // Folder dropdown search input shows I-beam cursor; clicking main search bar dismisses popover and refocuses.
    app.press_picker_part(PickerPart::ToggleFilterBar);
    paint(&mut app);
    app.press_picker_part(PickerPart::ToggleFolderDropdown);
    paint(&mut app);
    let folder_input = app
        .hits
        .picker_parts
        .rect_of(&PickerPart::FolderDropdownInput)
        .expect("FolderDropdownInput well registered");
    app.on_mouse_move(folder_input.x + 30.0, folder_input.y + folder_input.h * 0.5);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::Text);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.overlays.picker.folder_dropdown_open);

    app.on_mouse_move(input_rect.x + 36.0, input_rect.y + input_rect.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.overlays.picker.folder_dropdown_open);
    assert_eq!(app.focus, Focus::Picker);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn standalone_file_mode_supports_search_dialog_preview_and_copy() {
    let dir = search_folder("picker-standalone-preview");
    let solo = dir.join("solo.md");
    let recent_note = dir.join("recent_note.md");
    let mut solo_body = String::from("# Solo\n\nStandalone preview body.\n\n");
    for i in 0..24 {
        solo_body.push_str(&format!(
            "Standalone paragraph {i} with enough text to scroll inside the portrait preview.\n\n"
        ));
    }
    std::fs::write(&solo, solo_body).unwrap();
    std::fs::write(&recent_note, "# Recent\n\nRecent note body.\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.layout.window = Rect::new(0.0, 0.0, 1280.0, 840.0);
    app.state.quick_search_preview = true;
    app.open_path(&solo);
    app.state.recent_files.push(recent_note);
    assert!(app.editor.root().is_none());

    app.open_picker();
    paint(&mut app);

    assert!(app.product_search_shows_preview());
    assert!(!app.product_search_shows_filters());
    assert!(
        app.hits
            .picker_parts
            .rect_of(&PickerPart::ToggleQuickPreview)
            .is_some()
    );
    assert!(
        app.hits
            .picker_parts
            .rect_of(&PickerPart::ToggleFilterBar)
            .is_none()
    );

    let parts = crate::app::workspace::picker::picker_parts(&app, app.picker_rect());
    let preview = parts
        .preview
        .expect("standalone mode should show preview pane");
    assert!(preview.h > preview.w);

    let cache = app
        .overlays
        .picker
        .preview_cache
        .as_ref()
        .expect("standalone file should populate preview_cache");
    assert!(matches!(
        cache.content,
        crate::app::workspace::picker::PreviewContent::Blocks { .. }
    ));
    let total_height = cache.total_height();

    let before = app.overlays.picker.preview_scroll;
    app.on_mouse_move(preview.x + 24.0, preview.y + 80.0);
    app.on_wheel(winit::event::MouseScrollDelta::PixelDelta(
        winit::dpi::PhysicalPosition::new(0.0, -120.0),
    ));
    if total_height > preview.h - 90.0 {
        assert!(app.overlays.picker.preview_scroll > before);
    }

    app.status.message = None;
    app.press_picker_part(PickerPart::PreviewCopyPath);
    assert!(app.overlays.picker.preview_copied.is_some());
    assert!(app.status.message.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn indexing_skeleton_waits_for_grace_period_before_showing() {
    use crate::app::workspace::picker::IndexingDelay;

    let dir = search_folder("picker-indexing-skeleton");
    std::fs::write(dir.join("note.md"), "# Note\n").unwrap();

    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.state.quick_search_preview = true;
    app.open_picker();
    // Simulate an active in-flight notebook content scan with no hits yet.
    let (_tx, rx) = std::sync::mpsc::channel();
    app.overlays.picker.notebook_cache.response = Some(rx);
    app.overlays.picker.input.set_text("note");
    app.overlays.picker.hits.clear();
    app.overlays.picker.indexing_delay = IndexingDelay::Idle;

    let t0 = Instant::now();
    assert!(app.picker_indexing_active());
    let due = app
        .sync_picker_indexing_delay(t0)
        .expect("should schedule skeleton grace timer");
    assert!(due.duration_since(t0) >= std::time::Duration::from_millis(200));
    assert!(!app.picker_show_indexing_skeleton());
    paint(&mut app);

    // After grace period elapses, skeleton becomes visible and paints cleanly.
    assert!(app.sync_picker_indexing_delay(due).is_none());
    assert!(app.picker_show_indexing_skeleton());
    paint(&mut app);

    // Once scan finishes and hits arrive, delay resets cleanly back to Idle.
    app.overlays.picker.notebook_cache.response = None;
    app.overlays.picker.hits.push(0);
    assert!(app.sync_picker_indexing_delay(due).is_none());
    assert_eq!(app.overlays.picker.indexing_delay, IndexingDelay::Idle);
    assert!(!app.picker_show_indexing_skeleton());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn workspace_search_excludes_keep_the_tree_and_refresh_the_folder_picker() {
    let (mut app, root) = note_app("search-only-excludes");
    let nested = root.join("Recipes/茶.md");
    let config = root.join(".plinth/config.json");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, r#"{"search":{"exclude":["Recipes","*.txt"]}}"#).unwrap();
    app.apply_changes(plinth_editor::Changes {
        paths: vec![config.clone()],
        rescan: false,
    });
    app.open_picker();
    app.refresh_folder_dropdown_options();
    assert!(
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .row_of(&root.join("Recipes"))
            .is_some()
    );
    let picker = &app.overlays.picker;
    assert!(picker.index.position_of(&nested).is_none());
    assert!(picker.index.position_of(&root.join("薄荷.md")).is_some());
    assert!(
        !picker
            .folder_options
            .iter()
            .any(|opt| opt.path == "Recipes")
    );
    let index = crate::app::workspace::note_search::index_notes(&root, &app.search_excludes());
    assert!(!index.notes.iter().any(|note| note.path == nested));
    app.close_picker();
    app.focus_global_search(true, Some("薄荷".into()));
    finish_search(&mut app);
    let results = &app.panels.global.engine.results;
    assert!(results.iter().any(|file| file.relative == "薄荷.md"));
    assert!(
        !results
            .iter()
            .any(|file| file.path == nested || file.relative == "config.txt")
    );
    std::fs::remove_file(&config).unwrap();
    app.apply_changes(plinth_editor::Changes {
        paths: vec![config],
        rescan: false,
    });
    finish_search(&mut app);
    assert!(
        app.panels
            .global
            .engine
            .results
            .iter()
            .any(|file| file.path == nested)
    );
    app.open_picker();
    app.refresh_folder_dropdown_options();
    assert!(
        app.overlays
            .picker
            .folder_options
            .iter()
            .any(|opt| opt.path == "Recipes")
    );
}

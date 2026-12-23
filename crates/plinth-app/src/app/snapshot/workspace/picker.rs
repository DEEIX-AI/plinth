//! 快速打开面板（⌘P）的测试：匹配与排序、最近打开、`文件:行:列` 跳转、选中项的移动、
//! 滚动与卡片高度动画。

use super::*;
use crate::app::workspace::picker::SearchField;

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
    app.overlays.picker.notebook_cache.folders = vec![root.clone()];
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

    // 2. Enabling TitleOnly hides body-only matches and path-only matches, keeping filename matches.
    app.press_picker_part(PickerPart::SearchField(SearchField::Name));
    assert_eq!(app.overlays.picker.search_field, SearchField::Name);
    assert!(app.overlays.picker.hits.is_empty());

    app.overlays.picker.input.set_text("guides");
    app.picker_refresh();
    assert!(app.overlays.picker.hits.is_empty());

    app.press_picker_part(PickerPart::SearchField(SearchField::All));
    app.picker_refresh();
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
            .any(|opt| opt == "guides")
    );

    let guides_opt = app
        .overlays
        .picker
        .folder_options
        .iter()
        .position(|opt| opt == "guides")
        .unwrap()
        + 1;
    app.press_picker_part(PickerPart::SelectFolderOption(guides_opt));
    assert_eq!(app.overlays.picker.scope_folder.as_deref(), Some("guides"));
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

/// 验证产品化 `⌘P` 搜索弹窗经由 `plinth-cpui` `FilterPill`、`IconButton` 与 `ListItem`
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
    app.overlays.picker.notebook_cache.folders = vec![root.clone()];
    app.overlays.picker.notebook_cache.response = Some(receive);
    app.overlays.picker.notebook_cache.dirty = false;
    app.poll_notebook_search();
    paint(&mut app);

    let title_rect = app
        .hits
        .picker_parts
        .iter()
        .find(|(_, part)| *part == PickerPart::SearchField(SearchField::Name))
        .map(|(r, _)| *r)
        .expect("File name segment rect registered");
    let scope_rect = app
        .hits
        .picker_parts
        .iter()
        .find(|(_, part)| *part == PickerPart::ToggleFolderDropdown)
        .map(|(r, _)| *r)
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
        .position(|opt| opt == "guides")
        .expect("guides option present")
        + 1;
    let guides_rect = app
        .hits
        .picker_parts
        .iter()
        .find(|(_, part)| *part == PickerPart::SelectFolderOption(guides_idx))
        .map(|(r, _)| *r)
        .expect("ListItem SelectFolderOption rect registered");
    app.on_mouse_move(
        guides_rect.x + guides_rect.w * 0.5,
        guides_rect.y + guides_rect.h * 0.5,
    );
    app.on_mouse_down(MouseButton::Left);
    paint(&mut app);
    assert!(!app.overlays.picker.folder_dropdown_open);
    assert_eq!(app.overlays.picker.scope_folder.as_deref(), Some("guides"));

    // 3. 选中目录后，内嵌清除按钮 `ClearFolderScope` 优先于外层 `ToggleFolderDropdown`。
    let clear_pos = app
        .hits
        .picker_parts
        .iter()
        .position(|(_, part)| *part == PickerPart::ClearFolderScope)
        .expect("ClearFolderScope rect registered");
    let dropdown_pos = app
        .hits
        .picker_parts
        .iter()
        .position(|(_, part)| *part == PickerPart::ToggleFolderDropdown)
        .expect("ToggleFolderDropdown rect registered");
    assert!(
        clear_pos < dropdown_pos,
        "ClearFolderScope must precede ToggleFolderDropdown in picker_parts"
    );

    let clear_rect = app.hits.picker_parts[clear_pos].0;
    app.on_mouse_move(
        clear_rect.x + clear_rect.w * 0.5,
        clear_rect.y + clear_rect.h * 0.5,
    );
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.overlays.picker.scope_folder, None);
    assert!(!app.overlays.picker.folder_dropdown_open);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quick_search_combines_files_settings_commands_and_workspaces_without_crossing_scope() {
    use crate::app::workspace::picker::QuickHit;
    use crate::keymap::Action;
    use crate::layout::Setting;
    let (mut app, root) = note_app("quick-mixed");
    let other = root.parent().unwrap().join("个人知识库");
    std::fs::create_dir_all(&other).unwrap();
    app.state.recent = vec![root.clone(), other.clone()];
    app.config.remember_recent_files = Some(true);
    app.open_path(&root.join("薄荷.md"));
    app.open_picker();
    assert!(
        app.overlays
            .picker
            .quick_hits()
            .any(|hit| hit == QuickHit::Location(0))
    );
    for (text, expected) in [
        ("grzsk", QuickHit::Location(0)),
        ("行距", QuickHit::Setting(Setting::LineHeight)),
        ("dzjms", QuickHit::Setting(Setting::MarkdownTypewriter)),
        ("typewriter", QuickHit::Setting(Setting::MarkdownTypewriter)),
        ("自动存储", QuickHit::Setting(Setting::AutoSave)),
        ("New Window", QuickHit::Command(Action::NewWindow)),
    ] {
        app.overlays.picker.input.set_text(text);
        app.picker_refresh();
        paint(&mut app);
        assert_eq!(
            app.quick_open_selection(),
            Some(expected),
            "{text}: {:?}",
            app.overlays.picker.quick_hits().collect::<Vec<_>>()
        );
        app.press_picker_part(PickerPart::SearchField(SearchField::Name));
        assert!(app.overlays.picker.hits.is_empty());
        app.press_picker_part(PickerPart::SearchField(SearchField::All));
    }
    app.overlays.picker.input.set_text("自动保存");
    app.picker_refresh();
    assert!(!app.picker_copy_selected_path());
    app.picker_accept();
    assert!(app.settings.open);
    assert_eq!(app.settings.selected, Setting::AutoSave);
    assert!(app.settings.keyboard);
    app.close_settings();
    app.open_picker();
    app.overlays.picker.input.set_text("grzsk");
    app.picker_refresh();
    app.picker_accept();
    assert_eq!(app.editor.root(), Some(other.as_path()));
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn quick_search_file_wins_ties_and_commands_run_only_when_selected() {
    use crate::app::workspace::picker::QuickHit;
    use crate::keymap::Action;
    use crate::layout::Setting;
    let dir = sample_folder("quick-ties");
    let file = dir.join("自动保存.md");
    std::fs::write(&file, "自动保存").unwrap();
    std::fs::write(dir.join("会议纪要.md"), "hello").unwrap();
    for i in 0..28 {
        std::fs::write(dir.join(format!("history-year-july-yes-{i}.md")), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    for q in ["hyjy", "huiyijiyao", "会议记要"] {
        app.overlays.picker.input.set_text(q);
        app.picker_refresh();
        let p = &app.overlays.picker;
        assert_eq!(
            p.quick_file(0)
                .and_then(|i| p.index.file(i))
                .map(|f| f.name),
            Some("会议纪要.md"),
            "{q}"
        );
        assert_eq!(app.picker_matched(0), [0, 1, 2, 3]);
    }
    app.overlays.picker.input.set_text("自动保存");
    app.picker_refresh();
    shoot(&mut app, "quick-file-and-setting");
    assert!(matches!(
        app.quick_open_selection(),
        Some(QuickHit::File(_))
    ));
    assert_eq!(
        app.overlays.picker.quick_hit(1),
        Some(QuickHit::Setting(Setting::AutoSave))
    );
    app.picker_accept();
    assert_eq!(app.editor.active().unwrap().name(), "自动保存.md");
    app.open_picker();
    app.overlays.picker.input.set_text("New File");
    app.picker_refresh();
    shoot(&mut app, "quick-command");
    assert_eq!(
        app.quick_open_selection(),
        Some(QuickHit::Command(Action::NewFile))
    );
    assert!(app.history.commands.is_empty());
    app.picker_accept();
    assert_eq!(app.history.commands.first(), Some(&Action::NewFile));
    assert!(!app.overlays.picker.open);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn quick_search_prefers_body_phrases_and_highlights_late_matches_over_directory_hits() {
    let root = sample_folder("quick-body-ranking");
    std::fs::create_dir_all(root.join("nebula")).unwrap();
    std::fs::write(root.join("a.md"), "nebula followed by comet").unwrap();
    std::fs::write(
        root.join("b.md"),
        format!("{}Nebula comet", "记录".repeat(2000)),
    )
    .unwrap();
    std::fs::write(root.join("nebula/other.md"), "no match").unwrap();
    std::fs::write(root.join("nebula/text.md"), "Nebula").unwrap();
    let mut app = app_with(&root, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    let root = app.editor.root().unwrap().to_path_buf();
    let index = crate::app::workspace::note_search::index_notes(&root, &[]);
    app.overlays.picker.notebook_cache.index = Some(std::sync::Arc::new(index));
    app.overlays.picker.input.set_text("nebula comet");
    app.picker_refresh();
    let p = &app.overlays.picker;
    let idx = p.quick_file(0).unwrap();
    assert_eq!(p.index.file(idx).unwrap().name, "b.md");
    let snippet = p.quick_snippet(0).unwrap();
    assert!(app.picker_matched(0).is_empty());
    assert!(snippet.text.contains("Nebula comet"));
    assert!(
        p.quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("Nebula comet")
    );
    assert_eq!(snippet.marks.len(), 11);
    assert_eq!(p.quick_hits().len(), 2);
    app.overlays.picker.input.set_text("nebula");
    app.picker_refresh();
    shoot(&mut app, "quick-body-and-path");
    let p = &app.overlays.picker;
    assert_eq!(p.quick_hits().len(), 4);
    assert_eq!(
        p.index.file(p.quick_file(3).unwrap()).unwrap().name,
        "other.md"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn quick_search_keeps_writes_in_the_palette_and_names_ahead_of_commands() {
    use crate::app::workspace::picker::QuickHit;
    use crate::keymap::Action;
    let dir = sample_folder("quick-safe-actions");
    for name in ["Saved Notes.md", "New File Ideas.md"] {
        std::fs::write(dir.join(name), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    for (q, expected) in [
        ("save", "Saved Notes.md"),
        ("New File", "New File Ideas.md"),
    ] {
        app.overlays.picker.input.set_text(q);
        app.picker_refresh();
        let p = &app.overlays.picker;
        assert_eq!(
            p.index.file(p.quick_file(0).unwrap()).unwrap().name,
            expected
        );
        assert!(
            !p.quick_hits()
                .any(|hit| hit == QuickHit::Command(Action::Save))
        );
    }
    let pos = app
        .overlays
        .picker
        .quick_hits()
        .position(|hit| hit == QuickHit::Command(Action::NewFile))
        .unwrap();
    app.overlays.picker.selected = pos;
    app.picker_accept_in_new_tab();
    assert!(app.overlays.picker.open);
    assert!(app.history.commands.is_empty());
    app.overlays.picker.input.set_text(">save");
    app.picker_refresh();
    assert_eq!(
        crate::app::palette()[app.overlays.picker.hits[0]],
        Action::Save
    );
}

#[test]
fn quick_search_promotes_recent_files_before_truncating_equal_matches() {
    let dir = sample_folder("quick-recent-cutoff");
    for n in 0..=plinth_editor::PICKER_MAX_RESULTS {
        std::fs::write(dir.join(format!("{n:03}-项目计划.md")), "").unwrap();
    }
    let mut app = app_with(&dir, false);
    let last = app.editor.root().unwrap().join(format!(
        "{:03}-项目计划.md",
        plinth_editor::PICKER_MAX_RESULTS
    ));
    app.open_path(&last);
    app.config.remember_recent_files = Some(true);
    app.open_picker();
    app.overlays.picker.input.set_text("xmjh");
    app.picker_refresh();
    let p = &app.overlays.picker;
    assert_eq!(p.index.absolute(p.quick_file(0).unwrap()), Some(last));
}

#[test]
fn quick_search_recent_rows_keep_their_target_and_clear_marks_on_refresh() {
    let root = sample_folder("quick-recent-rows");
    for name in ["会议纪要.md", "Plinth.md", "未打开.md"] {
        std::fs::write(root.join(name), "first\nsecond\n").unwrap();
    }
    let mut app = app_with(&root, false);
    app.open_path(&root.join("会议纪要.md"));
    app.open_path(&root.join("Plinth.md"));
    app.open_recent_files();
    let first_file = |app: &App| {
        let p = &app.overlays.picker;
        let i = p.quick_file(0)?;
        Some(p.index.file(i)?.name.to_owned())
    };
    assert_eq!(first_file(&app).as_deref(), Some("Plinth.md"));
    app.overlays.picker.input.set_text("hyjy");
    app.picker_refresh();
    assert_eq!(first_file(&app).as_deref(), Some("会议纪要.md"));
    assert_eq!(app.picker_matched(0), [0, 1, 2, 3]);
    app.overlays.picker.input.set_text("");
    app.picker_refresh();
    assert_eq!(first_file(&app).as_deref(), Some("Plinth.md"));
    assert!(app.picker_matched(0).is_empty());
    app.overlays.picker.input.set_text("未打开:2");
    app.picker_refresh();
    app.picker_accept();
    assert!(app.overlays.picker.open);
    assert!(app.overlays.picker.goto.is_none());
    app.close_picker();
    app.open_picker();
    app.overlays.picker.input.set_text("未打开:2");
    app.picker_refresh();
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.name(), "未打开.md");
    assert_eq!(doc.text().pos_to_line_col(doc.selection.head), (1, 0));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn writing_search_merges_translated_headings_and_keeps_assets_in_their_own_section() {
    use crate::app::PickerPart;
    use crate::app::workspace::picker::{SearchGroup, picker_parts};
    let root = sample_folder("inline-search").join("Garden");
    let assets = root.join("Tahoe.asset");
    std::fs::create_dir_all(&assets).unwrap();
    for n in 0..30 {
        std::fs::write(assets.join(format!("icon-{n}.svg")), "<svg/>").unwrap();
    }
    let name = "It's hard to justify Tahoe icons.md";
    std::fs::write(
        root.join(name),
        "# Tahoe 的图标令人难评\n菜单图标的设计。\n[Menu icons](hidden-url)\n",
    )
    .unwrap();
    std::fs::write(root.join("Icon notes.md"), "A visual guide.").unwrap();
    std::fs::write(root.join("Reading.md"), "A paragraph about icons.").unwrap();
    let mut app = app_with(&root, false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_picker();
    let root = app.editor.root().unwrap().to_owned();
    let index = crate::app::workspace::note_search::index_notes(&root, &[]);
    app.overlays.picker.notebook_cache.index = Some(std::sync::Arc::new(index));
    app.overlays.picker.input.set_text("icon");
    app.picker_refresh();
    paint(&mut app);
    let p = &app.overlays.picker;
    assert_eq!(p.index.file(p.quick_file(0).unwrap()).unwrap().name, name);
    assert!(p.quick_snippet(0).unwrap().text.contains("图标"));
    assert!(!app.picker_matched(0).is_empty());
    let group = p
        .sections
        .iter()
        .find(|s| s.group == SearchGroup::Attachments)
        .unwrap();
    assert!(group.more);
    assert_eq!(group.row, 3);
    let parts = picker_parts(&app, app.layout.picker);
    let first = parts.row(group.row, 0.0);
    assert_eq!(parts.row_at(first.y - 1.0, 0.0), None);
    assert_eq!(parts.row_at(first.y + 1.0, 0.0), Some(group.row));
    let button = app
        .hits
        .picker_parts
        .iter()
        .find(|(_, part)| *part == PickerPart::ToggleQuickPreview)
        .unwrap()
        .0;
    press(&mut app, button);
    let expanded = picker_parts(&app, app.layout.picker);
    let preview = expanded.preview.unwrap();
    assert!(preview.bottom() <= expanded.footer.y);
    assert!(expanded.list.intersect(preview).w <= 0.0 || expanded.list.bottom() <= preview.y);
    paint(&mut app);
    press(&mut app, preview);
    assert!(app.overlays.picker.open);
    assert_eq!(app.overlays.picker.selected, 0);
    let article = app.overlays.picker.quick_detail(0).unwrap();
    assert_eq!(article.title.text, "Tahoe 的图标令人难评");
    assert!(article.body.text.contains("Menu icons"));
    assert!(!article.body.text.contains("hidden-url"));
    assert_eq!(article.body.marks.len(), 4);
    app.picker_move(true);
    let picker = &app.overlays.picker;
    assert_eq!(
        picker.quick_detail(picker.selected).unwrap().title.text,
        "Icon notes"
    );
    app.press_picker_part(PickerPart::ToggleQuickPreview);
    assert_eq!(picker_parts(&app, app.layout.picker).list.h, parts.list.h);
    app.press_picker_part(PickerPart::SearchType(Some(SearchGroup::Attachments)));
    assert_eq!(app.overlays.picker.quick_hits().len(), 30);
    app.press_picker_part(PickerPart::SearchField(SearchField::Body));
    assert_eq!(app.overlays.picker.quick_hits().len(), 2);
    app.overlays.picker.input.set_text("图标");
    app.picker_refresh();
    assert_eq!(
        app.overlays.picker.quick_heading(0).unwrap().text,
        "Tahoe 的图标令人难评"
    );
    app.overlays.picker.input.set_text("hidden-url");
    app.picker_refresh();
    assert!(app.overlays.picker.hits.is_empty());
}

#[test]
fn body_results_jump_to_visible_markdown_in_both_open_modes() {
    use crate::app::PickerPart;
    let root = sample_folder("quick-search-passage");
    let source = "# Report\n\n![](needle.png)\n\nA **needle** in a paragraph.\n";
    std::fs::write(root.join("Report.md"), source).unwrap();
    std::fs::write(
        root.join("Long.md"),
        format!("needle {}", "abc ".repeat(300)),
    )
    .unwrap();
    let mut app = app_with(&root, false);
    app.panels.sidebar.legacy_chrome = false;
    let root = app.editor.root().unwrap().to_owned();
    for new_tab in [false, true] {
        app.open_picker();
        let index = crate::app::workspace::note_search::index_notes(&root, &[]);
        app.overlays.picker.notebook_cache.index = Some(std::sync::Arc::new(index));
        app.overlays.picker.input.set_text("needle");
        app.press_picker_part(PickerPart::SearchField(SearchField::Body));
        let p = &app.overlays.picker;
        assert!(!app.state.quick_search_preview);
        assert_eq!(
            p.index.file(p.quick_file(0).unwrap()).unwrap().name,
            "Report.md"
        );
        if new_tab {
            app.picker_accept_in_new_tab();
        } else {
            app.picker_accept();
        }
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().line_of(doc.selection.head), 4);
        app.go_to(0, 0, 0);
    }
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
fn ranked_garden_recovers_dual_matches_past_the_name_cutoff() {
    let root = sample_folder("quick-deep-merge");
    for n in 0..=plinth_editor::PICKER_MAX_RESULTS {
        std::fs::write(root.join(format!("Icon-{n}.md")), "unrelated").unwrap();
    }
    let target = "It's hard to justify Tahoe icons.md";
    std::fs::write(
        root.join(target),
        "# Tahoe 的图标令人难评\nMenu icons and toolbar icons.",
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    app.state.quick_search_preview = true;
    assert_eq!(first_file(&mut app, "icon"), Some(target));
    assert_eq!(app.overlays.picker.selected, 0);
    assert!(!app.picker_matched(0).is_empty());
}

#[test]
fn ranked_garden_scores_density_and_multiword_proximity() {
    let root = sample_folder("quick-density");
    std::fs::write(root.join("Icon A.md"), "icon xxxxxx xxxxxx xxxxxx").unwrap();
    std::fs::write(root.join("Icon B.md"), "icon icon icon icon icon").unwrap();
    std::fs::write(
        root.join("far.md"),
        format!("alpha {} beta", "words ".repeat(150)),
    )
    .unwrap();
    std::fs::write(root.join("near.md"), "A short passage with alpha and beta").unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "icon"), Some("Icon B.md"));
    assert_eq!(first_file(&mut app, "alpha beta"), Some("near.md"));
}

#[test]
fn ranked_garden_body_respects_literals_and_scope() {
    use crate::app::PickerPart;
    let root = sample_folder("quick-literal");
    std::fs::create_dir_all(root.join("in")).unwrap();
    for path in ["outside.md", "in/reading.md"] {
        std::fs::write(
            root.join(path),
            "Meeting 12:30 and C# with @someone, a > b.",
        )
        .unwrap();
    }
    let mut app = ranked_garden(&root);
    app.overlays.picker.scope_folder = Some("in".into());
    app.press_picker_part(PickerPart::SearchField(SearchField::Body));
    for q in ["12:30", "C#", "@someone", "> b", ":30"] {
        assert_eq!(first_file(&mut app, q), Some("reading.md"), "{q}");
        assert_eq!(app.overlays.picker.quick_hits().len(), 1);
    }
}

#[test]
fn ranked_garden_prioritizes_explicit_paths_and_surfaces_exact_actions() {
    use crate::app::workspace::picker::QuickHit;
    use crate::keymap::Action;
    let root = sample_folder("quick-intent");
    std::fs::create_dir_all(root.join("品牌素材")).unwrap();
    std::fs::write(root.join("品牌素材/icon.svg"), "<svg/>").unwrap();
    for i in 0..32 {
        std::fs::write(
            root.join(format!("doc{i}.md")),
            "品牌素材/icon.svg 自动保存 New Window",
        )
        .unwrap();
    }
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "品牌素材/icon.svg"), Some("icon.svg"));
    for (text, expected) in [
        ("自动保存", QuickHit::Setting(Setting::AutoSave)),
        ("New Window", QuickHit::Command(Action::NewWindow)),
    ] {
        first_file(&mut app, text);
        assert!(
            app.overlays
                .picker
                .quick_hits()
                .take(5)
                .any(|h| h == expected),
            "{text}"
        );
    }
}

#[test]
fn broad_queries_keep_late_winners_and_their_passages() {
    use crate::app::PickerPart;
    let root = sample_folder("quick-broad");
    let filler = "正文".repeat(200);
    for i in 0..=plinth_editor::PICKER_MAX_RESULTS {
        std::fs::write(
            root.join(format!("note-{i:03}.md")),
            format!("{filler} needle"),
        )
        .unwrap();
    }
    std::fs::write(
        root.join("winner.md"),
        format!("# Needle\n\n{filler} needle needle"),
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    app.press_picker_part(PickerPart::SearchField(SearchField::Body));
    assert_eq!(first_file(&mut app, "needle"), Some("winner.md"));
    let p = &app.overlays.picker;
    assert!(p.quick_detail(0).is_some());
    assert!(p.quick_snippet(1).unwrap().text.contains("needle"));
}

#[test]
fn short_queries_and_terms_split_across_name_and_body_work_on_cold_articles() {
    use crate::app::PickerPart;
    let root = sample_folder("quick-cold-terms");
    std::fs::write(
        root.join("Tahoe.md"),
        format!("{} 菜单 Icon", "正文".repeat(2000)),
    )
    .unwrap();
    std::fs::write(root.join("other.md"), "无关内容").unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "tahoe 菜单"), Some("Tahoe.md"));
    assert!(
        app.overlays
            .picker
            .quick_snippet(0)
            .unwrap()
            .text
            .contains("菜单")
    );
    app.press_picker_part(PickerPart::SearchField(SearchField::Body));
    assert_eq!(first_file(&mut app, "tahoe 菜单"), None);
    assert_eq!(first_file(&mut app, "ic"), Some("Tahoe.md"));
    assert!(
        app.overlays
            .picker
            .quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("Icon")
    );
    assert_eq!(first_file(&mut app, "菜单 zz"), None);
}

#[test]
fn quick_search_can_preview_and_open_text_past_the_old_prefix() {
    use crate::app::PickerPart;
    let root = sample_folder("quick-long-note");
    let mut source = "普通正文 segment.\n".repeat(32_000);
    source.push_str("A **distant** lantern at the end.\n");
    std::fs::write(root.join("long.md"), source).unwrap();
    let mut app = ranked_garden(&root);
    app.press_picker_part(PickerPart::SearchField(SearchField::Body));
    assert_eq!(first_file(&mut app, "distant lantern"), Some("long.md"));
    let p = &app.overlays.picker;
    assert!(p.quick_snippet(0).unwrap().text.contains("distant lantern"));
    assert!(
        p.quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("distant lantern")
    );
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 32_000);
}

#[test]
fn notebook_index_reuses_unchanged_notes_and_removes_deleted_paths() {
    let root = sample_folder("quick-incremental");
    for file in ["kept.md", "change.md", "before.md"] {
        std::fs::write(root.join(file), "old content").unwrap();
    }
    let mut app = ranked_garden(&root);
    let root = app.editor.root().unwrap().to_path_buf();
    first_file(&mut app, "old content");
    let original = app.overlays.picker.notebook_cache.index.clone().unwrap();
    let kept = || root.join("kept.md");
    let changed = root.join("change.md");
    let old = root.join("before.md");
    let next = root.join("after.md");
    std::fs::rename(&old, &next).unwrap();
    std::fs::write(&changed, "new content").unwrap();
    app.notebook_search_changed(false, &[changed.clone(), old.clone(), next.clone()]);
    let current = app.overlays.picker.notebook_cache.index.as_ref().unwrap();
    assert!(current.notes.iter().any(|n| n.path == next));
    assert!(!current.notes.iter().any(|n| n.path == old));
    assert_eq!(
        current
            .notes
            .iter()
            .find(|n| n.path == changed)
            .unwrap()
            .preview,
        "new content"
    );
    let before = original.notes.iter().find(|n| n.path == kept()).unwrap();
    let after = current.notes.iter().find(|n| n.path == kept()).unwrap();
    assert!(std::ptr::eq(
        before.preview.as_ptr(),
        after.preview.as_ptr()
    ));
    assert_eq!(first_file(&mut app, "new content"), Some("change.md"));
}

#[test]
fn quick_search_only_indexes_notes_for_content_queries() {
    use crate::app::workspace::picker::SearchGroup;
    let root = sample_folder("quick-lazy");
    std::fs::write(root.join("Garden.md"), "# 音乐笔记\n独特段落").unwrap();
    let mut app = ranked_garden(&root);
    for query in ["", ">find", "@symbol", ":42", "Garden:2"] {
        first_file(&mut app, query);
        assert!(
            app.overlays.picker.notebook_cache.index.is_none(),
            "{query}"
        );
    }
    app.overlays.picker.search_field = SearchField::Name;
    assert_eq!(first_file(&mut app, "Garden"), Some("Garden.md"));
    assert!(app.overlays.picker.notebook_cache.index.is_none());
    app.overlays.picker.search_field = SearchField::All;
    app.overlays.picker.search_type = Some(SearchGroup::Attachments);
    first_file(&mut app, "Garden");
    assert!(app.overlays.picker.notebook_cache.index.is_none());
    app.overlays.picker.search_type = None;
    assert_eq!(first_file(&mut app, "独特段落"), Some("Garden.md"));
}

#[test]
fn quick_search_combines_aliases_and_translated_names_with_body_terms() {
    let root = sample_folder("quick-aliases").join("Garden");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("Tahoe icons.md"),
        format!(
            "---\naliases: [苹果菜单设计, Orchard]\n---\n# Tahoe 的图标令人难评\n{}\n工具栏布局",
            "正文".repeat(500)
        ),
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    for query in [
        "苹果菜单设计",
        "tb",
        "Orchrad",
        "Orchard 图标",
        "pgcdsj 工具栏布局",
        "Tahoe 工具栏布局",
    ] {
        assert_eq!(
            first_file(&mut app, query),
            Some("Tahoe icons.md"),
            "{query}"
        );
        let p = &app.overlays.picker;
        if query.ends_with("工具栏布局") {
            assert!(
                p.quick_snippet(0).unwrap().text.contains("工具栏布局"),
                "{query}"
            );
            assert!(
                p.quick_detail(0).unwrap().body.text.contains("工具栏布局"),
                "{query}"
            );
        }
        assert_eq!(
            (0..p.hits.len()).filter_map(|i| p.quick_file(i)).count(),
            1,
            "{query}"
        );
    }
    assert_eq!(
        first_file(&mut app, "Tahoe 工具栏布局"),
        Some("Tahoe icons.md")
    );
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 5);
    app.open_picker();
    app.overlays.picker.search_field = SearchField::Name;
    assert_eq!(first_file(&mut app, "苹果菜单设计"), None);
    assert_eq!(first_file(&mut app, "图标"), None);
    app.overlays.picker.search_field = SearchField::Body;
    assert_eq!(first_file(&mut app, "苹果菜单设计"), None);
    assert_eq!(first_file(&mut app, "图标"), Some("Tahoe icons.md"));
}

#[test]
fn dotted_names_and_versions_keep_document_matches() {
    let root = sample_folder("quick-dotted");
    std::fs::write(
        root.join("Pine.md"),
        "---\naliases: [Vue.js]\n---\n版本号为 v1.2\n",
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    for query in ["Pine v1.2", "Vue.js"] {
        assert_eq!(first_file(&mut app, query), Some("Pine.md"), "{query}");
    }
}

#[test]
fn quick_search_keeps_the_snapshot_for_attachment_updates() {
    let root = sample_folder("quick-assets-only");
    std::fs::write(root.join("article.md"), "# Article\nneedle").unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "needle"), Some("article.md"));
    let idx = app.overlays.picker.notebook_cache.index.clone().unwrap();
    let path = app.editor.root().unwrap().join("asset.png");
    std::fs::write(&path, "image").unwrap();
    app.notebook_search_changed(false, &[path]);
    assert!(std::sync::Arc::ptr_eq(
        &idx,
        app.overlays.picker.notebook_cache.index.as_ref().unwrap()
    ));
    let folder = app.editor.root().unwrap().join("imported.jpg");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("inside.md"), "imported").unwrap();
    app.notebook_search_changed(false, std::slice::from_ref(&folder));
    assert!(
        app.overlays
            .picker
            .notebook_cache
            .index
            .as_ref()
            .unwrap()
            .notes
            .iter()
            .any(|n| n.path == folder.join("inside.md"))
    );
}

#[test]
fn repeated_paragraph_opens_the_previewed_chapter_in_both_modes() {
    let root = sample_folder("quick-repeated-chapters");
    let source = format!(
        "# 指南\n\n第一章 工具栏布局\n\n{}第二章 工具栏布局\n\n视觉规范\n",
        "无关的段落。\n\n".repeat(200)
    );
    let expected = source
        .lines()
        .position(|line| line.contains("第二章"))
        .unwrap();
    std::fs::write(root.join("guide.md"), source).unwrap();
    for new_tab in [false, true] {
        let mut app = ranked_garden(&root);
        app.overlays.picker.search_field = SearchField::Body;
        assert_eq!(
            first_file(&mut app, "工具栏布局 视觉规范"),
            Some("guide.md")
        );
        assert!(
            app.overlays
                .picker
                .quick_snippet(0)
                .unwrap()
                .text
                .contains("第二章")
        );
        if new_tab {
            app.picker_accept_in_new_tab();
        } else {
            app.picker_accept();
        }
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().line_of(doc.selection.head), expected);
    }
}

#[test]
fn quick_search_ranks_remembered_names_before_infixes_in_the_dialog() {
    let root = sample_folder("quick-remembered");
    let target = "It's hard to justify Tahoe icons.md";
    for name in [target, "Apple Silicon.md", "Lexicon.md", "Wi-Fi 设置.md"] {
        std::fs::write(root.join(name), "").unwrap();
    }
    let mut app = ranked_garden(&root);
    for query in ["icon", "ico", "ＩＣＯ", "It’s hard"] {
        assert_eq!(first_file(&mut app, query), Some(target), "{query}");
    }
    assert_eq!(first_file(&mut app, "wifi"), Some("Wi-Fi 设置.md"));
}

#[test]
fn quick_search_preview_keeps_rows_visible_beside_the_detail_on_wide_cards() {
    use crate::app::workspace::picker::picker_parts;
    let root = sample_folder("quick-side-preview");
    std::fs::write(root.join("notes.md"), "# Notes\nA passage about icons.").unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "icon"), Some("notes.md"));
    let wide = plinth_render::Rect::new(10.0, 20.0, 900.0, 460.0);
    let compact = plinth_render::Rect::new(10.0, 20.0, 540.0, 460.0);
    let rows = picker_parts(&app, wide).list;
    app.state.quick_search_preview = true;
    let parts = picker_parts(&app, wide);
    let detail = parts.preview.unwrap();
    assert_eq!(parts.list.h, rows.h);
    assert_eq!(detail.x, parts.list.right());
    assert_eq!(detail.right(), wide.right());
    assert!(detail.w >= 320.0 && parts.list.w >= 340.0);
    assert!(detail.bottom() <= parts.footer.y);
    let small = picker_parts(&app, compact);
    assert_eq!(small.list.w, compact.w);
    assert!(small.list.bottom() <= small.preview.unwrap().y);
}

#[test]
fn mixed_search_prepares_only_displayable_excerpts_and_keeps_the_last_winner() {
    let root = sample_folder("quick-bounded-excerpts");
    std::fs::create_dir(root.join("late")).unwrap();
    let intro = "ordinary ".repeat(160);
    for i in 0..250 {
        std::fs::write(root.join(format!("{i:03}.md")), format!("{intro} needle")).unwrap();
    }
    std::fs::write(
        root.join("late/winner.md"),
        format!("# Needle\n{intro} needle needle"),
    )
    .unwrap();
    std::fs::write(root.join("needle.svg"), "<svg/>").unwrap();
    let mut app = ranked_garden(&root);
    use crate::app::workspace::note_search::SearchNote;
    app.ensure_notebook_search_cache();
    SearchNote::take_window_count();
    assert_eq!(first_file(&mut app, "needle"), Some("winner.md"));
    let made = SearchNote::take_window_count();
    assert!(made <= 9, "made {made} excerpts for four rows");
    let picker = &app.overlays.picker;
    assert!(picker.sections[0].more);
    assert!(picker.quick_detail(0).is_some());
    assert!(picker.quick_snippet(1).unwrap().text.contains("needle"));
    app.press_picker_part(crate::app::PickerPart::SearchType(Some(
        crate::app::workspace::picker::SearchGroup::Documents,
    )));
    assert_eq!(
        app.overlays.picker.quick_hits().len(),
        plinth_editor::PICKER_MAX_RESULTS
    );
}

#[test]
fn inline_article_keeps_the_actual_match_when_the_filename_also_matches() {
    let root = sample_folder("inline-translated-hit");
    let file = "Tahoe icons.md";
    let source = format!(
        "# Tahoe 的图标令人难评\n\n{}\n\n作者写道 a confusing icon 出现在这里。",
        "早期的引言".repeat(230)
    );
    std::fs::write(root.join(file), source).unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "icon"), Some(file));
    let p = &app.overlays.picker;
    let snippet = p.quick_snippet(0).unwrap();
    assert!(snippet.text.contains("confusing icon"), "{}", snippet.text);
    assert_eq!(snippet.marks.len(), 4);
    assert!(
        p.quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("confusing icon")
    );
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 4);
}

#[test]
fn inline_article_variants_keep_original_text_marks_and_source_line() {
    let root = sample_folder("inline-variants");
    std::fs::write(
        root.join("guide.md"),
        format!(
            "# 设计\n\n{}\n\n这里有 ＩＣＯＮ 和 It’s a test。\n\n结尾 plain icon and it's over.",
            "Ｔｅｓｔ".repeat(200)
        ),
    )
    .unwrap();
    for (text, original, line) in [
        ("icon", "ＩＣＯＮ", 4),
        ("ＩｃＯＮ", "ＩＣＯＮ", 4),
        ("it's", "It’s", 4),
        ("it’s", "It’s", 4),
        ("ＰＬＡＩＮ", "plain", 6),
        ("it’s over", "it's over", 6),
    ] {
        let mut app = ranked_garden(&root);
        app.overlays.picker.search_field = SearchField::Body;
        assert_eq!(first_file(&mut app, text), Some("guide.md"), "{text}");
        let p = &app.overlays.picker;
        let snippet = p.quick_snippet(0).unwrap();
        assert!(snippet.text.contains(original), "{text} {:?}", snippet.text);
        let highlighted: String = snippet
            .marks
            .iter()
            .map(|&i| snippet.text.chars().nth(i).unwrap())
            .collect();
        assert_eq!(highlighted, original.replace(' ', ""));
        assert!(p.quick_detail(0).unwrap().body.text.contains(original));
        app.picker_accept_in_new_tab();
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.text().line_of(doc.selection.head), line, "{text}");
    }
}

#[test]
fn quick_search_preview_survives_reopening_and_can_be_disabled() {
    use crate::app::PickerPart;
    use crate::app::workspace::picker::picker_parts;
    let root = sample_folder("quick-preview-reopen");
    std::fs::write(root.join("note.md"), "# Notes\nA passage about icons.").unwrap();
    let mut app = ranked_garden(&root);
    for enabled in [true, false] {
        assert_eq!(first_file(&mut app, "icon"), Some("note.md"));
        paint(&mut app);
        app.press_picker_part(PickerPart::ToggleQuickPreview);
        app.close_picker();
        app.open_picker();
        assert_eq!(first_file(&mut app, "icon"), Some("note.md"));
        paint(&mut app);
        assert_eq!(
            picker_parts(&app, app.picker_rect()).preview.is_some(),
            enabled
        );
    }
}

#[test]
fn quick_search_word_starts_survive_heading_and_body_ranking() {
    let root = sample_folder("quick-word-start");
    let target = "It's hard to justify Tahoe icons.md";
    std::fs::write(
        root.join(target),
        "# Tahoe 的图标令人难评\nMenu icons and toolbar icons.",
    )
    .unwrap();
    for name in ["Apple Silicon", "Lexicon", "Emoticons"] {
        std::fs::write(root.join(format!("{name}.md")), format!("# {name}\n{name}")).unwrap();
    }
    let mut app = ranked_garden(&root);
    for field in [SearchField::All, SearchField::Body] {
        app.overlays.picker.search_field = field;
        for query in ["icon", "ico", "ＩＣＯ"] {
            assert_eq!(first_file(&mut app, query), Some(target), "{query}");
        }
        assert_eq!(first_file(&mut app, "Lexicon"), Some("Lexicon.md"));
    }
}

#[test]
fn latin_word_preview_and_jump_prefer_the_same_occurrence() {
    let root = sample_folder("quick-word-position");
    std::fs::write(
        root.join("notes.md"),
        format!(
            "# Lexicon\n\n{}{}\n\nAn icon on the menu.",
            "Lexicon ".repeat(15),
            "filler ".repeat(300)
        ),
    )
    .unwrap();
    let mut app = ranked_garden(&root);
    assert_eq!(first_file(&mut app, "icon"), Some("notes.md"));
    let picker = &app.overlays.picker;
    assert!(picker.quick_snippet(0).unwrap().text.contains("An icon"));
    assert!(
        picker
            .quick_detail(0)
            .unwrap()
            .body
            .text
            .contains("An icon")
    );
    app.picker_accept();
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text().line_of(doc.selection.head), 4);
}

#[test]
fn quick_cutoff_retains_recent_file_and_heading_before_shorter_pinyin_hits() {
    let root = sample_folder("quick-cutoff-recent");
    let file = "A longer title 图标设计.md";
    let heading = "迟到的文章.md";
    std::fs::write(root.join(file), "unrelated").unwrap();
    std::fs::write(root.join(heading), "# Tahoe 的图标令人难评").unwrap();
    // Exercise the intermediate trim as well as the final 200-name cutoff.
    for i in 0..2 * plinth_editor::PICKER_MAX_RESULTS {
        std::fs::write(root.join(format!("图标{i}.md")), format!("# 图标 {i}")).unwrap();
    }
    let mut app = ranked_garden(&root);
    let root = app.editor.root().unwrap();
    app.state.recent_files = vec![root.join(heading), root.join(file)];
    app.config.remember_recent_files = Some(true);
    assert_eq!(first_file(&mut app, "tubiao"), Some(heading));
    let p = &app.overlays.picker;
    assert_eq!(p.index.file(p.quick_file(1).unwrap()).unwrap().name, file);
}

#[test]
fn folded_terms_require_the_same_words_across_name_and_body() {
    let root = sample_folder("quick-folded-terms");
    std::fs::write(root.join("icon.md"), "icon").unwrap();
    std::fs::write(root.join("Icon guide.md"), "toolbar").unwrap();
    let mut app = ranked_garden(&root);
    for query in [
        "icon toolbar",
        "ＩＣＯＮ icon toolbar",
        "icon ＩＣＯＮ toolbar",
    ] {
        assert_eq!(first_file(&mut app, query), Some("Icon guide.md"));
        let p = &app.overlays.picker;
        assert_eq!(
            (0..p.quick_hits().len())
                .filter_map(|i| p.quick_file(i))
                .count(),
            1,
            "{query}"
        );
        assert!(p.quick_snippet(0).unwrap().text.contains("toolbar"));
    }
}

#[test]
fn quick_search_uses_recent_files_to_break_pinyin_ties_only() {
    let root = sample_folder("quick-recent-pinyin");
    let target = "A much longer article.md";
    std::fs::write(root.join(target), "# Tahoe 的图标令人难评\n菜单设计").unwrap();
    for i in 0..6 {
        std::fs::write(root.join(format!("图标{i}.md")), "unrelated").unwrap();
    }
    std::fs::write(root.join("图标.svg"), "<svg/>").unwrap();
    let mut app = ranked_garden(&root);
    let article = app.editor.root().unwrap().join(target);
    app.state.recent_files = vec![article];
    app.config.remember_recent_files = Some(true);
    assert_eq!(first_file(&mut app, "tubiao"), Some(target));
    assert_eq!(first_file(&mut app, "图标1"), Some("图标1.md"));
    assert_eq!(first_file(&mut app, "图标.svg"), Some("图标.svg"));
    app.config.remember_recent_files = Some(false);
    assert_ne!(first_file(&mut app, "tubiao"), Some(target));
}

#[test]
fn mixed_search_makes_room_for_a_fourth_document_and_an_attachment() {
    let root = sample_folder("quick-mixed-four");
    for name in [
        "Icon notes.md",
        "Icon manual.md",
        "The icon.md",
        "A long title with icons.md",
        "icon.svg",
        "icons.png",
    ] {
        std::fs::write(root.join(name), "").unwrap();
    }
    let mut app = ranked_garden(&root);
    first_file(&mut app, "icon");
    let picker = &app.overlays.picker;
    let file = |row| {
        picker
            .index
            .file(picker.quick_file(row).unwrap())
            .unwrap()
            .name
    };
    assert_eq!(file(3), "A long title with icons.md");
    assert_eq!(file(4), "icon.svg");
    assert!(picker.sections[1].more);
    assert_eq!(first_file(&mut app, "icons.png"), Some("icons.png"));
}

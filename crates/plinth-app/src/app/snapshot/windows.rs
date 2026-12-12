//! 单进程多窗口（`crate::plinth`）的测试：关闭单个窗口、⌘Q 退出全部、切换到开着目录的窗口、
//! 窗口之间同步设置与被剪切的文件。
//!
//! 测试没有事件循环，每步之后手动执行一次应用层收尾
//! （`settle_for_test`）。

use super::*;
use crate::plinth::{Plinth, Request};

/// 两个窗口：第一个开着 `name` 目录里的 `src/main.rs`，第二个在开始页。
fn two_windows(
    name: &str,
) -> (
    Plinth,
    crate::plinth::WindowKey,
    crate::plinth::WindowKey,
    PathBuf,
) {
    let dir = search_folder(name);
    let mut plinth = Plinth::new(None, None);
    let a = plinth.add_detached(app_with(&dir.join("src/main.rs"), false));
    let b = plinth.add_detached(blank_app(false));
    (plinth, a, b, dir)
}

#[test]
fn closing_one_of_two_windows_drops_it_and_the_last_one_stays_hidden() {
    let (mut plinth, a, b, dir) = two_windows("windows-close");
    plinth.app(b).request_close_window();
    assert!(plinth.app(b).window.hidden);
    plinth.settle_for_test();
    assert_eq!(plinth.keys(), [a], "还有别的窗口时关掉的窗口去掉");

    // 最后一个窗口：macOS 上关闭时保留（点击程序坞图标会带着开始页回来），不退出；其他系统上
    // 关闭最后一个窗口就是退出。
    plinth.app(a).request_close_window();
    let (_, exit) = plinth.settle_for_test();
    assert_eq!(plinth.keys(), [a]);
    if cfg!(target_os = "macos") {
        assert!(plinth.app(a).window.hidden && !exit);
    } else {
        assert!(plinth.app(a).closing.quit_requested);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_a_window_without_a_folder_asks_about_unsaved_files() {
    let (mut plinth, a, b, dir) = two_windows("windows-close-untitled");
    let root = super::workspace::session::backup_root("windows-close-untitled");
    for key in [a, b] {
        plinth.app(key).backup.root = Some(root.clone());
    }
    // 没开目录的窗口中有未保存的笔记：备份没有之后恢复的时机，关闭前必须询问。
    plinth.app(b).new_file();
    plinth.app(b).run(Command::Insert("笔记".into()));
    plinth.app(b).request_close_window();
    assert!(plinth.app(b).closing.prompt.is_some() && !plinth.app(b).window.hidden);
    plinth.app(b).answer_save_prompt(SaveChoice::Cancel);
    plinth.settle_for_test();
    assert_eq!(plinth.keys(), [a, b], "取消了就留着");

    // 开着目录的窗口仍然不询问：内容写入备份，以后打开该目录时恢复。
    plinth.app(a).run(Command::Insert("// 还没存\n".into()));
    plinth.app(a).request_close_window();
    assert!(plinth.app(a).closing.prompt.is_none() && plinth.app(a).window.hidden);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn quitting_one_window_quits_all_of_them() {
    let (mut plinth, a, b, dir) = two_windows("windows-quit");
    plinth.set_active(a);
    plinth.app(a).request_quit();
    let (_, exit) = plinth.settle_for_test();
    assert!(plinth.app(b).closing.quit_requested, "其他窗口也请它退出");
    assert!(exit, "都退了才结束事件循环");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancelling_in_one_window_calls_the_whole_quit_off() {
    let (mut plinth, a, b, dir) = two_windows("windows-quit-cancel");
    // 第二个窗口有不能热退出的修改：退出时要问。
    plinth.app(b).config.hot_exit = Some(false);
    plinth.app(b).new_file();
    plinth.app(b).run(Command::Insert("x".into()));
    plinth.set_active(b);

    plinth.app(a).request_quit();
    let (_, exit) = plinth.settle_for_test();
    assert!(
        !exit && plinth.app(b).closing.prompt.is_some(),
        "第二个窗口在问"
    );
    assert!(plinth.app(a).closing.quit_requested);

    plinth.app(b).answer_save_prompt(SaveChoice::Cancel);
    let (_, exit) = plinth.settle_for_test();
    assert!(!exit);
    assert!(
        !plinth.app(a).closing.quit_requested,
        "取消了：已经同意退出的窗口照常开着"
    );
    assert!(!plinth.app(b).closing.quit_requested);

    // 再退一次，这次不保存：都退了。
    plinth.app(a).request_quit();
    plinth.settle_for_test();
    plinth.app(b).answer_save_prompt(SaveChoice::Discard);
    let (_, exit) = plinth.settle_for_test();
    assert!(exit);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_a_folder_that_another_window_has_open_switches_to_that_window() {
    let (mut plinth, a, b, dir) = two_windows("windows-focus");
    // 第一个窗口开着的是 `src`（打开文件时以它所在的目录为项目）。
    plinth.app(b).switch_folder(&dir.join("src"));
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(requests, [Request::Focus(a)]);
    assert!(plinth.app(b).editor.root().is_none(), "不在这里再开一份");

    // 提示框里选了切过去（移除开在另一个窗口里的工作树时）：同样只切过去；那个窗口已经关了时
    // 什么也不做。
    let src = plinth_config::files::canonicalize(dir.join("src")).unwrap();
    assert!(plinth.app(b).focus_window_with(&src));
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(requests, [Request::Focus(a)]);
    let unrelated = search_folder("windows-focus-unrelated");
    let unrelated = plinth_config::files::canonicalize(&unrelated).unwrap();
    assert!(!plinth.app(b).focus_window_with(&unrelated));
    let (requests, _) = plinth.settle_for_test();
    assert!(requests.is_empty());
    let _ = std::fs::remove_dir_all(&unrelated);

    // 新建窗口的请求交给应用层。
    plinth.app(b).run_action(crate::keymap::Action::NewWindow);
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(requests, [Request::NewWindow(None)]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_another_folder_follows_the_new_window_setting() {
    let (mut plinth, a, _, dir) = two_windows("windows-open-in");
    plinth.settle_for_test();
    let root = plinth_config::files::canonicalize(&dir).unwrap();
    let src = plinth.app(a).editor.root().unwrap().to_path_buf();

    // 设成在新窗口打开：当前窗口的目录不变，请应用层新建窗口。
    plinth.app(a).config.open_folder_in_new_window = Some(true);
    plinth.app(a).open_path(&dir);
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(requests, [Request::NewWindow(Some(root.clone()))]);
    assert_eq!(plinth.app(a).editor.root(), Some(src.as_path()));

    // 提示框上选了「此窗口」并勾选「不再询问」：在此窗口打开，记下这次的选择。
    plinth.app(a).config.open_folder_in_new_window = None;
    plinth.app(a).open_folder_in(&root, false, true);
    assert_eq!(plinth.app(a).config.open_folder_in_new_window, Some(false));
    assert_eq!(plinth.app(a).editor.root(), Some(root.as_path()));
    let (requests, _) = plinth.settle_for_test();
    assert!(requests.is_empty());

    // 设成在此窗口打开：直接替换。
    plinth.app(a).open_path(&src);
    assert_eq!(plinth.app(a).editor.root(), Some(src.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dropped_on_the_dock_icon_open_in_the_window_that_has_them_or_the_current_one() {
    let (mut plinth, a, b, dir) = two_windows("windows-dock");
    plinth.settle_for_test();
    let src = plinth_config::files::canonicalize(dir.join("src")).unwrap();
    let target = |path: &Path| crate::cli::Target {
        path: path.to_path_buf(),
        line: None,
        col: None,
    };

    // 开着它所在目录的窗口收下。
    assert_eq!(
        plinth.window_for_test(&[target(&src.join("main.rs"))]),
        Ok(a)
    );

    // 项目外的文件：交给当前窗口，窗口打开的目录不变，也不打开文件所在的目录。
    let elsewhere = plinth_config::files::canonicalize(&dir).unwrap();
    let file = elsewhere.join("a.txt");
    for (key, root) in [(a, Some(src.clone())), (b, None)] {
        plinth.set_active(key);
        assert_eq!(plinth.window_for_test(&[target(&file)]), Ok(key));
        plinth.app(key).open_files(&[target(&file)]);
        assert_eq!(plinth.app(key).editor.root(), root.as_deref());
    }
    plinth.settle_for_test();

    // 目录不交给已有标签的窗口：没有空着的窗口时新建窗口打开。
    let other = search_folder("windows-dock-other");
    let other = plinth_config::files::canonicalize(&other).unwrap();
    assert_eq!(
        plinth.window_for_test(&[target(&other)]),
        Err(Some(other.clone()))
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn dock_drop_in_writing_window_switches_workspace_and_renders_markdown() {
    use plinth_editor::PreviewMode;

    let first = plinth_config::files::canonicalize(sample_folder("dock-writing-first")).unwrap();
    let second = plinth_config::files::canonicalize(sample_folder("dock-writing-second")).unwrap();
    let outside =
        plinth_config::files::canonicalize(sample_folder("dock-writing-outside")).unwrap();
    let note = outside.join("dock.md");
    std::fs::write(&note, "# Dock\n\nRendered.\n").unwrap();

    let mut plinth = Plinth::new(None, None);
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_folder_now(&first);
    let key = plinth.add_detached(app);
    plinth.set_active(key);
    plinth.settle_for_test();

    let target = |path: &Path| crate::cli::Target {
        path: path.to_path_buf(),
        line: None,
        col: None,
    };

    // 拖入文件夹到 Dock：当前写作窗口开着别的工作区，不替换它，交给新窗口打开。
    assert_eq!(
        plinth.window_for_test(&[target(&second)]),
        Err(Some(second.clone()))
    );
    assert_eq!(plinth.app(key).editor.root(), Some(first.as_path()));
    // 在窗口里切换工作区仍然可以（例如从工作区菜单）。
    plinth.app(key).switch_folder(&second);
    plinth.settle_for_test();
    assert_eq!(plinth.app(key).editor.root(), Some(second.as_path()));
    assert_eq!(
        plinth.app(key).state.notebook_workspaces,
        [second.clone(), first.clone()]
    );

    // 拖入 Markdown 文件到 Dock：在当前写作窗口打开并渲染，工作区不变。
    assert_eq!(plinth.window_for_test(&[target(&note)]), Ok(key));
    plinth.app(key).open_files(&[target(&note)]);
    plinth.app(key).editor.load_active();
    plinth.app(key).poll_loads();
    assert_eq!(plinth.app(key).editor.root(), Some(second.as_path()));
    assert_eq!(
        plinth
            .app(key)
            .editor
            .active()
            .and_then(|d| d.path.as_deref()),
        Some(note.as_path())
    );
    assert_eq!(
        plinth.app(key).editor.active().map(|d| d.preview_mode()),
        Some(PreviewMode::Preview)
    );

    // 即使当前处于源码视图，再次从 Dock 拖入也恢复渲染视图。
    plinth.app(key).set_preview_mode(PreviewMode::Source);
    plinth.app(key).open_files(&[target(&note)]);
    assert_eq!(
        plinth.app(key).editor.active().map(|d| d.preview_mode()),
        Some(PreviewMode::Preview)
    );

    for path in [first, second, outside] {
        let _ = std::fs::remove_dir_all(path);
    }
}

#[test]
fn settings_changed_in_one_window_reach_the_others() {
    let (mut plinth, a, b, dir) = two_windows("windows-config");
    plinth.app(a).step_font_size(Some(true));
    let size = plinth.app(a).config.editor_size;
    assert!(size.is_some());
    plinth.settle_for_test();
    assert_eq!(plinth.app(b).config.editor_size, size);
    assert_eq!(plinth.app(b).fonts.code, size.unwrap(), "字号也用上了");

    plinth.app(b).settings_toggle(Setting::WordWrap);
    plinth.settle_for_test();
    assert_eq!(plinth.app(a).config.word_wrap, Some(true));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn native_settings_fill_their_own_window_and_share_config_without_a_workspace() {
    let (mut plinth, a, b, dir) = two_windows("native-settings");
    let path = dir.join("config.json");
    plinth.app(a).store.config_path = Some(path.clone());
    plinth.set_active(a);
    let settings = plinth.settings_for_test(a, Some(SettingsPage::Keys));
    let key = settings.link.key.unwrap();
    assert!(settings.editor.documents.is_empty());
    assert!(settings.editor.root().is_none());
    assert!(settings.settings.open && settings.settings.motion.is_none());
    assert_eq!(settings.settings.selected.page(), Some(SettingsPage::Keys));
    settings.frame.renderer = blank_app(false).frame.renderer.take();
    paint(settings);
    let layout = settings.settings_layout();
    assert_eq!(layout.card, settings.layout.window);
    assert_eq!(layout.nav.y, layout.card.y);
    assert_eq!(layout.nav.bottom(), layout.card.bottom());
    if cfg!(target_os = "macos") {
        assert!(layout.header.y > layout.card.y);
        assert!(layout.search.y >= layout.header.y);
    }
    assert_eq!(layout.close.w, 0.0);
    assert!(settings.hits.tabs.is_empty());
    settings.settings_toggle(Setting::WordWrap);
    settings.settings_toggle(Setting::SelectionToolbar);
    settings.settings_open_result(Setting::ImageFolder);
    click_part(settings, SettingsPart::Field(Setting::ImageFolder));
    settings.edit_field(|field| field.insert("assets/${filename}"));
    settings.settings_commit_field();
    settings.settings_open_result(Setting::OpenFolder);
    settings.settings_open_menu(Setting::OpenFolder);
    settings
        .run_menu_command(crate::app::input::context_menu::MenuCommand::OpenFolderMode(Some(true)));
    assert!(settings.settings_workspace_config().is_some());
    settings.settings_show_page(SettingsPage::Keys);
    plinth.settle_for_test();
    for document in [a, b] {
        let editor = plinth.app(document);
        assert!(!editor.settings.open);
        assert_eq!(editor.config.word_wrap, Some(true));
        assert_eq!(editor.config.markdown_selection_toolbar, Some(false));
        assert_eq!(editor.config.open_folder_in_new_window, Some(true));
        assert_eq!(
            editor.config.markdown_image_folder.as_deref(),
            Some("assets/${filename}")
        );
    }
    let saved = Config::load_from(&path).0;
    assert_eq!(saved.word_wrap, Some(true));
    assert_eq!(saved.open_folder_in_new_window, Some(true));
    assert_eq!(
        saved.markdown_image_folder.as_deref(),
        Some("assets/${filename}")
    );
    assert_eq!(plinth.keys(), [a, b]);
    assert_eq!(plinth.active_for_test(), Some(a));
    let settings = plinth.settings_for_test(b, None);
    assert_eq!(settings.link.key, Some(key));
    assert_eq!(settings.settings.selected.page(), Some(SettingsPage::Keys));
    assert!(settings.editor.root().is_none());
    settings.close_settings();
    assert!(
        !plinth.settle_for_test().1,
        "closing settings must not quit the application"
    );
    assert_eq!(plinth.keys(), [a, b]);
    let reopened = plinth.settings_for_test(a, None);
    assert_ne!(reopened.link.key, Some(key));
    assert_eq!(reopened.config.word_wrap, Some(true));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn detach_window_preserves_settings_state_for_wayland_recreation() {
    let (mut plinth, a, _, dir) = two_windows("settings-detach");
    let settings = plinth.settings_for_test(a, Some(SettingsPage::Appearance));
    settings.settings.scroll = 140.0;
    settings.settings.search.set_text("line");
    settings.window.focused = false;
    settings.window.hidden = true;

    settings.detach_window();

    assert!(settings.window.handle.is_none());
    assert!(!settings.window.focused);
    assert!(!settings.window.hidden);
    assert!(settings.settings.open);
    assert_eq!(
        settings.settings.selected.page(),
        Some(SettingsPage::Appearance)
    );
    assert_eq!(settings.settings.scroll, 140.0);
    assert_eq!(settings.settings.search.text(), "line");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn settings_written_back_keep_what_was_edited_in_the_file_meanwhile() {
    let (mut plinth, a, b, dir) = two_windows("windows-config-edits");
    let path = dir.join("config.json");
    for key in [a, b] {
        plinth.app(key).store.config_path = Some(path.clone());
    }
    // 程序运行期间，用户在 plinth 之外手动修改了配置文件，之后在设置页中修改了另一项。
    std::fs::write(&path, r#"{"editor": {"size": 16}}"#).unwrap();
    plinth.app(a).settings_toggle(Setting::WordWrap);
    plinth.settle_for_test();

    let (config, _) = Config::load_from(&path);
    assert_eq!(
        (config.editor_size, config.word_wrap),
        (Some(16.0), Some(true))
    );
    // 手动修改的字号没有被覆盖，两个窗口都已应用。
    for key in [a, b] {
        assert_eq!(plinth.app(key).config, config);
        assert_eq!(plinth.app(key).fonts.code, 16.0);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_cut_in_one_window_are_moved_when_pasted_in_another() {
    let (mut plinth, a, b, dir) = two_windows("windows-cut");
    let file = dir.join("a.txt");
    plinth.app(a).cut_entries(std::slice::from_ref(&file));
    assert_eq!(*plinth.app(b).link.shared.cut_files.borrow(), [file]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_go_to_the_innermost_window_that_contains_them() {
    let (mut plinth, a, b, dir) = two_windows("windows-containing");
    // 正常路径不允许嵌套的目录同时开在两个窗口；这里直接打开，只检查取最里面的一个。
    plinth.app(b).open_folder_now(&dir);
    plinth.settle_for_test();
    let shared = std::rc::Rc::clone(&plinth.app(a).link.shared);
    let src = plinth_config::files::canonicalize(dir.join("src")).unwrap();
    assert_eq!(
        shared.window_containing(&src.join("main.rs")),
        Some(a),
        "最里面的目录"
    );
    assert_eq!(
        shared.window_containing(&src.with_file_name("a.txt")),
        Some(b)
    );
    assert_eq!(shared.window_containing(Path::new("/elsewhere/x")), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn other_windows_are_remembered_at_quit_and_reopened_at_launch() {
    let first = search_folder("windows-restore-a");
    let second = search_folder("windows-restore-b");
    let state_path = first.with_file_name("windows-restore-state.json");
    let _ = std::fs::remove_file(&state_path);
    let template = crate::plinth::Template {
        config_path: None,
        state_path: Some(state_path.clone()),
        backup_root: None,
    };
    let mut plinth = Plinth::new(None, Some(template.clone()));
    let a = plinth.add_detached(app_with(&first, false));
    let b = plinth.add_detached(app_with(&second, false));
    plinth.set_active(a);
    plinth.remember_windows_for_test();
    let root = |plinth: &mut Plinth, key| plinth.app(key).editor.root().map(Path::to_path_buf);
    let others = State::load_from(&state_path).others;
    assert_eq!(
        others,
        [root(&mut plinth, b).unwrap()],
        "当前窗口的由它自己记在 `last`"
    );

    // 下次启动：第一个窗口在开始页上时，第一个目录开在它里面，不多留一个空窗口。
    let mut plinth = Plinth::new(None, Some(template));
    let a = plinth.add_detached(blank_app(false));
    plinth.restore_windows(&others);
    assert_eq!(root(&mut plinth, a), others.first().cloned());
    assert!(plinth.settle_for_test().0.is_empty());

    // 第一个窗口开着别的目录：其余的各开一个窗口，最后切回第一个窗口。
    let mut plinth = Plinth::new(None, None);
    let a = plinth.add_detached(app_with(&first, false));
    plinth.restore_windows(&others);
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(
        requests,
        [Request::RestoreWindow(others[0].clone()), Request::Focus(a)]
    );
    let _ = std::fs::remove_dir_all(&first);
    let _ = std::fs::remove_dir_all(&second);
    let _ = std::fs::remove_file(&state_path);
}

#[test]
fn each_folder_reopens_at_the_window_frame_it_was_closed_with() {
    let first = search_folder("windows-frame-a");
    let second = search_folder("windows-frame-b");
    let frame = |width| plinth_config::WindowFrame {
        position: Some((40.0, 60.0)),
        width,
        height: 700.0,
        scale: 2.0,
        maximized: false,
    };
    let mut app = app_with(&first, false);
    app.state.window = Some(frame(1000.0));
    app.save_session();
    let root = app.editor.root().unwrap().to_path_buf();
    let mut session = app.state.session_for(&root).cloned().unwrap();
    assert_eq!(session.window, None, "没有窗口时不记");
    assert_eq!(app.saved_window_frame(), Some(frame(1000.0)));

    session.window = Some(frame(1600.0));
    app.state.set_session(session);
    app.save_session();
    assert_eq!(
        app.saved_window_frame(),
        Some(frame(1600.0)),
        "目录自己记下的优先，没有窗口时再记一次也不丢"
    );

    let mut other = app_with(&second, false);
    other.state = app.state.clone();
    assert_eq!(other.saved_window_frame(), Some(frame(1000.0)));
    other.config.restore_window = Some(false);
    assert_eq!(other.saved_window_frame(), None);
    let _ = std::fs::remove_dir_all(&first);
    let _ = std::fs::remove_dir_all(&second);
}

/// 在一个窗口剪切、到另一个窗口的目录里粘贴。
///
/// 回归：此前的实现在一个窗口剪切、到另一个窗口粘贴时失败，只能移动本窗口目录里的文件；
/// 文件移过去以后，剪切那边打开着的文档要跟到新位置。
#[test]
fn files_cut_in_one_window_move_into_another_windows_folder() {
    let a_dir = search_folder("windows-move-a");
    let b_dir = search_folder("windows-move-b");
    let notes = a_dir.join("notes.txt");
    std::fs::write(&notes, "笔记\n").unwrap();
    let mut plinth = Plinth::new(None, None);
    let a = plinth.add_detached(app_with(&notes, false));
    let b = plinth.add_detached(app_with(&b_dir.join("src/main.rs"), false));

    plinth.app(a).cut_entries(std::slice::from_ref(&notes));
    plinth.app(b).clipboard.copied_files = vec![notes.clone()];
    let target = plinth
        .app(b)
        .editor
        .workspace
        .as_ref()
        .unwrap()
        .target_dir();
    plinth.app(b).paste_into_tree();
    plinth.settle_for_test();

    let moved = target.join("notes.txt");
    assert!(moved.exists() && !notes.exists());
    let doc = plinth.app(a).editor.active().unwrap();
    assert_eq!(doc.path.as_deref(), Some(moved.as_path()));
    assert!(
        plinth.app(b).link.shared.cut_files.borrow().is_empty(),
        "只移一次"
    );
    let _ = std::fs::remove_dir_all(&a_dir);
    let _ = std::fs::remove_dir_all(&b_dir);
}

/// 回归：退出时另一个窗口正在问「关标签要不要保存」，它答完以后整个退出被当作取消。
#[test]
fn a_window_busy_with_another_question_is_asked_again_after_it() {
    let (mut plinth, a, b, dir) = two_windows("windows-quit-busy");
    plinth.app(b).config.hot_exit = Some(false);
    plinth.app(b).new_file();
    plinth.app(b).run(Command::Insert("x".into()));
    let tab = plinth.app(b).editor.active.unwrap();
    plinth.app(b).close_tab(tab);
    assert!(
        plinth.app(b).closing.prompt.is_some(),
        "在问关标签要不要保存"
    );

    plinth.set_active(a);
    plinth.app(a).request_quit();
    let (_, exit) = plinth.settle_for_test();
    assert!(!exit && !plinth.app(b).closing.quit_requested, "先等它问完");

    // 关标签那件事答完：再请它退出，标签已关、没有要问的，整个退出完成。
    plinth.app(b).answer_save_prompt(SaveChoice::Discard);
    let (_, exit) = plinth.settle_for_test();
    assert!(exit && plinth.app(b).closing.quit_requested);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 开着热退出时，已写进备份的文档在退出时不再询问。
///
/// 回归：此前的实现只要有未保存的文档就要询问，macOS 上取消退出会让系统注销和关机随之中断。
/// 没写过备份的文档、关了热退出的文档仍然要问。
#[test]
fn unsaved_files_already_backed_up_do_not_need_asking_at_quit() {
    let dir = search_folder("windows-quit-backed-up");
    let root = super::workspace::session::backup_root("windows-quit-backed-up");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.backup.root = Some(root.clone());
    assert!(!app.asks_before_quit());

    app.run(Command::Insert("// 还没存\n".into()));
    assert!(app.asks_before_quit(), "还没写过备份");
    super::workspace::session::back_up_now(&mut app);
    assert!(
        !app.asks_before_quit(),
        "已写进备份，退出时再按当前内容写一次"
    );
    // 退出时按当前内容再写一次：备份之后又输入的内容也在里面。
    app.run(Command::Insert("// 又改了\n".into()));
    assert!(!app.asks_before_quit());
    app.prepare_exit();
    let folder = app.editor.workspace.as_ref().unwrap().root.clone();
    let backups = plinth_editor::backup::Backups::new(&root, Some(&folder)).read_all();
    let text = backups[0].text().unwrap();
    assert!(text.starts_with("// 还没存\n// 又改了\n"), "{text:?}");

    app.config.hot_exit = Some(false);
    assert!(app.asks_before_quit());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

/// 应用绘制标题栏时（macOS 以外的平台）：顶栏右端是最小化、最大化、关闭三个按钮，标签栏
/// 让出该区域；窗口四边是改变大小的细边；点关闭按钮和系统标题栏上的关闭按钮一样关掉该窗口。
#[test]
fn a_drawn_title_bar_has_window_buttons_and_resize_edges() {
    use crate::app::WindowControl;
    use winit::window::ResizeDirection;

    let (mut plinth, a, b, dir) = two_windows("windows-title-bar");
    let app = plinth.app(a);
    paint(app);
    assert_eq!(app.layout.controls, Rect::default(), "默认用系统的标题栏");
    app.window.controls = true;
    app.relayout();
    paint(app);
    let controls = app.layout.controls;
    let window = app.layout.window;
    assert!(controls.w > 0.0 && controls.right() < window.right());
    assert!(controls.y >= 0.0 && controls.bottom() <= TOP_BAR_END);
    assert!(app.layout.tabs.right() <= controls.x, "标签栏让出窗口按钮");

    let rects = app.window_control_rects();
    let order: Vec<_> = rects.iter().map(|&(_, c)| c).collect();
    assert_eq!(order, WindowControl::ALL);
    for (rect, control) in rects {
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        assert_eq!(app.hover_at(x, y), Hover::WindowControl(control));
    }

    // 四边和四角：改变大小的方向和对应的指针；稍微往内就是窗口中的内容。
    let (w, h) = (window.w, window.h);
    for ((x, y), direction) in [
        ((1.0, 1.0), ResizeDirection::NorthWest),
        ((w - 1.0, h - 1.0), ResizeDirection::SouthEast),
        ((w / 2.0, 1.0), ResizeDirection::North),
        ((1.0, h / 2.0), ResizeDirection::West),
        ((w - 1.0, h / 2.0), ResizeDirection::East),
        ((w / 2.0, h - 1.0), ResizeDirection::South),
    ] {
        assert_eq!(app.hover_at(x, y), Hover::ResizeEdge(direction));
    }
    assert!(!matches!(app.hover_at(w / 2.0, 12.0), Hover::ResizeEdge(_)));
    app.on_mouse_move(w - 1.0, h / 2.0);
    assert_eq!(app.pointer.cursor_icon, CursorIcon::EResize);

    // 关闭按钮在松开时才生效：按下时就关掉窗口，松开会落到下层窗口的同一位置。按下后移开再
    // 松开不算点击，窗口保留。
    let (close, _) = app.window_control_rects()[2];
    let center = (close.x + close.w / 2.0, close.y + close.h / 2.0);
    app.on_mouse_move(center.0, center.1);
    app.on_mouse_down(MouseButton::Left);
    assert!(!app.window.hidden, "按下时窗口还在");
    app.on_mouse_move(w / 2.0, h / 2.0);
    app.on_mouse_up(MouseButton::Left);
    assert!(!app.window.hidden, "移开后松开不关闭窗口");

    // 关闭按钮：和系统标题栏上的一样关掉该窗口。
    click(app, center);
    plinth.settle_for_test();
    assert_eq!(plinth.keys(), [b]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 标题栏配置变更后，顶栏右端的窗口按钮随之去掉或回来。
#[cfg(not(target_os = "macos"))]
#[test]
fn the_title_bar_config_applies_at_once() {
    let (mut plinth, a, _, dir) = two_windows("windows-title-bar-setting");
    let app = plinth.app(a);
    app.sync_title_bar();
    app.relayout();
    assert!(app.window.controls && app.layout.controls.w > 0.0);

    let mut config = app.config.clone();
    config.ui_native_title_bar = Some(true);
    app.adopt_config(config.clone());
    assert!(!app.window.controls);
    assert_eq!(app.layout.controls, Rect::default());

    config.ui_native_title_bar = Some(false);
    app.adopt_config(config);
    assert!(app.window.controls && app.layout.controls.w > 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn moving_a_tab_between_windows_preserves_its_unsaved_text_and_undo_history() {
    let (mut plinth, from, to, dir) = two_windows("windows-transfer");
    let source = plinth.app(from);
    source.new_file();
    source.run(Command::Insert("unsaved draft".into()));
    let id = source.editor.active().unwrap().id;
    assert!(source.run_action(crate::keymap::Action::MoveTabToWindow));
    assert_eq!(
        plinth.settle_for_test().0,
        [Request::MoveTabToWindow(from, id)]
    );
    let doc = plinth.app(from).take_tab_for_window(id).unwrap();
    assert!(plinth.app(from).editor.index_of(id).is_none());
    let destination = plinth.app(to);
    destination.receive_tab_from_window(doc);
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };
    assert_eq!(text(destination), "unsaved draft");
    destination.run(Command::Undo);
    assert!(text(destination).is_empty());
    destination.run(Command::Redo);
    assert_eq!(text(destination), "unsaved draft");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn concentric_island_corners_diagonal_resize_and_window_frame_pixels() {
    use winit::window::ResizeDirection;

    let dir = sample_folder("window-corners");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.panels.sidebar.legacy_chrome = false;
    app.window.controls = true;
    app.relayout();
    assert!(app.layout.sidebar.x >= 0.0 && app.layout.sidebar.right() > 0.0);

    // 默认没有窗口外圆角时，所有卡片四角保持 `RADIUS_ISLAND`。
    assert_eq!(app.window.corner_radii, [0.0; 4]);
    let sidebar = app.layout.sidebar;
    assert_eq!(app.island_corners(sidebar), [RADIUS_ISLAND; 4]);

    // 启用 12 px 外圆角后：贴边侧栏的外角直接对齐 12 px 窗口圆角，内角保持 `RADIUS_ISLAND`。
    app.window.corner_radii = [12.0; 4];
    let sidebar_corners = app.island_corners(sidebar);
    assert_eq!(sidebar_corners[0], 12.0);
    assert_eq!(sidebar_corners[1], RADIUS_ISLAND);
    assert_eq!(sidebar_corners[2], RADIUS_ISLAND);
    assert_eq!(sidebar_corners[3], 12.0);

    let editor_card = Rect::new(
        app.layout.top_bar.x,
        app.layout.top_bar.y,
        app.layout.top_bar.w,
        app.layout.editor.bottom() - app.layout.top_bar.y,
    );
    let editor_corners = app.island_corners(editor_card);
    assert_eq!(editor_corners[0], RADIUS_ISLAND);
    assert_eq!(editor_corners[1], 12.0);
    assert_eq!(editor_corners[2], 12.0);
    assert_eq!(editor_corners[3], RADIUS_ISLAND);

    // 界面缩放到 150% 时，外圆角按系统逻辑像素折算为 12 / 1.5 = 8.0。
    app.config.ui_zoom = Some(150);
    assert_eq!(app.island_corners(sidebar)[0], 8.0);
    app.config.ui_zoom = None;

    // 12 px 外圆角下，四角对角拖动区适度放大（(5, 5) 可命中），且不遮挡右上角关闭按钮。
    let w = app.layout.window.w;
    assert_eq!(
        app.resize_edge_at(5.0, 5.0),
        Some(ResizeDirection::NorthWest)
    );
    assert_eq!(
        app.resize_edge_at(w - 5.0, 5.0),
        Some(ResizeDirection::NorthEast)
    );
    assert_eq!(app.resize_edge_at(5.0, 24.0), None);
    let (close_rect, _) = app.window_control_rects()[2];
    assert_eq!(
        app.resize_edge_at(
            close_rect.x + close_rect.w / 2.0,
            close_rect.y + close_rect.h / 2.0
        ),
        None
    );

    // 离屏绘制整帧并叠加 `draw_window_frame`：四角透明、预乘正确、四边外框与底色形成对比。
    app.select_theme(false);
    let mut renderer = app.frame.renderer.take().unwrap();
    app.declare_base(&mut renderer);
    renderer.draw(|frame| {
        view::draw(&mut app, frame);
        view::draw_window_frame(&app, frame);
    });
    let image = renderer.image().unwrap();
    let iw = image.width as usize;
    let ih = image.height as usize;
    assert_eq!(image.pixels[0], 0);
    assert_eq!(image.pixels[iw - 1], 0);
    assert_eq!(image.pixels[(ih - 1) * iw], 0);
    assert_eq!(image.pixels[ih * iw - 1], 0);
    let top_mid = image.pixels[iw / 2];
    let interior = image.pixels[2 * iw + iw / 2];
    assert_eq!(top_mid >> 24, 0xff);
    assert_ne!(top_mid, interior);
    app.frame.renderer = Some(renderer);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn standalone_settings_status_bar_toggle_updates_markdown_writing_window() {
    use crate::app::StatusKey;

    let dir = sample_folder("windows-status-toggle");
    let note = dir.join("note.md");
    std::fs::write(&note, "# Hello\n\nSome markdown writing.\n").unwrap();

    let mut plinth = Plinth::new(None, None);
    let mut main_app = blank_app(false);
    main_app.panels.sidebar.legacy_chrome = false;
    main_app.store.config_path = Some(dir.join("config.json"));
    main_app.open_path(&note);
    main_app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    paint(&mut main_app);

    // 默认隐藏状态栏。
    assert!(!main_app.status_bar_shown());
    assert_eq!(main_app.layout.status.h, 0.0);

    let main = plinth.add_detached(main_app);
    plinth.set_active(main);

    // 在独立设置窗口（Windows / Linux / macOS 通用）切换「显示状态栏」，应立即同步到主窗口并渲染字数/字符/大小。
    {
        let settings = plinth.settings_for_test(main, Some(SettingsPage::Appearance));
        settings.frame.renderer = blank_app(false).frame.renderer.take();
        settings.settings_scroll_setting_into_view(Setting::StatusBar);
        paint(settings);
        assert!(!settings.switch_on(Setting::StatusBar));
        click_part(settings, SettingsPart::Switch(Setting::StatusBar));
        assert!(settings.switch_on(Setting::StatusBar));
    }
    plinth.settle_for_test();

    {
        let app = plinth.app(main);
        assert!(app.status_bar_shown());
        app.track_words();
        paint(app);
        assert_eq!(app.layout.status.h, STATUS_HEIGHT);
        let keys: Vec<_> = app
            .status
            .motion
            .entries()
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(
            keys,
            [
                StatusKey::ModifiedDate,
                StatusKey::Words,
                StatusKey::Lines,
                StatusKey::ReadTime,
            ]
        );
        assert!(
            !app.hits
                .status
                .iter()
                .any(|(_, item)| *item == crate::app::StatusItem::ReadOnly)
        );
    }

    // 再次关闭开关，主窗口状态栏应恢复隐藏。
    {
        let settings = plinth.settings_for_test(main, Some(SettingsPage::Appearance));
        settings.settings_scroll_setting_into_view(Setting::StatusBar);
        paint(settings);
        assert!(settings.switch_on(Setting::StatusBar));
        click_part(settings, SettingsPart::Switch(Setting::StatusBar));
        assert!(!settings.switch_on(Setting::StatusBar));
    }
    plinth.settle_for_test();

    {
        let app = plinth.app(main);
        assert!(!app.status_bar_shown());
        paint(app);
        assert_eq!(app.layout.status.h, 0.0);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quick_open_and_drop_markdown_locate_recorded_workspace_and_open_outline() {
    use crate::layout::SidebarView;
    use plinth_config::Session;

    let base = sample_folder("quick-open-recorded-ws");
    std::fs::create_dir_all(base.join("Vault")).unwrap();
    std::fs::create_dir_all(base.join("Other")).unwrap();
    let vault = plinth_config::files::canonicalize(base.join("Vault")).unwrap();
    let other_ws = plinth_config::files::canonicalize(base.join("Other")).unwrap();
    let nested_dir = vault.join("topic");
    std::fs::create_dir_all(&nested_dir).unwrap();
    let note = nested_dir.join("entry.md");
    let second_note = vault.join("second.md");
    std::fs::write(&note, "# Entry\n\n## Alpha\n").unwrap();
    std::fs::write(&second_note, "# Second\n\n## Beta\n").unwrap();

    let target = |path: &Path| crate::cli::Target {
        path: path.to_path_buf(),
        line: None,
        col: None,
    };

    // 1. Blank window receiving external `open_files` for a file inside a recorded workspace
    //    (even with `sidebar_hidden: true` saved in session) locates `Vault` and opens Outline.
    let mut plinth = Plinth::new(None, None);
    let mut blank = blank_app(false);
    blank.panels.sidebar.legacy_chrome = false;
    blank.state.register_notebook(&vault);
    blank.state.set_session(Session {
        folder: vault.clone(),
        sidebar_hidden: true,
        ..Session::default()
    });
    let blank_key = plinth.add_detached(blank);
    plinth.set_active(blank_key);
    assert_eq!(plinth.window_for_test(&[target(&note)]), Ok(blank_key));
    plinth.app(blank_key).open_files(&[target(&note)]);
    plinth.app(blank_key).editor.load_active();
    plinth.app(blank_key).poll_loads();
    paint(plinth.app(blank_key));
    assert_eq!(plinth.app(blank_key).editor.root(), Some(vault.as_path()));
    assert!(plinth.app(blank_key).sidebar_open());
    assert_eq!(
        plinth.app(blank_key).panels.sidebar.view,
        SidebarView::Outline
    );

    // 2. When `Vault` is open in `vault_key`, dropping a file from `Vault` into `other_key`
    //    requests opening it in `vault_key` (`Request::OpenFileIn`).
    let mut other_app = blank_app(false);
    other_app.panels.sidebar.legacy_chrome = false;
    other_app.state.register_notebook(&vault);
    other_app.open_folder_now(&other_ws);
    let other_key = plinth.add_detached(other_app);
    plinth.set_active(other_key);
    plinth.settle_for_test();

    plinth.app(other_key).drop_plain(&second_note, None);
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(
        requests,
        vec![crate::plinth::Request::OpenFileIn(
            blank_key,
            second_note.clone()
        )]
    );

    // 3. Dropping a recorded workspace file onto a single window on `other_ws` switches into `Vault`
    //    and enters Outline mode.
    let mut single = Plinth::new(None, None);
    let mut single_app = blank_app(false);
    single_app.panels.sidebar.legacy_chrome = false;
    single_app.state.register_notebook(&vault);
    single_app.open_folder_now(&other_ws);
    let single_key = single.add_detached(single_app);
    single.set_active(single_key);
    single.settle_for_test();

    single.app(single_key).drop_plain(&note, None);
    single.app(single_key).editor.load_active();
    single.app(single_key).poll_loads();
    paint(single.app(single_key));
    assert_eq!(single.app(single_key).editor.root(), Some(vault.as_path()));
    assert_eq!(
        single
            .app(single_key)
            .editor
            .active()
            .and_then(|d| d.path.as_deref()),
        Some(note.as_path())
    );
    assert!(single.app(single_key).sidebar_open());
    assert_eq!(
        single.app(single_key).panels.sidebar.view,
        SidebarView::Outline
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn dragging_tabs_outside_window_detaches_to_new_window_or_transfers_to_other_window() {
    let (mut plinth, a, b, dir) = two_windows("windows-tab-drag-out");
    {
        let src = plinth.app(a);
        src.window.test_origin = Some((0.0, 0.0));
        src.new_file();
        src.run(Command::Insert("detached note".into()));
        paint(src);
    }
    let scale = plinth.app(a).window_bounds().unwrap().scale;
    {
        let dst = plinth.app(b);
        dst.window.test_origin = Some((3000.0 * scale, 0.0));
        paint(dst);
    }
    plinth.settle_for_test();

    // 1. 拖出窗口到空白桌面区域 -> 请求拆分为独立新窗口，位置落在释放坐标。
    let doc_id = plinth.app(a).editor.active().unwrap().id;
    {
        let src = plinth.app(a);
        let tab = src.hits.tabs.last().unwrap().tab;
        let sx = tab.x + tab.w / 2.0;
        let sy = tab.y + tab.h / 2.0;
        src.on_mouse_move(sx, sy);
        src.on_mouse_down(MouseButton::Left);
        src.on_mouse_move(-180.0, -40.0);
        src.on_mouse_up(MouseButton::Left);
    }
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(
        requests,
        vec![Request::DetachTabsToWindow {
            from: a,
            docs: vec![doc_id],
            active: doc_id,
            position: Some((
                (-180.0 * scale).round() as i32,
                (-40.0 * scale).round() as i32
            )),
            copy: false,
        }]
    );

    // 2. 拖入另一窗口的外框区域 -> 请求跨窗口合并到目标窗口 b。
    {
        let src = plinth.app(a);
        let tab = src.hits.tabs.last().unwrap().tab;
        let sx = tab.x + tab.w / 2.0;
        let sy = tab.y + tab.h / 2.0;
        src.on_mouse_move(sx, sy);
        src.on_mouse_down(MouseButton::Left);
        src.on_mouse_move(3050.0, 40.0);
        src.on_mouse_up(MouseButton::Left);
    }
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(
        requests,
        vec![Request::TransferTabsToWindow {
            from: a,
            to: b,
            docs: vec![doc_id],
            active: doc_id,
            copy: false,
        }]
    );

    // 3. 实际执行跨窗口转移并保留未保存文本和撤销历史；按住 Option 复制则保留原标签。
    plinth.transfer_tabs_between_windows(a, b, &[doc_id], doc_id, true);
    assert!(plinth.app(a).editor.index_of(doc_id).is_some());
    assert_eq!(
        plinth
            .app(b)
            .editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "detached note"
    );

    plinth.transfer_tabs_between_windows(a, b, &[doc_id], doc_id, false);
    assert!(plinth.app(a).editor.index_of(doc_id).is_none());
    let dst = plinth.app(b);
    assert_eq!(dst.editor.tabs().len(), 2);
    dst.run(Command::Undo);
    assert_eq!(dst.editor.active().unwrap().text().end_pos(), 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_opened_from_outside_get_their_own_tab_and_never_replace_the_workspace() {
    let ws = plinth_config::files::canonicalize(sample_folder("external-open-ws")).unwrap();
    let vault = plinth_config::files::canonicalize(sample_folder("external-open-vault")).unwrap();
    let loose = plinth_config::files::canonicalize(sample_folder("external-open-loose")).unwrap();
    let current = ws.join("current.md");
    let outside = loose.join("outside.md");
    let note = vault.join("note.md");
    for (path, text) in [
        (&current, "# Current\n"),
        (&outside, "# Outside\n"),
        (&note, "# Vault\n"),
    ] {
        std::fs::write(path, text).unwrap();
    }
    let target = |path: &Path| crate::cli::Target {
        path: path.to_path_buf(),
        line: None,
        col: None,
    };

    let mut plinth = Plinth::new(None, None);
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.open_folder_now(&ws);
    app.open_path(&current);
    app.state.register_notebook(&vault);
    let key = plinth.add_detached(app);
    plinth.set_active(key);
    plinth.settle_for_test();

    // 不属于任何工作区的文件：在当前窗口新开一个标签，原来的文件仍然开着。
    assert_eq!(plinth.window_for_test(&[target(&outside)]), Ok(key));
    plinth.app(key).open_files(&[target(&outside)]);
    let paths: Vec<_> = (plinth.app(key).editor.tabs().iter())
        .filter_map(|d| d.path.clone())
        .collect();
    assert!(
        paths.contains(&current) && paths.contains(&outside),
        "{paths:?}"
    );
    assert_eq!(plinth.app(key).editor.root(), Some(ws.as_path()));

    // 属于另一个已记录工作区的文件：不替换当前窗口的工作区，交给新窗口。
    assert_eq!(
        plinth.window_for_test(&[target(&note)]),
        Err(Some(vault.clone()))
    );
    assert_eq!(plinth.app(key).editor.root(), Some(ws.as_path()));

    for path in [ws, vault, loose] {
        let _ = std::fs::remove_dir_all(path);
    }
}

#[test]
fn a_dropped_file_waits_for_the_workspace_switch_before_opening() {
    let ws = plinth_config::files::canonicalize(sample_folder("deferred-open-ws")).unwrap();
    let vault = plinth_config::files::canonicalize(sample_folder("deferred-open-vault")).unwrap();
    let draft = ws.join("draft.md");
    let note = vault.join("note.md");
    std::fs::write(&draft, "# Draft\n").unwrap();
    std::fs::write(&note, "# Vault\n").unwrap();

    let mut plinth = Plinth::new(None, None);
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.open_folder_now(&ws);
    app.open_path(&draft);
    app.editor.load_active();
    app.poll_loads();
    app.run(Command::Insert("未保存 ".into()));
    app.state.register_notebook(&vault);
    let key = plinth.add_detached(app);
    plinth.set_active(key);
    plinth.settle_for_test();

    // 旧工作区有未保存的修改：先问，问完之前不在旧工作区里打开目标文件。
    plinth.app(key).drop_plain(&note, None);
    assert!(plinth.app(key).closing.prompt.is_some());
    assert_eq!(plinth.app(key).editor.root(), Some(ws.as_path()));
    assert!(
        (plinth.app(key).editor.documents.iter()).all(|d| d.path.as_deref() != Some(&note)),
        "目标文件没有提前开在旧工作区里"
    );

    // 选了不保存：切换完成后目标文件才打开，不会被切换关掉。
    plinth.app(key).answer_save_prompt(SaveChoice::Discard);
    assert_eq!(plinth.app(key).editor.root(), Some(vault.as_path()));
    assert_eq!(
        plinth.app(key).editor.active().and_then(|d| d.path.clone()),
        Some(note.clone())
    );

    // 取消时不留下待打开的文件。
    plinth.app(key).run(Command::Insert("x".into()));
    plinth.app(key).drop_plain(&draft, None);
    if plinth.app(key).closing.prompt.is_some() {
        plinth.app(key).answer_save_prompt(SaveChoice::Cancel);
        assert!(plinth.app(key).closing.pending_open.is_none());
    }

    for path in [ws, vault] {
        let _ = std::fs::remove_dir_all(path);
    }
}

#[test]
fn nested_folders_are_not_opened_in_two_windows_at_once() {
    let (mut plinth, a, b, dir) = two_windows("windows-nested");
    plinth.settle_for_test();
    let src = plinth_config::files::canonicalize(dir.join("src")).unwrap();
    let parent = plinth_config::files::canonicalize(&dir).unwrap();
    let child = src.join("nested");
    std::fs::create_dir_all(&child).unwrap();

    // 上级目录、下级目录都不在第二个窗口里另开：切到开着 `src` 的窗口并在那里说明。
    for folder in [&parent, &child] {
        plinth.app(b).switch_folder(folder);
        let (requests, _) = plinth.settle_for_test();
        assert_eq!(requests, [Request::Overlapping(a, folder.to_path_buf())]);
        assert!(plinth.app(b).editor.root().is_none(), "不在这里再开一份");
    }

    // 应用层处理该请求：切到那个窗口，并在其中提示。
    plinth.app(a).warn_overlapping_folder(&parent);
    assert!(
        plinth
            .app(a)
            .notice
            .text
            .as_deref()
            .is_some_and(|text| !text.is_empty())
    );

    // 同级的其他目录不受影响。
    let sibling = search_folder("windows-nested-sibling");
    let sibling = plinth_config::files::canonicalize(&sibling).unwrap();
    assert!(!plinth.app(b).focus_window_with(&sibling));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&sibling);
}

#[test]
fn opening_a_recent_file_in_a_new_window_never_opens_the_file_as_a_folder() {
    let (mut plinth, a, b, dir) = two_windows("windows-new-window-file");
    plinth.settle_for_test();
    let src = plinth_config::files::canonicalize(dir.join("src")).unwrap();

    // 文件在已开着的目录里：交给那个窗口，不新建。
    assert_eq!(
        plinth.file_window_plan_for_test(&src.join("main.rs")),
        Ok(a)
    );

    // 文件属于已记录、但没开着的工作区：新建窗口并打开该工作区（不是文件本身）。
    let vault = plinth_config::files::canonicalize(sample_folder("new-window-file-vault")).unwrap();
    let note = vault.join("note.md");
    std::fs::write(&note, "# Note\n").unwrap();
    plinth.app(b).state.register_notebook(&vault);
    plinth.set_active(b);
    assert_eq!(
        plinth.file_window_plan_for_test(&note),
        Err(Some(vault.clone()))
    );

    // 不属于任何已记录工作区的文件：新建不带目录的窗口。
    let loose = plinth_config::files::canonicalize(sample_folder("new-window-file-loose")).unwrap();
    let file = loose.join("loose.txt");
    std::fs::write(&file, "x").unwrap();
    assert_eq!(plinth.file_window_plan_for_test(&file), Err(None));

    // `Alt+Enter` 发出的请求仍带文件路径，由应用层按上面的方式处理。
    plinth.app(b).open_in_new_window(&file);
    let (requests, _) = plinth.settle_for_test();
    assert_eq!(requests, [Request::NewWindow(Some(file.clone()))]);

    for path in [dir, vault, loose] {
        let _ = std::fs::remove_dir_all(path);
    }
}

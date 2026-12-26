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
        (Some(16.0), Some(false))
    );
    // 手动修改的字号没有被覆盖，两个窗口都已应用。
    for key in [a, b] {
        assert_eq!(plinth.app(key).config, config);
        assert_eq!(plinth.app(key).fonts.code, 16.0);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn standalone_and_workspace_frames_survive_separate_launches() {
    use plinth_config::{State, WindowFrame};

    let dir = sample_folder("window-placement");
    let path = dir.join("state.json");
    let workspace = WindowFrame {
        position: Some((-1650.0, 72.0)),
        width: 1024.0,
        height: 708.0,
        scale: 1.25,
        maximized: true,
    };
    let document = WindowFrame {
        position: Some((160.0, 42.0)),
        width: 682.0,
        height: 590.0,
        scale: 1.5,
        maximized: false,
    };

    // 离屏窗口用已测得的正常尺寸，走与退出时相同的现场保存流程。
    let mut first = app_with(&dir.join("short.rs"), false);
    first.window.frame = Some(workspace);
    first.prepare_exit();
    first.state.save_to(&path).unwrap();

    let mut single = blank_app(false);
    single.init_standalone_doc();
    single.state = State::load_from(&path);
    assert_eq!(single.saved_window_frame(), None);
    single.window.frame = Some(document);
    single.prepare_exit();
    single.state.save_to(&path).unwrap();

    let mut next = blank_app(false);
    next.state = State::load_from(&path);
    assert_eq!(next.saved_window_frame(), Some(workspace));
    next.init_standalone_doc();
    assert_eq!(next.saved_window_frame(), Some(document));
    next.config.restore_window = Some(false);
    assert_eq!(next.saved_window_frame(), None);
    next.window.frame = Some(workspace);
    next.prepare_exit();
    assert_eq!(next.state.standalone_window, Some(document));

    first.state = State::load_from(&path);
    first.state.window = Some(document);
    assert_eq!(first.saved_window_frame(), Some(workspace));
    first.config.restore_window = Some(false);
    assert_eq!(first.saved_window_frame(), None);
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
    let _ = std::fs::remove_file(state_path.with_extension("lock"));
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

    let owner = plinth.app(a).workspace_folder_of(&notes).unwrap();
    let held = plinth_config::WorkspaceLayout::new(owner)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    plinth.app(a).cut_entries(std::slice::from_ref(&notes));
    plinth.app(b).clipboard.copied_files = vec![notes.clone()];
    plinth.app(b).paste_into_tree();
    plinth.settle_for_test();
    assert!(notes.exists());
    drop(held);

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
    // 补写成功前需拦截直接退出。正常退出流程仍可在补写后免问。
    app.run(Command::Insert("// 又改了\n".into()));
    assert!(app.asks_before_quit());
    app.request_quit();
    assert!(app.closing.quit_requested && app.closing.prompt.is_none());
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
        vec![
            Request::TabDragHover {
                from: a,
                to: b,
                screen: (
                    (3050.0 * scale).round() as i32,
                    (40.0 * scale).round() as i32
                ),
                count: 1,
                copy: false,
            },
            Request::TransferTabsToWindow {
                from: a,
                to: b,
                docs: vec![doc_id],
                active: doc_id,
                copy: false,
            }
        ]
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
        Some(note)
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
fn quitting_only_standalone_documents_preserves_the_workspace_session() {
    let dir = sample_folder("standalone-restore");
    let root = plinth_config::files::canonicalize(&dir).unwrap();
    let other = root.join("src");
    let path = root.join("state.json");
    let mut state = State::default();
    state.set_session(plinth_config::Session {
        folder: root.clone(),
        ..Default::default()
    });
    state.last = Some(root.clone());
    state.others = vec![other.clone()];
    state.save_to(&path).unwrap();
    let mut windows = Plinth::new(
        None,
        Some(crate::plinth::Template {
            config_path: None,
            state_path: Some(path.clone()),
            backup_root: None,
        }),
    );
    let mut app = blank_app(false);
    app.state = State::load_from(&path);
    app.store.state_path = Some(path.clone());
    app.init_standalone_doc();
    let key = windows.add_detached(app);
    windows.app(key).prepare_exit();
    windows.remember_windows_for_test();
    let stored = State::load_from(&path);
    assert_eq!(stored.last, Some(root));
    assert_eq!(stored.others, [other]);
}

#[test]
fn a_hidden_document_must_not_replace_the_reopened_workspace_frame() {
    use plinth_config::{Session, WindowFrame};
    let dir = sample_folder("reused-workspace");
    let root = plinth_config::files::canonicalize(&dir).unwrap();
    let workspace = WindowFrame {
        position: Some((210.0, 120.0)),
        width: 1000.0,
        height: 720.0,
        scale: 2.0,
        maximized: false,
    };
    let document = WindowFrame {
        position: Some((900.0, 256.0)),
        width: 660.0,
        ..workspace
    };
    let mut app = blank_app(false);
    app.state.set_session(Session {
        folder: root.clone(),
        window: Some(workspace),
        ..Default::default()
    });
    app.init_standalone_doc();
    app.window.frame = Some(document);
    app.hide_window();
    app.open_folder_now(&root);
    app.raise();
    assert!(!app.window.standalone_doc);
    app.prepare_exit();
    assert_eq!(
        app.state.session_for(&root).unwrap().window,
        Some(workspace)
    );
}

#[test]
fn an_external_open_reuses_a_tab_restored_from_a_draft() {
    use crate::plinth::ExternalOpenPlan;
    let dir = sample_folder("recovered-tab-routing");
    let path = plinth_config::files::canonicalize(dir.join("short.rs")).unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.editor.open(&path);
    app.run(Command::Insert("unsaved text".into()));
    let id = app.editor.active().unwrap().id;
    app.editor.new_untitled();
    app.state.register_notebook(path.parent().unwrap());
    let mut windows = Plinth::new(None, None);
    let key = windows.add_detached(app);
    let targets = [crate::cli::Target {
        path,
        line: None,
        col: None,
    }];
    assert_eq!(
        windows.external_open_plan_for_test(&targets),
        ExternalOpenPlan::ExistingWindow(key)
    );
    let app = windows.app(key);
    app.open_files(&targets);
    assert_eq!(app.editor.active().unwrap().id, id);
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(app.editor.documents.len(), 2);
    assert!(app.editor.root().is_none());
}

#[test]
fn opening_a_known_folder_uses_its_own_position_before_cascading() {
    use plinth_config::{Session, WindowFrame};
    let dir = sample_folder("workspace-cascade");
    let root = plinth_config::files::canonicalize(&dir).unwrap();
    let mut app = blank_app(false);
    let saved = WindowFrame {
        position: Some((140.0, 200.0)),
        width: 1000.0,
        height: 740.0,
        scale: 2.0,
        maximized: true,
    };
    app.state.set_session(Session {
        folder: root.clone(),
        window: Some(saved),
        ..Default::default()
    });
    app.open_folder_now(&root);
    let offset = (330.0, 420.0);
    app.opening.cascade = Some((offset, 1.0));
    assert_eq!(app.opening_window_frame(1280., 820.), Some(saved));
    app.config.restore_window = Some(false);
    app.opening.cascade = Some((offset, 1.0));
    let frame = app.opening_window_frame(1280., 820.).unwrap();
    assert_eq!(frame.position, Some(offset));
    assert!(!frame.maximized);
}

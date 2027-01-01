//! 开始页与现场的测试：最近目录、现场的保存与恢复、切换目录、未保存内容的备份、
//! 临时打开的文件，以及目录锁在多个实例间的行为。

use super::*;
use plinth_config::Tab;

#[test]
fn session_is_saved_on_exit_and_restored_next_time() {
    let dir = search_folder("session");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.open_path(&dir.join("Cargo.toml"));
    app.open_path(&dir.join("src/config.rs"));
    app.new_file();
    let doomed = dir.join("gone.txt");
    std::fs::write(&doomed, "x").unwrap();
    app.open_path(&doomed);
    std::fs::remove_file(&doomed).unwrap();
    // 将 `Cargo.toml` 设为当前标签。
    let cargo = app
        .editor
        .documents
        .iter()
        .position(|d| d.name() == "Cargo.toml")
        .unwrap();
    app.activate_tab(cargo);

    app.save_session();
    let session = app.state.last_session().cloned().unwrap();
    // 没有备份时，不记录未命名的新文档和磁盘上已不存在的文件。
    let names: Vec<String> = session
        .tabs
        .iter()
        .map(|tab| match tab {
            Tab::File(p) => p.file_name().unwrap().to_string_lossy().into_owned(),
            Tab::Untitled(name) => name.clone(),
        })
        .collect();
    assert_eq!(names, ["main.rs", "Cargo.toml", "config.rs"]);
    assert_eq!(session.active, Some(1));

    // 下次启动：目录、标签和当前标签都恢复。
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, &session));
    crate::app::restore_at_launch(&mut editor, Some(&session), None);
    assert_eq!(
        editor.workspace.as_ref().map(|w| w.root.clone()),
        Some(session.folder.clone())
    );
    let reopened: Vec<String> = editor
        .documents
        .iter()
        .map(|d| d.name().into_owned())
        .collect();
    assert_eq!(reopened, ["main.rs", "Cargo.toml", "config.rs"]);
    assert_eq!(editor.active().unwrap().name(), "Cargo.toml");
    // 只读了当前标签，其余的切换过去时再读。
    let pending: Vec<bool> = editor.documents.iter().map(|d| d.is_pending()).collect();
    assert_eq!(pending, [true, false, true]);
    // 运行期间切换目录时恢复的标签都只占位，当前标签交给后台读取，不在事件循环中读文件。
    let mut switched = Editor::default();
    assert!(crate::open_session_folder(&mut switched, &session));
    crate::app::restore_tabs(&mut switched, Some(&session), None);
    assert!(switched.documents.iter().all(|d| d.is_pending()));
    let mut restored = blank_app(false);
    restored.editor = editor;
    restored.activate_tab(0);
    assert!(!restored.editor.documents[0].is_pending());
    assert!(restored.editor.documents[0].text().line_count() > 0);

    // 目录已不存在：不恢复任何内容，显示开始页。
    let mut editor = Editor::default();
    let gone = Session {
        folder: dir.join("no-such-dir"),
        ..session.clone()
    };
    assert!(!crate::open_session_folder(&mut editor, &gone));
    assert!(editor.workspace.is_none() && editor.documents.is_empty());

    // 未打开目录就退出，下次启动仍是开始页（该目录的现场仍然保留，从最近列表打开时使用）。
    let mut app = blank_app(false);
    app.state.set_session(session.clone());
    app.state.last = Some(session.folder.clone());
    app.save_session();
    assert!(app.state.last_session().is_none());
    assert!(app.state.session_for(&session.folder).is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 返回存放备份的临时目录路径（名称含 `name` 和进程号），并清除已有的同名目录。
pub(in crate::app::snapshot) fn backup_root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-backups-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// 模拟时间流逝，使所有待写的备份立即写入完成。
///
/// 先清除已排定的到期时刻：上一次调用未能写入（如备份锁被占用）时，重试排在模拟的时刻之后，
/// 不清除则本次调用不会重试。
pub(in crate::app::snapshot) fn back_up_now(app: &mut App) {
    app.forget_backup_due();
    let later = Instant::now() + Duration::from_secs(5);
    app.backup_tick(Instant::now());
    app.backup_tick(later);
    app.collect_backups(true);
    app.backup_tick(later);
    app.collect_backups(true);
}

#[test]
fn quitting_keeps_unsaved_changes_for_next_time() {
    let dir = search_folder("hot-exit");
    let root = backup_root("hot-exit");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.backup.root = Some(root.clone());
    app.run(Command::Insert("// 还没存\n".into()));
    app.new_file();
    app.run(Command::Insert("草稿".into()));
    app.open_path(&dir.join("Cargo.toml"));
    let gone = dir.join("gone.txt");
    std::fs::write(&gone, "x").unwrap();
    app.open_path(&gone);
    app.run(Command::Insert("留着 ".into()));
    std::fs::remove_file(&gone).unwrap();
    app.activate_tab(1);
    app.toggle_read_only();

    // 退出：不询问是否保存，直接退出（未保存的内容由备份保留）。
    app.request_quit();
    assert!(app.closing.prompt.is_none() && app.closing.quit_requested);
    app.save_session();
    let session = app.state.last_session().cloned().unwrap();
    assert_eq!(
        session.tabs.len(),
        4,
        "未命名的、磁盘上没有了的也记着：{session:?}"
    );
    assert!(matches!(session.tabs[1], Tab::Untitled(_)));
    assert_eq!(session.active, Some(1));
    let main = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    assert!(!main.contains("还没存"), "文件本身没动");

    // 下次启动：标签、顺序、当前标签和未保存的内容都恢复，且仍处于未保存状态。
    drop(app);
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, &session));
    let restored = crate::app::restore_at_launch(&mut editor, Some(&session), Some(&root));
    let mut next = App::new(editor, None, Bench::from_env(), Config::default());
    next.panels.sidebar.legacy_chrome = true;
    next.backup.root = Some(root.clone());
    next.adopt_restored(restored);
    let docs: Vec<(String, bool)> = next
        .editor
        .documents
        .iter()
        .map(|d| (d.name().into_owned(), d.is_dirty()))
        .collect();
    assert_eq!(
        docs,
        [
            ("main.rs".into(), true),
            ("untitled".into(), true),
            ("Cargo.toml".into(), false),
            ("gone.txt".into(), true),
        ]
    );
    assert_eq!(next.editor.active, Some(1));
    let text = |app: &App, i: usize| app.editor.documents[i].text().rope().unwrap().to_string();
    assert!(text(&next, 0).starts_with("// 还没存\n"));
    assert_eq!(text(&next, 1), "草稿");
    assert!(next.editor.documents[1].is_locked());
    assert!(!next.editor.documents[0].is_locked());
    assert_eq!(text(&next, 3), "留着 x");
    // 刚恢复的内容无需立即重新备份。
    next.backup_tick(Instant::now() + Duration::from_secs(5));
    assert!(next.backup.job.is_none());

    // ⌘Z 撤销回磁盘上的内容后，文档不再有未保存的修改：对应的备份删除；保存后的备份同样删除。
    next.activate_tab(0);
    next.run(Command::Undo);
    assert!(!next.editor.documents[0].is_dirty());
    next.activate_tab(3);
    next.save_active();
    // 重开时原件已缺失，保存请求应等候明确重建，期间保留可读回的草稿。
    assert!(!gone.exists() && next.editor.documents[3].is_dirty());
    assert_eq!(next.active_deleted().as_deref(), Some("gone.txt"));
    back_up_now(&mut next);
    let waiting = plinth_editor::backup::Backups::new(&root, next.editor.root()).read_all();
    assert!(waiting.iter().any(|copy| {
        copy.path == next.editor.documents[3].path && copy.text().unwrap() == "留着 x"
    }));
    next.resolve_deleted(DeletedAction::Recreate);
    assert_eq!(std::fs::read_to_string(&gone).unwrap(), "留着 x");
    back_up_now(&mut next);
    let left = plinth_editor::backup::Backups::new(&root, next.editor.root()).read_all();
    assert_eq!(left.len(), 1, "只剩未命名的那一个：{left:?}");

    // 关闭该标签（不保存）：备份连同备份目录一起删除。
    next.close_tab(1);
    next.answer_save_prompt(SaveChoice::Discard);
    back_up_now(&mut next);
    // 备份根目录下允许剩下锁文件（文件而非目录），其余子目录必须为空。
    assert!(
        !root.exists()
            || std::fs::read_dir(&root).unwrap().all(|e| {
                let path = e.unwrap().path();
                !path.is_dir() || std::fs::read_dir(path).unwrap().next().is_none()
            })
    );

    let _ = std::fs::remove_file(&gone);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn unsaved_changes_survive_a_crash() {
    let dir = search_folder("crash");
    let root = backup_root("crash");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.backup.root = Some(root.clone());
    app.save_session();
    let session = app.state.last_session().cloned().unwrap();

    // 修改后不立即写备份，约 1 秒（`BACKUP_DELAY`）后在后台写入。
    app.run(Command::Insert("a".into()));
    let now = Instant::now();
    let due = app.backup_tick(now).expect("一会儿再来写");
    assert!(due > now && due <= now + Duration::from_secs(1));
    assert!(app.backup.job.is_none());
    // 持续输入不会推迟已确定的到期时刻：到点即写。
    app.run(Command::Insert("b".into()));
    assert_eq!(app.backup_tick(now + Duration::from_millis(500)), Some(due));
    app.new_file();
    app.run(Command::Insert("新的".into()));
    back_up_now(&mut app);

    // 后台通道在回报结果前断开，不能把未确认的版本视为可安全退出。
    let doc = app.editor.active().unwrap();
    assert!(app.kept_on_quit(doc));
    app.interrupt_backup(doc.id);
    app.collect_backups(true);
    assert!(!app.kept_on_quit(app.editor.active().unwrap()));
    back_up_now(&mut app);
    assert!(app.kept_on_quit(app.editor.active().unwrap()));

    // 程序异常终止：来不及询问，也来不及记录现场。下次启动仍然能恢复，排在现场标签之后。
    drop(app);
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, &session));
    crate::app::restore_at_launch(&mut editor, Some(&session), Some(&root));
    let texts: Vec<String> = editor
        .documents
        .iter()
        .map(|d| d.text().rope().unwrap().chars().take(2).collect())
        .collect();
    assert_eq!(texts, ["ab", "新的"]);
    assert!(editor.documents.iter().all(|d| d.is_dirty()));

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_second_plinth_on_the_same_folder_leaves_the_first_ones_backups_alone() {
    let dir = search_folder("two-plinths");
    let root = backup_root("two-plinths");
    let mut first = app_with(&dir.join("src/main.rs"), false);
    first.backup.root = Some(root.clone());
    first.run(Command::Insert("第一个 ".into()));
    back_up_now(&mut first);
    first.save_session();
    let session = first.state.last_session().cloned().unwrap();

    // 第二个实例打开同一个目录：第一个实例仍在使用的备份不恢复。
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, &session));
    let restored = crate::app::restore_at_launch(&mut editor, Some(&session), Some(&root));
    assert!(editor.documents.iter().all(|d| !d.is_dirty()));
    let mut second = App::new(editor, None, Bench::from_env(), Config::default());
    second.backup.root = Some(root.clone());
    second.adopt_restored(restored);
    assert!(
        second
            .notice
            .text
            .as_deref()
            .is_some_and(|n| n.contains("另一个 Plinth"))
    );

    // 第二个实例中修改并保存：不触碰第一个实例的备份；第二个实例自己不做备份，退出时仍然询问。
    second.run(Command::Insert("第二个 ".into()));
    back_up_now(&mut second);
    second.save_active();
    back_up_now(&mut second);
    let backups = plinth_editor::backup::Backups::new(&root, first.editor.root());
    let left = backups.read_all();
    assert_eq!(left.len(), 1);
    assert!(left[0].text().unwrap().starts_with("第一个 "));
    // 第一个退出、放开锁以后，第二个下次备份时接手，未保存的修改从此也有备份。
    drop(first);
    second.run(Command::Insert("接手 ".into()));
    // 锁仍被占用的那一次备份不写，之后的备份重试：这里另开一个句柄占用锁文件，模拟其他测试启动
    // 外部程序时，子进程在 exec 之前短暂继承的锁。
    let inherited = backups.lock_within(Duration::from_secs(5));
    assert!(inherited.is_some(), "第一个实例退出后锁仍被占用");
    back_up_now(&mut second);
    assert!(!second.holds_backup_lock());
    drop(inherited);
    // 真实的子进程随时可能再次短暂占用锁，重试到取到为止；不另开句柄探测锁是否空闲，探测用的
    // 句柄同样会被子进程继承。
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        back_up_now(&mut second);
        if second.holds_backup_lock() || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // 接手锁并不表示第一个窗口的草稿已经恢复，两个版本必须同时可读。
    let left = backups.read_all();
    assert_eq!(left.len(), 2);
    let texts: Vec<_> = left.iter().map(|b| b.text().unwrap()).collect();
    assert!(texts.iter().any(|text| text.starts_with("第一个 ")));
    assert!(texts.iter().any(|text| text.starts_with("第二个 接手 ")));

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn with_hot_exit_off_quitting_asks_and_then_drops_the_backups() {
    let dir = search_folder("hot-exit-off");
    let root = backup_root("hot-exit-off");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.backup.root = Some(root.clone());
    app.config.hot_exit = Some(false);
    app.run(Command::Insert("x".into()));

    // 关闭热退出（`hot_exit`）时仍然备份：程序异常终止后仍可恢复。
    back_up_now(&mut app);
    let backups = plinth_editor::backup::Backups::new(&root, app.editor.root());
    assert_eq!(backups.read_all().len(), 1);

    // 退出时仍然询问；取消则不做任何改动。
    app.request_quit();
    assert!(app.closing.prompt.is_some() && !app.closing.quit_requested);
    app.answer_save_prompt(SaveChoice::Cancel);
    assert_eq!(backups.read_all().len(), 1);
    // 关闭窗口时同样询问；取消则窗口、目录和标签都不动。
    app.request_close_window();
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Cancel);
    assert!(!app.window.hidden && !app.closing.quit_requested);
    assert!(app.editor.workspace.is_some() && !app.editor.documents.is_empty());

    // 不保存：退出并删除备份，下次启动不恢复。
    app.request_quit();
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(app.closing.quit_requested);
    assert!(backups.read_all().is_empty());
    app.save_session();
    let session = app.state.last_session().cloned().unwrap();
    drop(app);
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, &session));
    crate::app::restore_at_launch(&mut editor, Some(&session), Some(&root));
    assert!(editor.documents.iter().all(|d| !d.is_dirty()));

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn waiting_asks_about_other_unsaved_files_before_quitting() {
    let dir = search_folder("wait-others");
    let message = dir.join("COMMIT_EDITMSG");
    std::fs::write(&message, "\n").unwrap();
    let args = crate::cli::parse([message.into_os_string()]).unwrap();
    let args = crate::cli::Args { wait: true, ..args };
    let mut editor = Editor::default();
    assert!(crate::open_targets(&mut editor, &args).is_empty());
    let mut app = App::new(editor, None, Bench::from_env(), Config::default());
    app.start_one_off(&args);
    let mut plinth = crate::plinth::Plinth::new(None, None);
    let key = plinth.add_detached(app);
    plinth.app(key).panels.sidebar.legacy_chrome = true;

    // 等待期间又新建了一个文件并写入内容，没有保存（临时打开时不写备份）。
    plinth.app(key).new_file();
    plinth.app(key).run(Command::Insert("草稿".into()));
    let message = plinth.app(key).editor.documents[0].id;
    // 关闭等待的标签：先询问另一个文档是否保存，不直接退出而丢弃其内容。
    plinth.app(key).close_tabs(vec![message]);
    let (_, exit) = plinth.settle_for_test();
    assert!(!exit && plinth.app(key).closing.prompt.is_some());

    // 取消后窗口保持打开；之后按正常流程退出，选择不保存同样可以退出。
    plinth.app(key).answer_save_prompt(SaveChoice::Cancel);
    let (_, exit) = plinth.settle_for_test();
    assert!(!exit && plinth.app(key).closing.prompt.is_none());
    assert_eq!(plinth.app(key).editor.documents.len(), 1);
    plinth.app(key).request_quit();
    plinth.app(key).answer_save_prompt(SaveChoice::Discard);
    assert!(plinth.settle_for_test().1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tab_set_to_read_only_refuses_edits_until_cleared() {
    use crate::keymap::Action;
    let dir = search_folder("session-read-only");
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("src/main.rs"));
    let text = |app: &App| {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };
    let before = text(&app);

    // 设为只读：输入、粘贴、撤销都不改内容，状态栏有可以点按的只读标记。
    app.run_action(Action::ToggleReadOnly);
    assert!(app.editor.active().unwrap().is_locked());
    app.run(Command::Insert("x".into()));
    app.run(Command::Paste("y".into()));
    assert_eq!(text(&app), before);
    assert!(!app.editor.active().unwrap().is_dirty());
    paint(&mut app);
    let chip = |app: &App| {
        app.hits
            .status
            .rect_of(&crate::app::hits::StatusHit::Item(StatusItem::ReadOnly))
            .expect("状态栏有只读标记")
    };
    let listed = |app: &mut App| {
        let rect = chip(app);
        crate::app::snapshot::click(app, (rect.x + 4.0, rect.y + 4.0));
        let menu = app
            .overlays
            .context_menu
            .as_ref()
            .expect("点按标记弹出菜单");
        menu.entries.clone()
    };
    let item = crate::app::input::context_menu::MenuEntry::Item;

    // 只读的标签记在会话里，下次启动时恢复。
    app.save_session();
    let session = app.state.last_session().cloned().unwrap();
    assert_eq!((session.readonly.len(), session.readonly_all), (1, false));
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, &session));
    crate::app::restore_at_launch(&mut editor, Some(&session), None);
    assert!(editor.active().unwrap().is_locked());

    // 点按标记弹出菜单：取消此文件的只读，或把全部文件设为只读。
    let menu = listed(&mut app);
    let expected = [
        item(MenuCommand::ReadOnlyAll(true), true),
        item(MenuCommand::ReadOnly(false), true),
    ];
    assert_eq!(menu, expected);
    app.run_menu_command(MenuCommand::ReadOnly(false));
    assert!(!app.editor.active().unwrap().is_locked());
    app.run(Command::Insert("x".into()));
    assert!(app.editor.active().unwrap().is_dirty());

    // 可以编辑时标记仍在。全部设为只读：已打开的和之后打开的标签都不能编辑，下次启动沿用。
    paint(&mut app);
    let menu = listed(&mut app);
    assert_eq!(menu[1], item(MenuCommand::ReadOnly(true), true));
    app.run_menu_command(MenuCommand::ReadOnlyAll(true));
    let dirty = text(&app);
    app.run(Command::Insert("z".into()));
    assert_eq!(text(&app), dirty);
    app.open_path(&dir.join("src/config.rs"));
    let other = text(&app);
    app.run(Command::Insert("z".into()));
    assert_eq!(text(&app), other);
    paint(&mut app);
    assert_eq!(
        listed(&mut app)[1],
        item(MenuCommand::ReadOnly(true), false)
    );
    app.overlays.context_menu = None;
    app.save_session();
    let session = app.state.last_session().cloned().unwrap();
    assert!(session.readonly.is_empty() && session.readonly_all);
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, &session));
    crate::app::restore_at_launch(&mut editor, Some(&session), None);
    assert!(editor.all_locked() && editor.active().unwrap().readonly_reason().is_some());
    app.run_action(Action::ToggleReadOnlyAll);
    assert!(!app.editor.all_locked());
    app.run_action(Action::PreviousTab);
    assert_eq!(text(&app), dirty);

    // 有未保存的修改时设为只读：不能再编辑，仍可以保存。
    app.run_action(Action::ToggleReadOnly);
    let dirty = text(&app);
    app.run(Command::Insert("z".into()));
    assert_eq!(text(&app), dirty);
    app.run_action(Action::Save);
    app.wait_for_saves();
    assert!(!app.editor.active().unwrap().is_dirty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restoring_a_session_keeps_source_scroll_and_explicit_file_encoding() {
    let dir = search_folder("session-scroll-and-encoding");
    let path = dir.join("log.txt");
    std::fs::write(&path, "line of ASCII text\n".repeat(200)).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&path);
    paint(&mut app);
    let encoding = plinth_editor::Encoding::from_key("GBK").unwrap();
    let doc = app.editor.active_mut().unwrap();
    doc.keep_chosen(Some(encoding));
    doc.scroll_line = 70.0;
    assert_eq!(doc.selection.head, 0);
    app.save_session();

    let mut restored = blank_app(false);
    restored.state = app.state;
    restored.open_folder_now(&dir);
    paint(&mut restored);
    let doc = restored.editor.active().unwrap();
    assert_eq!(doc.selection.head, 0);
    assert_eq!(doc.scroll_line, 70.0);
    assert_eq!(doc.reads_with(), Some(encoding));
    assert_eq!(doc.encoding, encoding);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn save_all_resumes_after_the_active_background_save_releases_the_workspace_lock() {
    let dir = search_folder("save-all-waits-for-lock");
    let mut app = app_with(&dir, false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    let paths = [dir.join("one.txt"), dir.join("two.txt")];
    for path in &paths {
        std::fs::write(path, "original").unwrap();
        app.open_path(path);
        app.run(Command::Insert("changed ".into()));
    }
    let root = app.editor.root().unwrap().to_path_buf();
    let lock = plinth_config::WorkspaceLayout::new(&root)
        .try_acquire_lock()
        .unwrap()
        .unwrap();
    let saving = plinth_editor::DocumentId(u64::MAX);
    app.disk.saves.running.insert(saving);
    app.save_all();
    assert!(app.disk.save_all.is_some());
    for path in &paths {
        assert_eq!(std::fs::read_to_string(path).unwrap(), "original");
    }
    drop(lock);
    app.disk.saves.running.remove(&saving);
    app.poll_saves();
    assert!(app.disk.save_all.is_none());
    for path in &paths {
        assert_eq!(std::fs::read_to_string(path).unwrap(), "changed original");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn discarding_dirty_drafts_archives_snapshots_and_renders_settings_entry() {
    let dir = search_folder("discarded-drafts-archive");
    let root = backup_root("discarded-drafts-archive");
    let _ = std::fs::remove_dir_all(&root);
    let note = dir.join("saved.md");
    std::fs::write(&note, "original\n").unwrap();

    let mut app = app_with(&note, false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.backup.root = Some(root.join("backups"));

    // 1. 修改有路径文件与新建未命名笔记，点击「不保存」关闭后均归档至恢复目录。
    app.run(Command::Insert("edited ".into()));
    let saved_id = app.editor.active().unwrap().id;
    app.new_file();
    app.run(Command::Insert("# Unsaved Draft\nBody".into()));
    let untitled_id = app.editor.active().unwrap().id;

    app.close_tabs(vec![saved_id, untitled_id]);
    assert_eq!(
        app.discard_detail(app.closing.prompt.as_ref().unwrap()),
        plinth_i18n::t!("workspace-close-save-recoverable")
    );
    app.answer_save_prompt(SaveChoice::Discard);

    let discarded_dir = app.discarded_drafts_dir().unwrap();
    let files: Vec<PathBuf> = std::fs::read_dir(&discarded_dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    assert_eq!(files.len(), 2, "expected 2 archived drafts, got {files:?}");
    let contents: Vec<String> = files
        .iter()
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    assert!(contents.iter().any(|c| c == "edited original\n"));
    assert!(contents.iter().any(|c| c == "# Unsaved Draft\nBody"));

    // 2. 空未命名草稿不产生空快照文件。
    let before = std::fs::read_dir(&discarded_dir).unwrap().count();
    app.new_file();
    let empty_id = app.editor.active().unwrap().id;
    app.archive_discarded_drafts([empty_id]).unwrap();
    assert_eq!(std::fs::read_dir(&discarded_dir).unwrap().count(), before);

    // 清空已有文档也是一次修改，但没有可归档的正文。
    app.open_path(&note);
    app.run(Command::SelectAll);
    app.run(Command::Backspace { word: false });
    assert_eq!(
        plinth_core::Lines::end_pos(app.editor.active().unwrap().text()),
        0
    );
    app.close_tabs(vec![app.editor.active().unwrap().id]);
    assert_eq!(
        app.discard_detail(app.closing.prompt.as_ref().unwrap()),
        plinth_i18n::t!("workspace-close-save-detail")
    );
    app.answer_save_prompt(SaveChoice::Discard);
    assert_eq!(std::fs::read_dir(&discarded_dir).unwrap().count(), before);
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "original\n");

    // 3. 验证「文件与保存」设置页渲染恢复目录入口。
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.open_settings();
        app.settings_show_page(SettingsPage::Files);
        paint(&mut app);
        assert!(
            app.settings_layout()
                .row(Setting::Desktop(
                    crate::layout::DesktopSetting::DiscardedDraftsFolder,
                ))
                .is_some()
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn lifecycle_recovery_folders_can_be_found_again_after_a_restart() {
    let mut app = blank_app(false);
    app.open_settings();
    app.settings_show_page(SettingsPage::Files);
    let entry = Setting::Desktop(crate::layout::DesktopSetting::RecoveryCopies);
    assert!(app.settings_layout().row(entry).is_some());
    app.settings_open_menu(entry);
    paint(&mut app);
    let state = plinth_config::files::state_dir().unwrap();
    for (names, dir) in [
        (["文件恢复副本", "File Recovery Copies"], "file-recovery"),
        (["同步恢复副本", "Sync Recovery Copies"], "sync-recovery"),
    ] {
        let item = app
            .settings_layout()
            .rows
            .iter()
            .map(|r| r.setting)
            .find(|s| names.contains(&s.label()))
            .expect("missing recovery folder");
        app.settings_open_menu(item);
        assert!(state.join(dir).is_dir());
    }
}

#[test]
fn windows_without_a_folder_back_up_into_separate_slots() {
    use plinth_editor::backup::Backups;

    let root = backup_root("folderless-slots");
    let mut first = blank_app(false);
    let mut second = blank_app(false);
    for app in [&mut first, &mut second] {
        app.backup.root = Some(root.clone());
        app.new_file();
    }
    first.run(Command::Insert("第一个".into()));
    second.run(Command::Insert("第二个".into()));
    back_up_now(&mut first);
    back_up_now(&mut second);

    // 第二个无目录窗口不再因为取不到 `empty` 的锁而失去备份。
    assert_eq!(Backups::folderless(&root, 0).read_all().len(), 1);
    assert_eq!(Backups::folderless(&root, 1).read_all().len(), 1);
    let doc = second.editor.active().unwrap();
    assert!(second.kept_on_quit(doc), "退出时这份内容已有备份，不必询问");

    // 再写一遍不会在两个槽位之间来回搬：内容没变时不重写。
    back_up_now(&mut second);
    assert_eq!(Backups::folderless(&root, 1).read_all().len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

pub(super) fn folderless_draft(root: &Path, file: &Path, marker: &str) -> App {
    let mut app = blank_app(false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.backup.root = Some(root.to_owned());
    app.open_path(file);
    app.run(Command::Insert(marker.into()));
    back_up_now(&mut app);
    app
}

#[test]
fn explicit_file_stays_active_when_restoring_other_folderless_drafts() {
    let dir = plinth_config::files::canonicalize(sample_folder("explicit-folderless")).unwrap();
    let backup = dir.join("backups");
    let weekly = dir.join("Weekly.md");
    let notes = dir.join("Notes.md");
    std::fs::write(&weekly, "# Weekly").unwrap();
    std::fs::write(&notes, "# Notes").unwrap();
    drop(folderless_draft(&backup, &weekly, "draft "));

    let mut app = blank_app(false);
    let args = crate::cli::parse([notes.clone().into_os_string()]).unwrap();
    let (problems, _restored) = crate::open_launch_targets(
        &mut app.editor,
        &args,
        &app.config,
        &plinth_config::State::default(),
        Some(&backup),
    );
    assert!(problems.is_empty());
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&notes));
    assert!(app.editor.documents.iter().any(|doc| {
        doc.path.as_ref() == Some(&weekly)
            && doc.is_dirty()
            && doc.text_range(0, usize::MAX).as_deref() == Some("draft # Weekly")
    }));
}

#[test]
fn folderless_draft_survives_lock_cleanup_during_restore() {
    use plinth_config::files;
    use plinth_editor::backup::Backups;

    let root = files::backups_dir().unwrap();
    // 只有编号槽位有内容，恢复仍然需要先取得 empty.lock。
    let primary = Backups::folderless(&root, 0).lock().unwrap();
    let mut app = blank_app(false);
    app.backup.root = Some(root.clone());
    app.new_file();
    app.run(Command::Insert("待恢复".into()));
    back_up_now(&mut app);
    drop((app, primary));

    let slot = root.join("empty-1.lock");
    files::maintain_storage();
    assert!(root.join("empty.lock").is_file() && slot.is_file());
    // 模拟回收者已取得空锁、尚未完成第二次检查。恢复者必须等它退出后重新取锁。
    let probe = files::lock_file(&slot, false).unwrap().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        drop(probe);
    });
    let mut editor = Editor::default();
    let _restored = crate::app::restore_at_launch(&mut editor, None, Some(&root));
    release.join().unwrap();
    let doc = editor.active().unwrap();
    assert!(doc.is_dirty());
    assert_eq!(doc.text_range(0, usize::MAX).as_deref(), Some("待恢复"));
}

#[test]
fn folderless_drafts_for_the_same_file_survive_two_restarts() {
    use plinth_editor::backup::Backups;

    let dir = plinth_config::files::canonicalize(sample_folder("two-folderless-drafts")).unwrap();
    let backup = dir.join("backups");
    let file = dir.join("Notes.md");
    std::fs::write(&file, "# Notes").unwrap();
    let first = folderless_draft(&backup, &file, "first ");
    let second = folderless_draft(&backup, &file, "second ");
    drop((first, second));

    // 第二次重启验证两个窗口的备份汇入同一目录后仍互不覆盖。
    for pass in 0..2 {
        let mut app = blank_app(false);
        app.backup.root = Some(backup.clone());
        let restored = crate::app::restore_at_launch(&mut app.editor, None, Some(&backup));
        app.adopt_restored(restored);
        assert_eq!(app.editor.tab_count(), 2);
        for (path, text) in [(Some(&file), "first # Notes"), (None, "second # Notes")] {
            assert!(
                app.editor.documents.iter().any(|doc| {
                    doc.path.as_ref() == path
                        && doc.is_dirty()
                        && doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                        && doc.text_range(0, usize::MAX).as_deref() == Some(text)
                }),
                "missing draft: {text}"
            );
        }
        // 合并两个单文件窗口的草稿时，换目录或写回完成前不能让其他窗口占用旧位置。
        let previous = Backups::folderless(&backup, 1);
        assert_eq!(previous.lock().is_none(), pass == 0);
        back_up_now(&mut app);
        let _released = previous.lock().expect("旧位置应在汇入后立即可用");
        assert_eq!(Backups::folderless(&backup, 0).read_all().len(), 2);
        assert!(previous.read_all().is_empty());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "# Notes");
    }
}

#[test]
fn auto_save_recovered_edits_stay_in_recovery_until_edited_or_saved() {
    let dir = search_folder("recover-no-overwrite");
    let root = backup_root("recover-no-overwrite");
    let path = dir.join("src/main.rs");
    let original = std::fs::read(&path).unwrap();
    let mut app = app_with(&path, false);
    app.config.auto_save = None;
    app.backup.root = Some(root.clone());
    app.save_session();
    let session = app.state.last_session().cloned().unwrap();
    app.run(Command::Insert("draft".into()));
    back_up_now(&mut app);
    drop(app);
    let mut editor = Editor::default();
    assert!(crate::open_session_folder(&mut editor, &session));
    let restored = crate::app::restore_at_launch(&mut editor, Some(&session), Some(&root));
    let mut next = App::new(editor, None, Bench::from_env(), Config::default());
    next.backup.root = Some(root);
    next.adopt_restored(restored);
    let now = Instant::now();
    assert!(next.editor.active().unwrap().is_dirty());
    next.auto_save_tick(now);
    next.auto_save_tick(now + Duration::from_secs(90));
    next.wait_for_saves();
    assert_eq!(std::fs::read(&path).unwrap(), original);
    next.run(Command::Insert("!".into()));
    let due = next.auto_save_tick(now).unwrap();
    next.auto_save_tick(due);
    next.wait_for_saves();
    assert!(std::fs::read_to_string(path).unwrap().starts_with("draft!"));
}

#[test]
fn auto_save_failed_discard_archive_keeps_the_draft_open() {
    let dir = search_folder("failed-discard");
    let mut app = app_with(&dir.join("src/main.rs"), false);
    app.new_file();
    app.run(Command::Insert("keep this draft".into()));
    let id = app.editor.active().unwrap().id;
    let archive = app.discarded_drafts_dir().unwrap();
    std::fs::create_dir_all(archive.parent().unwrap()).unwrap();
    std::fs::write(&archive, "blocked").unwrap();
    app.close_tabs(vec![id]);
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Discard);
    assert!(app.editor.document(id).is_some_and(|d| d.is_dirty()));
    assert_eq!(app.notice.kind, NoticeKind::Error);
    assert_eq!(std::fs::read_to_string(archive).unwrap(), "blocked");
}

#[test]
fn auto_save_quit_recreates_a_missing_recovery_copy() {
    let dir = search_folder("missing-backup-on-quit");
    let root = backup_root("missing-backup-on-quit");
    let path = dir.join("src/main.rs");
    let mut app = app_with(&path, false);
    app.backup.root = Some(root.clone());
    app.run(Command::Insert("keep".into()));
    back_up_now(&mut app);
    let backups = plinth_editor::backup::Backups::new(&root, app.editor.root());
    // A backend can keep a damaged copy for inspection and publish the
    // complete draft in a separate slot. Check the restored bytes.
    let intact = || {
        backups
            .read_all()
            .into_iter()
            .find(|b| b.text().is_ok_and(|s| s.starts_with("keep")))
            .expect("a complete copy of the current draft")
            .file
    };
    let file = intact();
    let mut bytes = std::fs::read(&file).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&file, &bytes).unwrap();
    // macOS can bypass request_close and go straight to prepare_exit.
    assert!(!app.asks_before_quit());
    app.prepare_exit();
    let file = intact();
    std::fs::write(&file, &bytes[..bytes.len() - 1]).unwrap();
    app.prepare_exit();
    std::fs::remove_file(intact()).unwrap();
    app.request_quit();
    assert!(app.closing.quit_requested);
    assert!(intact().is_file());
}

#[test]
fn auto_save_quit_never_substitutes_an_original_for_a_failed_backup() {
    let (mut app, dir) = note_app("unwritable-recovery");
    let path = dir.join("薄荷.md");
    let original = std::fs::read(&path).unwrap();
    let bad_root = backup_root("unwritable-recovery");
    std::fs::write(&bad_root, b"blocked").unwrap();
    app.backup.root = Some(bad_root);
    app.open_path(&path);
    app.run(Command::Insert("preserve".into()));
    app.request_quit();
    assert!(!app.closing.quit_requested);
    assert!(app.closing.prompt.is_some());
    app.answer_save_prompt(SaveChoice::Cancel);
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(std::fs::read(path).unwrap(), original);
}

#[test]
fn remembered_read_only_survives_closing_the_tab_and_standalone_unlock() {
    let (mut app, root) = note_app("remember-lock");
    let path = root.join("薄荷.md");
    app.open_path(&path);
    let id = app.editor.active().unwrap().id;
    app.set_read_only(id, true);
    app.close_tabs(vec![id]);
    app.remember_session();
    let mut next = blank_app(false);
    next.state = plinth_config::State::parse(&app.state.to_json());
    next.init_standalone_doc();
    next.open_path(&path);
    assert!(next.editor.active().unwrap().is_locked());
    next.toggle_read_only();
    let mut reopened = blank_app(false);
    reopened.state = plinth_config::State::parse(&next.state.to_json());
    reopened.open_folder_now(&root);
    reopened.open_path(&path);
    assert!(!reopened.editor.active().unwrap().is_locked());
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn remembered_sidebar_choices_follow_the_workspace() {
    use crate::app::workspace::{
        SidebarFileMode,
        right_sidebar::tools::{LinksFilter, Tool},
    };
    let (mut app, root) = note_app("remember-panels");
    app.set_notebook_file_mode(SidebarFileMode::FlatList);
    app.panels.sidebar.pinned_collapsed = true;
    app.set_right_sidebar(true);
    app.activate_sidebar_tool(Tool::Tags);
    app.panels.right_sidebar.tools.alphabetical = true;
    app.panels.right_sidebar.tools.tree = true;
    app.panels.right_sidebar.tools.links_filter = LinksFilter::Outgoing;
    app.remember_session();
    let mut next = blank_app(false);
    next.panels.sidebar.legacy_chrome = false;
    next.state = plinth_config::State::parse(&app.state.to_json());
    next.open_folder_now(&root);
    assert_eq!(next.panels.sidebar.file_mode, SidebarFileMode::FlatList);
    assert!(next.panels.sidebar.pinned_collapsed);
    assert_eq!(next.sidebar_tool(), Tool::Tags);
    assert!(next.panels.right_sidebar.tools.alphabetical);
    assert!(next.panels.right_sidebar.tools.tree);
    assert_eq!(
        next.panels.right_sidebar.tools.links_filter,
        LinksFilter::Outgoing
    );
    next.config.ui_right_sidebar_tools = vec!["links".into()];
    next.restore_sidebar_choices();
    assert_eq!(next.sidebar_tool(), Tool::Links);
    next.open_folder_now(&root.join("Recipes"));
    assert_eq!(next.panels.sidebar.file_mode, SidebarFileMode::Tree);
    assert!(!next.panels.sidebar.pinned_collapsed);
    assert!(!next.panels.right_sidebar.tools.alphabetical);
    assert_eq!(
        next.panels.right_sidebar.tools.links_filter,
        LinksFilter::All
    );
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

#[test]
fn remembered_sidebar_visibility_ignores_temporary_hiding() {
    let (mut app, root) = note_app("remember-visibility");
    app.set_sidebar(true);
    app.sync_sidebar_for_width(1280., 300.);
    assert!(app.panels.sidebar.auto_hidden);
    app.remember_session();
    assert!(!app.state.session_for(&root).unwrap().sidebar_hidden);
    app.sync_sidebar_for_width(300., 1280.);
    app.apply_markdown_focus(true);
    app.remember_session();
    assert!(!app.state.session_for(&root).unwrap().sidebar_hidden);
    app.apply_markdown_focus(false);
    app.set_sidebar(false);
    app.remember_session();
    assert!(app.state.session_for(&root).unwrap().sidebar_hidden);
    std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

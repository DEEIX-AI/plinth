//! 文件监视的测试：外部修改如何反映到文件树、文件表、已打开的文档和搜索结果。

use web_time::{Duration, SystemTime};

use plinth_editor::Changes;

use crate::app::workspace::watch::DiskBack;

use super::*;

/// 将 `path` 的修改时间设为当前时间之后 1 秒。
///
/// 测试中写入过快，修改时间可能与打开时相同，无法判断文件被改过。
fn touch_later(path: &Path) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(1))
        .unwrap();
}

fn changes(dir: &Path, paths: &[&str]) -> Changes {
    Changes {
        paths: paths.iter().map(|p| dir.join(p)).collect(),
        rescan: false,
    }
}

fn tree_names(app: &App) -> Vec<String> {
    let ws = app.editor.workspace.as_ref().unwrap();
    ws.rows().iter().map(|e| e.name.clone()).collect()
}

#[test]
fn outside_changes_reach_the_tree_the_index_and_open_files() {
    let dir = sample_folder("watch-outside");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&dir.join("short.rs"));
    app.open_path(&dir.join("a.txt"));
    app.open_picker();
    app.close_picker();
    let indexed = app.overlays.picker.index.len();

    // 其他程序新建了一个文件；修改了已打开且没有未保存修改的 `short.rs`（直接重新读取）；
    // 修改了已打开且有未保存修改的 `a.txt`（提示冲突，不覆盖）。
    std::fs::write(dir.join("new.rs"), "fn new() {}\n").unwrap();
    std::fs::write(dir.join("short.rs"), "fn changed() {}\n").unwrap();
    touch_later(&dir.join("short.rs"));
    let a = app.editor.active.unwrap();
    app.run(Command::Insert("mine ".into()));
    std::fs::write(dir.join("a.txt"), "theirs\n").unwrap();
    touch_later(&dir.join("a.txt"));
    app.apply_changes(changes(&dir, &["new.rs", "short.rs", "a.txt"]));

    assert!(tree_names(&app).contains(&"new.rs".to_owned()));
    let short = app
        .editor
        .documents
        .iter()
        .find(|d| d.name() == "short.rs")
        .unwrap();
    assert_eq!(
        short.text().rope().unwrap().to_string(),
        "fn changed() {}\n"
    );
    let a = &app.editor.documents[a];
    assert!(a.text().rope().unwrap().to_string().starts_with("mine "));
    assert!(!a.can_save_quietly());
    // 冲突的是当前文档：由冲突卡片提示，不另弹提示条。
    assert_eq!(app.active_conflict().as_deref(), Some("a.txt"));
    assert!(app.notice.text.is_none(), "{:?}", app.notice.text);

    // ⌘P 的文件表在后台更新：测试中没有事件循环，需要等待更新完成后手动取回。
    let deadline = web_time::Instant::now() + Duration::from_secs(10);
    while !app.overlays.picker.index.is_ready() || app.overlays.picker.index.len() == indexed {
        assert!(web_time::Instant::now() < deadline, "⌘P 的文件表没改好");
        std::thread::sleep(Duration::from_millis(5));
        app.picker_indexed();
    }
    assert_eq!(app.overlays.picker.index.len(), indexed + 1);
    assert!(
        app.overlays
            .picker
            .index
            .position_of(&dir.join("new.rs"))
            .is_some()
    );

    // 删除文件后：文件树和文件表中都不再有该文件。
    std::fs::remove_file(dir.join("new.rs")).unwrap();
    app.apply_changes(changes(&dir, &["new.rs"]));
    assert!(!tree_names(&app).contains(&"new.rs".to_owned()));
    while !app.overlays.picker.index.is_ready() || app.overlays.picker.index.len() != indexed {
        assert!(web_time::Instant::now() < deadline, "⌘P 的文件表没改好");
        std::thread::sleep(Duration::from_millis(5));
        app.picker_indexed();
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changes_are_handled_together_a_moment_after_the_first() {
    let dir = sample_folder("watch-settle");
    let mut app = app_with(&dir, false);
    // 测试中没有事件循环，不监视目录；但仍可验证收到通知与到期处理的时序。
    assert!(app.disk.watcher.is_none());
    let now = web_time::Instant::now();
    app.files_changed();
    let due = app.disk.changes_due.unwrap();
    assert!(due > now);
    // 后续到达的通知不推迟到期时刻：持续有改动时也会按时处理。
    app.files_changed();
    assert_eq!(app.disk.changes_due, Some(due));
    assert_eq!(app.changes_tick(now), Some(due));
    assert_eq!(app.changes_tick(due), None);
    assert!(app.disk.changes_due.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn search_results_follow_only_the_files_that_changed() {
    let dir = sample_folder("watch-search");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let mut app = app_with(&dir, false);
    app.panels.global.query.set_text("println");
    app.run_global_search();
    finish_search(&mut app);
    let files = |app: &App| -> Vec<String> {
        let results = &app.panels.global.engine.results;
        results.iter().map(|f| f.relative.clone()).collect()
    };
    let before = files(&app);
    assert!(before.contains(&"short.rs".to_owned()));
    assert!(before.contains(&"a.txt".to_owned()));

    // `short.rs` 中不再有匹配、`a.txt` 已删除：只重新搜索这两个文件并从结果中移除；
    // 新增的文件不进入结果（需要手动重新搜索）。
    std::fs::write(dir.join("short.rs"), "fn main() {}\n").unwrap();
    std::fs::remove_file(dir.join("a.txt")).unwrap();
    std::fs::write(dir.join("new.rs"), "println!();\n").unwrap();
    app.apply_changes(changes(&dir, &["short.rs", "a.txt", "new.rs"]));
    // 两个文件在后台重新搜索，搜索完成之前结果列表保持不变。
    assert_eq!(files(&app), before);
    finish_search(&mut app);
    let after = files(&app);
    assert!(!after.contains(&"short.rs".to_owned()));
    assert!(!after.contains(&"a.txt".to_owned()));
    assert!(!after.contains(&"new.rs".to_owned()));
    assert_eq!(after.len(), before.len() - 2);

    // 系统报告有通知被丢弃（`rescan`）：整体重新搜索，新文件也能搜到。
    app.apply_changes(Changes {
        paths: Vec::new(),
        rescan: true,
    });
    finish_search(&mut app);
    assert!(files(&app).contains(&"new.rs".to_owned()));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn files_made_here_reach_quick_open_without_walking_again() {
    let dir = sample_folder("watch-made-here");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let mut app = app_with(&dir, false);
    app.open_picker();
    app.close_picker();
    let before = app.overlays.picker.index.len();

    // 在文件树中一次创建两级的目录和文件：`docs` → `guide` → `intro.md`。
    app.start_new_entry(false);
    app.edit_field(|f| f.insert("docs/guide/intro.md"));
    app.submit_name_input();
    assert!(dir.join("docs/guide/intro.md").is_file());

    // 后台只更新新增的目录与文件（测试中没有事件循环，需要手动取回结果）。
    let deadline = web_time::Instant::now() + Duration::from_secs(10);
    while app
        .overlays
        .picker
        .index
        .position_of(&dir.join("docs/guide/intro.md"))
        .is_none()
    {
        assert!(web_time::Instant::now() < deadline, "⌘P 的文件表没改好");
        std::thread::sleep(Duration::from_millis(5));
        app.picker_indexed();
    }
    assert_eq!(app.overlays.picker.index.len(), before + 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn logs_written_by_others_are_followed_at_the_end() {
    use std::io::Write as _;

    let dir = sample_folder("watch-follow");
    let log = dir.join("app.git.log");
    let lines =
        |from: usize, to: usize| -> String { (from..to).map(|i| format!("line {i}\n")).collect() };
    std::fs::write(&log, lines(0, 200)).unwrap();
    let mut app = app_with(&log, false);
    let root = app.editor.root().unwrap().to_path_buf();
    let log = root.join("app.git.log");
    let append = |from: usize, to: usize, n: u64| {
        let mut file = std::fs::File::options().append(true).open(&log).unwrap();
        file.write_all(lines(from, to).as_bytes()).unwrap();
        file.set_modified(web_time::SystemTime::now() + Duration::from_secs(5 * n))
            .unwrap();
    };
    let caret_line = |app: &App| {
        let doc = app.editor.active().unwrap();
        doc.text().line_of(doc.selection.head)
    };

    // 光标在最后一行：其他程序向文件末尾追加内容，光标跟随到新的末尾并滚动到可见，
    // 不提示「已重新加载」。
    let end = app.editor.active().unwrap().text().end_pos();
    app.select(end, end);
    append(200, 300, 1);
    app.apply_changes(changes(&root, &["app.git.log"]));
    assert_eq!(caret_line(&app), 300);
    assert!(app.status.message.is_none());
    let doc = app.editor.active().unwrap();
    assert!(!doc.is_dirty());
    assert!(doc.scroll_line + app.visible_lines() as f64 > 300.0);

    // 光标在上方：追加的内容同样载入，光标位置和滚动位置都不变。
    let at = app.editor.active().unwrap().text().line_start(10);
    app.select(at, at);
    let scroll = app.editor.active().unwrap().scroll_line;
    append(300, 310, 2);
    app.apply_changes(changes(&root, &["app.git.log"]));
    assert_eq!(caret_line(&app), 10);
    assert_eq!(app.editor.active().unwrap().scroll_line, scroll);
    assert_eq!(app.editor.active().unwrap().text().line_count(), 311);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn conflicts_wait_for_the_user_to_pick_a_side() {
    let dir = sample_folder("watch-conflict");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let mut app = app_with(&dir.join("a.txt"), false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.open_path(&dir.join("short.rs"));
    let disk = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();

    // 两个标签都有未保存的修改，磁盘上的文件又被其他程序修改。
    app.run(Command::Insert("// mine\n".into()));
    app.open_path(&dir.join("a.txt"));
    app.run(Command::Insert("mine ".into()));
    std::fs::write(dir.join("a.txt"), "theirs\n").unwrap();
    std::fs::write(dir.join("short.rs"), "fn theirs() {}\n").unwrap();
    touch_later(&dir.join("a.txt"));
    touch_later(&dir.join("short.rs"));
    app.apply_changes(changes(&dir, &["a.txt", "short.rs"]));

    // 当前标签显示冲突卡片；另一个标签只在提示条中列出。
    paint(&mut app);
    let (card, buttons) = app.hits.conflict_card.clone().unwrap();
    assert_eq!(buttons.len(), 4);
    assert!(buttons.iter().all(|(b, _)| card.contains(b.x, b.y)));
    assert!(card.right() <= app.layout.editor.right());
    let notice = app.notice.text.clone().unwrap_or_default();
    assert!(
        notice.contains("short.rs") && !notice.contains("a.txt"),
        "{notice}"
    );

    // 卡片遮挡下方的文字：悬停只识别按钮，点击卡片空白处不移动光标。
    let caret = app.editor.active().unwrap().selection;
    app.on_mouse_move(card.x + 20.0, card.y + card.h / 2.0);
    assert_eq!(app.pointer.hover, Hover::None);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert_eq!(app.editor.active().unwrap().selection, caret);

    // ⌘S 不会静默覆盖：没有系统提示框时提示先选择，磁盘上仍是其他程序写入的内容。
    app.save_active();
    assert_eq!(disk("a.txt"), "theirs\n");

    // 比较：打开并排的差异标签，左边是磁盘版本，右边是自己的修改。
    let button = |app: &App, action: ConflictAction| {
        let (_, buttons) = app.hits.conflict_card.clone().unwrap();
        buttons.iter().find(|(_, a)| *a == action).unwrap().0
    };
    let compare = button(&app, ConflictAction::Compare);
    app.on_mouse_move(compare.x + 4.0, compare.y + 4.0);
    assert_eq!(
        app.pointer.hover,
        Hover::ConflictButton(ConflictAction::Compare)
    );
    app.on_mouse_down(MouseButton::Left);
    let diff = app.editor.active().unwrap();
    assert_eq!(diff.title.as_deref(), Some("比较：a.txt"));
    assert!(diff.readonly && !diff.shows_text());
    let view = diff.diff.as_deref().unwrap();
    assert_eq!(view.old.text.to_string(), "theirs\n");
    assert!(view.new.text.to_string().starts_with("mine "));
    assert_eq!(view.hunks.len(), 1);
    paint(&mut app);

    // 回到 a.txt，使用磁盘版本：内容替换为磁盘上的版本，没有未保存的修改；⌘Z 恢复本地的修改。
    app.open_path(&dir.join("a.txt"));
    paint(&mut app);
    let take = button(&app, ConflictAction::TakeDisk);
    app.on_mouse_move(take.x + 4.0, take.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "theirs\n");
    assert!(!doc.is_dirty() && !doc.in_conflict());
    paint(&mut app);
    assert!(app.hits.conflict_card.is_none());
    app.run(Command::Undo);
    assert!(app.editor.active().unwrap().is_dirty());

    // short.rs 保留本地的修改：冲突解除，之后 ⌘S 直接覆盖磁盘上的文件。
    app.open_path(&dir.join("short.rs"));
    paint(&mut app);
    let keep = button(&app, ConflictAction::KeepMine);
    app.on_mouse_move(keep.x + 4.0, keep.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.active_conflict().is_none());
    app.save_active();
    assert!(disk("short.rs").starts_with("// mine\n"));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_save_path_overwrites_a_conflict() {
    let dir = sample_folder("watch-no-overwrite");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let mut app = app_with(&dir.join("a.txt"), false);
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.open_path(&dir.join("short.rs"));
    let id = app.editor.documents[0].id;

    // a.txt 有未保存的修改；其他程序修改了该文件，文件监视尚未发出通知。
    app.open_path(&dir.join("a.txt"));
    app.run(Command::Insert("mine ".into()));
    std::fs::write(dir.join("a.txt"), "theirs\n").unwrap();
    touch_later(&dir.join("a.txt"));
    app.open_path(&dir.join("short.rs"));

    // 关闭时选择「保存」与保存时格式化都经过同一个保存入口：不写入，切回 a.txt 等待用户选择。
    assert!(!app.save_document(id, None));
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "theirs\n"
    );
    assert_eq!(app.editor.active().unwrap().id, id);
    assert_eq!(app.active_conflict().as_deref(), Some("a.txt"));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn workspace_save_respects_another_writer_and_rechecks_the_disk() {
    let dir = sample_folder("save-workspace-lock");
    let path = dir.join("note.md");
    std::fs::write(&path, "original\n").unwrap();
    let mut app = app_with(&path, false);
    let id = app.editor.active().unwrap().id;
    app.run(Command::Insert("my edit ".into()));

    let layout = plinth_config::WorkspaceLayout::new(&dir);
    let other_writer = layout.acquire_lock().unwrap();
    assert!(!app.save_document(id, None));
    assert!(app.editor.active().unwrap().is_dirty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original\n");
    std::fs::write(&path, "written by the other process\n").unwrap();
    drop(other_writer);

    assert!(!app.save_document(id, None));
    assert!(app.editor.active().unwrap().in_conflict());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "written by the other process\n"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn background_rereads_keep_only_the_latest_and_skip_edited_documents() {
    let dir = sample_folder("watch-reread");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let mut app = app_with(&dir, false);
    let path = dir.join("short.rs");
    app.open_path(&path);
    let index = app.editor.active.unwrap();
    let id = app.editor.documents[index].id;
    // 按 `sync_documents` 的方式发出一次重新读取，但不立即接收结果：先取得读取的内容，
    // 再按给定的顺序交回。
    let reread = |app: &mut App, text: &str, later: u64| {
        std::fs::write(&path, text).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() + Duration::from_secs(later))
            .unwrap();
        let plinth_editor::DiskSync::Reread(reread) = app.editor.documents[index].check_disk()
        else {
            panic!("干净的文档被改了应该要重读");
        };
        (
            app.disk.rereads.tickets.issue(id),
            DiskBack::Read(reread.read()),
        )
    };
    let text = |app: &App| {
        app.editor.documents[index]
            .text()
            .rope()
            .unwrap()
            .to_string()
    };

    // 文件连续修改两次，先发出的读取后到达：采用后发出的结果，后到达的旧内容不覆盖新内容。
    let (first, old) = reread(&mut app, "fn first() {}\n", 1);
    let (second, new) = reread(&mut app, "fn second() {}\n", 2);
    let sender = app.disk.rereads.results.0.clone();
    sender.send((id, second, new)).unwrap();
    sender.send((id, first, old)).unwrap();
    app.poll_rereads();
    assert_eq!(text(&app), "fn second() {}\n");
    assert!(app.editor.documents[index].can_save_quietly());

    // 读取期间用户修改了文档：不采用读取的内容，改为冲突，用户的修改保留。
    let (third, theirs) = reread(&mut app, "fn theirs() {}\n", 3);
    app.run(Command::Insert("mine ".into()));
    sender.send((id, third, theirs)).unwrap();
    app.poll_rereads();
    assert!(text(&app).starts_with("mine fn second"));
    assert_eq!(app.active_conflict().as_deref(), Some("short.rs"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn background_tree_scans_keep_only_the_latest_per_folder() {
    let dir = sample_folder("watch-tree-scan");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let mut app = app_with(&dir, false);
    // 按 `apply_changes` 的方式发出一次扫描，但不立即接收结果：先完成扫描，再按给定顺序交回。
    let scan = |app: &mut App| {
        let scan = app.editor.workspace.as_ref().unwrap().scan(None);
        let tickets: Vec<u64> = scan
            .dirs()
            .iter()
            .map(|d| app.panels.tree.scans.tickets.issue(d.clone()))
            .collect();
        (tickets, scan.run())
    };

    // 目录连续变化两次，先发出的扫描后到达：采用后发出的结果，后到达的旧内容不覆盖新内容。
    std::fs::write(dir.join("first.rs"), "").unwrap();
    let old = scan(&mut app);
    std::fs::write(dir.join("second.rs"), "").unwrap();
    let new = scan(&mut app);
    let sender = app.panels.tree.scans.results.0.clone();
    sender.send(new).unwrap();
    sender.send(old).unwrap();
    app.poll_tree_scans();
    let names = tree_names(&app);
    assert!(names.iter().any(|n| n == "first.rs"), "{names:?}");
    assert!(names.iter().any(|n| n == "second.rs"), "{names:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn large_files_save_in_the_background_and_skip_their_own_write() {
    let dir = sample_folder("watch-large-save");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let path = dir.join("big.log");
    let line = "2026-10-29 ok\n";
    let count = plinth_editor::LARGE_FILE as usize / line.len() + 10;
    std::fs::write(&path, line.repeat(count)).unwrap();
    let mut app = app_with(&dir, false);
    app.open_path(&path);
    let index = app.editor.active.unwrap();
    let id = app.editor.documents[index].id;
    assert!(app.editor.documents[index].is_large());

    // ⌘S 在后台保存（测试中没有事件循环，保存就地完成并立即接收结果）。
    app.run(Command::Insert("A".into()));
    app.save_active();
    assert!(!app.saving(id));
    assert!(!app.editor.documents[index].is_dirty());
    let head = std::fs::read(&path).unwrap()[..line.len() + 1].to_vec();
    assert_eq!(head, format!("A{line}").into_bytes());

    // 正在后台保存的文档不随磁盘同步：本程序写出的文件不会被视为外部修改而报告冲突。
    app.run(Command::Insert("B".into()));
    app.disk.saves.running.insert(id);
    touch_later(&path);
    app.apply_changes(changes(&dir, &["big.log"]));
    assert!(app.active_conflict().is_none());
    app.disk.saves.running.remove(&id);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn conflict_keep_both_saves_unsaved_copy_and_reloads_disk() {
    let dir = sample_folder("watch-keep-both");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let note = dir.join("note.md");
    std::fs::write(&note, "initial\n").unwrap();
    let mut app = app_with(&note, false);

    app.run(Command::Insert("mine ".into()));
    std::fs::write(&note, "theirs\n").unwrap();
    touch_later(&note);
    app.apply_changes(changes(&dir, &["note.md"]));
    assert_eq!(app.active_conflict().as_deref(), Some("note.md"));

    paint(&mut app);
    let (_, buttons) = app.hits.conflict_card.clone().unwrap();
    let keep_both = buttons
        .iter()
        .find(|(_, a)| *a == ConflictAction::KeepBoth)
        .unwrap()
        .0;
    app.on_mouse_move(keep_both.x + 4.0, keep_both.y + 4.0);
    app.on_mouse_down(MouseButton::Left);

    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "theirs\n");
    assert!(!doc.is_dirty() && !doc.in_conflict());

    let copies: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("note.conflict-") && n.ends_with(".md"))
        })
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(
        std::fs::read_to_string(&copies[0]).unwrap(),
        "mine initial\n"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn case_only_rename_updates_tab_preview_scroll_and_attribution() {
    let dir = sample_folder("watch-case-only-rename");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let old = dir.join("note.md");
    let content: String = (0..80).map(|i| format!("Paragraph line {i}\n\n")).collect();
    std::fs::write(&old, &content).unwrap();

    let mut app = app_with(&dir, false);
    app.editor
        .apply_preview_defaults(|_| plinth_editor::PreviewMode::Preview);
    app.open_path(&old);
    let id = app.editor.active().unwrap().id;
    paint(&mut app);
    app.preview.markdown.set_scroll(140.0);

    // 切到另一个文件以使 `path_scrolls` 与 `recent_memos` 落入按路径记忆表，随后关闭原标签验证按路径恢复。
    app.open_path(&dir.join("short.rs"));
    paint(&mut app);
    app.close_tabs(vec![id]);

    // 写入归属 sidecar 并通过 submit_rename 执行仅改大小写重命名。
    let layout = plinth_config::WorkspaceLayout::new(&dir);
    let map = plinth_core::attribution::AttributionMap::new(vec![
        plinth_core::attribution::AttributionSpan {
            start: 0,
            end: 9,
            contributor: plinth_core::attribution::Contributor::new(
                plinth_core::attribution::ContributorKind::Ai,
            ),
            quote: None,
            conversation_id: None,
            updated_at: None,
        },
    ]);
    plinth_config::AttributionDocument::save_for_file(&layout, "note.md", &content, &map).unwrap();

    // 再重新打开并检查标签路径与滚动/归属迁移。
    app.open_path(&old);
    let id = app.editor.active().unwrap().id;
    app.submit_rename(&old, "Note.md");
    let renamed = dir.join("Note.md");
    assert_eq!(
        app.editor
            .documents
            .iter()
            .find(|d| d.id == id)
            .and_then(|d| d.path.as_deref()),
        Some(renamed.as_path())
    );

    app.close_tabs(vec![id]);
    app.open_path(&renamed);
    paint(&mut app);
    let actual_scroll = app.preview.markdown.scroll();
    assert!(
        (actual_scroll - 140.0).abs() < 0.5,
        "expected restored scroll 140.0, got {actual_scroll}"
    );
    assert!(
        plinth_config::AttributionDocument::load_for_file(&layout, "Note.md", &content).is_some()
    );
    assert!(
        plinth_config::AttributionDocument::load_for_file(&layout, "note.md", &content).is_none()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_tabs_does_not_steal_focus_for_conflicting_background_tab() {
    let dir = sample_folder("watch-close-conflict-focus");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let a = dir.join("a.txt");
    let b = dir.join("short.rs");
    let mut app = app_with(&dir, false);
    app.panels.sidebar.legacy_chrome = false;
    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.open_path(&a);
    app.run(Command::Insert("dirty-a\n".into()));
    let id_a = app.editor.active().unwrap().id;
    app.open_path(&b);
    let id_b = app.editor.active().unwrap().id;
    app.config.auto_save = None;

    // 让后台标签 `a.txt` 进入磁盘冲突状态，同时保持 `short.rs` 为当前激活标签。
    std::fs::write(&a, "external-a\n").unwrap();
    touch_later(&a);
    app.apply_changes(changes(&dir, &["a.txt"]));
    assert!(app.editor.document(id_a).unwrap().in_conflict());
    assert_eq!(app.editor.active().unwrap().id, id_b);

    app.close_tabs(vec![id_a]);
    assert!(app.closing.prompt.is_some());
    assert_eq!(app.editor.active().unwrap().id, id_b);

    // 验证 KeepMine 后会清理 auto_save_watch.tried。
    app.closing.prompt = None;
    let idx_a = app.editor.index_of(id_a).unwrap();
    app.activate_tab(idx_a);
    app.auto_save_watch
        .tried
        .push((id_a, app.editor.document(id_a).unwrap().revision));
    paint(&mut app);
    let (_, buttons) = app.hits.conflict_card.clone().unwrap();
    let keep_mine = buttons
        .iter()
        .find(|(_, a)| *a == ConflictAction::KeepMine)
        .unwrap()
        .0;
    app.on_mouse_move(keep_mine.x + 4.0, keep_mine.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(!app.auto_save_watch.tried.iter().any(|(d, _)| *d == id_a));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rename_and_move_sync_wikilinks_relative_images_and_skip_code() {
    let dir = sample_folder("watch-relocate-links");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let old_note = dir.join("old.md");
    let index_note = dir.join("index.md");
    let assets_dir = dir.join("assets");
    let sub_dir = dir.join("sub");
    std::fs::create_dir_all(&assets_dir).unwrap();
    std::fs::create_dir_all(&sub_dir).unwrap();
    std::fs::write(assets_dir.join("pic.png"), b"png").unwrap();
    std::fs::write(&old_note, "# Old\n\n![](assets/pic.png)\n").unwrap();
    std::fs::write(
        &index_note,
        "See [[old]] and [[old#sec|alias]] and [doc](old.md#sec).\n\nInline `[[old]]` stays.\n\n```md\n[[old]] [doc](old.md)\n```\n",
    )
    .unwrap();

    let mut app = app_with(&index_note, false);
    // 1. 重命名笔记 `old.md` -> `new.md`，仅改写正文双链与相对链接，保留代码块/行内代码。
    app.submit_rename(&old_note, "new.md");
    let updated_index = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap();
    assert!(updated_index.contains("[[new]]"), "{updated_index}");
    assert!(
        updated_index.contains("[[new#sec|alias]]"),
        "{updated_index}"
    );
    assert!(
        updated_index.contains("[doc](new.md#sec)"),
        "{updated_index}"
    );
    assert!(updated_index.contains("Inline `[[old]]` stays."));
    assert!(updated_index.contains("```md\n[[old]] [doc](old.md)\n```"));

    // 2. 重命名附件目录 `assets` -> `media`，以及移动笔记 `new.md` -> `sub/new.md`。
    app.submit_rename(&assets_dir, "media");
    let new_note = dir.join("new.md");
    assert_eq!(
        std::fs::read_to_string(&new_note).unwrap(),
        "# Old\n\n![](media/pic.png)\n"
    );
    app.move_entries(std::slice::from_ref(&new_note), &sub_dir);
    assert_eq!(
        std::fs::read_to_string(sub_dir.join("new.md")).unwrap(),
        "# Old\n\n![](../media/pic.png)\n"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn take_disk_refreshes_live_preview_and_clears_table_transients() {
    use plinth_editor::PreviewMode;

    let dir = sample_folder("watch-take-disk-preview");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let note = dir.join("table.md");
    std::fs::write(&note, "| A | B |\n| --- | --- |\n| 1 | 2 |\n").unwrap();
    let mut app = app_with(&note, false);
    if let Some(doc) = app.editor.active_mut() {
        doc.set_preview_mode(PreviewMode::Preview);
    }
    paint(&mut app);

    let doc_id = app.editor.active().unwrap().id;
    app.preview
        .markdown
        .table_col_widths
        .entry(doc_id)
        .or_default()
        .insert(0, vec![120.0, 120.0]);

    app.run(Command::Insert("mine\n".into()));
    std::fs::write(&note, "# Fresh Disk Heading\n").unwrap();
    touch_later(&note);
    app.apply_changes(changes(&dir, &["table.md"]));

    paint(&mut app);
    let (_, buttons) = app.hits.conflict_card.clone().unwrap();
    let take_disk = buttons
        .iter()
        .find(|(_, a)| *a == ConflictAction::TakeDisk)
        .unwrap()
        .0;
    app.on_mouse_move(take_disk.x + 4.0, take_disk.y + 4.0);
    app.on_mouse_down(MouseButton::Left);

    let doc = app.editor.active().unwrap();
    assert!(!app.preview.markdown.table_col_widths.contains_key(&doc_id));
    assert!(app.preview.markdown.table_selection.is_none());
    assert!(app.preview.markdown.is_checked(doc.revision));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn external_delete_marks_tab_shows_banner_and_confirms_recreate() {
    let dir = sample_folder("watch-external-delete");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let sub = dir.join("nested");
    std::fs::create_dir_all(&sub).unwrap();
    let note = sub.join("note.md");
    std::fs::write(&note, "hello\n").unwrap();
    let mut app = app_with(&note, false);

    // 外部删除父目录后同步：标签被标记为已删除、右上角显示提示卡片，且手动保存不会静默重建。
    std::fs::remove_dir_all(&sub).unwrap();
    app.apply_changes(changes(&dir, &["nested/note.md"]));

    let doc = app.editor.active().unwrap();
    assert!(doc.is_deleted_on_disk());
    assert_eq!(app.active_deleted().as_deref(), Some("note.md"));

    app.save_active();
    assert!(!note.exists(), "manual save must confirm before recreating");

    paint(&mut app);
    let (_, buttons) = app.hits.deleted_card.clone().unwrap();
    let recreate = buttons
        .iter()
        .find(|(_, a)| *a == DeletedAction::Recreate)
        .unwrap()
        .0;
    app.on_mouse_move(recreate.x + 4.0, recreate.y + 4.0);
    app.on_mouse_down(MouseButton::Left);

    assert!(note.exists(), "Recreate action should recreate file");
    assert!(!app.editor.active().unwrap().is_deleted_on_disk());

    // 再次外部删除并点击「关闭标签」，标签应关闭。
    std::fs::remove_file(&note).unwrap();
    app.apply_changes(changes(&dir, &["nested/note.md"]));
    paint(&mut app);
    let (_, buttons) = app.hits.deleted_card.clone().unwrap();
    let close = buttons
        .iter()
        .find(|(_, a)| *a == DeletedAction::Close)
        .unwrap()
        .0;
    app.on_mouse_move(close.x + 4.0, close.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.editor.documents.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn readonly_save_failure_offers_save_as_and_clears_retry_queue() {
    let dir = sample_folder("watch-readonly-save-as");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let a = dir.join("a.txt");
    let mut app = app_with(&a, false);
    let id = app.editor.active().unwrap().id;

    app.disk.saves.again.insert(id, false);
    assert!(!app.write_document_with(id, None, true, true) || !app.disk.saves.again[&id]);
    app.disk.saves.running.insert(id);
    // 后台保存过程中若同时有自动保存（quiet=true）与手动保存（quiet=false），保留 non-quiet。
    app.write_document_with(id, None, true, true);
    assert_eq!(app.disk.saves.again.get(&id), Some(&false));
    app.disk.saves.running.remove(&id);
    app.disk.saves.again.clear();

    let err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "read-only");
    app.save_failed(id, "a.txt", &err);
    assert_eq!(app.notice.action, Some(NoticeAction::SaveAs(id)));

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn tree_delete_symlink_closes_canonical_tab_and_restores_home() {
    let dir = sample_folder("watch-symlink-delete");
    let external = sample_folder("watch-symlink-external");
    let ext_note = external.join("linked.md");
    std::fs::write(&ext_note, "# Linked\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_folder_now(&dir);
    let symlink_path = dir.join("linked.md");
    std::os::unix::fs::symlink(&ext_note, &symlink_path).unwrap();

    // 通过符号链接打开文件，再在写作工作区从文件树删除该符号链接：应关闭干净标签并回到主页。
    app.open_path(&symlink_path);
    assert_eq!(app.editor.documents.len(), 1);
    app.delete_entries(std::slice::from_ref(&symlink_path), true);

    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(
        app.editor.documents[0].reading.as_ref(),
        Some(&plinth_editor::Reading::Library)
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&external);
}

#[test]
fn conflict_keep_both_preserves_original_encoding_and_aborts_if_edited_mid_reload() {
    use plinth_editor::Encoding;

    let dir = sample_folder("watch-keep-both-encoding");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let note = dir.join("utf16.txt");
    let encode_utf16_le = |s: &str| {
        let mut out = vec![0xFFu8, 0xFE];
        for unit in s.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    };
    std::fs::write(&note, encode_utf16_le("初始\n")).unwrap();
    let mut app = app_with(&note, false);
    assert_eq!(app.editor.active().unwrap().encoding, Encoding::Utf16Le);

    app.run(Command::Insert("本地 ".into()));
    std::fs::write(&note, encode_utf16_le("磁盘新版\n")).unwrap();
    touch_later(&note);
    app.apply_changes(changes(&dir, &["utf16.txt"]));
    assert_eq!(app.active_conflict().as_deref(), Some("utf16.txt"));

    app.resolve_conflict(ConflictAction::KeepBoth);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "磁盘新版\n");
    assert_eq!(doc.encoding, Encoding::Utf16Le);

    let copies: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("utf16.conflict-") && n.ends_with(".txt"))
        })
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(
        std::fs::read(&copies[0]).unwrap(),
        encode_utf16_le("本地 初始\n")
    );

    // Verify stale DiskBack::Taken after a newer revision does not flash "kept-both" or clear conflict.
    let mut doc_id = app.editor.active().unwrap().id;
    let take = app
        .editor
        .document(doc_id)
        .unwrap()
        .begin_take_disk_version()
        .unwrap();
    app.run(Command::Insert("newer".into()));
    std::fs::write(&note, encode_utf16_le("第三次\n")).unwrap();
    touch_later(&note);
    app.apply_changes(changes(&dir, &["utf16.txt"]));
    doc_id = app.editor.active().unwrap().id;
    app.status.message = None;
    app.finish_take_disk_version(doc_id, take.read(), Some("stale.conflict.txt".into()));
    assert!(app.editor.active().unwrap().in_conflict());
    assert!(
        app.status.message.is_none(),
        "stale KeepBoth reload must not flash kept-both notice"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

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

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn refocusing_refreshes_an_unwatched_extra_folder_despite_a_live_root() {
    use plinth_editor::Watcher;

    let (mut app, root, extra) = attached_workspace("watch-extra-refocus");
    app.disk.watcher = Some(Watcher::start(&root, || {}).unwrap());
    app.disk
        .extra_watchers
        .push(Watcher::start(&extra, || {}).unwrap());
    app.open_picker();
    app.close_picker();
    assert!(
        app.overlays
            .picker
            .index
            .position_of(&extra.join("note.md"))
            .is_some()
    );

    // 两个目录都有监视时，切回窗口不使已有索引失效。
    app.check_disk();
    assert!(!app.overlays.picker.stale);

    // 附加目录未能注册时，只有根目录的监视仍然有效。
    app.disk.extra_watchers.clear();
    let added = extra.join("outside.md");
    std::fs::write(&added, "external change").unwrap();
    app.check_disk();
    assert!(
        app.editor
            .workspace
            .as_ref()
            .unwrap()
            .row_of(&added)
            .is_some()
    );
    assert!(app.overlays.picker.stale);
    app.open_picker();
    assert!(app.overlays.picker.index.position_of(&added).is_some());
}

#[test]
fn project_settings_open_and_reopen_without_notices() {
    let dir = sample_folder("open-project-config");
    let metadata = dir.join(".plinth");
    std::fs::create_dir(&metadata).unwrap();
    let config = metadata.join("config.json");
    let original = r#"{"files":{"exclude":["*.log"]},"markdown":{"imageFolder":"media"}}"#;
    std::fs::write(&config, original).unwrap();

    let app = app_with(&dir, false);
    let mut plinth = crate::plinth::Plinth::new(None, None);
    let main = plinth.add_detached(app);
    assert!(plinth.app(main).notice.text.is_none());
    for page in [SettingsPage::General, SettingsPage::Workspaces] {
        let settings = plinth.settings_for_test(main, page);
        assert_eq!(
            settings.panels.project_image_folder.as_deref(),
            Some("media")
        );
        assert!(settings.notice.text.is_none());
        settings.window.hidden = true;
        plinth.settle_for_test();
    }
    let editor = plinth.app(main);
    assert_eq!(editor.panels.project_image_folder.as_deref(), Some("media"));
    assert!(editor.notice.text.is_none());
    assert_eq!(std::fs::read_to_string(config).unwrap(), original);
    assert!(!metadata.join(".gitignore").exists());
}

#[test]
fn project_settings_reload_quietly_without_writing() {
    let dir = sample_folder("watch-project-config");
    let dir = plinth_config::files::canonicalize(dir).unwrap();
    let mut app = app_with(&dir, false);
    let metadata = dir.join(".plinth");
    assert!(!metadata.exists());
    std::fs::create_dir(&metadata).unwrap();
    let config = metadata.join("config.json");
    std::fs::write(&config, "{").unwrap();
    app.apply_changes(changes(&dir, &[".plinth"]));
    assert!(app.notice.text.is_none());
    app.apply_changes(changes(&dir, &[".plinth/config.json"]));
    assert!(app.notice.text.is_none());
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "{");
    std::fs::write(&config, r#"{"markdown":{"imageFolder":"media"}}"#).unwrap();
    app.apply_changes(changes(
        &dir,
        &[".plinth/history/a", "nested/.plinth/config.json"],
    ));
    assert!(app.panels.project_image_folder.is_none());
    app.apply_changes(changes(&dir, &[".plinth/config.json"]));
    assert!(app.notice.text.is_none());
    assert_eq!(app.panels.project_image_folder.as_deref(), Some("media"));

    // A background rescan must leave an existing, actionable notice in place.
    app.notify(NoticeKind::Error, "save failed");
    std::fs::write(&config, r#"{"files":{"exclude":["*.log"]}}"#).unwrap();
    app.apply_changes(Changes {
        paths: Vec::new(),
        rescan: true,
    });
    assert!(app.panels.project_image_folder.is_none());
    assert_eq!(app.notice.text.as_deref(), Some("save failed"));
    assert!(!metadata.join(".gitignore").exists());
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
    use crate::app::hits::ConflictHit;
    let card = app.hits.conflict_card.rect_of(&ConflictHit::Card).unwrap();
    let actions = ConflictAction::ALL;
    assert_eq!(actions.len(), 4);
    assert!(actions.iter().all(|&action| {
        let rect = app
            .hits
            .conflict_card
            .rect_of(&ConflictHit::Action(action))
            .unwrap();
        card.contains(rect.x, rect.y)
    }));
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
        app.hits
            .conflict_card
            .rect_of(&ConflictHit::Action(action))
            .unwrap()
    };
    let compare = button(&app, ConflictAction::Compare);
    app.on_mouse_move(compare.x + 4.0, compare.y + 4.0);
    assert_eq!(
        app.pointer.hover,
        Hover::Chrome(ChromeHover::ConflictButton(ConflictAction::Compare))
    );
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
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
    app.on_mouse_up(MouseButton::Left);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "theirs\n");
    assert!(!doc.is_dirty() && !doc.in_conflict());
    paint(&mut app);
    assert!(app.hits.conflict_card.is_empty());
    app.run(Command::Undo);
    assert!(app.editor.active().unwrap().is_dirty());

    // short.rs 保留本地的修改：冲突解除，之后 ⌘S 直接覆盖磁盘上的文件。
    app.open_path(&dir.join("short.rs"));
    paint(&mut app);
    let keep = button(&app, ConflictAction::KeepMine);
    app.on_mouse_move(keep.x + 4.0, keep.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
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
fn case_only_rename_updates_tab_preview_scroll_without_touching_legacy_metadata() {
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

    let legacy = dir.join(".plinth/attribution/legacy.json");
    std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    std::fs::write(&legacy, "legacy").unwrap();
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
    assert_eq!(std::fs::read_to_string(legacy).unwrap(), "legacy");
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
    let recreate = app
        .hits
        .deleted_card
        .rect_of(&crate::app::hits::DeletedHit::Action(
            DeletedAction::Recreate,
        ))
        .unwrap();
    app.on_mouse_move(recreate.x + 4.0, recreate.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);

    assert!(note.exists(), "Recreate action should recreate file");
    assert!(!app.editor.active().unwrap().is_deleted_on_disk());

    // 再次外部删除并点击「关闭标签」，标签应关闭。
    std::fs::remove_file(&note).unwrap();
    app.apply_changes(changes(&dir, &["nested/note.md"]));
    paint(&mut app);
    let close = app
        .hits
        .deleted_card
        .rect_of(&crate::app::hits::DeletedHit::Action(DeletedAction::Close))
        .unwrap();
    app.on_mouse_move(close.x + 4.0, close.y + 4.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.editor.documents.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn remote_commit_unsupported_or_lost_save_offers_save_as() {
    use std::io::{Error, ErrorKind};
    let dir = sample_folder("remote-save-failed");
    let mut app = app_with(&dir.join("a.txt"), false);
    let doc = app.editor.active_mut().unwrap();
    let id = doc.id;
    let target = plinth_backend::Target::new("remote-save-unsupported").unwrap();
    doc.path = Some(plinth_backend::virtual_path(&target, b"/work/note.md"));
    for kind in [ErrorKind::Unsupported, ErrorKind::BrokenPipe] {
        app.save_failed(id, "note.md", &Error::from(kind));
        assert_eq!(app.notice.action, Some(NoticeAction::SaveAs(id)));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn readonly_save_failure_offers_save_as_and_clears_retry_queue() {
    let dir = sample_folder("watch-readonly-save-as");
    let dir = plinth_config::files::canonicalize(&dir).unwrap();
    let a = dir.join("a.txt");
    let mut app = app_with(&a, false);
    let id = app.editor.active().unwrap().id;

    app.disk.saves.queue(id, None);
    assert!(
        !app.write_document_with(id, None, true, crate::app::workspace::SaveMode::Background)
            || app.disk.saves.again[&id].is_none()
    );
    app.disk.saves.running.insert(id);
    // 后台保存过程中若同时有自动保存（quiet=true）与手动保存（quiet=false），保留 non-quiet。
    app.write_document_with(id, None, true, crate::app::workspace::SaveMode::Background);
    assert_eq!(app.disk.saves.again.get(&id), Some(&None));
    app.disk.saves.running.remove(&id);
    app.disk.saves.again.clear();

    let err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "read-only");
    app.save_failed(id, "a.txt", &err);
    assert_eq!(app.notice.action, Some(NoticeAction::SaveAs(id)));

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn tree_delete_symlink_closes_canonical_tab_and_restores_new_tab() {
    let dir = sample_folder("watch-symlink-delete");
    let external = sample_folder("watch-symlink-external");
    let ext_note = external.join("linked.md");
    std::fs::write(&ext_note, "# Linked\n").unwrap();

    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.open_folder_now(&dir);
    let symlink_path = dir.join("linked.md");
    std::os::unix::fs::symlink(&ext_note, &symlink_path).unwrap();

    // 通过符号链接打开文件，再在写作工作区从文件树删除该符号链接：应关闭干净标签并回到新标签页。
    app.open_path(&symlink_path);
    assert_eq!(app.editor.documents.len(), 1);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    app.ask_delete_all(vec![root.join(symlink_path.file_name().unwrap())], true);
    assert!(app.alert_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
        false
    ));

    assert_eq!(app.editor.documents.len(), 1);
    assert_eq!(
        app.editor.documents[0].reading.as_ref(),
        Some(&plinth_editor::Reading::NewTab)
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
    let saved = app
        .editor
        .document(doc_id)
        .unwrap()
        .create_copy(&dir.join("stale.conflict.txt"))
        .unwrap();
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
    app.finish_take_disk_version(doc_id, take.read(), Some(saved));
    assert!(
        app.notice
            .text
            .as_deref()
            .unwrap()
            .contains("stale.conflict.txt")
    );
    assert!(app.notice.action.is_some());
    assert!(app.editor.active().unwrap().in_conflict());
    assert!(
        app.status.message.is_none(),
        "stale KeepBoth reload must not flash kept-both notice"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn overwrite_choices_do_not_authorize_a_newer_disk_version() {
    for card in [true, false] {
        let dir = sample_folder("conflict-stale-choice");
        let path = dir.join("note.md");
        std::fs::write(&path, "one\n").unwrap();
        let stamp = std::fs::metadata(&path).unwrap().modified().unwrap();
        let mut app = app_with(&path, false);
        let id = app.editor.active().unwrap().id;
        app.run(Command::Insert("my ".into()));
        std::fs::write(&path, "two\n").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        if card {
            app.config.auto_save = Some(plinth_config::AutoSave::AfterDelay);
            app.auto_save(&[id]);
            assert!(app.editor.document(id).unwrap().in_conflict());
        } else {
            assert!(app.confirm_overwrite(id));
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two\n");
        app.config.auto_save = Some(plinth_config::AutoSave::Off);
        if card {
            app.resolve_conflict(ConflictAction::Compare);
            let diff = app.editor.active().unwrap().diff.as_deref().unwrap();
            assert_eq!(diff.old.text.to_string(), "two\n");
            app.open_path(&path);
        }
        std::fs::write(&path, "third\n").unwrap();
        if card {
            app.resolve_conflict(ConflictAction::KeepMine);
            app.save_active();
        } else {
            app.answer_overwrite(id, crate::app::OverwriteChoice::Overwrite);
        }
        let doc = app.editor.document(id).unwrap();
        assert!(doc.in_conflict() && doc.is_dirty());
        assert_eq!(doc.text().rope().unwrap(), "my one\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "third\n");
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn same_stamp_notifications_and_refocus_check_the_saved_bytes() {
    let dir = plinth_config::files::canonicalize(sample_folder("watch-matching-stamp")).unwrap();
    let path = dir.join("note.md");
    std::fs::write(&path, "one").unwrap();
    let stamp = path.metadata().unwrap().modified().unwrap();
    let replace = |s: &str| {
        std::fs::write(&path, s).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
    };
    let mut app = app_with(&path, false);
    replace("two");
    app.apply_changes(changes(&dir, &["note.md"]));
    let current = |a: &App| {
        a.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    };
    assert_eq!(current(&app), "two");
    let revision = app.editor.active().unwrap().revision;
    app.check_disk();
    assert_eq!(app.editor.active().unwrap().revision, revision);
    replace("new");
    app.check_disk();
    assert_eq!(current(&app), "new");

    app.config.auto_save = Some(plinth_config::AutoSave::Off);
    app.run(Command::Insert("local ".into()));
    let draft = current(&app);
    replace("ext");
    app.apply_changes(changes(&dir, &["note.md"]));
    assert!(app.editor.active().unwrap().in_conflict());
    assert_eq!(current(&app), draft);
    app.save_active();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "ext");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn duplicate_dirty_text_preserves_encoding_line_endings_and_original() {
    use plinth_editor::{Command, Encoding};
    let dir = plinth_config::files::canonicalize(sample_folder("duplicate-encoded")).unwrap();
    for encoding in [Encoding::Utf16Le, Encoding::Utf8Bom, Encoding::Utf16Be] {
        let path = dir.join(format!("{encoding:?}.md"));
        let original = encoding.encode("正文\r\n").unwrap();
        std::fs::write(&path, &original).unwrap();
        let mut app = app_with(&path, false);
        app.config.auto_save = Some(plinth_config::AutoSave::Off);
        app.run(Command::Insert("新".into()));
        app.duplicate_paths(vec![path.clone()]);
        let copy = app.editor.active().unwrap().path.as_deref().unwrap();
        assert_ne!(copy, path);
        assert_eq!(
            std::fs::read(copy).unwrap(),
            encoding.encode("新正文\r\n").unwrap()
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

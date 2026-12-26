use super::*;
use crate::app::inspector::{Action as A, Filter, Row, Scope};
use crate::app::workspace::right_sidebar::{RightPanelId, RightSidebarHit};
use plinth_editor::git::revisions::Source;

fn panel(app: &App) -> &crate::app::inspector::Panel {
    &app.history.inspector.panel
}

fn tap(app: &mut App, a: A) {
    let r = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::History(a))
        .unwrap_or_else(|| {
            panic!(
                "missing {a:?} among {:?} (error {:?})",
                app.hits.right_sidebar.entries().collect::<Vec<_>>(),
                panel(app).error
            )
        });
    press(app, r);
}

fn text(app: &App) -> String {
    app.editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string()
}

fn enter(app: &mut App, s: &str) {
    app.overlays.form_dialog.as_mut().unwrap().name.set_text(s);
    app.submit_form_dialog();
    paint(app);
}

fn open_history_tab(app: &mut App) {
    if !app.right_sidebar_open() && !app.panels.right_sidebar.peek {
        let btn = app.layout.right_sidebar_button;
        assert!(btn.w > 0.0, "missing right sidebar toggle button");
        press(app, btn);
        app.panels.right_sidebar.motion = None;
        app.relayout();
        paint(app);
    }
    let tab = app
        .hits
        .right_sidebar
        .rect_of(&RightSidebarHit::Tab(RightPanelId::History))
        .expect("missing History tab in right sidebar");
    press(app, tab);
    app.panels.right_sidebar.motion = None;
    app.relayout();
    paint(app);
}

fn open(app: &mut App, path: &Path) {
    app.open_path(path);
    paint(app);
    open_history_tab(app);
    assert!(panel(app).open);
    assert_eq!(panel(app).scope, Scope::File);
}

fn draft(app: &mut App) {
    let doc = app.editor.active_mut().unwrap();
    doc.selection = plinth_core::Selection::point(doc.text().end_pos());
    app.run_source_edit(Command::Paste("Unsaved paragraph\n".into()));
    assert!(app.editor.active().unwrap().is_dirty());
}

#[test]
fn inspector_restore_protects_draft_and_one_undo_recovers_it() {
    let (mut app, store, root) = setup("timeline-undo");
    let path = root.join("Guide/Notes.md");
    fs::write(&path, "# Earlier\n").unwrap();
    refresh(&mut app, &store);
    fs::write(&path, "# Disk\n").unwrap();
    refresh(&mut app, &store);
    open(&mut app, &path);
    draft(&mut app);
    let original = text(&app);
    tap(&mut app, A::Row(0));
    assert!(app.editor.active().unwrap().readonly);
    assert_eq!(text(&app), "# Earlier\n");
    tap(&mut app, A::Compare);
    let diff = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert!(!diff.editing && !diff.is_unified());
    shoot(&mut app, "history-current");
    tap(&mut app, A::Restore);
    assert_eq!(text(&app), "# Earlier\n");
    let list = store.revisions(&path).unwrap();
    assert_eq!(list[0].kind, RevisionKind::BeforeRestore);
    assert_eq!(store.text(&list[0].hash).unwrap(), original);
    assert_eq!(fs::read_to_string(&path).unwrap(), "# Disk\n");
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), original);
    assert_eq!(store.reconcile(None).unwrap().changes.len(), 1);
    assert!(!root.join(".plinth").exists());
}

#[test]
fn inspector_workspace_archives_include_saved_files_and_search_paths_and_notes() {
    let (mut app, store, root) = setup("timeline-workspace");
    let path = root.join("Guide/Notes.md");
    fs::write(&path, "# Chapter\n\n[[Start]]\n").unwrap();
    fs::write(root.join("Start.md"), "[[Notes]]\n").unwrap();
    refresh(&mut app, &store);
    open(&mut app, &path);
    draft(&mut app);
    let expected = text(&app);
    assert!(!visible(&app, A::Add));
    app.press_history(A::Add);
    assert!(app.overlays.form_dialog.is_none());
    app.ensure_note_links();
    app.refresh_inspector_links();
    paint(&mut app);
    assert_eq!(app.inspector_links(&path, false).unwrap().len(), 1);
    assert_eq!(app.inspector_links(&path, true).unwrap().len(), 1);
    tap(&mut app, A::Links(true));
    assert_eq!(panel(&app).rows.len(), 1);
    tap(&mut app, A::Switch);
    tap(&mut app, A::Switch);
    assert_eq!(panel(&app).scope, Scope::Workspace);
    assert!(visible(&app, A::Track));
    tap(&mut app, A::Add);
    enter(&mut app, "First draft");
    assert_eq!(panel(&app).archives[0].note.as_deref(), Some("First draft"));
    tap(&mut app, A::Search);
    enter(&mut app, "FIRST");
    assert_eq!(panel(&app).archives.len(), 1);
    shoot(&mut app, "history-workspace");
    tap(&mut app, A::Search);
    enter(&mut app, "guide/notes");
    assert_eq!(panel(&app).archives.len(), 2);
    tap(&mut app, A::Row(0));
    assert_eq!(panel(&app).rows.len(), 1);
    tap(&mut app, A::Row(0));
    assert_eq!(text(&app), fs::read_to_string(&path).unwrap());
    assert!(app.editor.active().unwrap().readonly);
    tap(&mut app, A::OpenFile);
    assert_eq!(panel(&app).scope, Scope::File);
    assert_eq!(text(&app), expected);
    assert!(!fs::read_to_string(&path).unwrap().contains("Unsaved"));
}

#[test]
fn inspector_groups_saves_filters_and_compares_two_versions() {
    let (mut app, store, root) = setup("timeline-filter");
    let path = root.join("Guide/Notes.md");
    fs::write(&path, "# Notes\n").unwrap();
    refresh(&mut app, &store);
    for i in 1..=3 {
        let last = fs::read_to_string(&path).unwrap();
        let next = format!("# Draft {i}\n");
        fs::write(&path, &next).unwrap();
        store.saved(&path, Some(&last), &next).unwrap();
    }
    store
        .archive(Some("Working copy".to_owned()), None)
        .unwrap();
    open(&mut app, &path);
    assert!(!panel(&app).git);
    assert!(
        app.hits
            .right_sidebar
            .rect_of(&RightSidebarHit::History(A::Filter(Filter::Git)))
            .is_none()
    );
    let group = panel(&app)
        .rows
        .iter()
        .position(|r| matches!(r, Row::Group(_, 3)))
        .unwrap();
    shoot(&mut app, "history-timeline");
    tap(&mut app, A::Row(group));
    assert!(panel(&app).rows.len() >= 5);
    tap(&mut app, A::Filter(Filter::Archives));
    assert_eq!(panel(&app).rows.len(), 2);
    tap(&mut app, A::Filter(Filter::Saves));
    assert_eq!(panel(&app).rows.len(), 3);
    tap(&mut app, A::Row(2));
    tap(&mut app, A::Anchor);
    tap(&mut app, A::Row(1));
    tap(&mut app, A::Compare);
    let diff = app.editor.active().unwrap().diff.as_ref().unwrap();
    assert!(!diff.editing && !diff.is_unified());
    assert_eq!(diff.old.text.to_string(), "# Draft 1\n");
    assert_eq!(diff.new.text.to_string(), "# Draft 2\n");
    assert_eq!(app.editor.documents.len(), 2);
    shoot(&mut app, "history-pair");
    tap(&mut app, A::Current);
    assert_eq!(text(&app), "# Draft 3\n");
    assert!(panel(&app).selected.is_none());
    assert!(panel(&app).anchor.is_none());
    assert!(!visible(&app, A::Restore));
    app.press_history(A::Restore);
    paint(&mut app);
    assert_eq!(text(&app), "# Draft 3\n");
}

#[test]
fn inspector_sync_and_exit_do_not_create_archives() {
    let (mut app, store, root) = setup("timeline-idle");
    let path = root.join("Guide/Notes.md");
    fs::write(&path, "Draft\n").unwrap();
    refresh(&mut app, &store);
    app.open_path(&path);
    draft(&mut app);
    app.sync_history_panel();
    draft(&mut app);
    app.sync_history_panel();
    app.finish_history_session();
    assert_eq!(store.archives("").unwrap().len(), 1);
    let rev = store.revisions(&path).unwrap();
    assert_eq!(rev.len(), 1);
    assert_eq!(rev[0].kind, RevisionKind::Initial);
}

fn visible(app: &App, action: A) -> bool {
    app.hits
        .right_sidebar
        .rect_of(&RightSidebarHit::History(action))
        .is_some()
}

fn untracked(name: &str) -> (App, PathBuf, PathBuf) {
    let parent = plinth_config::files::canonicalize(sample_folder(name)).unwrap();
    let root = parent.join("Notes");
    fs::create_dir_all(&root).unwrap();
    let data = parent.join("history");
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.history.local_history_root = Some(data.clone());
    app.open_path(&root);
    (app, data, root)
}

#[test]
fn inspector_browsing_untracked_history_does_not_create_or_import_a_store() {
    let (mut app, data, root) = untracked("timeline-untracked");
    let path = root.join("Note.md");
    fs::write(&path, "Now\n").unwrap();
    fs::write(root.join("Other.md"), "Other\n").unwrap();
    open(&mut app, &path);
    assert!(panel(&app).error.is_none());
    assert!(panel(&app).entries.is_empty());
    assert!(!visible(&app, A::Add));
    tap(&mut app, A::Switch);
    assert!(visible(&app, A::Track));
    assert!(!visible(&app, A::Add));
    app.press_history(A::Add);
    assert!(app.overlays.form_dialog.is_none());
    assert!(panel(&app).error.is_none());
    assert!(!data.exists());

    let bucket = plinth_config::local_history::snapshot_dir(&data, &path);
    fs::create_dir_all(&bucket).unwrap();
    fs::write(bucket.join("100.snap"), "Earlier\n").unwrap();
    tap(&mut app, A::Switch);
    assert_eq!(panel(&app).entries.len(), 1);
    tap(&mut app, A::Row(0));
    assert_eq!(text(&app), "Earlier\n");
    tap(&mut app, A::Compare);
    assert!(app.editor.active().unwrap().diff.is_some());
    assert!(!data.join("workspaces").exists());
    assert_eq!(fs::read_dir(&bucket).unwrap().count(), 1);
    tap(&mut app, A::Restore);
    assert_eq!(text(&app), "Earlier\n");
    assert_eq!(fs::read_to_string(&path).unwrap(), "Now\n");
    assert!(!data.join("workspaces").exists());
    assert!(!data.join("objects").exists());
    assert!(
        fs::read_dir(&bucket)
            .unwrap()
            .flatten()
            .any(|e| fs::read_to_string(e.path()).unwrap() == "Now\n")
    );
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), "Now\n");
}

#[test]
fn inspector_requires_consent_to_start_tracking_and_keeps_history_after_stopping() {
    let (mut app, data, root) = untracked("timeline-consent");
    let path = root.join("Note.md");
    fs::write(&path, "An existing document\n").unwrap();
    open(&mut app, &path);
    tap(&mut app, A::Switch);
    tap(&mut app, A::Track);
    shoot(&mut app, "history-estimate");
    answer(&mut app, 1);
    assert!(!app.review_enabled_for(&root));
    assert!(!data.exists());

    tap(&mut app, A::Track);
    answer(&mut app, 0);
    assert!(app.review_enabled_for(&root));
    assert!(app.history.changes.snapshot.report.changes.is_empty());
    tap(&mut app, A::Add);
    enter(&mut app, "Kept");
    let count = panel(&app).archives.len();
    assert_eq!(panel(&app).archives[0].note.as_deref(), Some("Kept"));
    tap(&mut app, A::Track);
    answer(&mut app, 0);
    assert!(!app.review_enabled_for(&root));
    assert!(!visible(&app, A::Add));
    assert_eq!(panel(&app).archives.len(), count);
    tap(&mut app, A::Cleanup);
    shoot(&mut app, "history-cleanup");
    answer(&mut app, 1);
    assert!(visible(&app, A::Cleanup));
    tap(&mut app, A::Cleanup);
    answer(&mut app, 0);
    assert!(!visible(&app, A::Cleanup));
    assert_eq!(panel(&app).archives.len(), count);
    assert_eq!(fs::read_to_string(&path).unwrap(), "An existing document\n");
    tap(&mut app, A::Switch);
    tap(&mut app, A::Row(0));
    assert_eq!(text(&app), "An existing document\n");
}

#[test]
fn inspector_refuses_a_replaced_snapshot_after_preview() {
    let (mut app, data, root) = untracked("timeline-snapshot-race");
    let path = root.join("Note.md");
    fs::write(&path, "Current\n").unwrap();
    let bucket = plinth_config::local_history::snapshot_dir(&data, &path);
    fs::create_dir_all(&bucket).unwrap();
    let old = bucket.join("100.snap");
    fs::write(&old, "One\n").unwrap();
    open(&mut app, &path);
    let original = app.editor.active().unwrap().id;
    tap(&mut app, A::Row(0));
    assert_eq!(text(&app), "One\n");

    // A tool replacing the contents can preserve length and modification time.
    let modified = fs::metadata(&old).unwrap().modified().unwrap();
    fs::write(&old, "Two\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    tap(&mut app, A::Restore);
    assert!(panel(&app).error.is_some());
    assert!(!app.editor.document(original).unwrap().is_dirty());
    assert_eq!(fs::read_dir(&bucket).unwrap().count(), 1);
    assert!(!data.join("workspaces").exists());
}

#[test]
fn inspector_stopped_workspace_can_preview_existing_versions_without_tracking() {
    let (mut app, data, root) = untracked("timeline-stopped");
    let path = root.join("Note.md");
    fs::write(&path, "Earlier\n").unwrap();
    let store = ReviewStore::open_at(&data, &root).unwrap();
    store.reconcile(None).unwrap();
    fs::write(&path, "Now\n").unwrap();
    open(&mut app, &path);
    assert_eq!(panel(&app).entries.len(), 1);
    tap(&mut app, A::Row(0));
    assert_eq!(text(&app), "Earlier\n");
    tap(&mut app, A::Current);
    tap(&mut app, A::Switch);
    assert_eq!(panel(&app).archives.len(), 1);
    assert!(!visible(&app, A::Add));
    assert!(visible(&app, A::Track));
    assert!(!app.review_enabled_for(&root));
}

#[test]
fn inspector_git_restores_only_editor_content() {
    let (mut app, data, root) = untracked("timeline-git");
    let path = root.join("Note.md");
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output.stderr);
        output.stdout
    };
    git(&["init", "-q"]);
    fs::write(&path, "First\n").unwrap();
    git(&["add", "Note.md"]);
    git(&[
        "-c",
        "user.name=Tester",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "First version",
    ]);
    // A staged edit must remain distinct from HEAD and the working copy.
    fs::write(&path, "Staged\n").unwrap();
    git(&["add", "Note.md"]);
    let head = git(&["rev-parse", "HEAD"]);
    let index = fs::read(root.join(".git/index")).unwrap();
    fs::write(&path, "Now\n").unwrap();
    open(&mut app, &path);
    assert!(panel(&app).git);
    assert_eq!(panel(&app).entries.len(), 1);
    assert!(!data.exists());
    shoot(&mut app, "history-git");
    tap(&mut app, A::Filter(Filter::Git));
    assert_eq!(panel(&app).rows.len(), 1);
    tap(&mut app, A::Row(0));
    let p = panel(&app);
    assert!(matches!(
        p.entries[p.selected.unwrap()].source,
        Source::Git(..)
    ));
    assert_eq!(text(&app), "First\n");
    tap(&mut app, A::Restore);
    assert_eq!(text(&app), "First\n");
    assert!(app.run_action(Action::Undo));
    assert_eq!(text(&app), "Now\n");
    assert_eq!(git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read_to_string(path).unwrap(), "Now\n");
}

#[test]
fn inspector_failed_protection_leaves_the_live_draft_untouched() {
    let (mut app, store, root) = setup("timeline-protection-failed");
    let path = root.join("Draft.md");
    fs::write(&path, "Original\n").unwrap();
    refresh(&mut app, &store);
    open(&mut app, &path);
    draft(&mut app);
    let original = text(&app);
    let id = app.editor.active().unwrap().id;
    tap(&mut app, A::Row(0));
    let data = app
        .history
        .local_history_root
        .as_ref()
        .unwrap()
        .join("workspaces");
    let manifests = fs::read_dir(&data)
        .unwrap()
        .flatten()
        .map(|e| e.path().join("milestones"))
        .find(|p| p.is_dir())
        .unwrap();
    fs::rename(&manifests, manifests.with_extension("saved")).unwrap();
    fs::write(&manifests, "block publication").unwrap();
    tap(&mut app, A::Restore);
    assert!(panel(&app).error.is_some());
    assert_eq!(
        app.editor
            .document(id)
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        original
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "Original\n");
}

#[test]
fn inspector_narrow_window_scroll_and_close_do_not_retarget_the_article() {
    let (mut app, store, root) = setup("timeline-narrow");
    let path = root.join("Guide/Notes.md");
    fs::write(&path, "# First\n").unwrap();
    refresh(&mut app, &store);
    for i in 0..14 {
        store.archive(Some(format!("Chapter {i}")), None).unwrap();
    }
    app.frame.renderer =
        Some(Renderer::offscreen(420., 620., SCALE, app.palette.frame_bg, None, None).unwrap());
    app.apply_theme(ThemeChoice::Dark);
    open(&mut app, &path);
    let p = panel(&app);
    assert!(p.overlay);
    let area = p.area;
    app.on_mouse_move(area.x + 90., area.bottom() - 65.);
    app.on_wheel(winit::event::MouseScrollDelta::LineDelta(0., -5.));
    paint(&mut app);
    assert!(panel(&app).scroll > 0.);
    assert!(
        app.hits
            .right_sidebar
            .entries()
            .filter(|(_, h)| matches!(h, RightSidebarHit::History(A::Row(_))))
            .all(|(r, _)| r.bottom() <= area.bottom())
    );
    shoot(&mut app, "history-narrow");
    let btn = app.layout.right_sidebar_button;
    press(&mut app, btn);
    assert!(!panel(&app).open);
    assert_eq!(
        app.editor.active().unwrap().path.as_deref(),
        Some(path.as_path())
    );
}

#[test]
fn inspector_concurrent_external_change_cannot_be_restored_over() {
    let (mut app, store, root) = setup("timeline-race");
    let path = root.join("Note.md");
    fs::write(&path, "Earlier\n").unwrap();
    refresh(&mut app, &store);
    open(&mut app, &path);
    draft(&mut app);
    let original = text(&app);
    let id = app.editor.active().unwrap().id;
    tap(&mut app, A::Row(0));
    fs::write(&path, "Changed\n").unwrap();
    tap(&mut app, A::Restore);
    assert!(panel(&app).error.is_some());
    assert_eq!(
        app.editor
            .document(id)
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        original
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "Changed\n");
}

#[test]
fn inspector_closing_an_external_note_neither_records_nor_accepts_it() {
    let (mut app, store, root) = setup("timeline-close");
    let path = root.join("Draft.md");
    fs::write(&path, "First\n").unwrap();
    refresh(&mut app, &store);
    fs::write(&path, "External\n").unwrap();
    refresh(&mut app, &store);
    let versions = store.revisions(&path).unwrap();
    let bucket =
        plinth_config::local_history::snapshot_dir(&app.local_history_root().unwrap(), &path);
    for _ in 0..2 {
        app.open_path(&path);
        app.close_tab(app.editor.active.unwrap());
        app.wait_for_saves();
    }
    assert_eq!(store.revisions(&path).unwrap(), versions);
    assert!(!bucket.exists());
    assert_eq!(store.reconcile(None).unwrap().changes.len(), 1);
}

#[test]
fn inspector_preview_keeps_its_source_when_visiting_another_tab() {
    let (mut app, store, root) = setup("timeline-binding");
    let path = root.join("First.md");
    let other = root.join("Other.md");
    fs::write(&path, "Original\n").unwrap();
    fs::write(&other, "Other\n").unwrap();
    refresh(&mut app, &store);
    fs::write(&path, "Revised\n").unwrap();
    refresh(&mut app, &store);
    open(&mut app, &path);
    tap(&mut app, A::Row(0));
    let preview = app.editor.active().unwrap().id;
    // In writing mode a normal open deliberately replaces the current tab.
    // Open a second tab explicitly so the two can be revisited.
    assert!(app.open_file_with(
        &other,
        crate::app::workspace::OpenTabOptions::force_new_tab(true),
    ));
    app.sync_history_panel();
    paint(&mut app);
    assert_eq!(panel(&app).file(), Some(other.as_path()));
    let second = app.editor.active().unwrap().id;
    app.activate_tab(app.editor.index_of(preview).unwrap());
    app.sync_history_panel();
    paint(&mut app);
    assert_eq!(panel(&app).file(), Some(path.as_path()));
    tap(&mut app, A::Row(0));
    tap(&mut app, A::Restore);
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&path));
    assert_eq!(text(&app), "Original\n");
    assert!(!app.editor.document(second).unwrap().is_dirty());
}

#[test]
fn inspector_archive_excludes_unsaved_streamed_text() {
    let (mut app, store, root) = setup("timeline-streamed");
    let path = root.join("Draft.md");
    let line = "0123456789abcdef\n";
    let body = line.repeat(plinth_editor::LARGE_FILE as usize / line.len() + 1);
    fs::write(&path, &body).unwrap();
    refresh(&mut app, &store);
    app.open_path(&path);
    assert!(app.editor.active().unwrap().is_large());
    app.run_source_edit(Command::Paste("Draft\n".into()));
    app.add_archive(&root, "With changes".into());
    let rev = store.revisions(&path).unwrap();
    assert_eq!(rev[0].kind, RevisionKind::Archive);
    assert_eq!(store.text(&rev[0].hash).unwrap(), body);
    assert_eq!(fs::read_to_string(&path).unwrap(), body);
}

#[test]
fn inspector_archiving_an_inline_review_preserves_each_pending_change() {
    let initial = r#"# 雾中的灯塔

清晨五点，潮水刚退。我们沿着堤岸向东走，鞋底沾满湿漉漉的细沙。

## 沿岸记录

渡船在 **七点半** 靠岸。老船长把缆绳绕了两圈，朝灯塔的方向挥了挥手。

- 潮位降到一米，礁石露出了水面。
- 码头尽头的风向标指向西北。
- 岸边有一小群白鹭。

## 回程

下山时雾散了，远处的岛屿渐渐显出轮廓。

> 灯塔的光扫过海面，又落在我们身后。
"#;
    let edited = initial
        .replace("七点半", "八点整")
        .replace("岸边有一小群白鹭。", "三只白鹭从防波堤上掠过。")
        .replace(
            "下山时雾散了，远处的岛屿渐渐显出轮廓。",
            "走到半山腰，海雾才散。那座小岛就在眼前。",
        );
    let parent = plinth_config::files::canonicalize(sample_folder("timeline-inline")).unwrap();
    let root = parent.join("Notes");
    fs::create_dir_all(root.join("Guide")).unwrap();
    let path = root.join("灯塔手记.md");
    fs::write(&path, initial).unwrap();
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    let data = parent.join("history");
    app.history.local_history_root = Some(data.clone());
    app.open_path(&root);
    app.enable_review_for_test(&root);
    let store = ReviewStore::open_at(&data, &root).unwrap();
    refresh(&mut app, &store);
    fs::write(&path, &edited).unwrap();
    refresh(&mut app, &store);
    let pending = app.history.changes.snapshot.report.changes.clone();
    hit(&mut app, Review::Open(0));
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    inline::settle(&mut app);
    assert_eq!(app.history.changes.inline.cards.len(), 3);
    shoot(&mut app, "history-inline");
    open_history_tab(&mut app);
    tap(&mut app, A::Switch);
    tap(&mut app, A::Add);
    enter(&mut app, "海边采访 · 第二稿");
    tap(&mut app, A::Switch);
    inline::settle(&mut app);
    assert_eq!(
        panel(&app).entries[0].note.as_deref(),
        Some("海边采访 · 第二稿")
    );
    assert_eq!(app.history.changes.inline.cards.len(), 3);
    shoot(&mut app, "history-with-review");
    assert_eq!(store.reconcile(None).unwrap().changes, pending);
    assert_eq!(text(&app), edited);
    assert_eq!(fs::read_to_string(path).unwrap(), edited);
}

#[test]
fn temporary_copy_compares_a_draft_without_enrolling_the_folder() {
    let (mut app, data, root) = untracked("temporary-draft");
    let path = root.join("Note.md");
    fs::write(&path, "One\n").unwrap();
    open(&mut app, &path);
    draft(&mut app);
    paint(&mut app);
    let original = text(&app);
    tap(&mut app, A::Temporary);
    assert!(panel(&app).temporary());
    shoot(&mut app, "history-temporary");
    tap(&mut app, A::Refresh);
    assert!(panel(&app).temporary());
    tap(&mut app, A::Filter(Filter::Archives));
    assert!(panel(&app).rows.is_empty());
    tap(&mut app, A::Filter(Filter::All));
    draft(&mut app);
    paint(&mut app);
    let latest = text(&app);
    assert_ne!(original, latest);
    tap(&mut app, A::Row(0));
    assert_eq!(text(&app), original);
    tap(&mut app, A::Compare);
    let diff = app.editor.active().unwrap().diff.as_ref().unwrap();
    assert_eq!(diff.old.text.to_string(), original);
    assert_eq!(diff.new.text.to_string(), latest);
    let preview = app.editor.active().unwrap().id;
    tap(&mut app, A::Current);
    tap(&mut app, A::Temporary);
    assert!(app.editor.document(preview).is_none());
    assert!(panel(&app).entries.is_empty());
    assert!(!app.review_enabled_for(&root));
    assert_eq!(fs::read_to_string(&path).unwrap(), "One\n");
    assert!(!data.exists());
}

#[test]
fn temporary_copy_is_bound_to_one_tab_and_released_on_close() {
    let (mut app, data, root) = untracked("temporary-close");
    let first = root.join("One.md");
    let second = root.join("Two.md");
    fs::write(&first, "One\n").unwrap();
    fs::write(&second, "Two\n").unwrap();
    open(&mut app, &first);
    let id = app.editor.active().unwrap().id;
    tap(&mut app, A::Temporary);
    assert!(app.open_file_with(
        &second,
        crate::app::workspace::OpenTabOptions::force_new_tab(true)
    ));
    app.sync_history_panel();
    paint(&mut app);
    assert!(!panel(&app).temporary());
    app.activate_tab(app.editor.index_of(id).unwrap());
    paint(&mut app);
    assert!(panel(&app).temporary());
    tap(&mut app, A::Row(0));
    let preview = app.editor.active().unwrap().id;
    app.close_documents(&[id]);
    assert!(app.editor.document(preview).is_none());
    paint(&mut app);
    app.open_path(&first);
    paint(&mut app);
    assert!(panel(&app).entries.is_empty());
    assert!(!data.exists());
}

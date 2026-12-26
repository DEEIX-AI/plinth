//! Exercise real hit rectangles, filesystem guards and the editor undo stack.
use super::*;
use crate::app::review::{Action as Review, Snapshot};
use crate::keymap::Action;
use plinth_config::review::{ReviewStore, RevisionKind};
use std::fs;

mod inline;
mod inspector;

fn setup(name: &str) -> (App, ReviewStore, PathBuf) {
    let parent = plinth_config::files::canonicalize(sample_folder(name)).unwrap();
    let root = parent.join("Notes");
    fs::create_dir_all(root.join("Guide")).unwrap();
    let data = parent.join("history");
    let mut app = blank_app(false);
    app.panels.sidebar.legacy_chrome = false;
    app.history.local_history_root = Some(data.clone());
    app.open_path(&root);
    app.enable_review_for_test(&root);
    let store = ReviewStore::open_at(&data, &root).unwrap();
    (app, store, root)
}

fn refresh(app: &mut App, store: &ReviewStore) {
    app.install_review(Snapshot::scan(store, None).unwrap());
    paint(app);
}

fn hit(app: &mut App, action: Review) {
    let state = &app.history.changes;
    let c = state
        .buttons
        .iter()
        .chain(&state.sidebar)
        .find(|c| c.action == Some(action) && c.clip.h > 0.0)
        .unwrap_or_else(|| panic!("missing {action:?}"));
    let r = c.clip;
    assert_eq!(
        state.hit(r.x + r.w / 2.0, r.y + r.h / 2.0),
        Some(Some(action))
    );
    press(app, r);
}

fn answer(app: &mut App, button: usize) {
    let rect = app
        .overlays
        .alert
        .as_ref()
        .unwrap()
        .hits
        .rect_of(&crate::app::AlertPart::Button(button))
        .unwrap();
    press(app, rect);
}

#[test]
fn review_tree_compare_restore_and_undo_after_mixed_save() {
    let (mut app, store, root) = setup("review-mixed");
    let path = root.join("Guide/Design.md");
    fs::write(&path, "# Design\n\nBefore\n\nNotes\n").unwrap();
    refresh(&mut app, &store);
    assert_eq!(app.history.changes.panel.h, 0.0);
    let top = app.layout.tree.y;
    fs::write(&path, "# Design\n\nExternal\n\nNotes\n").unwrap();
    refresh(&mut app, &store);
    assert!(app.layout.tree.y > top);
    let counts = app.history.changes.sidebar[0].stats.unwrap();
    assert_eq!((counts.added, counts.deleted), (1, 1));
    let row = |app: &App, action| {
        app.history
            .changes
            .sidebar
            .iter()
            .find(|c| c.action == Some(action))
            .unwrap()
            .rect
    };
    let folder = row(&app, Review::Select(0));
    let restore = row(&app, Review::RestoreScope);
    hit(&mut app, Review::Select(0));
    let back = row(&app, Review::ScopeAll);
    assert_eq!(folder.y, row(&app, Review::Select(0)).y);
    assert_eq!(restore.y, row(&app, Review::RestoreScope).y);
    hit(&mut app, Review::ScopeAll);
    assert!(back.bottom() <= row(&app, Review::RestoreScope).y);
    assert!(back.bottom() <= row(&app, Review::KeepScope).y);
    assert_eq!(folder.y, row(&app, Review::Select(0)).y);
    hit(&mut app, Review::Collapse);
    assert_eq!(app.history.changes.sidebar.len(), 1);
    hit(&mut app, Review::Collapse);
    hit(&mut app, Review::Fold(0));
    assert!(
        !app.history
            .changes
            .sidebar
            .iter()
            .any(|c| c.action == Some(Review::Open(0)))
    );
    hit(&mut app, Review::Fold(0));
    hit(&mut app, Review::Open(0));
    assert_eq!(app.editor.active().unwrap().path.as_ref(), Some(&path));
    let doc = app.editor.active_mut().unwrap();
    doc.selection = plinth_core::Selection::point(doc.text().end_pos());
    app.run_source_edit(Command::Paste("Written here\n".into()));
    assert!(app.run_action(Action::Save));
    refresh(&mut app, &store);
    assert!(app.history.changes.bar.h > 0.0);
    assert!(
        app.history
            .changes
            .buttons
            .iter()
            .all(|c| c.action != Some(Review::Head))
    );
    shoot(&mut app, "review-article");
    hit(&mut app, Review::Compare);
    let view = app.editor.active().unwrap().diff.as_ref().unwrap();
    assert!(!view.is_unified() && !view.editing);
    assert_eq!(
        view.old.text.to_string(),
        "# Design\n\nBefore\n\nNotes\nWritten here\n"
    );
    assert_eq!(
        view.new.text.to_string(),
        "# Design\n\nExternal\n\nNotes\nWritten here\n"
    );
    shoot(&mut app, "review-compare");
    hit(&mut app, Review::Article);
    hit(&mut app, Review::Compare);
    hit(&mut app, Review::Restore);
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "# Design\n\nBefore\n\nNotes\nWritten here\n"
    );
    assert!(
        store
            .revisions(&path)
            .unwrap()
            .iter()
            .any(|r| r.kind == RevisionKind::BeforeRestore
                && store.text(&r.hash).unwrap().contains("External"))
    );
    assert_eq!(app.history.changes.panel.h, 0.0);
    assert_eq!(app.history.changes.bar.h, 0.0);
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "# Design\n\nExternal\n\nNotes\nWritten here\n"
    );
}

#[test]
fn review_git_switch_is_readonly_and_returns_to_external() {
    let (mut app, store, root) = setup("review-git");
    let path = root.join("Draft.md");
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
    fs::write(&path, "Published\n").unwrap();
    git(&["add", "Draft.md"]);
    git(&[
        "-c",
        "user.name=Tester",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "fixture",
    ]);
    let head = git(&["rev-parse", "HEAD"]);
    let index = fs::read(root.join(".git/index")).unwrap();
    fs::write(&path, "My edits\n").unwrap();
    refresh(&mut app, &store);
    fs::write(&path, "Outside\n").unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    inline::settle(&mut app);
    assert!(app.visible_hunk().is_some());
    shoot(&mut app, "inline-git");
    hit(&mut app, Review::Head);
    assert!(app.visible_hunk().is_none());
    assert!(app.history.changes.inline.hits.is_empty());
    let doc = app.editor.active().unwrap();
    let preview = doc.id;
    assert_eq!(
        doc.diff.as_ref().unwrap().old.text.to_string(),
        "Published\n"
    );
    for action in [
        Review::KeepHunk,
        Review::RestoreHunk,
        Review::Keep,
        Review::Restore,
        Review::KeepScope,
        Review::RestoreScope,
        Review::Reset,
    ] {
        assert!(app.review_ticket(action).is_none());
    }
    shoot(&mut app, "review-git-head");
    hit(&mut app, Review::External);
    let doc = app.editor.active().unwrap();
    assert_eq!(doc.id, preview);
    assert_eq!(
        doc.diff.as_ref().unwrap().old.text.to_string(),
        "My edits\n"
    );
    hit(&mut app, Review::Keep);
    assert_eq!(app.history.changes.panel.h, 0.0);
    assert_eq!(fs::read_to_string(&path).unwrap(), "Outside\n");
    assert_eq!(git(&["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);

    // Another program commits the unchanged working tree while the comparison
    // is open. Invalidate the old commit without suggesting a branch reset.
    fs::write(&path, "Latest\n").unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    hit(&mut app, Review::Head);
    let preview = app.editor.active().unwrap().id;
    git(&[
        "-c",
        "user.name=Tester",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qam",
        "same branch",
    ]);
    refresh(&mut app, &store);
    assert!(app.editor.document(preview).is_none());
    assert!(!app.history.changes.snapshot.report.head_changed);
    assert_eq!(app.history.changes.snapshot.report.changes.len(), 1);
}

#[test]
fn review_offline_tree_scopes_rename_delete_and_trash() {
    let (mut app, store, root) = setup("review-tree");
    let old = root.join("Guide/Old.md");
    let new = root.join("Guide/New.md");
    let deleted = root.join("Guide/Draft.md");
    let added = root.join("Extra.md");
    fs::write(&old, "Moved").unwrap();
    fs::write(&deleted, "Gone").unwrap();
    refresh(&mut app, &store);
    fs::rename(&old, &new).unwrap();
    fs::remove_file(&deleted).unwrap();
    fs::write(&added, "New").unwrap();
    refresh(&mut app, &store);
    assert_eq!(app.history.changes.snapshot.report.changes.len(), 3);
    assert!(
        app.history
            .changes
            .sidebar
            .iter()
            .any(|c| c.label.contains("← Guide/Old.md"))
    );
    hit(&mut app, Review::Select(0));
    shoot(&mut app, "review-tree");
    let scope = app.review_ticket(Review::RestoreScope).unwrap();
    fs::write(&old, "Occupied").unwrap();
    app.execute_decision(&scope);
    assert_eq!(fs::read_to_string(&old).unwrap(), "Occupied");
    assert!(!deleted.exists());
    fs::remove_file(&old).unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(1));
    assert!(
        app.editor
            .active()
            .unwrap()
            .diff
            .as_ref()
            .unwrap()
            .new
            .missing
    );
    hit(&mut app, Review::Restore);
    assert_eq!(fs::read_to_string(&deleted).unwrap(), "Gone");
    hit(&mut app, Review::Open(1));
    hit(&mut app, Review::Restore);
    assert!(old.exists() && !new.exists());
    assert!(added.exists());
    app.trash = |file| fs::rename(file, file.parent().unwrap().parent().unwrap().join("Trash"));
    hit(&mut app, Review::Open(0));
    hit(&mut app, Review::Restore);
    shoot(&mut app, "review-trash-confirm");
    answer(&mut app, 1);
    assert!(added.exists());
    hit(&mut app, Review::Restore);
    answer(&mut app, 0);
    assert!(!added.exists());
    assert_eq!(
        fs::read_to_string(root.parent().unwrap().join("Trash")).unwrap(),
        "New"
    );
    assert_eq!(app.history.changes.panel.h, 0.0);
}

#[test]
fn review_batch_rechecks_whole_scope_and_protects_dirty_buffers() {
    let (mut app, store, root) = setup("review-scope");
    let one = root.join("Guide/A.md");
    let two = root.join("Guide/B.md");
    let three = root.join("Other.md");
    for p in [&one, &two, &three] {
        fs::write(p, "old").unwrap();
    }
    refresh(&mut app, &store);
    for p in [&one, &two, &three] {
        fs::write(p, "newer").unwrap();
    }
    refresh(&mut app, &store);
    hit(&mut app, Review::Select(0));
    hit(&mut app, Review::RestoreScope);
    fs::write(&two, "later").unwrap();
    answer(&mut app, 0);
    assert_eq!(fs::read_to_string(&one).unwrap(), "newer");
    assert_eq!(fs::read_to_string(&two).unwrap(), "later");
    let ticket = app.review_ticket(Review::RestoreScope).unwrap();
    app.execute_decision(&ticket);
    assert_eq!(fs::read_to_string(&one).unwrap(), "old");
    assert_eq!(fs::read_to_string(&two).unwrap(), "old");
    assert!(app.review_ticket(Review::KeepScope).is_none());
    hit(&mut app, Review::ScopeAll);
    assert!(app.review_ticket(Review::KeepScope).is_some());
    assert_eq!(fs::read_to_string(&three).unwrap(), "newer");
    app.open_path(&one);
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "newer"
    );
    app.open_path(&three);
    app.run_source_edit(Command::Paste("draft".into()));
    app.press_review(Review::Restore);
    assert_eq!(fs::read_to_string(&three).unwrap(), "newer");
    assert!(app.editor.active().unwrap().is_dirty());
}

#[test]
fn review_branch_hint_requires_explicit_reset_and_batch_retains_new_arrivals() {
    let (mut app, store, root) = setup("review-reset");
    fs::create_dir_all(root.join(".git")).unwrap();
    let head = root.join(".git/HEAD");
    fs::write(&head, "ref: refs/heads/main\n").unwrap();
    refresh(&mut app, &store);
    fs::write(&head, "ref: refs/heads/next\n").unwrap();
    for i in 0..105 {
        fs::write(root.join(format!("Guide/Draft-{i:03}.md")), "hello\n").unwrap();
    }
    refresh(&mut app, &store);
    assert!(app.history.changes.snapshot.report.bulk_change);
    assert!(app.history.changes.snapshot.report.head_changed);
    let r = app.history.changes.panel;
    assert!(
        app.history
            .changes
            .wheel((r.x + 6.0, r.bottom() - 3.0), -5000.0)
    );
    shoot(&mut app, "review-branch");
    assert!(
        app.history
            .changes
            .sidebar
            .iter()
            .any(|c| c.action == Some(Review::Open(104)))
    );
    hit(&mut app, Review::Reset);
    answer(&mut app, 1);
    assert_eq!(app.history.changes.snapshot.report.changes.len(), 105);
    hit(&mut app, Review::Reset);
    fs::write(root.join("Late.md"), "late").unwrap();
    answer(&mut app, 0);
    assert_eq!(app.history.changes.snapshot.report.changes.len(), 106);
    hit(&mut app, Review::Reset);
    answer(&mut app, 0);
    assert_eq!(app.history.changes.panel.h, 0.0);
    assert!(!app.history.changes.snapshot.report.head_changed);
    assert!(root.join("Late.md").exists());
}

#[test]
fn review_undo_uses_external_contents_even_before_document_reread() {
    let (mut app, store, root) = setup("review-reread");
    let file = root.join("Story.md");
    fs::write(&file, "Original").unwrap();
    refresh(&mut app, &store);
    app.open_path(&file);
    fs::write(&file, "External").unwrap();
    refresh(&mut app, &store);
    assert_eq!(app.history.changes.bar.h, 0.0);
    assert!(app.history.changes.inline.nav.is_none());
    hit(&mut app, Review::Open(0));
    hit(&mut app, Review::Restore);
    assert_eq!(fs::read_to_string(&file).unwrap(), "Original");
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "External"
    );
}

#[test]
fn review_worker_delivers_tree_and_keeps_exact_folder_only() {
    let (mut app, store, root) = setup("review-worker");
    let one = root.join("Guide/A.md");
    let other = root.join("Guidebook.md");
    fs::create_dir_all(root.join("Guide/More")).unwrap();
    let two = root.join("Guide/More/B.md");
    refresh(&mut app, &store);
    for path in [&one, &two, &other] {
        fs::write(path, "Fresh").unwrap();
    }
    // The event loop consumes exactly this worker result on ReviewReady.
    app.queue_review(root, None);
    let start = std::time::Instant::now();
    while app.history.review.lock().unwrap().report.is_none() {
        assert!(start.elapsed().as_secs() < 15, "review scan timed out");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.handle_event(crate::app::BackgroundJob::ReviewReady.into());
    paint(&mut app);
    assert_eq!(app.history.changes.snapshot.report.changes.len(), 3);
    hit(&mut app, Review::Select(0));
    hit(&mut app, Review::Fold(0));
    let stamp = fs::metadata(&one).unwrap().modified().unwrap();
    hit(&mut app, Review::KeepScope);
    assert_eq!(fs::metadata(&one).unwrap().modified().unwrap(), stamp);
    assert_eq!(app.history.changes.snapshot.report.changes.len(), 1);
    assert_eq!(
        app.history.changes.snapshot.report.changes[0].path,
        "Guidebook.md"
    );
    assert!(app.review_ticket(Review::KeepScope).is_none());
    hit(&mut app, Review::ScopeAll);
    hit(&mut app, Review::KeepScope);
    assert_eq!(app.history.changes.panel.h, 0.0);
    assert!(one.exists() && two.exists() && other.exists());
}

#[test]
fn review_case_only_rename_returns_to_the_recorded_spelling() {
    let (mut app, store, root) = setup("review-case");
    let path = root.join("Title.md");
    fs::write(&path, "Notes").unwrap();
    refresh(&mut app, &store);
    fs::rename(&path, root.join("title.md")).unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    hit(&mut app, Review::Restore);
    assert!(
        fs::read_dir(&root)
            .unwrap()
            .any(|f| f.unwrap().file_name() == "Title.md")
    );
    assert!(app.history.changes.snapshot.report.changes.is_empty());
}

#[test]
fn keeping_a_rename_leaves_the_external_paragraph_reviewable() {
    let (mut app, store, root) = setup("review-rename-content");
    let old = root.join("Before.md");
    let new = root.join("After.md");
    fs::write(&old, "# Draft\n\nOriginal\n").unwrap();
    refresh(&mut app, &store);
    fs::rename(&old, &new).unwrap();
    refresh(&mut app, &store);
    fs::write(&new, "# Draft\n\nExternal\n").unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    hit(&mut app, Review::Keep);
    let changes = &app.history.changes.snapshot.report.changes;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].kind, plinth_config::review::ChangeKind::Modified);
    assert_eq!(fs::read_to_string(&new).unwrap(), "# Draft\n\nExternal\n");
    hit(&mut app, Review::Restore);
    assert!(!old.exists());
    assert_eq!(fs::read_to_string(&new).unwrap(), "# Draft\n\nOriginal\n");
}

#[test]
fn restoring_an_external_addition_keeps_local_text_and_supports_undo() {
    let (mut app, store, root) = setup("review-protect-addition");
    refresh(&mut app, &store);
    let file = root.join("New.md");
    fs::write(&file, "External\n").unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    let doc = app.editor.active_mut().unwrap();
    doc.selection = plinth_core::Selection::point(doc.text().end_pos());
    app.run_source_edit(Command::Paste("My paragraph\n".into()));
    assert!(app.run_action(Action::Save));
    refresh(&mut app, &store);
    app.trash = |_| panic!("must never trash a mixed file");
    hit(&mut app, Review::Restore);
    assert_eq!(fs::read_to_string(&file).unwrap(), "My paragraph\n");
    assert!(app.run_action(Action::Undo));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        "External\nMy paragraph\n"
    );
}

#[test]
fn unresolved_authorship_blocks_restore_in_both_scopes() {
    let (mut app, store, root) = setup("review-protected");
    refresh(&mut app, &store);
    let file = root.join("Protected.md");
    fs::write(&file, "AI plus author text\n").unwrap();
    store
        .saved(&file, Some("AI text\n"), "AI plus author text\n")
        .unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    assert!(app.review_ticket(Review::Restore).is_none());
    assert!(app.review_ticket(Review::RestoreScope).is_none());
    assert!(app.review_ticket(Review::Keep).is_some());
    shoot(&mut app, "review-protected");
    hit(&mut app, Review::Compare);
    assert!(app.review_ticket(Review::Restore).is_none());
    assert!(app.editor.active().unwrap().diff.is_some());
}

#[test]
fn line_endings_only_offer_file_decisions_without_empty_hunk_navigation() {
    let (mut app, store, root) = setup("review-eol");
    let path = root.join("Draft.md");
    fs::write(&path, "first\r\nsecond\r\n").unwrap();
    refresh(&mut app, &store);
    fs::write(&path, "first\nsecond\n").unwrap();
    refresh(&mut app, &store);
    hit(&mut app, Review::Open(0));
    app.set_preview_mode(plinth_editor::PreviewMode::Preview);
    paint(&mut app);
    assert!(!app.history.changes.inline.ready());
    assert!(
        app.history
            .changes
            .buttons
            .iter()
            .all(|c| c.action != Some(Review::Compare))
    );
    hit(&mut app, Review::Restore);
    assert_eq!(fs::read_to_string(path).unwrap(), "first\r\nsecond\r\n");
}

#[test]
fn untracked_workspace_skips_cold_focus_and_watcher_review_jobs() {
    check_untracked_workspace(1_000);
}

#[test]
fn ten_thousand_notes_do_not_start_review_or_allocate_a_store() {
    check_untracked_workspace(10_000);
}

fn check_untracked_workspace(count: usize) {
    let temp = tempfile::tempdir().unwrap();
    let parent = plinth_config::files::canonicalize(temp.path()).unwrap();
    let root = parent.join("Notes");
    let data = parent.join("review-data");
    fs::create_dir_all(&root).unwrap();
    for i in 0..count {
        fs::write(root.join(format!("Note-{i}.md")), format!("Note {i}")).unwrap();
    }
    let mut app = blank_app(false);
    app.history.local_history_root = Some(data.clone());
    app.open_path(&root);
    assert!(!app.review_enabled_for(&root));
    app.queue_review(root.clone(), None);
    let changes = plinth_editor::Changes {
        paths: vec![root.join("Note-0.md")],
        rescan: true,
    };
    app.queue_review(root.clone(), Some(&changes));
    app.check_disk();
    app.finish_history_session();
    assert!(app.review_queue_empty());
    assert!(app.history.changes.snapshot.store.is_none());
    assert!(!data.exists());
}

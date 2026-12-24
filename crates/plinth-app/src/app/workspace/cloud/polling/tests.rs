use super::*;
use crate::app::snapshot::{blank_app, paint, sample_folder, shoot};
use crate::macos::ICloudFile;

fn notebook() -> App {
    // Path recognition only. No iCloud account, real cloud files, or network needed.
    let dir = sample_folder("icloud").join("Library/Mobile Documents/写作手记");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("旅行草稿.md"), "local").unwrap();
    std::fs::write(
        dir.join("周末计划.md"),
        "# 周末计划\n\n沿着河岸散步，在桥边的旧书店停一会儿。",
    )
    .unwrap();
    let mut app = blank_app(false);
    app.open_path(&dir);
    app.panels.sidebar.legacy_chrome = false;
    app.window.focused = true;
    app.layout.tree.h = 800.0;
    assert!(crate::system::is_icloud_folder(app.editor.root().unwrap()));
    app
}

fn deliver(app: &mut App, sample: Sample) {
    let (tx, rx) = mpsc::channel();
    app.panels.tree.cloud.probe.running = Some(rx);
    tx.send(sample).unwrap();
    app.poll_cloud_rows();
}

#[test]
fn cloud_idle_tree_does_not_schedule_periodic_metadata_reads() {
    let mut app = notebook();
    let now = Instant::now();
    assert_eq!(app.cloud_rows_tick(now), None);
    assert!(app.cloud_view_current());
    let first = app.panels.tree.cloud.probe.earliest;
    assert_eq!(app.cloud_rows_tick(now + RECHECK * 2), None);
    assert_eq!(app.panels.tree.cloud.probe.earliest, first);
    app.window.focused = false;
    assert_eq!(app.cloud_rows_tick(now + RECHECK * 3), None);
    assert!(!app.cloud_view_current());
    app.window.focused = true;
    app.cloud_rows_tick(now + RECHECK * 4);
    assert!(app.cloud_view_current());
}

#[test]
fn cloud_local_file_has_no_badge_during_upload_or_after_an_error() {
    let mut app = notebook();
    app.cloud_rows_tick(Instant::now());
    let path = app.editor.root().unwrap().join("旅行草稿.md");
    for upload_error in [false, true] {
        let sample = Sample::read(Some(std::slice::from_ref(&path)), None, |_| ICloudFile {
            online_only: false,
            upload_error,
        });
        deliver(&mut app, sample);
        assert_eq!(app.cloud_status(&path), None);
        assert_eq!(app.cloud_upload_issue(), None);
    }
    let due = app.panels.tree.cloud.probe.issue.as_ref().unwrap().check_at;
    assert_eq!(app.cloud_rows_tick(due - Duration::from_secs(1)), Some(due));
    app.cloud_rows_tick(due);
    assert!(app.panels.tree.cloud.probe.issue.is_none());
}

#[test]
fn cloud_placeholder_remains_openable_after_a_transfer_error() {
    let mut app = notebook();
    let now = Instant::now();
    app.cloud_rows_tick(now);
    let path = app.editor.root().unwrap().join("旅行草稿.md");
    assert!(app.visible_cloud_files().any(|p| p == &path));
    let sample = Sample::read(Some(std::slice::from_ref(&path)), None, |_| ICloudFile {
        online_only: true,
        upload_error: true,
    });
    deliver(&mut app, sample);
    assert_eq!(app.cloud_status(&path), Some(CloudStatus::OnlineOnly));
    let index = app.editor.open_tab(&path);
    assert_eq!(app.cloud_status(&path), Some(CloudStatus::OnlineOnly));
    let job = app.editor.begin_load(index).unwrap();
    let id = job.id();
    let ticket = app.disk.loads.tickets.issue(id);
    assert_eq!(app.cloud_status(&path), Some(CloudStatus::Downloading));
    app.disk
        .loads
        .results
        .0
        .send((id, ticket, job.run()))
        .unwrap();
    app.poll_loads();
    assert!(!app.cloud_view_current());
    app.cloud_rows_tick(now + MIN_INTERVAL);
    assert_eq!(app.cloud_status(&path), None);
    assert_eq!(app.editor.active().unwrap().text().rope().unwrap(), "local");
}

#[test]
fn cloud_warning_requires_the_same_error_after_the_grace_period() {
    let mut probe = Probe::default();
    let now = Instant::now();
    let a = PathBuf::from("a.md");
    let b = PathBuf::from("b.md");
    probe.observe_upload(Some(a.clone()), now);
    probe.observe_upload(Some(a), now + RECHECK / 2);
    assert_eq!(probe.warning(), None);
    probe.observe_upload(Some(b.clone()), now + RECHECK);
    assert_eq!(probe.warning(), None);
    probe.observe_upload(Some(b.clone()), now + RECHECK * 2);
    assert_eq!(probe.warning(), Some(b.as_path()));
    let check = Sample::read(None, probe.warning(), |path| {
        assert_eq!(path, b);
        ICloudFile::default()
    });
    assert!(check.placeholders.is_none());
    probe.observe_upload(check.upload_error, now + RECHECK * 3);
    assert_eq!(probe.warning(), None);
}

#[test]
fn cloud_late_reply_cannot_restore_an_invalidated_badge_or_warn_another_workspace() {
    let mut app = notebook();
    let now = Instant::now();
    app.cloud_rows_tick(now);
    let path = app.editor.root().unwrap().join("旅行草稿.md");
    let stale = || {
        Sample::read(Some(std::slice::from_ref(&path)), None, |_| ICloudFile {
            online_only: true,
            upload_error: true,
        })
    };
    app.panels
        .tree
        .cloud
        .invalidate(Some(&[PathBuf::from("unrelated")]));
    assert!(app.cloud_view_current());
    app.apply_changes(plinth_editor::Changes {
        paths: vec![path.clone()],
        rescan: false,
    });
    deliver(&mut app, stale());
    assert_eq!(app.cloud_status(&path), None);
    app.cloud_rows_tick(now + MIN_INTERVAL);
    app.panels.tree.scroll = 5000.0;
    deliver(&mut app, stale());
    assert_eq!(app.cloud_status(&path), None);
    app.panels.tree.scroll = 0.0;
    app.cloud_rows_tick(now + MIN_INTERVAL * 2);
    app.open_path(&sample_folder("another-book"));
    deliver(&mut app, stale());
    assert_eq!(app.cloud_status(&path), None);
    assert!(app.panels.tree.cloud.probe.issue.is_none());
}

#[test]
fn cloud_upload_warning_stays_in_the_workspace_header() {
    check_header(false);
}

#[test]
fn cloud_badges_follow_the_narrow_sidebar_sheet() {
    check_header(true);
}

fn check_header(narrow: bool) {
    let mut app = notebook();
    let root = app.editor.root().unwrap().to_owned();
    let local = root.join("周末计划.md");
    let online = root.join("旅行草稿.md");
    app.open_path(&local);
    if narrow {
        app.frame.renderer = Some(
            plinth_render::Renderer::offscreen(544.0, 360.0, 2.0, app.palette.frame_bg, None, None)
                .unwrap(),
        );
        app.sync_sidebar_for_width(1280.0, 544.0);
        app.relayout();
        assert!(!app.cloud_rows_active());
        app.show_files();
        app.panels.sidebar.motion = None;
        assert!(app.panels.sidebar.peek);
        assert!(app.cloud_rows_active());
    }
    paint(&mut app);
    let now = Instant::now();
    app.cloud_rows_tick(now);
    let paths = [local.clone(), online.clone()];
    let sample = Sample::read(Some(&paths), None, |path| ICloudFile {
        online_only: path == online,
        upload_error: path == local,
    });
    deliver(&mut app, sample);
    shoot(
        &mut app,
        if narrow {
            "icloud-narrow"
        } else {
            "icloud-notebook"
        },
    );
    assert_eq!(app.cloud_upload_issue(), None);
    assert_eq!(app.hits.cloud_badges.len(), 1);
    assert_eq!(
        app.hits.cloud_badges.entries().next().map(|(_, &s)| s),
        Some(CloudStatus::OnlineOnly)
    );
    app.panels
        .tree
        .cloud
        .probe
        .observe_upload(Some(local.clone()), now + RECHECK * 2);
    let button = app.panels.sidebar.navigation.folder_menu;
    app.on_mouse_move(button.x + 12.0, button.y + button.h * 0.5);
    app.overlays.tooltip.since = Some(now - Duration::from_secs(1));
    shoot(
        &mut app,
        if narrow {
            "icloud-narrow-warning"
        } else {
            "icloud-upload-warning"
        },
    );
    assert_eq!(app.cloud_upload_issue(), Some(local.as_path()));
    assert_eq!(app.hits.cloud_badges.len(), 1);
    let tooltip = app.overlays.tooltip.last.borrow();
    assert!(
        tooltip
            .as_ref()
            .is_some_and(|(_, label, _)| label.contains("周末计划.md"))
    );
}

#[test]
fn cloud_failed_open_keeps_the_editor_retry_action() {
    use crate::app::PlaceholderAction::Retry;
    let mut app = notebook();
    let path = app.editor.root().unwrap().join("旅行草稿.md");
    app.cloud_rows_tick(Instant::now());
    app.panels.tree.cloud.placeholders.insert(path.clone());
    app.editor.open_tab(&path);
    // Simulate losing access between selecting the row and reading the file.
    std::fs::rename(&path, path.with_extension("offline")).unwrap();
    app.load_active_in_background();
    paint(&mut app);
    assert!(
        app.hits
            .placeholder
            .entries()
            .any(|(_, action)| matches!(action, Retry))
    );
    assert_eq!(app.cloud_upload_issue(), None);
    std::fs::rename(path.with_extension("offline"), &path).unwrap();
    app.run_placeholder_action(Retry);
    assert_eq!(app.editor.active().unwrap().text().rope().unwrap(), "local");
    paint(&mut app);
    assert!(app.hits.placeholder.is_empty());
}

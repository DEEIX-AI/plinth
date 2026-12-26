use super::*;
use std::fs;

fn workspace() -> (tempfile::TempDir, WorkspaceLayout) {
    let dir = tempfile::tempdir().unwrap();
    let layout = WorkspaceLayout::new(dir.path());
    fs::create_dir_all(layout.history_events_dir()).unwrap();
    (dir, layout)
}

fn edit(ts: usize, path: &str, hash: &str) -> String {
    format!(
        r#"{{"v":1,"id":"{ts}","ts":{ts},"at":"date","device":"d","file":"{path}","op":"edit","afterBlob":"{hash}"}}"#
    )
}

fn store(layout: &WorkspaceLayout, text: &str) -> String {
    let hash = sha256_hex(text.as_bytes());
    let path = blob_path(layout, &hash);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    hash
}

#[test]
fn legacy_history_limits_never_trace_a_partial_rename_chain() {
    let (_root, layout) = workspace();
    let hash = store(&layout, "previous file");
    let first = layout.history_events_dir().join("a.jsonl");
    let second = layout.history_events_dir().join("b.jsonl");
    let event = edit(1, "note.md", &hash);
    fs::write(&first, &event).unwrap();
    let rename = r#"{"v":1,"id":"2","ts":2,"at":"date","device":"d","file":"other.md","op":"rename","fromFile":"note.md"}"#;
    for body in [
        format!("{}{rename}", "\n".repeat(MAX_EVENT_LINES)),
        format!("{}{rename}", " ".repeat(MAX_EVENT_LINE_BYTES)),
    ] {
        fs::write(&second, &body).unwrap();
        assert!(WorkspaceHistory::file_events(&layout, "note.md").is_empty());
        assert!(
            WorkspaceHistory::visit_file_versions(&layout, "note.md", |_, _| panic!()).is_err()
        );
        assert_eq!(fs::read_to_string(&second).unwrap(), body);
    }
    fs::write(&second, rename).unwrap();
    let mut previous = Vec::new();
    WorkspaceHistory::visit_file_versions(&layout, "other.md", |_, text| {
        previous.push(text.to_owned())
    })
    .unwrap();
    assert_eq!(previous, ["previous file"]);
    assert!(WorkspaceHistory::file_events(&layout, "note.md").is_empty());
    assert_eq!(fs::read_to_string(first).unwrap(), event);
}

#[test]
fn legacy_history_counts_total_log_bytes_and_directory_entries() {
    let (_root, layout) = workspace();
    let dir = layout.history_events_dir();
    let first = dir.join("a.jsonl");
    fs::write(&first, edit(1, "note.md", "abc")).unwrap();
    let second = dir.join("b.jsonl");
    let blank_line = format!("{}\n", " ".repeat(1023));
    fs::write(&second, blank_line.repeat(MAX_LOG_BYTES as usize / 1024)).unwrap();
    assert!(WorkspaceHistory::load_events(&layout).is_empty());
    fs::write(&second, "").unwrap();
    assert_eq!(WorkspaceHistory::load_events(&layout).len(), 1);
    for i in 0..MAX_LOG_ENTRIES {
        fs::write(dir.join(format!("{i}.jsonl")), "").unwrap();
    }
    assert!(WorkspaceHistory::load_events(&layout).is_empty());
}

#[test]
fn legacy_history_limits_previews_and_reuses_verified_content() {
    let (_root, layout) = workspace();
    let log = layout.history_events_dir().join("device.jsonl");
    let text = "x".repeat(MAX_HISTORY_BLOB_BYTES);
    let hash = store(&layout, &text);
    let rows = (0..=MAX_PREVIEWS)
        .map(|i| edit(i, "old.md", &hash))
        .collect::<Vec<_>>();
    fs::write(&log, rows.join("\n")).unwrap();
    let mut shown = Vec::new();
    let result = WorkspaceHistory::visit_file_versions(&layout, "old.md", |ev, body| {
        assert_eq!(body, text);
        shown.push(ev.ts);
    });
    assert!(result.is_err());
    assert_eq!(shown.len(), MAX_PREVIEWS);
    assert_eq!(shown[0], MAX_PREVIEWS as u64);
    let mut rows = Vec::new();
    let allowed = MAX_PREVIEW_BYTES as usize / MAX_HISTORY_BLOB_BYTES;
    for i in 0..=allowed {
        let hash = store(&layout, &format!("{i}{}", &text[1..]));
        rows.push(edit(i, "old.md", &hash));
    }
    fs::write(&log, rows.join("\n")).unwrap();
    shown.clear();
    let result =
        WorkspaceHistory::visit_file_versions(&layout, "old.md", |ev, _| shown.push(ev.ts));
    assert!(result.is_err());
    assert_eq!(shown.len(), allowed);
}

#[cfg(unix)]
#[test]
fn legacy_history_rejects_linked_logs_and_objects() {
    use std::os::unix::fs::symlink;
    let (root, layout) = workspace();
    let hash = store(&layout, "text");
    let blob = blob_path(&layout, &hash);
    let target = root.path().join("unrelated");
    fs::rename(&blob, &target).unwrap();
    fs::hard_link(&target, &blob).unwrap();
    assert!(WorkspaceHistory::read_blob(&layout, &hash).is_none());
    fs::remove_file(&blob).unwrap();
    symlink(&target, &blob).unwrap();
    assert!(WorkspaceHistory::read_blob(&layout, &hash).is_none());
    fs::write(&target, edit(1, "note.md", &hash)).unwrap();
    symlink(&target, layout.history_events_dir().join("log.jsonl")).unwrap();
    assert!(WorkspaceHistory::visit_file_versions(&layout, "note.md", |_, _| panic!()).is_err());
}

#[test]
fn legacy_history_warning_preserves_direct_versions_without_crossing_uncertain_renames() {
    let (_root, layout) = workspace();
    let hash = store(&layout, "content");
    let log = layout.history_events_dir().join("device.jsonl");
    let old = edit(1, "old.md", &hash);
    let rename = r#"{"v":1,"id":"2","ts":2,"at":"date","device":"d","file":"note.md","op":"rename","fromFile":"old.md"}"#;
    let current = edit(3, "note.md", &hash);
    for body in [
        format!("{current}\ninvalid\n"),
        format!("{old}\n{rename}\n{current}\ninvalid\n"),
    ] {
        fs::write(&log, &body).unwrap();
        let mut shown = Vec::new();
        let result =
            WorkspaceHistory::visit_file_versions(&layout, "note.md", |e, _| shown.push(e.ts));
        assert!(result.is_err());
        assert_eq!(shown, [3]);
        assert_eq!(fs::read_to_string(&log).unwrap(), body);
    }
}

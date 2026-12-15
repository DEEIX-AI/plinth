//! `.plinth/history/` 轻量历史与作者审计测试。

use std::path::PathBuf;

use super::*;

fn temp_ws(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-hist-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn sha256_matches_standard_vector() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn record_blame_and_batch_revert_with_3way_merge() {
    let dir = temp_ws("blame-revert");
    let layout = WorkspaceLayout::new(&dir);

    let v0 = "line 1\nline 2\nline 3\n";
    let v1 = "line 1\nAI wrote line 2\nline 3\n";
    let v2 = "line 1\nAI wrote line 2\nline 3\nHuman added line 4\n";

    // 1. Human creates initial version
    std::fs::write(dir.join("note.md"), v0).unwrap();
    WorkspaceHistory::record_edit(&layout, "note.md", None, Some(v0), HistoryMeta::human())
        .unwrap();

    // Small sleep to guarantee distinct ts ordering
    std::thread::sleep(std::time::Duration::from_millis(2));

    // 2. Claude edits line 2 in batch b-1
    std::fs::write(dir.join("note.md"), v1).unwrap();
    let ai_meta = HistoryMeta {
        author: HistoryAuthorKind::Ai,
        agent: Some("claude-code".into()),
        model: Some("claude-sonnet-4-5".into()),
        vendor: Some("anthropic".into()),
        batch_id: Some("b-1".into()),
        op: None,
    };
    WorkspaceHistory::record_edit(&layout, "note.md", Some(v0), Some(v1), ai_meta).unwrap();

    std::thread::sleep(std::time::Duration::from_millis(2));

    // 3. Human appends line 4 afterwards
    std::fs::write(dir.join("note.md"), v2).unwrap();
    WorkspaceHistory::record_edit(&layout, "note.md", Some(v1), Some(v2), HistoryMeta::human())
        .unwrap();

    // Check blame attributes line 2 to Claude and line 4 to Human
    let blame = WorkspaceHistory::blame_lines(&layout, "note.md", v2);
    assert_eq!(blame[0].author, HistoryAuthorKind::Human);
    assert_eq!(blame[1].author, HistoryAuthorKind::Ai);
    assert_eq!(blame[1].agent.as_deref(), Some("claude-code"));
    assert_eq!(blame[1].model.as_deref(), Some("claude-sonnet-4-5"));
    assert_eq!(blame[3].author, HistoryAuthorKind::Human);

    // Check batch revert of b-1 preserves human's line 4 via 3-way merge
    let plan =
        WorkspaceHistory::plan_revert(&layout, &RevertTarget::Batch("b-1".into()), &[]).unwrap();
    assert_eq!(plan.files.len(), 1);
    assert!(!plan.files[0].skipped_conflict);
    assert_eq!(
        plan.files[0].next_text.as_deref(),
        Some("line 1\nline 2\nline 3\nHuman added line 4\n")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

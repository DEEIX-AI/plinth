//! [`AttributionDocument`] sidecar 读写与外部修改重映射测试。

use std::path::PathBuf;

use super::*;

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("plinth-attr-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn sidecar_round_trips_and_clears_when_empty() {
    let dir = temp_dir("roundtrip");
    let layout = WorkspaceLayout::new(&dir);
    let content = "# 笔记\n\n这是由 AI 协助整理的要点。\n";
    let start = "# 笔记\n\n".chars().count();
    let end = content.chars().count();

    let mut map = AttributionMap::default();
    map.mark_range(
        start..end,
        Contributor {
            kind: ContributorKind::Ai,
            agent: Some("claude-code".into()),
            model: Some("claude-sonnet-4-5".into()),
            vendor: None,
        },
        Some("conv-1".into()),
        Some("2026-12-02T14:40:00Z".into()),
        Some(content),
    );

    AttributionDocument::save_for_file(&layout, "notes/note.md", content, &map).unwrap();
    assert!(layout.gitignore_path().is_file());
    assert!(layout.attribution_path("notes/note.md").unwrap().is_file());
    assert!(layout.baseline_path("notes/note.md").unwrap().is_file());

    let loaded = AttributionDocument::load_for_file(&layout, "notes/note.md", content)
        .expect("应成功读取 sidecar");
    assert_eq!(loaded.version, WORKSPACE_SPEC_VERSION);
    assert_eq!(loaded.file, "notes/note.md");
    assert_eq!(loaded.map.spans().len(), 1);
    assert_eq!(
        loaded.map.spans()[0].contributor.vendor.as_deref(),
        Some("anthropic")
    );

    // 清空后保存应清理 sidecar 与 baseline。
    AttributionDocument::save_for_file(
        &layout,
        "notes/note.md",
        content,
        &AttributionMap::default(),
    )
    .unwrap();
    assert!(!layout.attribution_path("notes/note.md").unwrap().exists());
    assert!(!layout.baseline_path("notes/note.md").unwrap().exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn load_for_file_remaps_via_baseline_and_falls_back_to_quotes() {
    let dir = temp_dir("remap");
    let layout = WorkspaceLayout::new(&dir);
    let old_text = "# 标题\n\n人类开头。\n\nAI 结论段落。\n";
    let start = "# 标题\n\n人类开头。\n\n".chars().count();
    let end = start + "AI 结论段落。".chars().count();

    let mut map = AttributionMap::default();
    map.mark_range(
        start..end,
        Contributor {
            kind: ContributorKind::Ai,
            agent: Some("codex".into()),
            model: Some("gpt-5".into()),
            vendor: None,
        },
        None,
        None,
        Some(old_text),
    );
    AttributionDocument::save_for_file(&layout, "doc.md", old_text, &map).unwrap();

    // 1. 外部在前面插入一段后，通过 baseline 精确重映射。
    let edited = "# 标题\n\n新增导语。\n\n人类开头。\n\nAI 结论段落。\n";
    let via_baseline = AttributionDocument::load_for_file(&layout, "doc.md", edited).unwrap();
    assert_eq!(via_baseline.map.spans().len(), 1);
    let s = &via_baseline.map.spans()[0];
    let matched: String = edited.chars().skip(s.start).take(s.end - s.start).collect();
    assert_eq!(matched, "AI 结论段落。");

    // 2. 删除本机 baseline 缓存后，仍能通过 TextQuote 锚点定位。
    std::fs::remove_file(layout.baseline_path("doc.md").unwrap()).unwrap();
    let via_quote = AttributionDocument::load_for_file(&layout, "doc.md", edited).unwrap();
    assert_eq!(via_quote.map.spans().len(), 1);
    let q = &via_quote.map.spans()[0];
    let matched_q: String = edited.chars().skip(q.start).take(q.end - q.start).collect();
    assert_eq!(matched_q, "AI 结论段落。");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn load_for_file_ignores_oversized_or_corrupt_sidecars() {
    let dir = temp_dir("limits");
    let layout = WorkspaceLayout::new(&dir);
    layout.ensure_initialized().unwrap();
    let sidecar = layout.attribution_path("bad.md").unwrap();
    std::fs::create_dir_all(sidecar.parent().unwrap()).unwrap();

    std::fs::write(&sidecar, "{not-valid-json").unwrap();
    assert!(AttributionDocument::load_for_file(&layout, "bad.md", "hello").is_none());

    let huge = vec![b' '; MAX_SIDECAR_BYTES + 1];
    std::fs::write(&sidecar, huge).unwrap();
    assert!(AttributionDocument::load_for_file(&layout, "bad.md", "hello").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn relocate_path_migrates_single_file_and_folder_sidecars() {
    let dir = temp_dir("attr-relocate");
    let layout = WorkspaceLayout::new(&dir);

    let single = AttributionMap::new(vec![AttributionSpan {
        start: 0,
        end: 2,
        contributor: Contributor::new(ContributorKind::Ai),
        quote: None,
        conversation_id: None,
        updated_at: None,
    }]);
    AttributionDocument::save_for_file(&layout, "note.md", "ab", &single).unwrap();
    AttributionDocument::save_for_file(&layout, "docs/sub.md", "ab", &single).unwrap();

    assert_eq!(
        AttributionDocument::relocate_path(&layout, "note.md", "Note.md").unwrap(),
        1
    );
    assert!(AttributionDocument::load_for_file(&layout, "note.md", "ab").is_none());
    let moved_single = AttributionDocument::load_for_file(&layout, "Note.md", "ab").unwrap();
    assert_eq!(moved_single.file, "Note.md");
    assert!(AttributionDocument::load_baseline(&layout, "Note.md").is_some());
    assert!(AttributionDocument::load_baseline(&layout, "note.md").is_none());

    assert_eq!(
        AttributionDocument::relocate_path(&layout, "docs", "archive/docs").unwrap(),
        1
    );
    assert!(AttributionDocument::load_for_file(&layout, "docs/sub.md", "ab").is_none());
    let moved_sub =
        AttributionDocument::load_for_file(&layout, "archive/docs/sub.md", "ab").unwrap();
    assert_eq!(moved_sub.file, "archive/docs/sub.md");

    let _ = std::fs::remove_dir_all(&dir);
}

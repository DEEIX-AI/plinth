//! Run each workload in a separate Release test process to measure peak RSS.
use super::*;
use crate::app::workspace::note_search::index_notes;
use std::fs;

fn corpus(count: usize, bytes: usize) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let filler = "hello Apple mango tomato sample. ".repeat(bytes / 32 + 1);
    for i in 0..count {
        let folder = dir.path().join(format!("d{:03}", i / 100));
        if i % 100 == 0 {
            fs::create_dir(&folder).unwrap();
        }
        let mut text = format!(
            "---\naliases: [旧版记录 {i}, 项目草稿 {i}]\n---\n# 标题 {i}\n\n今天的笔记 {i}。\n\n"
        );
        text.push_str(&filler[..bytes - text.len() - 7]);
        text.push_str(if i % 127 == 0 { "needle\n" } else { "append\n" });
        fs::write(folder.join(format!("note-{i:05}.md")), text).unwrap();
    }
    dir
}

#[test]
#[ignore = "creates 50,000 synthetic notes, run separately for build peak RSS"]
fn index_50k() {
    let dir = corpus(50_000, 1536);
    let files = FileIndex::collect_now(dir.path());
    let started = Instant::now();
    let notes = index_notes(dir.path(), &[]);
    let elapsed = started.elapsed();
    assert_eq!(notes.notes.len(), 50_000);
    assert!(!notes.limited());
    println!(
        "files={} build={elapsed:?} index_bytes={}",
        files.len(),
        notes.memory_bytes()
    );
}

#[test]
#[ignore = "creates 6,000 long notes, run separately for search timings"]
fn query_6k() {
    let dir = corpus(6_000, 12 * 1024);
    let files = FileIndex::collect_now(dir.path());
    let notes = Arc::new(index_notes(dir.path(), &[]));
    assert_eq!(notes.notes.len(), 6_000);
    println!("index_bytes={}", notes.memory_bytes());
    for pass in 0..6 {
        for text in ["needle", "笔记"] {
            let request = Request {
                text: text.into(),
                field: SearchField::Body,
                kind: None,
                folder: None,
                modified_filter: None,
                filter: PickerFilter::All,
                recent: vec![],
                notes: Arc::clone(&notes),
                scope: Default::default(),
                cancelled: AtomicBool::new(false),
            };
            let start = Instant::now();
            let mut first = None;
            let mut rows = request
                .run(
                    &files,
                    &[],
                    plinth_editor::PICKER_MAX_RESULTS,
                    &[],
                    Some(&mut |_| first = Some(start.elapsed())),
                )
                .unwrap();
            let total = start.elapsed();
            Item::keep_best(&mut rows, plinth_editor::PICKER_MAX_RESULTS, None);
            assert_eq!(
                rows.len(),
                if text == "needle" {
                    48
                } else {
                    plinth_editor::PICKER_MAX_RESULTS
                }
            );
            println!(
                "pass={pass} {text} first={:?} total={total:?} expanded_bytes={}",
                first.unwrap_or(total),
                notes.expanded_bytes()
            );
        }
    }
}

// Measure the worker, not rendering. The first and last directories each
// have a unique target. Both must survive the final pass.
#[test]
#[ignore = "creates 6,000 long notes and reopens the same local cache"]
fn first_page_6k() {
    let dir = corpus(6_000, 12 * 1024);
    fs::write(
        dir.path().join("early.md"),
        format!("{} earlytarget", "text ".repeat(2400)),
    )
    .unwrap();
    fs::create_dir_all(dir.path().join("deep/end")).unwrap();
    fs::write(
        dir.path().join("deep/end/late.md"),
        format!("{} latetarget", "text ".repeat(2400)),
    )
    .unwrap();
    let files = FileIndex::collect_now(dir.path());
    let query = |notes: &Arc<NoteIndex>, text: &str, field: SearchField| {
        let req = Request {
            text: text.into(),
            field,
            kind: None,
            folder: None,
            modified_filter: None,
            filter: PickerFilter::All,
            recent: vec![],
            notes: Arc::clone(notes),
            scope: Default::default(),
            cancelled: AtomicBool::new(false),
        };
        let mut discard = |_| {};
        req.run(
            &files,
            &[],
            LIMIT,
            &[],
            (field == SearchField::All).then_some(&mut discard),
        )
        .unwrap()
    };
    for mode in ["cold", "reopen"] {
        let start = Instant::now();
        let mut ready = None;
        let mut deep = None;
        let mut first = None;
        let early = QuickHit::File(files.position_of(&dir.path().join("early.md")).unwrap());
        let late = QuickHit::File(
            files
                .position_of(&dir.path().join("deep/end/late.md"))
                .unwrap(),
        );
        let notes = Arc::new(crate::app::workspace::note_search::index_with_first_page(
            dir.path(),
            &files,
            |page| {
                SearchNote::take_window_count();
                ready = Some(start.elapsed());
                let page = Arc::new(page);
                let rows = query(&page, "earlytarget", SearchField::Body);
                first = Some(start.elapsed());
                assert_eq!(
                    rows.len(),
                    1,
                    "root={:?} deep={:?} held={}",
                    page.position_of(&dir.path().join("early.md")),
                    page.position_of(&dir.path().join("deep/end/late.md")),
                    page.expanded_bytes()
                );
                assert_eq!(rows[0].hit, early);
                assert_eq!(SearchNote::take_window_count(), 1);
                let rows = query(&page, "latetarget", SearchField::Body);
                assert_eq!(
                    rows.len(),
                    1,
                    "deep={:?} held={}",
                    page.position_of(&dir.path().join("deep/end/late.md")),
                    page.expanded_bytes()
                );
                assert_eq!(rows[0].hit, late);
                deep = Some(start.elapsed());
            },
        ));
        let built = start.elapsed();
        let rows = query(&notes, "earlytarget", SearchField::Body);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].hit, early);
        let first = first.expect("missing first page");
        let ready = ready.unwrap();
        let deep = deep.expect("missing nested article");
        let callback = deep - ready;
        let rows = query(&notes, "latetarget", SearchField::Body);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].hit, late);
        let both = start.elapsed();
        println!("mode={mode} deep_first_us={}", deep.as_micros());
        println!(
            "mode={mode} first_us={} build_us={} late_us={} index_bytes={} page_ready_us={} callback_us={} scan_us={}",
            first.as_micros(),
            built.as_micros(),
            both.as_micros(),
            notes.memory_bytes(),
            ready.as_micros(),
            callback.as_micros(),
            (built - callback).as_micros()
        );
        for pass in 0..6 {
            SearchNote::take_window_count();
            let start = Instant::now();
            let mut rows = query(&notes, "笔记", SearchField::All);
            let elapsed = start.elapsed();
            let windows = SearchNote::take_window_count();
            Item::keep_best(&mut rows, LIMIT, None);
            assert_eq!(rows.len(), LIMIT);
            println!(
                "mode={mode} pass={pass} common_us={} windows={windows} expanded_bytes={}",
                elapsed.as_micros(),
                notes.expanded_bytes()
            );
        }
    }
}

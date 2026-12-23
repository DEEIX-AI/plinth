//! `Document` 的测试：状态栏上的缩进与换行风格、打开与保存的编码、磁盘冲突与同步、
//! 末尾追加、大文件的后台保存、列对齐与粘滞滚动的缓存。

#[cfg(unix)]
use super::disk::write_atomic;
use super::*;
use crate::test_util::scratch;

use std::fs;
use web_time::SystemTime;

mod external_changes;
mod large_async_revision;
mod save_races;

#[cfg(unix)]
#[test]
fn atomic_writes_use_a_fresh_private_temporary_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = scratch("atomic");
    let path = dir.join(".env");
    fs::write(&path, "old").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();

    // 临时文件新建时只有所有者可读写，写入完成后改为原文件的权限。
    let options = plinth_backend::fs::SaveOptions {
        in_memory: true,
        ..Default::default()
    };
    write_atomic(&path, &options, |out| {
        let tmp = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .unwrap();
        assert_eq!(tmp.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        out.write_all(b"new")
    })
    .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "new");
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "没有留下临时文件");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn save_tidy_preserves_typing_at_every_caret_across_line_endings() {
    let dir = scratch("save-caret-eol");
    let path = dir.join("note.md");
    fs::write(dir.join(".editorconfig"), "root = true\n").unwrap();
    for eol in [LineEnding::Lf, LineEnding::CrLf, LineEnding::Cr] {
        let nl = eol.as_str();
        let mut doc = Document::from_text(DocumentId(1), &format!("甲{nl}乙"));
        doc.line_ending = eol;
        let end = doc.text().end_pos();
        doc.set_selections(vec![Selection::point(1), Selection::point(end)], 1);
        assert!(doc.tidy_for_save_with_defaults(Some(&path), true, Some(true)));
        doc.execute(Command::Insert("字".into()), 10, 4);
        assert!(!doc.tidy_for_save_with_defaults(Some(&path), true, Some(true)));
        assert_eq!(
            doc.text_range(0, usize::MAX).unwrap(),
            format!("甲字{nl}乙字{nl}")
        );
        assert_eq!(doc.selection, Selection::point(end + 2));
    }
}

#[test]
fn save_tidy_preserves_multiple_carets_and_reverse_selections_through_undo() {
    let dir = scratch("save-cursors");
    let path = dir.join("note.md");
    fs::write(
        dir.join(".editorconfig"),
        "root = true\n[*.md]\nend_of_line = crlf\ninsert_final_newline = true\ntrim_trailing_whitespace = true\n",
    )
    .unwrap();
    let original = "甲 \n乙  丙\n丁😀";
    let mut doc = Document::from_text(DocumentId(1), original);
    let before = vec![Selection::point(5), Selection::new(10, 8)];
    doc.set_selections(before.clone(), 0);
    assert!(doc.tidy_for_save(Some(&path), false));
    let after = vec![Selection::point(5), Selection::new(11, 9)];
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "甲\r\n乙  丙\r\n丁😀\r\n"
    );
    assert_eq!(doc.selections(), (after.clone(), 0));
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), original);
    assert_eq!(doc.selections(), (before, 0));
    doc.execute(Command::Redo, 10, 4);
    assert_eq!(doc.selections(), (after, 0));
}

#[test]
fn save_round_trip_preserves_bytes() {
    let dir = scratch("save");
    let path = dir.join("a.py");
    let original = "\u{feff}x = 1\r\ny = 2\r\n";
    fs::write(&path, original).unwrap();

    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert_eq!(doc.encoding, Encoding::Utf8Bom);
    assert_eq!(doc.line_ending, LineEnding::CrLf);
    assert_eq!(doc.highlighter.language().id, "python");
    assert_eq!(doc.text.rope().unwrap().char(0), 'x');

    doc.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn editable_paragraphs_follow_history_but_never_reach_disk() {
    use crate::Command;
    let dir = scratch("paragraphs");
    let path = dir.join("note.md");
    let prefix = "\u{feff}";
    fs::write(&path, format!("{prefix}甲\r\n\r\n乙")).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.selection = Selection::point(1);
    let tx = doc.transaction(&Command::Insert("\n\n".into()), 4).unwrap();
    let pos = tx.after.head;
    assert!(doc.apply_planned_edit([tx], [pos]).unwrap());
    let start = "甲\r\n\r\n".len();
    assert_eq!(doc.paragraph_starts(), &[start]);
    doc.save().unwrap();
    assert_eq!(doc.paragraph_starts(), &[start]);
    let bytes = format!("{prefix}甲\r\n\r\n\r\n\r\n乙");
    assert_eq!(fs::read(&path).unwrap(), bytes.as_bytes());
    let reopened = Document::open(DocumentId(2), path.clone()).unwrap();
    assert!(reopened.paragraph_starts().is_empty());
    assert_eq!(reopened.text().rope().unwrap(), doc.text().rope().unwrap());

    doc.selection = Selection::point(0);
    doc.execute(Command::Insert("前".into()), 10, 4);
    assert_eq!(doc.paragraph_starts(), &[start + "前".len()]);
    doc.selection = Selection::new(2, 6);
    doc.execute(Command::Insert("x".into()), 10, 4);
    assert!(doc.paragraph_starts().is_empty());
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.paragraph_starts(), &[start + "前".len()]);
    doc.execute(Command::Redo, 10, 4);
    assert!(doc.paragraph_starts().is_empty());
    doc.execute(Command::Undo, 10, 4);
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.paragraph_starts(), &[start]);
    doc.execute(Command::Undo, 10, 4);
    assert!(doc.paragraph_starts().is_empty());
    doc.execute(Command::Insert("另".into()), 10, 4);
    doc.execute(Command::Undo, 10, 4);
    doc.execute(Command::Redo, 10, 4);
    assert!(doc.paragraph_starts().is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn planned_edits_check_all_steps_before_changing_the_document() {
    let mut doc = Document::empty(DocumentId(1));
    doc.execute(Command::Insert("甲乙".into()), 10, 4);
    doc.selection = Selection::new(2, 1);
    doc.goal_cell = Some(8);
    let before = (
        doc.revision,
        doc.history.version(),
        doc.selection,
        doc.goal_cell,
    );
    let raw = doc.literal_replacement(1..2, "\n").unwrap();

    doc.set_locked(true);
    assert!(doc.apply_planned_edit([raw.clone()], [2]).is_err());
    doc.set_locked(false);
    // 第二步超限，不能留下已经写入的第一步或覆盖原选区。
    let mut oversized = raw.clone();
    oversized.changes[0].removed = "x".repeat(EDIT_LIMIT as usize + 1);
    assert!(doc.apply_planned_edit([raw, oversized], [2]).is_err());
    assert_eq!(doc.text().rope().unwrap(), "甲乙");
    assert!(doc.paragraph_starts().is_empty());
    assert_eq!(
        (
            doc.revision,
            doc.history.version(),
            doc.selection,
            doc.goal_cell
        ),
        before
    );
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.text().rope().unwrap(), "");
}

#[test]
fn selection_only_plans_do_not_claim_a_revision_or_the_previous_undo_step() {
    let mut doc = Document::empty(DocumentId(1));
    doc.execute(Command::Paste("甲\n乙".into()), 10, 4);
    let before = (doc.revision, doc.history.version());
    let tx = doc.literal_replacement(1..2, "\n").unwrap();
    assert!(!doc.apply_planned_edit([tx], [2]).unwrap());
    assert_eq!(doc.selection, Selection::point(2));
    assert_eq!((doc.revision, doc.history.version()), before);
    assert!(doc.paragraph_starts().is_empty());
    doc.execute(Command::Undo, 10, 4);
    doc.execute(Command::Redo, 10, 4);
    assert_eq!(doc.selection, Selection::point(3));
    assert!(doc.paragraph_starts().is_empty());
}

#[test]
fn rejects_binary_and_marks_invalid_utf8_readonly() {
    let dir = scratch("bin");
    let binary = dir.join("a.bin");
    fs::write(&binary, [0u8, 1, 2, 3]).unwrap();
    assert!(matches!(
        Document::open(DocumentId(1), binary),
        Err(OpenError::Binary(4))
    ));

    // 以文本方式打开：只读，编码记为 `Binary`。
    let forced = Document::open_binary(DocumentId(3), dir.join("a.bin")).unwrap();
    assert_eq!(forced.encoding, Encoding::Binary);
    assert_eq!(
        forced.readonly_reason(),
        Some("二进制文件，已以只读方式打开")
    );

    // UTF-8 中有一个非法字节：仍按 UTF-8 显示，非法字节显示为 U+FFFD，文档只读。
    let damaged = dir.join("b.txt");
    let mut bytes = "中文中文中文中文中文".as_bytes().to_vec();
    bytes.push(0xFF);
    fs::write(&damaged, &bytes).unwrap();
    let doc = Document::open(DocumentId(2), damaged).unwrap();
    assert_eq!(doc.encoding, Encoding::Lossy);
    assert!(doc.readonly);
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "中文中文中文中文中文\u{fffd}"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn other_encodings_open_edit_and_save_back() {
    let dir = scratch("encodings");

    // GBK：可以识别和编辑，按原编码写回（编码记为 GB18030，与 GBK 使用同一解码器）。
    let path = dir.join("gbk.txt");
    let (bytes, _, _) = encoding_rs::GBK.encode("你好，世界。这是一段用 GBK 写的中文。\n");
    fs::write(&path, &bytes).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert_eq!(doc.encoding, Encoding::Legacy(encoding_rs::GB18030));
    assert!(!doc.readonly);
    doc.selection = Selection::point(0);
    doc.apply(plinth_core::edit::replace_selection(
        doc.text.rope().unwrap(),
        Selection::point(0),
        "改：",
        plinth_core::EditKind::Other,
    ));
    doc.save().unwrap();
    let (expected, _, _) = encoding_rs::GBK.encode("改：你好，世界。这是一段用 GBK 写的中文。\n");
    assert_eq!(fs::read(&path).unwrap(), expected.as_ref());

    // GB18030 可以表示所有 Unicode 字符：emoji 同样可以保存（用四字节序列表示）。
    doc.apply(plinth_core::edit::replace_selection(
        doc.text.rope().unwrap(),
        Selection::point(0),
        "😀",
        plinth_core::EditKind::Other,
    ));
    doc.save().unwrap();
    let (expected, _, _) =
        encoding_rs::GB18030.encode("😀改：你好，世界。这是一段用 GBK 写的中文。\n");
    assert_eq!(fs::read(&path).unwrap(), expected.as_ref());

    // Big5 无法表示的字符：不写入，错误信息指出该字符，磁盘文件保持原样。
    let path = dir.join("big5.txt");
    let (bytes, _, _) = encoding_rs::BIG5.encode("繁體中文的檔案，用來測試編碼寫不進去的字。\n");
    fs::write(&path, &bytes).unwrap();
    let mut doc = Document::open(DocumentId(3), path.clone()).unwrap();
    assert_eq!(doc.encoding, Encoding::Legacy(encoding_rs::BIG5));
    doc.apply(plinth_core::edit::replace_selection(
        doc.text.rope().unwrap(),
        Selection::point(0),
        "😀",
        plinth_core::EditKind::Other,
    ));
    let error = doc.save().unwrap_err().to_string();
    assert!(
        error.contains("「😀」") && error.contains("Big5"),
        "{error}"
    );
    assert_eq!(fs::read(&path).unwrap(), bytes.as_ref());
    assert!(doc.is_dirty());

    // 带 BOM 的 UTF-16：不视为二进制文件，可以编辑，写回时仍用 UTF-16。
    let path = dir.join("utf16.txt");
    let mut bytes = vec![0xFF, 0xFE];
    for unit in "Hello 中文\r\n".encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&path, &bytes).unwrap();
    let mut doc = Document::open(DocumentId(2), path.clone()).unwrap();
    assert_eq!(doc.encoding, Encoding::Utf16Le);
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "Hello 中文\r\n");
    assert_eq!(doc.line_ending, LineEnding::CrLf);
    doc.save().unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_deleted_on_disk_is_not_saved_quietly() {
    let dir = scratch("deleted");
    let path = dir.join("a.txt");
    fs::write(&path, "one\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert!(!doc.deleted_on_disk() && doc.can_save_quietly());

    // 其他程序删除了文件：首次同步标记为已删除，文档保留；自动保存不写入，用户确认后重新创建。
    fs::remove_file(&path).unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Deleted);
    assert!(doc.is_deleted_on_disk());
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Unchanged);
    assert!(doc.deleted_on_disk() && !doc.can_save_quietly());
    assert!(!doc.check_overwrite());
    assert!(doc.save().is_err() && !path.exists());
    assert!(doc.recreate().unwrap().is_none());
    assert!(path.exists());
    assert!(!doc.deleted_on_disk() && !doc.is_deleted_on_disk() && doc.can_save_quietly());
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn read_only_files_are_not_overwritten() {
    use std::os::unix::fs::PermissionsExt;

    let dir = scratch("readonly");
    let path = dir.join("a.txt");
    fs::write(&path, "one\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();

    // 目录可写、文件只读：保存返回错误，自动保存跳过该文件。
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    assert!(!doc.can_save_quietly());
    let err = doc.save().unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "没有留下临时文件");

    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(doc.can_save_quietly());
    doc.save().unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn saving_a_hard_linked_file_keeps_the_link() {
    use std::os::unix::fs::MetadataExt;

    let dir = scratch("hardlink");
    let (path, link) = (dir.join("a.txt"), dir.join("b.txt"));
    fs::write(&path, "one\n").unwrap();
    fs::hard_link(&path, &link).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.execute(Command::SelectAll, 10, 4);
    doc.execute(Command::Insert("two\n".into()), 10, 4);

    // 改名替换只替换其中一个名字：有多个硬链接时原地写入，两个名字都读到新内容。
    doc.save().unwrap();
    assert_eq!(fs::read_to_string(&link).unwrap(), "two\n");
    assert_eq!(fs::metadata(&path).unwrap().nlink(), 2);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "没有留下临时文件");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn sync_reloads_clean_and_flags_dirty() {
    let dir = scratch("sync");
    let path = dir.join("a.txt");
    fs::write(&path, "one\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Unchanged);

    // 修改时间的精度可能只到秒：显式设置一个更晚的时间，保证能检测到变化。
    let later = SystemTime::now() + std::time::Duration::from_secs(5);
    fs::write(&path, "two\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Reloaded);
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "two\n");

    doc.apply(plinth_core::edit::replace_selection(
        doc.text.rope().unwrap(),
        Selection::point(0),
        "x",
        plinth_core::EditKind::Other,
    ));
    let later = later + std::time::Duration::from_secs(5);
    fs::write(&path, "three\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert!(!doc.can_save_quietly(), "改过了，还没告诉用户");
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Unchanged);
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "xtwo\n");
    // 已提示过冲突，只有明确选择保留本地版本后才能覆盖。
    assert!(!doc.can_save_quietly());
    assert!(doc.save().is_err());
    assert!(doc.keep_mine());
    doc.save().unwrap();
    assert!(doc.can_save_quietly());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn conflicts_can_take_the_disk_version_or_keep_mine() {
    let dir = scratch("conflict-choice");
    let path = dir.join("a.py");
    fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let touch = |text: &str, secs: u64| {
        fs::write(&path, text).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() + std::time::Duration::from_secs(secs))
            .unwrap();
    };
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    let edit = |doc: &mut Document, at: usize, text: &str| {
        doc.apply(plinth_core::edit::replace_selection(
            doc.text.rope().unwrap(),
            Selection::point(at),
            text,
            plinth_core::EditKind::Other,
        ));
    };

    // 有一处未保存的修改时，磁盘上的文件被其他程序修改：保存前检测到变化并标记为冲突。
    edit(&mut doc, 4, "TWO ");
    doc.selection = Selection::point(12);
    touch("one\ntwo\nthree\nfour\n", 5);
    assert!(!doc.in_conflict());
    assert!(doc.check_overwrite());
    assert!(doc.in_conflict());
    assert_eq!(doc.disk_text().unwrap(), "one\ntwo\nthree\nfour\n");

    // 后台读取期间文档又被编辑：读取结果与文档不再对应，不替换内容，冲突仍然保留。
    let take = doc.begin_take_disk_version().unwrap();
    edit(&mut doc, 0, "x");
    assert_eq!(doc.finish_take_disk_version(take.read()).unwrap(), None);
    assert!(doc.in_conflict());
    doc.execute(Command::Undo, 10, 4);
    doc.selection = Selection::point(12);

    // 采用磁盘上的版本：内容被替换，没有未保存的修改，光标仍在 three 上；⌘Z 恢复本地的修改。
    assert!(doc.take_disk_version().unwrap());
    assert!(!doc.in_conflict() && !doc.is_dirty());
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "one\ntwo\nthree\nfour\n"
    );
    assert_eq!(doc.selection.head, 8);
    assert!(doc.can_save_quietly());
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "one\nTWO two\nthree\n"
    );
    assert!(doc.is_dirty());

    // 再次冲突时保留本地版本：冲突解除，之后的保存覆盖磁盘内容。
    touch("changed again\n", 10);
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    doc.keep_mine();
    assert!(!doc.in_conflict() && doc.is_dirty());
    assert!(doc.can_save_quietly());
    assert!(!doc.check_overwrite());
    doc.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\nTWO two\nthree\n");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn three_way_auto_merge_merges_disjoint_edits_and_preserves_undo() {
    let dir = scratch("auto-merge");
    let path = dir.join("note.md");
    fs::write(&path, "first\nmiddle\nlast\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();

    // 本地修改第 1 行。
    doc.apply(plinth_core::edit::replace_selection(
        doc.text.rope().unwrap(),
        Selection::point(0),
        "LOCAL ",
        plinth_core::EditKind::Other,
    ));
    // 磁盘并发修改最后 1 行。
    fs::write(&path, "first\nmiddle\nlast REMOTE\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() + std::time::Duration::from_secs(5))
        .unwrap();

    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert_eq!(
        doc.try_auto_merge_disk().unwrap(),
        crate::AutoMergeOutcome::Merged
    );
    assert!(!doc.in_conflict());
    assert!(doc.is_dirty());
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "LOCAL first\nmiddle\nlast REMOTE\n"
    );

    // ⌘Z 可以退回自动合并前的本地缓冲内容。
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "LOCAL first\nmiddle\nlast\n"
    );

    // 交叉修改同一行时保留冲突状态。
    fs::write(&path, "CONFLICT first\nmiddle\nlast REMOTE\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() + std::time::Duration::from_secs(10))
        .unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert_eq!(
        doc.try_auto_merge_disk().unwrap(),
        crate::AutoMergeOutcome::Conflict
    );
    assert!(doc.in_conflict());

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn undoing_a_saved_merge_still_protects_external_text() {
    let dir = scratch("saved-merge");
    let path = dir.join("note.md");
    fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.execute(Command::Insert("local ".into()), 10, 4);
    fs::write(&path, "one\ntwo\nexternal three\n").unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert_eq!(
        doc.try_auto_merge_disk().unwrap(),
        crate::AutoMergeOutcome::Merged
    );
    doc.save().unwrap();

    // 撤销普通输入可回到保存位置。再撤销一步才会撤掉外部修改。
    doc.execute(Command::Insert("x".into()), 10, 4);
    doc.execute(Command::Undo, 10, 4);
    assert!(!doc.is_dirty() && !doc.in_conflict());
    doc.execute(Command::Undo, 10, 4);
    assert!(doc.is_dirty() && doc.in_conflict());
    assert!(doc.save().is_err());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "local one\ntwo\nexternal three\n"
    );
    doc.execute(Command::Redo, 10, 4);
    assert!(!doc.is_dirty() && !doc.in_conflict());
    assert!(doc.can_save_quietly());
}

#[test]
fn redo_after_taking_disk_cannot_clear_a_newer_conflict() {
    let dir = scratch("redo-disk");
    let path = dir.join("note.md");
    fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.execute(Command::Insert("local ".into()), 10, 4);
    fs::write(&path, "one\ntwo\nexternal three\n").unwrap();
    assert!(doc.check_overwrite());
    assert!(doc.take_disk_version().unwrap());
    doc.execute(Command::Undo, 10, 4);
    assert!(doc.in_conflict() && !doc.can_save_quietly());
    fs::write(&path, "one\nnew two\nexternal three\n").unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert_eq!(
        doc.try_auto_merge_disk().unwrap(),
        crate::AutoMergeOutcome::Conflict
    );
    doc.execute(Command::Redo, 10, 4);
    assert!(doc.in_conflict());
    assert!(doc.save().is_err());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "one\nnew two\nexternal three\n"
    );
}

#[test]
fn a_new_notification_does_not_advance_a_review_after_undo() {
    let dir = scratch("review-undo");
    let path = dir.join("note.md");
    fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.execute(Command::Insert("local ".into()), 10, 4);
    fs::write(&path, "one\ntwo\nexternal three\n").unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert_eq!(
        doc.try_auto_merge_disk().unwrap(),
        crate::AutoMergeOutcome::Merged
    );
    doc.execute(Command::Undo, 10, 4);
    assert!(doc.check_overwrite());
    assert_eq!(
        doc.compare_disk_text().unwrap(),
        "one\ntwo\nexternal three\n"
    );

    fs::write(&path, "newer\n").unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert!(!doc.keep_mine());
    assert!(!doc.keep_mine());
    assert!(doc.save().is_err());
    assert_eq!(doc.compare_disk_text().unwrap(), "newer\n");
    assert!(doc.keep_mine());
    doc.save().unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "local one\ntwo\nthree\n");
}

#[test]
fn an_external_bom_takes_precedence_over_a_previous_legacy_encoding() {
    let dir = scratch("legacy-to-lossy");
    let path = dir.join("note.md");
    fs::write(&path, "first\nsecond\nthird\nfourth\nlast\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.reopen_with_encoding(Encoding::Legacy(encoding_rs::WINDOWS_1252))
        .unwrap();
    doc.selection = Selection::point("first\nsecond\n".len());
    doc.execute(Command::Insert("local ".into()), 10, 4);
    let external = b"\xef\xbb\xbffirst\nsecond\nthird\nfourth\nlast\xff\n";
    fs::write(&path, external).unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert_eq!(
        doc.try_auto_merge_disk().unwrap(),
        crate::AutoMergeOutcome::Unavailable
    );
    assert!(doc.in_conflict() && doc.save().is_err());
    assert_eq!(fs::read(path).unwrap(), external);
}

#[test]
fn identical_concurrent_edits_are_already_saved() {
    let dir = scratch("identical-merge");
    let path = dir.join("note.md");
    fs::write(&path, "one\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.execute(Command::Insert("same ".into()), 10, 4);
    fs::write(&path, "same one\n").unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert_eq!(
        doc.try_auto_merge_disk().unwrap(),
        crate::AutoMergeOutcome::Merged
    );
    assert!(!doc.in_conflict() && !doc.is_dirty());
    assert!(doc.can_save_quietly());
}

#[test]
fn a_failed_save_as_keeps_the_old_path() {
    let dir = scratch("save-as-fails");
    let path = dir.join("gbk.txt");
    fs::write(&path, b"\xC4\xE3\xBA\xC3\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.reopen_with_encoding(Encoding::Legacy(encoding_rs::GB18030))
        .unwrap();
    doc.set_save_encoding(Encoding::Legacy(encoding_rs::GBK));
    doc.apply(plinth_core::edit::replace_selection(
        doc.text.rope().unwrap(),
        Selection::point(0),
        "😀",
        plinth_core::EditKind::Other,
    ));

    // GBK 无法表示 emoji：另存为失败，文档仍对应原来的文件，新文件没有创建。
    let target = dir.join("copy.md");
    assert!(doc.save_as(target.clone()).is_err());
    assert_eq!(doc.path.as_deref(), Some(path.as_path()));
    assert_eq!(doc.highlighter.language().id, "text");
    assert!(!target.exists());
    assert!(doc.is_dirty());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn taking_a_damaged_disk_version_makes_the_document_read_only() {
    let dir = scratch("take-damaged");
    let path = dir.join("gbk.txt");
    // 按 GBK 打开的文件，未保存的修改与其他程序写入的内容冲突。
    fs::write(&path, b"\xC4\xE3\xBA\xC3\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.reopen_with_encoding(Encoding::Legacy(encoding_rs::GBK))
        .unwrap();
    doc.apply(plinth_core::edit::replace_selection(
        doc.text.rope().unwrap(),
        Selection::point(0),
        "mine ",
        plinth_core::EditKind::Other,
    ));
    // 写入的内容含 GBK 无法解码的字节：采用磁盘版本后文档必须只读，否则保存会把这些字节
    // 改写为替换字符。
    let damaged = b"\xC4\xE3\x81\x20\n";
    fs::write(&path, damaged).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() + std::time::Duration::from_secs(5))
        .unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Conflict);
    assert!(!doc.take_disk_version().unwrap(), "整个重读，不能撤回");
    assert_eq!(doc.encoding, Encoding::Lossy);
    assert!(doc.readonly && !doc.is_dirty() && !doc.in_conflict());
    assert!(doc.save().is_err());
    assert_eq!(fs::read(&path).unwrap(), damaged);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn growing_files_only_read_what_was_added() {
    use std::io::Write as _;

    let dir = scratch("append");
    let path = dir.join("app.log");
    fs::write(&path, "\u{feff}第一行\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.selection = Selection::point(2);
    let later = |n: u64| SystemTime::now() + std::time::Duration::from_secs(5 * n);
    let append = |text: &[u8], n: u64| {
        let mut file = fs::File::options().append(true).open(&path).unwrap();
        file.write_all(text).unwrap();
        file.set_modified(later(n)).unwrap();
    };

    // 末尾追加了两行：追加到文档末尾，光标不动，文档仍是未修改状态。
    append("第二行\nthird\n".as_bytes(), 1);
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Appended);
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "第一行\n第二行\nthird\n"
    );
    assert_eq!(doc.selection, Selection::point(2));
    assert!(!doc.is_dirty());

    // 写入未完成，最后一个字符只写入了第一个字节：先追加之前完整的部分，写入完成后再追加其余部分。
    append(&"4 四".as_bytes()[..3], 2);
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Appended);
    assert!(
        doc.text_range(0, usize::MAX)
            .unwrap()
            .ends_with("third\n4 ")
    );
    append(&"4 四".as_bytes()[3..], 3);
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Appended);
    assert!(
        doc.text_range(0, usize::MAX)
            .unwrap()
            .ends_with("third\n4 四")
    );
    assert!(!doc.readonly);

    // 末尾之前的内容被修改（不只是末尾追加）：整个重新读取。
    fs::write(&path, "换掉了\n还多了一行\n很多字\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later(4))
        .unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Reloaded);
    assert_eq!(
        doc.text_range(0, usize::MAX).unwrap(),
        "换掉了\n还多了一行\n很多字\n"
    );

    // 保存之后，从保存时的文件末尾继续追加。
    doc.save().unwrap();
    append(b"after save\n", 5);
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Appended);
    assert!(
        doc.text_range(0, usize::MAX)
            .unwrap()
            .ends_with("很多字\nafter save\n")
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn large_files_edit_save_and_undo() {
    let dir = scratch("large");
    let path = dir.join("big.py");
    let line = "if status == 200:  # 请求完成\n";
    let count = LARGE_FILE as usize / line.len() + 10;
    fs::write(&path, line.repeat(count)).unwrap();

    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert!(doc.is_large() && !doc.readonly);
    assert_eq!(doc.text().line_count(), count + 1);

    // 在第 2 行开头输入，再在文件末尾追加一行。
    doc.selection = Selection::point(doc.text().line_start(1));
    doc.execute(Command::Insert("x".into()), 10, 4);
    doc.selection = Selection::point(doc.text().end_pos());
    doc.execute(Command::Insert("end\n".into()), 10, 4);
    assert!(doc.is_dirty());
    assert_eq!(
        doc.text().line_content(1).slice(),
        format!("x{}", line.trim_end())
    );

    doc.save().unwrap();
    assert!(!doc.is_dirty() && doc.is_large());
    let saved = fs::read_to_string(&path).unwrap();
    assert_eq!(saved.len(), line.len() * count + 5);
    assert!(saved.starts_with(&format!("{line}x{line}")) && saved.ends_with("end\n"));

    // 保存后文档改为引用新文件，撤销仍然正常。
    doc.execute(Command::Undo, 10, 4);
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.text().line_content(1).slice(), line.trim_end());
    assert_eq!(doc.text().line_count(), count + 1);

    let mut search = crate::Search::with_query("STATUS");
    // 查找按 8 ms 的时间片分段进行，机器繁忙（例如并行运行测试）时一次调用可能无法完成搜索；
    // 反复调用直到搜索完成或结果达到上限，使断言不依赖机器当时的负载。
    search.update(&doc);
    while !search.is_complete() {
        search.update(&doc);
    }
    assert!(!search.is_truncated());
    assert_eq!(search.matches().len(), count);
    let (start, end) = search.matches()[1];
    assert_eq!(doc.text().pos_to_line_col(start), (1, 3));
    assert_eq!(doc.text_range(start, end).unwrap(), "status");

    // 单次删除超过普通编辑的预算也能撤销。
    let all = Selection::new(0, doc.text().end_pos());
    doc.selection = all;
    doc.execute(Command::Backspace { word: false }, 10, 4);
    assert_eq!(doc.text().end_pos(), 0);
    doc.execute(Command::Undo, 10, 4);
    assert_eq!(doc.selection, all);
    assert_eq!(doc.text().line_count(), count + 1);
    doc.execute(Command::Redo, 10, 4);
    assert_eq!(doc.text().end_pos(), 0);
    doc.execute(Command::Undo, 10, 4);
    // 超过上限的选区不是主选区（主选区为光标）时同样拒绝。
    let end = doc.text().end_pos();
    doc.set_selections(vec![Selection::new(0, end - 1), Selection::point(end)], 1);
    assert_eq!(doc.selection, Selection::point(end));
    assert!(doc.edit_blocked(&Command::Delete { word: false }).is_some());
    doc.set_selections(vec![Selection::point(0), Selection::point(end)], 1);
    assert!(doc.edit_blocked(&Command::Delete { word: false }).is_none());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn large_files_save_in_the_background_while_editing() {
    let dir = scratch("large-background");
    let path = dir.join("big.log");
    let line = "2026-10-29 ok\n";
    let count = LARGE_FILE as usize / line.len() + 10;
    fs::write(&path, line.repeat(count)).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert!(doc.is_large());
    // 普通文件不经过后台：返回 `None`，调用方按正常流程保存。
    let small = dir.join("small.txt");
    fs::write(&small, "x").unwrap();
    let mut plain = Document::open(DocumentId(2), small).unwrap();
    assert!(plain.begin_save().unwrap().is_none());

    // 修改一处后发起保存，写入期间再修改一处。
    doc.selection = Selection::point(0);
    doc.execute(Command::Insert("A".into()), 10, 4);
    let job = doc.begin_save().unwrap().unwrap();
    doc.execute(Command::Insert("B".into()), 10, 4);
    let saved = job.run();
    doc.finish_save(saved).unwrap();

    // 磁盘上是发起保存时的内容；文档保留两处修改，仍为未保存状态，
    // 撤销到发起保存时的状态后视为已保存。
    let disk = fs::read_to_string(&path).unwrap();
    assert!(disk.starts_with(&format!("A{line}")));
    assert_eq!(
        doc.text().line_content(0).slice(),
        format!("AB{}", line.trim_end())
    );
    assert!(doc.is_dirty() && doc.can_save_quietly());
    doc.execute(Command::Undo, 10, 4);
    assert!(!doc.is_dirty());
    doc.execute(Command::Redo, 10, 4);

    // 被替换的原文件仍处于打开状态，文档仍可读取、可再次保存；写入期间没有新的修改时，
    // 保存完成后即为已保存状态。
    assert_eq!(doc.text().line_content(count).slice(), "");
    let job = doc.begin_save().unwrap().unwrap();
    doc.finish_save(job.run()).unwrap();
    assert!(!doc.is_dirty() && doc.is_large());
    let disk = fs::read_to_string(&path).unwrap();
    assert!(disk.starts_with(&format!("AB{line}")));
    assert_eq!(disk.len(), line.len() * count + 2);

    // 写入期间文档的路径改变：新路径上没有保存，返回错误，文档仍有未保存的修改。
    doc.execute(Command::Insert("C".into()), 10, 4);
    let job = doc.begin_save().unwrap().unwrap();
    doc.moved_to(dir.join("moved.log"));
    assert!(doc.finish_save(job.run()).is_err());
    assert!(doc.is_dirty());

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn background_save_preserves_external_changes_to_a_transcoded_large_file() {
    let dir = scratch("large-gb18030-save-conflict");
    let path = dir.join("notes.txt");
    let encoding = Encoding::Legacy(encoding_rs::GB18030);
    let line = encoding.encode("中文边界𠀀𠀁\n").unwrap();
    fs::write(&path, line.repeat(LARGE_FILE as usize / line.len() + 1)).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert_eq!(doc.encoding, encoding);
    doc.execute(Command::Insert("local edit ".into()), 10, 4);

    let pending = doc.begin_save().unwrap().unwrap();
    fs::write(&path, b"outside edit").unwrap();
    assert!(doc.finish_save(pending.run()).is_err());
    assert!(doc.is_dirty() && doc.in_conflict());
    assert_eq!(fs::read(&path).unwrap(), b"outside edit");

    doc.keep_mine();
    let accepted = doc.begin_save().unwrap().unwrap();
    doc.finish_save(accepted.run()).unwrap();
    assert!(!doc.is_dirty() && !doc.in_conflict());
    assert!(fs::read(&path).unwrap().starts_with(b"local edit "));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn same_stamp_rewrite_and_a_second_change_require_separate_decisions() {
    let dir = scratch("reviewed-revision");
    let path = dir.join("note.md");
    let stamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    let put = |body: &str| {
        fs::write(&path, body).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
    };
    put("one\n");
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.execute(Command::Insert("my ".into()), 20, 4);
    put("two\n");
    assert!(!doc.can_save_quietly());
    assert!(doc.check_overwrite());
    assert!(doc.save().is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "two\n");

    // The response to the first alert cannot approve a later, even equal-sized, version.
    put("new\n");
    doc.keep_mine();
    assert!(doc.in_conflict() && doc.is_dirty());
    assert_eq!(doc.text().rope().unwrap(), "my one\n");
    assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
    assert!(!doc.keep_mine());
    assert_eq!(doc.compare_disk_text().unwrap(), "new\n");
    assert!(doc.keep_mine());
    assert!(!doc.check_overwrite());
    doc.save().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "my one\n");
    assert!(doc.can_save_quietly());
    fs::remove_dir_all(dir).unwrap();
}

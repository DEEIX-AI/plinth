//! 控制打开、确认、入队和写入的顺序。等长改写都恢复原修改时间。

use super::*;
use std::io::{Seek, SeekFrom};

const SIZE: usize = 17_280_000;

fn edited(name: &str, size: usize) -> (Document, PathBuf) {
    let path = scratch(name).join("note.txt");
    let mut bytes = b"one two\n".repeat(size.div_ceil(8));
    bytes.truncate(size);
    fs::write(&path, bytes).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert_eq!(doc.is_large(), size as u64 > LARGE_FILE);
    doc.execute(Command::Insert("mine ".into()), 10, 4);
    (doc, path)
}

fn change_middle(path: &Path, byte: u8, replace: bool) {
    let stamp = fs::metadata(path).unwrap().modified().unwrap();
    let swap = path.with_extension("swap");
    if replace {
        fs::copy(path, &swap).unwrap();
    }
    let mut file = fs::File::options()
        .write(true)
        .open(if replace { &swap } else { path })
        .unwrap();
    file.seek(SeekFrom::Start(file.metadata().unwrap().len() / 2))
        .unwrap();
    file.write_all(&[byte]).unwrap();
    file.set_modified(stamp).unwrap();
    drop(file);
    if replace {
        fs::rename(swap, path).unwrap();
    }
    assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), stamp);
}

fn assert_blocked(doc: &Document, path: &Path, expected: &[u8], result: io::Result<()>) {
    assert!(fs::read(path).unwrap() == expected, "覆盖了外部版本");
    assert!(result.is_err());
    assert!(doc.is_dirty() && doc.in_conflict() && !doc.can_save_quietly());
    assert_eq!(doc.text_range(0, 5).unwrap(), "mine ");
}

#[test]
#[cfg(unix)]
fn approval_does_not_follow_a_new_inode_with_identical_content_and_mtime() {
    let (mut doc, path) = edited("reviewed-identity", 32);
    fs::write(&path, b"outside\n").unwrap();
    assert!(doc.check_overwrite());
    assert!(doc.keep_mine());
    change_middle(&path, b'i', true);
    assert_eq!(fs::read(&path).unwrap(), b"outside\n");
    let result = doc.save();
    assert_blocked(&doc, &path, b"outside\n", result);
}

#[test]
fn a_changed_large_piece_source_cannot_be_exported_over_a_separate_file() {
    let (mut doc, path) = edited("changed-source", SIZE);
    let target = path.with_extension("copy");
    fs::write(&target, b"prior copy").unwrap();
    change_middle(&path, b'X', false);
    assert!(doc.save_as(target.clone()).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"prior copy");
    assert_eq!(doc.path.as_ref(), Some(&path));
    assert!(doc.is_dirty());
}

#[test]
fn replacing_a_large_file_before_enqueue_cannot_advance_the_baseline() {
    let (mut doc, path) = edited("large-replaced", SIZE);
    change_middle(&path, b'X', true);
    let expected = fs::read(&path).unwrap();
    let result = match doc.begin_save() {
        Ok(Some(job)) => doc.finish_save(job.run()),
        Ok(None) => panic!("大文件应在后台保存"),
        Err(e) => Err(e),
    };
    assert_blocked(&doc, &path, &expected, result);
}

#[test]
fn a_same_stamp_in_place_edit_after_enqueue_blocks_publication() {
    let (mut doc, path) = edited("large-queued", SIZE);
    let job = doc.begin_save().unwrap().unwrap();
    change_middle(&path, b'X', false);
    let expected = fs::read(&path).unwrap();
    let result = doc.finish_save(job.run());
    assert_blocked(&doc, &path, &expected, result);
}

#[test]
fn synchronous_save_checks_bytes_on_both_sides_of_the_large_file_threshold() {
    for size in [LARGE_FILE - 1, LARGE_FILE, LARGE_FILE + 1] {
        let (mut doc, path) = edited("large-boundary", size as usize);
        change_middle(&path, b'X', true);
        let expected = fs::read(&path).unwrap();
        let result = doc.save();
        assert_blocked(&doc, &path, &expected, result);
    }
}

#[test]
fn a_review_of_one_large_version_cannot_approve_another() {
    let (mut doc, path) = edited("large-review", SIZE);
    let other = path.with_extension("new");
    fs::write(&other, b"outside\n").unwrap();
    fs::rename(other, &path).unwrap();
    assert!(doc.check_overwrite());
    change_middle(&path, b'X', false);
    assert!(!doc.keep_mine());
    assert!(!doc.keep_mine());
    assert!(doc.is_dirty() && doc.in_conflict());
    assert_eq!(fs::read(&path).unwrap(), b"outsXde\n");
}

#[test]
fn an_accepted_overwrite_checks_the_reviewed_bytes_again_at_save() {
    for size in [32, SIZE] {
        let (mut doc, path) = edited("post-confirm", size);
        let other = path.with_extension("new");
        fs::write(&other, b"outside\n").unwrap();
        fs::rename(other, &path).unwrap();
        assert!(doc.check_overwrite());
        assert!(doc.keep_mine());
        change_middle(&path, b'X', false);
        let result = doc.save();
        assert_blocked(&doc, &path, b"outsXde\n", result);
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_transcoded_large_document_checks_original_bytes_not_the_utf8_scratch_file() {
    let path = scratch("legacy-race").join("note.txt");
    let codec = Encoding::Legacy(encoding_rs::GB18030);
    let line = codec.encode("中文边界𠀀𠀁\n").unwrap();
    fs::write(&path, line.repeat(LARGE_FILE as usize / line.len() + 1)).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert_eq!(doc.encoding, codec);
    doc.execute(Command::Insert("mine ".into()), 10, 4);
    let job = doc.begin_save().unwrap().unwrap();
    change_middle(&path, b'X', false);
    let expected = fs::read(&path).unwrap();
    let result = doc.finish_save(job.run());
    assert_blocked(&doc, &path, &expected, result);
}

#[test]
fn a_completed_background_save_must_not_adopt_someone_elses_later_bytes() {
    let (mut doc, path) = edited("large-receipt", SIZE);
    let done = doc.begin_save().unwrap().unwrap().run();
    change_middle(&path, b'X', true);
    let expected = fs::read(&path).unwrap();
    doc.finish_save(done).unwrap();
    doc.execute(Command::Insert("again ".into()), 10, 4);
    let result = doc.save();
    assert_blocked(&doc, &path, &expected, result);
}

#[test]
fn convergence_handed_success_requires_the_actual_encoded_output() {
    let (mut doc, path) = edited("handed-wrong-output", 32);
    let copy = path.with_extension("copy");
    let job = doc.begin_handed_save(&copy).unwrap();
    fs::write(&path, b"other").unwrap();
    let result = doc.finish_save(job.finish(Ok(())));
    assert!(result.is_err());
    assert!(doc.is_dirty() && doc.in_conflict());
    assert_eq!(fs::read(&path).unwrap(), b"other");
    assert_eq!(
        fs::read(&copy).unwrap(),
        doc.text().rope().unwrap().to_string().as_bytes()
    );
}

#[test]
fn convergence_handed_success_advances_only_the_saved_baseline() {
    let (mut doc, path) = edited("handed-new-base", 32);
    let copy = path.with_extension("copy");
    let job = doc.begin_handed_save(&copy).unwrap();
    doc.execute(Command::Insert("later ".into()), 10, 4);
    fs::copy(&copy, &path).unwrap();
    doc.finish_save(job.finish(Ok(()))).unwrap();
    assert!(doc.is_dirty());
    assert!(doc.can_save_quietly());
    doc.save().unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        doc.text().rope().unwrap().to_string()
    );
}

#[test]
fn convergence_handed_save_does_not_export_an_unreviewed_overwrite() {
    let (mut doc, path) = edited("handed-stale-base", 32);
    change_middle(&path, b'!', false);
    let copy = path.with_extension("copy");
    assert!(doc.begin_handed_save(&copy).is_err());
    assert!(!copy.exists());
    assert!(doc.is_dirty());
    assert_eq!(fs::read(&path).unwrap()[16], b'!');
}

#[test]
fn convergence_a_same_path_receipt_cannot_clean_another_document() {
    let (mut first, path) = edited("handed-owner", 32);
    let mut second = Document::open(DocumentId(2), path.clone()).unwrap();
    second.execute(Command::Insert("other ".into()), 10, 4);
    let copy = path.with_extension("copy");
    let job = first.begin_handed_save(&copy).unwrap();
    fs::copy(&copy, &path).unwrap();
    assert!(second.finish_save(job.finish(Ok(()))).is_err());
    assert!(second.is_dirty());
    assert_eq!(second.text_range(0, 6).unwrap(), "other ");
}

#[test]
fn convergence_delayed_receipt_cannot_rewind_an_already_saved_document() {
    let (mut doc, path) = edited("handed-stale-receipt", 32);
    let copy = path.with_extension("copy");
    let first = doc.begin_handed_save(&copy).unwrap();
    doc.execute(Command::Insert("later ".into()), 10, 4);
    let second = doc
        .begin_handed_save(&path.with_extension("second"))
        .unwrap();
    fs::copy(&copy, &path).unwrap();
    let late = first.finish(Ok(()));
    fs::copy(path.with_extension("second"), &path).unwrap();
    doc.finish_save(second.finish(Ok(()))).unwrap();
    assert!(doc.finish_save(late).is_err());
    assert!(!doc.is_dirty() && doc.can_save_quietly());
}

#[cfg(any(unix, windows))]
#[test]
fn review_batch_save_as_hard_link_cannot_bypass_an_open_conflict() {
    let (mut doc, path) = edited("save-as-same-inode", 32);
    let alias = path.with_extension("alias");
    fs::hard_link(&path, &alias).unwrap();
    fs::write(&path, "external").unwrap();
    assert!(doc.check_overwrite());
    let result = doc.save_as(alias.clone());
    assert_blocked(&doc, &path, b"external", result);
    assert_eq!(doc.path.as_ref(), Some(&path));
    assert_eq!(fs::read(alias).unwrap(), b"external");
}

#[cfg(any(unix, windows))]
#[test]
fn review_batch_export_and_handoff_cannot_stage_over_their_source() {
    for handed in [false, true] {
        let (mut doc, path) = edited(
            if handed {
                "handed-alias"
            } else {
                "export-alias"
            },
            32,
        );
        let alias = path.with_extension("alias");
        fs::hard_link(&path, &alias).unwrap();
        let before = fs::read(&path).unwrap();
        let result = if handed {
            doc.begin_handed_save(&alias).map(drop)
        } else {
            doc.write_copy(&alias)
        };
        assert_eq!(fs::read(path).unwrap(), before);
        assert!(result.is_err() && doc.is_dirty());
    }
}

#[test]
fn review_batch_confirmation_does_not_advance_the_saved_baseline() {
    let (mut doc, path) = edited("pending-base", 32);
    let base = doc.disk_version.clone();
    fs::write(&path, "external").unwrap();
    assert!(doc.check_overwrite() && doc.keep_mine());
    assert_eq!(doc.disk_version, base);
    assert!(doc.is_dirty());
    assert_eq!(fs::read(path).unwrap(), b"external");
}

#[test]
fn review_batch_another_edit_expires_the_authorized_overwrite() {
    let (mut doc, path) = edited("expired-edit", 32);
    fs::write(&path, "external").unwrap();
    assert!(doc.check_overwrite() && doc.keep_mine());
    doc.execute(Command::Insert("new ".into()), 10, 4);
    let result = doc.save();
    assert_blocked(&doc, &path, b"external", result);
}

#[test]
fn review_batch_failed_overwrite_cannot_retry_without_another_decision() {
    let (mut doc, path) = edited("expired-attempt", 32);
    fs::write(&path, "external").unwrap();
    assert!(doc.check_overwrite() && doc.keep_mine());
    let original = path.metadata().unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly).unwrap();
    let first = doc.save();
    fs::set_permissions(&path, original).unwrap();
    assert!(first.is_err());
    let retry = doc.save();
    assert_blocked(&doc, &path, b"external", retry);
    assert!(doc.keep_mine());
    doc.save().unwrap();
    assert!(!doc.in_conflict() && !doc.is_dirty());
}

#[test]
fn review_batch_background_receipt_preserves_the_reviewed_original_and_later_edit() {
    let (mut doc, path) = edited("overwrite-background", SIZE);
    let replacement = path.with_extension("replacement");
    let external = b"\xef\xbb\xbfother\r\n";
    fs::write(&replacement, external).unwrap();
    fs::rename(replacement, &path).unwrap();
    assert!(doc.check_overwrite() && doc.keep_mine());
    let job = doc.begin_save().unwrap().unwrap();
    doc.execute(Command::Insert("later ".into()), 10, 4);
    doc.finish_save(job.run()).unwrap();
    let saved = doc.take_recovery_copy().unwrap();
    saved.verify().unwrap();
    assert_eq!(fs::read(saved.path()).unwrap(), external);
    assert!(fs::read(&path).unwrap().starts_with(b"mine one"));
    assert_eq!(doc.text_range(0, 11).unwrap(), "mine later ");
    assert!(doc.is_dirty() && !doc.in_conflict());
}

#[cfg(unix)]
#[test]
fn review_batch_save_as_new_file_can_rescue_a_draft_with_an_unreachable_source() {
    let (mut doc, path) = edited("rescue-new-file", 32);
    let moved = path.with_extension("moved");
    let target = path.with_extension("new");
    // 原路径现在无法解析。全新目标不存在与它同一文件的可能。
    fs::rename(&path, &moved).unwrap();
    std::os::unix::fs::symlink(&path, &path).unwrap();
    doc.save_as(target.clone()).unwrap();
    assert_eq!(doc.path.as_ref(), Some(&target));
    assert!(!doc.is_dirty());
    assert_eq!(fs::read(moved).unwrap(), b"one two\n".repeat(4));
    assert_eq!(
        fs::read_to_string(target).unwrap(),
        format!("mine {}", "one two\n".repeat(4))
    );
}

#[cfg(unix)]
#[test]
fn review_batch_save_as_identity_error_expires_the_overwrite() {
    let (mut doc, path) = edited("failed-target-identity", 32);
    fs::write(&path, "external").unwrap();
    assert!(doc.check_overwrite() && doc.keep_mine());
    let target = path.with_extension("unresolvable");
    std::os::unix::fs::symlink(&target, &target).unwrap();
    assert!(doc.save_as(target).is_err());
    assert_eq!(doc.path.as_ref(), Some(&path));
    let result = doc.save();
    assert_blocked(&doc, &path, b"external", result);
}

#[test]
fn io_policy_background_receipt_does_not_consume_a_new_bom_request() {
    let (mut doc, path) = edited("format-pending", SIZE);
    let job = doc.begin_save().unwrap().unwrap();
    assert!(doc.set_save_encoding(Encoding::Utf8Bom));
    doc.finish_save(job.run()).unwrap();
    assert!(fs::read(&path).unwrap().starts_with(b"mine "));
    assert_eq!(doc.encoding, Encoding::Utf8Bom);
    assert!(doc.is_dirty());
    let latest = doc.begin_save().unwrap().unwrap().run();
    doc.finish_save(latest).unwrap();
    assert!(!doc.is_dirty());
    assert!(fs::read(&path).unwrap().starts_with(b"\xef\xbb\xbfmine "));
    assert_eq!(
        Document::open(DocumentId(2), path).unwrap().encoding,
        Encoding::Utf8Bom
    );
}

#[test]
fn io_policy_switching_back_uses_the_encoding_that_was_actually_written() {
    let (mut doc, path) = edited("format-cancel", 32);
    doc.save().unwrap();
    assert!(doc.set_save_encoding(Encoding::Utf8Bom));
    assert!(doc.is_dirty());
    assert!(doc.set_save_encoding(Encoding::Utf8));
    assert!(!doc.is_dirty());
    assert!(doc.set_save_encoding(Encoding::Utf8Bom));
    let copy = path.with_extension("handed");
    let job = doc.begin_handed_save(&copy).unwrap();
    assert!(doc.set_save_encoding(Encoding::Utf8));
    fs::copy(&copy, &path).unwrap();
    doc.finish_save(job.finish(Ok(()))).unwrap();
    assert!(doc.is_dirty());
    assert!(fs::read(&path).unwrap().starts_with(b"\xef\xbb\xbf"));
    assert!(doc.set_save_encoding(Encoding::Utf8Bom));
    assert!(!doc.is_dirty());
    assert!(doc.set_save_encoding(Encoding::Utf8));
    doc.save().unwrap();
    assert!(!doc.is_dirty());
    assert!(fs::read(path).unwrap().starts_with(b"mine "));
}

#[test]
fn io_policy_earlier_reread_cannot_cancel_a_later_save_encoding() {
    let (mut doc, path) = edited("format-reread", 32);
    doc.save().unwrap();
    let read = doc
        .begin_reopen_with_encoding(Encoding::Utf8)
        .unwrap()
        .read();
    assert!(doc.set_save_encoding(Encoding::Utf8Bom));
    assert!(!doc.finish_reopen_with_encoding(read).unwrap());
    assert_eq!(doc.encoding, Encoding::Utf8Bom);
    assert!(doc.is_dirty());
    assert!(fs::read(path).unwrap().starts_with(b"mine "));
}

#[test]
fn io_closeout_saved_text_survives_an_older_disk_take() {
    let (mut doc, path) = edited("take-before-save", 32);
    let read = doc.begin_take_disk_version().unwrap().read();
    doc.save().unwrap();
    assert_eq!(doc.finish_take_disk_version(read).unwrap(), None);
    assert_eq!(doc.text_range(0, 5).unwrap(), "mine ");
    assert!(!doc.is_dirty() && !doc.in_conflict());
    assert!(fs::read(path).unwrap().starts_with(b"mine "));
}

#[test]
fn io_closeout_saved_text_survives_an_older_encoding_read() {
    let (mut doc, path) = edited("encoding-before-save", 32);
    let read = doc
        .begin_reopen_with_encoding(Encoding::Utf8)
        .unwrap()
        .read();
    doc.save().unwrap();
    assert!(!doc.finish_reopen_with_encoding(read).unwrap());
    assert_eq!(doc.text_range(0, 5).unwrap(), "mine ");
    assert!(!doc.is_dirty() && !doc.in_conflict());
    assert!(fs::read(path).unwrap().starts_with(b"mine "));
}

#[test]
fn io_closeout_disk_take_preserves_new_encoding_without_text_edits() {
    let (mut doc, path) = edited("take-before-bom", 32);
    doc.save().unwrap();
    let read = doc.begin_take_disk_version().unwrap().read();
    assert!(doc.set_save_encoding(Encoding::Utf8Bom));
    assert_eq!(doc.finish_take_disk_version(read).unwrap(), None);
    assert_eq!(doc.encoding, Encoding::Utf8Bom);
    assert!(doc.is_dirty());
    doc.save().unwrap();
    assert!(fs::read(path).unwrap().starts_with(b"\xef\xbb\xbfmine "));
}

#[test]
fn io_closeout_explicit_reads_recheck_external_edits_before_installing() {
    let (mut doc, path) = edited("take-before-external", 32);
    doc.save().unwrap();
    let read = doc.begin_take_disk_version().unwrap().read();
    change_middle(&path, b'X', false);
    assert!(doc.finish_take_disk_version(read).is_err());
}

#[test]
fn io_closeout_encoding_read_rechecks_an_equal_length_external_edit() {
    let (mut doc, path) = edited("encoding-before-external", 32);
    doc.save().unwrap();
    let read = doc
        .begin_reopen_with_encoding(Encoding::Utf8)
        .unwrap()
        .read();
    change_middle(&path, b'Y', false);
    assert!(doc.finish_reopen_with_encoding(read).is_err());
    assert_eq!(fs::read(&path).unwrap()[18], b'Y');
    assert!(doc.take_disk_version().unwrap());
    assert_eq!(doc.text_range(18, 19).unwrap(), "Y");
}

#[test]
fn io_closeout_watcher_cannot_revert_a_completed_format_save() {
    let (mut doc, path) = edited("watch-before-bom", 32);
    doc.save().unwrap();
    let saved = fs::read(&path).unwrap();
    let stamp = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, b"temporary\n").unwrap();
    let crate::DiskSync::Reread(job) = doc.check_disk() else {
        panic!("expected a background read");
    };
    let read = job.read();
    fs::write(&path, saved).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(stamp)
        .unwrap();
    assert!(doc.set_save_encoding(Encoding::Utf8Bom));
    doc.save().unwrap();
    assert_eq!(doc.apply_reread(read).unwrap(), DiskChange::Unchanged);
    assert_eq!(doc.encoding, Encoding::Utf8Bom);
    assert_eq!(doc.text_range(0, 5).unwrap(), "mine ");
    assert!(!doc.is_dirty());
}

#[test]
fn editing_after_an_in_place_line_change_keeps_local_text_and_blocks_save() {
    let path = scratch("large-line-change").join("note.txt");
    let bytes = b"abcdefghij\n".repeat(SIZE / 11);
    fs::write(&path, &bytes).unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert!(doc.is_large());
    let mut file = fs::File::options().write(true).open(&path).unwrap();
    let stamp = file.metadata().unwrap().modified().unwrap();
    // Near EOF the remaining piece has one indexed newline. Split it off
    // before changing the file, then continue typing inside the same piece.
    let end = bytes.len() - 11;
    doc.selection = Selection::point(end);
    doc.execute(Command::Insert("mine ".into()), 10, 4);
    file.seek(SeekFrom::Start(end as u64)).unwrap();
    file.write_all(b"0\n2\n4\n6789").unwrap();
    file.set_modified(stamp).unwrap();
    drop(file);
    doc.selection = Selection::point(end + 5 + 6);
    doc.execute(Command::Insert("Z".into()), 10, 4);
    let external = fs::read(&path).unwrap();
    assert!(doc.save().is_err());
    assert!(doc.is_dirty() && doc.in_conflict() && !doc.can_save_quietly());
    assert_eq!(doc.text_range(end, end + 5).unwrap(), "mine ");
    assert_eq!(doc.text_range(end + 11, end + 12).unwrap(), "Z");
    assert!(fs::read(path).unwrap() == external);
}

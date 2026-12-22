//! 文件短暂不可读和冲突副本写入都不应改变原文档的提交状态。
use super::*;

fn edited(tag: &str) -> (Document, PathBuf) {
    let path = scratch(tag).join("note.md");
    fs::write(&path, "base").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    doc.execute(Command::Insert("mine ".into()), 10, 4);
    (doc, path)
}

#[test]
fn recreate_losing_to_another_writer_returns_to_conflict_with_the_draft_intact() {
    let (mut doc, note) = edited("io-recreate-conflict");
    fs::remove_file(&note).unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Deleted);
    fs::write(&note, b"new owner").unwrap();
    assert!(doc.recreate().is_err());
    assert_eq!(fs::read(&note).unwrap(), b"new owner");
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "mine base");
    assert!(doc.is_dirty() && doc.in_conflict());
    assert!(!doc.is_deleted_on_disk());
}

#[test]
fn denied_offline_or_placeholder_is_never_a_deletion_or_a_content_change() {
    use crate::{DiskCheck, DiskSync};
    let (mut doc, path) = edited("io-inaccessible");
    let mut info = plinth_backend::fs::metadata(&path).unwrap();
    info.cloud_placeholder = true;
    for found in [
        Err(io::ErrorKind::PermissionDenied.into()),
        Err(io::ErrorKind::NotConnected.into()),
        Ok(info),
    ] {
        doc.set_disk_deleted(true);
        let check = DiskCheck::read(&path, found, doc.disk_probe());
        assert!(matches!(
            doc.apply_disk_check(check),
            DiskSync::Unavailable(_)
        ));
        assert!(!doc.is_deleted_on_disk() && !doc.in_conflict());
        assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "mine base");
    }
    doc.save().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"mine base");
}

#[test]
fn an_append_after_a_middle_rewrite_reloads_the_actual_prefix() {
    for size in [1_152_000usize, (1 << 20) - 1, 1 << 20, (1 << 20) + 1] {
        let path = scratch(&format!("io-append-{size}")).join("events.log");
        let mut bytes = b"one two\n".repeat(size.div_ceil(8));
        bytes.truncate(size);
        fs::write(&path, &bytes).unwrap();
        let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
        bytes[size / 2] = b'X';
        bytes.extend_from_slice(b"new tail\n");
        fs::write(&path, &bytes).unwrap();
        let change = doc.sync_with_disk().unwrap();
        assert_eq!(
            doc.text_range(size / 2, size / 2 + 1).unwrap(),
            "X",
            "size = {size}"
        );
        assert_eq!(change, DiskChange::Reloaded);
        assert!(doc.text_range(0, usize::MAX).unwrap().as_bytes() == bytes);
        assert!(doc.can_save_quietly());
        fs::File::options()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"last\n")
            .unwrap();
        assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Appended);
        assert!(
            doc.text_range(0, usize::MAX)
                .unwrap()
                .ends_with("new tail\nlast\n")
        );
        assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Unchanged);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}

#[test]
fn replacing_a_bom_with_text_and_appending_changes_the_encoding() {
    let path = scratch("io-append-bom").join("events.txt");
    fs::write(&path, "\u{feff}old\n").unwrap();
    let mut doc = Document::open(DocumentId(1), path.clone()).unwrap();
    assert_eq!(doc.encoding, Encoding::Utf8Bom);
    fs::write(&path, "newold\nnext\n").unwrap();
    doc.sync_with_disk().unwrap();
    assert_eq!(doc.encoding, Encoding::Utf8);
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "newold\nnext\n");
    assert!(doc.can_save_quietly());
}

#[test]
fn timestamp_only_change_keeps_the_draft_and_its_original_history() {
    let (mut doc, path) = edited("io-stamp-only");
    let stamp = path.metadata().unwrap().modified().unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(stamp + std::time::Duration::from_secs(10))
        .unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Unchanged);
    assert!(doc.is_dirty() && !doc.in_conflict() && doc.can_save_quietly());
    doc.execute(Command::Undo, 10, 4);
    assert!(!doc.is_dirty());
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "base");
}

#[test]
fn directory_in_place_of_regular_file_is_unavailable_and_can_recover() {
    let (mut doc, note) = edited("io-replaced-directory");
    let away = note.with_extension("away");
    fs::rename(&note, &away).unwrap();
    fs::create_dir(&note).unwrap();
    assert!(matches!(doc.sync_with_disk(), Err(OpenError::Io(_))));
    assert!(!doc.is_deleted_on_disk() && !doc.in_conflict());
    assert!(doc.save().is_err());
    assert!(note.is_dir());
    fs::remove_dir(&note).unwrap();
    fs::rename(&away, &note).unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Unchanged);
    doc.save().unwrap();
    assert_eq!(fs::read(&note).unwrap(), b"mine base");
}

#[cfg(unix)]
#[test]
fn dangling_link_is_not_a_missing_file_or_a_recreation_target() {
    let (mut doc, note) = edited("io-dangling");
    let missing = note.with_extension("elsewhere");
    fs::remove_file(&note).unwrap();
    std::os::unix::fs::symlink(&missing, &note).unwrap();
    assert!(doc.sync_with_disk().is_err());
    assert!(!doc.deleted_on_disk() && !doc.is_deleted_on_disk());
    assert!(doc.save().is_err());
    assert!(note.is_symlink() && !missing.exists());
    assert!(doc.is_dirty());
}

#[cfg(unix)]
#[test]
fn access_error_during_manual_save_does_not_pin_a_phantom_conflict() {
    let (mut doc, note) = edited("io-loop-save");
    let away = note.with_extension("away");
    fs::rename(&note, &away).unwrap();
    std::os::unix::fs::symlink(&note, &note).unwrap();
    assert!(!doc.check_overwrite());
    assert!(doc.save().is_err());
    assert!(!doc.is_deleted_on_disk() && !doc.in_conflict());
    fs::remove_file(&note).unwrap();
    fs::rename(&away, &note).unwrap();
    doc.sync_with_disk().unwrap();
    doc.save().unwrap();
    assert_eq!(fs::read(&note).unwrap(), b"mine base");
}

#[test]
fn late_competing_copy_is_never_overwritten() {
    let (doc, note) = edited("io-competing-copy");
    let copy = note.with_extension("conflict.md");
    assert!(!copy.exists());
    fs::write(&copy, "competitor").unwrap();
    let result = doc.create_copy(&copy);
    assert_eq!(fs::read(&copy).unwrap(), b"competitor");
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&note).unwrap(), b"base");
    assert!(doc.is_dirty());
}

#[cfg(unix)]
#[test]
fn a_competing_symlink_never_redirects_the_conflict_copy() {
    let (doc, note) = edited("io-competing-link");
    let copy = note.with_extension("conflict.md");
    std::os::unix::fs::symlink(&note, &copy).unwrap();
    let result = doc.create_copy(&copy);
    assert_eq!(fs::read(&note).unwrap(), b"base");
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert!(copy.is_symlink());
    assert!(doc.is_dirty());
}

#[test]
fn lossy_external_bytes_do_not_replace_a_clean_readable_buffer() {
    let (mut doc, note) = edited("io-reread-lossy");
    doc.save().unwrap();
    let mut bytes = "中文中文中文中文中文".as_bytes().to_vec();
    bytes.push(0xff);
    fs::write(&note, &bytes).unwrap();
    assert!(doc.sync_with_disk().is_err());
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "mine base");
    assert_eq!(fs::read(&note).unwrap(), bytes);
    fs::write(&note, "recovered").unwrap();
    assert_eq!(doc.sync_with_disk().unwrap(), DiskChange::Reloaded);
    assert_eq!(doc.text_range(0, usize::MAX).unwrap(), "recovered");
}

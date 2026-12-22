//! 改动文件系统的操作：结果与 `std::fs` 一致。

use std::path::PathBuf;

use super::*;

fn scratch(name: &str) -> PathBuf {
    crate::test_scratch("plinth-backend-change", name)
}

#[test]
fn folders_and_files_are_created_renamed_copied_and_removed() {
    let dir = scratch("basic");
    assert!(create_dir(dir.join("a/b")).is_err(), "上级目录不存在");
    create_dir_all(dir.join("a/b")).unwrap();
    create_dir_all(dir.join("a/b")).unwrap();
    create_dir(dir.join("a/c")).unwrap();

    let file = dir.join("a/b/note.txt");
    create_new(&file, b"one").unwrap();
    // 已有条目时不覆盖，内容不变。
    let error = create_new(&file, b"two").unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&file).unwrap(), b"one");

    write(&file, "three").unwrap();
    let moved = dir.join("a/c/moved.txt");
    rename(&file, &moved).unwrap();
    assert!(!file.exists());
    assert_eq!(copy(&moved, &file).unwrap(), 5);
    assert_eq!(std::fs::read(&file).unwrap(), b"three");
    remove_file(&moved).unwrap();
    assert!(!moved.exists() && remove_file(&moved).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn links_are_copied_as_links_to_the_same_target() {
    let dir = scratch("links");
    std::fs::write(dir.join("target.txt"), "x").unwrap();
    // 相对的目标原样保留；指向不存在目标的链接同样可以复制。
    std::os::unix::fs::symlink("target.txt", dir.join("link")).unwrap();
    std::os::unix::fs::symlink("gone", dir.join("dangling")).unwrap();

    copy_symlink(dir.join("link"), dir.join("copy")).unwrap();
    copy_symlink(dir.join("dangling"), dir.join("copy2")).unwrap();
    assert_eq!(
        std::fs::read_link(dir.join("copy")).unwrap(),
        PathBuf::from("target.txt")
    );
    assert_eq!(
        std::fs::read_link(dir.join("copy2")).unwrap(),
        PathBuf::from("gone")
    );
    assert!(copy_symlink(dir.join("target.txt"), dir.join("copy3")).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn exclusive_move_preserves_late_files_directories_and_dangling_links() {
    let dir = scratch("exclusive-move");
    create_dir_all(&dir).unwrap();
    let source = dir.join("source");
    let dest = dir.join("destination");
    create_new(&source, b"source").unwrap();
    assert!(!dest.exists());
    create_new(&dest, b"late").unwrap();
    assert_eq!(
        rename_no_replace(&source, &dest).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read(&dest).unwrap(), b"late");
    assert_eq!(std::fs::read(&source).unwrap(), b"source");
    remove_file(&dest).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("missing", &dest).unwrap();
        assert!(rename_no_replace(&source, &dest).is_err());
        assert!(dest.is_symlink());
        remove_file(&dest).unwrap();
    }
    rename_no_replace(&source, &dest).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"source");
    create_dir(&source).unwrap();
    let other = dir.join("other");
    create_dir(&other).unwrap();
    assert!(rename_no_replace(&source, &other).is_err());
    assert!(source.is_dir() && other.is_dir());
    remove_all(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn exclusive_move_handles_long_recovery_paths_without_overwriting() {
    let root = scratch("long-move");
    let dir = root
        .join("recovery")
        .join("a".repeat(64))
        .join("b".repeat(64));
    create_dir_all(&dir).unwrap();
    let source = dir.join(format!("{}.tmp", "c".repeat(135)));
    let dest = dir.join(format!("{}.md", "稿".repeat(135)));
    create_new(&source, b"draft").unwrap();
    create_new(&dest, b"existing").unwrap();
    assert_eq!(
        rename_no_replace(&source, &dest).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read(&source).unwrap(), b"draft");
    assert_eq!(std::fs::read(&dest).unwrap(), b"existing");
    let available = dest.with_extension("txt");
    rename_no_replace(&source, &available).unwrap();
    assert!(!source.exists());
    assert_eq!(std::fs::read(&available).unwrap(), b"draft");
}

#[cfg(windows)]
#[test]
fn exclusive_move_extends_unc_once_and_rejects_nul() {
    let tail = "folder\\".repeat(40);
    let plain = format!(r"\\server\share\{tail}note.md");
    let extended = format!(r"\\?\UNC\server\share\{tail}note.md");
    let expected: Vec<_> = extended.encode_utf16().chain([0]).collect();
    assert_eq!(move_path(Path::new(&plain)).unwrap(), expected);
    assert_eq!(move_path(Path::new(&extended)).unwrap(), expected);
    assert!(move_path(Path::new("file\0name")).is_err());
}

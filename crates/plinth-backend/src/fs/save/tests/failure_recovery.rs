//! 在最终检查时损坏恢复副本，原件的两个名字仍应读到原始字节。
use super::*;
use std::fs;

const ORIGINAL: &[u8] = b"\xef\xbb\xbfold\r\n\xff";

fn with_recovery_copy(name: &str, fault: impl Fn(&Path)) -> (PathBuf, Result<Metadata, SaveError>) {
    let dir = scratch(name);
    let path = dir.join("note.md");
    fs::write(&path, ORIGINAL).unwrap();
    fs::hard_link(&path, dir.join("alias.md")).unwrap();
    let before = |_: &Path| {
        let backup = names(&dir)
            .into_iter()
            .find(|n| n.ends_with(".bak"))
            .unwrap();
        let file = dir.join(backup);
        assert_eq!(fs::read(&file).unwrap(), ORIGINAL);
        fault(&file);
        Ok(())
    };
    let options = SaveOptions {
        before_publish: Some(&before),
        ..in_memory()
    };
    let result = save(path, &options, |out| out.write_all(b"replacement"));
    for file in ["alias.md", "note.md"] {
        assert_eq!(fs::read(dir.join(file)).unwrap(), ORIGINAL);
    }
    (dir, result)
}

#[test]
fn in_place_requires_an_intact_copy_even_after_the_final_callback() {
    let (_, result) = with_recovery_copy("corrupt-copy", |copy| {
        let mut bytes = ORIGINAL.to_vec();
        bytes[4] ^= 1;
        fs::write(copy, bytes).unwrap();
    });
    assert!(result.is_err());
}

#[test]
fn a_missing_copy_blocks_in_place_save() {
    let (_, result) = with_recovery_copy("lost-copy", |copy| fs::remove_file(copy).unwrap());
    assert!(result.is_err());
}

#[test]
fn a_replacement_at_the_copy_path_must_not_be_removed() {
    let (dir, result) = with_recovery_copy("replaced-copy", |copy| {
        fs::rename(copy, copy.with_extension("moved")).unwrap();
        fs::write(copy, b"someone else's file").unwrap();
    });
    assert!(result.is_err());
    let other = names(&dir)
        .into_iter()
        .find(|n| n.ends_with(".bak"))
        .unwrap();
    assert_eq!(fs::read(dir.join(other)).unwrap(), b"someone else's file");
}

#[test]
fn failure_before_atomic_replace_preserves_the_original_and_cleans_up() {
    let dir = scratch("failed-stage");
    let path = dir.join("note.md");
    fs::write(&path, ORIGINAL).unwrap();
    let options = SaveOptions {
        before_replace: Some(&|_, tmp| {
            assert_eq!(fs::read(tmp)?, b"replacement");
            Err(io::ErrorKind::StorageFull.into())
        }),
        ..in_memory()
    };
    let result = save(&path, &options, |out| out.write_all(b"replacement"));
    assert!(matches!(result, Err(SaveError::Io(e)) if e.kind() == io::ErrorKind::StorageFull));
    assert_eq!(fs::read(path).unwrap(), ORIGINAL);
    assert_eq!(names(&dir), ["note.md"]);
}

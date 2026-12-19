use std::fs;
use std::io;

use super::*;
use crate::test_util::scratch;

#[test]
fn a_cancelled_copy_leaves_nothing_behind() {
    let dir = scratch("copying-cancel");
    fs::create_dir(dir.join("kit")).unwrap();
    fs::write(dir.join("kit/b.txt"), "abc").unwrap();
    let copying = Copying::default();
    copying.cancel();
    let links: Links = |from, to| plinth_backend::fs::copy_symlink(from, to);

    let error = copy_item(&dir.join("kit"), &dir.join("kit2"), links, &copying).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(!dir.join("kit2").exists());
    // 取消不影响源。
    assert!(dir.join("kit/b.txt").exists());
}

#[test]
fn copy_never_overwrites_or_cleans_up_a_late_arrival() {
    let dir = scratch("late-copy");
    let from = dir.join("source");
    let to = dir.join("target");
    fs::write(&from, "source").unwrap();
    for cancel in [false, true] {
        let copying = Copying::default();
        let error = copy_checked(&from, &to, copy_symlink, &copying, |_| {
            fs::write(&to, "late")?;
            if cancel {
                copying.cancel();
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(
            error.kind(),
            if cancel {
                io::ErrorKind::Interrupted
            } else {
                io::ErrorKind::AlreadyExists
            }
        );
        assert_eq!(fs::read(&from).unwrap(), b"source");
        assert_eq!(fs::read(&to).unwrap(), b"late");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_file(&to).unwrap();
    }
}

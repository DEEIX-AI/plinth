//! `install` 的测试：判断应用是否位于「应用程序」文件夹。

use super::*;

#[test]
fn applications_folders_include_the_user_one_and_subfolders() {
    let home = Path::new("/Users/me");
    for inside in [
        "/Applications/plinth.app",
        "/Applications/Utilities/plinth.app",
        "/Users/me/Applications/plinth.app",
    ] {
        assert!(
            inside_applications(Path::new(inside), Some(home)),
            "{inside}"
        );
    }
    for outside in [
        "/Users/me/Downloads/plinth.app",
        "/Volumes/plinth/plinth.app",
        "/ApplicationsOld/plinth.app",
        "/Users/other/Applications/plinth.app",
    ] {
        assert!(
            !inside_applications(Path::new(outside), Some(home)),
            "{outside}"
        );
    }
}

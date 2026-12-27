//! `shells` 的测试：Unix 和 Windows 上列出哪些 shell、顺序，WSL 列表的解析，程序名的取法。

use super::*;

#[test]
fn helper_paths_follow_the_platform_encoding_for_non_utf8_bytes() {
    let raw = b"dir/\xff";
    let path = bytes_path(raw);
    #[cfg(unix)]
    assert_eq!(os_bytes(path.as_os_str()), raw);
    #[cfg(not(unix))]
    assert_eq!(path, PathBuf::from("dir/\u{fffd}"));
}

fn names(shells: &[ShellChoice]) -> Vec<&str> {
    shells.iter().map(|shell| shell.name.as_str()).collect()
}

#[test]
fn unix_lists_what_exists_with_the_default_first() {
    let list = "# 注释\n/bin/bash\n/bin/csh\n/bin/sh\n/bin/zsh\n/usr/bin/bash\n";
    let exists = |path: &str| ["/bin/bash", "/bin/zsh", "/usr/bin/bash"].contains(&path);

    let shells = unix_shells(list, Some("/bin/bash"), exists);
    assert_eq!(names(&shells), ["bash", "zsh"]);
    assert_eq!(shells[0].command, "/bin/bash");

    // 没有默认 shell 时按固定顺序；同名只留第一个。
    let shells = unix_shells(list, None, exists);
    assert_eq!(names(&shells), ["zsh", "bash"]);
    assert_eq!(shells[1].command, "/bin/bash");
}

//! 在 `PATH` 中查找程序的测试：只考虑绝对路径的目录、Windows 上按 `PATHEXT` 补扩展名。

use super::*;
use crate::test_util::scratch;

/// 在 `dir` 里写一个模拟外部命令的 `#!/bin/sh` 脚本。
fn fake_tool(dir: &Path, name: &str, body: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    plinth_backend::testing::write_script(&path, &format!("#!/bin/sh\n{body}\n"));
    path
}

// 用不带扩展名的脚本冒充工具；Windows 上程序要带 PATHEXT 中的扩展名
#[test]
fn programs_are_found_in_absolute_path_directories() {
    let root = scratch("find-in-path");
    let tool = fake_tool(&root.join("bin"), "prettier", "cat");
    let path = std::env::join_paths([root.join("nope"), root.join("bin")]).unwrap();
    assert_eq!(find_in_path("prettier", Some(&path)), Some(tool.clone()));
    assert!(find_in_path("jq", Some(&path)).is_none());
    assert!(find_in_path("prettier", None).is_none());
    // 相对路径的目录不算：其含义随当前目录而变。
    assert!(find_in_path("prettier", Some(OsStr::new("bin"))).is_none());

    // `Shell::find` 在给定环境的 `PATH` 里找，不运行登录 shell。
    let shell = Shell::with_vars(vec![("PATH".into(), path)]);
    assert!(shell.is_ready());
    assert_eq!(shell.find("prettier"), Some(tool));
    assert_eq!(shell.find("jq"), None);
    assert_eq!(Shell::with_vars(Vec::new()).find("prettier"), None);
}

#[test]
fn plugin_capture_accepts_only_complete_successful_text() {
    let root = scratch("plugin-output");
    let invoke = |name, script| {
        capture_background(
            &mut Command::new(fake_tool(&root, name, script)),
            b"raw\n".to_vec(),
            &Cancel::default(),
        )
    };
    assert_eq!(invoke("copy", "cat").unwrap(), "raw\n");
    assert!(
        invoke("fail", "cat; echo failed >&2; exit 1")
            .unwrap_err()
            .contains("failed")
    );
    assert!(invoke("invalid", r"printf '\377'").is_err());
    assert!(invoke("binary", r"printf 'a\000b'").is_err());
    let cancel = Cancel::default();
    cancel.cancel();
    let marker = root.join("ran");
    let mut cmd = Command::new(fake_tool(&root, "cancelled", r#"touch "$1""#));
    cmd.arg(&marker);
    assert!(capture_background(&mut cmd, Vec::new(), &cancel).is_err());
    assert!(!marker.exists());
}

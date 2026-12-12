//! 命令行参数的测试：选项、`--` 之后的参数、`文件:行[:列]` 的拆分与用法。

use super::*;

fn args(list: &[&str]) -> Result<Args, String> {
    parse(list.iter().map(OsString::from))
}

fn at(path: &str, line: Option<usize>, col: Option<usize>) -> Target {
    Target {
        path: PathBuf::from(path),
        line,
        col,
    }
}

#[test]
fn files_lines_and_options() {
    assert_eq!(args(&[]).unwrap(), Args::default());
    let parsed = args(&["-w", "/no/such/a.rs:12", "/no/such/b.rs:3:7", "c"]).unwrap();
    assert!(parsed.wait && !parsed.stdin && parsed.one_off());
    assert_eq!(
        parsed.targets,
        [
            at("/no/such/a.rs", Some(11), None),
            at("/no/such/b.rs", Some(2), Some(6)),
            at("c", None, None),
        ]
    );
    assert!(args(&["-"]).unwrap().stdin);
    // 另开一个进程不是临时打开：仍然恢复现场、记录最近列表。
    let parsed = args(&["-n", "."]).unwrap();
    assert!(parsed.new_instance && !parsed.one_off());
    assert_eq!(parsed.targets, [at(".", None, None)]);
    assert!(args(&["--new-instance"]).unwrap().new_instance);
    // `--` 之后的参数都按文件处理，包括 `-x`。
    assert_eq!(args(&["--", "-x"]).unwrap().targets, [at("-x", None, None)]);
    // 行号为 0、行号不是数字、冒号前的路径为空时，不拆分。
    assert_eq!(args(&["a:0"]).unwrap().targets, [at("a:0", None, None)]);
    assert_eq!(args(&["a:b"]).unwrap().targets, [at("a:b", None, None)]);
    assert_eq!(args(&[":3"]).unwrap().targets, [at(":3", None, None)]);
}

/// `plinth://file/<绝对路径>[:行[:列]]` 链接：百分号编码解码，忽略查询和片段，Windows 盘符路径去掉
/// 开头的斜杠；没有盘符的 Windows 路径、编码不完整的链接报错，不当作文件名。
#[test]
fn plinth_links_open_files_at_a_line() {
    // 绝对路径：Windows 上带盘符，链接写作 `plinth://file/C:/…`。
    let (url, dir) = if cfg!(windows) {
        ("plinth://file/C:/no/such", "C:/no/such")
    } else {
        ("plinth://file/no/such", "/no/such")
    };
    assert_eq!(
        link(&format!("{url}/a%20b.rs:12:3?windowId=1#x")),
        Some(at(&format!("{dir}/a b.rs"), Some(11), Some(2)))
    );
    let upper = url.replacen("plinth", "PLINTH", 1);
    assert_eq!(
        link(&format!("{upper}/dir")),
        Some(at(&format!("{dir}/dir"), None, None))
    );
    if cfg!(windows) {
        assert_eq!(link("plinth://file/no/drive"), None);
    }
    for bad in [
        "plinth://file".to_owned(),
        "plinth://open/no/such/a.rs".to_owned(),
        format!("{url}/%e4"),
        format!("{url}/%zz"),
        "vscode://file/no/such/a.rs".to_owned(),
    ] {
        assert_eq!(link(&bad), None, "{bad}");
    }
    let parsed = args(&[&format!("{url}/a.rs:2")]).unwrap();
    assert_eq!(parsed.targets, [at(&format!("{dir}/a.rs"), Some(1), None)]);
    assert!(args(&[&format!("{url}/%zz")]).is_err());
}

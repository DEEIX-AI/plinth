//! 登录 shell 环境的测试：只取两个标记之间的内容、丢弃 shell 自身的状态变量，以及超时与
//! 缺少标记时的失败。

use super::*;

#[test]
fn only_what_is_between_the_markers_counts() {
    let output = format!(
        "Welcome!\n{MARKER}PATH=/opt/homebrew/bin:/usr/bin\0LANG=zh_CN.UTF-8\0\
             MULTI=a\nb\0PWD=/tmp\0SHLVL=2\0=broken\0{MARKER}bye\n"
    );
    let vars = parse(output.as_bytes()).unwrap();
    let get = |name: &str| {
        vars.iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.to_string_lossy().into_owned())
    };
    assert_eq!(get("PATH").as_deref(), Some("/opt/homebrew/bin:/usr/bin"));
    assert_eq!(get("LANG").as_deref(), Some("zh_CN.UTF-8"));
    // 值中含换行不会被拆错；shell 自身的状态变量被排除。
    assert_eq!(get("MULTI").as_deref(), Some("a\nb"));
    assert_eq!((get("PWD"), get("SHLVL")), (None, None));
    assert_eq!(vars.len(), 3);

    assert!(parse(b"no markers").is_none());
    assert!(
        parse(format!("{MARKER}A=1\0{MARKER}").as_bytes()).is_none(),
        "没有 PATH 不算数"
    );
}

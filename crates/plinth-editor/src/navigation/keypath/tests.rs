//! 键路径的测试：JSON、YAML、TOML 的路径计算，以及从记录点继续扫描时结果与从头扫描相同。

use super::*;
use ropey::Rope;

/// 返回 `text` 中 `|` 所在位置（不计入文档内容）的键路径文本。
fn path(language: &str, text: &str) -> String {
    let pos = text.chars().position(|c| c == '|').unwrap();
    let rope = Rope::from_str(&text.replacen('|', "", 1));
    format(&key_path(&rope, language, pos))
}

#[test]
fn json_paths_count_open_objects_and_arrays() {
    let doc = r#"{
  "name": "x",
  "dependencies": {
    "serde": { "version": "1|.0" }
  },
  "files": ["a", "b", {"path": "c|"}],
  "a.b": {"x y": 1|}
}"#;
    let cases: Vec<&str> = doc.split('|').collect();
    assert_eq!(cases.len(), 4);
    let first = format!("{}|{}", cases[0], cases[1..].join(""));
    assert_eq!(path("json", &first), "dependencies.serde.version");
    let second = format!("{}{}|{}", cases[0], cases[1], cases[2..].join(""));
    assert_eq!(path("json", &second), "files[2].path");
    let third = format!("{}{}{}|{}", cases[0], cases[1], cases[2], cases[3]);
    assert_eq!(path("json", &third), "[\"a.b\"][\"x y\"]");

    // 光标位于键上：该键计入路径。注释和字符串内的括号、引号不参与计数。
    assert_eq!(path("json", "{\"a\": {\"b|\": 1}}"), "a.b");
    assert_eq!(
        path(
            "json",
            "{\n // { [\n \"s\": \"}\\\"]\", /* ] */ \"k\": [1, 2, |3]}"
        ),
        "k[2]"
    );
    // 逗号之后、下一个键之前：位于对象内，但不在任何键内。
    assert_eq!(path("json", "{\"a\": {\"b\": 1, |}}"), "a");
    assert_eq!(path("json", "|{}"), "");
}

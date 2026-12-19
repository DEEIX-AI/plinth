//! Share the host message allowlist between catalog tests and the translation export.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// 源代码中的一次 `t!` 或 `trusted!` 调用：消息 id、传入的参数名和所在位置。
struct Call {
    id: String,
    args: BTreeSet<String>,
    at: String,
    trusted: bool,
}

/// 收集 `dir` 下各 `.rs` 文件中的 `t!` 调用。
fn calls_in(dir: &Path, calls: &mut Vec<Call>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            calls_in(&path, calls);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let source = std::fs::read_to_string(&path).unwrap();
            for (start, _) in source.match_indices("!(") {
                let prefix = &source[..start];
                let Some(before_macro) = prefix
                    .strip_suffix("trusted")
                    .or_else(|| prefix.strip_suffix('t'))
                else {
                    continue;
                };
                let offset = before_macro.len();
                // 排除名称以 `t` 结尾的其他宏（如 `print!`、`assert!`）和字符串中的 `t!(`。
                let before = source[..offset].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '"') {
                    continue;
                }
                // 排除注释和文档中的示例。
                let line_start = source[..offset].rfind('\n').map_or(0, |i| i + 1);
                if source[line_start..offset].trim_start().starts_with("//") {
                    continue;
                }
                let line = source[..offset].matches('\n').count() + 1;
                let at = format!("{}:{line}", path.display());
                // 宏的参数可以换行书写，id 之前允许空白。
                let Some(rest) = source[start + 2..].trim_start().strip_prefix('"') else {
                    continue;
                };
                calls.push(parse_call(rest, at, prefix.ends_with("trusted")));
            }
        }
    }
}

/// 解析 `t!(` 和 id 的左引号之后的文本 `rest`：消息 id，以及最外层逗号之后的 `名称 =` 参数。
fn parse_call(rest: &str, at: String, trusted: bool) -> Call {
    let end = rest.find('"').unwrap();
    let id = rest[..end].to_owned();
    let mut args = BTreeSet::new();
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    let mut segment_start = None;
    for (i, c) in rest[end + 1..].char_indices() {
        let i = end + 1 + i;
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => break,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => segment_start = Some(i + 1),
            '=' if depth == 0 => {
                if let Some(start) = segment_start.take() {
                    args.insert(rest[start..i].trim().to_owned());
                }
            }
            _ => {}
        }
    }
    Call {
        id,
        args,
        at,
        trusted,
    }
}

pub(super) fn check(
    crates: &Path,
    catalog: &BTreeMap<String, BTreeSet<String>>,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut calls = Vec::new();
    for entry in std::fs::read_dir(crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            calls_in(&src, &mut calls);
        }
    }
    let mut used = BTreeSet::new();
    for call in &calls {
        let mut vars = catalog
            .get(&call.id)
            .unwrap_or_else(|| panic!("{}：语言包中没有消息 {}", call.at, call.id))
            .clone();
        // `$platform` 由查找时自动带上（`PLATFORM`），调用处不传。
        vars.remove("platform");
        assert_eq!(call.args, vars, "{}：{} 的参数", call.at, call.id);
        used.insert(call.id.clone());
    }
    let translatable = calls
        .into_iter()
        .filter(|c| !c.trusted)
        .map(|c| c.id)
        .collect();
    (used, translatable)
}

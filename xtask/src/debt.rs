//! 结构性债务基线统计与校验（`cargo xtask debt [--check | --update]`）。
//!
//! 统计对象集中在 `crates/plinth-app`：命中表非 `HitMap` 字段数、`UserEvent` 顶层与裸
//! `bool` 变体数、`view/` 下的 `let_underscore_must_use` 标注与 `&mut App` 函数签名、
//! `too_many_arguments` 抑制数、`cfg(not(target_arch = "wasm32"))` 标注数，以及超过 300 行的
//! 非测试函数数。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::root;

/// 仓库内提交的债务基线文件路径（相对 workspace 根目录）。
const BASELINE_FILE: &str = "xtask/debt-baseline.json";

/// `plinth-app` 的结构性债务指标快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebtMetrics {
    /// `struct Hits` 中类型不含 `HitMap` 的字段数。
    pub hits_non_hitmap_fields: usize,
    /// `enum UserEvent` 的顶层变体数。
    pub user_event_top_variants: usize,
    /// `enum UserEvent` 中带裸 `bool` 字段的变体数（不含泛型参数如 `Sender<bool>`）。
    pub user_event_bare_bool_variants: usize,
    /// `view/` 中 `expect(clippy::let_underscore_must_use` 的出现次数。
    pub view_let_underscore_expects: usize,
    /// `view/` 中首个形参为 `app: &mut App` 的函数数。
    pub view_mut_app_fns: usize,
    /// `plinth-app/src` 中 `allow/expect(clippy::too_many_arguments` 的出现次数。
    pub too_many_arguments_allows: usize,
    /// `plinth-app/src` 中 `cfg(not(target_arch = "wasm32"))` 的出现次数。
    pub not_wasm32_cfgs: usize,
    /// `plinth-app/src` 中超过 300 行的非测试函数数。
    pub functions_over_300_lines: usize,
}

impl DebtMetrics {
    fn entries(&self) -> [(&'static str, usize); 8] {
        [
            ("hits_non_hitmap_fields", self.hits_non_hitmap_fields),
            ("user_event_top_variants", self.user_event_top_variants),
            (
                "user_event_bare_bool_variants",
                self.user_event_bare_bool_variants,
            ),
            (
                "view_let_underscore_expects",
                self.view_let_underscore_expects,
            ),
            ("view_mut_app_fns", self.view_mut_app_fns),
            ("too_many_arguments_allows", self.too_many_arguments_allows),
            ("not_wasm32_cfgs", self.not_wasm32_cfgs),
            ("functions_over_300_lines", self.functions_over_300_lines),
        ]
    }
}

/// 运行 `cargo xtask debt [--check | --update]`。
///
/// # Errors
///
/// 参数不认识，或读写源码与基线文件失败时返回错误描述。
pub fn run(args: &[String]) -> Result<bool, String> {
    let mode = match args {
        [] => Mode::Print,
        [flag] if flag == "--check" => Mode::Check,
        [flag] if flag == "--update" => Mode::Update,
        _ => return Err("debt 用法：cargo xtask debt [--check | --update]".into()),
    };

    let root = root();
    let current = collect(&root)?;
    let baseline_path = root.join(BASELINE_FILE);

    match mode {
        Mode::Update => {
            let mut json =
                serde_json::to_string_pretty(&current).map_err(|e| format!("序列化失败：{e}"))?;
            json.push('\n');
            std::fs::write(&baseline_path, json)
                .map_err(|e| format!("无法写入 {}：{e}", baseline_path.display()))?;
            print_table(&current, None);
            println!("已更新基线：{}", baseline_path.display());
            Ok(true)
        }
        Mode::Print => {
            let baseline = if baseline_path.is_file() {
                Some(read_baseline(&baseline_path)?)
            } else {
                None
            };
            print_table(&current, baseline.as_ref());
            Ok(true)
        }
        Mode::Check => {
            let baseline = read_baseline(&baseline_path)?;
            print_table(&current, Some(&baseline));
            let (regressions, improved) = compare(&current, &baseline);
            if !regressions.is_empty() {
                eprintln!("debt 校验失败，以下指标高于基线：");
                for (name, cur, base) in regressions {
                    eprintln!("  {name}: {cur} > {base} (+{})", cur - base);
                }
                return Ok(false);
            }
            if improved {
                println!("提示：有指标低于基线，可运行 `cargo xtask debt --update` 收紧基线。");
            }
            Ok(true)
        }
    }
}

enum Mode {
    Print,
    Check,
    Update,
}

fn read_baseline(path: &Path) -> Result<DebtMetrics, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("解析 {} 失败：{e}", path.display()))
}

fn compare(
    current: &DebtMetrics,
    baseline: &DebtMetrics,
) -> (Vec<(&'static str, usize, usize)>, bool) {
    let mut regressions = Vec::new();
    let mut improved = false;
    for ((name, cur), (_, base)) in current.entries().into_iter().zip(baseline.entries()) {
        if cur > base {
            regressions.push((name, cur, base));
        } else if cur < base {
            improved = true;
        }
    }
    (regressions, improved)
}

fn print_table(current: &DebtMetrics, baseline: Option<&DebtMetrics>) {
    if let Some(base) = baseline {
        println!("{:<32} {:>8} {:>8} {:>8}", "指标", "当前", "基线", "差值");
        for ((name, cur), (_, b)) in current.entries().into_iter().zip(base.entries()) {
            let delta = cur as isize - b as isize;
            let delta_str = if delta > 0 {
                format!("+{delta}")
            } else {
                format!("{delta}")
            };
            println!("{name:<32} {cur:>8} {b:>8} {delta_str:>8}");
        }
    } else {
        println!("{:<32} {:>8}", "指标", "当前");
        for (name, cur) in current.entries() {
            println!("{name:<32} {cur:>8}");
        }
    }
}

fn collect(root: &Path) -> Result<DebtMetrics, String> {
    let app_src = root.join("crates/plinth-app/src");
    let hits_src = read_file(&app_src.join("app/hits.rs"))?;
    let app_rs = read_file(&app_src.join("app.rs"))?;

    let (user_event_top_variants, user_event_bare_bool_variants) =
        count_user_event_variants(&app_rs)?;

    let mut view_let_underscore_expects = 0;
    let mut view_mut_app_fns = 0;
    let mut too_many_arguments_allows = 0;
    let mut not_wasm32_cfgs = 0;
    let mut functions_over_300_lines = 0;

    let mut rs_files = Vec::new();
    collect_rs_files(&app_src, &mut rs_files)?;
    rs_files.sort();

    let view_dir = app_src.join("view");
    let view_rs = app_src.join("view.rs");

    for path in rs_files {
        let src = read_file(&path)?;
        let rel = path
            .strip_prefix(&app_src)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        not_wasm32_cfgs += src.matches("cfg(not(target_arch = \"wasm32\"))").count();
        too_many_arguments_allows += count_too_many_arguments(&src);

        let in_view = path == view_rs || path.starts_with(&view_dir);
        if in_view {
            view_let_underscore_expects +=
                count_expect_lint(&src, "clippy::let_underscore_must_use");
            view_mut_app_fns += count_view_mut_app_fns(&src);
        }

        if !is_test_file(&rel) {
            functions_over_300_lines += count_long_functions(&src, 300);
        }
    }

    Ok(DebtMetrics {
        hits_non_hitmap_fields: count_hits_non_hitmap_fields(&hits_src)?,
        user_event_top_variants,
        user_event_bare_bool_variants,
        view_let_underscore_expects,
        view_mut_app_fns,
        too_many_arguments_allows,
        not_wasm32_cfgs,
        functions_over_300_lines,
    })
}

fn read_file(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("无法读取 {}：{e}", path.display()))
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in
        std::fs::read_dir(dir).map_err(|e| format!("无法读取目录 {}：{e}", dir.display()))?
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn is_test_file(rel: &str) -> bool {
    rel.starts_with("app/snapshot/")
        || rel.ends_with("/tests.rs")
        || rel == "tests.rs"
        || rel.ends_with("_tests.rs")
        || rel.contains("/tests/")
        || rel.starts_with("tests/")
}

fn skip_string_or_char(bytes: &[u8], i: usize) -> Option<usize> {
    if bytes[i] == b'"' {
        let mut j = i + 1;
        while j < bytes.len() {
            if bytes[j] == b'\\' {
                j += 2;
            } else if bytes[j] == b'"' {
                return Some(j + 1);
            } else {
                j += 1;
            }
        }
        return Some(bytes.len());
    }
    if bytes[i] == b'r' && i + 1 < bytes.len() && (bytes[i + 1] == b'#' || bytes[i + 1] == b'"') {
        let mut j = i + 1;
        let mut hashes = 0usize;
        while j < bytes.len() && bytes[j] == b'#' {
            hashes += 1;
            j += 1;
        }
        if j < bytes.len() && bytes[j] == b'"' {
            j += 1;
            while j < bytes.len() {
                if bytes[j] == b'"' {
                    let mut h = 0usize;
                    while h < hashes && j + 1 + h < bytes.len() && bytes[j + 1 + h] == b'#' {
                        h += 1;
                    }
                    if h == hashes {
                        return Some(j + 1 + hashes);
                    }
                }
                j += 1;
            }
            return Some(bytes.len());
        }
    }
    if bytes[i] == b'\'' {
        // 区分字符字面量（如 `'{'`、`'\''`、`'a'`）和生命周期（如 `'a`、`'static`）。
        if i + 2 < bytes.len() && bytes[i + 1] == b'\\' {
            let mut j = i + 2;
            if j < bytes.len() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'\'' {
                return Some(j + 1);
            }
        } else if i + 1 < bytes.len() {
            let next = std::str::from_utf8(&bytes[i + 1..])
                .ok()
                .and_then(|s| s.chars().next());
            if let Some(ch) = next {
                let after = i + 1 + ch.len_utf8();
                if after < bytes.len() && bytes[after] == b'\'' {
                    return Some(after + 1);
                }
            }
        }
    }
    None
}

/// 去掉行注释（`// ...`）和块注释（`/* ... */`），保留换行以便统计行号。
fn strip_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < bytes.len() {
        if let Some(end) = skip_string_or_char(bytes, i) {
            out.push_str(&src[i..end]);
            i = end;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            let mut depth = 1usize;
            i += 2;
            while i < bytes.len() && depth > 0 {
                if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            continue;
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// 截取以 `header` 开头的结构体或枚举定义体 `{ ... }`（不含外层花括号）。
fn extract_brace_body<'a>(src: &'a str, header: &str) -> Result<&'a str, String> {
    let start = src
        .find(header)
        .ok_or_else(|| format!("未找到定义：{header}"))?;
    let open = src[start..]
        .find('{')
        .map(|off| start + off)
        .ok_or_else(|| format!("定义缺少左花括号：{header}"))?;
    let close = find_matching(src, open, b'{', b'}')
        .ok_or_else(|| format!("定义花括号不匹配：{header}"))?;
    Ok(&src[open + 1..close])
}

fn find_matching(src: &str, open_idx: usize, open: u8, close: u8) -> Option<usize> {
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut i = open_idx;
    while i < bytes.len() {
        if let Some(end) = skip_string_or_char(bytes, i) {
            i = end;
            continue;
        }
        let b = bytes[i];
        if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// 去掉 `#![...]` 与 `#[...]` 属性（支持嵌套方括号和字符串中的 `]`）。
fn strip_attributes(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let bracket = if i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                Some(i + 1)
            } else if i + 2 < bytes.len() && bytes[i + 1] == b'!' && bytes[i + 2] == b'[' {
                Some(i + 2)
            } else {
                None
            };
            if let Some(open) = bracket
                && let Some(close) = find_matching(src, open, b'[', b']')
            {
                for ch in src[i..=close].chars() {
                    if ch == '\n' {
                        out.push('\n');
                    }
                }
                i = close + 1;
                continue;
            }
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn split_top_level_commas(body: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in body.char_indices() {
        match ch {
            '{' | '(' | '[' | '<' => depth += 1,
            '}' | ')' | ']' | '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                let item = body[start..idx].trim();
                if !item.is_empty() {
                    items.push(item);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = body[start..].trim();
    if !tail.is_empty() {
        items.push(tail);
    }
    items
}

fn count_hits_non_hitmap_fields(src: &str) -> Result<usize, String> {
    let clean = strip_attributes(&strip_comments(src));
    let body = extract_brace_body(&clean, "pub struct Hits")?;
    let count = split_top_level_commas(body)
        .into_iter()
        .filter(|field| {
            let ty = field.split_once(':').map_or("", |(_, ty)| ty.trim());
            !ty.contains("HitMap")
        })
        .count();
    Ok(count)
}

fn count_user_event_variants(src: &str) -> Result<(usize, usize), String> {
    let clean = strip_attributes(&strip_comments(src));
    let body = extract_brace_body(&clean, "pub enum UserEvent")?;
    let variants = split_top_level_commas(body);
    let top = variants.len();
    let bare_bool = variants
        .into_iter()
        .filter(|variant| variant_has_bare_bool(variant))
        .count();
    Ok((top, bare_bool))
}

fn variant_has_bare_bool(variant: &str) -> bool {
    if let Some(open) = variant.find('(')
        && let Some(close) = find_matching(variant, open, b'(', b')')
    {
        return split_top_level_commas(&variant[open + 1..close])
            .into_iter()
            .any(|ty| ty.trim() == "bool");
    }
    if let Some(open) = variant.find('{')
        && let Some(close) = find_matching(variant, open, b'{', b'}')
    {
        return split_top_level_commas(&variant[open + 1..close])
            .into_iter()
            .any(|field| {
                field
                    .split_once(':')
                    .is_some_and(|(_, ty)| ty.trim() == "bool")
            });
    }
    false
}

fn count_expect_lint(src: &str, lint: &str) -> usize {
    let bytes = src.as_bytes();
    let mut count = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let bracket = if i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                Some(i + 1)
            } else if i + 2 < bytes.len() && bytes[i + 1] == b'!' && bytes[i + 2] == b'[' {
                Some(i + 2)
            } else {
                None
            };
            if let Some(open) = bracket
                && let Some(close) = find_matching(src, open, b'[', b']')
            {
                let attr = &src[i..=close];
                if attr.contains("expect(") && attr.contains(lint) {
                    count += 1;
                }
                i = close + 1;
                continue;
            }
        }
        i += 1;
    }
    count
}

fn count_too_many_arguments(src: &str) -> usize {
    let bytes = src.as_bytes();
    let mut count = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let bracket = if i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                Some(i + 1)
            } else if i + 2 < bytes.len() && bytes[i + 1] == b'!' && bytes[i + 2] == b'[' {
                Some(i + 2)
            } else {
                None
            };
            if let Some(open) = bracket
                && let Some(close) = find_matching(src, open, b'[', b']')
            {
                let attr = &src[i..=close];
                if (attr.contains("allow(") || attr.contains("expect("))
                    && attr.contains("clippy::too_many_arguments")
                {
                    count += 1;
                }
                i = close + 1;
                continue;
            }
        }
        i += 1;
    }
    count
}

fn count_view_mut_app_fns(src: &str) -> usize {
    let clean = strip_comments(src);
    let bytes = clean.as_bytes();
    let mut count = 0;
    let mut i = 0;
    while let Some(pos) = clean[i..].find("fn ") {
        let fn_start = i + pos;
        let prev_ok = fn_start == 0
            || !bytes[fn_start - 1].is_ascii_alphanumeric() && bytes[fn_start - 1] != b'_';
        i = fn_start + 3;
        if !prev_ok {
            continue;
        }
        let Some(open_off) = clean[i..].find('(') else {
            break;
        };
        let header = &clean[i..i + open_off];
        if header.contains(';') || header.contains('{') {
            continue;
        }
        let open = i + open_off;
        let Some(close) = find_matching(&clean, open, b'(', b')') else {
            break;
        };
        let params = &clean[open + 1..close];
        if let Some(first) = split_top_level_commas(params).into_iter().next() {
            let normalized: String = first.split_whitespace().collect::<Vec<_>>().join(" ");
            if normalized == "app: &mut App" {
                count += 1;
            }
        }
        i = close + 1;
    }
    count
}

/// 移除 `#[cfg(test)] mod ... { ... }` 块，保留行数位置。
fn strip_cfg_test_mods(src: &str) -> String {
    let mut out = src.to_owned();
    let mut search_from = 0;
    while let Some(rel) = out[search_from..].find("#[cfg(test)]") {
        let attr_start = search_from + rel;
        let after_attr = attr_start + "#[cfg(test)]".len();
        let ws_end = after_attr
            + out[after_attr..]
                .find(|c: char| !c.is_whitespace())
                .unwrap_or(out.len() - after_attr);
        let rest = &out[ws_end..];
        let is_mod = rest.starts_with("mod ")
            || rest.starts_with("pub mod ")
            || rest.starts_with("pub(") && rest.contains(" mod ");
        if !is_mod {
            search_from = after_attr;
            continue;
        }
        let Some(semi_or_brace) = rest.find(['{', ';']) else {
            break;
        };
        if rest.as_bytes()[semi_or_brace] == b';' {
            search_from = ws_end + semi_or_brace + 1;
            continue;
        }
        let open = ws_end + semi_or_brace;
        let Some(close) = find_matching(&out, open, b'{', b'}') else {
            break;
        };
        let replacement: String = out[attr_start..=close]
            .chars()
            .filter(|&c| c == '\n')
            .collect();
        out.replace_range(attr_start..=close, &replacement);
        search_from = attr_start + replacement.len();
    }
    out
}

fn count_long_functions(src: &str, max_lines: usize) -> usize {
    let without_tests = strip_cfg_test_mods(src);
    let clean = strip_comments(&without_tests);
    let bytes = clean.as_bytes();
    let mut count = 0;
    let mut i = 0;
    while let Some(pos) = clean[i..].find("fn ") {
        let fn_start = i + pos;
        let prev_ok = fn_start == 0
            || !bytes[fn_start - 1].is_ascii_alphanumeric() && bytes[fn_start - 1] != b'_';
        i = fn_start + 3;
        if !prev_ok {
            continue;
        }
        // 跳过 trait 方法声明或无函数体的声明，找到第一个 `{` 或 `;`。
        let Some(open_paren_off) = clean[i..].find('(') else {
            break;
        };
        let name_part = &clean[i..i + open_paren_off];
        if name_part.contains(';') || name_part.contains('{') || name_part.contains("->") {
            continue;
        }
        let open_paren = i + open_paren_off;
        let Some(close_paren) = find_matching(&clean, open_paren, b'(', b')') else {
            break;
        };
        let after_params = close_paren + 1;
        let Some(term_off) = clean[after_params..].find(['{', ';']) else {
            break;
        };
        let term = after_params + term_off;
        if bytes[term] == b';' {
            i = term + 1;
            continue;
        }
        let Some(close_brace) = find_matching(&clean, term, b'{', b'}') else {
            break;
        };
        let start_line = clean[..fn_start].bytes().filter(|&b| b == b'\n').count();
        let end_line = clean[..close_brace].bytes().filter(|&b| b == b'\n').count();
        let line_count = end_line - start_line + 1;
        if line_count > max_lines {
            count += 1;
        }
        i = close_paren + 1;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_counts_only_non_hitmap_fields() {
        let src = r#"
            pub struct Hits {
                /// 注释里的逗号, 不应影响计数。
                pub(crate) a: Vec<(Rect, Action)>,
                #[cfg(not(target_arch = "wasm32"))]
                pub(crate) b: Option<Rect>,
                pub(crate) top_bar: plinth_cpui::HitMap<TopBarHit>,
                pub(crate) footer: HitMap<FooterHit>,
            }
        "#;
        assert_eq!(count_hits_non_hitmap_fields(src).unwrap(), 2);
    }

    #[test]
    fn user_event_distinguishes_bare_bool_from_generic_bool() {
        let src = r#"
            pub enum UserEvent {
                Unit,
                #[cfg(not(target_arch = "wasm32"))]
                BareTuple(PathBuf, bool, bool),
                GenericChannel(Launch, std::sync::mpsc::Sender<bool>),
                StructBare { path: PathBuf, remember: bool },
                StructGeneric { tx: Sender<bool> },
            }
        "#;
        assert_eq!(count_user_event_variants(src).unwrap(), (5, 2));
    }

    #[test]
    fn view_mut_app_fns_handles_multiline_signatures() {
        let src = r#"
            fn a(app: &App) {}
            pub(super) fn b(
                app: &mut App,
                frame: &mut Frame<'_>,
            ) {}
            fn c(app: &mut App, rect: Rect) {}
            // fn commented(app: &mut App) {}
        "#;
        assert_eq!(count_view_mut_app_fns(src), 2);
    }

    #[test]
    fn long_functions_ignores_cfg_test_modules() {
        let mut big = String::from("fn huge() {\n");
        for _ in 0..305 {
            big.push_str("    let x = 1;\n");
        }
        big.push_str("}\n#[cfg(test)]\nmod tests {\n    fn huge_test() {\n");
        for _ in 0..350 {
            big.push_str("        let y = 2;\n");
        }
        big.push_str("    }\n}\n");
        assert_eq!(count_long_functions(&big, 300), 1);
    }

    #[test]
    fn expect_lint_handles_multiline_attributes() {
        let src = r#"
            #[expect(clippy::let_underscore_must_use, reason = "single line")]
            let _ = a();
            #[expect(
                clippy::let_underscore_must_use,
                reason = "multiline"
            )]
            let _ = b();
            #[allow(clippy::let_underscore_must_use, reason = "not expect")]
            let _ = c();
        "#;
        assert_eq!(count_expect_lint(src, "clippy::let_underscore_must_use"), 2);
    }

    #[test]
    fn compare_reports_regressions_and_improvements() {
        let base = DebtMetrics {
            hits_non_hitmap_fields: 50,
            user_event_top_variants: 102,
            user_event_bare_bool_variants: 12,
            view_let_underscore_expects: 18,
            view_mut_app_fns: 87,
            too_many_arguments_allows: 39,
            not_wasm32_cfgs: 697,
            functions_over_300_lines: 37,
        };
        assert_eq!(compare(&base, &base), (vec![], false));

        let mut better = base.clone();
        better.hits_non_hitmap_fields = 49;
        assert_eq!(compare(&better, &base), (vec![], true));

        let mut worse = base.clone();
        worse.view_mut_app_fns = 88;
        assert_eq!(
            compare(&worse, &base),
            (vec![("view_mut_app_fns", 88, 87)], false)
        );
    }
}

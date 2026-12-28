//! Notion 导出包迁移器：
//! - 剥离文件/目录名尾部的 32 位随机十六进制 ID 并保持唯一映射；
//! - 依据旧路径映射重写内部 `.md` 互链与本地图片引用（含中文 `%XX` 路径解码）；
//! - 解析 Notion Database `.csv` 为对应子页面注入 YAML Front Matter；
//! - 还原 `<aside>` 提示块为 GFM `> [!NOTE]` 并规范化 `<details>` 折叠块。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use crate::markdown::properties::{self, Header};

use super::localize::{fence_marker, map_markdown_links};
use super::source::{
    SourceTree, decode_text, dir_of_posix, file_name_posix, format_markdown_link, is_markdown_path,
    join_posix, resolve_source_target, strip_notion_id_suffix,
};
use super::{ImportPlan, sanitize_file_name, unique_rel_path};

pub(crate) fn convert(tree: &SourceTree, assets_dir: &str) -> ImportPlan {
    let mut plan = ImportPlan::default();
    let mut used_doc_paths = HashSet::new();
    let mut used_asset_paths = HashSet::new();
    let mut old_to_new_doc: HashMap<String, String> = HashMap::new();
    let mut old_to_new_asset: HashMap<String, String> = HashMap::new();
    let mut md_entries = Vec::new();
    let mut csv_entries = Vec::new();

    for (old_rel, bytes) in &tree.files {
        if is_markdown_path(old_rel) {
            let clean_rel = clean_notion_rel_path(old_rel, true);
            let assigned = unique_rel_path(&clean_rel, &mut used_doc_paths);
            old_to_new_doc.insert(old_rel.clone(), assigned.clone());
            old_to_new_doc.insert(old_rel.to_ascii_lowercase(), assigned.clone());
            md_entries.push((old_rel.clone(), assigned, bytes.as_slice()));
        } else if old_rel == "index.html" {
            // Only generated indexes reach this importer. Other HTML is rejected in preflight.
            continue;
        } else if super::source::ext_lower(old_rel) == "csv" {
            csv_entries.push((old_rel.clone(), bytes.as_slice()));
        } else {
            let file_name = clean_notion_segment(file_name_posix(old_rel), true);
            let desired = join_posix(assets_dir, &sanitize_file_name(&file_name));
            let assigned = unique_rel_path(&desired, &mut used_asset_paths);
            old_to_new_asset.insert(old_rel.clone(), assigned.clone());
            old_to_new_asset.insert(old_rel.to_ascii_lowercase(), assigned.clone());
            plan.origins.insert(assigned.clone(), old_rel.clone());
            plan.assets.insert(assigned, bytes.clone());
        }
    }

    // 解析 Notion Database CSV（键为规整后的“标题 -> 属性列表”，尽量匹配子页面与同级页面）。
    let mut db_props =
        collect_database_properties(&csv_entries, &mut plan.warnings, &mut plan.csv_rows);

    // 优先记录深度最浅的根页面作为默认打开入口。
    plan.entry_rel = md_entries
        .iter()
        .min_by_key(|(_, new_rel, _)| new_rel.matches('/').count())
        .map(|(_, new_rel, _)| new_rel.clone());

    for (old_rel, new_rel, bytes) in md_entries {
        let raw_text = decode_text(bytes, &old_rel, &mut plan.warnings);
        let old_dir = dir_of_posix(&old_rel);
        let new_dir = dir_of_posix(&new_rel);

        let rewritten = map_markdown_links(&raw_text, |is_image, label, target| {
            let (resolved_old, anchor) = resolve_source_target(old_dir, target)?;
            if !is_image && let Some(target_new) = lookup_mapped(&old_to_new_doc, &resolved_old) {
                plan.links_rewritten += 1;
                return Some(format_markdown_link(
                    false, label, new_dir, target_new, &anchor,
                ));
            }
            if let Some(asset_new) = lookup_mapped(&old_to_new_asset, &resolved_old) {
                plan.links_rewritten += 1;
                return Some(format_markdown_link(
                    is_image, label, new_dir, asset_new, "",
                ));
            }
            None
        });

        let mut normalized = normalize_notion_blocks(&rewritten);
        let stem = super::source::stem_posix(&new_rel).to_owned();
        let db_key = lookup_db_key(&new_rel, &stem, &db_props);
        if let Some(key) = db_key
            && let Some(fields) = db_props.remove(&key)
            && !fields.is_empty()
        {
            normalized = inject_front_matter(&normalized, &fields);
            plan.front_matter_injected += 1;
        }
        plan.origins.insert(new_rel.clone(), old_rel);
        plan.documents.insert(new_rel, normalized);
    }

    plan
}

fn lookup_mapped<'a>(map: &'a HashMap<String, String>, key: &str) -> Option<&'a String> {
    map.get(key).or_else(|| map.get(&key.to_ascii_lowercase()))
}

fn clean_notion_rel_path(rel: &str, is_file: bool) -> String {
    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    let mut cleaned = Vec::with_capacity(parts.len());
    for (idx, part) in parts.iter().enumerate() {
        let leaf_file = is_file && idx + 1 == parts.len();
        cleaned.push(sanitize_file_name(&clean_notion_segment(part, leaf_file)));
    }
    cleaned.join("/")
}

fn clean_notion_segment(segment: &str, is_file: bool) -> String {
    if is_file && let Some((stem, ext)) = segment.rsplit_once('.') {
        let (clean_stem, _) = strip_notion_id_suffix(stem);
        let ext = if ext.eq_ignore_ascii_case("markdown") {
            "md"
        } else {
            ext
        };
        return format!("{clean_stem}.{ext}");
    }
    let (clean, _) = strip_notion_id_suffix(segment);
    clean.to_owned()
}

fn collect_database_properties(
    csv_entries: &[(String, &[u8])],
    warnings: &mut Vec<super::ImportWarning>,
    count: &mut usize,
) -> HashMap<String, Vec<(String, String)>> {
    let mut map = HashMap::new();
    for (csv_rel, bytes) in csv_entries {
        let text = decode_text(bytes, csv_rel, warnings);
        let rows = parse_csv(&text);
        *count += rows.len().saturating_sub(1);
        if rows.len() < 2 {
            continue;
        }
        let headers = &rows[0];
        if headers.is_empty() {
            continue;
        }
        let clean_csv = clean_notion_rel_path(csv_rel, true);
        let db_folder = clean_csv.strip_suffix(".csv").unwrap_or(&clean_csv);
        let db_parent = dir_of_posix(&clean_csv);

        for row in &rows[1..] {
            let Some(title) = row.first().map(|s| s.trim()).filter(|s| !s.is_empty()) else {
                continue;
            };
            let mut fields = Vec::new();
            for (col_idx, header) in headers.iter().enumerate() {
                let Some(val) = row.get(col_idx).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let key = sanitize_yaml_key(header);
                if !key.is_empty() {
                    fields.push((key, val.to_owned()));
                }
            }
            if fields.is_empty() {
                continue;
            }
            let file_stem = sanitize_file_name(title);
            let sub_key = join_posix(db_folder, &file_stem).to_ascii_lowercase();
            let sibling_key = join_posix(db_parent, &file_stem).to_ascii_lowercase();
            map.insert(sub_key, fields.clone());
            map.entry(sibling_key).or_insert(fields);
        }
    }
    map
}

fn lookup_db_key(
    new_rel: &str,
    stem: &str,
    db_props: &HashMap<String, Vec<(String, String)>>,
) -> Option<String> {
    let exact_no_ext = new_rel
        .rsplit_once('.')
        .map_or(new_rel, |(s, _)| s)
        .to_ascii_lowercase();
    if db_props.contains_key(&exact_no_ext) {
        return Some(exact_no_ext);
    }
    let dir = dir_of_posix(new_rel);
    let fallback = join_posix(dir, stem).to_ascii_lowercase();
    db_props.contains_key(&fallback).then_some(fallback)
}

fn sanitize_yaml_key(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c.to_ascii_lowercase());
        } else if c.is_whitespace() && !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_owned();
    if out.is_empty() {
        "name".to_owned()
    } else {
        out
    }
}

fn inject_front_matter(doc: &str, fields: &[(String, String)]) -> String {
    let mut merged: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in fields {
        merged.entry(k.clone()).or_insert_with(|| v.clone());
    }

    let body = match properties::header(doc) {
        Header::Valid {
            end,
            fields: existing,
        } => {
            for field in existing {
                if !field.input.trim().is_empty() {
                    merged.insert(field.name.to_owned(), field.input.trim().to_owned());
                }
            }
            doc.get(end..).unwrap_or("")
        }
        Header::Absent | Header::Unsupported => doc,
    };

    let mut out = String::from("---\n");
    for (k, v) in merged {
        let _ = writeln!(out, "{k}: {}", format_yaml_scalar(&v));
    }
    out.push_str("---\n\n");
    out.push_str(body.trim_start_matches(['\r', '\n']));
    out
}

fn format_yaml_scalar(value: &str) -> String {
    if value.contains([':', '#', '\n', '"', '\'']) || value.starts_with(['[', '{', '-', '*']) {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    } else {
        value.to_owned()
    }
}

/// 将 Notion `<aside>...</aside>` 转为 `> [!NOTE]` 并整理 `<details>` 折叠块（跳过代码块）。
fn normalize_notion_blocks(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_fence = false;
    let mut fence_char = '`';
    let mut in_aside = false;

    for segment in input.split_inclusive('\n') {
        let (line, nl) = match segment.strip_suffix('\n') {
            Some(line) => (line, "\n"),
            None => (segment, ""),
        };
        let trimmed = line.trim();
        if let Some(fc) = fence_marker(trimmed) {
            if !in_fence {
                in_fence = true;
                fence_char = fc;
            } else if fc == fence_char {
                in_fence = false;
            }
            out.push_str(line);
            out.push_str(nl);
            continue;
        }
        if in_fence {
            out.push_str(line);
            out.push_str(nl);
            continue;
        }

        if let Some(after_open) = trimmed.strip_prefix("<aside>") {
            out.push_str("> [!NOTE]\n");
            if let Some(inner) = after_open.strip_suffix("</aside>") {
                let inner = inner.trim();
                if !inner.is_empty() {
                    let _ = writeln!(out, "> {inner}");
                }
                continue;
            }
            in_aside = true;
            let rest = after_open.trim();
            if !rest.is_empty() {
                let _ = writeln!(out, "> {rest}");
            }
            continue;
        }
        if in_aside {
            if let Some(before_close) = trimmed.strip_suffix("</aside>") {
                let text = before_close.trim();
                if !text.is_empty() {
                    let _ = writeln!(out, "> {text}");
                }
                in_aside = false;
                continue;
            }
            if trimmed.is_empty() {
                out.push_str(">\n");
            } else {
                let _ = writeln!(out, "> {trimmed}");
            }
            continue;
        }

        // 整理单行 <details><summary>...</summary>...</details> 的空行。
        let normalized_line = line
            .replace("<details><summary>", "<details>\n<summary>")
            .replace("</summary>", "</summary>\n");
        out.push_str(&normalized_line);
        out.push_str(nl);
    }
    out
}

/// 轻量 RFC 4180 CSV 解析器（支持引号转义、单元内换行与 CRLF）。
fn parse_csv(input: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cell.push(c);
            }
        } else {
            match c {
                '"' if cell.is_empty() => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut cell));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(std::mem::take(&mut cell));
                    if row.iter().any(|s| !s.is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(std::mem::take(&mut cell));
                    if row.iter().any(|s| !s.is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                _ => cell.push(c),
            }
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        if row.iter().any(|s| !s.is_empty()) {
            rows.push(row);
        }
    }
    rows
}

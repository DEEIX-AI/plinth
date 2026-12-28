//! 飞书 / Lark 导出包迁移器：
//! - 同时处理 Markdown 包与 `.docx` 文档（含混合导出压缩包）；
//! - 抽取 `.docx` 内嵌媒体并保留复杂表格；
//! - 清洗 Markdown 中的冗余空标签，转换 `<callout>`，归整散落本地图片与路径编码。

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use crate::{docx, docxml};

use super::localize::{fence_marker, map_markdown_links};
use super::source::{
    SourceTree, decode_text, dir_of_posix, file_name_posix, format_markdown_link, is_docx_path,
    is_docxml_entry, is_markdown_path, join_posix, resolve_source_target, stem_posix,
};
use super::{ImportPlan, ImportWarning, sanitize_file_name, unique_rel_path};

pub(crate) fn convert(tree: &SourceTree, assets_dir: &str) -> ImportPlan {
    let mut plan = ImportPlan::default();
    let mut used_docs = HashSet::new();
    let mut used_assets = HashSet::new();
    let mut copied_sources: HashMap<String, String> = HashMap::new();

    for (old_rel, bytes) in &tree.files {
        if is_docx_path(old_rel) {
            import_docx_entry(
                old_rel,
                bytes,
                assets_dir,
                &mut used_docs,
                &mut used_assets,
                &mut plan,
            );
            continue;
        }
        if is_docxml_entry(old_rel, bytes) {
            import_docxml_entry(
                (old_rel, bytes),
                tree,
                assets_dir,
                (&mut used_docs, &mut used_assets, &mut copied_sources),
                &mut plan,
            );
            continue;
        }
        if is_markdown_path(old_rel) {
            let doc_new = unique_rel_path(&clean_rel_md(old_rel), &mut used_docs);
            if plan.entry_rel.is_none() {
                plan.entry_rel = Some(doc_new.clone());
            }
            let doc_old_dir = dir_of_posix(old_rel);
            let doc_new_dir = dir_of_posix(&doc_new);
            let raw = decode_text(bytes, old_rel, &mut plan.warnings);
            let cleaned = clean_feishu_markdown(&raw, &doc_new, &mut plan.warnings);

            let rewritten = map_markdown_links(&cleaned, |is_image, label, target| {
                let (resolved_old, anchor) = resolve_source_target(doc_old_dir, target)?;
                if let Some(asset_rel) = copied_sources.get(&resolved_old) {
                    plan.links_rewritten += 1;
                    return Some(format_markdown_link(
                        is_image,
                        label,
                        doc_new_dir,
                        asset_rel,
                        &anchor,
                    ));
                }
                if let Some(asset_bytes) = tree.files.get(&resolved_old) {
                    if !is_markdown_path(&resolved_old) {
                        let desired = join_posix(
                            assets_dir,
                            &sanitize_file_name(file_name_posix(&resolved_old)),
                        );
                        let asset_rel = unique_rel_path(&desired, &mut used_assets);
                        plan.assets.insert(asset_rel.clone(), asset_bytes.clone());
                        copied_sources.insert(resolved_old, asset_rel.clone());
                        plan.links_rewritten += 1;
                        return Some(format_markdown_link(
                            is_image,
                            label,
                            doc_new_dir,
                            &asset_rel,
                            &anchor,
                        ));
                    }
                } else if is_image {
                    plan.warnings.push(ImportWarning {
                        path: doc_new.clone(),
                        message: "Missing local attachment referenced by Markdown".into(),
                    });
                }
                None
            });

            plan.origins.insert(doc_new.clone(), old_rel.to_owned());
            plan.documents.insert(doc_new, rewritten);
        }
    }

    for (src, path) in copied_sources {
        plan.origins.insert(path, src);
    }
    plan
}

pub(crate) fn import_docx_entry(
    old_rel: &str,
    bytes: &[u8],
    assets_dir: &str,
    used_docs: &mut HashSet<String>,
    used_assets: &mut HashSet<String>,
    plan: &mut ImportPlan,
) {
    let converted = match docx::convert(bytes) {
        Ok(c) => c,
        Err(err) => {
            plan.warnings.push(ImportWarning {
                path: old_rel.to_owned(),
                message: format!("Failed to convert docx: {err}"),
            });
            return;
        }
    };

    super::localize::finalize_extracted_document(
        old_rel,
        &converted.markdown,
        converted.media,
        assets_dir,
        used_docs,
        used_assets,
        plan,
    );
}

pub(crate) fn import_docxml_entry(
    (old_rel, bytes): (&str, &[u8]),
    tree: &SourceTree,
    assets_dir: &str,
    (used_docs, used_assets, copied_sources): (
        &mut HashSet<String>,
        &mut HashSet<String>,
        &mut HashMap<String, String>,
    ),
    plan: &mut ImportPlan,
) {
    let converted = match docxml::convert(bytes) {
        Ok(c) => c,
        Err(err) => {
            plan.warnings.push(ImportWarning {
                path: old_rel.to_owned(),
                message: format!("Failed to convert DocxXML: {err}"),
            });
            return;
        }
    };

    let doc_new = unique_rel_path(&clean_rel_md(old_rel), used_docs);
    if plan.entry_rel.is_none() {
        plan.entry_rel = Some(doc_new.clone());
    }
    let doc_old_dir = dir_of_posix(old_rel);
    let doc_new_dir = dir_of_posix(&doc_new);

    let rewritten = map_markdown_links(&converted.markdown, |is_image, label, target| {
        let (resolved_old, anchor) = resolve_source_target(doc_old_dir, target)
            .filter(|(p, _)| tree.files.contains_key(p))
            .or_else(|| resolve_root_target(tree, target))?;

        if let Some(target_bytes) = tree.files.get(&resolved_old) {
            if is_docxml_entry(&resolved_old, target_bytes) {
                plan.links_rewritten += 1;
                let target_md = clean_rel_md(&resolved_old);
                return Some(format_markdown_link(
                    is_image,
                    label,
                    doc_new_dir,
                    &target_md,
                    &anchor,
                ));
            }
            if is_markdown_path(&resolved_old) {
                plan.links_rewritten += 1;
                return Some(format_markdown_link(
                    is_image,
                    label,
                    doc_new_dir,
                    &resolved_old,
                    &anchor,
                ));
            }
        }

        if let Some(asset_rel) = copied_sources.get(&resolved_old) {
            plan.links_rewritten += 1;
            return Some(format_markdown_link(
                is_image,
                label,
                doc_new_dir,
                asset_rel,
                &anchor,
            ));
        }

        if let Some(asset_bytes) = tree.files.get(&resolved_old) {
            let desired = join_posix(
                assets_dir,
                &sanitize_file_name(file_name_posix(&resolved_old)),
            );
            let asset_rel = unique_rel_path(&desired, used_assets);
            plan.assets.insert(asset_rel.clone(), asset_bytes.clone());
            copied_sources.insert(resolved_old, asset_rel.clone());
            plan.links_rewritten += 1;
            return Some(format_markdown_link(
                is_image,
                label,
                doc_new_dir,
                &asset_rel,
                &anchor,
            ));
        }

        None
    });

    plan.origins.insert(doc_new.clone(), old_rel.to_owned());
    plan.documents.insert(doc_new, rewritten);
}

fn resolve_root_target(tree: &SourceTree, raw_target: &str) -> Option<(String, String)> {
    let (resolved, anchor) = resolve_source_target("", raw_target)?;
    tree.files
        .contains_key(&resolved)
        .then_some((resolved, anchor))
}

fn clean_rel_md(rel: &str) -> String {
    let dir = dir_of_posix(rel);
    let stem = sanitize_file_name(stem_posix(rel));
    join_posix(dir, &format!("{stem}.md"))
}

fn clean_feishu_markdown(input: &str, doc_rel: &str, warnings: &mut Vec<ImportWarning>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_fence = false;
    let mut fence_char = '`';
    let mut in_callout = false;
    let mut noted_raw_table = false;

    for segment in input.split_inclusive('\n') {
        let (line, nl) = match segment.strip_suffix('\n') {
            Some(l) => (l, "\n"),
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

        if !noted_raw_table && line.to_ascii_lowercase().contains("<table") {
            noted_raw_table = true;
            warnings.push(ImportWarning {
                path: doc_rel.to_owned(),
                message: "Contains raw HTML <table> block kept for manual verification.".to_owned(),
            });
        }

        if trimmed.starts_with("<callout") {
            out.push_str("> [!NOTE]\n");
            if trimmed.contains("</callout>") {
                let inner = strip_tag_pair(trimmed, "callout");
                let inner = strip_redundant_inline_tags(&inner);
                if !inner.trim().is_empty() {
                    let _ = writeln!(out, "> {}", inner.trim());
                }
            } else {
                in_callout = true;
            }
            continue;
        }
        if in_callout {
            if let Some(before) = trimmed.strip_suffix("</callout>") {
                let clean = strip_redundant_inline_tags(before);
                if !clean.trim().is_empty() {
                    let _ = writeln!(out, "> {}", clean.trim());
                }
                in_callout = false;
                continue;
            }
            let clean = strip_redundant_inline_tags(trimmed);
            if clean.trim().is_empty() {
                out.push_str(">\n");
            } else {
                let _ = writeln!(out, "> {}", clean.trim());
            }
            continue;
        }

        let cleaned_line = strip_redundant_inline_tags(line);
        out.push_str(&cleaned_line);
        out.push_str(nl);
    }
    out
}

fn strip_tag_pair(input: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let after_open = if let Some(start) = input.find(&open)
        && let Some(gt) = input[start..].find('>')
    {
        &input[start + gt + 1..]
    } else {
        input
    };
    after_open
        .strip_suffix(&close)
        .unwrap_or(after_open)
        .to_owned()
}

fn strip_redundant_inline_tags(line: &str) -> String {
    let mut cur = line.to_owned();
    for tag in ["span", "font", "div"] {
        cur = unwrap_html_tag(&cur, tag);
    }
    cur
}

fn unwrap_html_tag(input: &str, tag: &str) -> String {
    let open_prefix = format!("<{tag}");
    let close_tag = format!("</{tag}>");
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(&open_prefix) {
        let after = &rest[pos + open_prefix.len()..];
        let valid_boundary = after.starts_with('>') || after.starts_with(char::is_whitespace);
        if valid_boundary && let Some(gt) = after.find('>') {
            out.push_str(&rest[..pos]);
            rest = &after[gt + 1..];
            continue;
        }
        out.push_str(&rest[..pos + open_prefix.len()]);
        rest = after;
    }
    out.push_str(rest);
    out.replace(&close_tag, "")
}

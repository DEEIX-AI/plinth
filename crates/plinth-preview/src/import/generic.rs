//! 通用导入器：支持 `.docx`、`.epub`、`.html` 及通用/Obsidian Markdown 目录或压缩包。

use std::collections::{HashMap, HashSet};

use crate::convert::destination;
use crate::epub;
use crate::markdown::from_html::from_html;

use super::feishu::{import_docx_entry, import_docxml_entry};
use super::localize::{fence_marker, map_markdown_links};
use super::source::{
    SourceTree, decode_text, dir_of_posix, ext_lower, file_name_posix, is_docx_path,
    is_docxml_entry, is_markdown_path, join_posix, resolve_source_target, stem_posix,
};
use super::{
    ImportOptions, ImportPlan, ImportSource, ImportWarning, relative_posix_path,
    sanitize_file_name, unique_rel_path,
};

pub(crate) fn convert(
    tree: &SourceTree,
    kind: ImportSource,
    assets_dir: &str,
    options: &ImportOptions,
) -> ImportPlan {
    let mut plan = ImportPlan::default();
    let mut used_docs = HashSet::new();
    let mut used_assets = HashSet::new();
    let mut copied_sources: HashMap<String, String> = HashMap::new();
    let asset_index = build_asset_index(tree);

    for (old_rel, bytes) in &tree.files {
        let ext = ext_lower(old_rel);
        if kind == ImportSource::Docx || is_docx_path(old_rel) {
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
        if kind == ImportSource::Epub || ext == "epub" {
            import_epub_entry(
                old_rel,
                bytes,
                assets_dir,
                &mut used_docs,
                &mut used_assets,
                &mut plan,
            );
            continue;
        }
        if kind == ImportSource::Html || matches!(ext.as_str(), "html" | "htm") {
            let html = decode_text(bytes, old_rel, &mut plan.warnings);
            let converted = from_html(&html);
            let dir = dir_of_posix(old_rel);
            let stem = sanitize_file_name(stem_posix(old_rel));
            let desired = join_posix(dir, &format!("{stem}.md"));
            let doc_rel = unique_rel_path(&desired, &mut used_docs);
            if plan.entry_rel.is_none() {
                plan.entry_rel = Some(doc_rel.clone());
            }
            plan.documents.insert(doc_rel, converted.text);
            continue;
        }
        if is_markdown_path(old_rel) {
            let dir = dir_of_posix(old_rel);
            let stem = sanitize_file_name(stem_posix(old_rel));
            let desired = join_posix(dir, &format!("{stem}.md"));
            let doc_rel = unique_rel_path(&desired, &mut used_docs);
            if plan.entry_rel.is_none() {
                plan.entry_rel = Some(doc_rel.clone());
            }
            let doc_dir = dir_of_posix(&doc_rel);
            let old_dir = dir_of_posix(old_rel);
            let mut text = decode_text(bytes, old_rel, &mut plan.warnings);

            if options.normalize_wikilinks {
                text = normalize_wiki_embeds(
                    &text,
                    doc_dir,
                    assets_dir,
                    tree,
                    &asset_index,
                    &mut copied_sources,
                    &mut used_assets,
                    &mut plan,
                );
            }

            let rewritten = map_markdown_links(&text, |is_image, label, target| {
                let (resolved_old, anchor) = resolve_source_target(old_dir, target)?;
                if let Some(asset_rel) = copied_sources.get(&resolved_old) {
                    plan.links_rewritten += 1;
                    let rel = destination(&format!(
                        "{}{anchor}",
                        relative_posix_path(doc_dir, asset_rel)
                    ));
                    return Some(if is_image {
                        format!("![{label}]({rel})")
                    } else {
                        format!("[{label}]({rel})")
                    });
                }
                if let Some(asset_bytes) = tree.files.get(&resolved_old)
                    && !is_markdown_path(&resolved_old)
                {
                    let desired_asset = join_posix(
                        assets_dir,
                        &sanitize_file_name(file_name_posix(&resolved_old)),
                    );
                    let asset_rel = unique_rel_path(&desired_asset, &mut used_assets);
                    plan.assets.insert(asset_rel.clone(), asset_bytes.clone());
                    copied_sources.insert(resolved_old, asset_rel.clone());
                    plan.links_rewritten += 1;
                    let rel = destination(&format!(
                        "{}{anchor}",
                        relative_posix_path(doc_dir, &asset_rel)
                    ));
                    return Some(if is_image {
                        format!("![{label}]({rel})")
                    } else {
                        format!("[{label}]({rel})")
                    });
                }
                None
            });

            plan.documents.insert(doc_rel, rewritten);
        }
    }

    plan
}

fn import_epub_entry(
    old_rel: &str,
    bytes: &[u8],
    assets_dir: &str,
    used_docs: &mut HashSet<String>,
    used_assets: &mut HashSet<String>,
    plan: &mut ImportPlan,
) {
    let book = match epub::convert(bytes) {
        Ok(b) => b,
        Err(err) => {
            plan.warnings.push(ImportWarning {
                path: old_rel.to_owned(),
                message: format!("Failed to convert EPUB: {err}"),
            });
            return;
        }
    };
    super::localize::finalize_extracted_document(
        old_rel,
        &book.markdown,
        book.media,
        assets_dir,
        used_docs,
        used_assets,
        plan,
    );
}

fn build_asset_index(tree: &SourceTree) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for path in tree.files.keys() {
        if !is_markdown_path(path) {
            map.entry(file_name_posix(path).to_ascii_lowercase())
                .or_insert_with(|| path.clone());
        }
    }
    map
}

#[allow(
    clippy::too_many_arguments,
    reason = "legacy signature with many parameters; group semantically or convert to a method later"
)]
fn normalize_wiki_embeds(
    input: &str,
    doc_dir: &str,
    assets_dir: &str,
    tree: &SourceTree,
    asset_index: &HashMap<String, String>,
    copied_sources: &mut HashMap<String, String>,
    used_assets: &mut HashSet<String>,
    plan: &mut ImportPlan,
) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_fence = false;
    let mut fence_char = '`';

    for segment in input.split_inclusive('\n') {
        let (line, nl) = match segment.strip_suffix('\n') {
            Some(l) => (l, "\n"),
            None => (segment, ""),
        };
        let trimmed = line.trim_start();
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
        let mut cur = line;
        while let Some(pos) = cur.find("![[") {
            out.push_str(&cur[..pos]);
            let after = &cur[pos + 3..];
            if let Some(end) = after.find("]]") {
                let inner = &after[..end];
                let target = inner.split('|').next().unwrap_or(inner).trim();
                let key = file_name_posix(target).to_ascii_lowercase();
                if let Some(src_rel) = tree
                    .files
                    .get_key_value(target)
                    .map(|(k, _)| k.clone())
                    .or_else(|| asset_index.get(&key).cloned())
                    && let Some(bytes) = tree.files.get(&src_rel)
                {
                    let asset_rel = if let Some(existing) = copied_sources.get(&src_rel) {
                        existing.clone()
                    } else {
                        let desired =
                            join_posix(assets_dir, &sanitize_file_name(file_name_posix(&src_rel)));
                        let assigned = unique_rel_path(&desired, used_assets);
                        plan.assets.insert(assigned.clone(), bytes.clone());
                        copied_sources.insert(src_rel, assigned.clone());
                        assigned
                    };
                    let rel = destination(&relative_posix_path(doc_dir, &asset_rel));
                    out.push_str(&format!("![]({rel})"));
                    plan.links_rewritten += 1;
                    cur = &after[end + 2..];
                    continue;
                }
                out.push_str("![[");
                out.push_str(inner);
                out.push_str("]]");
                cur = &after[end + 2..];
            } else {
                out.push_str("![[");
                cur = after;
                break;
            }
        }
        out.push_str(cur);
        out.push_str(nl);
    }
    out
}

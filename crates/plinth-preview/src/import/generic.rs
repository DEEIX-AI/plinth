//! 通用导入器：支持 `.docx`、`.epub`、`.html` 及通用/Obsidian Markdown 目录或压缩包。

use super::Notice;
use std::collections::{HashMap, HashSet};

use crate::convert::destination;
use crate::epub;
use crate::markdown::from_html::from_html_resolving_images;

use super::feishu::{import_docx_entry, import_docxml_entry};
use super::localize::map_markdown_links;
use super::source::{
    SourceTree, decode_text, dir_of_posix, ext_lower, file_name_posix, format_markdown_link,
    is_docx_path, is_docxml_entry, is_markdown_path, join_posix, resolve_source_target, stem_posix,
};
use super::{
    ImportOptions, ImportPlan, ImportSource, relative_posix_path, sanitize_file_name,
    unique_rel_path,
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
    let mut embedded = HashMap::<String, String>::new();
    // Reserve original Markdown names before converted HTML pages, including
    // forward references. Wiki images keep their location when shared.
    let mut markdown = HashMap::new();
    let mut pages = HashMap::new();
    let mut reserve_page = |path: &str| {
        let name = format!("{}.md", sanitize_file_name(stem_posix(path)));
        let output = unique_rel_path(&join_posix(dir_of_posix(path), &name), &mut used_docs);
        plan.origins.insert(output.clone(), path.to_owned());
        pages.insert(path.to_owned(), output);
    };
    if kind == ImportSource::Markdown {
        for path in tree.files.keys().filter(|p| is_markdown_path(p)) {
            reserve_page(path);
        }
    }
    if matches!(kind, ImportSource::Html | ImportSource::Markdown) {
        for path in tree.files.keys().filter(|p| {
            matches!(ext_lower(p).as_str(), "html" | "htm")
                || (tree.single_file && kind == ImportSource::Html)
        }) {
            reserve_page(path);
        }
    }
    if kind == ImportSource::Markdown {
        let wiki = super::wiki::WikiImages::new(tree);
        for (path, bytes) in tree.files.iter().filter(|(p, _)| is_markdown_path(p)) {
            let text = decode_text(bytes, path, &mut plan.warnings);
            let text = wiki.collect(
                path,
                &text,
                options.normalize_wikilinks,
                &mut used_assets,
                &mut copied_sources,
                &mut plan,
            );
            markdown.insert(path, text);
        }
    }

    for (old_rel, bytes) in &tree.files {
        let ext = ext_lower(old_rel);
        if !tree.single_file {
            let matches = match kind {
                ImportSource::Docx => is_docx_path(old_rel) || is_docxml_entry(old_rel, bytes),
                ImportSource::Epub => ext == "epub",
                ImportSource::Html => matches!(ext.as_str(), "html" | "htm"),
                _ => true,
            };
            if !matches {
                continue;
            }
        }
        if (tree.single_file && kind == ImportSource::Docx) || is_docx_path(old_rel) {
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

            let dir = dir_of_posix(old_rel);
            let doc_rel = pages[old_rel].clone();
            if plan.entry_rel.is_none() {
                plan.entry_rel = Some(doc_rel.clone());
            }
            let doc_dir = dir_of_posix(&doc_rel);
            let converted = from_html_resolving_images(&html, |src| {
                let target = if src
                    .get(..5)
                    .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
                {
                    if let Some(rel) = embedded.get(src) {
                        rel.clone()
                    } else {
                        let Some((suffix, data)) = inline_image(src) else {
                            plan.warnings.push(Notice::Embedded.at(old_rel.clone()));
                            return None;
                        };
                        let rel = unique_rel_path(
                            &join_posix(assets_dir, &format!("image.{suffix}")),
                            &mut used_assets,
                        );
                        plan.origins.insert(rel.clone(), old_rel.clone());
                        plan.assets.insert(rel.clone(), data);
                        embedded.insert(src.to_owned(), rel.clone());
                        rel
                    }
                } else {
                    let Some((old, anchor)) = resolve_source_target(dir, src) else {
                        return Some(src.to_owned());
                    };
                    let Some(data) = tree.files.get(&old) else {
                        plan.warnings.push(Notice::ImageMissing.at(old_rel.clone()));
                        return Some(src.to_owned());
                    };
                    if !crate::image::is_image(std::path::Path::new(&old)) {
                        return Some(src.to_owned());
                    }
                    let asset = copied_sources.entry(old.clone()).or_insert_with(|| {
                        let name =
                            join_posix(assets_dir, &sanitize_file_name(file_name_posix(&old)));
                        let rel = unique_rel_path(&name, &mut used_assets);
                        plan.assets.insert(rel.clone(), data.clone());
                        rel
                    });
                    format!("{asset}{anchor}")
                };
                plan.links_rewritten += 1;
                Some(relative_posix_path(doc_dir, &target))
            });
            let rewritten = map_markdown_links(&converted.text, |image, label, target| {
                if image {
                    return None;
                }
                let (old, anchor) = resolve_source_target(dir, target)?;
                let output = if let Some(page) = pages.get(&old) {
                    page
                } else if crate::image::is_image(std::path::Path::new(&old)) {
                    // Notion exports file attachments as <a href>, not <img>.
                    let data = tree.files.get(&old)?;
                    copied_sources.entry(old.clone()).or_insert_with(|| {
                        let name =
                            join_posix(assets_dir, &sanitize_file_name(file_name_posix(&old)));
                        let rel = unique_rel_path(&name, &mut used_assets);
                        plan.assets.insert(rel.clone(), data.clone());
                        rel
                    })
                } else {
                    return None;
                };
                plan.links_rewritten += 1;
                Some(format_markdown_link(false, label, doc_dir, output, &anchor))
            });
            plan.documents.insert(doc_rel, rewritten);
            continue;
        }
        if is_markdown_path(old_rel) {
            let doc_rel = pages[old_rel].clone();
            if plan.entry_rel.is_none() {
                plan.entry_rel = Some(doc_rel.clone());
            }
            let doc_dir = dir_of_posix(&doc_rel);
            let old_dir = dir_of_posix(old_rel);
            let Some(text) = markdown.remove(old_rel) else {
                continue;
            };

            let rewritten = map_markdown_links(&text, |is_image, label, target| {
                let (resolved_old, anchor) = resolve_source_target(old_dir, target)?;
                if !is_image && let Some(page) = pages.get(&resolved_old) {
                    if page == &resolved_old {
                        return None;
                    }
                    plan.links_rewritten += 1;
                    let rel =
                        destination(&format!("{}{anchor}", relative_posix_path(doc_dir, page)));
                    return Some(format!("[{label}]({rel})"));
                }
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

    for (src, path) in copied_sources {
        plan.origins.insert(path, src);
    }
    plan
}

fn inline_image(src: &str) -> Option<(&'static str, Vec<u8>)> {
    use base64ct::{Base64, Encoding};
    let (meta, body) = src.split_once(',')?;
    let subtype = match meta.to_ascii_lowercase().as_str() {
        "data:image/png;base64" => "png",
        "data:image/jpeg;base64" | "data:image/jpg;base64" => "jpeg",
        "data:image/webp;base64" => "webp",
        "data:image/gif;base64" => "gif",
        _ => return None,
    };
    let limit = crate::export::MAX_INLINE_ASSET_BYTES as usize;
    if body.len() > limit.div_ceil(3) * 4 {
        return None;
    }
    let bytes = Base64::decode_vec(body).ok()?;
    if bytes.len() > limit {
        return None;
    }
    crate::image::probe_inline(&bytes, subtype)?;
    Some((subtype, bytes))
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
            plan.warnings
                .push(Notice::Epub.detail(old_rel.to_owned(), err));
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

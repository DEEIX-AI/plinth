//! Immutable conversion result shared by inspection and publication.
use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

pub(super) fn path_key(path: &str) -> String {
    path.nfc().collect::<String>().to_lowercase()
}

/// A snapshot of the source and the exact files to be published.
#[derive(Debug)]
pub struct PreparedImport {
    pub(super) report: ImportReport,
    evidence: Notice,
    pub(super) plan: ImportPlan,
    pub(super) source: PathBuf,
    pub(super) destination: PathBuf,
    pub(super) parent_scope: PathBuf,
    pub(super) revision: [u8; 32],
    pub(super) markdown: String,
    asset_outputs: BTreeMap<String, String>,
    manifest: Value,
}

impl PreparedImport {
    /// Planned counts and paths. No files have been written yet.
    pub fn report(&self) -> &ImportReport {
        &self.report
    }
    /// Localized explanation of source detection.
    pub fn evidence(&self) -> &'static str {
        self.evidence.label(plinth_i18n::trusted_locale())
    }
    /// Stable per-input dispositions and output sizes, excluding document contents.
    pub fn manifest(&self) -> &Value {
        &self.manifest
    }
    pub(super) fn files(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.plan
            .documents
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_bytes()))
            .chain(
                self.asset_outputs
                    .iter()
                    .map(|(p, b)| (p.as_str(), self.plan.assets[b].as_slice())),
            )
            .chain(std::iter::once((
                self.report.report_path.as_str(),
                self.markdown.as_bytes(),
            )))
    }
}

pub(super) fn revision(tree: &source::SourceTree) -> [u8; 32] {
    let mut hash = Sha256::new();
    let mut skipped = tree
        .warnings
        .iter()
        .map(|w| (&w.path, &w.message))
        .collect::<Vec<_>>();
    skipped.sort_unstable();
    hash.update(format!("{skipped:?}"));
    hash.update(format!("{:?}{:?}", tree.revisions, tree.archive_digest));
    for (path, bytes) in &tree.files {
        hash.update((path.len() as u64).to_le_bytes());
        hash.update(path);
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    }
    hash.finalize().into()
}

fn reserve_report(plan: &ImportPlan, assets: &BTreeMap<String, String>) -> Result<String, String> {
    let mut files = HashSet::new();
    let mut dirs = BTreeMap::new();
    for path in plan.documents.keys().chain(assets.keys()) {
        if source::validate_entry_path(path).as_ref() != Some(path) || !files.insert(path_key(path))
        {
            return Err(format!("Unsafe or conflicting output: {path}"));
        }
        for (offset, _) in path.match_indices('/') {
            let dir = &path[..offset];
            if let Some(prev) = dirs.insert(path_key(dir), dir)
                && prev != dir
            {
                return Err(format!("Directory name conflict: {dir} and {prev}"));
            }
        }
    }
    for (key, dir) in dirs {
        if !files.insert(key) {
            return Err(format!("File conflicts with directory: {dir}"));
        }
    }
    Ok(unique_rel_path("import-report.md", &mut files))
}

fn check_links(plan: &mut ImportPlan, assets: &BTreeMap<String, String>) {
    for (doc, text) in &plan.documents {
        let mut missing = std::collections::BTreeSet::new();
        let mut external_file = false;
        localize::map_markdown_links(text, |_, _, target| {
            external_file |= target
                .trim()
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("file:"));
            if let Some((p, _)) = source::resolve_source_target(source::dir_of_posix(doc), target)
                && !assets.contains_key(&p)
                && !plan.documents.contains_key(&p)
            {
                missing.insert(p);
            }
            None
        });
        if external_file {
            plan.warnings
                .push(Notice::ExternalFile.at(plan.origins.get(doc).unwrap_or(doc)));
        }
        for path in missing {
            plan.warnings.push(
                Notice::Unresolved.detail(plan.origins.get(doc).unwrap_or(doc).clone(), path),
            );
        }
    }
}

fn account_inputs(
    tree: &source::SourceTree,
    kind: ImportSource,
    plan: &mut ImportPlan,
    asset_outputs: &BTreeMap<String, String>,
) -> (Vec<Value>, BTreeMap<&'static str, usize>) {
    let mut mapping = BTreeMap::<&str, Vec<&str>>::new();
    for (out, buffer) in plan.documents.keys().map(|k| (k, k)).chain(asset_outputs) {
        if let Some(src) = plan.origins.get(buffer) {
            mapping.entry(src).or_default().push(out);
        }
    }
    let mut inputs = Vec::new();
    let mut counts = BTreeMap::from([
        ("normal", 0usize),
        ("degraded", 0),
        ("skipped", 0),
        ("failed", 0),
        ("unprocessed", 0),
    ]);
    let mut issues = HashSet::new();
    for warning in &plan.warnings {
        issues.insert(
            plan.origins
                .get(&warning.path)
                .unwrap_or(&warning.path)
                .clone(),
        );
        issues.insert(warning.path.clone());
    }

    for (path, bytes) in &tree.files {
        let outputs = mapping.get(path.as_str()).cloned().unwrap_or_default();
        let csv = kind == ImportSource::Notion && source::ext_lower(path) == "csv";
        let status = if csv {
            plan.warnings.push(Notice::Csv.at(path.clone()));
            "degraded"
        } else if outputs.is_empty() {
            if issues.contains(path) {
                "failed"
            } else {
                let reason = if kind == ImportSource::Notion && path == "index.html" {
                    Notice::Index
                } else {
                    Notice::Unused
                };
                plan.warnings.push(reason.at(path));
                "skipped"
            }
        } else if issues.contains(path) {
            "degraded"
        } else {
            "normal"
        };
        *counts.entry(status).or_default() += 1;
        inputs.push(json!({
            "path": format!("{}{path}",tree.wrapper),
            "bytes": bytes.len(),
            "sha256": format!("{:x}",Sha256::digest(bytes)),
            "status": status,
            "outputs": outputs
        }));
    }
    for w in &tree.warnings {
        counts.entry("skipped").and_modify(|v| *v += 1);
        inputs.push(json!({"path":w.path,"status":"skipped","reason":w.message,"outputs":[]}));
    }
    (inputs, counts)
}

/// Convert locally in memory. Pass no fetcher for a strictly offline preflight.
///
/// # Errors
/// Rejects unsafe scopes, unsupported conversions and output conflicts.
pub fn prepare_import(
    source_path: &Path,
    dest: &Path,
    options: &ImportOptions,
    fetcher: Option<ImageFetcher<'_>>,
) -> Result<PreparedImport, String> {
    prepare_with_assets(source_path, dest, options, fetcher, |plan| {
        plan.assets.keys().map(|p| (p.clone(), p.clone())).collect()
    })
}

// The image policy rewrites references and returns output -> original buffer.
// Keep it before validation and accounting so shared bytes need only one copy.
pub(super) fn prepare_with_assets(
    source_path: &Path,
    dest: &Path,
    options: &ImportOptions,
    fetcher: Option<ImageFetcher<'_>>,
    assign: impl FnOnce(&mut ImportPlan) -> BTreeMap<String, String>,
) -> Result<PreparedImport, String> {
    let output_dir = publish::target(source_path, dest)?;
    let mut tree = source::SourceTree::load(source_path)?;
    tree.warnings
        .sort_by(|a, b| (&a.path, &a.message).cmp(&(&b.path, &b.message)));
    let detection = source::classify(&tree);
    let kind = match options.source {
        ImportSource::Auto => detection.kind,
        other => other,
    };
    let html = detection.formats.contains_key("html") && !detection.index_only;
    if kind == ImportSource::Notion && html {
        return Err(plinth_i18n::trusted!("import-report-notion-error").into());
    }
    let assets_dir = clean_assets_dir(&options.assets_dir);
    let mut plan = match kind {
        ImportSource::Notion => notion::convert(&tree, &assets_dir),
        ImportSource::Feishu => feishu::convert(&tree, &assets_dir),
        _ => generic::convert(&tree, kind, &assets_dir, options),
    };
    if html && detection.notion {
        for path in tree
            .files
            .keys()
            .filter(|p| matches!(source::ext_lower(p).as_str(), "htm" | "html"))
        {
            plan.warnings.push(Notice::NotionHtml.at(path.clone()));
        }
    }
    if plan.documents.is_empty() {
        let reason = plan
            .warnings
            .first()
            .or(tree.warnings.first())
            .map(|w| format!(" {}: {}", w.path, w.localized_message()))
            .unwrap_or_default();
        return Err(format!(
            "{}{reason}",
            plinth_i18n::trusted!("import-report-empty")
        ));
    }
    let remote_images_localized = if options.localize_images
        && let Some(fetch) = fetcher
    {
        localize::localize_remote_images(&mut plan, &assets_dir, fetch)
    } else {
        0
    };
    let mut asset_outputs = assign(&mut plan);
    for pinned in &plan.wiki_paths {
        if let Some(buffer) = asset_outputs.insert(pinned.clone(), pinned.clone())
            && buffer != *pinned
        {
            return Err(format!("Image policy conflicts with Wiki path: {pinned}"));
        }
    }
    if asset_outputs.values().any(|p| !plan.assets.contains_key(p)) {
        return Err("Image policy references missing asset data".into());
    }
    check_links(&mut plan, &asset_outputs);
    let report_name = reserve_report(&plan, &asset_outputs)?;
    let (inputs, counts) = account_inputs(&tree, kind, &mut plan, &asset_outputs);
    let revision = revision(&tree);
    if !tree.wrapper.is_empty() {
        for warning in &mut plan.warnings {
            if tree.files.contains_key(&warning.path) {
                warning.path.insert_str(0, &tree.wrapper);
            }
        }
    }
    plan.warnings.extend(tree.warnings);
    let entry_document = plan
        .entry_rel
        .as_ref()
        .or_else(|| plan.documents.keys().next())
        .map(|p| output_dir.join(p));
    let report = ImportReport {
        report_path: report_name,
        source_kind: kind,
        output_dir,
        entry_document,
        documents_imported: plan.documents.len(),
        assets_copied: asset_outputs.len(),
        remote_images_localized,
        links_rewritten: plan.links_rewritten,
        front_matter_injected: plan.front_matter_injected,
        warnings: std::mem::take(&mut plan.warnings),
    };
    let markdown = report.to_markdown();
    let mut prepared = PreparedImport {
        evidence: detection.reason,
        parent_scope: publish::scope(&report.output_dir)?,
        report,
        plan,
        source: source_path.into(),
        destination: dest.into(),
        revision,
        markdown,
        asset_outputs,
        manifest: Value::Null,
    };
    let mut required = 0u64;
    let outputs: Vec<_> = prepared
        .files()
        .map(|(path, data)| {
            required += data.len() as u64;
            let role = if path == prepared.report.report_path {
                "report"
            } else if prepared.plan.documents.contains_key(path) {
                "document"
            } else {
                "asset"
            };
            json!({"path":path,"kind":role,"bytes":data.len()})
        })
        .collect();
    prepared.manifest = json!({
        "detected_source": detection.kind.as_str(),
        "evidence": detection.reason.label(plinth_i18n::Locale::EnUs),
        "formats": detection.formats,
        "notion_ids": detection.notion,
        "requested_format": options.source.as_str(),
        "report_path": prepared.report.report_path,
        "required_bytes": required,
        "input_count": inputs.len(),
        "counts": counts,
        "csv_rows": prepared.plan.csv_rows,
        "inputs": inputs,
        "outputs": outputs
    });
    Ok(prepared)
}

#[cfg(test)]
mod tests;

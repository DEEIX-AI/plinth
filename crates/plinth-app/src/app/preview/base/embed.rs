//! Markdown 文档内嵌 `.base` 视图（代码块与 `![[...base]]`）解析与封面准备。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use plinth_backend::fs;
use plinth_core::Lines as _;
use plinth_preview::base::{
    BaseSpec, NoteRecord, ViewOverrides, evaluate_view_with_this, parse_base_embed_url,
};

use super::{ResolvedEmbedSpec, find_asset_in_dir, resolve_cover_path};
use crate::app::App;

impl App {
    pub(crate) fn resolve_base_file_path(
        &self,
        doc_path: Option<&Path>,
        target: &str,
    ) -> Option<PathBuf> {
        let rel = Path::new(target.trim());
        let root = self.base_query_root(doc_path);
        let canon_root = root
            .as_deref()
            .map(|r| plinth_config::files::canonicalize(r).unwrap_or_else(|_| r.to_path_buf()));

        if let Some(doc_parent) = doc_path.and_then(Path::parent) {
            let cand = doc_parent.join(rel);
            if fs::is_file(&cand) {
                return Some(plinth_config::files::canonicalize(&cand).unwrap_or(cand));
            }
        }
        if let Some(root) = root.as_deref() {
            let cand = root.join(rel);
            if fs::is_file(&cand) {
                return Some(plinth_config::files::canonicalize(&cand).unwrap_or(cand));
            }
        }
        if rel.components().count() == 1
            && let (Some(croot), Some(fname)) = (canon_root.as_deref(), rel.file_name())
        {
            return find_asset_in_dir(croot, fname, 0);
        }
        None
    }

    pub(crate) fn prepare_markdown_base_resolver(
        &mut self,
        doc_path: Option<&Path>,
        parsed: &plinth_preview::markdown::Markdown,
    ) -> Option<MarkdownBaseEmbedResolver> {
        if !markdown_has_base_embeds(parsed) {
            return None;
        }
        self.sync_base_records(doc_path);
        let root = self.preview.base.query_root.clone();
        let canon_root = root
            .as_deref()
            .map(|r| plinth_config::files::canonicalize(r).unwrap_or_else(|_| r.to_path_buf()));

        let this_record = self.editor.active().and_then(|doc| {
            let rope = doc.text().rope()?;
            let text = rope.to_string();
            let p = doc.path.as_deref().or(doc_path)?;
            let rel = match (&root, &canon_root) {
                (Some(r), Some(cr)) => {
                    let cp =
                        plinth_config::files::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                    p.strip_prefix(r)
                        .ok()
                        .or_else(|| cp.strip_prefix(cr).ok())
                        .map(|rp| rp.to_string_lossy().into_owned())
                        .unwrap_or_else(|| {
                            p.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        })
                }
                _ => p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            };
            Some(NoteRecord::from_source(
                rel,
                text.len() as u64,
                0,
                "",
                &text,
            ))
        });

        let standalone = doc_path.map_or_else(
            || self.editor.root().is_none(),
            |path| self.workspace_folder_of(path).is_none(),
        );
        let targets = collect_markdown_base_targets(parsed);
        let mut file_specs = HashMap::new();
        for target in targets {
            let key = target.to_ascii_lowercase();
            if file_specs.contains_key(&key) {
                continue;
            }
            let Some(resolved) = self.resolve_base_file_path(doc_path, &target) else {
                // Leave unresolved targets out so the resolver can distinguish
                // missing workspace context from a missing file.
                continue;
            };
            let title = resolved
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&target)
                .to_owned();
            let resolved_canon =
                plinth_config::files::canonicalize(&resolved).unwrap_or_else(|_| resolved.clone());

            let open_src = self.editor.documents.iter().find_map(|d| {
                let p = d.path.as_deref()?;
                let c = plinth_config::files::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                (c == resolved_canon || p == resolved)
                    .then(|| d.text().substring(0, d.text().end_pos()))
            });

            let parsed_spec = if let Some(src) = open_src {
                BaseSpec::parse(&src).map_err(|e| e.message)
            } else {
                let meta = fs::metadata(&resolved).ok();
                let len = meta.map_or(0, |m| m.len);
                let stamp = meta.and_then(|m| m.modified);
                if let Some((cs, cl, cached)) = self.preview.base.embed_base_cache.get(&resolved)
                    && *cs == stamp
                    && *cl == len
                {
                    cached
                        .as_ref()
                        .map(|(_, s)| s.clone())
                        .map_err(Clone::clone)
                } else {
                    let loaded = fs::read_to_string(&resolved)
                        .map_err(|e| e.to_string())
                        .and_then(|src| {
                            BaseSpec::parse(&src)
                                .map(|s| (src, s))
                                .map_err(|e| e.message)
                        });
                    let out = loaded
                        .as_ref()
                        .map(|(_, s)| s.clone())
                        .map_err(Clone::clone);
                    self.preview
                        .base
                        .embed_base_cache
                        .insert(resolved.clone(), (stamp, len, loaded));
                    out
                }
            };

            match parsed_spec {
                Ok(spec) => {
                    file_specs.insert(key, Ok((title, target.clone(), spec)));
                }
                Err(msg) => {
                    file_specs.insert(key, Err((title, msg, Some(target.clone()))));
                }
            }
        }

        Some(MarkdownBaseEmbedResolver {
            standalone,
            records: self.preview.base.records.clone(),
            record_paths: self.preview.base.record_paths.clone(),
            query_root: root,
            canon_root,
            this_record,
            embed_views: self.preview.base.embed_views.clone(),
            file_specs,
        })
    }
}
pub(crate) struct MarkdownBaseEmbedResolver {
    standalone: bool,
    records: Arc<Vec<NoteRecord>>,
    record_paths: Arc<Vec<PathBuf>>,
    query_root: Option<PathBuf>,
    canon_root: Option<PathBuf>,
    this_record: Option<NoteRecord>,
    embed_views: HashMap<String, usize>,
    file_specs: HashMap<String, ResolvedEmbedSpec>,
}

impl MarkdownBaseEmbedResolver {
    fn build_ready(
        &self,
        embed_key: String,
        title: String,
        source_url: Option<String>,
        spec: &BaseSpec,
        active_view: usize,
    ) -> plinth_typeset::BaseEmbedResult {
        let idx = active_view.min(spec.views.len().saturating_sub(1));
        let evaluated = evaluate_view_with_this(
            spec,
            idx,
            &self.records,
            &ViewOverrides::default(),
            self.this_record.as_ref(),
        );
        let mut cover_paths = HashMap::new();
        if let (Some(root), Some(canon_root)) =
            (self.query_root.as_deref(), self.canon_root.as_deref())
        {
            for group in &evaluated.groups {
                for row in &group.rows {
                    let Some(raw) = &row.cover else {
                        continue;
                    };
                    if cover_paths.contains_key(raw) {
                        continue;
                    }
                    let note_parent = self
                        .record_paths
                        .get(row.record_index)
                        .and_then(|p| p.parent())
                        .unwrap_or(root);
                    if let Some(resolved) = resolve_cover_path(root, canon_root, note_parent, raw) {
                        cover_paths.insert(raw.clone(), resolved);
                    }
                }
            }
        }
        let view = &spec.views[idx];
        let views = spec
            .views
            .iter()
            .map(|v| (v.name.clone(), v.kind))
            .collect();
        plinth_typeset::BaseEmbedResult::Ready(Box::new(plinth_typeset::BaseEmbedData {
            embed_key,
            title,
            source_url,
            views,
            active_view: idx,
            view_kind: view.kind,
            card_size: view.card_size,
            column_sizes: view.column_sizes.clone(),
            evaluated,
            cover_paths,
        }))
    }
}

impl plinth_typeset::BaseEmbedResolver for MarkdownBaseEmbedResolver {
    fn resolve_inline(&self, yaml: &str) -> plinth_typeset::BaseEmbedResult {
        let hash = yaml.bytes().fold(14_695_981_039_346_656_037_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(1_099_511_628_211)
        });
        let embed_key = format!("inline:{hash:016x}");
        match BaseSpec::parse(yaml) {
            Ok(spec) => {
                let idx = self.embed_views.get(&embed_key).copied().unwrap_or(0);
                self.build_ready(embed_key, String::new(), None, &spec, idx)
            }
            Err(err) => plinth_typeset::BaseEmbedResult::Error {
                title: plinth_i18n::t!("base-parse-error").to_owned(),
                message: err.message,
                source_url: None,
            },
        }
    }

    fn resolve_file(
        &self,
        target: &str,
        view_name: Option<&str>,
    ) -> plinth_typeset::BaseEmbedResult {
        let embed_key = match view_name {
            Some(v) => format!("file:{target}#{v}"),
            None => format!("file:{target}"),
        };
        let lookup = target.to_ascii_lowercase();
        match self.file_specs.get(&lookup) {
            Some(Ok((title, src, spec))) => {
                if let Some(view) = view_name.map(str::trim).filter(|v| !v.is_empty())
                    && !spec.views.iter().any(|v| v.name.eq_ignore_ascii_case(view))
                {
                    return plinth_typeset::BaseEmbedResult::Error {
                        title: target.to_owned(),
                        message: plinth_i18n::t!("base-embed-view-missing", view = view),
                        source_url: Some(src.clone()),
                    };
                }
                let idx = self
                    .embed_views
                    .get(&embed_key)
                    .copied()
                    .unwrap_or_else(|| spec.resolve_view_index(view_name));
                self.build_ready(embed_key, title.clone(), Some(src.clone()), spec, idx)
            }
            Some(Err((title, message, source_url))) => plinth_typeset::BaseEmbedResult::Error {
                title: title.clone(),
                message: message.clone(),
                source_url: source_url.clone(),
            },
            None if self.standalone => {
                plinth_typeset::BaseEmbedResult::NeedsWorkspace(target.to_owned())
            }
            None => plinth_typeset::BaseEmbedResult::Error {
                title: target.to_owned(),
                message: plinth_i18n::t!("base-embed-not-found").to_owned(),
                source_url: None,
            },
        }
    }
}

pub(crate) fn markdown_has_base_embeds(parsed: &plinth_preview::markdown::Markdown) -> bool {
    fn walk(blocks: &[plinth_preview::markdown::Block]) -> bool {
        use plinth_preview::markdown::Block;
        blocks.iter().any(|b| match b {
            Block::Code { lang, .. } if lang.eq_ignore_ascii_case("base") => true,
            Block::Paragraph(inline)
                if inline.images.len() == 1
                    && inline.text.trim() == "\u{FFFC}"
                    && parse_base_embed_url(&inline.images[0].url).is_some() =>
            {
                true
            }
            Block::Quote(_, inner)
            | Block::Footnote(_, inner)
            | Block::Details { blocks: inner, .. } => walk(inner),
            Block::List(_, items) => items.iter().any(|item| walk(&item.blocks)),
            _ => false,
        })
    }
    parsed.render_index.base_fences > 0 || (parsed.render_index.images > 0 && walk(&parsed.blocks))
}

fn collect_markdown_base_targets(parsed: &plinth_preview::markdown::Markdown) -> Vec<String> {
    fn walk(blocks: &[plinth_preview::markdown::Block], out: &mut Vec<String>) {
        use plinth_preview::markdown::Block;
        for b in blocks {
            match b {
                Block::Paragraph(inline)
                    if inline.images.len() == 1 && inline.text.trim() == "\u{FFFC}" =>
                {
                    if let Some((target, _)) = parse_base_embed_url(&inline.images[0].url) {
                        out.push(target);
                    }
                }
                Block::Quote(_, inner)
                | Block::Footnote(_, inner)
                | Block::Details { blocks: inner, .. } => walk(inner, out),
                Block::List(_, items) => {
                    for item in items {
                        walk(&item.blocks, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&parsed.blocks, &mut out);
    out
}

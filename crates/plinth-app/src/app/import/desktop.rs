//! Offline desktop import. The reviewed plan is consumed exactly once.
use plinth_config::{WorkspaceLayout, files};
use plinth_i18n::t;
use plinth_preview::import::{
    ImportOptions, ImportReport, ImportSource, PreparedImport, prepare_import_with_images,
};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use super::ImportFormat;
use crate::app::{AlertButton, App, DesktopPick, NoticeKind, Pick, WorkspaceEvent};

mod review;

/// The source and window context survive the system destination picker.
#[derive(Clone, Debug)]
pub struct ImportRequest {
    source: PathBuf,
    dest: PathBuf,
    root: Option<PathBuf>,
    format: ImportSource,
    open: bool,
}

#[derive(Debug)]
pub(crate) enum ImportOutcome {
    Review(Box<review::Review>),
    Publish(ImportRequest, Box<PreparedImport>, Option<PathBuf>),
    Target(ImportRequest),
    Retry(ImportRequest),
    Finished(ImportRequest, Result<ImportReport, String>),
    Open(PathBuf),
    Reveal(PathBuf),
    Cancelled,
}

impl ImportRequest {
    fn publish(
        &self,
        plan: PreparedImport,
        owner: Option<PathBuf>,
        cancel: &AtomicBool,
    ) -> Result<ImportReport, String> {
        let out = &plan.report().output_dir;
        let parent = out.parent().ok_or("No destination parent")?;
        if let Some(locks) = files::locks_dir() {
            let source = files::canonicalize(&self.source).map_err(|e| e.to_string())?;
            if locks
                .ancestors()
                .find_map(|p| files::canonicalize(p).ok())
                .is_some_and(|p| p.starts_with(source))
            {
                return Err("Lock directory inside source".into());
            }
        }
        let _locks = WorkspaceLayout::try_write_locks(
            [parent, out.as_path()].into_iter().chain(owner.as_deref()),
        )
        .map_err(|e| e.to_string())?;
        plan.publish_cancellable(|| cancel.load(Ordering::Relaxed))
    }
}

impl App {
    pub(crate) fn start_import(&mut self, format: ImportFormat) {
        if !self.offer_cancel_import() {
            self.pick(Pick::Desktop(DesktopPick::Import(format)));
        }
    }

    fn offer_cancel_import(&mut self) -> bool {
        if let Some(token) = self.tasks.import_cancel.clone() {
            self.show_alert(
                t!("import-in-progress"),
                t!("import-stop-detail"),
                vec![
                    AlertButton::destructive(t!("import-stop")),
                    AlertButton::cancel(t!("import-continue")),
                ],
                None,
                move |i, _| {
                    if i == 0 {
                        token.store(true, Ordering::Relaxed);
                    }
                    None
                },
            );
        }
        self.tasks.import_cancel.is_some()
    }

    pub(crate) fn finish_import(&mut self, format: ImportFormat, source: PathBuf) {
        let stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !matches!(*s, "" | "." | ".."))
            .unwrap_or("Imported");
        let root = self.editor.root().map(Path::to_owned);
        let dest = if let Some(root) = &root {
            root.join("Imported").join(stem)
        } else {
            source
                .parent()
                .unwrap_or(Path::new("."))
                .join(format!("{stem}-imported"))
        };
        let format = match format {
            ImportFormat::Auto | ImportFormat::MarkdownFolder => ImportSource::Auto,
            ImportFormat::Notion => ImportSource::Notion,
            ImportFormat::Feishu => ImportSource::Feishu,
            ImportFormat::Docx => ImportSource::Docx,
        };
        self.preflight(ImportRequest {
            source,
            dest,
            root,
            format,
            open: self.config.import_open_after.unwrap_or(true),
        });
    }

    pub(in crate::app) fn change_import_target(
        &mut self,
        mut request: ImportRequest,
        parent: PathBuf,
    ) {
        if let Some(name) = request.dest.file_name() {
            request.dest = parent.join(name);
            self.preflight(request);
        }
    }

    fn preflight(&mut self, request: ImportRequest) {
        if request.root.as_deref() != self.editor.root() {
            self.flash(t!("import-stale"));
            return;
        }
        let (location, raw) = self.image_destination();
        let images = ImportImages {
            location,
            folder: crate::app::editor::paste::expand_folder_date(raw).into_owned(),
            assets_dir: resolve_import_assets_dir((location, raw)),
            name: self.effective_image_name().map(str::to_owned),
            stamp: crate::app::editor::paste::local_stamp(),
        };

        let options = ImportOptions {
            source: request.format,
            assets_dir: images.assets_dir.clone(),
            localize_images: false,
            normalize_wikilinks: false,
        };
        let owner = self.workspace_folder_of(&request.dest);
        self.import_job(t!("import-scanning"), move |token| {
            let result =
                if request.root.as_ref().is_some_and(|root| {
                    request.dest.parent() == Some(root.join("Imported").as_path())
                }) && request
                    .dest
                    .parent()
                    .is_some_and(plinth_backend::fs::is_symlink)
                {
                    Err(t!("import-linked-folder").to_owned())
                } else {
                    prepare_import_with_images(
                        &request.source,
                        &request.dest,
                        &options,
                        None,
                        &|doc, asset| images.path(doc, asset),
                    )
                };
            if token.load(Ordering::Relaxed) {
                return ImportOutcome::Cancelled;
            }
            ImportOutcome::Review(Box::new(review::Review::new(request, result, owner)))
        });
    }

    fn import_job(
        &mut self,
        label: &str,
        run: impl FnOnce(Arc<AtomicBool>) -> ImportOutcome + Send + 'static,
    ) {
        if self.tasks.import_cancel.is_some() {
            self.flash(t!("import-in-progress"));
            return;
        }
        let token = Arc::new(AtomicBool::new(false));
        self.tasks.import_cancel = Some(token.clone());
        if let Some(proxy) = self.link.proxy.clone() {
            self.flash(label);
            plinth_editor::background::spawn_blocking(move || {
                let _ = proxy.send_event(WorkspaceEvent::ImportDone(Box::new(run(token))).into());
            });
        } else {
            self.finish_import_done(run(token));
        }
    }

    pub(in crate::app) fn finish_import_done(&mut self, outcome: ImportOutcome) {
        use ImportOutcome::*;
        match outcome {
            Review(review) => {
                self.tasks.import_cancel = None;
                if review.request.root.as_deref() != self.editor.root()
                    || self.workspace_folder_of(&review.request.dest) != review.owner
                {
                    self.flash(t!("import-stale"));
                    return;
                }
                review.show(self);
            }
            Publish(request, plan, original_owner) => {
                let owner = self.workspace_folder_of(&plan.report().output_dir);
                if request.root.as_deref() != self.editor.root() || owner != original_owner {
                    self.flash(t!("import-stale"));
                    return;
                }
                self.import_job(t!("import-started"), move |token| {
                    let result = request.publish(*plan, owner, &token);
                    Finished(request, result)
                });
            }
            Retry(request) => self.preflight(request),
            Target(request) => {
                self.pick(Pick::Desktop(DesktopPick::ImportTarget(Box::new(request))))
            }
            Open(path) => self.open_path(&path),
            Reveal(path) => self.reveal_in_file_manager(&path),
            Cancelled => {
                self.tasks.import_cancel = None;
                self.flash(t!("import-cancelled"));
            }
            Finished(request, result) => {
                self.tasks.import_cancel = None;
                let report = match result {
                    Ok(report) => report,
                    Err(error) => {
                        let message = t!("import-failed", error = error);
                        if !self.show_alert(
                            t!("menu-import-group"),
                            &message,
                            vec![AlertButton::cancel(t!("common-close"))],
                            None,
                            |_, _| None,
                        ) {
                            self.notify(NoticeKind::Error, message);
                        }
                        return;
                    }
                };
                if request.root.as_deref() == self.editor.root() {
                    if let Some(ws) = self.editor.workspace.as_mut() {
                        ws.refresh();
                    }
                    if request.open
                        && let Some(entry) = &report.entry_document
                    {
                        self.open_path(entry);
                    }
                }
                review::completed(self, report);
                self.request_redraw();
            }
        }
    }
}
struct ImportImages {
    location: plinth_editor::paste::ImageLocation,
    folder: String,
    assets_dir: String,
    name: Option<String>,
    stamp: String,
}

impl ImportImages {
    fn path(&self, doc: &Path, asset: &Path) -> Option<PathBuf> {
        use plinth_editor::paste::{self, ImageLocation};
        let template = self.name.as_deref().filter(|n| !n.trim().is_empty());
        let folder = if matches!(
            self.location,
            ImageLocation::DocumentFolder | ImageLocation::WorkspaceFolder
        ) && !self.folder.contains("..")
        {
            self.location
                .resolve(Some(Path::new("")), doc, &self.folder.replace('\\', "/"))
        } else {
            PathBuf::from(&self.assets_dir)
        };
        let file = if let Some(name) = template {
            let mut path = PathBuf::from(paste::image_name(doc, Some(name), || self.stamp.clone()));
            path.set_extension(asset.extension()?);
            path
        } else {
            PathBuf::from(asset.file_name()?)
        };
        Some(folder.join(file))
    }
}

fn resolve_import_assets_dir(
    (location, raw): (plinth_editor::paste::ImageLocation, &str),
) -> String {
    // Imports own a new directory. Only reuse a relative subfolder inside it.
    use plinth_editor::paste::ImageLocation;
    if !matches!(
        location,
        ImageLocation::DocumentFolder | ImageLocation::WorkspaceFolder
    ) {
        return "assets".to_owned();
    }
    let raw = crate::app::editor::paste::expand_folder_date(raw);
    let trimmed = raw
        .trim()
        .trim_start_matches("./")
        .trim_matches(['/', '\\']);
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed.contains("${filename}")
        || trimmed.contains("..")
    {
        "assets".to_owned()
    } else {
        trimmed.replace('\\', "/")
    }
}

#[cfg(test)]
#[test]
fn imports_reuse_only_safe_subfolders_from_the_effective_destination() {
    use plinth_editor::paste::ImageLocation;
    for (project, expected) in [
        (None, "pics"),
        (Some("./local"), "local"),
        (Some("${workspace}/images"), "images"),
        (Some("${workspace}"), "assets"),
        (Some("../shared"), "assets"),
        (Some("docs/${filename}"), "assets"),
    ] {
        let effective = ImageLocation::parse(project, Some("pics"));
        assert_eq!(resolve_import_assets_dir(effective), expected);
    }
}

#[cfg(not(test))]
pub(in crate::app) fn curl_fetch_image(url: &str) -> Result<Vec<u8>, String> {
    crate::web::fetch_public_bytes(url, 20_971_520, std::time::Duration::from_secs(15))
}

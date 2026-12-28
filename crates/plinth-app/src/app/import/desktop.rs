//! 桌面端多源批量导入执行、报告提示、图片目录解析与网络图片抓取。

use std::path::{Path, PathBuf};

use plinth_i18n::t;
use plinth_preview::import::{ImportOptions, ImportReport, ImportSource, import_path_with_images};

use super::ImportFormat;
use crate::app::{App, NoticeKind, WorkspaceEvent};

/// 后台批量导入完成后的结果。
#[derive(Debug)]
pub(crate) struct ImportOutcome {
    open_after: bool,
    result: Result<ImportReport, String>,
}

struct ImportJob<'a> {
    source: &'a Path,
    dest: &'a Path,
    format: ImportFormat,
    images: ImportImages,
    localize_images: bool,
    open_after: bool,
}

fn run_import_job(job: ImportJob<'_>) -> ImportOutcome {
    let ImportJob {
        source,
        dest,
        format,
        images,
        localize_images,
        open_after,
    } = job;
    let options = ImportOptions {
        source: format.to_source(),
        assets_dir: images.assets_dir.clone(),
        localize_images,
        normalize_wikilinks: false,
    };
    #[cfg(not(test))]
    let fetcher =
        localize_images.then_some(&curl_fetch_image as &dyn Fn(&str) -> Result<Vec<u8>, String>);
    #[cfg(test)]
    let fetcher: Option<plinth_preview::import::ImageFetcher<'_>> = None;
    ImportOutcome {
        open_after,
        result: import_path_with_images(source, dest, &options, fetcher, &|doc, asset| {
            images.path(doc, asset)
        }),
    }
}

impl ImportFormat {
    fn to_source(self) -> ImportSource {
        match self {
            Self::Auto => ImportSource::Auto,
            Self::Notion => ImportSource::Notion,
            Self::Feishu => ImportSource::Feishu,
            Self::Docx => ImportSource::Docx,
            Self::MarkdownFolder => ImportSource::Markdown,
        }
    }
}

impl App {
    /// 执行多源非破坏性导入：写入新目录、按需本地化图片并打开入口文档或报告。
    pub(crate) fn finish_import(&mut self, format: ImportFormat, source: PathBuf) {
        if self.tasks.importing {
            self.flash(t!("import-in-progress"));
            return;
        }
        let stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Imported");

        let dest = if let Some(root) = self.editor.root() {
            root.join("Imported").join(stem)
        } else {
            let parent = source.parent().unwrap_or_else(|| Path::new("."));
            parent.join(format!("{stem}-imported"))
        };

        let owner = self.workspace_folder_of(&dest);
        let localize_images = self.config.import_localize_images.unwrap_or(true);
        let open_after = self.config.import_open_after.unwrap_or(true);
        let (location, raw) = self.image_destination();
        let images = ImportImages {
            location,
            folder: crate::app::editor::paste::expand_folder_date(raw).into_owned(),
            assets_dir: resolve_import_assets_dir((location, raw)),
            name: self.effective_image_name().map(str::to_owned),
            stamp: crate::app::editor::paste::local_stamp(),
        };

        let run = move || {
            let _lock = match crate::app::workspace::note_io::acquire_workspace_write_lock(
                owner.as_deref(),
            ) {
                Ok(lock) => lock,
                Err(error) => {
                    return ImportOutcome {
                        open_after,
                        result: Err(error),
                    };
                }
            };
            if owner.is_some() && dest.parent().is_some_and(plinth_backend::fs::is_symlink) {
                return ImportOutcome {
                    open_after,
                    result: Err(t!("import-linked-folder").to_owned()),
                };
            }
            run_import_job(ImportJob {
                source: &source,
                dest: &dest,
                format,
                images,
                localize_images,
                open_after,
            })
        };
        if let Some(proxy) = self.link.proxy.clone() {
            self.tasks.importing = true;
            self.flash(t!("import-started"));
            plinth_editor::background::spawn_blocking(move || {
                let _ = proxy.send_event(WorkspaceEvent::ImportDone(Box::new(run())).into());
            });
        } else {
            self.finish_import_done(run());
        }
    }

    pub(in crate::app) fn finish_import_done(&mut self, outcome: ImportOutcome) {
        self.tasks.importing = false;
        let report = match outcome.result {
            Ok(report) => report,
            Err(error) => {
                self.notify(NoticeKind::Error, t!("import-failed", error = error));
                return;
            }
        };

        let docs = report.documents_imported.to_string();
        let assets = report.assets_copied.to_string();
        let links = report.links_rewritten.to_string();
        if report.warnings.is_empty() {
            self.flash(t!(
                "import-done",
                docs = docs.as_str(),
                assets = assets.as_str(),
                links = links.as_str()
            ));
        } else {
            let warnings = report.warnings.len().to_string();
            self.notify(
                NoticeKind::Warning,
                t!(
                    "import-done-warnings",
                    docs = docs.as_str(),
                    assets = assets.as_str(),
                    warnings = warnings.as_str()
                ),
            );
        }

        if let Some(ws) = self.editor.workspace.as_mut() {
            ws.refresh();
        }

        if outcome.open_after {
            if let Some(entry) = &report.entry_document {
                self.open_path(entry);
            } else if self.editor.root().is_none() {
                self.open_folder(&report.output_dir);
            }
        }
        self.request_redraw();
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

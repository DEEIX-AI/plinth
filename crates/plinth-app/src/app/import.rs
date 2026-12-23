//! 多源批量导入：Notion / 飞书 / Word (`.docx`) / Markdown 文件夹与压缩包迁入新目录，并输出结构化报告。

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use plinth_i18n::t;
#[cfg(not(target_arch = "wasm32"))]
use plinth_preview::import::{ImportOptions, ImportReport, ImportSource, import_path};

use crate::app::App;
#[cfg(not(target_arch = "wasm32"))]
use crate::app::NoticeKind;
#[cfg(not(target_arch = "wasm32"))]
use crate::app::UserEvent;
#[cfg(not(target_arch = "wasm32"))]
use crate::app::workspace::files::Pick;

/// 后台批量导入完成后的结果。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub(crate) struct ImportOutcome {
    open_after: bool,
    result: Result<ImportReport, String>,
}

#[cfg(not(target_arch = "wasm32"))]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "存量多 bool 形参，待后续按语义类型化"
)]
fn run_import_job(
    source: &Path,
    dest: &Path,
    format: ImportFormat,
    assets_dir: String,
    localize_images: bool,
    open_after: bool,
) -> ImportOutcome {
    let options = ImportOptions {
        source: format.to_source(),
        assets_dir,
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
        result: import_path(source, dest, &options, fetcher),
    }
}

/// 界面触发的导入来源类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    /// 自动探测来源格式（`.zip` / `.docx` / `.html` / `.epub` / 目录）。
    Auto,
    /// Notion 导出压缩包或目录。
    Notion,
    /// 飞书 / Lark 导出包或 `.docx`。
    Feishu,
    /// Word / 金山 / 腾讯导出的 `.docx` 文档。
    Docx,
    /// 通用 / Obsidian Markdown 文件夹。
    MarkdownFolder,
}

#[cfg(not(target_arch = "wasm32"))]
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
    /// 打开系统文件/目录选择框以开始导入。
    pub(crate) fn start_import(&mut self, format: ImportFormat) {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = format;
            self.flash(t!("import-web-unsupported"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.pick(Pick::Import(format));
        }
    }

    /// 执行多源非破坏性导入：写入新目录、按需本地化图片并打开入口文档或报告。
    #[cfg(not(target_arch = "wasm32"))]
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
        let assets_dir = resolve_import_assets_dir(self.image_destination());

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
            run_import_job(
                &source,
                &dest,
                format,
                assets_dir,
                localize_images,
                open_after,
            )
        };
        if let Some(proxy) = self.link.proxy.clone() {
            self.tasks.importing = true;
            self.flash(t!("import-started"));
            plinth_editor::background::spawn_blocking(move || {
                let _ = proxy.send_event(UserEvent::ImportDone(Box::new(run())));
            });
        } else {
            self.finish_import_done(run());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(all(test, not(target_arch = "wasm32")))]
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

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub(in crate::app) fn curl_fetch_image(url: &str) -> Result<Vec<u8>, String> {
    crate::web::fetch_public_bytes(url, 20_971_520, std::time::Duration::from_secs(15))
}

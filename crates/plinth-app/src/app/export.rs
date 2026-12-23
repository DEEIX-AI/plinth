//! 文档导出（PDF、HTML、PNG 长图、洁净标准 Markdown、DOCX）与便携富文本复制。

#[cfg(not(target_arch = "wasm32"))]
mod pandoc;
#[cfg(not(target_arch = "wasm32"))]
mod raster;

use std::borrow::Cow;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;

use plinth_config::ExportPreset;
#[cfg(not(target_arch = "wasm32"))]
use plinth_config::{FrontMatterExport, PdfPageSize};
#[cfg(not(target_arch = "wasm32"))]
use plinth_editor::DocumentId;
use plinth_i18n::t;
#[cfg(not(target_arch = "wasm32"))]
use plinth_preview::export::html::{HtmlExportOptions, HtmlTheme, write_html_export};
#[cfg(not(target_arch = "wasm32"))]
use plinth_preview::export::markdown::{MarkdownExportOptions, write_markdown_bundle};
use plinth_preview::export::rich_html::{RichStyle, render_rich_html_with_options};
use plinth_theme::Rgba;

#[cfg(not(target_arch = "wasm32"))]
use crate::app::UserEvent;
#[cfg(not(target_arch = "wasm32"))]
use crate::app::workspace::files::Pick;
use crate::app::{App, NoticeKind};
#[cfg(not(target_arch = "wasm32"))]
use crate::theme::Palette;

const DEFAULT_BODY_FONT_STACK: &str = "-apple-system, BlinkMacSystemFont, \"Segoe UI\", \"PingFang SC\", \"Hiragino Sans GB\", \"Microsoft YaHei\", sans-serif";
const DEFAULT_CODE_FONT_STACK: &str =
    "ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, \"Liberation Mono\", monospace";

/// 支持的文档导出格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// 分页 PDF 文档（含 `/Outlines` 书签大纲与可选页码）。
    Pdf,
    /// 自包含或带 `<stem>_files/` 目录的 HTML5 文档。
    Html,
    /// 高清 PNG 长图。
    Png,
    /// 标准通用 Markdown 打包（含资源复制与 `[[WikiLink]]` 改写）。
    Markdown,
    /// 经由外部 Pandoc 转换的 Word `.docx` 文档。
    Docx,
    /// 经由外部 Pandoc 转换的 EPUB 电子书。
    Epub,
    /// 经由外部 Pandoc 转换的 LaTeX 源码。
    Latex,
    /// 经由外部 Pandoc 转换的 RTF 富文本。
    Rtf,
}

impl ExportFormat {
    /// 文件扩展名（不含前导点号）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) const fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Html => "html",
            Self::Png => "png",
            Self::Markdown => "md",
            Self::Docx => "docx",
            Self::Epub => "epub",
            Self::Latex => "tex",
            Self::Rtf => "rtf",
        }
    }

    /// 系统保存面板的默认建议文件名。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn default_filename(self, doc_path: Option<&Path>) -> String {
        let stem = doc_path
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled");
        format!("{stem}.{}", self.extension())
    }
}

/// 结合当前启用预设与 `config` 中单项覆盖后的有效导出参数。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub(crate) struct EffectiveExportOptions {
    pub(crate) pdf_page_size: PdfPageSize,
    pub(crate) pdf_include_outline: bool,
    pub(crate) pdf_header_footer: bool,
    pub(crate) html_inline_assets: bool,
    pub(crate) image_scale: f32,
    pub(crate) markdown_front_matter: FrontMatterExport,
    pub(crate) markdown_wikilinks_to_relative: bool,
}

/// 后台导出完成后的结果。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub(crate) struct ExportOutcome {
    target: PathBuf,
    pub(in crate::app) result: Result<(), String>,
}

/// 界面线程为后台导出采集的纯数据快照（不含任何 `!Send` 的渲染器句柄）。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) struct ExportSnapshot {
    pub(super) format: ExportFormat,
    pub(super) source: String,
    pub(super) doc_path: Option<PathBuf>,
    pub(super) workspace_root: Option<PathBuf>,
    pub(super) default_title: String,
    pub(super) target: PathBuf,
    pub(super) options: EffectiveExportOptions,
    pub(super) pandoc_path: Option<String>,
    pub(super) palette: Palette,
    pub(super) theme_variant: plinth_theme::ThemeVariant,
    pub(super) theme_rev: u64,
    pub(super) font_rev: u64,
    pub(super) base_size: f32,
    pub(super) line_height: f32,
    pub(super) paragraph_gap: f32,
    pub(super) letter_spacing: f32,
    pub(super) first_line_indent: u8,
    pub(super) text_direction: plinth_config::TextDirection,
    pub(super) content_width: f32,
    pub(super) code_line_numbers: bool,
    pub(super) parse_options: plinth_preview::markdown::ParseOptions,
    pub(super) code_word_wrap: bool,
    pub(super) task_strikethrough: bool,
    pub(super) mermaid_enabled: bool,
    pub(super) math_left_align: bool,
    pub(super) hide_front_matter: bool,
    pub(super) remote_images: bool,
    pub(super) base_resolver: Option<crate::app::preview::base::MarkdownBaseEmbedResolver>,
    pub(super) body_font_stack: String,
    pub(super) heading_font_stack: String,
    pub(super) code_font_stack: String,
    pub(super) math_font_stack: String,
}

/// 返回 PDF 导出保存面板或前置确认框使用的光栅渲染提示；其他导出格式返回 `None`。
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn pdf_export_dialog_message(format: ExportFormat) -> Option<&'static str> {
    (format == ExportFormat::Pdf).then(|| t!("export-pdf-raster-notice"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn run_export_job(snapshot: ExportSnapshot) -> ExportOutcome {
    let target = snapshot.target.clone();
    let result = match snapshot.format {
        ExportFormat::Html => export_html(&snapshot),
        ExportFormat::Markdown => export_markdown_file(
            &snapshot.source,
            snapshot.doc_path.as_deref(),
            snapshot.workspace_root.as_deref(),
            &target,
            &snapshot.options,
        ),
        ExportFormat::Png => raster::export_png(&snapshot),
        ExportFormat::Pdf => raster::export_pdf(&snapshot),
        ExportFormat::Docx => pandoc::export_format(
            "docx",
            &snapshot.source,
            snapshot.doc_path.as_deref(),
            &target,
            snapshot.pandoc_path.as_deref(),
        ),
        ExportFormat::Epub => pandoc::export_format(
            "epub",
            &snapshot.source,
            snapshot.doc_path.as_deref(),
            &target,
            snapshot.pandoc_path.as_deref(),
        ),
        ExportFormat::Latex => pandoc::export_format(
            "latex",
            &snapshot.source,
            snapshot.doc_path.as_deref(),
            &target,
            snapshot.pandoc_path.as_deref(),
        ),
        ExportFormat::Rtf => pandoc::export_format(
            "rtf",
            &snapshot.source,
            snapshot.doc_path.as_deref(),
            &target,
            snapshot.pandoc_path.as_deref(),
        ),
    };
    ExportOutcome { target, result }
}

impl App {
    /// 返回当前启用的导出预设。
    pub(crate) fn active_export_preset(&self) -> &ExportPreset {
        self.export_presets.active()
    }

    /// 返回设置菜单中展示的预设名称。
    pub(crate) fn export_preset_label(&self, index: usize) -> Cow<'_, str> {
        let Some(preset) = self.export_presets.presets.get(index) else {
            return Cow::Borrowed("");
        };
        match preset.id.as_str() {
            "default" if preset.name == "Default" => Cow::Borrowed(t!("export-preset-default")),
            "share" if preset.name == "Clean Share" => Cow::Borrowed(t!("export-preset-share")),
            "compact" if preset.name == "Compact Reading" => {
                Cow::Borrowed(t!("export-preset-compact"))
            }
            _ => Cow::Borrowed(&preset.name),
        }
    }

    /// 切换当前启用的导出预设，并同步写入 `config` 中的单项导出设置。
    pub(crate) fn select_export_preset(&mut self, index: usize) {
        let Some(preset) = self.export_presets.presets.get(index).cloned() else {
            return;
        };
        if !self.export_presets.set_active(&preset.id) {
            return;
        }
        self.config.export_pdf_page_size = Some(preset.pdf_page_size);
        self.config.export_pdf_include_outline = Some(preset.pdf_include_outline);
        self.config.export_pdf_header_footer = Some(preset.pdf_header_footer);
        self.config.export_image_scale = Some(plinth_config::ExportImageScale::from_f32(
            preset.image_scale,
        ));
        self.config.export_html_inline_assets = Some(preset.html_inline_assets);
        self.config.export_markdown_front_matter = Some(preset.markdown_front_matter);
        self.config.export_markdown_wikilinks_to_relative =
            Some(preset.markdown_wikilinks_to_relative);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = plinth_config::export_presets_path()
            && let Err(error) = self.export_presets.save_to(&path)
        {
            self.notify(
                NoticeKind::Error,
                t!("export-failed", error = error.to_string()),
            );
        }
        self.save_config();
        self.request_redraw();
    }

    /// 打开或初始化 `<config_dir>/export-presets.json`。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_export_presets_file(&mut self) {
        let Some(path) = plinth_config::export_presets_path() else {
            self.notify(NoticeKind::Warning, t!("export-presets-unavailable"));
            return;
        };
        if !self.may_be_file(&path)
            && let Err(error) = self.export_presets.save_to(&path)
        {
            self.notify(
                NoticeKind::Error,
                t!("export-failed", error = error.to_string()),
            );
            return;
        }
        if self.settings.standalone {
            self.link
                .shared
                .request(crate::plinth::Request::SettingsOpenFile(path));
        } else {
            self.close_settings();
            self.open_path(&path);
        }
    }

    /// 返回当前生效的导出参数（以单项配置覆盖预设中的同名项）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn effective_export_options(&self) -> EffectiveExportOptions {
        let preset = self.active_export_preset();
        EffectiveExportOptions {
            pdf_page_size: self
                .config
                .export_pdf_page_size
                .unwrap_or(preset.pdf_page_size),
            pdf_include_outline: self
                .config
                .export_pdf_include_outline
                .unwrap_or(preset.pdf_include_outline),
            pdf_header_footer: self
                .config
                .export_pdf_header_footer
                .unwrap_or(preset.pdf_header_footer),
            html_inline_assets: self
                .config
                .export_html_inline_assets
                .unwrap_or(preset.html_inline_assets),
            image_scale: self
                .config
                .export_image_scale
                .map_or(preset.image_scale, plinth_config::ExportImageScale::as_f32)
                .clamp(1.0, 3.0),
            markdown_front_matter: self
                .config
                .export_markdown_front_matter
                .unwrap_or(preset.markdown_front_matter),
            markdown_wikilinks_to_relative: self
                .config
                .export_markdown_wikilinks_to_relative
                .unwrap_or(preset.markdown_wikilinks_to_relative),
        }
    }

    /// 触发指定格式的导出：弹出系统保存面板（桌面端）。
    pub(crate) fn start_export(&mut self, format: ExportFormat) {
        let Some(doc) = self.editor.active() else {
            self.notify(NoticeKind::Warning, t!("export-no-document"));
            return;
        };
        self.tasks.last_export_format = Some(format);
        let doc_id = doc.id;
        #[cfg(not(target_arch = "wasm32"))]
        self.begin_export_pick(format, Pick::Export(format, doc_id));
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (format, doc_id);
            self.notify(NoticeKind::Warning, t!("export-web-unsupported"));
        }
    }

    /// 触发文件树中指定路径 Markdown 笔记的导出：弹出系统保存面板（桌面端）。
    pub(in crate::app) fn start_export_path(&mut self, format: ExportFormat, source_path: PathBuf) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.tasks.exporting {
            self.flash(t!("export-in-progress"));
            return;
        }
        self.tasks.last_export_format = Some(format);
        #[cfg(not(target_arch = "wasm32"))]
        self.begin_export_pick(format, Pick::ExportPath(format, source_path));
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (format, source_path);
            self.notify(NoticeKind::Warning, t!("export-web-unsupported"));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn begin_export_pick(&mut self, format: ExportFormat, pick: Pick) {
        // macOS 在 NSSavePanel 内直接展示光栅渲染提示；Windows / Linux 保存面板无说明区，
        // 先弹确认框明确提示后再进入保存对话框，避免静默导出。
        #[cfg(not(target_os = "macos"))]
        if let Some(detail) = pdf_export_dialog_message(format)
            && self.window.handle.is_some()
        {
            let title = t!("export-pdf-raster-title");
            let button = t!("export-pdf-raster-continue");
            self.show_confirm(title, detail, button, move |ok| {
                ok.then(|| UserEvent::ConfirmExportPdf(pick.clone()))
            });
            return;
        }
        let _ = format;
        self.pick(pick);
    }

    /// 使用最近一次使用的导出格式与当前设置重新触发导出。
    pub(crate) fn export_last_settings(&mut self) {
        if let Some(format) = self.tasks.last_export_format {
            self.start_export(format);
        }
    }

    /// 在保存对话框选定目标路径后完成导出写入（桌面端交由后台阻塞线程池执行，避免阻塞界面）。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn finish_export(
        &mut self,
        format: ExportFormat,
        doc_id: DocumentId,
        target: PathBuf,
    ) {
        if self.tasks.exporting {
            self.flash(t!("export-in-progress"));
            return;
        }
        let Some(doc) = self.editor.document(doc_id) else {
            self.notify(NoticeKind::Warning, t!("export-no-document"));
            return;
        };
        let source = doc
            .text()
            .rope()
            .map(ToString::to_string)
            .unwrap_or_default();
        let doc_path = doc.path.clone();
        let default_title = doc_path
            .as_deref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled")
            .to_owned();
        self.finish_export_source(format, source, doc_path, default_title, target);
    }

    /// 按磁盘或已打开文档中的源码内容完成指定路径笔记的导出。
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn finish_export_path(
        &mut self,
        format: ExportFormat,
        source_path: PathBuf,
        target: PathBuf,
    ) {
        if self.tasks.exporting {
            self.flash(t!("export-in-progress"));
            return;
        }
        let open_source = self
            .editor
            .documents
            .iter()
            .find(|d| d.holds_file_text() && d.path.as_deref() == Some(source_path.as_path()))
            .and_then(|d| d.text().rope().map(ToString::to_string));
        let source = match open_source {
            Some(text) => text,
            None => match plinth_backend::fs::read_to_string(&source_path) {
                Ok(text) => text,
                Err(error) => {
                    self.notify(
                        NoticeKind::Error,
                        t!("export-failed", error = error.to_string()),
                    );
                    return;
                }
            },
        };
        let default_title = source_path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Document")
            .to_owned();
        self.finish_export_source(format, source, Some(source_path), default_title, target);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn finish_export_source(
        &mut self,
        format: ExportFormat,
        source: String,
        doc_path: Option<PathBuf>,
        default_title: String,
        target: PathBuf,
    ) {
        let mut snapshot = self.export_snapshot(
            format,
            source,
            doc_path.clone(),
            default_title,
            target.clone(),
        );
        if matches!(format, ExportFormat::Pdf | ExportFormat::Png) {
            let parsed = plinth_preview::markdown::parse_with_options(
                &snapshot.source,
                snapshot.parse_options,
            );
            snapshot.base_resolver =
                self.prepare_markdown_base_resolver(doc_path.as_deref(), &parsed);
        }

        if let Some(proxy) = self.link.proxy.clone() {
            let name = target
                .file_name()
                .and_then(|n| n.to_str())
                .map(ToString::to_string)
                .unwrap_or_else(|| target.display().to_string());
            self.tasks.exporting = true;
            self.flash(t!("export-started", name = name));
            plinth_editor::background::spawn_blocking(move || {
                let outcome = run_export_job(snapshot);
                let _ = proxy.send_event(UserEvent::ExportDone(Box::new(outcome)));
            });
        } else {
            self.finish_export_done(run_export_job(snapshot));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn export_snapshot(
        &self,
        format: ExportFormat,
        source: String,
        doc_path: Option<PathBuf>,
        default_title: String,
        target: PathBuf,
    ) -> ExportSnapshot {
        ExportSnapshot {
            format,
            source,
            doc_path,
            workspace_root: self.editor.root().map(Path::to_path_buf),
            default_title,
            target,
            options: self.effective_export_options(),
            pandoc_path: self.config.export_pandoc_path.clone(),
            palette: self.palette.clone(),
            theme_variant: self.theme_variant().clone(),
            theme_rev: self.theme_rev,
            font_rev: self.font_rev,
            base_size: self.markdown_base_size(),
            line_height: self.markdown_line_height(),
            paragraph_gap: self.markdown_paragraph_gap(),
            letter_spacing: self.markdown_letter_spacing(),
            first_line_indent: self.markdown_first_line_indent(),
            text_direction: self.markdown_text_direction(),
            content_width: self.markdown_content_width(),
            code_line_numbers: self.markdown_code_line_numbers_on(),
            parse_options: self.markdown_parse_options(),
            code_word_wrap: self.markdown_code_word_wrap_on(),
            task_strikethrough: self.markdown_task_strikethrough_on(),
            mermaid_enabled: self.markdown_mermaid_enabled_on(),
            math_left_align: self.markdown_math_align() == plinth_config::MathAlign::Left,
            hide_front_matter: self.markdown_front_matter_view()
                == plinth_config::FrontMatterView::Hidden,
            remote_images: self.config.remote_images_enabled(),
            base_resolver: None,
            body_font_stack: self.export_body_font_stack(),
            heading_font_stack: self.export_heading_font_stack(),
            code_font_stack: self.export_code_font_stack(),
            math_font_stack: self.export_math_font_stack(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn finish_export_done(&mut self, outcome: ExportOutcome) {
        self.tasks.exporting = false;
        match outcome.result {
            Ok(()) => {
                let name = outcome
                    .target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| outcome.target.display().to_string());
                self.flash_done(t!("export-done", name = name));
                #[cfg(not(test))]
                match self.export_after_action() {
                    plinth_config::ExportAfterAction::None => {}
                    plinth_config::ExportAfterAction::RevealInFolder => {
                        let _ = crate::system::reveal_in_file_manager(&outcome.target);
                    }
                    plinth_config::ExportAfterAction::OpenFile => {
                        let _ = crate::system::open_with_default_app(&outcome.target);
                    }
                }
            }
            Err(error) => {
                self.notify(NoticeKind::Error, t!("export-failed", error = error));
            }
        }
    }

    /// 打开导出与页面设置（选中「PDF 页面大小」条目）。
    pub(crate) fn open_page_setup(&mut self) {
        self.open_settings_page(Some(crate::layout::SettingsPage::ImportExport));
        if self.settings.open {
            self.settings.selected = crate::layout::Setting::ExportPdfPageSize;
            self.request_redraw();
        }
    }

    /// 渲染当前文档为 PDF 并交给系统默认 PDF 查看器/打印面板处理。
    pub(crate) fn print_active_document(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            self.notify(NoticeKind::Warning, t!("print-web-unsupported"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.tasks.exporting {
                self.flash(t!("export-in-progress"));
                return;
            }
            let Some(doc) = self.editor.active() else {
                self.notify(NoticeKind::Warning, t!("export-no-document"));
                return;
            };
            let source = doc
                .text()
                .rope()
                .map(ToString::to_string)
                .unwrap_or_default();
            let doc_path = doc.path.clone();
            let default_title = doc_path
                .as_deref()
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Untitled")
                .to_owned();
            let target = std::env::temp_dir().join(format!(
                "plinth-print-{}-{}.pdf",
                std::process::id(),
                doc.id.0
            ));
            let mut snapshot = self.export_snapshot(
                ExportFormat::Pdf,
                source,
                doc_path.clone(),
                default_title,
                target,
            );
            let parsed = plinth_preview::markdown::parse_with_options(
                &snapshot.source,
                snapshot.parse_options,
            );
            snapshot.base_resolver =
                self.prepare_markdown_base_resolver(doc_path.as_deref(), &parsed);
            if let Some(proxy) = self.link.proxy.clone() {
                self.tasks.exporting = true;
                self.flash(t!("print-preparing"));
                plinth_editor::background::spawn_blocking(move || {
                    let outcome = run_export_job(snapshot);
                    let _ = proxy.send_event(UserEvent::PrintDone(Box::new(outcome)));
                });
            } else {
                self.finish_print_done(run_export_job(snapshot));
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn finish_print_done(&mut self, outcome: ExportOutcome) {
        self.tasks.exporting = false;
        match outcome.result {
            Ok(()) => {
                #[cfg(test)]
                {
                    self.last_print_pdf = Some(outcome.target.clone());
                    self.flash_done(t!("print-ready"));
                }
                #[cfg(not(test))]
                match crate::system::open_with_default_app(&outcome.target) {
                    Ok(()) => self.flash_done(t!("print-ready")),
                    Err(error) => self.notify(
                        NoticeKind::Error,
                        t!("print-failed", error = error.to_string()),
                    ),
                }
            }
            Err(error) => {
                self.notify(NoticeKind::Error, t!("print-failed", error = error));
            }
        }
    }

    fn active_markdown_copy_source(&mut self) -> Option<String> {
        let doc = self.editor.active()?;
        let rope = doc.text().rope()?;
        let sel = doc.selection;
        let source = if sel.is_empty() {
            rope.to_string()
        } else {
            let range = if doc.preview_kind() == Some(plinth_editor::PreviewKind::Markdown)
                && !doc.has_cursors()
            {
                self.markdown_operation_range()
                    .unwrap_or_else(|| sel.range())
            } else {
                sel.range()
            };
            let from = range.start.min(rope.len_chars());
            let to = range.end.min(rope.len_chars());
            rope.slice(from..to).to_string()
        };
        if source.trim().is_empty() {
            return None;
        }
        Some(source)
    }

    /// 将当前选区（未选中时取整篇文档）渲染为便携内联样式 HTML 写入系统剪贴板。
    pub(crate) fn copy_as_rich_text(&mut self) {
        let Some(source) = self.active_markdown_copy_source() else {
            self.notify(NoticeKind::Warning, t!("export-no-document"));
            return;
        };
        self.copy_markdown_source_as_rich_text(&source);
    }

    /// 将给定 Markdown 文本渲染为便携内联样式 HTML 写入系统剪贴板。
    pub(in crate::app) fn copy_markdown_source_as_rich_text(&mut self, source: &str) {
        let p = self.palette.clone();
        let fg = rgba_hex(p.text);
        let muted = rgba_hex(p.text_muted);
        let accent = rgba_hex(p.accent);
        let border = rgba_hex(p.border);
        let code_bg = rgba_hex(p.group_bg);
        let quote_bg = rgba_hex(p.group_bg);
        let body_font = self.export_body_font_stack();
        let code_font = self.export_code_font_stack();
        let style = RichStyle {
            fg: &fg,
            muted: &muted,
            accent: &accent,
            code_bg: &code_bg,
            quote_bg: &quote_bg,
            border: &border,
            body_font: &body_font,
            code_font: &code_font,
        };
        let (plain, html) =
            render_rich_html_with_options(source, &style, self.markdown_parse_options());
        let plain_key = plain.clone();
        let html_key = html.clone();
        let copied = self.clipboard.set_formatted(html, plain.clone())
            || self.clipboard.set_text(plain, false);
        if copied {
            self.sync_markdown_copy_source(&[&plain_key, &html_key]);
            self.flash_done(t!("export-copied-rich"));
        } else {
            self.link.shared.copied_markdown_source.borrow_mut().take();
            self.flash(t!("editor-paste-clipboard-unavailable"));
        }
    }

    /// 将当前选区（未选中时取整篇文档）去除 Markdown 语法标记后以纯文本复制到剪贴板。
    pub(crate) fn copy_as_plain_text(&mut self) {
        let Some(source) = self.active_markdown_copy_source() else {
            self.notify(NoticeKind::Warning, t!("export-no-document"));
            return;
        };
        self.copy_markdown_source_as_plain_text(&source);
    }

    /// 将给定 Markdown 文本去除语法标记后以纯文本复制到剪贴板。
    pub(in crate::app) fn copy_markdown_source_as_plain_text(&mut self, source: &str) {
        let (plain, _) = plinth_preview::markdown::clipboard::formatted_with_options(
            source,
            self.markdown_parse_options(),
        );
        let text = if plain.is_empty() {
            source.to_owned()
        } else {
            plain
        };
        if self.clipboard.set_text(text, false) {
            self.flash_done(t!("export-copied-plain"));
        } else {
            self.flash(t!("editor-paste-clipboard-unavailable"));
        }
    }

    /// 将当前选区（未选中时取整篇文档）渲染为干净 HTML 源码并以文本形式复制到剪贴板。
    pub(crate) fn copy_as_html(&mut self) {
        let Some(source) = self.active_markdown_copy_source() else {
            self.notify(NoticeKind::Warning, t!("export-no-document"));
            return;
        };
        self.copy_markdown_source_as_html(&source);
    }

    /// 将给定 Markdown 文本渲染为干净 HTML 源码并以文本形式复制到剪贴板。
    pub(in crate::app) fn copy_markdown_source_as_html(&mut self, source: &str) {
        let (_, html) = plinth_preview::markdown::clipboard::formatted_with_options(
            source,
            self.markdown_parse_options(),
        );
        if self.clipboard.set_text(html, false) {
            self.flash_done(t!("export-copied-html"));
        } else {
            self.flash(t!("editor-paste-clipboard-unavailable"));
        }
    }

    fn export_body_font_stack(&self) -> String {
        let themed = font_list_prefix(&self.active_theme.fonts.body);
        self.export_font_stack(
            self.config.markdown_body_font.as_deref(),
            self.config.markdown_latin_font.as_deref(),
            self.config.markdown_cjk_font.as_deref(),
            &format!("{themed}{DEFAULT_BODY_FONT_STACK}"),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export_heading_font_stack(&self) -> String {
        let themed = font_list_prefix(&self.active_theme.fonts.heading);
        if themed.is_empty() {
            self.export_body_font_stack()
        } else {
            format!("{themed}{}", self.export_body_font_stack())
        }
    }

    fn export_code_font_stack(&self) -> String {
        let themed = font_list_prefix(&self.active_theme.fonts.mono);
        self.export_font_stack(
            self.config.editor_font.as_deref(),
            self.config.editor_latin_font.as_deref(),
            self.config.editor_cjk_font.as_deref(),
            &format!("{themed}{DEFAULT_CODE_FONT_STACK}"),
        )
    }

    /// HTML 只引用字族名，不写入本机字体路径或嵌入私有字库文件。
    fn export_font_stack(
        &self,
        base: Option<&str>,
        latin: Option<&str>,
        cjk: Option<&str>,
        fallback: &str,
    ) -> String {
        let mut names = Vec::new();
        names.extend([latin, cjk].into_iter().flatten());
        names.extend(plinth_config::font_list(base));
        let mut stack = Vec::new();
        for name in names {
            if !name.contains(['/', '\\'])
                && let Some(clean) = sanitize_custom_font_name(name)
            {
                let quoted = format!("\"{clean}\"");
                if !stack.contains(&quoted) {
                    stack.push(quoted);
                }
            }
        }
        stack.push(fallback.to_owned());
        stack.join(", ")
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export_math_font_stack(&self) -> String {
        let themed = font_list_prefix(&self.active_theme.fonts.math);
        format!("{themed}\"Cambria Math\", \"STIX Two Math\", serif")
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn export_html(snapshot: &ExportSnapshot) -> Result<(), String> {
    let p = snapshot.palette.clone();
    let bg = rgba_hex(p.editor_bg);
    let fg = rgba_hex(p.text);
    let muted = rgba_hex(p.text_muted);
    let accent = rgba_hex(p.accent);
    let border = rgba_hex(p.border);
    let code_bg = rgba_hex(p.group_bg);
    let quote_bg = rgba_hex(p.group_bg);
    let page_size_css = match snapshot.options.pdf_page_size {
        PdfPageSize::A4 => "A4",
        PdfPageSize::Letter => "Letter",
        PdfPageSize::A5 => "A5",
    };
    let html_options = HtmlExportOptions {
        title: &snapshot.default_title,
        source_dir: snapshot.doc_path.as_deref().and_then(Path::parent),
        workspace_root: snapshot.workspace_root.as_deref(),
        inline_assets: snapshot.options.html_inline_assets,
        preserve_line_breaks: snapshot.parse_options.preserve_line_breaks,
        parse_options: snapshot.parse_options,
        theme: HtmlTheme {
            bg: &bg,
            fg: &fg,
            muted: &muted,
            accent: &accent,
            border: &border,
            code_bg: &code_bg,
            quote_bg: &quote_bg,
            body_font: &snapshot.body_font_stack,
            code_font: &snapshot.code_font_stack,
            base_size: snapshot.base_size,
            line_height: snapshot.line_height,
            letter_spacing: snapshot.letter_spacing,
            first_line_indent: snapshot.first_line_indent,
            text_direction: snapshot.text_direction.name(),
            content_width: snapshot.content_width,
            page_size_css,
            style: html_document_style(
                &snapshot.theme_variant,
                &snapshot.heading_font_stack,
                &snapshot.math_font_stack,
                snapshot.task_strikethrough,
            ),
        },
    };
    write_html_export(&snapshot.source, &snapshot.target, &html_options)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn html_document_style(
    variant: &plinth_theme::ThemeVariant,
    heading_font: &str,
    math_font: &str,
    task_strikethrough: bool,
) -> plinth_preview::export::html::HtmlDocumentStyle {
    use plinth_preview::export::html::*;
    use plinth_theme::{
        HeadingAlign, HeadingBadge, HeadingFont, HeadingRule, LinkUnderline, ListBullet,
        ListNumberFont, QuoteStyle, TableFont, TableStyle,
    };

    let s = &variant.style;
    let c = &variant.colors;
    let opt = |color: Option<Rgba>| color.map(rgba_hex);
    let headings = std::array::from_fn(|i| {
        let hs = &s.headings[i];
        HtmlHeadingStyle {
            scale: hs.scale,
            weight: hs.weight,
            line_height: hs.line_height,
            margin_top: hs.margin_top.unwrap_or(1.25),
            margin_bottom: hs.margin_bottom.unwrap_or(0.6),
            center: hs.align == HeadingAlign::Center,
            uppercase: hs.uppercase,
            font: match hs.font {
                HeadingFont::Heading => HtmlHeadingFont::Heading,
                HeadingFont::Body => HtmlHeadingFont::Body,
                HeadingFont::Mono => HtmlHeadingFont::Mono,
            },
            letter_spacing: hs.letter_spacing,
            rule: match hs.rule {
                HeadingRule::None => HtmlHeadingRule::None,
                HeadingRule::Below => HtmlHeadingRule::Below,
                HeadingRule::Double => HtmlHeadingRule::Double,
                HeadingRule::LeftBar => HtmlHeadingRule::LeftBar,
            },
            rule_width: hs.rule_width.unwrap_or(1.0),
            color: opt(c.headings[i]),
            rule_color: opt(c.heading_rules[i]),
            bg: opt(c.heading_bgs[i]),
            border: opt(c.heading_borders[i]),
            border_width: hs.border_width,
            radius: hs.radius,
            padding_x: hs.padding_x,
            padding_y: hs.padding_y,
            badge: match hs.badge {
                HeadingBadge::None => HtmlHeadingBadge::None,
                HeadingBadge::Prefix => HtmlHeadingBadge::Prefix,
                HeadingBadge::Gutter => HtmlHeadingBadge::Gutter,
            },
            badge_color: opt(c.heading_badge_colors[i]),
            badge_bg: opt(c.heading_badge_bgs[i]),
            badge_radius: hs.badge_radius,
        }
    });
    HtmlDocumentStyle {
        heading_font: Some(heading_font.to_owned()),
        math_font: Some(math_font.to_owned()),
        paragraph_gap: s.paragraph_gap,
        headings,
        quote_style: match s.quote {
            QuoteStyle::Bar => HtmlQuoteStyle::Bar,
            QuoteStyle::Plain => HtmlQuoteStyle::Plain,
            QuoteStyle::Tinted => HtmlQuoteStyle::Tinted,
        },
        quote_bar_width: s.quote_bar_width.unwrap_or(3.0),
        quote_radius: s.quote_radius,
        quote_padding_x: s.quote_padding_x.unwrap_or(1.0),
        quote_padding_y: s.quote_padding_y.unwrap_or(0.6),
        quote_color: opt(c.quote_text),
        quote_bar_color: opt(c.quote_bar),
        inline_code_scale: s.inline_code_scale,
        inline_code_radius: s.inline_code_radius,
        inline_code_border_width: s.inline_code_border_width,
        inline_code_color: opt(c.inline_code_text),
        inline_code_bg: opt(c.inline_code_bg),
        inline_code_border: opt(c.inline_code_border),
        code_scale: s.code_scale,
        code_line_height: s.code_line_height,
        code_radius: s.code_radius,
        code_border_width: s.code_border_width,
        code_letter_spacing: s.code_letter_spacing,
        code_border: opt(c.code_border),
        table_style: match s.table {
            TableStyle::Grid => HtmlTableStyle::Grid,
            TableStyle::Horizontal => HtmlTableStyle::Horizontal,
            TableStyle::Striped => HtmlTableStyle::Striped,
            TableStyle::GridStriped => HtmlTableStyle::GridStriped,
        },
        table_mono: s.table_font == TableFont::Mono,
        table_scale: s.table_scale,
        table_line_height: s.table_line_height,
        table_header_weight: s.table_header_weight.unwrap_or(600),
        table_outer_border_width: s.table_outer_border_width,
        table_header_border_width: s.table_header_border_width,
        table_inner_border_width: s.table_inner_border_width,
        table_head_bg: opt(c.table_head),
        table_head_color: opt(c.table_head_text),
        table_stripe_bg: opt(c.table_stripe),
        table_border_color: opt(c.table_border),
        table_line_color: opt(c.table_line),
        list_bullet: match s.list_bullet {
            ListBullet::Disc => HtmlListBullet::Disc,
            ListBullet::Dash => HtmlListBullet::Dash,
            ListBullet::Square => HtmlListBullet::Square,
            ListBullet::Twin => HtmlListBullet::Twin,
            ListBullet::Ring => HtmlListBullet::Ring,
            ListBullet::Diamond => HtmlListBullet::Diamond,
            ListBullet::None => HtmlListBullet::None,
        },
        list_line_height: s.list_line_height,
        list_letter_spacing: s.list_letter_spacing,
        list_gap: s.list_gap.unwrap_or(0.25),
        list_marker_color: opt(c.list_marker),
        list_ordered_mono: s.list_ordered_font == ListNumberFont::Mono,
        list_ordered_marker_color: opt(c.list_ordered_marker),
        checkbox_fill: opt(c.checkbox_fill),
        checkbox_done_color: opt(c.checkbox_done_text),
        checkbox_done_strike: s.checkbox.done_strike.unwrap_or(task_strikethrough),
        link_color: opt(c.link),
        link_underline: match s.link_underline {
            LinkUnderline::Default => HtmlLinkUnderline::Default,
            LinkUnderline::Always => HtmlLinkUnderline::Always,
            LinkUnderline::Hover => HtmlLinkUnderline::Hover,
            LinkUnderline::None => HtmlLinkUnderline::None,
        },
        strong_weight: s.strong_weight.unwrap_or(700),
        strong_color: opt(c.strong),
        em_color: opt(c.em),
        mark_bg: opt(c.mark_bg),
        mark_color: opt(c.mark_text),
        mark_radius: s.mark_radius,
        hr_height: s.hr_height,
        hr_margin: s.hr_margin.unwrap_or(1.8),
        hr_color: opt(c.hr),
        custom: true,
    }
}

fn font_list_prefix(names: &[String]) -> String {
    let mut out = String::new();
    for name in names {
        if let Some(clean) = sanitize_custom_font_name(name) {
            out.push('"');
            out.push_str(&clean);
            out.push_str("\", ");
        }
    }
    out
}

fn sanitize_custom_font_name(raw: &str) -> Option<String> {
    let clean: String = raw
        .chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(
                    c,
                    '<' | '>' | '"' | '\'' | '\\' | ';' | '{' | '}' | '`' | '/' | '*'
                )
        })
        .collect();
    let trimmed = clean.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn export_markdown_file(
    source: &str,
    doc_path: Option<&Path>,
    workspace_root: Option<&Path>,
    target: &Path,
    options: &EffectiveExportOptions,
) -> Result<(), String> {
    let stem = target
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("export");
    let assets_dir = format!("{stem}.assets");
    let md_options = MarkdownExportOptions {
        source_dir: doc_path.and_then(Path::parent),
        workspace_root,
        strip_front_matter: options.markdown_front_matter == FrontMatterExport::Strip,
        rewrite_wikilinks: options.markdown_wikilinks_to_relative,
        assets_dir_name: &assets_dir,
    };
    write_markdown_bundle(source, target, &md_options)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn rgba_hex(color: Rgba) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn pdf_export_dialog_message_only_applies_to_pdf() {
        let msg = pdf_export_dialog_message(ExportFormat::Pdf).expect("PDF should show notice");
        assert!(!msg.trim().is_empty());
        assert_eq!(pdf_export_dialog_message(ExportFormat::Html), None);
        assert_eq!(pdf_export_dialog_message(ExportFormat::Png), None);
        assert_eq!(pdf_export_dialog_message(ExportFormat::Markdown), None);
        assert_eq!(pdf_export_dialog_message(ExportFormat::Docx), None);
    }
}

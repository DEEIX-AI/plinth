//! 桌面端文档导出、打印与导出预设持久化实现。

mod pandoc;
mod publish;
mod raster;

use std::path::{Path, PathBuf};

use plinth_config::{FrontMatterExport, PdfPageSize};
use plinth_editor::{Document, DocumentId};
use plinth_i18n::t;
use plinth_preview::export::html::{HtmlExportOptions, HtmlTheme, write_staged_with_diagrams};
use plinth_preview::export::markdown::{MarkdownExportOptions, write_markdown_bundle};
use plinth_theme::Rgba;

use super::{ExportFormat, font_list_prefix, rgba_hex};
use crate::app::workspace::files::Pick;
use crate::app::{App, NoticeKind, UserEvent};
use crate::theme::Palette;

impl ExportFormat {
    /// 文件扩展名（不含前导点号）。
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
#[derive(Debug, Clone)]
pub(crate) struct EffectiveExportOptions {
    pub(crate) pdf_page_size: PdfPageSize,
    pub(crate) pdf_include_outline: bool,
    pub(crate) pdf_header_footer: bool,
    pub(crate) html_inline_assets: bool,
    pub(crate) html_include_outline: bool,
    pub(crate) image_scale: f32,
    pub(crate) markdown_front_matter: FrontMatterExport,
    pub(crate) markdown_wikilinks_to_relative: bool,
}

/// 后台导出完成后的结果。
#[derive(Debug)]
pub(crate) struct ExportOutcome {
    target: PathBuf,
    pub(in crate::app) result: Result<(), String>,
}

/// 导出与打印相关的领域事件。
#[derive(Debug)]
pub enum ExportEvent {
    /// 非 macOS 平台在弹出系统保存面板前确认光栅 PDF 导出提示。
    #[cfg(not(target_os = "macos"))]
    ConfirmPdf(Pick),
    /// 后台文档导出完成。
    Done(Box<ExportOutcome>),
    /// 后台打印 PDF 生成完成。
    PrintDone(Box<ExportOutcome>),
}

impl From<ExportEvent> for UserEvent {
    fn from(event: ExportEvent) -> Self {
        Self::Export(event)
    }
}

/// 界面线程为后台导出采集的纯数据快照（不含任何 `!Send` 的渲染器句柄）。
pub(in crate::app) struct ExportSnapshot {
    pub(super) format: ExportFormat,
    pub(super) source: String,
    pub(super) doc_path: Option<PathBuf>,
    pub(super) workspace_root: Option<PathBuf>,
    pub(super) default_title: String,
    pub(super) target: PathBuf,
    target_workspace: Option<PathBuf>,
    target_version: std::io::Result<Option<publish::Version>>,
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
    pub(super) body_weight: Option<u16>,
    pub(super) first_line_indent: u8,
    pub(super) text_direction: plinth_config::TextDirection,
    pub(super) content_width: f32,
    pub(super) code_line_numbers: bool,
    pub(super) code_tab_width: usize,
    pub(super) parse_options: plinth_preview::markdown::ParseOptions,
    pub(super) code_word_wrap: bool,
    pub(super) task_strikethrough: bool,
    pub(super) mermaid_enabled: bool,
    pub(super) math_left_align: bool,
    pub(super) hide_front_matter: bool,
    pub(super) remote_images: bool,
    document: std::sync::OnceLock<plinth_preview::markdown::Markdown>,
    pub(super) base_resolver: Option<crate::app::preview::base::MarkdownBaseEmbedResolver>,
    pub(super) body_font_stack: String,
    pub(super) heading_font_stack: String,
    pub(super) code_font_stack: String,
    pub(super) math_font_stack: String,
}

impl ExportSnapshot {
    // The source and options are fixed for this job. Base lookup, printing and
    // offline layout must all read the same document, without live editor state.
    fn document(&self) -> &plinth_preview::markdown::Markdown {
        self.document.get_or_init(|| {
            plinth_preview::markdown::parse_with_options(&self.source, self.parse_options)
        })
    }
}

/// 返回 PDF 导出保存面板或前置确认框使用的光栅渲染提示；其他导出格式返回 `None`。
pub(in crate::app) fn pdf_export_dialog_message(format: ExportFormat) -> Option<&'static str> {
    (format == ExportFormat::Pdf).then(|| t!("export-pdf-raster-notice"))
}

pub(in crate::app) fn run_export_job(snapshot: ExportSnapshot) -> ExportOutcome {
    let target = snapshot.target.clone();
    let result = match snapshot.format {
        ExportFormat::Html => publish::bundle(&snapshot, |path| export_html(&snapshot, path)),
        ExportFormat::Markdown => {
            publish::bundle(&snapshot, |path| export_markdown_file(&snapshot, path))
        }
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

// A disk-backed document can contain unsaved edits. Never fall back to an
// empty string or an older on-disk copy when no complete snapshot is available.
fn export_text(doc: &Document) -> Option<String> {
    if !doc.holds_file_text() {
        return None;
    }
    doc.text().rope().map(ToString::to_string)
}

impl App {
    pub(in crate::app) fn handle_export_event(&mut self, event: ExportEvent) {
        match event {
            #[cfg(not(target_os = "macos"))]
            ExportEvent::ConfirmPdf(pick) => self.pick(pick),
            ExportEvent::Done(outcome) => self.finish_export_done(*outcome),
            ExportEvent::PrintDone(outcome) => self.finish_print_done(*outcome),
        }
    }

    pub(super) fn save_export_presets_file(&mut self) {
        if let Some(path) = plinth_config::export_presets_path()
            && let Err(error) = self.registries.export_presets.save_to(&path)
        {
            self.notify(
                NoticeKind::Error,
                t!("export-failed", error = error.to_string()),
            );
        }
    }

    /// 打开或初始化 `<config_dir>/export-presets.json`。
    pub(crate) fn open_export_presets_file(&mut self) {
        let Some(path) = plinth_config::export_presets_path() else {
            self.notify(NoticeKind::Warning, t!("export-presets-unavailable"));
            return;
        };
        if !self.may_be_file(&path)
            && let Err(error) = self.registries.export_presets.save_to(&path)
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
            html_include_outline: self
                .config
                .export_html_include_outline
                .unwrap_or(preset.html_include_outline),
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

    pub(super) fn start_export_desktop(&mut self, format: ExportFormat, doc_id: DocumentId) {
        self.begin_export_pick(
            format,
            Pick::Desktop(crate::app::DesktopPick::Export(format, doc_id)),
        );
    }

    pub(super) fn start_export_path_desktop(&mut self, format: ExportFormat, source_path: PathBuf) {
        if self.tasks.exporting {
            self.flash(t!("export-in-progress"));
            return;
        }
        self.tasks.last_export_format = Some(format);
        self.begin_export_pick(
            format,
            Pick::Desktop(crate::app::DesktopPick::ExportPath(format, source_path)),
        );
    }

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
                ok.then(|| ExportEvent::ConfirmPdf(pick.clone()).into())
            });
            return;
        }
        let _ = format;
        self.pick(pick);
    }

    /// 在保存对话框选定目标路径后完成导出写入（桌面端交由后台阻塞线程池执行，避免阻塞界面）。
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
        let Some(source) = export_text(doc) else {
            self.notify(NoticeKind::Warning, t!("export-incomplete-source"));
            return;
        };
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
        let open_doc = self
            .editor
            .documents
            .iter()
            .find(|doc| doc.path.as_ref() == Some(&source_path));
        let source = match open_doc {
            Some(doc) => {
                let Some(text) = export_text(doc) else {
                    self.notify(NoticeKind::Warning, t!("export-incomplete-source"));
                    return;
                };
                text
            }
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
            snapshot.base_resolver =
                self.prepare_markdown_base_resolver(doc_path.as_deref(), snapshot.document());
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
                let _ = proxy.send_event(ExportEvent::Done(Box::new(outcome)).into());
            });
        } else {
            self.finish_export_done(run_export_job(snapshot));
        }
    }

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
            // New destinations cannot be canonicalized. Resolve the nearest
            // existing parent, including aliases of the open workspace.
            target_workspace: target
                .ancestors()
                .skip(1)
                .find_map(|dir| self.workspace_folder_of(dir)),
            target_version: match format {
                ExportFormat::Html
                | ExportFormat::Markdown
                | ExportFormat::Png
                | ExportFormat::Pdf => publish::target_version(&target),
                _ => Ok(None),
            },
            target,
            options: self.effective_export_options(),
            pandoc_path: self.config.export_pandoc_path.clone(),
            palette: self.palette.clone(),
            theme_variant: self.theme_variant().clone(),
            theme_rev: self.theme.rev,
            font_rev: self.font_rev,
            base_size: self.markdown_base_size(),
            line_height: self.markdown_line_height(),
            paragraph_gap: self.markdown_paragraph_gap(),
            letter_spacing: self.markdown_letter_spacing(),
            body_weight: self.markdown_body_weight(),
            first_line_indent: self.markdown_first_line_indent(),
            text_direction: self.markdown_text_direction(),
            content_width: self.markdown_content_width(),
            code_line_numbers: self.markdown_code_line_numbers_on(),
            code_tab_width: self.editor.active_tab_width(),
            parse_options: self.markdown_export_options(),
            code_word_wrap: self.markdown_code_word_wrap_on(),
            task_strikethrough: self.markdown_task_strikethrough_on(),
            mermaid_enabled: self.markdown_mermaid_enabled_on(),
            math_left_align: self.markdown_math_align() == plinth_config::MathAlign::Left,
            hide_front_matter: super::body_only_preset(self.active_export_preset())
                || self.markdown_front_matter_view() == plinth_config::FrontMatterView::Hidden,
            remote_images: self.config.remote_images_enabled(),
            document: Default::default(),
            base_resolver: None,
            body_font_stack: self.export_body_font_stack(),
            heading_font_stack: self.export_heading_font_stack(),
            code_font_stack: self.export_code_font_stack(),
            math_font_stack: self.export_math_font_stack(),
        }
    }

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

    pub(super) fn print_active_document_desktop(&mut self) {
        if self.tasks.exporting {
            self.flash(t!("export-in-progress"));
            return;
        }
        let Some(doc) = self.editor.active() else {
            self.notify(NoticeKind::Warning, t!("export-no-document"));
            return;
        };
        let Some(source) = export_text(doc) else {
            self.notify(NoticeKind::Warning, t!("export-incomplete-source"));
            return;
        };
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
        snapshot.base_resolver =
            self.prepare_markdown_base_resolver(doc_path.as_deref(), snapshot.document());
        if let Some(proxy) = self.link.proxy.clone() {
            self.tasks.exporting = true;
            self.flash(t!("print-preparing"));
            plinth_editor::background::spawn_blocking(move || {
                let outcome = run_export_job(snapshot);
                let _ = proxy.send_event(ExportEvent::PrintDone(Box::new(outcome)).into());
            });
        } else {
            self.finish_print_done(run_export_job(snapshot));
        }
    }

    pub(in crate::app) fn finish_print_done(&mut self, outcome: ExportOutcome) {
        self.tasks.exporting = false;
        match outcome.result {
            Ok(()) => {
                #[cfg(test)]
                {
                    self.last_print_pdf = Some(outcome.target);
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

    fn export_heading_font_stack(&self) -> String {
        let themed = font_list_prefix(&self.theme.active.fonts.heading);
        if themed.is_empty() {
            self.export_body_font_stack()
        } else {
            format!("{themed}{}", self.export_body_font_stack())
        }
    }

    fn export_math_font_stack(&self) -> String {
        let themed = font_list_prefix(&self.theme.active.fonts.math);
        format!("{themed}\"Cambria Math\", \"STIX Two Math\", serif")
    }
}

fn export_html(snapshot: &ExportSnapshot, output: &Path) -> std::io::Result<usize> {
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
        include_outline: snapshot.options.html_include_outline,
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
    let mut diagrams = plinth_typeset::DiagramRenderer::default();
    let images = write_staged_with_diagrams(
        &snapshot.source,
        output,
        &snapshot.target,
        &html_options,
        &mut |source| {
            if snapshot.mermaid_enabled {
                diagrams.render(source)
            } else {
                None
            }
        },
    )?;
    Ok(if html_options.inline_assets {
        0
    } else {
        images
    })
}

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

fn export_markdown_file(snapshot: &ExportSnapshot, output: &Path) -> std::io::Result<usize> {
    let target = &snapshot.target;
    let options = &snapshot.options;
    let stem = target
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("export");
    let assets_dir = format!("{stem}.assets");
    let md_options = MarkdownExportOptions {
        source_dir: snapshot.doc_path.as_deref().and_then(Path::parent),
        workspace_root: snapshot.workspace_root.as_deref(),
        strip_front_matter: options.markdown_front_matter == FrontMatterExport::Strip,
        rewrite_wikilinks: options.markdown_wikilinks_to_relative,
        assets_dir_name: &assets_dir,
    };
    let bundle = write_markdown_bundle(&snapshot.source, output, md_options.relative_to(target))?;
    Ok(bundle.copied_assets.len())
}

#[cfg(test)]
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

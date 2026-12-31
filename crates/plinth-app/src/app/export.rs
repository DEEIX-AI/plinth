//! 文档导出（PDF、HTML、PNG 长图、洁净标准 Markdown、DOCX）与便携富文本复制。

#[cfg(not(target_arch = "wasm32"))]
mod desktop;

use std::borrow::Cow;
use std::path::PathBuf;

use plinth_config::ExportPreset;
use plinth_i18n::t;
use plinth_preview::export::rich_html::{RichStyle, render_rich_html_with_options};
use plinth_theme::Rgba;

#[cfg(not(target_arch = "wasm32"))]
pub use desktop::ExportEvent;
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) use desktop::ExportSnapshot;
#[cfg(target_os = "macos")]
pub(in crate::app) use desktop::pdf_export_dialog_message;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(in crate::app) use desktop::run_export_job;

use crate::app::{App, NoticeKind};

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

// Only the built-in preset promises a body-only export. A custom preset
// can reuse the ID with a different name.
fn body_only_preset(preset: &ExportPreset) -> bool {
    preset.id == "share" && preset.name == "Clean Share"
}

impl App {
    /// 返回当前启用的导出预设。
    pub(crate) fn active_export_preset(&self) -> &ExportPreset {
        self.registries.export_presets.active()
    }

    /// 返回设置菜单中展示的预设名称。
    pub(crate) fn export_preset_label(&self, index: usize) -> Cow<'_, str> {
        let Some(preset) = self.registries.export_presets.presets.get(index) else {
            return Cow::Borrowed("");
        };
        match preset.id.as_str() {
            "default" if preset.name == "Default" => Cow::Borrowed(t!("export-preset-default")),
            _ if body_only_preset(preset) => Cow::Borrowed(t!("export-preset-share")),
            "compact" if preset.name == "Compact Reading" => {
                Cow::Borrowed(t!("export-preset-compact"))
            }
            _ => Cow::Borrowed(&preset.name),
        }
    }

    /// 切换当前启用的导出预设，并同步写入 `config` 中的单项导出设置。
    pub(crate) fn select_export_preset(&mut self, index: usize) {
        let Some(preset) = self.registries.export_presets.presets.get(index).cloned() else {
            return;
        };
        if !self.registries.export_presets.set_active(&preset.id) {
            return;
        }
        self.config.export_pdf_page_size = Some(preset.pdf_page_size);
        self.config.export_pdf_include_outline = Some(preset.pdf_include_outline);
        self.config.export_pdf_header_footer = Some(preset.pdf_header_footer);
        self.config.export_image_scale = Some(plinth_config::ExportImageScale::from_f32(
            preset.image_scale,
        ));
        self.config.export_html_inline_assets = Some(preset.html_inline_assets);
        self.config.export_html_include_outline = Some(preset.html_include_outline);
        self.config.export_markdown_front_matter = Some(preset.markdown_front_matter);
        self.config.export_markdown_wikilinks_to_relative =
            Some(preset.markdown_wikilinks_to_relative);
        self.save_export_presets_file();
        self.save_config();
        self.request_redraw();
    }

    /// 触发指定格式的导出：弹出系统保存面板（桌面端）。
    pub(crate) fn start_export(&mut self, format: ExportFormat) {
        let Some(doc) = self.editor.active() else {
            self.notify(NoticeKind::Warning, t!("export-no-document"));
            return;
        };
        self.tasks.last_export_format = Some(format);
        let doc_id = doc.id;
        self.start_export_desktop(format, doc_id);
    }

    /// 触发文件树中指定路径 Markdown 笔记的导出：弹出系统保存面板（桌面端）。
    pub(in crate::app) fn start_export_path(&mut self, format: ExportFormat, source_path: PathBuf) {
        self.start_export_path_desktop(format, source_path);
    }

    /// 使用最近一次使用的导出格式与当前设置重新触发导出。
    pub(crate) fn export_last_settings(&mut self) {
        if let Some(format) = self.tasks.last_export_format {
            self.start_export(format);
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
        self.print_active_document_desktop();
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
            render_rich_html_with_options(source, &style, self.markdown_export_options());
        let plain_key = plain.clone();
        let html_key = html.clone();
        let copied = self.clipboard.set_formatted(html, plain.clone())
            || self.clipboard.set_text(plain, false);
        if copied {
            self.sync_markdown_copy_source(&[&plain_key, &html_key]);
            self.flash_done(t!("export-copied-rich"));
        } else {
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
            self.markdown_export_options(),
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
            self.markdown_export_options(),
        );
        if self.clipboard.set_text(html, false) {
            self.flash_done(t!("export-copied-html"));
        } else {
            self.flash(t!("editor-paste-clipboard-unavailable"));
        }
    }

    fn export_body_font_stack(&self) -> String {
        let themed = font_list_prefix(&self.theme.active.fonts.body);
        self.export_font_stack(
            self.config.markdown_body_font.as_deref(),
            self.config.markdown_latin_font.as_deref(),
            self.config.markdown_cjk_font.as_deref(),
            &format!("{themed}{DEFAULT_BODY_FONT_STACK}"),
        )
    }

    fn export_code_font_stack(&self) -> String {
        let themed = font_list_prefix(&self.theme.active.fonts.mono);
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

fn rgba_hex(color: Rgba) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    )
}

#[cfg(target_arch = "wasm32")]
impl App {
    fn save_export_presets_file(&mut self) {}

    fn start_export_desktop(&mut self, _format: ExportFormat, _doc_id: plinth_editor::DocumentId) {
        self.notify(NoticeKind::Warning, t!("export-web-unsupported"));
    }

    fn start_export_path_desktop(&mut self, format: ExportFormat, _source_path: PathBuf) {
        self.tasks.last_export_format = Some(format);
        self.notify(NoticeKind::Warning, t!("export-web-unsupported"));
    }

    fn print_active_document_desktop(&mut self) {
        self.notify(NoticeKind::Warning, t!("print-web-unsupported"));
    }
}

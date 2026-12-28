//! Keep the machine-readable diagnostics in English and localize the human report.
use super::{ImportReport, ImportSource, ImportWarning};
use plinth_i18n::{Locale, Slot, trusted};
use std::fmt::Write as _;

// Keep literal trusted! calls visible to the catalog checker. Machine diagnostics
// always use English, even when the active desktop language changes.
macro_rules! notices {
    ($($variant:ident => trusted!($id:literal),)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(super) enum Notice { $($variant,)+ }

        impl Notice {
            pub(super) fn label(self) -> &'static str {
                match self { $(Self::$variant => trusted!($id),)+ }
            }

            pub(super) fn english(self) -> &'static str {
                match self {
                    $(Self::$variant => {
                        static SLOT: Slot = Slot::new();
                        SLOT.builtin(Locale::EnUs, $id)
                    })+
                }
            }
        }
    }
}

notices! {
    ImagePath => trusted!("import-note-image-path"),
    ExternalFile => trusted!("import-note-external-file"),
    Index => trusted!("import-note-index"),
    Docx => trusted!("import-note-docx"),
    Docxml => trusted!("import-note-docxml"),
    RawTable => trusted!("import-note-raw-table"),
    Sheet => trusted!("import-note-sheet"),
    WikiMissing => trusted!("import-note-wiki-missing"),
    WikiAmbiguous => trusted!("import-note-wiki-ambiguous"),
    Unresolved => trusted!("import-note-unresolved"),
    Csv => trusted!("import-note-csv"),
    Unused => trusted!("import-note-unused"),
    NotionHtml => trusted!("import-note-notion-html"),
    Embedded => trusted!("import-note-embedded"),
    ImageMissing => trusted!("import-note-image-missing"),
    Epub => trusted!("import-note-epub"),
    RemoteSize => trusted!("import-note-remote-size"),
    RemoteError => trusted!("import-note-remote-error"),
    Duplicate => trusted!("import-note-duplicate"),
    Unreadable => trusted!("import-note-unreadable"),
    Cloud => trusted!("import-note-cloud"),
    ReadFile => trusted!("import-note-read-file"),
    Unsafe => trusted!("import-note-unsafe"),
    InvalidEntry => trusted!("import-note-invalid-entry"),
    Nested => trusted!("import-note-nested"),
    Encoding => trusted!("import-note-encoding"),
    Filename => trusted!("import-note-filename"),
    Ignored => trusted!("import-note-ignored"),
    Metadata => trusted!("import-note-metadata"),
    Link => trusted!("import-note-link"),
    ArchiveName => trusted!("import-note-archive-name"),
    ArchiveIgnored => trusted!("import-note-archive-ignored"),
    Depth => trusted!("import-note-depth"),
    Oversized => trusted!("import-note-oversized"),
    Mixed => trusted!("import-note-mixed"),
    HtmlIds => trusted!("import-note-html-ids"),
    HtmlPages => trusted!("import-note-html-pages"),
    Books => trusted!("import-note-books"),
    NotionIds => trusted!("import-note-notion-ids"),
    Feishu => trusted!("import-note-feishu"),
    Word => trusted!("import-note-word"),
    Markdown => trusted!("import-note-markdown"),
}

impl Notice {
    fn render(text: &str, locale: Locale, detail: &str) -> String {
        if detail.is_empty() {
            text.to_owned()
        } else if locale == Locale::ZhCn {
            format!("{text}（{detail}）")
        } else {
            format!("{text}: {detail}")
        }
    }
    pub(super) fn at(self, path: impl Into<String>) -> ImportWarning {
        self.detail(path, "")
    }
    pub(super) fn detail(self, path: impl Into<String>, value: impl ToString) -> ImportWarning {
        let detail = value.to_string();
        ImportWarning {
            path: path.into(),
            message: Self::render(self.english(), Locale::EnUs, &detail),
            notice: self,
            detail,
        }
    }
}

impl ImportWarning {
    /// Render a diagnostic without using translated text as a source revision.
    pub fn localized_message(&self) -> String {
        Notice::render(
            self.notice.label(),
            plinth_i18n::trusted_locale(),
            &self.detail,
        )
    }
}

impl ImportSource {
    /// Human-readable name used in desktop preflight and the Markdown report.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => trusted!("import-auto"),
            Self::Markdown => "Markdown",
            Self::Notion => "Notion",
            Self::Feishu => trusted!("import-feishu"),
            Self::Docx => "Word",
            Self::Html => "HTML",
            Self::Epub => "EPUB",
        }
    }
}

// Keep paths and untrusted diagnostics inside a single Markdown code span.
fn literal(text: &str) -> String {
    let text = text.replace(['\r', '\n'], " ");
    let len = text.split(|c| c != '`').map(str::len).max().unwrap_or(0) + 1;
    let ticks = "`".repeat(len);
    if len == 1 {
        format!("`{text}`")
    } else {
        format!("{ticks} {text} {ticks}")
    }
}

impl ImportReport {
    /// Render the final report in the active built-in language.
    pub fn to_markdown(&self) -> String {
        let mut out = format!("# {}\n\n", trusted!("import-report-title"));
        let _ = writeln!(
            out,
            "- {}: {}",
            trusted!("import-report-source"),
            self.source_kind.label()
        );
        for (label, count) in [
            (trusted!("import-report-docs"), self.documents_imported),
            (trusted!("import-report-assets"), self.assets_copied),
            (
                trusted!("import-report-remote"),
                self.remote_images_localized,
            ),
            (trusted!("import-report-links"), self.links_rewritten),
            (
                trusted!("import-report-properties"),
                self.front_matter_injected,
            ),
        ] {
            let _ = writeln!(out, "- {label}: {count}");
        }
        if let Some(entry) = &self.entry_document {
            let path = entry.strip_prefix(&self.output_dir).unwrap_or(entry);
            let _ = writeln!(
                out,
                "- {}: {}",
                trusted!("import-report-entry"),
                literal(&path.to_string_lossy())
            );
        }
        if !self.warnings.is_empty() {
            let _ = writeln!(
                out,
                "\n## {} ({})\n",
                trusted!("import-report-warnings"),
                self.warnings.len()
            );
            for w in &self.warnings {
                let _ = writeln!(
                    out,
                    "- {} — {}",
                    literal(&w.path),
                    literal(&w.localized_message())
                );
            }
        }
        out
    }
}

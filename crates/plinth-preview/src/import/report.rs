//! Keep the machine-readable diagnostics in English and localize the human report.
use super::{ImportReport, ImportSource, ImportWarning};
use plinth_i18n::{Locale, Slot, trusted};
use std::fmt::Write as _;

macro_rules! notices {
    ($($variant:ident => $id:literal,)+) => {
        #[derive(Debug,Clone,Copy,PartialEq,Eq)]
        pub(super) enum Notice {$($variant,)+}
        impl Notice {
            pub(super) fn label(self,locale:Locale)->&'static str {
                match self {$(
                    Self::$variant => {
                        static SLOT:Slot=Slot::new();
                        SLOT.builtin(locale,$id)
                    }
                )+}
            }
        }
    }
}

notices! {
    ImagePath => "import-note-image-path",
    ExternalFile => "import-note-external-file",
    Index => "import-note-index",
    Docx => "import-note-docx",
    Docxml => "import-note-docxml",
    RawTable => "import-note-raw-table",
    Sheet => "import-note-sheet",
    WikiMissing => "import-note-wiki-missing",
    WikiAmbiguous => "import-note-wiki-ambiguous",
    Unresolved => "import-note-unresolved",
    Csv => "import-note-csv",
    Unused => "import-note-unused",
    NotionHtml => "import-note-notion-html",
    Embedded => "import-note-embedded",
    ImageMissing => "import-note-image-missing",
    Epub => "import-note-epub",
    RemoteSize => "import-note-remote-size",
    RemoteError => "import-note-remote-error",
    Duplicate => "import-note-duplicate",
    Unreadable => "import-note-unreadable",
    Cloud => "import-note-cloud",
    ReadFile => "import-note-read-file",
    Unsafe => "import-note-unsafe",
    InvalidEntry => "import-note-invalid-entry",
    Nested => "import-note-nested",
    Encoding => "import-note-encoding",
    Filename => "import-note-filename",
    Ignored => "import-note-ignored",
    Metadata => "import-note-metadata",
    Link => "import-note-link",
    ArchiveName => "import-note-archive-name",
    ArchiveIgnored => "import-note-archive-ignored",
    Depth => "import-note-depth",
    Oversized => "import-note-oversized",
    Mixed => "import-note-mixed",
    HtmlIds => "import-note-html-ids",
    HtmlPages => "import-note-html-pages",
    Books => "import-note-books",
    NotionIds => "import-note-notion-ids",
    Feishu => "import-note-feishu",
    Word => "import-note-word",
    Markdown => "import-note-markdown",
}

impl Notice {
    fn render(self, locale: Locale, detail: &str) -> String {
        let text = self.label(locale);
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
            message: self.render(Locale::EnUs, &detail),
            notice: self,
            detail,
        }
    }
}

impl ImportWarning {
    /// Render a diagnostic without using translated text as a source revision.
    pub fn localized_message(&self) -> String {
        self.notice
            .render(plinth_i18n::trusted_locale(), &self.detail)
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

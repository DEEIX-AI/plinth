//! Native sheets on macOS, the shared keyboard-accessible alert on other desktops.
use super::*;
use std::cell::RefCell;

#[derive(Debug, Clone, Copy)]
enum Page {
    Summary,
    Options,
    Details(Filter, usize),
    Filters,
    Issues,
    Format(usize),
}

#[derive(Debug, Clone, Copy)]
enum Filter {
    All,
    Warnings,
    Skipped,
    Degraded,
    Failed,
}

#[derive(Clone, Copy)]
enum Choice {
    Go(Page),
    Run,
    Target,
    Format(ImportSource),
    Open,
    Cancel,
}

#[derive(Debug)]
pub(crate) struct Review {
    pub(super) request: ImportRequest,
    pub(super) owner: Option<PathBuf>,
    plan: Result<PreparedImport, String>,
    page: Page,
    can_open: bool,
}

const FORMATS: [ImportSource; 7] = [
    ImportSource::Auto,
    ImportSource::Markdown,
    ImportSource::Notion,
    ImportSource::Feishu,
    ImportSource::Docx,
    ImportSource::Html,
    ImportSource::Epub,
];

fn summary(plan: &PreparedImport) -> String {
    let r = plan.report();
    let m = plan.manifest();
    let counts = &m["counts"];
    let mut text = t!(
        "import-summary",
        kind = r.source_kind.label(),
        docs = r.documents_imported.to_string(),
        assets = r.assets_copied.to_string(),
        bytes = m["required_bytes"].to_string(),
        skipped = counts["skipped"].to_string(),
        failed = counts["failed"].to_string(),
        degraded = counts["degraded"].to_string(),
        warnings = r.warnings.len().to_string()
    );
    text.push_str(&format!("\n{}\n{}", r.output_dir.display(), r.report_path));
    if let Some(w) = r.warnings.first() {
        text.push_str(&format!("\n{} · {}", w.path, w.localized_message()));
    }
    text
}

impl Review {
    pub(super) fn new(
        request: ImportRequest,
        plan: Result<PreparedImport, String>,
        owner: Option<PathBuf>,
    ) -> Self {
        let can_open = plan.as_ref().is_ok_and(|p| {
            p.report().source_kind == ImportSource::Markdown
                && plinth_backend::fs::is_dir(&request.source)
        });
        Self {
            can_open,
            request,
            plan,
            owner,
            page: Page::Summary,
        }
    }

    pub(super) fn show(self: Box<Self>, app: &mut App) {
        use Choice::*;
        use Page::*;
        let source = self.request.source.display().to_string();
        let mut check = None;
        let mut buttons = Vec::new();
        let mut actions = Vec::new();
        let mut add = |title: &str, choice: Choice| {
            buttons.push(if matches!(choice, Cancel | Go(Summary)) {
                AlertButton::cancel(title)
            } else {
                AlertButton::new(title)
            });
            actions.push(choice);
        };
        let (title, detail) = match self.page {
            Summary => match &self.plan {
                Ok(plan) => {
                    check = Some((t!("import-open"), self.request.open));
                    add(t!("import-confirm"), Run);
                    add(t!("import-options"), Go(Options));
                    if self.can_open {
                        add(t!("import-direct"), Open);
                    }
                    add(t!("common-cancel"), Cancel);
                    let mut detail = format!("{source}\n{}", summary(plan));
                    if plan.report().output_dir != self.request.dest {
                        detail.push_str(&format!("\n{}", t!("import-sibling")));
                    }
                    (t!("import-review"), detail)
                }
                Err(error) => {
                    add(t!("import-format"), Go(Page::Format(0)));
                    add(t!("import-target"), Target);
                    add(t!("common-cancel"), Cancel);
                    (t!("import-unavailable"), format!("{source}\n{error}"))
                }
            },
            Options => {
                let plan = self.plan.as_ref().unwrap();
                let m = plan.manifest();
                add(t!("import-details"), Go(Filters));
                add(t!("import-target"), Target);
                add(t!("import-format"), Go(Page::Format(0)));
                let formats = m["formats"]
                    .as_object()
                    .into_iter()
                    .flat_map(|map| map.iter())
                    .map(|(kind, n)| format!("{kind} × {n}"))
                    .collect::<Vec<_>>()
                    .join(" · ");
                (
                    t!("import-options"),
                    format!("{}\n{formats}\n{}", plan.evidence(), t!("import-offline")),
                )
            }
            Page::Format(start) => {
                for &f in FORMATS.iter().skip(start).take(2) {
                    add(f.label(), Choice::Format(f));
                }
                if start + 2 < FORMATS.len() {
                    add(t!("import-more"), Go(Page::Format(start + 2)));
                }
                (t!("import-format"), source)
            }
            Filters | Issues => {
                let plan = self.plan.as_ref().unwrap();
                if matches!(self.page, Filters) {
                    add(t!("import-warnings"), Go(Details(Filter::Warnings, 0)));
                    add(t!("import-all"), Go(Details(Filter::All, 0)));
                    add(t!("import-filter"), Go(Issues));
                } else {
                    add(t!("import-skipped"), Go(Details(Filter::Skipped, 0)));
                    add(t!("import-degraded"), Go(Details(Filter::Degraded, 0)));
                    add(t!("import-failed-items"), Go(Details(Filter::Failed, 0)));
                }
                (t!("import-details"), summary(plan))
            }
            Details(filter, start) => {
                let plan = self.plan.as_ref().unwrap();
                let warnings = &plan.report().warnings;
                let inputs = plan.manifest()["inputs"].as_array().unwrap();
                let mut lines = Vec::new();
                let total = if matches!(filter, Filter::Warnings) {
                    for w in warnings.iter().skip(start).take(3) {
                        lines.push(format!("{} · {}", w.path, w.localized_message()));
                    }
                    warnings.len()
                } else {
                    let mut count = 0;
                    for item in inputs {
                        let status = item["status"].as_str().unwrap_or_default();
                        if !match filter {
                            Filter::Skipped => status == "skipped",
                            Filter::Degraded => status == "degraded",
                            Filter::Failed => status == "failed",
                            _ => true,
                        } {
                            continue;
                        }
                        count += 1;
                        if count <= start || count > start + 3 {
                            continue;
                        }
                        let outputs = item["outputs"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>();
                        let path = item["path"].as_str().unwrap_or_default();
                        let dest = if outputs.is_empty() {
                            warnings
                                .iter()
                                .find(|w| w.path == path)
                                .map(|w| w.localized_message())
                                .unwrap_or_default()
                        } else {
                            format!("→ {}", outputs.join(", "))
                        };
                        lines.push(format!(
                            "{} · {} {}",
                            path,
                            match status {
                                "normal" => t!("import-report-normal"),
                                "degraded" => t!("import-degraded"),
                                "failed" => t!("import-failed-items"),
                                "skipped" => t!("import-skipped"),
                                other => other,
                            },
                            dest
                        ));
                    }
                    count
                };
                lines.insert(
                    0,
                    format!(
                        "{}–{} / {total}",
                        (start + 1).min(total),
                        (start + 3).min(total)
                    ),
                );
                if start + 3 < total {
                    add(t!("import-more"), Go(Details(filter, start + 3)));
                }
                if start > 0 {
                    add(t!("import-prev"), Go(Details(filter, start - 3)));
                }
                add(t!("import-filter"), Go(Filters));
                (t!("import-details"), lines.join("\n"))
            }
        };
        if !matches!(self.page, Summary) {
            add(t!("import-back"), Go(Summary));
        }
        let state = RefCell::new(Some(self));
        app.show_alert(title, &detail, buttons, check, move |index, checked| {
            let mut review = state.take()?;
            if check.is_some() {
                review.request.open = checked;
            }
            let action = match actions.get(index)? {
                Cancel => return None,
                Open => ImportOutcome::Open(review.request.source),
                Target => ImportOutcome::Target(review.request),
                Run => ImportOutcome::Publish(
                    review.request,
                    Box::new(review.plan.ok()?),
                    review.owner,
                ),
                Choice::Format(format) => {
                    review.request.format = *format;
                    ImportOutcome::Retry(review.request)
                }
                Go(page) => {
                    review.page = *page;
                    ImportOutcome::Review(review)
                }
            };
            Some(WorkspaceEvent::ImportDone(Box::new(action)).into())
        });
    }
}

pub(super) fn completed(app: &mut App, report: ImportReport) {
    let title = if report.warnings.is_empty() {
        t!(
            "import-done",
            docs = report.documents_imported.to_string(),
            assets = report.assets_copied.to_string(),
            links = report.links_rewritten.to_string()
        )
    } else {
        t!(
            "import-done-warnings",
            docs = report.documents_imported.to_string(),
            assets = report.assets_copied.to_string(),
            warnings = report.warnings.len().to_string()
        )
    };
    let path = report.output_dir.join(report.report_path);
    let detail = path.display().to_string();
    if !app.show_alert(
        &title,
        &detail,
        vec![
            AlertButton::new(t!("import-report")),
            AlertButton::new(t!("import-reveal")),
            AlertButton::cancel(t!("common-close")),
        ],
        None,
        move |index, _| {
            let action = match index {
                0 => ImportOutcome::Open(path.clone()),
                1 => ImportOutcome::Reveal(path.clone()),
                _ => return None,
            };
            Some(WorkspaceEvent::ImportDone(Box::new(action)).into())
        },
    ) {
        app.flash(&title);
    }
}

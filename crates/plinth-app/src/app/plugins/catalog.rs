//! Online browsing is opt-in. Fetch the same public index for all users, then
//! filter installed IDs locally. Nothing is installed on the network thread.
use super::*;
use crate::layout::SettingsPage;
use plinth_plugin::catalog::{self, Release};
use std::{
    io::Read,
    process::Stdio,
    time::{Duration, Instant},
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CatalogView {
    #[default]
    Installed,
    Updates,
    All,
    Themes,
    Icons,
    Languages,
    Writing,
    Tools,
}

impl CatalogView {
    pub(crate) const GROUPS: [Self; 6] = [
        Self::All,
        Self::Themes,
        Self::Icons,
        Self::Languages,
        Self::Writing,
        Self::Tools,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Installed => t!("catalog-installed"),
            Self::Updates => t!("catalog-updates"),
            Self::All => t!("catalog-all"),
            Self::Themes => t!("catalog-themes"),
            Self::Icons => t!("catalog-icons"),
            Self::Languages => t!("catalog-languages"),
            Self::Writing => t!("catalog-writing"),
            Self::Tools => t!("catalog-tools"),
        }
    }

    pub(crate) fn includes(self, release: &Release) -> bool {
        self.category()
            .is_none_or(|group| release.categories.iter().any(|s| s == group))
    }

    pub(crate) fn categories(release: &Release) -> impl Iterator<Item = Self> {
        Self::GROUPS
            .into_iter()
            .filter(move |v| *v != Self::All && v.includes(release))
    }

    pub(crate) fn matches_query(release: &Release, query: &str) -> bool {
        query.is_empty()
            || CatalogView::categories(release).any(|v| v.label().to_lowercase().contains(query))
            || [
                &release.name,
                &release.id,
                &release.repository,
                release.description(),
            ]
            .into_iter()
            .any(|s: &str| s.to_lowercase().contains(query))
    }

    fn category(self) -> Option<&'static str> {
        match self {
            Self::Themes => Some("themes"),
            Self::Icons => Some("icons"),
            Self::Languages => Some("languages"),
            Self::Writing => Some("writing"),
            Self::Tools => Some("tools"),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct Browser {
    pub(crate) view: CatalogView,
    pub(crate) installed_collapsed: bool,
    pub(crate) expanded: std::collections::HashSet<String>,
    pub(crate) releases: Vec<Release>,
    loaded: Option<Instant>,
}

impl Browser {
    fn stale(&self) -> bool {
        self.loaded
            .is_none_or(|last| last.elapsed() >= Duration::from_secs(86400))
    }

    pub(crate) fn matches(&self, release: &Release, update: bool, query: &str) -> bool {
        if self.view == CatalogView::Updates && !update {
            return false;
        }
        if !self.view.includes(release) {
            return false;
        }
        CatalogView::matches_query(release, query)
    }
}

fn offline() -> String {
    t!("catalog-network").to_owned()
}

fn fetch(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let mut child = crate::web::curl()
        .args([
            "--fail",
            "--silent",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--max-time",
            "45",
            "--max-filesize",
            &limit.to_string(),
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| offline())?;
    let mut data = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or_else(offline)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data);
    if read.is_err() || data.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err(offline());
    }
    if !child.wait().map_err(|_| offline())?.success() {
        return Err(offline());
    }
    Ok(data)
}

impl App {
    pub(crate) fn extension_browser(&self) -> &Browser {
        &self.plugin_runs.browser
    }

    pub(in crate::app) fn reset_catalog(&mut self) {
        self.plugin_runs.browser = Browser::default();
        self.settings.extension_query.set_text("");
    }

    pub(in crate::app) fn open_catalog_category(&mut self, view: CatalogView) {
        if self.extensions_enabled() && !self.plugin_transfer_active() {
            self.settings_show_page(SettingsPage::Extensions);
            self.settings.extension_query.set_text("");
            self.plugin_runs.browser.installed_collapsed = !self.extensions.entries.is_empty();
            self.settings.scroll = 0.;
            self.browse_extensions(view);
        }
    }

    pub(super) fn browse_extensions(&mut self, view: CatalogView) {
        self.plugin_runs.browser.view = view;
        self.catalog_layout_changed();
        if view != CatalogView::Installed && self.extension_browser().stale() {
            self.refresh_catalog();
        }
    }

    pub(super) fn catalog_layout_changed(&mut self) {
        self.settings.cache = None;
        // Keep filters under the pointer when the new list still fills the viewport.
        if self.settings.open
            && self.settings.selected.page() == Some(SettingsPage::Extensions)
            && !self.settings_searching()
            && self.settings.scroll > 0.
        {
            let (_, max) = self.settings_scroll_area();
            self.settings.scroll = self.settings.scroll.min(max);
        }
        self.request_redraw();
    }

    pub(super) fn refresh_catalog(&mut self) {
        self.plugin_worker(|| {
            UserEvent::ExtensionCatalog(
                fetch(catalog::INDEX, catalog::INDEX_LIMIT).and_then(|data| catalog::parse(&data)),
            )
        });
    }

    pub(in crate::app) fn finish_catalog(&mut self, result: Result<Vec<Release>, String>) {
        self.plugin_runs.transferring = false;
        self.settings.cache = None;
        self.request_redraw();
        if !self.extensions_enabled() {
            return;
        }
        match result {
            Ok(items) => {
                self.plugin_runs.browser.releases = items;
                self.plugin_runs.browser.loaded = Some(Instant::now());
                self.catalog_layout_changed();
            }
            Err(err) => {
                if self.extension_browser().loaded.is_none() {
                    self.plugin_runs.browser.view = CatalogView::Installed;
                }
                self.package_error(&err);
            }
        }
    }

    pub(super) fn download_extension(&mut self, index: usize) {
        let Some(release) = self.extension_browser().releases.get(index).cloned() else {
            return;
        };
        if !release.compatible() {
            return;
        }
        let installed = self.extensions.entries.iter().find(|e| e.id == release.id);
        if installed.is_some_and(|e| !e.managed || !release.newer_than(&e.version)) {
            return;
        }
        let previous = installed.map(|e| e.version.clone());
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        self.prepare_plugin(move || {
            let url = release.url();
            let data = fetch(&url, catalog::ZIP_LIMIT)?;
            let change = release.stage(&root, &data, previous.as_deref())?;
            Ok((Box::new(change), url))
        });
    }
}

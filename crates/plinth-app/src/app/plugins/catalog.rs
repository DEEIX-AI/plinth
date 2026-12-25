//! Online browsing is opt-in. Fetch the same public index for all users, then
//! filter installed IDs locally. Nothing is installed on the network thread.
use super::*;
use crate::layout::SettingsPage;
use plinth_plugin::catalog::{self, Release};
use std::time::{Duration, Instant};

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

    pub(crate) fn metadata(r: &Release) -> String {
        let mut meta = r.version.clone();
        for category in Self::categories(r) {
            meta.push_str("  ·  ");
            meta.push_str(category.label());
        }
        meta.push_str("  ·  ");
        if r.official {
            meta.push_str(t!("catalog-official"));
        } else {
            meta.push_str(t!("catalog-community"));
            meta.push_str(" · ");
            meta.push_str(r.repository.split('/').next().unwrap_or_default());
        }
        meta
    }

    pub(crate) fn summary(r: &Release, installed: Option<&str>) -> String {
        let mut text = r.description().to_owned();
        if r.needs_process() {
            text.push_str(&format!("\n{}", plinth_i18n::trusted!("plugin-process")));
        }
        if !r.compatible() {
            text.push_str(&format!(
                "\n{}",
                t!("catalog-requires", version = r.min_plinth.as_str())
            ));
        } else if let Some(version) = installed {
            text.push_str(&format!("\n{}", t!("catalog-active", version = version)));
        }
        text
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
    pub(crate) installed_filter: Option<CatalogView>,
    pub(crate) releases: Vec<Release>,
    loaded: Option<Instant>,
}

impl Browser {
    pub(in crate::app) fn stale(&self) -> bool {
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

fn fetch(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    crate::web::fetch_public_https_bytes(url, limit as u64, Duration::from_secs(45))
        .map_err(|_| t!("catalog-network").to_owned())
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
            self.settings.scroll = 0.;
            self.browse_extensions(view);
        }
    }

    pub(super) fn browse_extensions(&mut self, view: CatalogView) {
        if self.plugin_runs.browser.view != view {
            self.settings.scroll = 0.0;
        }
        self.plugin_runs.browser.view = view;
        self.catalog_layout_changed();
        if view != CatalogView::Installed && self.extension_browser().stale() {
            self.refresh_catalog();
        }
    }

    pub(super) fn filter_installed_extensions(&mut self, view: CatalogView) {
        self.settings.scroll = 0.0;
        self.plugin_runs.browser.installed_filter = (view != CatalogView::All).then_some(view);
        self.catalog_layout_changed();
    }

    /// Infer display/filter categories for an installed extension from local contributions
    /// and (when available) catalog metadata.
    pub(crate) fn entry_categories(
        &self,
        e: &crate::extensions::registry::ExtensionEntry,
    ) -> Vec<CatalogView> {
        let mut cats = Vec::new();
        let mut push = |cat: CatalogView| {
            if !cats.contains(&cat) {
                cats.push(cat);
            }
        };
        if !e.contributed_themes.is_empty() {
            push(CatalogView::Themes);
        }
        if !e.contributed_icons.is_empty() {
            push(CatalogView::Icons);
        }
        let loc_prefix = format!("{}:", e.id);
        if self
            .extensions
            .localizations
            .iter()
            .any(|l| l.key.starts_with(&loc_prefix))
        {
            push(CatalogView::Languages);
        }
        if self
            .extensions
            .snippets
            .iter()
            .any(|s| s.extension_id == e.id)
        {
            push(CatalogView::Writing);
        }
        if e.tier == crate::extensions::Tier::L1
            || self.extensions.commands.iter().any(|c| c.id == e.id)
        {
            push(CatalogView::Tools);
        }
        if let Some(release) = self
            .extension_browser()
            .releases
            .iter()
            .find(|r| r.id == e.id)
        {
            for cat in CatalogView::categories(release) {
                push(cat);
            }
        }
        cats
    }

    pub(super) fn catalog_layout_changed(&mut self) {
        self.settings.snapshots.invalidate_motion();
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

    pub(in crate::app) fn refresh_catalog(&mut self) {
        self.plugin_worker(|| {
            super::PluginEvent::Catalog(
                fetch(catalog::INDEX, catalog::INDEX_LIMIT).and_then(|data| catalog::parse(&data)),
            )
            .into()
        });
    }

    pub(in crate::app) fn finish_catalog(&mut self, result: Result<Vec<Release>, String>) {
        self.plugin_runs.transferring = false;
        self.settings.snapshots.invalidate_motion();
        self.request_redraw();
        if !self.extensions_enabled() {
            return;
        }
        match result {
            Ok(mut items) => {
                if crate::extensions::RESOURCES_ONLY {
                    // Discovery filter only. Admission is based on the staged package.
                    items.retain(|r| {
                        !r.needs_process()
                            && r.categories.iter().all(|s| {
                                matches!(s.as_str(), "writing" | "languages" | "themes" | "icons")
                            })
                    });
                }
                self.plugin_runs.browser.releases = items;
                self.plugin_runs.browser.loaded = Some(Instant::now());
                self.catalog_layout_changed();
                let reopen_lang = self
                    .overlays
                    .context_menu
                    .as_ref()
                    .filter(|m| m.target == crate::app::MenuTarget::SettingsLanguage)
                    .and_then(|m| m.popup.as_ref())
                    .map(|p| p.at);
                if let Some(at) = reopen_lang {
                    self.open_context_menu(crate::app::MenuTarget::SettingsLanguage, at);
                }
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

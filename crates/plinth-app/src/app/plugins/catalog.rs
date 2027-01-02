//! Online browsing is opt-in. Fetch the same public index for all users, then
//! filter installed IDs locally. Nothing is installed on the network thread.
use super::*;
use crate::layout::SettingsPage;
use crate::plinth::WindowKey;
use crate::web::github::{BLOCKED_ADDRESS, INDEX_API};
use plinth_plugin::catalog::{self, Release};
use std::cell::Ref;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

const CATALOG_TTL: Duration = Duration::from_secs(86400);
const FAILURE_COOLDOWN: Duration = Duration::from_secs(300);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CatalogView {
    #[default]
    Installed,
    Preferences,
    Updates,
    All,
    Themes,
    Icons,
    Templates,
    Languages,
}

impl CatalogView {
    pub(crate) fn tab_index(self) -> usize {
        match self {
            Self::Installed | Self::Updates => 1,
            Self::Preferences => 2,
            _ => 0,
        }
    }

    pub(crate) const GROUPS: [Self; 5] = [
        Self::All,
        Self::Themes,
        Self::Icons,
        Self::Templates,
        Self::Languages,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Installed => t!("catalog-installed"),
            Self::Preferences => t!("settings-title"),
            Self::Updates => t!("catalog-updates"),
            Self::All => t!("catalog-all"),
            Self::Themes => t!("catalog-themes"),
            Self::Icons => t!("catalog-icons"),
            Self::Templates => t!("catalog-templates"),
            Self::Languages => t!("catalog-languages"),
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
        if !r.supports_platform() {
            text.push('\n');
            text.push_str(t!("catalog-platform-unavailable"));
        } else if !r.compatible() {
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
            Self::Templates => Some("templates"),
            Self::Languages => Some("languages"),
            _ => None,
        }
    }
}

/// Process-wide extension catalog state shared across editor and settings windows.
#[derive(Debug, Default)]
pub(crate) struct SharedCatalog {
    pub(crate) releases: Vec<Release>,
    loaded: Option<Instant>,
    last_failed: Option<Instant>,
    // 结果只会投递到发起窗口。窗口销毁时必须同时撤销它占用的请求。
    loading: Option<WindowKey>,
    pub(super) revision: u64,
    pub(super) request_id: u64,
    disk_checked: bool,
}

impl SharedCatalog {
    pub(in crate::app) fn stale(&self) -> bool {
        self.loaded.is_none_or(|last| last.elapsed() >= CATALOG_TTL)
    }

    pub(in crate::app) fn should_auto_refresh(&self) -> bool {
        if self.loading.is_some() || !self.stale() {
            return false;
        }
        self.last_failed
            .is_none_or(|at| at.elapsed() >= FAILURE_COOLDOWN)
    }

    pub(super) fn begin(&mut self, owner: Option<WindowKey>, interactive: bool) -> Option<u64> {
        if self.loading.is_some() || (!interactive && !self.should_auto_refresh()) {
            return None;
        }
        self.request_id = self.request_id.wrapping_add(1);
        // 没有窗口的同步调用在当前栈帧内完成。
        self.loading = owner;
        Some(self.request_id)
    }

    pub(crate) fn window_closed(&mut self, key: WindowKey) {
        if self.loading == Some(key) {
            self.loading = None;
            self.request_id = self.request_id.wrapping_add(1);
        }
    }

    fn replace_releases(&mut self, releases: Vec<Release>) {
        self.releases = releases;
        self.revision = self.revision.wrapping_add(1);
    }

    fn reset(&mut self) {
        self.replace_releases(Vec::new());
        self.loaded = None;
        self.last_failed = None;
        self.loading = None;
        self.request_id = self.request_id.wrapping_add(1);
        self.disk_checked = false;
    }
}

#[derive(Default)]
pub(crate) struct Browser {
    pub(crate) selected: Option<String>,
    pub(super) showing_readme: bool,
    readme: Option<(String, Readme)>,
    readme_lines: std::cell::RefCell<Option<ReadmeLayout>>,

    pub(crate) view: CatalogView,
    pub(crate) installed_filter: Option<CatalogView>,
}

pub(crate) struct ReadmeLayout {
    width: f32,
    size: f32,
    font_rev: u64,
    pub(crate) lines: Vec<(f32, String)>,
    pub(crate) height: f32,
}

enum Readme {
    Loading,
    Ready(String),
    Failed(ReadmeError),
}

#[derive(Debug)]
pub enum ReadmeError {
    Unavailable,
    BlockedAddress,
}

impl Browser {
    pub(crate) fn readme(&self, repository: &str) -> Option<&str> {
        let (repo, state) = self.readme.as_ref()?;
        if !self.showing_readme || repo != repository {
            return None;
        }
        Some(match state {
            Readme::Loading => t!("catalog-readme-loading"),
            Readme::Failed(ReadmeError::Unavailable) => t!("catalog-readme-error"),
            Readme::Failed(ReadmeError::BlockedAddress) => t!("catalog-address-blocked"),
            Readme::Ready(text) => text,
        })
    }

    // Reflow only when the source or font metrics change. Scroll and pointer
    // updates should not shape a whole document on the UI thread.
    pub(crate) fn readme_layout(
        &self,
        content: &str,
        width: f32,
        size: f32,
        font_rev: u64,
        mut measure: impl FnMut(&str) -> f32,
    ) -> Ref<'_, ReadmeLayout> {
        let mut cache = self.readme_lines.borrow_mut();
        if !cache
            .as_ref()
            .is_some_and(|c| c.width == width && c.size == size && c.font_rev == font_rev)
        {
            let mut height = 0.;
            let mut lines = vec![];
            for paragraph in content.lines() {
                for line in plinth_cpui::wrap_text(paragraph, width, &mut measure) {
                    lines.push((height, line.to_owned()));
                    height += crate::theme::SETTINGS_DESC_LINE + 2.;
                }
                height += 6.;
            }
            *cache = Some(ReadmeLayout {
                width,
                size,
                font_rev,
                lines,
                height,
            });
        }
        drop(cache);
        Ref::map(self.readme_lines.borrow(), |cache| cache.as_ref().unwrap())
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

fn filter_releases(items: &mut Vec<Release>) {
    // Discovery filter only. Admission is rechecked against the staged package.
    items.retain(|r| {
        r.categories.iter().all(|s| {
            CatalogView::GROUPS
                .iter()
                .any(|v| v.category() == Some(s.as_str()))
        })
    });
}

fn disk_cache_path(source: &str, schema: u32) -> Option<PathBuf> {
    let dir = plinth_config::files::cache_dir()?;
    // Only the original v1 catalog may reuse the cache written before the split.
    if source == catalog::EXTENSIONS_INDEX && schema == 1 {
        return Some(dir.join("extension-catalog-v1.json"));
    }
    let key = plinth_ext::sha256_hex(source.as_bytes());
    Some(dir.join(format!("extension-catalog-v{schema}-{key}.json")))
}

#[allow(
    clippy::disallowed_methods,
    reason = "local-only: caches the public extension catalog under the local cache directory"
)]
fn read_disk_cache() -> Option<(Vec<Release>, Duration)> {
    let path = disk_cache_path(catalog::INDEX, catalog::INDEX_SCHEMA)?;
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > catalog::INDEX_LIMIT as u64 {
        return None;
    }
    let age = meta
        .modified()
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .unwrap_or(CATALOG_TTL);
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(catalog::INDEX_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let mut items = catalog::parse(&bytes).ok()?;
    filter_releases(&mut items);
    // A catalog cached before a desktop upgrade may have no builds for this host.
    let age = if items
        .iter()
        .any(|r| r.official && r.categories == ["languages"])
    {
        age
    } else {
        CATALOG_TTL
    };
    Some((items, age))
}

#[allow(
    clippy::disallowed_methods,
    reason = "local-only: caches the public extension catalog under the local cache directory"
)]
fn write_disk_cache(bytes: &[u8]) {
    if bytes.len() > catalog::INDEX_LIMIT {
        return;
    }
    let Some(path) = disk_cache_path(catalog::INDEX, catalog::INDEX_SCHEMA) else {
        return;
    };
    let Some(parent) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok((temp, mut file)) =
        plinth_config::files::create_temporary(parent, "extension-catalog", true)
    else {
        return;
    };
    let written = file.write_all(bytes);
    drop(file);
    if written.is_err() || std::fs::rename(&temp, &path).is_err() {
        let _ = std::fs::remove_file(&temp);
    }
}

fn network_message(error: &str) -> String {
    if error == BLOCKED_ADDRESS {
        t!("catalog-address-blocked")
    } else {
        t!("catalog-network")
    }
    .to_owned()
}

// Retry once within the original deadline. Parsing, checksum and package validation
// happen outside this function, so rejected content never triggers another download.
fn fetch(
    url: &str,
    limit: usize,
    mut get: impl FnMut(&str, u64, Duration) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    let budget = Duration::from_secs(45);
    let deadline = Instant::now() + budget;
    let index = url == catalog::INDEX;
    let first = if index {
        Duration::from_secs(25)
    } else {
        budget
    };
    get(url, limit as u64, first)
        .or_else(|err| {
            let remaining = deadline.saturating_duration_since(Instant::now());
            // A DNS or connect failure may be specific to the raw content host.
            let transient = matches!(
                err.as_str(),
                "HTTP error 502"
                    | "HTTP error 503"
                    | "HTTP error 504"
                    | "Remote download timed out"
            ) || ["curl: (28)", "curl: (35)", "curl: (52)", "curl: (56)"]
                .iter()
                .any(|prefix| err.starts_with(prefix));
            let unreachable = index
                && ["curl: (6)", "curl: (7)"]
                    .iter()
                    .any(|prefix| err.starts_with(prefix));
            if !(transient || unreachable) || remaining < Duration::from_secs(1) {
                return Err(err);
            }
            get(if index { INDEX_API } else { url }, limit as u64, remaining)
        })
        .map_err(|err| network_message(&err))
}

pub(super) fn fetch_archive(url: &str) -> Result<Vec<u8>, String> {
    fetch(url, catalog::ZIP_LIMIT, crate::web::github::fetch)
}

fn fetch_index(
    get: impl FnMut(&str, u64, Duration) -> Result<Vec<u8>, String>,
) -> Result<(Vec<Release>, Option<Vec<u8>>), String> {
    let data = fetch(catalog::INDEX, catalog::INDEX_LIMIT, get)?;
    catalog::parse(&data).map(|items| (items, Some(data)))
}

impl App {
    // Only an explicit README request contacts the publisher's public repository.
    // Ignore assets, link targets, HTML and front matter in the document.
    pub(super) fn show_readme(&mut self, index: usize) {
        let Some(repository) = self
            .catalog_releases()
            .get(index)
            .map(|r| r.repository.clone())
        else {
            return;
        };
        self.settings.extension_detail_scroll = 0.;
        self.fade_segment(
            crate::app::animation::SegmentGroup::Details,
            usize::from(self.plugin_runs.browser.showing_readme),
            1,
        );
        let browser = &mut self.plugin_runs.browser;
        browser.showing_readme = true;
        if matches!(
            &browser.readme,
            Some((repo, Readme::Ready(_) | Readme::Loading)) if repo == &repository
        ) {
            self.request_redraw();
            return;
        }
        browser.readme_lines.take();
        browser.readme = Some((repository.clone(), Readme::Loading));
        let Some(proxy) = self.link.proxy.clone() else {
            self.finish_readme(repository, Err(ReadmeError::Unavailable));
            return;
        };
        let repo = repository.clone();
        let worker = std::thread::Builder::new()
            .name("extension-readme".into())
            .spawn(move || {
                let url = format!("https://raw.githubusercontent.com/{repo}/HEAD/README.md");
                let text = crate::web::github::fetch(&url, 256 * 1024, Duration::from_secs(12))
                    .map_err(|error| {
                        if error == BLOCKED_ADDRESS {
                            ReadmeError::BlockedAddress
                        } else {
                            ReadmeError::Unavailable
                        }
                    })
                    .and_then(|bytes| {
                        let source =
                            std::str::from_utf8(&bytes).map_err(|_| ReadmeError::Unavailable)?;
                        let text = plinth_preview::markdown::search_text(source).text;
                        (!text.trim().is_empty())
                            .then_some(text)
                            .ok_or(ReadmeError::Unavailable)
                    });
                let _ = proxy.send_event(
                    super::PluginEvent::Readme {
                        repository: repo,
                        text,
                    }
                    .into(),
                );
            });
        if worker.is_err() {
            self.finish_readme(repository, Err(ReadmeError::Unavailable));
        }
        self.request_redraw();
    }

    pub(super) fn finish_readme(&mut self, repository: String, text: Result<String, ReadmeError>) {
        if let Some((repo, state)) = &mut self.plugin_runs.browser.readme
            && repo == &repository
            && matches!(state, Readme::Loading)
        {
            self.plugin_runs.browser.readme_lines.take();
            *state = text.map_or_else(Readme::Failed, Readme::Ready);
            self.settings.snapshots.invalidate_motion();
            self.request_redraw();
        }
    }

    pub(crate) fn extension_browser(&self) -> &Browser {
        &self.plugin_runs.browser
    }

    pub(crate) fn catalog_releases(&self) -> Ref<'_, [Release]> {
        Ref::map(self.link.shared.extension_catalog.borrow(), |cat| {
            cat.releases.as_slice()
        })
    }

    pub(crate) fn catalog_loading(&self) -> bool {
        self.link
            .shared
            .extension_catalog
            .borrow()
            .loading
            .is_some()
    }

    pub(in crate::app) fn catalog_stale(&self) -> bool {
        self.link.shared.extension_catalog.borrow().stale()
    }

    pub(in crate::app) fn catalog_should_auto_refresh(&self) -> bool {
        self.ensure_disk_catalog_loaded();
        self.link
            .shared
            .extension_catalog
            .borrow()
            .should_auto_refresh()
    }

    fn ensure_disk_catalog_loaded(&self) {
        let mut catalog = self.link.shared.extension_catalog.borrow_mut();
        if catalog.disk_checked {
            return;
        }
        catalog.disk_checked = true;
        if catalog.releases.is_empty()
            && let Some((items, age)) = read_disk_cache()
        {
            catalog.replace_releases(items);
            if age < CATALOG_TTL {
                catalog.loaded = Instant::now()
                    .checked_sub(age)
                    .or_else(|| Some(Instant::now()));
            }
        }
    }

    pub(in crate::app) fn reset_catalog(&mut self) {
        self.plugin_runs.browser = Browser::default();
        self.link.shared.extension_catalog.borrow_mut().reset();
        self.settings.extension_query.set_text("");
        self.settings.extension_detail_scroll = 0.;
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
            self.fade_segment(
                crate::app::animation::SegmentGroup::Catalog,
                self.plugin_runs.browser.view.tab_index(),
                view.tab_index(),
            );
            self.settings.extension_detail_scroll = 0.;
            self.settings.scroll = 0.0;
        }
        self.plugin_runs.browser.showing_readme = false;
        self.plugin_runs.browser.view = view;
        self.ensure_disk_catalog_loaded();
        self.catalog_layout_changed();
        if !matches!(view, CatalogView::Installed | CatalogView::Preferences)
            && self.catalog_stale()
        {
            self.refresh_catalog();
        }
    }

    pub(super) fn filter_installed_extensions(&mut self, view: CatalogView) {
        self.settings.scroll = 0.0;
        self.plugin_runs.browser.showing_readme = false;
        self.plugin_runs.browser.view = CatalogView::Installed;
        self.settings.extension_detail_scroll = 0.;
        self.plugin_runs.browser.installed_filter = (view != CatalogView::All).then_some(view);
        self.catalog_layout_changed();
    }

    /// Infer display/filter categories for an installed extension from local contributions
    /// and (when available) catalog metadata.
    pub(crate) fn entry_categories(
        &self,
        e: &crate::extensions::registry::ExtensionEntry,
        release: Option<&Release>,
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
        if e.has_templates {
            push(CatalogView::Templates);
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
        if let Some(release) = release {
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
        self.refresh_catalog_inner(true);
    }

    pub(in crate::app) fn refresh_catalog_silent(&mut self) {
        self.refresh_catalog_inner(false);
    }

    fn refresh_catalog_inner(&mut self, interactive: bool) {
        if !self.extensions_enabled() {
            return;
        }
        self.ensure_disk_catalog_loaded();
        if !interactive && self.link.proxy.is_none() {
            return;
        }
        let Some(request_id) = self
            .link
            .shared
            .extension_catalog
            .borrow_mut()
            .begin(self.link.key, interactive)
        else {
            return;
        };
        let fetch_catalog = || fetch_index(crate::web::github::fetch);
        let Some(proxy) = self.link.proxy.clone() else {
            self.finish_catalog_with(request_id, interactive, fetch_catalog());
            return;
        };
        match std::thread::Builder::new()
            .name("plugin-catalog".into())
            .spawn(move || {
                let result = fetch_catalog();
                let _ = proxy.send_event(
                    super::PluginEvent::Catalog {
                        request_id,
                        interactive,
                        result,
                    }
                    .into(),
                );
            }) {
            Ok(_) => {
                if self.settings.open {
                    self.request_redraw();
                }
            }
            Err(e) => {
                self.finish_catalog_with(request_id, interactive, Err(e.to_string()));
            }
        }
    }

    #[cfg(all(test, unix, feature = "resource-extensions"))]
    pub(in crate::app) fn finish_catalog(&mut self, result: Result<Vec<Release>, String>) {
        let request_id = self.link.shared.extension_catalog.borrow().request_id;
        self.finish_catalog_with(request_id, true, result.map(|items| (items, None)));
    }

    pub(in crate::app) fn finish_catalog_with(
        &mut self,
        request_id: u64,
        interactive: bool,
        result: Result<(Vec<Release>, Option<Vec<u8>>), String>,
    ) {
        let loaded_before = {
            let mut catalog = self.link.shared.extension_catalog.borrow_mut();
            if request_id != catalog.request_id {
                return;
            }
            catalog.loading = None;
            catalog.loaded.is_some() || !catalog.releases.is_empty()
        };
        self.settings.snapshots.invalidate_motion();
        self.request_redraw();
        if !self.extensions_enabled() {
            return;
        }
        match result {
            Ok((mut items, raw_bytes)) => {
                filter_releases(&mut items);
                {
                    let mut catalog = self.link.shared.extension_catalog.borrow_mut();
                    catalog.replace_releases(items);
                    catalog.loaded = Some(Instant::now());
                    catalog.last_failed = None;
                }
                if let Some(bytes) = raw_bytes {
                    write_disk_cache(&bytes);
                }
                // 语言列表即使顺序不变，在整个目录里的位置、版本和更新按钮也可能已变。
                self.hits.extensions_parts.clear();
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
                self.link.shared.extension_catalog.borrow_mut().last_failed = Some(Instant::now());
                if !loaded_before
                    && !matches!(
                        self.plugin_runs.browser.view,
                        CatalogView::Installed | CatalogView::Preferences
                    )
                {
                    self.plugin_runs.browser.view = CatalogView::Installed;
                }
                if interactive && self.settings.open {
                    self.package_error(&err);
                }
            }
        }
    }

    pub(super) fn download_extension(&mut self, index: usize) {
        let Some(release) = self.catalog_releases().get(index).cloned() else {
            return;
        };
        if !release.compatible() {
            return;
        }
        let installed = self.extensions.entries.iter().find(|e| e.id == release.id);
        if installed.is_some_and(|e| !e.can_update_to(&release)) {
            return;
        }
        let previous = installed.map(|e| e.version.clone());
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        self.prepare_plugin(move || {
            let url = release.url();
            let data = fetch_archive(&url)?;
            let change = release.stage(&root, &data, previous.as_deref())?;
            Ok((Box::new(change), url))
        });
    }
}

#[cfg(all(test, unix, feature = "resource-extensions"))]
#[test]
fn catalog_lookup_waits_for_a_language_or_extension_request() {
    let mut app = crate::app::snapshot::blank_app(false);
    app.config.experimental_extensions = Some(true);
    app.open_settings_page(Some(SettingsPage::General));
    app.settings_show_page(SettingsPage::Appearance);
    app.settings_show_page(SettingsPage::General);
    assert!(!app.link.shared.extension_catalog.borrow().disk_checked);
    app.open_context_menu(crate::app::MenuTarget::SettingsLanguage, (10., 10.));
    assert!(app.link.shared.extension_catalog.borrow().disk_checked);
    assert!(!app.catalog_loading());
}

#[test]
fn catalog_caches_are_scoped_to_source_and_schema() {
    let original = catalog::EXTENSIONS_INDEX;
    let split = catalog::INDEX;
    let existing = disk_cache_path(original, 1).unwrap();
    assert!(existing.ends_with("extension-catalog-v1.json"));
    assert_ne!(existing, disk_cache_path(split, 1).unwrap());
    assert_ne!(disk_cache_path(split, 1), disk_cache_path(split, 2));
}

#[cfg(all(test, unix, feature = "resource-extensions"))]
#[test]
fn offline_catalog_after_restart_keeps_only_supported_entries_and_rejects_bad_cache() {
    let (mut app, _) = super::store_tests::manager("catalog-offline");
    let icon = serde_json::json!({
        "id":"writer.ink","name":"Ink","version":"1.2.0","minPlinth":"0.1.0-beta.1",
        "repository":"writer/ink","tag":"v1","asset":"ink.zip","official":false,
        "sha256":"a".repeat(64),"categories":["icons"],"permissions":[],
        "summary":{"en":"Icons","zh":"图标"}
    });
    let mut other = icon.clone();
    other["id"] = "writer.other".into();
    other["categories"] = serde_json::json!(["icons", "unsupported"]);
    let raw =
        serde_json::to_vec(&serde_json::json!({"schema":1,"extensions":[icon,other]})).unwrap();
    let cache = disk_cache_path(catalog::INDEX, catalog::INDEX_SCHEMA).unwrap();
    let prior = disk_cache_path(catalog::INDEX, 0).unwrap();
    plinth_backend::fs::create_dir_all(cache.parent().unwrap()).unwrap();
    plinth_backend::fs::write(&prior, &raw).unwrap();
    std::os::unix::fs::symlink(&prior, &cache).unwrap();
    assert!(read_disk_cache().is_none());
    let id = app.link.shared.extension_catalog.borrow().request_id;
    app.finish_catalog_with(
        id,
        false,
        Ok((catalog::parse(&raw).unwrap(), Some(raw.clone()))),
    );
    assert_eq!(plinth_backend::fs::read(&cache).unwrap(), raw);
    let mut reopened = crate::app::snapshot::blank_app(false);
    reopened.config.experimental_extensions = Some(true);
    reopened.ensure_disk_catalog_loaded();
    assert!(reopened.catalog_stale());
    let id = reopened.link.shared.extension_catalog.borrow().request_id;
    reopened.finish_catalog_with(id, false, Err("offline".into()));
    assert_eq!(reopened.catalog_releases().len(), 1);
    assert_eq!(reopened.catalog_releases()[0].id, "writer.ink");
    assert_eq!(plinth_backend::fs::read(&cache).unwrap(), raw);
    plinth_backend::fs::write(&cache, br#"{"schema":2,"extensions":[]}"#).unwrap();
    assert!(read_disk_cache().is_none());
    assert_eq!(plinth_backend::fs::read(prior).unwrap(), raw);
}

#[test]
fn catalog_non_public_resolution_is_actionable_and_never_retried() {
    let mut calls = 0;
    let result = fetch_index(|_, _, _| {
        calls += 1;
        Err(BLOCKED_ADDRESS.into())
    });
    assert_eq!(calls, 1);
    assert_eq!(result.unwrap_err(), t!("catalog-address-blocked"));
    assert_eq!(network_message("HTTP error 404"), t!("catalog-network"));
}

#[test]
fn registry_transport_failure_retries_only_the_same_source_before_parsing() {
    let mut requests = Vec::new();
    let bytes = br#"{"schema":1,"extensions":[]}"#;
    let (_, cached) = fetch_index(|url, limit, timeout| {
        assert_eq!(limit, catalog::INDEX_LIMIT as u64);
        assert!(timeout <= Duration::from_secs(45));
        requests.push(url.to_owned());
        if requests.len() == 1 {
            Err("HTTP error 503".into())
        } else {
            Ok(bytes.to_vec())
        }
    })
    .unwrap();
    assert_eq!(requests, [catalog::INDEX, INDEX_API]);
    assert_eq!(cached.as_deref(), Some(bytes.as_slice()));

    let mut calls = 0;
    assert!(
        fetch_index(|_, _, _| {
            calls += 1;
            Ok(b"invalid index".to_vec())
        })
        .is_err()
    );
    assert_eq!(calls, 1);
    calls = 0;
    assert!(
        fetch_index(|_, _, _| {
            calls += 1;
            Err("HTTP error 503".into())
        })
        .is_err()
    );
    assert_eq!(calls, 2);
}

#[test]
#[ignore = "requires access to the published GitHub catalog through the API"]
fn published_catalog_falls_back_when_the_raw_host_is_unreachable() {
    let (items, _) = fetch_index(|url, limit, timeout| {
        if url == catalog::INDEX {
            return Err("curl: (6) Could not resolve host".into());
        }
        assert_eq!(url, INDEX_API);
        crate::web::github::fetch(url, limit, timeout)
    })
    .unwrap();
    assert!(items.iter().any(|r| r.official));
}

#[test]
fn archive_retry_keeps_the_original_url_limit_and_deadline() {
    let url = "https://github.com/author/main/releases/download/v1/pack.zip";
    for failure in [
        "curl: (35) Connection reset by peer",
        "HTTP error 503",
        "HTTP error 404",
        "Remote resource exceeds size limit",
        "curl: (60) certificate error",
    ] {
        let mut calls = 0;
        let result = fetch(url, catalog::ZIP_LIMIT, |target, limit, timeout| {
            assert_eq!(target, url);
            assert_eq!(limit, catalog::ZIP_LIMIT as u64);
            assert!(timeout <= Duration::from_secs(45));
            calls += 1;
            if calls == 1 {
                Err(failure.to_owned())
            } else {
                Ok(vec![42])
            }
        });
        let retry = failure.starts_with("curl: (35)") || failure == "HTTP error 503";
        assert_eq!(result.is_ok(), retry, "{failure}");
        assert_eq!(calls, if retry { 2 } else { 1 });
    }
}

#[cfg(all(test, unix, feature = "resource-extensions"))]
#[test]
fn readme_selection_ignores_stale_content_and_scroll_is_local() {
    use super::store_tests::{manage_click, manager};
    use crate::layout::PluginAction::*;
    let (mut app, _) = manager("catalog-readme");
    let item = serde_json::json!({"schema":1,"extensions":[{
        "id":"writer.notes","name":"Notes","version":"1.0.0","minPlinth":"0.1.4",
        "repository":"writer/notes","tag":"v1","asset":"notes.zip","official":false,
        "categories":["templates"],"permissions":[],"summary":{"en":"Note templates","zh":"笔记模板"},"sha256":"a".repeat(64)
    }]});
    app.finish_catalog(catalog::parse(&serde_json::to_vec(&item).unwrap()));
    manage_click(&mut app, Browse(CatalogView::All));
    let repo = "writer/notes".to_owned();
    app.plugin_runs.browser.readme = Some((repo.clone(), self::Readme::Loading));
    manage_click(&mut app, Readme(0));
    app.finish_readme("other/repo".into(), Ok("stale".into()));
    assert_eq!(
        app.extension_browser().readme(&repo),
        Some(t!("catalog-readme-loading"))
    );
    app.finish_readme(repo, Ok("Example paragraph.\n".repeat(80)));
    let page = app.settings_layout();
    let layout = app.extensions_layout_in(&page);
    crate::app::snapshot::shoot(&mut app, "extension-readme");
    let detail = layout.detail.unwrap();
    assert!(layout.detail_max > 100.);
    app.settings_scroll_by_at(&page, (detail.x + 30., detail.y + 120.), -90.);
    assert_eq!(app.settings.extension_detail_scroll, 90.);
    assert_eq!(app.settings.scroll, 0.);
    app.settings_scroll_by_at(
        &page,
        (layout.scroll_body.x + 5., layout.scroll_body.y + 10.),
        -30.,
    );
    assert_eq!(app.settings.extension_detail_scroll, 90.);
}

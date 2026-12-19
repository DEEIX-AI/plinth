use super::App;
use crate::app::CatalogView;
use plinth_plugin::catalog::Release;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PreviewSample {
    Menu([&'static str; 4]),
    Colors([u32; 6]),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtensionPreview {
    pub(crate) release: Release,
    pub(crate) installed: Option<String>,
    pub(crate) description: String,
    pub(crate) sample: Option<PreviewSample>,
}

impl ExtensionPreview {
    pub(in crate::app) fn new(release: &Release, installed: Option<String>) -> Self {
        let sample = if release.official && CatalogView::Languages.includes(release) {
            App::bundled_menu_sample(&release.id).map(PreviewSample::Menu)
        } else if CatalogView::Themes.includes(release) {
            release.theme_colors().map(PreviewSample::Colors)
        } else {
            None
        };
        Self {
            release: release.clone(),
            description: CatalogView::summary(release, installed.as_deref()),
            installed,
            sample,
        }
    }

    pub(super) fn extra_height(&self) -> f32 {
        // Metadata, source and spacing around the optional sample.
        84. + match self.sample {
            Some(PreviewSample::Menu(_)) => 144.,
            Some(PreviewSample::Colors(_)) => 56.,
            None => 0.,
        }
    }

    pub(super) fn download_index(&self, app: &App) -> Option<usize> {
        if !app.extensions_enabled() || app.plugin_transfer_active() || !self.release.compatible() {
            return None;
        }
        let local = app
            .extensions
            .entries
            .iter()
            .find(|e| e.id == self.release.id);
        if local.map(|e| e.version.as_str()) != self.installed.as_deref()
            || local.is_some_and(|e| !e.managed || !self.release.newer_than(&e.version))
        {
            return None;
        }
        // Reordering is safe. A changed or removed release needs a fresh preview.
        app.extension_browser()
            .releases
            .iter()
            .position(|r| r == &self.release)
    }
}

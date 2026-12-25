use super::{App, FormDialog, FormPlan, QuestionInput, QuestionView};
use crate::app::CatalogView;
use crate::layout::DialogLayout;
use plinth_i18n::t;
use plinth_plugin::catalog::Release;
use plinth_render::Rect;

/// Desktop-only form dialog variants gated behind `not(target_arch = "wasm32")`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DesktopForm {
    Archive(std::path::PathBuf),
    HistorySearch,
    Extension(Box<ExtensionPreview>),
}

impl DesktopForm {
    pub(super) fn view(&self) -> QuestionView {
        match self {
            DesktopForm::Archive(_) | DesktopForm::HistorySearch => {
                let archive = matches!(self, DesktopForm::Archive(_));
                QuestionView {
                    title: if archive {
                        t!("history-add")
                    } else {
                        t!("history-search")
                    }
                    .to_owned(),
                    values: vec![],
                    inputs: vec![QuestionInput {
                        label: if archive {
                            t!("history-note")
                        } else {
                            t!("history-query")
                        },
                        placeholder: if archive {
                            t!("history-placeholder")
                        } else {
                            t!("history-search-placeholder")
                        },
                    }],
                }
            }
            DesktopForm::Extension(preview) => QuestionView {
                title: preview.release.name.clone(),
                values: vec![],
                inputs: vec![],
            },
        }
    }

    pub(super) fn reading_layout(
        &self,
        window: Rect,
        measure: impl FnMut(&str) -> f32,
    ) -> Option<DialogLayout> {
        let DesktopForm::Extension(preview) = self else {
            return None;
        };
        Some(DialogLayout::reading(
            window,
            &preview.description,
            preview.extra_height(),
            measure,
        ))
    }

    pub(super) fn plan(&self, app: &App, _dialog: &FormDialog) -> FormPlan {
        match self {
            DesktopForm::Archive(_) | DesktopForm::HistorySearch => FormPlan {
                confirm: if matches!(self, DesktopForm::Archive(_)) {
                    t!("history-add")
                } else {
                    t!("history-search")
                },
                enabled: true,
            },
            DesktopForm::Extension(preview) => FormPlan {
                confirm: if preview.installed.is_some() {
                    t!("plugin-update")
                } else {
                    t!("plugin-install")
                },
                enabled: preview.download_index(app).is_some(),
            },
        }
    }
}

impl App {
    pub(super) fn close_desktop_form(&mut self, _form: DesktopForm) {}

    pub(super) fn submit_desktop_form(&mut self, form: DesktopForm, dialog_text: String) {
        match form {
            DesktopForm::Archive(root) => {
                self.close_form_dialog();
                self.add_archive(&root, dialog_text);
            }
            DesktopForm::HistorySearch => {
                self.close_form_dialog();
                self.search_history(dialog_text);
            }
            DesktopForm::Extension(preview) => {
                if let Some(index) = preview.download_index(self) {
                    self.close_form_dialog();
                    self.manage_plugin(crate::layout::PluginAction::Download(index));
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PreviewSample {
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
        let sample = if CatalogView::Themes.includes(release) {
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

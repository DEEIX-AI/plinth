//! Keep the storage editor, the path example and actual image insertion on one resolver.
use super::*;
use plinth_editor::paste::{self, ImageLocation};

pub(in crate::app) fn image_location_label(location: ImageLocation) -> &'static str {
    match location {
        ImageLocation::Document => t!("settings-image-document"),
        ImageLocation::DocumentFolder => t!("settings-image-document-folder"),
        ImageLocation::Workspace => t!("settings-image-workspace"),
        ImageLocation::WorkspaceFolder => t!("settings-image-workspace-folder"),
        ImageLocation::Custom => t!("settings-image-custom"),
    }
}

#[derive(Debug)]
pub(crate) struct ImageFolderDraft {
    root: PathBuf,
    original: Option<String>,
    value: Option<String>,
}

impl App {
    pub(crate) fn image_workspace_override(&self) -> bool {
        self.panels.project_image_folder.is_some()
    }

    pub(in crate::app) fn image_destination(&self) -> (ImageLocation, &str) {
        ImageLocation::parse(
            self.panels.project_image_folder.as_deref(),
            self.config.markdown_image_folder.as_deref(),
        )
    }

    // Only the settings window sees a pending change. Pasting always uses image_destination.
    fn displayed_destination(&self) -> (ImageLocation, &str) {
        match &self.settings.image_draft {
            Some(draft) => ImageLocation::parse(
                draft.value.as_deref(),
                self.config.markdown_image_folder.as_deref(),
            ),
            None => self.image_destination(),
        }
    }

    pub(crate) fn restoring_image_location(&self) -> bool {
        self.settings
            .image_draft
            .as_ref()
            .is_some_and(|d| d.original.is_some())
    }

    pub(crate) fn editing_project_folder(&self) -> bool {
        self.settings
            .image_draft
            .as_ref()
            .map_or_else(|| self.image_workspace_override(), |d| d.original.is_none())
    }

    pub(crate) fn show_image_folder(&self) -> bool {
        !self.restoring_image_location()
            && self.image_location().has_path()
            && (self.settings_searching()
                || self.settings.image_details
                || self.settings.image_draft.is_some()
                || matches!(self.settings.editing, Some((Setting::ImageFolder, _)))
                || matches!(self.settings.error, Some((Setting::ImageFolder, _))))
    }

    pub(crate) fn image_location(&self) -> ImageLocation {
        self.settings
            .image_location_edit
            .unwrap_or_else(|| self.displayed_destination().0)
    }

    pub(crate) fn image_folder_input(&self) -> &str {
        self.displayed_destination().1
    }

    pub(in crate::app) fn choose_image_location(&mut self, location: ImageLocation) {
        if self.restoring_image_location() {
            return;
        }
        self.settings_leave_field();
        if !location.has_path() {
            if let Err(message) = self.save_image_location(location, "") {
                self.settings.error = Some((Setting::ImageLocation, message));
            }
            self.settings.selected = Setting::ImageLocation;
            self.request_redraw();
            return;
        }
        // Do not persist an incomplete location when the menu is dismissed or the edit cancelled.
        let (previous, path) = self.displayed_destination();
        let initial = match (previous, location) {
            (ImageLocation::Custom, ImageLocation::Custom) => path,
            (_, ImageLocation::Custom) => "",
            (ImageLocation::Custom, _)
            | (ImageLocation::Document | ImageLocation::Workspace, _) => "assets",
            _ => path,
        }
        .to_owned();
        if !self.settings.search.text().is_empty() {
            self.settings_show_page(SettingsPage::Images);
        }
        self.settings_start_editing(Setting::ImageFolder);
        self.settings.image_location_edit = Some(location);
        if let Some((_, field)) = &mut self.settings.editing {
            field.set_text(&initial);
            field.select_all();
        }
        // Keep the result visible while typing, but prioritize the field in very short windows.
        self.settings_scroll_setting_into_view(Setting::ImageSavePreview);
        self.settings_scroll_setting_into_view(Setting::ImageFolder);
    }

    fn write_image_override(&mut self, value: Option<String>) -> Result<(), String> {
        let root = self
            .workspace_config_root()
            .ok_or_else(|| t!("settings-workspace-image-folder-no-workspace").to_owned())?;
        Config::save_project_image_folder(root, value.as_deref()).map_err(|e| e.to_string())?;
        self.panels.project_image_folder = value;
        // Wake the editor window immediately, even when workspace file watching is delayed.
        self.store.config_rev += 1;
        self.settings.scroll_base = None;
        Ok(())
    }

    pub(crate) fn image_scope_label(&self) -> &'static str {
        if self.settings.image_draft.is_some() {
            t!("settings-image-cancel-scope")
        } else if self.image_workspace_override() {
            t!("settings-image-restore-scope")
        } else {
            t!("settings-image-global-desc")
        }
    }

    pub(in crate::app) fn change_image_scope(&mut self) {
        let Some(root) = self.workspace_config_root().map(Path::to_owned) else {
            return;
        };
        self.settings_cancel_field();
        if self.settings.image_draft.take().is_none() {
            let original = self.panels.project_image_folder.clone();
            // A workspace setting is shareable. Never prefill it with a private absolute path.
            let value = if original.is_some() {
                None
            } else {
                let (location, path) = self.image_destination();
                if location == ImageLocation::Custom {
                    Some("./assets".to_owned())
                } else {
                    location
                        .setting(path, true)
                        .or_else(|| Some("./assets".into()))
                }
            };
            self.settings.image_draft = Some(ImageFolderDraft {
                root,
                original,
                value,
            });
        }
        self.settings.selected = Setting::ImageLocation;
        self.settings.error = None;
        self.settings.scroll_base = None;
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    pub(super) fn apply_image_scope(&mut self) {
        let Some(draft) = &self.settings.image_draft else {
            return;
        };
        if matches!(
            self.settings.error,
            Some((Setting::ImageFolder | Setting::ImageLocation, _))
        ) {
            return;
        }
        let current = self.workspace_config_root();
        if current != Some(draft.root.as_path())
            || Config::load_project_readonly(&draft.root)
                .and_then(|(config, _)| config.markdown_image_folder)
                .filter(|path| !path.trim().is_empty())
                != draft.original
        {
            self.settings.image_draft = None;
            self.refresh_project_markdown();
            self.settings.selected = Setting::ImageLocation;
            self.settings.error = Some((
                Setting::ImageLocation,
                t!("settings-image-scope-changed").to_owned(),
            ));
        } else {
            let value = draft.value.clone();
            match self.write_image_override(value) {
                Ok(()) => {
                    self.settings.image_draft = None;
                    self.settings.selected = Setting::ImageLocation;
                    self.settings.error = None;
                }
                Err(message) => {
                    self.settings.error = Some((Setting::ImageWorkspaceOverride, message))
                }
            }
        }
        self.settings.scroll_base = None;
        self.request_redraw();
    }

    fn save_image_location(&mut self, location: ImageLocation, input: &str) -> Result<(), String> {
        if self.restoring_image_location() {
            return Ok(());
        }
        let project = self.editing_project_folder();
        let raw = location.setting(input, project).ok_or_else(|| {
            if location == ImageLocation::Custom {
                t!("settings-image-custom-invalid")
            } else {
                t!("settings-image-folder-invalid")
            }
            .to_owned()
        })?;
        if project {
            if location == ImageLocation::Custom {
                let (root, doc) = self.image_example_context();
                let Some(root) = root else {
                    return Err(t!("settings-workspace-image-folder-no-workspace").to_owned());
                };
                let sample = root.join("Note.md");
                let folder = location.resolve(Some(root), doc.unwrap_or(&sample), input.trim());
                if !crate::app::editor::paste::image_folder_inside(root, &folder) {
                    return Err(t!("editor-image-folder-unsafe").to_owned());
                }
            }
            if let Some(draft) = &mut self.settings.image_draft {
                draft.value = Some(raw);
            } else {
                self.write_image_override(Some(raw))?;
            }
        } else {
            self.config.markdown_image_folder =
                (location != ImageLocation::Document).then_some(raw);
            self.save_config();
        }
        self.settings.error = None;
        Ok(())
    }

    pub(super) fn commit_image_field(
        &mut self,
        setting: Setting,
        value: Option<String>,
    ) -> Result<(), String> {
        if setting == Setting::ImageFolder {
            return self
                .save_image_location(self.image_location(), value.as_deref().unwrap_or_default());
        }
        if self.panels.project_markdown.image_name.is_some()
            && let Some(root) = self.workspace_config_root()
        {
            Config::save_project_image_name(root, value.as_deref()).map_err(|e| e.to_string())?;
            self.panels.project_markdown.image_name = value;
            self.store.config_rev += 1;
            self.settings.scroll_base = None;
        } else {
            self.config.markdown_image_name = value;
            self.save_config();
        }
        Ok(())
    }

    fn image_example_context(&self) -> (Option<&Path>, Option<&Path>) {
        if self.settings.standalone {
            (
                self.settings
                    .image_preview_root
                    .as_deref()
                    .or_else(|| self.workspace_config_root()),
                self.settings.project.1.as_deref(),
            )
        } else {
            (
                self.active_folder(),
                self.editor.active().and_then(|d| d.path.as_deref()),
            )
        }
    }

    /// Preview the primary name without querying the disk or reserving a collision suffix.
    pub(super) fn image_example(&self, setting: Setting) -> Option<String> {
        let (root, doc) = self.image_example_context();
        let sample;
        let example_root = Path::new(if cfg!(windows) { "C:/Notes" } else { "/Notes" });
        let root = root.or_else(|| doc.is_none().then_some(example_root));
        let doc = match doc {
            Some(path) => path,
            None => {
                sample = root.unwrap_or(example_root).join("notes/Note.md");
                &sample
            }
        };
        let location = self.image_location();
        let mut path = self.image_folder_input();
        let mut name = self.effective_image_name();
        match self.settings.editing.as_ref() {
            Some((Setting::ImageFolder, field)) => {
                path = field.text().trim();
                location.setting(path, self.editing_project_folder())?;
            }
            Some((Setting::ImageName, field)) => {
                let value = field.text().trim();
                name = if value.is_empty() && self.panels.project_markdown.image_name.is_some() {
                    self.config.markdown_image_name.as_deref()
                } else {
                    Some(value)
                };
            }
            _ => {}
        }
        let folder = location.resolve(root, doc, path);
        let folder = if location == ImageLocation::Custom {
            let normalized = plinth_preview::links::normalize_path(&folder)?;
            if self.editing_project_folder() && root.is_some_and(|r| !normalized.starts_with(r)) {
                return None;
            }
            normalized
        } else {
            folder
        };
        let file = folder.join(paste::image_name(
            doc,
            name,
            super::super::editor::paste::local_stamp,
        ));
        if setting == Setting::ImageLinkPreview {
            return Some(paste::preview_image_link(
                doc.parent(),
                root,
                &file,
                self.image_link_options(),
            ));
        }
        let relative = root.and_then(|root| file.strip_prefix(root).ok());
        Some(relative.unwrap_or(&file).to_string_lossy().into_owned())
    }
}

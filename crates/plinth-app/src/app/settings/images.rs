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

    pub(crate) fn image_location(&self) -> ImageLocation {
        self.settings
            .image_location_edit
            .unwrap_or_else(|| self.image_destination().0)
    }

    pub(crate) fn image_folder_input(&self) -> &str {
        self.image_destination().1
    }

    pub(in crate::app) fn choose_image_location(&mut self, location: ImageLocation) {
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
        let (previous, path) = self.image_destination();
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

    pub(super) fn set_image_workspace_override(&mut self, on: bool) {
        if self.workspace_config_root().is_none() || self.image_workspace_override() == on {
            return;
        }
        // Never copy a private absolute path from user settings into a shared workspace.
        let result = self.write_image_override(on.then(|| "assets".to_owned()));
        self.settings.error = result.err().map(|e| (Setting::ImageWorkspaceOverride, e));
        self.request_redraw();
    }

    fn save_image_location(&mut self, location: ImageLocation, input: &str) -> Result<(), String> {
        let project = self.image_workspace_override();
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
            self.write_image_override(Some(raw))?;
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
                location.setting(path, self.image_workspace_override())?;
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
            if self.image_workspace_override() && root.is_some_and(|r| !normalized.starts_with(r)) {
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

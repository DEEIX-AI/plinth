//! Native panels can finish after a page, note or workspace change.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, PartialEq, Eq)]
pub(in crate::app::settings) struct ImagePicker {
    id: u64,
    workspace: Option<PathBuf>,
    root: Option<PathBuf>,
    note: Option<PathBuf>,
    global: Option<String>,
    project: Option<String>,
    draft: Option<ImageFolderDraft>,
    location: ImageLocation,
    input: Option<String>,
}

impl App {
    fn image_picker_context(&self, id: u64) -> ImagePicker {
        let (root, note) = self.image_example_context();
        ImagePicker {
            id,
            workspace: self.workspace_config_root().map(Path::to_owned),
            root: root.map(Path::to_owned),
            note: note.map(Path::to_owned),
            global: self.config.markdown_image_folder.clone(),
            project: self.panels.project_image_folder.clone(),
            draft: self.settings.image_draft.clone(),
            location: self.image_location(),
            input: self
                .settings
                .editing
                .as_ref()
                .map(|(_, field)| field.text().to_owned()),
        }
    }

    pub(in crate::app) fn begin_image_picker(&mut self) -> Option<(u64, Option<PathBuf>)> {
        if self.detail_subpage_setting() != Some(Setting::ImageLocation)
            || !self.can_pick_image_folder()
        {
            return None;
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let picker = self.image_picker_context(id);
        // Do not probe a path supplied by a shared config to decide where to open the panel.
        let dir = picker.base().map(Path::to_owned);
        self.settings.image_picker = Some(Box::new(picker));
        Some((id, dir))
    }

    pub(in crate::app::settings) fn pick_image_folder(&mut self) {
        if let Some((id, dir)) = self.begin_image_picker() {
            self.pick_in_directory(
                crate::app::Pick::Desktop(crate::app::DesktopPick::ImageFolder(id)),
                dir,
            );
        }
    }

    pub(in crate::app) fn finish_image_picker(&mut self, id: u64, path: Option<PathBuf>) {
        let Some(picker) = self.settings.image_picker.take_if(|p| p.id == id) else {
            return;
        };
        let Some(path) = path else { return };
        if !self.settings.open
            || self.detail_subpage_setting() != Some(Setting::ImageLocation)
            || !self.can_pick_image_folder()
            || *picker != self.image_picker_context(id)
        {
            return;
        }
        if let Some(root) = &picker.workspace
            && !self.image_scope_matches(root, picker.project.as_deref())
        {
            self.image_scope_changed();
            return;
        }
        match picker
            .selection(&path, self.editing_project_folder())
            .and_then(|(location, input)| self.save_image_location(location, &input))
        {
            Ok(()) => {
                self.finish_setting_edit();
                self.settings.selected = if self.show_image_folder() {
                    Setting::ImageFolder
                } else {
                    self.image_location_row()
                };
                self.settings_scroll_setting_into_view(Setting::ImageSavePreview);
            }
            Err(message) => self.settings.error = Some((Setting::ImageFolder, message)),
        }
        self.settings_scroll_setting_into_view(Setting::ImageFolder);
        self.request_redraw();
    }
}

impl ImagePicker {
    fn base(&self) -> Option<&Path> {
        let dir = self.note.as_deref().and_then(Path::parent);
        match self.location {
            ImageLocation::WorkspaceFolder => self.root.as_deref(),
            ImageLocation::Custom => self.root.as_deref().or(dir),
            _ => dir,
        }
    }

    fn selection(&self, path: &Path, project: bool) -> Result<(ImageLocation, String), String> {
        use plinth_config::files::canonicalize;
        let invalid = || t!("settings-image-pick-invalid").to_owned();
        if !path.is_absolute()
            || plinth_backend::is_remote(path)
            || plinth_backend::is_workspace_metadata(path)
            || !plinth_backend::fs::is_dir(path)
        {
            return Err(invalid());
        }
        let selected = canonicalize(path).map_err(|_| invalid())?;
        if plinth_backend::is_workspace_metadata(&selected) {
            return Err(invalid());
        }
        let (location, relative) = if self.location == ImageLocation::Custom && !project {
            (ImageLocation::Custom, selected.as_path())
        } else {
            let root = canonicalize(self.base().ok_or_else(invalid)?).map_err(|_| invalid())?;
            let document = self.location == ImageLocation::DocumentFolder;
            let relative = selected.strip_prefix(&root).map_err(|_| {
                if document {
                    t!("settings-image-pick-document")
                } else {
                    t!("settings-image-pick-workspace")
                }
            })?;
            if relative.as_os_str().is_empty() {
                return Ok((
                    if document {
                        ImageLocation::Document
                    } else {
                        ImageLocation::Workspace
                    },
                    String::new(),
                ));
            }
            // A fixed folder selected in a shared workspace must stay portable.
            (
                if document {
                    ImageLocation::DocumentFolder
                } else {
                    ImageLocation::WorkspaceFolder
                },
                relative,
            )
        };
        let raw = relative.to_str().ok_or_else(invalid)?;
        // A literal folder must never turn into a template or a different trimmed path.
        if raw.contains("${filename}") || raw.trim() != raw {
            return Err(invalid());
        }
        let value = if cfg!(windows) && location != ImageLocation::Custom {
            raw.replace('\\', "/")
        } else {
            raw.to_owned()
        };
        Ok((location, value))
    }
}

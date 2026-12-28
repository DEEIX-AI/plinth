//! Keep the storage editor, the path example and actual image insertion on one resolver.
use super::*;
use plinth_editor::paste::{self, ImageLocation};

#[cfg(not(target_arch = "wasm32"))]
mod picker;
#[cfg(not(target_arch = "wasm32"))]
pub(super) use picker::ImagePicker;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImageFolderDraft {
    root: PathBuf,
    original: Option<String>,
    value: Option<String>,
}

// Convert a typed host path before saving a shared setting. Resolving the filename
// placeholder here would accidentally bind the workspace to one particular note.
fn shared_image_location(root: &Path, absolute: &Path) -> Option<String> {
    let relative = absolute.strip_prefix(root).ok()?.to_str()?;
    if relative.is_empty() {
        return ImageLocation::Workspace.setting("", true);
    }
    if relative.trim() != relative {
        return None;
    }
    let path = if cfg!(windows) {
        relative.replace('\\', "/")
    } else {
        relative.to_owned()
    };
    // An explicit workspace prefix keeps templates relative to the workspace.
    ImageLocation::WorkspaceFolder.setting(&path, false)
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
        !self.restoring_image_location() && self.image_location().has_path()
    }

    pub(super) fn cancel_image_picker(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.settings.image_picker = None;
        }
    }

    pub(super) fn can_pick_image_folder(&self) -> bool {
        if cfg!(target_arch = "wasm32") || !self.show_image_folder() {
            return false;
        }
        let (root, doc) = self.image_example_context();
        if root.into_iter().chain(doc).any(plinth_backend::is_remote) {
            return false;
        }
        match self.image_location() {
            ImageLocation::DocumentFolder => doc.and_then(Path::parent).is_some(),
            ImageLocation::WorkspaceFolder => root.is_some(),
            ImageLocation::Custom => !self.editing_project_folder() || root.is_some(),
            _ => false,
        }
    }

    pub(crate) fn image_folder_hint(&self) -> &'static str {
        if !cfg!(target_arch = "wasm32") && !self.can_pick_image_folder() {
            return t!("settings-image-pick-manual");
        }
        match self.image_location() {
            ImageLocation::Custom if self.editing_project_folder() => {
                t!("settings-image-custom-project-desc")
            }
            ImageLocation::Custom => t!("settings-image-custom-desc"),
            _ => t!("settings-image-folder-desc"),
        }
    }

    pub(super) fn open_image_subpage(&mut self, entry: Setting) {
        if self.settings_searching() {
            self.settings_show_page(SettingsPage::Images);
        }
        self.prepare_settings_subpage(entry);
        let selected = match entry {
            Setting::ImageLocation => Setting::ImageBase(self.image_location()),
            Setting::ImageUploads => {
                self.settings.host_expanded = false;
                Setting::upload_switch().unwrap_or(entry)
            }
            _ => Setting::ImageName,
        };
        self.enter_settings_subpage(
            ActiveSubpage::Images {
                entry,
                return_scroll: self.settings.scroll,
            },
            selected,
        );
    }

    pub(super) fn image_location_row(&self) -> Setting {
        if self.detail_subpage_setting() == Some(Setting::ImageLocation) {
            Setting::ImageBase(self.image_location())
        } else {
            Setting::ImageLocation
        }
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
        self.cancel_image_picker();
        if self.restoring_image_location() {
            return;
        }
        self.settings_leave_field();
        if !location.has_path() {
            if let Err(message) = self.save_image_location(location, "") {
                self.settings.error = Some((Setting::ImageLocation, message));
            }
            self.settings.selected = self.image_location_row();
            self.request_redraw();
            return;
        }
        // Only commit an editable location after the user finishes the field.
        let (previous, path) = self.displayed_destination();
        let initial = match (previous, location) {
            (ImageLocation::Custom, ImageLocation::Custom) => path,
            (_, ImageLocation::Custom) => "",
            (ImageLocation::Custom, _)
            | (ImageLocation::Document | ImageLocation::Workspace, _) => "assets",
            _ => path,
        }
        .to_owned();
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
        if let Some(raw) = &value {
            self.check_image_location(raw, true)?;
        }
        if let Err(error) = Config::save_project_image_folder(root, value.as_deref()) {
            // The settings may have been published before Git rule maintenance failed.
            self.refresh_project_markdown();
            if self.panels.project_image_folder == value {
                self.store.config_rev += 1;
                self.settings.snapshots.invalidate_scroll();
            }
            return Err(error.to_string());
        }
        self.panels.project_image_folder = value;
        // Wake the editor window immediately, even when workspace file watching is delayed.
        self.store.config_rev += 1;
        self.settings.snapshots.invalidate_scroll();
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
        self.cancel_image_picker();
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
        self.settings.selected = if self.settings.image_draft.is_some() {
            Setting::ImageScope
        } else {
            self.image_location_row()
        };
        self.settings.error = None;
        self.settings.snapshots.invalidate_scroll();
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    fn image_scope_matches(&self, root: &Path, original: Option<&str>) -> bool {
        self.workspace_config_root() == Some(root)
            && Config::load_project_readonly(root)
                .and_then(|(config, _)| config.markdown_image_folder)
                .filter(|path| !path.trim().is_empty())
                .as_deref()
                == original
    }

    fn image_scope_changed(&mut self) {
        self.settings_cancel_field();
        self.settings.image_draft = None;
        self.refresh_project_markdown();
        self.settings.selected = self.image_location_row();
        self.settings.error = Some((
            Setting::ImageLocation,
            t!("settings-image-scope-changed").to_owned(),
        ));
        self.settings_scroll_setting_into_view(Setting::ImageSavePreview);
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
        if !self.image_scope_matches(&draft.root, draft.original.as_deref()) {
            self.image_scope_changed();
        } else {
            let value = draft.value.clone();
            match self.write_image_override(value) {
                Ok(()) => {
                    self.settings.image_draft = None;
                    self.settings.selected = self.image_location_row();
                    self.settings.error = None;
                }
                Err(message) => {
                    self.settings.error = Some((Setting::ImageWorkspaceOverride, message))
                }
            }
        }
        self.settings.snapshots.invalidate_scroll();
        self.request_redraw();
    }

    pub(super) fn check_image_location(&self, raw: &str, project: bool) -> Result<(), String> {
        let (root, doc) = self.image_example_context();
        let (location, path) = ImageLocation::parse(project.then_some(raw), Some(raw));
        // Without a base, only absolute locations can be checked before insertion.
        if root.is_none() && doc.is_none() && !Path::new(path).is_absolute() {
            return Ok(());
        }
        let sample = root.unwrap_or(Path::new("")).join("Note.md");
        let folder = location.resolve(root, doc.unwrap_or(&sample), path);
        let boundary = if project { root } else { None };
        if !paste::image_folder_allowed(boundary, &folder) {
            return Err(t!("editor-image-folder-unsafe").to_owned());
        }
        Ok(())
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
            let raw = if location == ImageLocation::Custom && Path::new(&raw).is_absolute() {
                let root = self
                    .image_example_context()
                    .0
                    .ok_or_else(|| t!("settings-workspace-image-folder-no-workspace").to_owned())?;
                shared_image_location(root, Path::new(&raw))
                    .ok_or_else(|| t!("editor-image-folder-unsafe").to_owned())?
            } else {
                raw
            };
            if self.settings.image_draft.is_some() {
                self.check_image_location(&raw, true)?;
            }
            if let Some(draft) = &mut self.settings.image_draft {
                draft.value = Some(raw);
            } else {
                self.write_image_override(Some(raw))?;
            }
        } else {
            self.check_image_location(&raw, false)?;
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
            self.settings.snapshots.invalidate_scroll();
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
        if plinth_backend::is_workspace_metadata(&folder) {
            return None;
        }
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

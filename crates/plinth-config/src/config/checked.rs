//! Compare only the fields in a reset or undo. Refuse to replace an invalid
//! value even when parsing it would produce the expected default.
use super::*;
use std::io::{self, ErrorKind};

fn conflict() -> io::Error {
    ErrorKind::WouldBlock.into()
}

impl Config {
    pub(super) fn check_patch(
        &self,
        base: &Self,
        root: &BTreeMap<String, Json>,
        project: bool,
    ) -> io::Result<()> {
        for (section, fields) in Self::SECTIONS
            .iter()
            .map(|&(name, fields)| (Some(name), fields))
            .chain([(None, Self::TOP_LEVEL)])
        {
            for field in fields {
                let expected = (field.write)(base);
                // Legacy keys still change the meaning of a modern field even
                // when that particular key was absent from the original patch.
                let paired = match (section, field.key) {
                    (Some("markdown"), "customFontSize" | "fontSize") => {
                        self.markdown_custom_font_size != base.markdown_custom_font_size
                            || self.markdown_font_size != base.markdown_font_size
                    }
                    (Some("markdown"), "textWidth" | "contentWidth") => {
                        self.markdown_text_width != base.markdown_text_width
                            || self.markdown_content_width != base.markdown_content_width
                    }
                    (Some("ui"), "fileIconTheme" | "fileIcons") => {
                        self.ui_file_icons != base.ui_file_icons
                            || self.ui_file_icon_theme != base.ui_file_icon_theme
                    }
                    (Some("network"), "proxy" | "systemProxy") => {
                        self.system_proxy != base.system_proxy
                            || self.network_proxy != base.network_proxy
                    }
                    (Some("editor"), "restoreFolder" | "startupBehavior") => {
                        self.restore_folder != base.restore_folder
                            || self.startup_behavior != base.startup_behavior
                    }
                    (Some("editor"), "statusBar") | (Some("statusBar"), "mode") => {
                        self.status_bar != base.status_bar
                            || self.status_bar_mode != base.status_bar_mode
                    }
                    _ => false,
                };
                if !paired && expected == (field.write)(self) {
                    continue;
                }
                if project
                    && (section != Some("markdown")
                        || field.key == "localizeRemoteImages"
                        || Self::find(Self::PROJECT_MARKDOWN, field.key).is_none())
                {
                    return Err(ErrorKind::PermissionDenied.into());
                }
                let map = match section.and_then(|name| root.get(name)) {
                    Some(value) => Some(value.as_object().ok_or_else(conflict)?),
                    None if section.is_none() => Some(root),
                    None => None,
                };
                if map.and_then(|m| m.get(field.key)) != expected.as_ref() {
                    return Err(conflict());
                }
            }
        }
        Ok(())
    }

    /// Apply a preference change to a locked workspace, restricted to the project schema.
    ///
    /// # Errors
    /// Refuses unsupported fields, stale values, invalid metadata or failed backups.
    pub fn save_project_checked(&self, root: &Path, base: &Self) -> io::Result<()> {
        if self.markdown_image_folder.as_deref().is_some_and(|folder| {
            folder
                .trim()
                .split('\\')
                .any(|part| plinth_backend::is_workspace_metadata(Path::new(part)))
        }) {
            return Err(ErrorKind::InvalidInput.into());
        }
        let layout = crate::WorkspaceLayout::new(root);
        layout.update_config(|old| {
            let (Json::Object(map), comments) = std::str::from_utf8(old)
                .ok()
                .and_then(Json::parse_jsonc)
                .ok_or(ErrorKind::InvalidData)?
            else {
                return Err(ErrorKind::InvalidData.into());
            };
            self.check_patch(base, &map, true)?;
            let text = self.render(Some((&map, base)));
            if text.len() > crate::workspace::CONFIG_LIMIT {
                return Err(ErrorKind::FileTooLarge.into());
            }
            if comments {
                let history = crate::files::local_history_dir().ok_or(ErrorKind::NotFound)?;
                Self::backup_project_comments(&layout, &history, old)?;
            }
            Ok(Some(text))
        })
    }
}

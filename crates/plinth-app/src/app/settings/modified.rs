//! Scope-aware settings search. Cache the searchable catalog, never the user's values.
mod fields;
mod theme;
use super::*;
use crate::layout::settings::{Modules, Section, search_sections};
use fields::{patch, preference};
use std::{cell::RefCell, path::PathBuf};

#[derive(Debug, Default)]
pub(crate) struct Modified {
    pub active: bool,
    pub page: Option<SettingsPage>,
    preview: Option<Change>,
    undo: Option<Change>,
    catalog: RefCell<Option<Catalog>>,
}
#[derive(Debug)]
struct Catalog {
    modules: Modules,
    locale: u64,
    query: String,
    sections: Vec<(SettingsPage, Section)>,
}
#[derive(Debug, Clone)]
struct Change {
    items: Vec<Setting>,
    root: Option<PathBuf>,
    before: Box<Config>,
    theme_key: Option<theme::ThemeKey>,
}

impl Modified {
    pub(crate) fn previewing(&self) -> bool {
        self.preview.is_some()
    }
    pub(crate) fn undo_label(&self) -> Option<String> {
        let change = self.undo.as_ref()?;
        Some(if let [s] = change.items.as_slice() {
            s.label().to_owned()
        } else {
            change.items.len().to_string()
        })
    }
}

impl App {
    pub(super) fn project_preferences_for_layout(&self) -> Vec<Setting> {
        [
            Setting::ImageLocation,
            Setting::ImageName,
            Setting::ImageInsertAction,
            Setting::ImageRelativePath,
            Setting::ImageEscapeUrl,
            Setting::MarkdownDropFileAction,
        ]
        .into_iter()
        .filter(|&s| self.modified_scopes(s) == (true, true))
        .collect()
    }
    fn project_preferences(&self) -> Config {
        let p = &self.panels.project_markdown;
        Config {
            markdown_image_folder: self.panels.project_image_folder.clone(),
            markdown_image_name: p.image_name.clone(),
            markdown_image_insert_action: p.image_insert_action,
            markdown_image_path_style: p.image_path_style,
            markdown_escape_image_url: p.escape_image_url,
            markdown_drop_file_action: p.drop_file_action,
            ..Default::default()
        }
    }

    pub(crate) fn modified_scopes(&self, s: Setting) -> (bool, bool) {
        let global = preference(s, &self.config, None)
            || self
                .modified_theme_key(s)
                .is_some_and(|key| key.get(&self.config).is_some());
        // Scope detection runs during layout and paint. Read the in-memory
        // overrides directly, without copying paths or consulting the disk.
        let project = &self.panels.project_markdown;
        let workspace = match s {
            Setting::ImageLocation => self.panels.project_image_folder.is_some(),
            Setting::ImageName => project.image_name.is_some(),
            Setting::ImageInsertAction => project.image_insert_action.is_some(),
            Setting::ImageRelativePath => project.image_path_style.is_some(),
            Setting::ImageEscapeUrl => project.escape_image_url.is_some(),
            Setting::MarkdownDropFileAction => project.drop_file_action.is_some(),
            // Do not remove a workspace veto on downloading remote images.
            _ => false,
        } && self.workspace_config_root().is_some();
        (global, workspace)
    }

    pub(super) fn modified_sections(&self) -> Vec<(SettingsPage, Section)> {
        let state = &self.settings.modified;
        let query = self.settings.search.text();
        let mut modules = self.settings_modules();
        // Keep an explicit transparency visible when the parent is disabled.
        modules.sidebar_vibrancy |= self.config.ui_sidebar_transparency.is_some();
        let locale = plinth_i18n::locale_rev();
        let mut cache = state.catalog.borrow_mut();
        if cache
            .as_ref()
            .is_none_or(|c| c.modules != modules || c.locale != locale || c.query != query)
        {
            *cache = Some(Catalog {
                modules,
                locale,
                query: query.to_owned(),
                sections: search_sections(query, modules),
            });
        }
        let mut seen = std::collections::HashSet::new();
        cache
            .as_ref()
            .unwrap()
            .sections
            .iter()
            .filter_map(|(page, section)| {
                if state.page.is_some_and(|p| p != *page) {
                    return None;
                }
                let items: Vec<_> = section
                    .items
                    .iter()
                    .copied()
                    .filter(|&s| {
                        seen.insert(s)
                            && state.preview.as_ref().map_or_else(
                                || self.modified_scopes(s) != (false, false),
                                |change| change.items.contains(&s),
                            )
                    })
                    .collect();
                (!items.is_empty()).then_some((
                    *page,
                    Section {
                        items,
                        title: section.title,
                        beta: section.beta,
                    },
                ))
            })
            .collect()
    }

    pub(in crate::app) fn toggle_modified(&mut self) {
        self.focus_settings_search();
        if self.settings.modified.active && !self.settings.search.text().is_empty() {
            self.settings.search.set_text("");
        }
        let state = &mut self.settings.modified;
        state.active = !state.active;
        state.page = None;
        state.preview = None;
        self.settings_search_changed();
    }

    pub(in crate::app) fn modified_page(&mut self, page: Option<SettingsPage>) {
        if self.settings.modified.previewing() {
            return;
        }
        self.settings.modified.page = page;
        self.settings_search_changed();
        self.settings_enter_results();
    }

    pub(in crate::app) fn reset_one(&mut self, s: Setting, workspace: bool) {
        if s == Setting::KeySearch {
            self.settings_open_result(s);
            return;
        }
        let (user, project) = self.modified_scopes(s);
        if !(if workspace { project } else { user }) || self.settings.modified.previewing() {
            return;
        }
        let root = if workspace {
            self.workspace_config_root().map(Path::to_owned)
        } else {
            None
        };
        let theme_key = self.modified_theme_key(s);
        let mut before = if workspace {
            patch(&self.project_preferences(), &[s])
        } else {
            patch(&self.config, &[s])
        };
        if let Some(key) = &theme_key {
            key.copy(&self.config, &mut before);
        }
        self.apply_reset(
            Change {
                theme_key,
                items: vec![s],
                root,
                before: Box::new(before),
            },
            false,
        );
    }

    pub(in crate::app) fn preview_reset(&mut self, member: Setting) {
        if self.settings_searching() {
            return;
        }
        self.settings_leave_field();
        let Some((_, section)) = search_sections("", self.settings_modules())
            .into_iter()
            .find(|(_, group)| group.items.contains(&member))
        else {
            return;
        };
        let items: Vec<_> = section
            .items
            .into_iter()
            .filter(|&s| preference(s, &self.config, None))
            .collect();
        if items.is_empty() {
            return;
        }
        self.settings.modified.preview = Some(Change {
            before: Box::new(patch(&self.config, &items)),
            items,
            root: None,
            theme_key: None,
        });
        self.settings.modified.active = true;
        self.settings_search_changed();
        self.settings_enter_results();
    }
    pub(in crate::app) fn confirm_reset(&mut self) {
        if let Some(change) = self.settings.modified.preview.clone() {
            let visible: Vec<_> = self
                .modified_sections()
                .into_iter()
                .flat_map(|(_, s)| s.items)
                .collect();
            if visible != change.items {
                self.notify(NoticeKind::Warning, t!("settings-reset-conflict"));
                return;
            }
            self.apply_reset(change, false);
        }
    }
    pub(in crate::app) fn undo_reset(&mut self) {
        if let Some(change) = self.settings.modified.undo.clone() {
            self.apply_reset(change, true);
        }
    }

    fn apply_reset(&mut self, change: Change, undo: bool) {
        let rows = self.settings_layout().rows;
        let index = rows
            .iter()
            .position(|r| r.setting == change.items[0])
            .unwrap_or_default();
        if let Err(error) = self.write_reset(&change, undo) {
            self.notify(NoticeKind::Error, error);
            return;
        }
        if self.settings.modified.previewing() {
            self.toggle_modified();
        }
        self.settings.modified.undo = (!undo).then_some(change);
        self.settings.snapshots.invalidate_scroll();
        self.store.config_rev += 1;
        let layout = self.settings_layout();
        self.settings.scroll = self.settings.scroll.min(layout.max_scroll());
        if self.settings.modified.active {
            self.focus = Focus::Settings;
            self.settings.keyboard = true;
            if let Some(row) = layout.rows.get(index).or_else(|| layout.rows.last()) {
                self.settings.selected = row.setting;
                self.settings_scroll_into_view();
            }
        }
        self.request_redraw();
    }

    fn write_reset(&mut self, change: &Change, undo: bool) -> Result<(), String> {
        let empty = Config::default();
        let (base, next) = if undo {
            (&empty, change.before.as_ref())
        } else {
            (change.before.as_ref(), &empty)
        };
        let conflict = || t!("settings-reset-conflict").to_owned();
        let failure = |e: std::io::Error| {
            if e.kind() == std::io::ErrorKind::WouldBlock {
                conflict()
            } else {
                t!("settings-config-write-failed", error = e.to_string())
            }
        };
        if let Some(root) = change.root.as_deref() {
            if self.workspace_config_root() != Some(root)
                || patch(&self.project_preferences(), &change.items) != *base
            {
                return Err(conflict());
            }
            if let Some(raw) = next.markdown_image_folder.as_deref() {
                self.check_image_location(raw, true)?;
            }
            let result = next.save_project_checked(root, base);
            self.refresh_project_markdown();
            result.map_err(failure)?;
        } else {
            let mut current = patch(&self.config, &change.items);
            if let Some(key) = &change.theme_key {
                key.copy(&self.config, &mut current);
            }
            if current != *base {
                return Err(conflict());
            }
            // Work from the latest complete map for theme options. Scalar preferences
            // use a sparse patch, so unrelated on-disk changes survive either way.
            let mut config = if change.theme_key.is_some() {
                self.store
                    .config_path
                    .as_ref()
                    .map_or_else(|| self.config.clone(), |path| Config::load_from(path).0)
            } else {
                self.config.clone()
            };
            if let Some(key) = &change.theme_key
                && key.get(&config) != key.get(base)
            {
                return Err(conflict());
            }
            let original = config.clone();
            for &s in &change.items {
                preference(s, next, Some(&mut config));
            }
            if let Some(key) = &change.theme_key {
                key.copy(next, &mut config);
            }
            if let Some(path) = &self.store.config_path {
                if self.config != self.store.saved_config {
                    return Err(conflict());
                }
                let saved = config.save_checked(path, &original).map_err(failure)?;
                if let Some(backup) = saved.backup {
                    self.notify(
                        NoticeKind::Warning,
                        t!(
                            "settings-config-comments-backed-up",
                            path = backup.path.display().to_string()
                        ),
                    );
                }
                self.store.saved_config = saved.config.clone();
                self.adopt_config(saved.config);
            } else {
                self.adopt_config(config);
            }
            if change.items.contains(&Setting::TabWidth) && self.config.tab_width.is_none() {
                self.editor.tab_width = plinth_editor::Editor::default().tab_width;
            }
            if change.items.contains(&Setting::StatusBarMode) {
                self.status.last_visible_mode = None;
                self.relayout();
            }
            self.settings.switch_slide = None;
        }
        Ok(())
    }
}

impl App {
    pub(crate) fn reset_rect(
        &self,
        row: &crate::layout::SettingRow,
        workspace: bool,
    ) -> Option<plinth_render::Rect> {
        if self.settings.modified.previewing() || row.setting == Setting::KeySearch {
            return None;
        }
        let (user, project) = self.modified_scopes(row.setting);
        if !(if workspace { project } else { user }) {
            return None;
        }
        let r = row.row;
        if !self.settings.modified.active {
            if user && project && !workspace {
                return None;
            }
            return Some(plinth_render::Rect::new(
                r.right() - 16.,
                r.y + r.h / 2. - 11.,
                22.,
                22.,
            ));
        }
        let y = r.y + 31. + if workspace && user { 26. } else { 0. };
        Some(plinth_render::Rect::new(r.right() - 82., y, 74., 26.))
    }

    pub(crate) fn modified_value(&self, s: Setting) -> String {
        if s == Setting::KeySearch {
            return self.config.shortcuts.len().to_string();
        }
        match s {
            Setting::ImageName => {
                return self.effective_image_name().unwrap_or_default().to_owned();
            }
            Setting::FilesExclude => return self.config.files_exclude.join(", "),
            Setting::FilesCustomFormats => return self.config.files_custom_formats.join(", "),
            Setting::TemplatesFolder => {
                return self.config.templates_folder.clone().unwrap_or_default();
            }
            Setting::TemplateDateFormat => {
                return self.config.template_date_format.clone().unwrap_or_default();
            }
            Setting::TemplateTimeFormat => {
                return self.config.template_time_format.clone().unwrap_or_default();
            }
            Setting::SpellCheckDictionary => {
                return self
                    .config
                    .markdown_spell_check_dictionary
                    .as_ref()
                    .map_or(0, Vec::len)
                    .to_string();
            }
            Setting::QuickFont(_) => return self.font_value(s).clone().unwrap_or_default(),
            _ => {}
        }
        match s.control() {
            SettingControl::Switch => if self.switch_on(s) {
                t!("settings-modified-on")
            } else {
                t!("settings-modified-off")
            }
            .to_owned(),
            SettingControl::Slider => self.slider_label(s),
            SettingControl::Stepper => self.setting_value(s).0,
            SettingControl::Segmented => s
                .segmented_labels()
                .and_then(|labels| labels.get(self.segmented_index(s)))
                .map_or_else(String::new, |f| f().to_owned()),
            SettingControl::Font => self.font_value(s).clone().unwrap_or_default(),
            _ if matches!(s, Setting::NetworkProxy | Setting::TerminalShell) => String::new(),
            _ => self.settings_popup_label(s).into_owned(),
        }
    }
    pub(crate) fn reset_source(&self, s: Setting, workspace: bool) -> String {
        if workspace {
            return match s {
                Setting::ImageLocation => t!(
                    "settings-modified-project-folder",
                    folder = self
                        .panels
                        .project_image_folder
                        .as_deref()
                        .unwrap_or_default()
                ),
                _ => t!("settings-modified-project").to_owned(),
            };
        }
        if self.modified_scopes(s).1 {
            return t!("settings-modified-shadow").to_owned();
        }
        if self.setting_dimmed(s) {
            return if matches!(s, Setting::Motion(_)) {
                t!("settings-modified-motion-paused")
            } else if self.markdown_strict_mode_on()
                && matches!(
                    s,
                    Setting::MarkdownExtHighlight
                        | Setting::MarkdownExtSuperSub
                        | Setting::MarkdownExtWikiLinks
                        | Setting::MarkdownExtComments
                        | Setting::MarkdownExtEmoji
                        | Setting::MarkdownExtToc
                )
            {
                t!("settings-modified-strict")
            } else {
                t!("settings-modified-paused")
            }
            .to_owned();
        }
        match s {
            Setting::MarkdownFontSize => t!(
                "settings-modified-size",
                size = format!("{:.0}", self.theme_body_size())
            ),
            Setting::UiAnimations => t!("settings-modified-system").to_owned(),
            Setting::ImageLocation => t!(
                "settings-modified-folder",
                folder = self
                    .config
                    .markdown_image_folder
                    .as_deref()
                    .unwrap_or_default()
            ),
            Setting::KeySearch => t!("settings-modified-keys").to_owned(),
            Setting::LineHeight
            | Setting::LetterSpacing
            | Setting::ParagraphSpacing
            | Setting::ContentWidth
            | Setting::QuickFont(_) => t!("settings-modified-theme").to_owned(),
            _ => t!("settings-modified-user").to_owned(),
        }
    }
}

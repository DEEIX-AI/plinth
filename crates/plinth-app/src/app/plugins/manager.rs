//! Manage local resource packages. Only the confirmation handler can publish a staged package.
use super::*;
use crate::{
    app::{Pick, dialog::FormKind},
    field::TextField,
    layout::{DialogPart, PluginAction},
};
use plinth_config::plugin::authoring::MANIFEST_FILE;
use plinth_plugin::Change;
use std::cell::RefCell;

type Prepared = Result<(Box<Change>, String), String>;

impl App {
    pub(in crate::app) fn manage_plugin(&mut self, action: PluginAction) {
        if !self.extensions_enabled() || self.plugin_runs.transferring {
            return;
        }
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        let entry = |i: usize| self.extensions.entries.get(i).filter(|e| e.managed);
        match action {
            PluginAction::Readme(index) => self.show_readme(index),
            PluginAction::Details => {
                self.fade_segment(
                    crate::app::animation::SegmentGroup::Details,
                    usize::from(self.plugin_runs.browser.showing_readme),
                    0,
                );
                self.plugin_runs.browser.showing_readme = false;
                self.settings.extension_detail_scroll = 0.;
                self.catalog_layout_changed();
            }
            PluginAction::Browse(view) => self.browse_extensions(view),
            PluginAction::FilterInstalled(view) => self.filter_installed_extensions(view),
            PluginAction::Categories | PluginAction::PageMenu | PluginAction::ItemMenu(_) => {}
            PluginAction::SelectLocal(i)
            | PluginAction::SelectRelease(i)
            | PluginAction::SelectBackup(i) => {
                let id = match action {
                    PluginAction::SelectLocal(_) => {
                        self.extensions.entries.get(i).map(|e| e.id.clone())
                    }
                    PluginAction::SelectBackup(_) => {
                        self.extensions.backups.get(i).map(|e| e.id.clone())
                    }
                    _ => self.catalog_releases().get(i).map(|e| e.id.clone()),
                };
                if id.is_some() && id != self.plugin_runs.browser.selected {
                    self.plugin_runs.browser.showing_readme = false;
                    self.plugin_runs.browser.selected = id;
                    self.settings.extension_detail_scroll = 0.;
                    self.catalog_layout_changed();
                }
            }
            PluginAction::Refresh => self.refresh_catalog(),
            PluginAction::Preview(index) => {
                let preview = {
                    let releases = self.catalog_releases();
                    releases.get(index).map(|release| {
                        let installed = self
                            .extensions
                            .entries
                            .iter()
                            .find(|e| e.id == release.id)
                            .map(|e| e.version.clone());
                        crate::app::dialog::ExtensionPreview::new(release, installed)
                    })
                };
                if let Some(preview) = preview {
                    self.show_form_dialog(
                        FormKind::Desktop(crate::app::dialog::DesktopForm::Extension(Box::new(
                            preview,
                        ))),
                        TextField::default(),
                        DialogPart::Close,
                    );
                }
            }
            PluginAction::Search => self.focus = crate::app::Focus::ExtensionSearch,
            PluginAction::ClearSearch => {
                self.settings.extension_query.set_text("");
                self.settings.extension_detail_scroll = 0.;
                self.settings.scroll = 0.;
                self.focus = crate::app::Focus::ExtensionSearch;
                self.reset_blink();
                self.request_redraw();
            }
            PluginAction::EditManifest(i) => {
                let Some(e) = self.extensions.entries.get(i) else {
                    return;
                };
                match plinth_ext::validate::resolve_safe_file(&e.dir, MANIFEST_FILE) {
                    Ok(path) => self.open_file_from_settings(path),
                    Err(err) => self.package_error(&err),
                }
            }
            PluginAction::EditResource(i) => {
                let Some(e) = self.extensions.entries.get(i) else {
                    return;
                };
                let Some(rel) = e.primary_resource.as_deref() else {
                    return;
                };
                match plinth_ext::validate::resolve_safe_file(&e.dir, rel) {
                    Ok(path) => self.open_file_from_settings(path),
                    Err(err) => self.package_error(&err),
                }
            }
            PluginAction::ApplyTheme(i) => {
                let Some(tid) = self
                    .extensions
                    .entries
                    .get(i)
                    .and_then(|e| e.contributed_themes.first())
                    .cloned()
                else {
                    return;
                };
                let Some(theme) = self.theme.registry.find_custom(&tid).cloned() else {
                    return;
                };
                self.clear_theme_preview();
                let has_light = theme.light.is_some();
                let has_dark = theme.dark.is_some();
                if has_light {
                    self.config.light_theme = Some(tid.clone());
                }
                if has_dark {
                    self.config.dark_theme = Some(tid);
                }
                let next_choice = match (has_light, has_dark, self.theme.choice) {
                    (false, true, plinth_config::ThemeChoice::Light) => {
                        plinth_config::ThemeChoice::Dark
                    }
                    (true, false, plinth_config::ThemeChoice::Dark) => {
                        plinth_config::ThemeChoice::Light
                    }
                    (_, _, c) => c,
                };
                self.apply_theme(next_choice);
                self.save_config();
                self.settings.snapshots.invalidate_motion();
                self.flash_done(t!("plugin-theme-applied", name = theme.meta.name.as_str()));
                self.request_redraw();
            }
            PluginAction::ApplyIcons(i) => {
                let Some(key) = self
                    .extensions
                    .entries
                    .get(i)
                    .and_then(|e| e.contributed_icons.first())
                    .cloned()
                else {
                    return;
                };
                let Some(label) = self
                    .extensions
                    .icon_packs
                    .iter()
                    .find(|p| p.key == key)
                    .map(|p| p.label.clone())
                else {
                    return;
                };
                self.set_icon_theme(plinth_config::FileIcons::Plinth, Some(key));
                self.settings.snapshots.invalidate_all();
                self.relayout();
                self.save_config();
                self.flash_done(t!("plugin-icons-applied", name = label));
                self.request_redraw();
            }
            PluginAction::Reveal(i) => {
                if let Some(e) = self.extensions.entries.get(i)
                    && let Err(err) = crate::system::reveal_in_file_manager(&e.dir)
                {
                    self.package_error(&err.to_string());
                }
            }
            PluginAction::Download(i) => self.download_extension(i),
            PluginAction::Install => self.choose_plugin_source(None),
            PluginAction::Update(i) => {
                if let Some(e) = entry(i) {
                    self.choose_plugin_source(Some(e.id.clone()))
                }
            }
            PluginAction::Remove(i) => {
                let Some(e) = entry(i) else { return };
                let id = e.id.clone();
                let source = literal(&e.dir.to_string_lossy());
                self.prepare_plugin(move || Ok((Box::new(Change::removal(&root, &id)?), source)));
            }
            PluginAction::Restore(i) => {
                let Some(backup) = self.extensions.backups.get(i).cloned() else {
                    return;
                };
                let replace = self
                    .extensions
                    .entries
                    .iter()
                    .any(|e| e.managed && e.id == backup.id);
                let source = plinth_i18n::trusted!("plugin-backup-source").to_owned();
                self.prepare_plugin(move || {
                    let change = Change::stage(&root, &backup.path, replace.then_some(&backup.id))?;
                    if change.preview().id != backup.id {
                        return Err("backup ID mismatch".into());
                    }
                    Ok((Box::new(change), source))
                });
            }
        }
    }

    fn choose_plugin_source(&mut self, target: Option<String>) {
        let title = match &target {
            None => plinth_i18n::trusted!("plugin-install-title").to_owned(),
            Some(id) => plinth_i18n::trusted!("plugin-update-title", id = id.as_str()),
        };
        let buttons = vec![
            AlertButton::new(plinth_i18n::trusted!("plugin-source-zip")),
            AlertButton::new(plinth_i18n::trusted!("plugin-source-folder")),
            AlertButton::cancel(plinth_i18n::trusted!("common-cancel")),
        ];
        self.show_alert(
            &title,
            plinth_i18n::trusted!("plugin-source-help"),
            buttons,
            None,
            move |i, _| (i < 2).then(|| super::PluginEvent::Source(target.clone(), i).into()),
        );
    }

    pub(in crate::app) fn create_extension_project(
        &mut self,
        kind: plinth_plugin::Starter,
        path: &std::path::Path,
    ) {
        let id = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        match kind.create(path, id) {
            Ok(()) => self.open_file_from_settings(path.join(MANIFEST_FILE)),
            Err(err) if err.kind() == std::io::ErrorKind::InvalidInput => {
                self.package_error(t!("plugin-create-id"))
            }
            Err(err) => self.package_error(&err.to_string()),
        }
    }

    pub(in crate::app) fn plugin_source(&mut self, target: Option<String>, index: usize) {
        if !self.extensions_enabled() || self.plugin_runs.transferring {
            return;
        }
        if matches!(index, 0 | 1) {
            self.pick(Pick::Desktop(crate::app::DesktopPick::PluginPackage {
                target,
                folder: index == 1,
            }));
        }
    }

    pub(in crate::app) fn prepare_local_plugin(&mut self, target: Option<String>, path: PathBuf) {
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        if plinth_backend::is_remote(&path) {
            return;
        }
        self.prepare_plugin(move || {
            let change = Change::stage(&root, &path, target.as_deref())?;
            Ok((Box::new(change), literal(&path.to_string_lossy())))
        });
    }

    pub(super) fn prepare_plugin(&mut self, work: impl FnOnce() -> Prepared + Send + 'static) {
        self.plugin_worker(move || super::PluginEvent::Prepared(work()).into());
    }

    pub(super) fn plugin_worker(&mut self, job: impl FnOnce() -> UserEvent + Send + 'static) {
        if !self.extensions_enabled() || self.plugin_runs.transferring {
            return;
        }
        let Some(proxy) = self.link.proxy.clone() else {
            #[cfg(test)]
            if let Some(sender) = self.plugin_runs.defer_completion.take() {
                self.plugin_runs.transferring = true;
                sender.send(job()).unwrap();
            } else {
                self.handle_event(job());
            }
            return;
        };
        match std::thread::Builder::new()
            .name("plugin-packages".into())
            .spawn(move || {
                let _ = proxy.send_event(job());
            }) {
            Ok(_) => {
                self.plugin_runs.transferring = true;
                self.flash(t!("plugin-processing"));
                self.request_redraw();
            }
            Err(e) => self.package_error(&e.to_string()),
        }
    }

    pub(crate) fn plugin_transfer_active(&self) -> bool {
        self.plugin_runs.transferring
    }

    pub(super) fn package_error(&mut self, reason: &str) {
        let detail = reason.chars().take(1024).collect::<String>();
        self.show_alert(
            t!("plugin-change-error"),
            &detail,
            vec![AlertButton::cancel(t!("common-close"))],
            None,
            |_, _| None,
        );
    }

    pub(in crate::app) fn review_plugin_change(&mut self, result: Prepared) {
        self.plugin_runs.transferring = false;
        self.request_redraw();
        if !self.extensions_enabled() {
            return;
        }
        let (change, source) = match result {
            Ok(value) => value,
            Err(e) => {
                self.package_error(&e);
                return;
            }
        };
        let p = change.preview();
        let (title, button) = match (&p.from, &p.to) {
            (Some(_), None) => (
                plinth_i18n::trusted!("plugin-confirm-removal"),
                AlertButton::destructive(plinth_i18n::trusted!("plugin-remove")),
            ),
            (Some(_), Some(_)) => (
                plinth_i18n::trusted!("plugin-confirm-update"),
                AlertButton::new(plinth_i18n::trusted!("plugin-update")),
            ),
            _ => (
                plinth_i18n::trusted!("plugin-confirm-install"),
                AlertButton::new(plinth_i18n::trusted!("plugin-install")),
            ),
        };
        let version = match (&p.from, &p.to) {
            (Some(from), Some(to)) => format!("{from} → {to}"),
            (Some(v), _) | (_, Some(v)) => v.clone(),
            _ => String::new(),
        };
        let name = if p.to.is_none() {
            self.extensions
                .entries
                .iter()
                .find(|e| e.id == p.id)
                .map_or(&p.name, |e| &e.name)
        } else {
            &p.name
        };
        let mut detail = format!(
            "{} · {}\n{}\n{}",
            literal(name),
            p.id,
            literal(&version),
            source
        );
        if p.to.is_none() {
            detail.push_str(&format!(
                "\n\n{}",
                plinth_i18n::trusted!("plugin-removal-hint")
            ));
        } else {
            detail.push_str(&format!(
                "\n\n{}",
                plinth_i18n::trusted!("plugin-resource-hint")
            ));
            if p.from.is_some() {
                detail.push_str(&format!(
                    "\n{}",
                    plinth_i18n::trusted!("plugin-disabled-stay-hint")
                ));
            }
            if !p.templates.is_empty() {
                let count = p.templates.len();
                let mut labels = p
                    .templates
                    .iter()
                    .take(2)
                    .map(|title| literal(title))
                    .collect::<Vec<_>>()
                    .join(" · ");
                if count > 2 {
                    labels.push_str(" …");
                }
                detail.push_str(&format!(
                    "\n{}\n{labels}",
                    plinth_i18n::trusted!("plugin-template-review", count = count)
                ));
            }
            if let Some(title) = p.panels.first() {
                let title = literal(title);
                detail.push_str(&format!(
                    "\n{}",
                    plinth_i18n::trusted!("plugin-panel-review", title = title.as_str())
                ));
            }
            if p.from.is_some() {
                detail.push_str(&format!(
                    "\n{}",
                    plinth_i18n::trusted!("plugin-backup-hint")
                ));
            }
        }
        let pending = RefCell::new(Some(change));
        self.show_alert(
            title,
            &detail,
            vec![
                button,
                AlertButton::cancel(plinth_i18n::trusted!("common-cancel")),
            ],
            None,
            move |i, _| {
                if i == 0 {
                    pending
                        .take()
                        .map(|c| super::PluginEvent::Approved(c).into())
                } else {
                    None
                }
            },
        );
    }

    pub(in crate::app) fn apply_plugin_change(&mut self, change: Change) {
        if !self.extensions_enabled() {
            return;
        }
        let preview = change.preview();
        let installed = change.installation().filter(|copy| !copy.is_update());
        let message = if preview.to.is_none() {
            t!("plugin-removed", id = preview.id.as_str())
        } else if preview.from.is_some() {
            t!("plugin-updated", id = preview.id.as_str())
        } else {
            t!("plugin-installed", id = preview.id.as_str())
        };
        self.plugin_worker(move || {
            super::PluginEvent::Finished {
                result: change.apply().map(|_| message),
                installed,
            }
            .into()
        });
    }

    pub(super) fn finish_plugin_change(
        &mut self,
        result: Result<String, String>,
        installed: Option<plinth_plugin::Installation>,
    ) {
        self.plugin_runs.transferring = false;
        self.sync_extensions();
        let message = match result {
            Ok(message) => message,
            Err(e) => return self.package_error(&e),
        };
        let Some(installed) = installed else {
            return self.flash_done(message);
        };
        if !self.extensions_enabled() {
            return;
        }
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        let _guard = match installed.lock_current(&root) {
            Ok(lock) => lock,
            Err(error) => return self.package_error(&error),
        };
        let id = installed.id();
        if !self.extensions.state.enabled.contains_key(id) {
            if !self.edit_extension_state(|state| {
                state.enable_on_install(id);
            }) {
                self.notify(
                    crate::app::NoticeKind::Error,
                    t!("plugin-install-enable-failed", id = id),
                );
                return;
            }
            self.sync_extensions();
            self.catalog_layout_changed();
        }
        if self.extensions.state.is_enabled(id) {
            self.flash_done(message);
        } else {
            self.flash_done(t!("plugin-installed-disabled", id = id));
        }
    }
}

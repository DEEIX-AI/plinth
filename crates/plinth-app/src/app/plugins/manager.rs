//! Manage local plugin packages. Only the confirmation handler can publish a staged package.
use super::*;
use crate::{
    app::{Pick, dialog::FormKind},
    field::TextField,
    layout::{DialogPart, PluginAction},
};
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
            PluginAction::Browse(view) => self.browse_extensions(view),
            PluginAction::FilterInstalled(view) => self.filter_installed_extensions(view),
            PluginAction::PageMenu | PluginAction::ItemMenu(_) => {}
            PluginAction::Refresh => self.refresh_catalog(),
            PluginAction::Preview(index) => {
                if let Some(release) = self.extension_browser().releases.get(index) {
                    let installed = self
                        .extensions
                        .entries
                        .iter()
                        .find(|e| e.id == release.id)
                        .map(|e| e.version.clone());
                    let preview = crate::app::dialog::ExtensionPreview::new(release, installed);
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
                self.settings.scroll = 0.;
                self.focus = crate::app::Focus::ExtensionSearch;
                self.reset_blink();
                self.request_redraw();
            }
            PluginAction::EditManifest(i) => {
                let Some(e) = self.extensions.entries.get(i) else {
                    return;
                };
                let resolved = plinth_ext::validate::resolve_safe_file(&e.dir, "plugin.json")
                    .or_else(|_| {
                        plinth_ext::validate::resolve_safe_file(&e.dir, "plinth-extension.toml")
                    });
                match resolved {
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
                self.config.ui_file_icons = Some(plinth_config::FileIcons::Plinth);
                self.config.ui_file_icon_theme = Some(key);
                self.settings.snapshots.invalidate_motion();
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
            PluginAction::Options(i) => {
                let Some(e) = entry(i) else { return };
                if let Some(command) = self
                    .extensions
                    .commands
                    .iter()
                    .find(|c| c.id == e.id && !c.schema.settings.is_empty())
                    .cloned()
                {
                    self.begin_plugin_form(command, plinth_plugin::interface::Target::Settings);
                }
            }
            PluginAction::Download(i) => self.download_extension(i),
            PluginAction::Install => self.choose_plugin_source(None),
            PluginAction::Update(i) => {
                if let Some(e) = entry(i) {
                    self.choose_plugin_source(Some(e.id.clone()))
                }
            }
            PluginAction::Permissions(i) => {
                let Some(e) = entry(i) else { return };
                let detail = self
                    .extensions
                    .commands
                    .iter()
                    .filter(|c| c.id == e.id)
                    .map(|c| {
                        format!(
                            "{} · {} {:?}\n{}",
                            literal(&c.command.run.name),
                            literal(&c.command.run.command),
                            c.command.run.args,
                            io_description(&c.command)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let detail = plinth_i18n::trusted!(
                    "plugin-permissions-info",
                    permissions = e
                        .permissions
                        .iter()
                        .map(|s| literal(s))
                        .collect::<Vec<_>>()
                        .join(", "),
                    commands = detail
                );
                self.show_alert(
                    &e.id.clone(),
                    &detail,
                    vec![AlertButton::cancel(plinth_i18n::trusted!("common-close"))],
                    None,
                    |_, _| None,
                );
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
        let mut buttons = vec![
            AlertButton::new(plinth_i18n::trusted!("plugin-source-zip")),
            AlertButton::new(plinth_i18n::trusted!("plugin-source-folder")),
        ];
        if !crate::extensions::RESOURCES_ONLY {
            buttons.push(AlertButton::new(plinth_i18n::trusted!("plugin-source-git")));
        }
        let choices = buttons.len();
        buttons.push(AlertButton::cancel(plinth_i18n::trusted!("common-cancel")));
        self.show_alert(
            &title,
            plinth_i18n::trusted!("plugin-source-help"),
            buttons,
            None,
            move |i, _| (i < choices).then(|| super::PluginEvent::Source(target.clone(), i).into()),
        );
    }

    pub(in crate::app) fn plugin_source(&mut self, target: Option<String>, index: usize) {
        if !self.extensions_enabled() || self.plugin_runs.transferring {
            return;
        }
        match index {
            0 | 1 => self.pick(Pick::Desktop(crate::app::DesktopPick::PluginPackage {
                target,
                folder: index == 1,
            })),
            2 if !crate::extensions::RESOURCES_ONLY => self.show_form_dialog(
                FormKind::Desktop(crate::app::dialog::DesktopForm::PluginRepository(target)),
                TextField::with_text("", false),
                DialogPart::Branch,
            ),
            _ => {}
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

    pub(in crate::app) fn prepare_git_plugin(&mut self, target: Option<String>, url: String) {
        if crate::extensions::RESOURCES_ONLY {
            return;
        }
        let Some(root) = self.extensions.effective_dir() else {
            return;
        };
        self.prepare_plugin(move || {
            let (change, commit) = plinth_plugin::from_git(
                &root,
                &url,
                |parent, url, folder| {
                    let git = plinth_editor::git::Git::find(&Shell::with_vars(
                        std::env::vars_os().collect(),
                    ))
                    .map_err(|e| e.to_string())?;
                    git.clone_plugin(parent, url, folder, &Cancel::default(), |_| {})
                },
                |path| Change::stage(&root, path, target.as_deref()),
            )?;
            Ok((Box::new(change), format!("{} @ {}", literal(&url), commit)))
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
            vec![AlertButton::cancel(plinth_i18n::trusted!("common-close"))],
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
        if !self.accept_plugin_change(&change) {
            return;
        }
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
            let access = if p.permissions.is_empty() {
                plinth_i18n::trusted!("plugin-resource-hint").to_owned()
            } else {
                plinth_i18n::trusted!(
                    "plugin-process-hint",
                    permissions = p
                        .permissions
                        .iter()
                        .map(|s| literal(s))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            detail.push_str(&format!("\n\n{access}"));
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
                AlertButton::cancel(plinth_i18n::trusted!("common-cancel")),
                button,
            ],
            None,
            move |i, _| {
                if i == 1 {
                    pending
                        .take()
                        .map(|c| super::PluginEvent::Approved(c).into())
                } else {
                    None
                }
            },
        );
    }

    // A late confirmation must obey the current switch. The change rechecks the exact
    // staged bytes under the package lock, including when restoring a backup.
    fn accept_plugin_change(&mut self, change: &Change) -> bool {
        if !self.extensions_enabled() {
            return false;
        }
        if crate::extensions::RESOURCES_ONLY
            && let Err(reason) = change.check_resources()
        {
            self.package_error(&reason);
            return false;
        }
        true
    }

    pub(in crate::app) fn apply_plugin_change(&mut self, change: Change) {
        if !self.accept_plugin_change(&change) {
            return;
        }
        let preview = change.preview();
        let id = preview.id.clone();
        // 仅全新安装的零权限 L0 资源插件自动启用并展开；L1 有权限插件仍需手动授权。
        let auto_enable =
            preview.from.is_none() && preview.to.is_some() && preview.permissions.is_empty();
        self.plugin_runs.auto_enable_id = auto_enable.then(|| id.clone());
        let message = if preview.to.is_none() {
            t!("plugin-removed", id = id.as_str())
        } else if !preview.permissions.is_empty() {
            t!("plugin-awaits-grant", id = id.as_str())
        } else {
            t!("plugin-installed", id = id.as_str())
        };
        self.plugin_worker(move || {
            super::PluginEvent::Finished(change.apply().map(|_| message)).into()
        });
    }

    pub(in crate::app) fn finish_plugin_change(&mut self, result: Result<String, String>) {
        self.plugin_runs.transferring = false;
        let auto_enable_id = self.plugin_runs.auto_enable_id.take();
        self.sync_extensions();
        match result {
            Ok(message) => {
                if let Some(id) = auto_enable_id
                    && self.edit_extension_state(|state| state.set_enabled(&id, true))
                {
                    self.sync_extensions();
                    self.catalog_layout_changed();
                }
                self.flash_done(message);
            }
            Err(e) => self.package_error(&e),
        }
    }
}

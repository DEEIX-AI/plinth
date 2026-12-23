//! Discover installed packages. Validate all resources before contributing them.
//! JSON labels are resolved later, after the active UI language has been selected.
use super::*;
use plinth_ext::{LoadedExtension, Manifest, TargetOs};

impl ExtensionRegistry {
    pub(super) fn scan_assets(&mut self, root: &Path) -> Vec<PendingPlugin> {
        let mut pending = Vec::new();
        self.clear_assets();
        use std::fs;

        let Ok(read_dir) = fs::read_dir(root) else {
            return pending;
        };
        let mut dirs = Vec::new();
        for entry in read_dir.flatten() {
            let path = entry.path();
            if let Ok(meta) = fs::symlink_metadata(&path)
                && meta.is_dir()
                && !meta.file_type().is_symlink()
            {
                dirs.push(path);
            }
        }
        dirs.sort();
        self.backups = plinth_plugin::backups(root);

        for dir in dirs {
            let folder_id = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned();
            if folder_id.starts_with('.') {
                continue;
            }
            if fs::symlink_metadata(dir.join("plugin.json")).is_ok() {
                let scanned = plinth_plugin::scan(&dir).and_then(|p| {
                    if crate::extensions::RESOURCES_ONLY {
                        p.check_resources()?;
                    }
                    Ok(p)
                });
                if let Ok(p) = &scanned
                    && self.enabled_resource(&folder_id)
                {
                    for (loc, coverage) in p.localizations_for(&folder_id) {
                        self.collect_language(
                            &folder_id,
                            loc.clone(),
                            coverage.translated < coverage.total,
                        );
                    }
                }
                pending.push(PendingPlugin {
                    dir,
                    folder: folder_id,
                    scanned,
                });
                continue;
            }
            let (summary, diag) = plinth_ext::scan_manifest_only(&dir);
            let Some(summary) = summary else {
                let raw_manifest = try_read_raw_header(&dir);
                let (id, name, version, author, description) = match raw_manifest {
                    Some(m) => (m.id, m.name, m.version, m.author, m.description),
                    None => (
                        folder_id.clone(),
                        folder_id,
                        String::new(),
                        String::new(),
                        String::new(),
                    ),
                };
                self.entries.push(ExtensionEntry {
                    managed: false,
                    permissions: Vec::new(),
                    id,
                    name,
                    version,
                    author,
                    description,
                    tier: Tier::L0,
                    enabled: false,
                    platform_supported: true,
                    errors: if diag.errors.is_empty() {
                        vec!["invalid extension manifest".to_owned()]
                    } else {
                        diag.errors
                    },
                    dir,
                    primary_resource: None,
                    contributed_themes: Vec::new(),
                    contributed_icons: Vec::new(),
                });
                continue;
            };

            let manifest = summary.manifest;
            let platform_supported = TargetOs::matches_current(manifest.os.as_deref());
            let mut errors = Vec::new();
            if crate::extensions::RESOURCES_ONLY
                && let Err(error) = plinth_plugin::check_legacy_resources(&manifest)
            {
                errors.push(error);
            }
            let enabled = summary.tier == Tier::L0
                && platform_supported
                && errors.is_empty()
                && self.enabled_resource(&manifest.id);
            let mut contributed_themes = Vec::new();
            if enabled {
                let (loaded, diag) = plinth_ext::load_dir(&dir);
                errors = match loaded {
                    Some(loaded) if loaded.manifest == manifest => {
                        let (errs, theme_ids) = self.collect_l0_assets(loaded);
                        contributed_themes = theme_ids;
                        errs
                    }
                    Some(_) => vec![plinth_i18n::trusted!("plugin-changed").to_owned()],
                    None => diag.errors,
                };
            }
            let primary_resource = manifest
                .contributes
                .themes
                .first()
                .map(|dir| format!("{dir}/theme.toml"))
                .into_iter()
                .chain(manifest.contributes.style_overlays.iter().cloned())
                .find(|rel| plinth_ext::validate::resolve_safe_file(&dir, rel).is_ok());
            self.entries.push(ExtensionEntry {
                managed: false,
                permissions: Vec::new(),
                id: manifest.id,
                name: manifest.name,
                version: manifest.version,
                author: manifest.author,
                description: manifest.description,
                tier: summary.tier,
                enabled: enabled && errors.is_empty(),
                platform_supported,
                errors,
                dir,
                primary_resource,
                contributed_themes,
                contributed_icons: Vec::new(),
            });
        }
        pending
    }

    fn collect_l0_assets(&mut self, loaded: LoadedExtension) -> (Vec<String>, Vec<String>) {
        let ext_id = loaded.manifest.id.clone();
        let mut errors = Vec::new();

        let mut staged_themes = Vec::new();
        let mut staged_sources = Vec::new();
        let mut theme_ids = Vec::new();
        for theme_dir in &loaded.theme_dirs {
            let (theme, diag) = plinth_theme::load_dir(theme_dir);
            if let Some(theme) = theme {
                let id = theme.meta.id.clone();
                if let Ok(toml) = plinth_ext::validate::resolve_safe_file(theme_dir, "theme.toml") {
                    staged_sources.push((id.clone(), toml));
                }
                theme_ids.push(id);
                staged_themes.push(Arc::new(theme));
            } else if let Some(err) = diag.errors.first() {
                errors.push(format!("{}: {err}", theme_dir.display()));
            }
        }
        if !errors.is_empty() {
            return (errors, Vec::new());
        }
        let mut staged_overlays = Vec::with_capacity(loaded.style_overlays.len());
        for (rel, source) in &loaded.style_overlays {
            match plinth_theme::parse_style_overlay(source) {
                Ok(overlay) => staged_overlays.push(overlay),
                Err(err) => errors.push(format!("{rel}: {err}")),
            }
        }
        if !errors.is_empty() {
            return (errors, Vec::new());
        }
        let mut languages = Vec::new();
        for loc in loaded.localizations {
            let refs = loc
                .sources
                .iter()
                .map(|(name, text)| (name.as_str(), text.as_str()))
                .collect::<Vec<_>>();
            match plinth_i18n::check_language_pack(&loc.locale, &refs) {
                Ok(coverage) => languages.push((loc, coverage.translated < coverage.total)),
                Err(error) => return (vec![error], Vec::new()),
            }
        }
        for (id, path) in staged_sources {
            self.theme_sources.insert(id, path);
        }
        self.themes.extend(staged_themes);
        self.style_overlays.extend(staged_overlays);
        for (loc, partial) in languages {
            self.collect_language(&ext_id, loc, partial);
        }

        for snip in loaded.snippets {
            self.snippets.push(LoadedSnippetEntry {
                extension_id: ext_id.clone(),
                id: snip.id,
                title: snip.title,
                keywords: snip.keywords,
                body: snip.body,
                inline: snip.inline,
                scope: None,
            });
        }

        for km in loaded.keymaps {
            let key = format!("{ext_id}:{}", km.id);
            self.keymaps.push(LoadedKeymapEntry {
                key,
                shortcuts: km.file.shortcuts,
            });
        }

        for (macro_name, expansion) in loaded.manifest.contributes.tex_macros {
            self.tex_macros.insert(macro_name, expansion);
        }

        (errors, theme_ids)
    }
}

fn try_read_raw_header(dir: &Path) -> Option<Manifest> {
    let text = std::fs::read_to_string(dir.join("plinth-extension.toml")).ok()?;
    plinth_ext::parse_manifest(&text).ok()
}

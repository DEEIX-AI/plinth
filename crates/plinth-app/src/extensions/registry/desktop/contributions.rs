//! Resolve labels and register resource contributions only after language and admission are known.
use super::super::*;
use super::PendingPlugin;
use plinth_plugin::Package;

impl ExtensionRegistry {
    pub(super) fn register_plugins(&mut self, pending: Vec<PendingPlugin>) {
        for item in pending {
            self.collect_plugin(item);
        }
    }

    fn collect_plugin(
        &mut self,
        PendingPlugin {
            dir,
            folder,
            scanned,
        }: PendingPlugin,
    ) {
        let mut entry = ExtensionEntry {
            managed: true,
            legacy_language: false,
            name: folder.clone(),
            id: folder,
            version: String::new(),
            author: String::new(),
            description: String::new(),
            enabled: false,
            platform_supported: true,
            errors: Vec::new(),
            dir,
            primary_resource: None,
            contributed_themes: Vec::new(),
            contributed_icons: Vec::new(),
            has_templates: false,
        };
        match scanned.map(plinth_plugin::ScannedPackage::resolve_current) {
            Err(reason) => {
                if let Some((version, legacy)) =
                    plinth_plugin::installed_language_version(&entry.dir)
                {
                    entry.version = version;
                    entry.legacy_language = legacy;
                }
                entry.errors.push(reason);
            }
            Ok(package) => {
                entry.legacy_language = package.legacy_language;
                entry.platform_supported = package.supported();
                entry.primary_resource = package
                    .manifest
                    .themes
                    .iter()
                    .filter_map(|p| p.to_str())
                    .chain(
                        package
                            .manifest
                            .icon_themes
                            .iter()
                            .filter_map(|t| t.path.to_str()),
                    )
                    .chain(
                        package
                            .manifest
                            .style_overlays
                            .iter()
                            .filter_map(|p| p.to_str()),
                    )
                    .find(|rel| plinth_ext::validate::resolve_safe_file(&entry.dir, rel).is_ok())
                    .map(str::to_owned);
                // 扫描时已校验整包准入，登记前还需确认目录与清单身份一致。
                let manifest = &package.manifest;
                describe(&mut entry, &package);
                if manifest.id != entry.id {
                    entry.errors.push(plinth_i18n::t!(
                        "plugin-directory-mismatch",
                        id = manifest.id.as_str()
                    ));
                } else if self.state.is_enabled(&entry.id) {
                    entry.contributed_themes =
                        package.themes.iter().map(|t| t.meta.id.clone()).collect();
                    entry.contributed_icons =
                        package.icons.iter().map(|ic| ic.key.clone()).collect();
                    self.register_assets(package);
                    entry.enabled = true;
                }
            }
        }
        self.entries.push(entry);
    }

    fn register_assets(&mut self, package: Package) {
        let manifest = package.manifest;
        let start = self.templates.len();
        // Distinct localization keys may resolve to the same title in this language.
        let mut counts = BTreeMap::new();
        for item in &manifest.templates {
            *counts.entry(item.title.clone()).or_insert(0) += 1;
        }
        self.templates
            .extend(manifest.templates.into_iter().map(|item| PluginTemplate {
                plugin_id: manifest.id.clone(),
                plugin_name: manifest.name.clone(),
                version: manifest.version.clone(),
                qualified_title:
                    (counts[&item.title] > 1).then(|| format!("{} · {}", item.title, item.id)),
                id: item.id,
                title: item.title,
                path: item.path,
            }));
        for panel in manifest.panels {
            // Package validation guarantees unique references. Resolve only inside this package.
            let ungrouped_ids = panel.ungrouped_actions();
            let ungrouped_len = ungrouped_ids.len();
            let effective = panel.effective_actions();
            let actions = effective
                .iter()
                .map(|id| {
                    self.templates[start..]
                        .iter()
                        .find(|t| t.id == *id)
                        .cloned()
                })
                .collect::<Option<Vec<_>>>();
            if let Some(actions) = actions {
                let mut cursor = ungrouped_len;
                let groups = panel
                    .groups
                    .into_iter()
                    .map(|g| {
                        let start_idx = cursor;
                        cursor += g.actions.len();
                        PluginPanelGroup {
                            title: g.title,
                            icon: g.icon.as_deref().and_then(crate::icons::UiIcon::from_slug),
                            range: start_idx..cursor,
                        }
                    })
                    .collect();
                self.panels.push(PluginPanel {
                    tool_id: format!("plugin:{}/{}", manifest.id, panel.id),
                    plugin_id: manifest.id.clone(),
                    plugin_name: manifest.name.clone(),
                    id: panel.id,
                    title: panel.title,
                    description: panel.description,
                    ungrouped_len,
                    groups,
                    actions,
                });
            }
        }
        self.theme_sources.extend(package.theme_sources);
        self.themes.extend(package.themes.into_iter().map(Arc::new));
        self.style_overlays.extend(package.style_overlays);
        self.icon_packs.extend(package.icons);
    }
}

fn describe(entry: &mut ExtensionEntry, package: &Package) {
    let manifest = &package.manifest;
    entry.name = manifest.name.clone();
    entry.description = manifest.description.clone();
    if entry.description.is_empty() {
        let mut resources = Vec::new();
        if !package.icons.is_empty() {
            resources.push(plinth_i18n::t!("plugin-asset-icons"));
        }
        if !package.themes.is_empty() {
            resources.push(plinth_i18n::t!("plugin-asset-themes"));
        }
        if !package.style_overlays.is_empty() {
            resources.push(plinth_i18n::t!("plugin-asset-style-overlays"));
        }
        entry.description = resources.join(" · ");
    }
    if !manifest.templates.is_empty() {
        entry.has_templates = true;
        if !entry.description.is_empty() {
            entry.description.push_str(" · ");
        }
        entry.description.push_str(&plinth_i18n::t!(
            "plugin-template-count",
            count = manifest.templates.len()
        ));
    }
    if !manifest.panels.is_empty() {
        entry.description.push_str(" · ");
        entry
            .description
            .push_str(plinth_i18n::t!("plugin-panel-asset"));
    }
    for (loc, coverage) in &package.localizations {
        if !entry.description.is_empty() {
            entry.description.push_str(" · ");
        }
        if entry.name != loc.name {
            entry.description.push_str(&loc.name);
            entry.description.push_str(" · ");
        }
        entry.description.push_str(&plinth_i18n::t!(
            "catalog-language-coverage",
            translated = coverage.translated,
            total = coverage.total
        ));
    }
    entry.version = manifest.version.clone();
}

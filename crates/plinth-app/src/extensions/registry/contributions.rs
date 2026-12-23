//! Resolve labels and register contributions only after language and admission are known.
use super::desktop::PendingPlugin;
use super::*;
use plinth_plugin::Package;

impl ExtensionRegistry {
    pub(super) fn register_plugins(&mut self, pending: Vec<PendingPlugin>) {
        for item in pending {
            self.collect_plugin(item);
        }
        self.entries.sort_by(|a, b| a.dir.cmp(&b.dir));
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
            permissions: Vec::new(),
            name: folder.clone(),
            id: folder,
            version: String::new(),
            author: String::new(),
            description: String::new(),
            tier: Tier::L0,
            enabled: false,
            platform_supported: true,
            errors: Vec::new(),
            dir,
            primary_resource: None,
            contributed_themes: Vec::new(),
            contributed_icons: Vec::new(),
        };
        match scanned.map(plinth_plugin::ScannedPackage::resolve_current) {
            Err(reason) => entry.errors.push(reason),
            Ok(package) => {
                entry.tier = package.tier();
                entry.permissions = package
                    .manifest
                    .permissions
                    .iter()
                    .map(|p| p.label())
                    .collect();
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
                let has_assets = package.has_assets();
                let enabled = package.enabled(&self.state)
                    && (package.tier() == Tier::L1 || self.enabled_resource(&entry.id));
                let manifest = &package.manifest;
                describe(&mut entry, &package);
                if manifest.id != entry.id {
                    entry.errors.push(plinth_i18n::t!(
                        "plugin-directory-mismatch",
                        id = manifest.id.as_str()
                    ));
                } else if !manifest.compatible {
                    entry.errors.push(plinth_i18n::t!(
                        "plugin-incompatible",
                        range = manifest.winc.as_str()
                    ));
                } else if entry.tier == Tier::L0 && !has_assets {
                    entry
                        .errors
                        .push(plinth_i18n::t!("plugin-no-supported-assets").to_owned());
                } else {
                    if let Some(hash) = &package.grant {
                        self.register_commands(&entry, &package, hash, enabled);
                    }
                    if enabled {
                        entry.contributed_themes =
                            package.themes.iter().map(|t| t.meta.id.clone()).collect();
                        entry.contributed_icons =
                            package.icons.iter().map(|ic| ic.key.clone()).collect();
                        self.register_assets(&entry, package);
                        entry.enabled = true;
                    }
                }
            }
        }
        self.entries.push(entry);
    }

    fn register_commands(
        &mut self,
        entry: &ExtensionEntry,
        package: &Package,
        hash: &str,
        enabled: bool,
    ) {
        use plinth_config::plugin::ButtonIcon;
        use plinth_plugin::interface::Place;
        let schema = std::rc::Rc::new(plinth_plugin::fields::Schema::new(&package.manifest));
        if enabled {
            for item in package.interface(self.commands.len(), &schema) {
                if let Place::Button(_, Some(ButtonIcon::File(path))) = &item.place
                    && self.button_icons.len() < 128
                    && let Some(path) = path.to_str()
                    && let Ok(icon) = plinth_plugin::read_icon(&entry.dir, path)
                {
                    self.button_icons
                        .insert(self.items.len(), ToolbarIcon::new(icon));
                }
                self.items.push(item);
            }
        }
        self.commands
            .extend(package.actions().map(|(operation, c)| LocalCommand {
                operation,
                id: entry.id.clone(),
                dir: entry.dir.clone(),
                hash: hash.to_owned(),
                command: c.clone(),
                schema: schema.clone(),
                target_file: None,
            }));
    }

    fn register_assets(&mut self, entry: &ExtensionEntry, package: Package) {
        self.items
            .extend(package.snippet_items(self.snippets.len()));
        self.theme_sources.extend(package.theme_sources);
        self.themes.extend(package.themes.into_iter().map(Arc::new));
        self.style_overlays.extend(package.style_overlays);
        self.icon_packs.extend(package.icons);
        self.snippets
            .extend(package.snippets.into_iter().map(|spec| LoadedSnippetEntry {
                extension_id: entry.id.clone(),
                id: spec.name.clone(),
                title: spec.name,
                keywords: spec.prefixes,
                body: spec.body,
                inline: false,
                scope: Some(spec.scope),
            }));
    }
}

fn describe(entry: &mut ExtensionEntry, package: &Package) {
    let manifest = &package.manifest;
    entry.name = manifest.name.clone();
    entry.description = manifest.description.clone();
    if entry.description.is_empty() && package.has_assets() {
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
        if !package.snippets.is_empty() {
            resources.push(plinth_i18n::t!("plugin-asset-snippets"));
        }
        entry.description = resources.join(" · ");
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

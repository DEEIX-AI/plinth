//! Split validation from publication so a desktop confirmation reviews an immutable copy.
use super::*;
use plinth_i18n::t;
use std::collections::BTreeMap;

/// Summary of the exact package being reviewed. No platform image handles cross threads.
#[derive(Debug)]
pub struct Preview {
    /// Manifest identifier.
    pub id: String,
    /// Localized package name.
    pub name: String,
    /// Currently installed version, absent for a new install.
    pub from: Option<String>,
    /// Incoming version, absent on removal.
    pub to: Option<String>,
    /// Localized insert commands provided by the incoming package.
    pub templates: Vec<String>,
    /// Localized sidebar panel titles provided by the incoming package.
    pub panels: Vec<String>,
}

/// Identity of the reviewed copy. A reinstall can reuse both the ID and the version.
#[derive(Debug)]
pub struct Installation {
    id: String,
    fingerprint: String,
    update: bool,
}

impl Installation {
    /// Manifest ID of this copy.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Updates must preserve the existing activation preference, including an absent one.
    pub fn is_update(&self) -> bool {
        self.update
    }

    /// Hold this guard through the state write to prevent another package operation interleaving.
    ///
    /// # Errors
    /// The package was removed, replaced, modified, or is busy.
    pub fn lock_current(&self, root: &Path) -> Result<plinth_config::WorkspaceLock, String> {
        let lock = lock_packages(root)?;
        if !stamp(&root.join(&self.id), &self.id).is_ok_and(|hash| hash == self.fingerprint) {
            return Err(t!("plugin-review-stale", id = self.id.as_str()));
        }
        Ok(lock)
    }
}

/// Dropping a pending change discards its private staging folder.
#[derive(Debug)]
pub struct Change {
    root: PathBuf,
    before: Option<String>,
    pub(crate) replacing_legacy_language: bool,
    incoming: Option<(Staging, String)>,
    preview: Preview,
}

fn stamp(dir: &Path, id: &str) -> Result<String, String> {
    let manifest = crate::text(dir, MANIFEST_FILE, plinth_ext::MANIFEST_MAX_BYTES)?;
    fingerprint(dir, &manifest, id)
}

fn field(header: &plinth_config::Json, key: &str) -> String {
    header
        .get(key)
        .and_then(plinth_config::Json::as_str)
        .unwrap_or_default()
        .to_owned()
}

impl Change {
    /// Copy and validate a local folder or archive before asking for confirmation.
    ///
    /// # Errors
    /// Refuses implicit overwrites, mismatched IDs and incompatible packages.
    pub fn stage(root: &Path, source: &Path, replace: Option<&str>) -> Result<Self, String> {
        let (staging, pkg) = prepare(source, root)?;
        Self::from_package(root, staging, pkg, replace)
    }

    pub(crate) fn catalog_archive(
        root: &Path,
        data: &[u8],
        replace: Option<&str>,
        synchronized_language: bool,
    ) -> Result<Self, String> {
        let entries = unpack_bytes(data)?;
        let manifest = entries
            .iter()
            .find(|e| e.name == MANIFEST_FILE)
            .ok_or("missing plugin.json")?;
        let document: serde_json::Value =
            serde_json::from_slice(&manifest.bytes).map_err(|e| e.to_string())?;
        if (synchronized_language
            && (document.get("winc").is_some()
                || document.pointer("/contributes/localizations").is_none()))
            || document
                .get("permissions")
                .is_some_and(|v| v.as_array().is_none_or(|items| !items.is_empty()))
        {
            return Err(t!("catalog-invalid").to_owned());
        }
        let (staging, pkg) = prepare_entries(root, entries)?;
        Self::from_package(root, staging, pkg, replace)
    }

    pub(super) fn from_package(
        root: &Path,
        staging: Staging,
        pkg: Package,
        replace: Option<&str>,
    ) -> Result<Self, String> {
        let id = &pkg.manifest.id;
        // Keep the displayed version and its fingerprint from the same installation.
        let _lock = lock_packages(root)?;
        let (before, replacing_legacy_language, from) = if let Some(expected) = replace {
            if id != expected {
                return Err(t!(
                    "plugin-update-id-mismatch",
                    expected = expected,
                    found = id.as_str()
                ));
            }
            let header = installed_header(id, root)?;
            let version = field(&header, "version");
            (
                Some(stamp(&root.join(id), id)?),
                crate::legacy_language(id, &version, &header),
                Some(version),
            )
        } else {
            if root.join(id).try_exists().map_err(|e| e.to_string())? {
                return Err(t!("plugin-already-installed", id = id.as_str()));
            }
            (None, false, None)
        };
        let hash = stamp(&staging.path, id)?;
        Ok(Self {
            root: root.to_owned(),
            before,
            replacing_legacy_language,
            incoming: Some((staging, hash)),
            preview: Preview {
                id: id.clone(),
                name: pkg.manifest.name,
                from,
                to: Some(pkg.manifest.version),
                templates: pkg
                    .manifest
                    .templates
                    .into_iter()
                    .map(|t| t.title)
                    .collect(),
                panels: pkg.manifest.panels.into_iter().map(|p| p.title).collect(),
            },
        })
    }

    /// Plan removal of the installed plugin, leaving it untouched.
    ///
    /// # Errors
    /// The selected directory must belong to this ID.
    pub fn removal(root: &Path, id: &str) -> Result<Self, String> {
        let _lock = lock_packages(root)?;
        let header = installed_header(id, root)?;
        Ok(Self {
            root: root.to_owned(),
            before: Some(stamp(&root.join(id), id)?),
            incoming: None,
            replacing_legacy_language: false,
            preview: Preview {
                id: id.to_owned(),
                name: field(&header, "name"),
                from: Some(field(&header, "version")),
                to: None,
                templates: Vec::new(),
                panels: Vec::new(),
            },
        })
    }

    /// Metadata to present before consuming the change.
    pub fn preview(&self) -> &Preview {
        &self.preview
    }

    /// Capture the incoming identity before moving the staged directory into place.
    pub fn installation(&self) -> Option<Installation> {
        let (_, fingerprint) = self.incoming.as_ref()?;
        Some(Installation {
            id: self.preview.id.clone(),
            fingerprint: fingerprint.clone(),
            update: self.before.is_some(),
        })
    }

    /// Commit the reviewed change once, returning a backup on update or removal.
    ///
    /// # Errors
    /// Refuses a stale review if the staged or installed package changed.
    pub fn apply(self) -> Result<Option<PathBuf>, String> {
        let root = &self.root;
        let id = &self.preview.id;
        let _lock = lock_packages(root)?;
        if let Some(before) = &self.before
            && stamp(&root.join(id), id)? != *before
        {
            return Err(t!("plugin-review-stale", id = id.as_str()));
        }
        let Some((staging, hash)) = self.incoming else {
            return move_to_backup(id, root).map(Some);
        };
        if stamp(&staging.path, id)? != hash {
            return Err(t!("plugin-review-stale", id = id.as_str()));
        }
        if self.before.is_some() {
            commit_update(staging, root, id).map(Some)
        } else {
            commit_install(staging, root, id)?;
            Ok(None)
        }
    }
}

/// Latest retained copy for one plugin.
#[derive(Debug, Clone)]
pub struct Backup {
    /// Package ID. Rechecked against the manifest before restoration.
    pub id: String,
    /// Location inside a hidden backup folder.
    pub path: PathBuf,
}

/// Find the most recent backup per ID without loading archived resources.
pub fn backups(root: &Path) -> Vec<Backup> {
    let mut latest = BTreeMap::new();
    for dir in fs::read_dir(root).into_iter().flatten().flatten() {
        let name = dir.file_name();
        let Some((pid, n)) = name
            .to_str()
            .and_then(|s| s.strip_prefix(".removed-"))
            .and_then(|s| s.split_once('-'))
        else {
            continue;
        };
        let (Ok(pid), Ok(n)) = (pid.parse::<u32>(), n.parse::<u32>()) else {
            continue;
        };
        if !dir.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(time) = dir.metadata().and_then(|m| m.modified()) else {
            continue;
        };
        for item in fs::read_dir(dir.path()).into_iter().flatten().flatten() {
            let Ok(id) = item.file_name().into_string() else {
                continue;
            };
            if !valid_id(&id) || id.starts_with('.') || !item.file_type().is_ok_and(|t| t.is_dir())
            {
                continue;
            }
            let path = item.path();
            if !fs::symlink_metadata(path.join(MANIFEST_FILE)).is_ok_and(|m| m.is_file()) {
                continue;
            }
            let key = (time, pid, n);
            let slot = latest.entry(id).or_insert_with(|| (key, path.clone()));
            if slot.0 < key {
                *slot = (key, path)
            }
        }
    }
    latest
        .into_iter()
        .map(|(id, (_, path))| Backup { id, path })
        .collect()
}

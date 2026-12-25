//! 纯资源扩展的整包准入规则：仅允许主题、样式覆盖层、文件图标主题与独立界面语言包。
use super::{Package, Plugin};
use plinth_config::Json;

pub(super) fn unsupported(document: &Json, manifest: &Plugin) -> Option<String> {
    const FIELDS: &[&str] = &[
        "$schema",
        "id",
        "name",
        "version",
        "winc",
        "description",
        "platforms",
        "permissions",
        "contributes",
    ];
    const ASSETS: &[&str] = &["themes", "styleOverlays", "iconThemes", "localizations"];
    if !manifest.permissions.is_empty() {
        return Some("permissions".into());
    }
    if let Some(field) = document
        .as_object()?
        .keys()
        .find(|k| !FIELDS.contains(&k.as_str()))
    {
        return Some(field.clone());
    }
    let contributions = document.get("contributes")?.as_object()?;
    if let Some(k) = contributions.keys().find(|k| !ASSETS.contains(&k.as_str())) {
        return Some(format!("contributes.{k}"));
    }
    if contributions.contains_key("localizations")
        && (manifest.localizations.len() != 1 || contributions.len() != 1)
    {
        return Some("contributes.localizations".into());
    }
    // Invalid entries can be dropped by the compatibility parser. Do not activate the rest.
    manifest.problems.first().cloned()
}

impl Package {
    /// Check the resource policy for a staged package, an installed folder or CLI inspection.
    ///
    /// # Errors
    /// Returns the offending declaration if this package is not a supported resource pack.
    pub fn check_resources(&self) -> Result<(), String> {
        if let Some(field) = &self.resource_issue {
            return Err(plinth_i18n::t!(
                "plugin-unsupported-resource",
                field = field.as_str()
            ));
        }
        if !self.supported() || !self.has_assets() || !self.manifest.permissions.is_empty() {
            return Err(plinth_i18n::t!(
                "plugin-nothing-supported",
                id = self.manifest.id.as_str()
            ));
        }
        Ok(())
    }
}

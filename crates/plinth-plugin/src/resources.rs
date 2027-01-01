//! 声明式扩展的整包准入规则。界面语言包须独立发布。
use super::{Package, Plugin};
use plinth_config::Json;
use plinth_config::plugin::keys::{CONTRIBUTION_FIELDS, ROOT_FIELDS};

pub(super) fn unsupported(document: &Json, manifest: &Plugin) -> Option<String> {
    if let Some(field) = document
        .as_object()?
        .keys()
        .find(|k| !ROOT_FIELDS.contains(&k.as_str()))
    {
        return Some(field.clone());
    }
    let contributions = document.get("contributes")?.as_object()?;
    if let Some(k) = contributions
        .keys()
        .find(|k| !CONTRIBUTION_FIELDS.contains(&k.as_str()))
    {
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
    /// Validate all contributions, including when packing for a different platform.
    ///
    /// # Errors
    /// Returns the offending declaration if this package is not a supported resource pack.
    pub fn check_declarations(&self) -> Result<(), String> {
        if let Some(field) = &self.resource_issue {
            return Err(plinth_i18n::t!(
                "plugin-unsupported-resource",
                field = field.as_str()
            ));
        }
        if !self.has_assets() {
            return Err(plinth_i18n::t!("plugin-no-supported-assets").to_owned());
        }
        Ok(())
    }

    /// Authors must fix outdated arguments even when the desktop can fall back.
    ///
    /// # Errors
    /// Returns an invalid declaration or a translation argument mismatch.
    pub fn check_for_publication(&self) -> Result<(), String> {
        self.check_declarations()?;
        for (_, coverage) in &self.localizations {
            if let Some(error) = coverage.incompatible.values().next() {
                return Err(error.clone());
            }
        }
        Ok(())
    }

    /// Check whether a package can be activated on this host.
    ///
    /// # Errors
    /// Rejects invalid declarations or an unsupported host platform.
    pub fn check_resources(&self) -> Result<(), String> {
        self.check_declarations()?;
        if !self.supported() {
            return Err(plinth_i18n::t!(
                "plugin-nothing-supported",
                id = self.manifest.id.as_str()
            ));
        }
        Ok(())
    }
}

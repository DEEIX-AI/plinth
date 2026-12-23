//! 纯资源桌面版的整包准入规则。检查原始声明，不能靠权限为空或存在主题推断。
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
    const ASSETS: &[&str] = &[
        "themes",
        "styleOverlays",
        "iconThemes",
        "localizations",
        "snippets",
    ];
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
    if manifest
        .snippets
        .iter()
        .any(|s| !matches!(s.language.as_str(), "md" | "markdown"))
    {
        return Some("contributes.snippets.language".into());
    }
    // Invalid entries can be dropped by the compatibility parser. Do not activate the rest.
    manifest.problems.first().cloned()
}

impl Package {
    /// Check the same resource policy for a staged package, an installed folder or CLI inspection.
    ///
    /// # Errors
    /// Returns the offending declaration if this package requires the experimental host.
    pub fn check_resources(&self) -> Result<(), String> {
        if let Some(field) = &self.resource_issue {
            return Err(plinth_i18n::trusted!(
                "plugin-unsupported-resource",
                field = field.as_str()
            ));
        }
        if !self.supported() || !self.has_assets() || !self.manifest.permissions.is_empty() {
            return Err(plinth_i18n::trusted!(
                "plugin-nothing-supported",
                id = self.manifest.id.as_str()
            ));
        }
        Ok(())
    }
}

/// Reject unsupported legacy contributions before any of the package's assets become visible.
///
/// # Errors
/// Only static Markdown snippets, themes or a standalone language are accepted here.
pub fn check_legacy_resources(manifest: &plinth_ext::Manifest) -> Result<(), String> {
    let c = &manifest.contributes;
    let unsupported = if manifest.tier() != plinth_ext::Tier::L0 {
        "permissions"
    } else if !c.keymaps.is_empty() {
        "keymaps"
    } else if !c.tex_macros.is_empty() {
        "tex_macros"
    } else if c.legacy_templates.is_some() {
        "templates"
    } else if !c.localizations.is_empty()
        && (c.localizations.len() != 1
            || !c.themes.is_empty()
            || !c.style_overlays.is_empty()
            || c.snippets.is_some())
    {
        "localizations"
    } else {
        return Ok(());
    };
    Err(plinth_i18n::trusted!(
        "plugin-unsupported-resource",
        field = unsupported
    ))
}

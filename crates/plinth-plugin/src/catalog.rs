//! Read the public index. Build URLs from GitHub path components only.
//! Network access and install confirmation are owned by the desktop app.
mod languages;
use crate::Change;
use languages::LanguageBuild;
use plinth_config::plugin::Platform;
use plinth_i18n::t;
use semver::Version;
use serde::Deserialize;
use std::{collections::HashSet, path::Path};

/// Original catalog URL, also identifies the unqualified v1 desktop cache.
pub const EXTENSIONS_INDEX: &str =
    "https://raw.githubusercontent.com/DEEIX-AI/plinth-extensions/main/index.json";
/// The only online index used by the desktop client.
pub const INDEX: &str =
    "https://raw.githubusercontent.com/DEEIX-AI/plinth-registry/main/index.json";
/// Version checked on both fresh and cached catalogs.
pub const INDEX_SCHEMA: u32 = 1;
const OFFICIAL: &str = "DEEIX-AI/plinth-extensions";
/// Bound network reads even if the server omits Content-Length.
pub const INDEX_LIMIT: usize = 2 * 1024 * 1024;
/// Compressed archive bound. Unpacked resources have separate limits.
pub const ZIP_LIMIT: usize = plinth_ext::PACKAGE_MAX_BYTES as usize * 2;

#[derive(Deserialize)]
struct Index {
    schema: u32,
    extensions: Vec<Release>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct Summary {
    en: String,
    zh: String,
}

/// A catalog listing. A locally installed version is never inferred from the index.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    /// Package identifier.
    pub id: String,
    /// Publisher's display name for the package.
    pub name: String,
    /// Incoming semantic version.
    pub version: String,
    /// True only for packages in the Plinth organization catalog repository.
    pub official: bool,
    /// Owner and repository, without URL scheme or host.
    pub repository: String,
    /// One package may contribute to multiple categories.
    pub categories: Vec<String>,
    /// Minimum desktop version, separate from Winc manifest compatibility.
    pub min_plinth: String,
    #[serde(default = "desktop_platforms")]
    platforms: Vec<String>,
    language_history: Option<Vec<LanguageBuild>>,
    tag: String,
    asset: String,
    sha256: String,
    summary: Summary,
    #[serde(default)]
    permissions: Vec<serde_json::Value>,
    // An incomplete optional preview must not hide the entire catalog.
    theme_preview: Option<serde_json::Value>,
}

fn desktop_platforms() -> Vec<String> {
    plinth_config::plugin::Platforms::ALL
        .iter()
        .map(|p| p.key().to_owned())
        .collect()
}

fn invalid() -> String {
    t!("catalog-invalid").to_owned()
}

fn segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 132
        && !s.starts_with(['.', '-'])
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn display(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.chars().count() <= max
        && !s.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

/// Reserved examples may be packed and installed locally, never listed in the store.
pub fn development_id(id: &str) -> bool {
    let local = id.strip_prefix("plinth.").unwrap_or(id);
    matches!(
        local.split_once('.'),
        Some(("example", _) | ("writer", "interview" | "questions"))
    )
}

/// Decode a complete catalog, rejecting conflicting or unsafe records.
///
/// # Errors
/// Rejects unknown schema versions, invalid locations and duplicate IDs.
pub fn parse(data: &[u8]) -> Result<Vec<Release>, String> {
    parse_for(data, plinth_version::VERSION)
}

fn parse_for(data: &[u8], host: &str) -> Result<Vec<Release>, String> {
    if data.len() > INDEX_LIMIT {
        return Err(invalid());
    }
    let mut index: Index = serde_json::from_slice(data).map_err(|_| invalid())?;
    let mut ids = HashSet::new();
    if index.schema != INDEX_SCHEMA
        || index.extensions.len() > 1000
        || index
            .extensions
            .iter()
            .any(|e| !e.valid() || !ids.insert(&e.id))
    {
        return Err(invalid());
    }
    index.extensions.retain_mut(|r| r.select_language(host));
    Ok(index.extensions)
}

impl Release {
    /// A fixed set of RGB swatches from the catalog. Never load a remote preview asset.
    pub fn theme_colors(&self) -> Option<[u32; 6]> {
        let theme = self.theme_preview.as_ref()?;
        let rgb = |key: &str| {
            let hex = theme.get(key)?.as_str()?.strip_prefix('#')?;
            if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            u32::from_str_radix(hex, 16).ok()
        };
        Some([
            rgb("frame")?,
            rgb("card")?,
            rgb("text")?,
            rgb("textMuted")?,
            rgb("accent")?,
            rgb("selection")?,
        ])
    }

    fn valid(&self) -> bool {
        self.permissions.is_empty()
            && (1..=3).contains(&self.platforms.len())
            && self.platforms.iter().enumerate().all(|(i, key)| {
                plinth_config::plugin::Platforms::ALL
                    .iter()
                    .any(|p| p.key() == key)
                    && !self.platforms[..i].contains(key)
            })
            && !development_id(&self.id)
            && self
                .repository
                .split_once('/')
                .is_some_and(|(a, b)| segment(a) && segment(b))
            && self.repository.eq_ignore_ascii_case(OFFICIAL) == self.official
            && self.id.starts_with("plinth.") == self.official
            && plinth_config::plugin::valid_id(&self.id)
            && segment(&self.tag)
            && segment(&self.asset)
            && self.asset.ends_with(".zip")
            && display(&self.name, 80)
            && display(&self.summary.en, 240)
            && display(&self.summary.zh, 240)
            && !self.categories.is_empty()
            && self.categories.iter().all(|s| segment(s))
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            && Version::parse(&self.version).is_ok()
            && Version::parse(&self.min_plinth).is_ok()
            && self.valid_languages()
    }

    /// Display the summary in the current built-in language.
    pub fn description(&self) -> &str {
        if plinth_i18n::trusted_locale() == plinth_i18n::Locale::ZhCn {
            &self.summary.zh
        } else {
            &self.summary.en
        }
    }

    /// Archive URL is constrained to a GitHub release, even for community packages.
    pub fn url(&self) -> String {
        format!(
            "https://github.com/{}/releases/download/{}/{}",
            self.repository, self.tag, self.asset
        )
    }

    /// Whether the publisher includes this operating system.
    pub fn supports_platform(&self) -> bool {
        self.platforms
            .iter()
            .any(|key| key == Platform::LOCAL.key())
    }

    /// Whether this release can be installed by this build.
    pub fn compatible(&self) -> bool {
        if !self.supports_platform() {
            return false;
        }
        if self.language_history.is_some() {
            return self.min_plinth == plinth_version::VERSION;
        }
        match (
            Version::parse(plinth_version::VERSION),
            Version::parse(&self.min_plinth),
        ) {
            (Ok(actual), Ok(min)) => actual >= min,
            _ => false,
        }
    }

    /// Compare normal `SemVer` precedence or a synchronized language pack revision.
    pub fn newer_than(&self, local: &str) -> bool {
        if self.language_history.is_some() {
            return languages::newer(&self.version, local);
        }
        match (Version::parse(&self.version), Version::parse(local)) {
            (Ok(incoming), Ok(installed)) => incoming.cmp_precedence(&installed).is_gt(),
            _ => false,
        }
    }

    /// Verify the exact bytes, then stage them for confirmation without running code.
    ///
    /// # Errors
    /// Rejects checksum, ID, version, template category, permission or compatibility mismatches and stale updates.
    pub fn stage(
        &self,
        root: &Path,
        data: &[u8],
        installed: Option<&str>,
    ) -> Result<Change, String> {
        if !self.valid()
            || !self.compatible()
            || data.len() > ZIP_LIMIT
            || plinth_ext::sha256_hex(data) != self.sha256
        {
            return Err(invalid());
        }
        let change = Change::catalog_archive(
            root,
            data,
            installed.map(|_| self.id.as_str()),
            self.language_history.is_some(),
        )?;
        let preview = change.preview();
        // Panels only reference templates in the package and share their catalog category.
        let lists_templates = self.categories.iter().any(|s| s == "templates");
        let offers_templates = !preview.templates.is_empty();
        if preview.id != self.id
            || lists_templates != offers_templates
            || preview.to.as_deref() != Some(&self.version)
            || preview.from.as_deref() != installed
            || installed.is_some_and(|v| !self.is_update_for(v, change.replacing_legacy_language))
        {
            return Err(invalid());
        }
        Ok(change)
    }
}

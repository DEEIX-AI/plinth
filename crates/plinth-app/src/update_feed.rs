//! Shared appcast verification and update-channel helpers across desktop updaters.

use crate::web::Failure;
use ed25519_dalek::VerifyingKey;
use plinth_config::UpdateChannel;
pub use plinth_update::{public_key, signed_part};

/// Which update channel feeds are configured for the current build.
#[derive(Debug, Clone, Copy)]
pub struct AvailableChannels {
    /// Whether at least one stable feed is configured.
    pub stable: bool,
    /// Whether at least one beta feed is configured.
    pub beta: bool,
}

/// Resolves the channel a build can actually check without silently falling back across channels.
pub fn resolve_available_channel(
    requested: UpdateChannel,
    available: AvailableChannels,
) -> Option<UpdateChannel> {
    match (available.stable, available.beta) {
        (true, true) => Some(requested),
        (true, false) => Some(UpdateChannel::Stable),
        (false, true) => Some(UpdateChannel::Beta),
        (false, false) => None,
    }
}

/// Returns whether installing `candidate` over `current` lowers the `SemVer` core version.
///
/// Sparkle's out-of-process `Autoupdate` helper refuses core-version downgrades with
/// `SUDowngradeError` (4006), whereas promoting e.g. `0.1.0-beta.7` -> `0.1.0` keeps the same
/// core version and installs normally.
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "called only on macOS")
)]
pub fn is_core_downgrade(candidate: &str, current: &str) -> bool {
    plinth_config::compare_versions(candidate, current).is_lt()
}

/// Returns whether `candidate` should be offered when running `current` on `channel`.
///
/// On [`UpdateChannel::Stable`], any stable release ranks above a prerelease so beta users can
/// return to the latest stable build. Within the same channel, versions strictly advance.
pub fn offer_update(candidate: &str, current: &str, channel: UpdateChannel) -> bool {
    (channel != UpdateChannel::Stable
        || UpdateChannel::for_version(candidate) == UpdateChannel::Stable)
        && plinth_config::compare_versions_for_channel(current, candidate, channel).is_lt()
}

/// A failed mirror must not hide a signature failure from another mirror.
pub fn remember_failure(reason: &mut Option<Failure>, failure: Failure) {
    if reason.is_none() || failure == Failure::UpdateSignature {
        *reason = Some(failure);
    }
}

/// Verify with the installed key before reading either the version or the enclosure.
pub fn verify_appcast(
    bytes: &[u8],
    key: &VerifyingKey,
    channel: UpdateChannel,
    os: &str,
    arch: &str,
    installer: Option<&str>,
) -> Result<plinth_update::Item, Failure> {
    if !bytes.windows(4).any(|w| w == b"<rss") {
        return Err(Failure::Invalid);
    }
    let body = signed_part(bytes, key).ok_or(Failure::UpdateSignature)?;
    let xml = std::str::from_utf8(body).map_err(|_| Failure::Invalid)?;
    let item = newest_for_installer(xml, os, arch, installer).ok_or(Failure::Invalid)?;
    if channel == UpdateChannel::Stable
        && UpdateChannel::for_version(&item.version) != UpdateChannel::Stable
    {
        return Err(Failure::Invalid);
    }
    Ok(item)
}

pub(super) fn newest_for_installer(
    xml: &str,
    os: &str,
    arch: &str,
    installer: Option<&str>,
) -> Option<plinth_update::Item> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    plinth_update::appcast_items(&doc, os, arch, installer)
        .filter(|item| {
            // Early MSI builds share Winc's UpgradeCode. Installing them could uninstall Winc.
            installer != Some("msi")
                || !(plinth_config::compare_versions(&item.version, "0.0.8").is_le()
                    || (item.version.starts_with("0.1.0-beta.")
                        && plinth_config::compare_versions(&item.version, "0.1.0-beta.4").is_le()))
        })
        .max_by(|a, b| plinth_config::compare_versions(&a.version, &b.version))
}

#[cfg(test)]
pub(crate) const LEGACY_PUBLIC_KEY: &str = "vlC31KFoASByCFI3dyI8DYNW1nWaIbmhBEl4U6TQavU=";

#[cfg(test)]
mod tests {
    use ed25519_dalek::{Signer, SigningKey};

    use super::*;

    use base64ct::{Base64, Encoding};
    use plinth_update::SPARKLE_NS;

    #[test]
    fn resolve_available_channel_avoids_silent_cross_channel_fallback_when_both_exist() {
        assert_eq!(
            resolve_available_channel(
                UpdateChannel::Stable,
                AvailableChannels {
                    stable: true,
                    beta: true,
                },
            ),
            Some(UpdateChannel::Stable)
        );
        assert_eq!(
            resolve_available_channel(
                UpdateChannel::Beta,
                AvailableChannels {
                    stable: true,
                    beta: true,
                },
            ),
            Some(UpdateChannel::Beta)
        );
        assert_eq!(
            resolve_available_channel(
                UpdateChannel::Beta,
                AvailableChannels {
                    stable: true,
                    beta: false,
                },
            ),
            Some(UpdateChannel::Stable)
        );
        assert_eq!(
            resolve_available_channel(
                UpdateChannel::Stable,
                AvailableChannels {
                    stable: false,
                    beta: true,
                },
            ),
            Some(UpdateChannel::Beta)
        );
        assert_eq!(
            resolve_available_channel(
                UpdateChannel::Stable,
                AvailableChannels {
                    stable: false,
                    beta: false,
                },
            ),
            None
        );
    }

    #[test]
    fn core_downgrade_distinguishes_same_core_promotion_from_lower_versions() {
        assert!(!is_core_downgrade("0.1.0", "0.1.0-beta.7"));
        assert!(!is_core_downgrade("0.1.0-beta.7", "0.1.0-beta.6"));
        assert!(is_core_downgrade("0.0.11", "0.1.0-beta.7"));
        assert!(is_core_downgrade("0.1.0", "0.2.0-beta.1"));
        assert!(is_core_downgrade("0.1.0", "0.1.1-beta.1"));
    }

    #[test]
    fn highest_appcast_version_filters_by_os_and_arch() {
        let sig = Base64::encode_string(&[1; 64]);
        let highest_appcast_version = |xml: &str, os: &str, arch: &str| {
            newest_for_installer(xml, os, arch, None).map(|item| item.version)
        };
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <rss version=\"2.0\" xmlns:sparkle=\"{SPARKLE_NS}\"><channel>\
             <item><sparkle:version>0.0.10</sparkle:version>\
             <enclosure sparkle:os=\"macos\" arch=\"arm64\" sparkle:edSignature=\"{sig}\" length=\"1\" url=\"https://x/10\"/></item>\
             <item><sparkle:shortVersionString>0.0.11</sparkle:shortVersionString>\
             <enclosure sparkle:os=\"macos\" arch=\"arm64\" sparkle:edSignature=\"{sig}\" length=\"1\" url=\"https://x/11\"/></item>\
             <item><sparkle:version>9.9.9</sparkle:version>\
             <enclosure sparkle:os=\"macos\" arch=\"x86_64\" sparkle:edSignature=\"{sig}\" length=\"1\" url=\"https://x/x64\"/></item>\
             <item><sparkle:version>8.8.8</sparkle:version>\
             <enclosure sparkle:os=\"linux\" arch=\"arm64\" sparkle:edSignature=\"{sig}\" length=\"1\" url=\"https://x/linux\"/></item>\
             </channel></rss>"
        );
        assert_eq!(
            highest_appcast_version(&xml, "macos", "arm64").as_deref(),
            Some("0.0.11")
        );
        assert_eq!(
            highest_appcast_version(&xml, "macos", "x86_64").as_deref(),
            Some("9.9.9")
        );
        assert_eq!(highest_appcast_version(&xml, "windows", "arm64"), None);
    }

    #[test]
    fn signed_part_accepts_only_valid_sparkle_comments() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let body = b"<rss><channel/></rss>";
        let sig = Base64::encode_string(&key.sign(body).to_bytes());
        let signed = format!(
            "{}<!-- sparkle-signatures:\nedSignature: {sig}\nlength: {}\n-->\n",
            std::str::from_utf8(body).unwrap(),
            body.len()
        );
        assert_eq!(
            signed_part(signed.as_bytes(), &key.verifying_key()),
            Some(body.as_slice())
        );
        let other = SigningKey::from_bytes(&[9; 32]).verifying_key();
        assert_eq!(signed_part(signed.as_bytes(), &other), None);
        assert_eq!(signed_part(body, &key.verifying_key()), None);
        for altered in [
            format!("{signed}extra"),
            signed.replace("<!--", "gap<!--"),
            signed.replace("\nlength:", "\nlength: 1\nlength:"),
            signed.replace("==\n", "==ignored\n"),
            signed.replace("length: ", "length: 0"),
            signed.trim_end().to_owned(),
        ] {
            assert_eq!(signed_part(altered.as_bytes(), &key.verifying_key()), None);
        }
        assert!(public_key(LEGACY_PUBLIC_KEY).is_some());
        assert!(public_key(&format!("{LEGACY_PUBLIC_KEY}extra")).is_none());
    }

    #[test]
    fn published_feeds_preserve_the_installed_signer_across_channels() {
        use UpdateChannel::{Beta, Stable};
        let current = public_key("PNSBtPPEuRhGgfXBl75FPBbFoCgkQ5vDm1utBoujopI=").unwrap();
        let legacy = public_key(LEGACY_PUBLIC_KEY).unwrap();
        let maintenance = include_bytes!("../../../release/tests/appcasts/0.0.11.xml");
        let old_beta = include_bytes!("../../../release/tests/appcasts/0.1.0-beta.3.xml");
        let beta = include_bytes!("../../../release/tests/appcasts/0.1.0-beta.7.xml");
        let unified = public_key("3ZWAp++Np9Qj5apzpxY0nh2DL6SgGGo65rxg5t5tJeg=").unwrap();
        let classify = |feed: &'static [u8], key, channel| {
            verify_appcast(feed, key, channel, "macos", "arm64", None)
        };
        assert_eq!(
            classify(maintenance, &legacy, Stable).unwrap().version,
            "0.0.11"
        );
        assert_eq!(
            classify(old_beta, &legacy, Beta).unwrap().version,
            "0.1.0-beta.3"
        );
        assert_eq!(
            classify(beta, &current, Beta).unwrap().version,
            "0.1.0-beta.7"
        );
        for (feed, other) in [
            (maintenance.as_slice(), &current),
            (old_beta.as_slice(), &current),
            (beta.as_slice(), &legacy),
        ] {
            for channel in [Stable, Beta] {
                for key in [other, &unified] {
                    assert_eq!(classify(feed, key, channel), Err(Failure::UpdateSignature));
                }
            }
        }
        assert_eq!(classify(beta, &current, Stable), Err(Failure::Invalid));
        assert_eq!(
            verify_appcast(beta, &current, Beta, "macos", "x86_64", None),
            Err(Failure::Invalid)
        );
    }
}

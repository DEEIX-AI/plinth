//! Shared appcast verification and update-channel helpers across desktop updaters.

use crate::web::Failure;
use ed25519_dalek::VerifyingKey;
use plinth_config::UpdateChannel;
pub use plinth_update::{public_key, signed_part};

/// XML namespace for Sparkle elements and attributes inside appcast feeds.
pub const SPARKLE_NS: &str = "http://www.andymatuschak.org/xml-namespaces/sparkle";

/// Ed25519 public key embedded in legacy `0.0.8`–`0.0.11` stable clients.
///
/// Used strictly for read-only authenticity checks when a `currentKey` beta client checks the
/// `Stable` feed while `0.0.x` is still `Latest`, so users see a manual download prompt instead
/// of a signature error. Never used to automatically download or install binaries.
pub const LEGACY_PUBLIC_KEY: &str = "vlC31KFoASByCFI3dyI8DYNW1nWaIbmhBEl4U6TQavU=";

/// Resolves the channel a build can actually check without silently falling back across channels.
pub fn resolve_available_channel(
    requested: UpdateChannel,
    has_stable: bool,
    has_beta: bool,
) -> Option<UpdateChannel> {
    match (has_stable, has_beta) {
        (true, true) => Some(requested),
        (true, false) => Some(UpdateChannel::Stable),
        (false, true) => Some(UpdateChannel::Beta),
        (false, false) => None,
    }
}

/// Only the shipped B builds had a read-only fallback to the A stable channel.
/// In particular a C release candidate must reject A exactly like any other wrong key.
pub fn allows_legacy_stable_feed(current_version: &str, channel: UpdateChannel) -> bool {
    channel == UpdateChannel::Stable
        && matches!(
            current_version,
            "0.1.0-beta.4" | "0.1.0-beta.5" | "0.1.0-beta.6" | "0.1.0-beta.7"
        )
}

/// A `LEGACY_PUBLIC_KEY`-signed feed may only advertise `0.0.x` maintenance releases.
pub fn is_legacy_0_0_stable(candidate: &str) -> bool {
    candidate
        .strip_prefix("0.0.")
        .is_some_and(|patch| patch.parse::<u64>().is_ok_and(|n| n.to_string() == patch))
}

/// Returns whether installing `candidate` over `current` lowers the `SemVer` core version.
///
/// Sparkle's out-of-process `Autoupdate` helper refuses core-version downgrades with
/// `SUDowngradeError` (4006), whereas promoting e.g. `0.1.0-beta.7` -> `0.1.0` keeps the same
/// core version and installs normally.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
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

/// A verified rollback notice never exposes its URL or enclosure to the installer.
pub enum VerifiedFeed<'a> {
    Installable(&'a str),
    ManualRollback(String),
}

/// A failed mirror must not hide a signature failure from another mirror.
pub fn remember_failure(reason: &mut Option<Failure>, failure: Failure) {
    if reason.is_none() || failure == Failure::UpdateSignature {
        *reason = Some(failure);
    }
}

/// Use the installed key for all packages. Only a pre-graduation Beta checking Stable
/// can additionally display a legacy maintenance version, even if a mirror returns first.
pub fn verify_appcast<'a>(
    bytes: &'a [u8],
    key: &VerifyingKey,
    current: &str,
    channel: UpdateChannel,
    os: &str,
    arch: &str,
) -> Result<VerifiedFeed<'a>, Failure> {
    if !bytes.windows(4).any(|w| w == b"<rss") {
        return Err(Failure::Invalid);
    }
    let parse = |body: &'a [u8]| {
        let xml = std::str::from_utf8(body).map_err(|_| Failure::Invalid)?;
        let version = highest_appcast_version(xml, os, arch).ok_or(Failure::Invalid)?;
        Ok((xml, version))
    };
    if let Some(body) = signed_part(bytes, key) {
        let (xml, version) = parse(body)?;
        if channel == UpdateChannel::Stable
            && UpdateChannel::for_version(&version) != UpdateChannel::Stable
        {
            return Err(Failure::Invalid);
        }
        return Ok(VerifiedFeed::Installable(xml));
    }
    if allows_legacy_stable_feed(current, channel)
        && let Some(legacy) = public_key(LEGACY_PUBLIC_KEY).filter(|legacy| legacy != key)
        && let Some(body) = signed_part(bytes, &legacy)
    {
        let (_, version) = parse(body)?;
        if is_legacy_0_0_stable(&version) {
            return Ok(VerifiedFeed::ManualRollback(version));
        }
    }
    Err(Failure::UpdateSignature)
}

/// Returns the highest version present in `xml` with an `<enclosure>` matching `os` and `arch`.
pub fn highest_appcast_version(xml: &str, os: &str, arch: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    if !doc.root_element().has_tag_name("rss") {
        return None;
    }
    doc.descendants()
        .filter(|node| node.has_tag_name("item"))
        .filter_map(|node| {
            let has_match = node.children().any(|c| {
                c.has_tag_name("enclosure")
                    && c.attribute((SPARKLE_NS, "os")) == Some(os)
                    && c.attribute("arch") == Some(arch)
            });
            if !has_match {
                return None;
            }
            let text = |name: &str| {
                node.children()
                    .find(|c| c.has_tag_name((SPARKLE_NS, name)))
                    .and_then(|c| c.text())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            };
            let version = text("version");
            let short = text("shortVersionString");
            if version.is_some() && short.is_some() && version != short {
                return None;
            }
            version.or(short).map(str::to_owned)
        })
        .max_by(|a, b| plinth_config::compare_versions(a, b))
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::{Signer, SigningKey};

    use super::*;

    fn encode_base64(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().fold(0u32, |acc, &b| acc << 8 | u32::from(b))
                << (8 * (3 - chunk.len()));
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(char::from(TABLE[(n >> (18 - 6 * i) & 63) as usize]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    #[test]
    fn resolve_available_channel_avoids_silent_cross_channel_fallback_when_both_exist() {
        assert_eq!(
            resolve_available_channel(UpdateChannel::Stable, true, true),
            Some(UpdateChannel::Stable)
        );
        assert_eq!(
            resolve_available_channel(UpdateChannel::Beta, true, true),
            Some(UpdateChannel::Beta)
        );
        assert_eq!(
            resolve_available_channel(UpdateChannel::Beta, true, false),
            Some(UpdateChannel::Stable)
        );
        assert_eq!(
            resolve_available_channel(UpdateChannel::Stable, false, true),
            Some(UpdateChannel::Beta)
        );
        assert_eq!(
            resolve_available_channel(UpdateChannel::Stable, false, false),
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
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
             <rss version=\"2.0\" xmlns:sparkle=\"{SPARKLE_NS}\"><channel>\
             <item><sparkle:version>0.0.10</sparkle:version>\
             <enclosure sparkle:os=\"macos\" arch=\"arm64\" length=\"1\" url=\"https://x/10\"/></item>\
             <item><sparkle:shortVersionString>0.0.11</sparkle:shortVersionString>\
             <enclosure sparkle:os=\"macos\" arch=\"arm64\" length=\"1\" url=\"https://x/11\"/></item>\
             <item><sparkle:version>9.9.9</sparkle:version>\
             <enclosure sparkle:os=\"macos\" arch=\"x86_64\" length=\"1\" url=\"https://x/x64\"/></item>\
             <item><sparkle:version>8.8.8</sparkle:version>\
             <enclosure sparkle:os=\"linux\" arch=\"arm64\" length=\"1\" url=\"https://x/linux\"/></item>\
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
        let sig = encode_base64(&key.sign(body).to_bytes());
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
    fn published_feeds_preserve_the_installed_signer_and_limit_rollback_to_a_notice() {
        use UpdateChannel::{Beta, Stable};
        let current = public_key("PNSBtPPEuRhGgfXBl75FPBbFoCgkQ5vDm1utBoujopI=").unwrap();
        let legacy = public_key(LEGACY_PUBLIC_KEY).unwrap();
        let maintenance = include_bytes!("../../../release/common/fixtures/appcasts/0.0.11.xml");
        let old_beta = include_bytes!("../../../release/common/fixtures/appcasts/0.1.0-beta.3.xml");
        let beta = include_bytes!("../../../release/common/fixtures/appcasts/0.1.0-beta.7.xml");
        let classify = |feed: &'static [u8], key, version, channel| {
            verify_appcast(feed, key, version, channel, "macos", "arm64")
        };
        assert!(matches!(
            classify(maintenance, &legacy, "0.0.8", Stable),
            Ok(VerifiedFeed::Installable(_))
        ));
        assert!(matches!(
            classify(beta, &current, "0.1.0-beta.4", Beta),
            Ok(VerifiedFeed::Installable(_))
        ));
        assert!(
            matches!(classify(maintenance, &current, "0.1.0-beta.7", Stable),
            Ok(VerifiedFeed::ManualRollback(version)) if version == "0.0.11")
        );
        assert!(matches!(
            classify(maintenance, &current, "0.1.0", Stable),
            Err(Failure::UpdateSignature)
        ));
        for old in [maintenance.as_slice(), beta.as_slice()] {
            let unified = public_key("3ZWAp++Np9Qj5apzpxY0nh2DL6SgGGo65rxg5t5tJeg=").unwrap();
            for channel in [Stable, Beta] {
                assert!(matches!(
                    verify_appcast(old, &unified, "0.1.0-rc.1", channel, "macos", "arm64"),
                    Err(Failure::UpdateSignature)
                ));
            }
        }
        assert!(classify(maintenance, &current, "0.1.0-beta.7", Beta).is_err());
        assert!(classify(old_beta, &current, "0.1.0-beta.7", Stable).is_err());
        assert!(classify(beta, &legacy, "0.1.0-beta.3", Beta).is_err());
        assert!(matches!(
            classify(beta, &current, "0.1.0-beta.4", Stable),
            Err(Failure::Invalid)
        ));
        assert!(verify_appcast(beta, &current, "0.1.0-beta.4", Beta, "macos", "x86_64").is_err());
    }

    #[test]
    fn legacy_stable_fallback_only_applies_to_shipped_betas_and_0_0_x_stable() {
        assert!(allows_legacy_stable_feed(
            "0.1.0-beta.7",
            UpdateChannel::Stable
        ));
        assert!(!allows_legacy_stable_feed(
            "0.1.0-beta.7",
            UpdateChannel::Beta
        ));
        assert!(!allows_legacy_stable_feed("0.1.0", UpdateChannel::Stable));
        assert!(!allows_legacy_stable_feed(
            "0.2.0-beta.1",
            UpdateChannel::Stable
        ));
        assert!(!allows_legacy_stable_feed("0.0.11", UpdateChannel::Stable));

        for invalid in [
            "",
            "garbage",
            "0.0.",
            "0.0.-1",
            "0.0.01",
            "0.0.11+foo",
            "0.0.10.1",
        ] {
            assert!(!is_legacy_0_0_stable(invalid));
        }
        assert!(is_legacy_0_0_stable("0.0.11"));
        assert!(!is_legacy_0_0_stable("0.1.0-alpha.1"));
        assert!(!is_legacy_0_0_stable("0.1.0"));
        assert!(!is_legacy_0_0_stable("0.1.0-beta.7"));
    }
}

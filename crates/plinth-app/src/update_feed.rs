//! Shared appcast verification and update-channel helpers across desktop updaters.

use ed25519_dalek::{Signature, VerifyingKey};
use plinth_config::UpdateChannel;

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

/// Transitional legacy-key fallback is active only while running a `0.1.0-*` prerelease
/// checking the `Stable` channel (auto-sunsets once `VERSION` reaches `0.1.0` or later).
pub fn allows_legacy_stable_feed(current_version: &str, channel: UpdateChannel) -> bool {
    channel == UpdateChannel::Stable
        && UpdateChannel::for_version(current_version) == UpdateChannel::Beta
        && plinth_config::compare_versions(current_version, "0.1.0").is_lt()
}

/// A `LEGACY_PUBLIC_KEY`-signed feed may only advertise `0.0.x` maintenance releases.
pub fn is_legacy_0_0_stable(candidate: &str) -> bool {
    UpdateChannel::for_version(candidate) == UpdateChannel::Stable
        && plinth_config::compare_versions(candidate, "0.1.0-alpha.0").is_lt()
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
    plinth_config::compare_versions_for_channel(current, candidate, channel).is_lt()
}

/// Returns whether a feed channel name denotes the beta track (`beta`, `beta-*`, or `beta_*`).
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn is_beta_channel_name(name: &str) -> bool {
    name.get(..4)
        .is_some_and(|p| p.eq_ignore_ascii_case("beta"))
        && matches!(name.as_bytes().get(4), None | Some(b'-' | b'_'))
}

/// Decodes a standard base64 string, allowing `=` padding and ignoring ASCII whitespace.
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        acc = acc << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Parses a base64-encoded 32-byte Ed25519 public key.
pub fn public_key(base64: &str) -> Option<VerifyingKey> {
    let bytes: [u8; 32] = decode_base64(base64)?.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

/// Verifies the trailing Sparkle signature comment and returns the signed prefix bytes.
pub fn signed_part<'a>(feed: &'a [u8], key: &VerifyingKey) -> Option<&'a [u8]> {
    const MARK: &[u8] = b"<!-- sparkle-signatures:";
    let at = feed.windows(MARK.len()).rposition(|w| w == MARK)?;
    let comment = std::str::from_utf8(&feed[at + MARK.len()..]).ok()?;
    let comment = &comment[..comment.find("-->")?];
    let field = |name: &str| {
        comment
            .lines()
            .filter_map(|line| line.trim().split_once(':'))
            .find(|(k, _)| k.trim() == name)
            .map(|(_, v)| v.trim())
    };
    let signature: [u8; 64] = decode_base64(field("edSignature")?)?.try_into().ok()?;
    let length: usize = field("length")?.parse().ok()?;
    let signed = feed.get(..length).filter(|_| length <= at)?;
    key.verify_strict(signed, &Signature::from_bytes(&signature))
        .ok()
        .map(|()| signed)
}

/// Returns the highest version present in `xml` with an `<enclosure>` matching `os` and `arch`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn highest_appcast_version(xml: &str, os: &str, arch: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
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
            text("shortVersionString")
                .or_else(|| text("version"))
                .map(str::to_owned)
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
        assert!(public_key(LEGACY_PUBLIC_KEY).is_some());
    }

    #[test]
    fn legacy_stable_fallback_sunsets_at_0_1_0_and_only_accepts_0_0_x_stable() {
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

        assert!(is_legacy_0_0_stable("0.0.11"));
        assert!(!is_legacy_0_0_stable("0.1.0-alpha.1"));
        assert!(!is_legacy_0_0_stable("0.1.0"));
        assert!(!is_legacy_0_0_stable("0.1.0-beta.7"));
    }
}

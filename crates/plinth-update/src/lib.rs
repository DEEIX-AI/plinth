//! Shared appcast routing and verification for native builds and release tooling.

use base64ct::{Base64, Encoding};
use ed25519_dalek::{Signature, VerifyingKey};

/// Existing channel bases are directories. Templates name an asset in that same directory.
pub fn feed_url(base: &str, file: &str) -> String {
    let base = base.trim_end_matches('/');
    if let Some(prefix) = base.strip_suffix("{feed}") {
        format!("{prefix}{file}")
    } else {
        format!("{base}/{file}")
    }
}

/// Read stable mirrors, excluding retired Beta entries even when there is no stable fallback.
pub fn stable_mirrors(channels: &str) -> impl Iterator<Item = (&str, &str)> {
    channels.split_whitespace().filter_map(|pair| {
        let (name, base) = pair.split_once('=')?;
        let base = base.trim_end_matches('/');
        (!name.is_empty() && !is_beta_channel_name(name) && !base.is_empty())
            .then_some((name, base))
    })
}

/// A beta channel is named `beta`, `beta-*` or `beta_*`.
fn is_beta_channel_name(name: &str) -> bool {
    name.get(..4)
        .is_some_and(|p| p.eq_ignore_ascii_case("beta"))
        && matches!(name.as_bytes().get(4), None | Some(b'-' | b'_'))
}

fn decode<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    (Base64::decode(text, &mut bytes).ok()?.len() == N).then_some(bytes)
}

/// Parse a standard base64 Ed25519 verification key.
pub fn public_key(text: &str) -> Option<VerifyingKey> {
    VerifyingKey::from_bytes(&decode(text)?).ok()
}

/// Decode a fixed-length Ed25519 signature, including its required base64 padding.
pub fn signature_bytes(text: &str) -> Option<[u8; 64]> {
    decode(text)
}

/// Verify the exact Sparkle trailer emitted by Plinth. No unsigned gap, extra field or suffix
/// may change what a second parser sees after verification.
pub fn signed_part<'a>(feed: &'a [u8], key: &VerifyingKey) -> Option<&'a [u8]> {
    let (body, trailer) = std::str::from_utf8(feed)
        .ok()?
        .split_once("<!-- sparkle-signatures:\n")?;
    let (signature, length) = trailer
        .strip_prefix("edSignature: ")?
        .strip_suffix("\n-->\n")?
        .split_once("\nlength: ")?;
    if body.is_empty() || length != body.len().to_string() {
        return None;
    }
    let signature = Signature::from_bytes(&signature_bytes(signature)?);
    key.verify_strict(body.as_bytes(), &signature).ok()?;
    Some(body.as_bytes())
}

/// Sparkle XML namespace used by Plinth's signed update feeds.
pub const SPARKLE_NS: &str = "http://www.andymatuschak.org/xml-namespaces/sparkle";

/// appcast 中的一个更新包。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// 版本号，如 `0.1.369`。
    pub version: String,
    /// 下载地址。
    pub url: String,
    /// 文件大小（字节）。
    pub length: u64,
    /// 整个文件的 Ed25519 签名。
    pub signature: [u8; 64],
}

/// Reason a downloaded installer did not match the signed enclosure.
#[derive(Debug, PartialEq, Eq)]
pub enum PayloadError {
    /// The file length differs from the declared size.
    Size,
    /// The installed key does not authenticate the file.
    Signature,
}

impl Item {
    /// Verify the downloaded bytes with the key that verified the feed.
    ///
    /// # Errors
    /// Returns the first length or signature mismatch.
    pub fn verify(&self, bytes: &[u8], key: &VerifyingKey) -> Result<(), PayloadError> {
        if bytes.len() as u64 != self.length {
            return Err(PayloadError::Size);
        }
        key.verify_strict(bytes, &Signature::from_bytes(&self.signature))
            .map_err(|_| PayloadError::Signature)
    }
}

/// Read matching packages from an already authenticated RSS document.
/// Both version fields must agree when present. Filter installer type before ranking versions.
pub fn appcast_items<'a>(
    doc: &'a roxmltree::Document<'_>,
    os: &'a str,
    arch: &'a str,
    installer: Option<&'a str>,
) -> impl Iterator<Item = Item> + 'a {
    let rss = doc.root_element().has_tag_name("rss");
    doc.descendants()
        .filter(move |node| rss && node.has_tag_name("item"))
        .filter_map(move |node| {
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
            let enclosure = node.children().find(|c| {
                c.has_tag_name("enclosure")
                    && c.attribute((SPARKLE_NS, "os")) == Some(os)
                    && c.attribute("arch") == Some(arch)
                    && installer.is_none_or(|kind| c.attribute("installer") == Some(kind))
            })?;
            Some(Item {
                version: version.or(short)?.to_owned(),
                url: enclosure.attribute("url")?.to_owned(),
                length: enclosure.attribute("length")?.parse().ok()?,
                signature: signature_bytes(enclosure.attribute((SPARKLE_NS, "edSignature"))?)?,
            })
        })
}

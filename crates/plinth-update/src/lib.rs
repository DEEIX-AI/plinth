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

/// A beta channel is named `beta`, `beta-*` or `beta_*`.
pub fn is_beta_channel_name(name: &str) -> bool {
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

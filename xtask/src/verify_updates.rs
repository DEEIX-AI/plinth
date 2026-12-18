//! 核对发布构建生成的 appcast 签名与各平台安装包载荷签名是否一致。

use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, VerifyingKey};

const SPARKLE: &str = "http://www.andymatuschak.org/xml-namespaces/sparkle";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    LinuxX64,
    LinuxArm64,
    WindowsX64,
    WindowsArm64,
}

impl Platform {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "linux-x64" => Ok(Self::LinuxX64),
            "linux-arm64" => Ok(Self::LinuxArm64),
            "windows-x64" => Ok(Self::WindowsX64),
            "windows-arm64" => Ok(Self::WindowsArm64),
            other => Err(format!("不支持的更新校验平台：{other}")),
        }
    }

    fn os(self) -> &'static str {
        match self {
            Self::LinuxX64 | Self::LinuxArm64 => "linux",
            Self::WindowsX64 | Self::WindowsArm64 => "windows",
        }
    }

    fn feed_file(self) -> &'static str {
        match self {
            Self::LinuxX64 => "appcast-linux.xml",
            Self::LinuxArm64 => "appcast-linux-arm64.xml",
            Self::WindowsX64 => "appcast-windows.xml",
            Self::WindowsArm64 => "appcast-windows-arm64.xml",
        }
    }

    fn arch(self) -> &'static str {
        match self {
            Self::LinuxX64 | Self::WindowsX64 => "x86_64",
            Self::LinuxArm64 | Self::WindowsArm64 => "aarch64",
        }
    }

    fn packages(self) -> &'static [(Option<&'static str>, &'static str, &'static str)] {
        match self {
            Self::LinuxX64 => &[(None, "appimage", "linux-x64.AppImage")],
            Self::LinuxArm64 => &[(None, "appimage", "linux-arm64.AppImage")],
            Self::WindowsX64 => &[
                (Some("nsis"), "nsis", "windows-x64-setup.exe"),
                (Some("msi"), "msi", "windows-x64.msi"),
            ],
            Self::WindowsArm64 => &[
                (Some("nsis"), "nsis", "windows-arm64-setup.exe"),
                (Some("msi"), "msi", "windows-arm64.msi"),
            ],
        }
    }
}

/// 解析 CLI 参数并校验指定平台的签名 appcast 与安装包。
///
/// # Errors
///
/// 参数有误、`PLINTH_UPDATE_PUBLIC_KEY` 缺失或无效、文件读取失败、XML 或签名不匹配时返回错误。
pub fn run(args: &[String]) -> Result<(), String> {
    let mut platform = None;
    let mut bundle = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--platform" => {
                let value = iter.next().ok_or("--platform 后面要跟平台名称")?;
                platform = Some(Platform::parse(value)?);
            }
            "--bundle" => {
                let value = iter.next().ok_or("--bundle 后面要跟目录路径")?;
                bundle = Some(PathBuf::from(value));
            }
            other => return Err(format!("verify-updates 不认识参数 {other}")),
        }
    }
    let platform = platform.ok_or(
        "verify-updates 需要 --platform <linux-x64|linux-arm64|windows-x64|windows-arm64>",
    )?;
    let bundle = bundle.ok_or("verify-updates 需要 --bundle <目录>")?;
    let encoded = std::env::var("PLINTH_UPDATE_PUBLIC_KEY")
        .map_err(|_| "未设置环境变量 PLINTH_UPDATE_PUBLIC_KEY".to_owned())?;
    verify_bundle(platform, &bundle, &encoded, plinth_version::VERSION)
}

/// 核对 `bundle` 目录下指定平台的 appcast 与对应更新包，确认版本号、文件长度及 Ed25519 签名全部匹配。
///
/// # Errors
///
/// 公钥无效、appcast 签名失败、XML 缺少对应条目或载荷长度/签名不匹配时返回错误描述。
pub fn verify_bundle(
    platform: Platform,
    bundle: &Path,
    encoded_public_key: &str,
    expected_version: &str,
) -> Result<(), String> {
    let key = parse_public_key(encoded_public_key)
        .ok_or("PLINTH_UPDATE_PUBLIC_KEY 不是有效的 Ed25519 公钥")?;
    let feed_path = bundle.join("updates").join(platform.feed_file());
    let feed_bytes =
        std::fs::read(&feed_path).map_err(|e| format!("无法读取 {}：{e}", feed_path.display()))?;
    let signed = signed_part(&feed_bytes, &key)
        .ok_or_else(|| format!("{} 的 appcast 签名校验失败", feed_path.display()))?;
    let xml = std::str::from_utf8(signed)
        .map_err(|e| format!("{} 不是有效的 UTF-8：{e}", feed_path.display()))?;
    let doc = roxmltree::Document::parse(xml)
        .map_err(|e| format!("无法解析 {}：{e}", feed_path.display()))?;

    for &(installer, directory, suffix) in platform.packages() {
        let item = newest_for_installer(&doc, platform.os(), platform.arch(), installer)
            .ok_or_else(|| {
                format!(
                    "{} 中找不到 os={} arch={} installer={:?} 的更新条目",
                    feed_path.display(),
                    platform.os(),
                    platform.arch(),
                    installer
                )
            })?;
        if item.version != expected_version {
            return Err(format!(
                "appcast 版本 {} 与预期版本 {expected_version} 不符",
                item.version
            ));
        }
        let name = format!("Plinth-{expected_version}-{suffix}");
        let payload_path = bundle.join(directory).join(name);
        let payload = std::fs::read(&payload_path)
            .map_err(|e| format!("无法读取 {}：{e}", payload_path.display()))?;
        verify_payload(&item, &payload, &key)
            .map_err(|e| format!("{} 校验失败：{e}", payload_path.display()))?;
    }
    Ok(())
}

struct Item {
    version: String,
    length: u64,
    signature: [u8; 64],
}

fn parse_public_key(base64: &str) -> Option<VerifyingKey> {
    let bytes: [u8; 32] = decode_base64(base64)?.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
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

fn signed_part<'a>(feed: &'a [u8], key: &VerifyingKey) -> Option<&'a [u8]> {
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

fn newest_for_installer(
    doc: &roxmltree::Document<'_>,
    os: &str,
    arch: &str,
    installer: Option<&str>,
) -> Option<Item> {
    let items = doc.descendants().filter(|n| n.has_tag_name("item"));
    let parsed = items.filter_map(|node| {
        let text = |name: &str| {
            node.children()
                .find(|c| c.has_tag_name((SPARKLE, name)))
                .and_then(|c| c.text())
                .map(str::trim)
        };
        let version = text("shortVersionString").or_else(|| text("version"))?;
        let enclosure = node.children().find(|c| {
            c.has_tag_name("enclosure")
                && c.attribute((SPARKLE, "os")) == Some(os)
                && c.attribute("arch") == Some(arch)
                && installer.is_none_or(|kind| c.attribute("installer") == Some(kind))
        })?;
        let signature = enclosure.attribute((SPARKLE, "edSignature"))?;
        Some(Item {
            version: version.to_owned(),
            length: enclosure.attribute("length")?.parse().ok()?,
            signature: decode_base64(signature)?.try_into().ok()?,
        })
    });
    parsed.max_by(|a, b| plinth_config::compare_versions(&a.version, &b.version))
}

fn verify_payload(item: &Item, bytes: &[u8], key: &VerifyingKey) -> Result<(), String> {
    if bytes.len() as u64 != item.length {
        return Err(format!(
            "大小不对：应为 {} 字节，实际 {} 字节",
            item.length,
            bytes.len()
        ));
    }
    key.verify_strict(bytes, &Signature::from_bytes(&item.signature))
        .map_err(|_| "签名不对".to_owned())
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

    fn sign_feed(xml: &str, key: &SigningKey) -> String {
        let sig = encode_base64(&key.sign(xml.as_bytes()).to_bytes());
        format!(
            "{xml}<!-- sparkle-signatures:\nedSignature: {sig}\nlength: {}\n-->\n",
            xml.len()
        )
    }

    #[test]
    fn verify_bundle_accepts_valid_linux_and_windows_appcasts_and_rejects_tampering() {
        let dir =
            std::env::temp_dir().join(format!("plinth-verify-updates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("updates")).unwrap();
        std::fs::create_dir_all(dir.join("appimage")).unwrap();
        std::fs::create_dir_all(dir.join("nsis")).unwrap();
        std::fs::create_dir_all(dir.join("msi")).unwrap();

        let key = SigningKey::from_bytes(&[9; 32]);
        let pub_b64 = encode_base64(key.verifying_key().as_bytes());
        let ver = "1.2.3";

        let appimage = b"fake-appimage-bytes";
        std::fs::write(
            dir.join(format!("appimage/Plinth-{ver}-linux-x64.AppImage")),
            appimage,
        )
        .unwrap();
        let linux_xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <rss version=\"2.0\" xmlns:sparkle=\"{SPARKLE}\"><channel><title>plinth</title>\
             <item><title>{ver}</title><sparkle:version>{ver}</sparkle:version>\
             <sparkle:shortVersionString>{ver}</sparkle:shortVersionString>\
             <enclosure url=\"https://example.com/a\" length=\"{}\" \
             type=\"application/octet-stream\" sparkle:os=\"linux\" arch=\"x86_64\" \
             sparkle:edSignature=\"{}\"/></item></channel></rss>\n",
            appimage.len(),
            encode_base64(&key.sign(appimage).to_bytes())
        );
        std::fs::write(
            dir.join("updates/appcast-linux.xml"),
            sign_feed(&linux_xml, &key),
        )
        .unwrap();
        verify_bundle(Platform::LinuxX64, &dir, &pub_b64, ver).unwrap();

        let nsis = b"fake-nsis";
        let msi = b"fake-msi-bytes";
        std::fs::write(
            dir.join(format!("nsis/Plinth-{ver}-windows-x64-setup.exe")),
            nsis,
        )
        .unwrap();
        std::fs::write(dir.join(format!("msi/Plinth-{ver}-windows-x64.msi")), msi).unwrap();
        let win_xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <rss version=\"2.0\" xmlns:sparkle=\"{SPARKLE}\"><channel><title>plinth</title>\
             <item><title>{ver}</title><sparkle:version>{ver}</sparkle:version>\
             <sparkle:shortVersionString>{ver}</sparkle:shortVersionString>\
             <enclosure url=\"https://example.com/n\" length=\"{}\" \
             type=\"application/octet-stream\" sparkle:os=\"windows\" arch=\"x86_64\" \
             installer=\"nsis\" sparkle:edSignature=\"{}\"/></item>\
             <item><title>{ver}</title><sparkle:version>{ver}</sparkle:version>\
             <sparkle:shortVersionString>{ver}</sparkle:shortVersionString>\
             <enclosure url=\"https://example.com/m\" length=\"{}\" \
             type=\"application/octet-stream\" sparkle:os=\"windows\" arch=\"x86_64\" \
             installer=\"msi\" sparkle:edSignature=\"{}\"/></item></channel></rss>\n",
            nsis.len(),
            encode_base64(&key.sign(nsis).to_bytes()),
            msi.len(),
            encode_base64(&key.sign(msi).to_bytes()),
        );
        std::fs::write(
            dir.join("updates/appcast-windows.xml"),
            sign_feed(&win_xml, &key),
        )
        .unwrap();
        verify_bundle(Platform::WindowsX64, &dir, &pub_b64, ver).unwrap();

        let arm_appimage = b"fake-arm64-appimage";
        std::fs::write(
            dir.join(format!("appimage/Plinth-{ver}-linux-arm64.AppImage")),
            arm_appimage,
        )
        .unwrap();
        let linux_arm_xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <rss version=\"2.0\" xmlns:sparkle=\"{SPARKLE}\"><channel><title>plinth</title>\
             <item><title>{ver}</title><sparkle:version>{ver}</sparkle:version>\
             <sparkle:shortVersionString>{ver}</sparkle:shortVersionString>\
             <enclosure url=\"https://example.com/la\" length=\"{}\" \
             type=\"application/octet-stream\" sparkle:os=\"linux\" arch=\"aarch64\" \
             sparkle:edSignature=\"{}\"/></item></channel></rss>\n",
            arm_appimage.len(),
            encode_base64(&key.sign(arm_appimage).to_bytes())
        );
        std::fs::write(
            dir.join("updates/appcast-linux-arm64.xml"),
            sign_feed(&linux_arm_xml, &key),
        )
        .unwrap();
        verify_bundle(Platform::LinuxArm64, &dir, &pub_b64, ver).unwrap();

        let arm_nsis = b"fake-arm64-nsis";
        let arm_msi = b"fake-arm64-msi";
        std::fs::write(
            dir.join(format!("nsis/Plinth-{ver}-windows-arm64-setup.exe")),
            arm_nsis,
        )
        .unwrap();
        std::fs::write(
            dir.join(format!("msi/Plinth-{ver}-windows-arm64.msi")),
            arm_msi,
        )
        .unwrap();
        let win_arm_xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
             <rss version=\"2.0\" xmlns:sparkle=\"{SPARKLE}\"><channel><title>plinth</title>\
             <item><title>{ver}</title><sparkle:version>{ver}</sparkle:version>\
             <sparkle:shortVersionString>{ver}</sparkle:shortVersionString>\
             <enclosure url=\"https://example.com/wn\" length=\"{}\" \
             type=\"application/octet-stream\" sparkle:os=\"windows\" arch=\"aarch64\" \
             installer=\"nsis\" sparkle:edSignature=\"{}\"/></item>\
             <item><title>{ver}</title><sparkle:version>{ver}</sparkle:version>\
             <sparkle:shortVersionString>{ver}</sparkle:shortVersionString>\
             <enclosure url=\"https://example.com/wm\" length=\"{}\" \
             type=\"application/octet-stream\" sparkle:os=\"windows\" arch=\"aarch64\" \
             installer=\"msi\" sparkle:edSignature=\"{}\"/></item></channel></rss>\n",
            arm_nsis.len(),
            encode_base64(&key.sign(arm_nsis).to_bytes()),
            arm_msi.len(),
            encode_base64(&key.sign(arm_msi).to_bytes()),
        );
        std::fs::write(
            dir.join("updates/appcast-windows-arm64.xml"),
            sign_feed(&win_arm_xml, &key),
        )
        .unwrap();
        verify_bundle(Platform::WindowsArm64, &dir, &pub_b64, ver).unwrap();

        // 篡改载荷后校验必须失败。
        std::fs::write(
            dir.join(format!("appimage/Plinth-{ver}-linux-x64.AppImage")),
            b"tampered-bytes!!!!!",
        )
        .unwrap();
        assert!(verify_bundle(Platform::LinuxX64, &dir, &pub_b64, ver).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! 应用内更新的测试：通道列表、appcast 的读取、版本比较，以及下载、核对和替换（用 `file://`
//! 地址，不连网）。

use ed25519_dalek::{Signer, SigningKey};

use super::*;
use base64ct::{Base64, Encoding};
use plinth_update::{SPARKLE_NS as SPARKLE, signed_part};

/// 测试用的签名密钥。
fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}

fn newest_for_installer(xml: &str, arch: &str, installer: Option<&str>) -> Option<Item> {
    crate::update_feed::newest_for_installer(xml, platform::OS, arch, installer)
}

fn newest(xml: &str, arch: &str) -> Option<Item> {
    newest_for_installer(xml, arch, None)
}

/// 一项 appcast 条目的 XML。
fn item_xml(version: &str, arch: &str, url: &str, length: usize, signature: &str) -> String {
    format!(
        "<item><title>{version}</title><sparkle:version>{version}</sparkle:version>\
         <sparkle:shortVersionString>{version}</sparkle:shortVersionString>\
         <enclosure url=\"{url}\" length=\"{length}\" type=\"application/octet-stream\" \
         sparkle:os=\"{os}\" arch=\"{arch}\" sparkle:edSignature=\"{signature}\"/></item>",
        os = platform::OS,
    )
}

/// `path` 的 `file://` 地址：Windows 上为 `file:///C:/…`。
pub(super) fn file_url(path: &Path) -> String {
    let path = path.display().to_string().replace('\\', "/");
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

/// 整个 appcast。
fn appcast(items: &[String]) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<rss version=\"2.0\" \
         xmlns:sparkle=\"{SPARKLE}\"><channel><title>plinth</title>{}</channel></rss>\n",
        items.concat()
    )
}

/// 在 `feed` 末尾加上 Sparkle 格式的签名注释，用 `key` 签。
fn sign_feed(feed: &str, key: &SigningKey) -> String {
    let signature = Base64::encode_string(&key.sign(feed.as_bytes()).to_bytes());
    format!(
        "{feed}<!-- sparkle-signatures:\nedSignature: {signature}\nlength: {}\n-->\n",
        feed.len()
    )
}

#[test]
fn installed_channel_templates_resolve_separate_stable_feeds() {
    let feeds =
        parse_feeds("stable=https://example.org/unified-{feed} beta=https://example.org/beta");
    assert_eq!(
        feeds.stable,
        [format!("https://example.org/unified-{FEED_FILE}")]
    );
    assert_eq!(
        feeds.beta,
        [format!("https://example.org/beta/{FEED_FILE}")]
    );
    let legacy = parse_feeds("stable=https://example.org/");
    assert_eq!(legacy.stable, [format!("https://example.org/{FEED_FILE}")]);
    assert!(legacy.beta.is_empty());
}

#[test]
fn the_newest_item_for_this_architecture_wins() {
    let sig = Base64::encode_string(&[1; 64]);
    let xml = appcast(&[
        item_xml("0.1.9", "x86_64", "https://x/9", 10, &sig),
        item_xml("0.1.10", "x86_64", "https://x/10", 20, &sig),
        item_xml("0.2.0", "aarch64", "https://x/a", 30, &sig),
    ]);
    let item = newest(&xml, "x86_64").unwrap();
    assert_eq!(
        (item.version.as_str(), item.url.as_str(), item.length),
        ("0.1.10", "https://x/10", 20)
    );
    assert_eq!(item.signature, [1; 64]);
    assert_eq!(newest(&xml, "aarch64").unwrap().version, "0.2.0");
    assert_eq!(newest(&xml, "riscv64"), None);
    // 签名长度不对、没有 `sparkle:os`、不是 XML：都不算。
    let short = appcast(&[item_xml(
        "1.0.0",
        "x86_64",
        "https://x",
        1,
        &Base64::encode_string(&[1; 8]),
    )]);
    assert_eq!(newest(&short, "x86_64"), None);
    let mac = appcast(&[item_xml("1.0.0", "x86_64", "https://x", 1, &sig)
        .replace(&format!(" sparkle:os=\"{}\"", platform::OS), "")]);
    assert_eq!(newest(&mac, "x86_64"), None);
    assert_eq!(newest("not xml", "x86_64"), None);
    let conflict = appcast(&[item_xml("1.0.0", "x86_64", "https://x", 1, &sig)
        .replace("<sparkle:version>1.0.0", "<sparkle:version>2.0.0")]);
    assert_eq!(newest(&conflict, "x86_64"), None);
    assert_eq!(newest(&xml.replace("rss", "not-rss"), "x86_64"), None);
}

#[test]
fn installation_type_selects_its_own_payload() {
    let sig = Base64::encode_string(&[1; 64]);
    let tagged = |version, kind, url| {
        item_xml(version, "x86_64", url, 42, &sig)
            .replace(" arch=", &format!(" installer=\"{kind}\" arch="))
    };
    let xml = appcast(&[
        tagged("1.2.3-beta.4", "nsis", "https://x/nsis-beta"),
        tagged("1.2.3", "nsis", "https://x/nsis-stable"),
        tagged("1.2.3", "msi", "https://x/msi"),
        tagged("9.9.9", "unknown", "https://x/unknown"),
    ]);
    assert_eq!(
        newest_for_installer(&xml, "x86_64", Some("nsis"))
            .unwrap()
            .url,
        "https://x/nsis-stable"
    );
    assert_eq!(
        newest_for_installer(&xml, "x86_64", Some("msi"))
            .unwrap()
            .url,
        "https://x/msi"
    );
    assert!(newest_for_installer(&xml, "aarch64", Some("msi")).is_none());
    assert!(newest_for_installer(&xml, "x86_64", Some("inno")).is_none());
}

#[test]
fn msi_channel_switch_cannot_reinstall_the_shared_winc_family() {
    let sig = Base64::encode_string(&[1; 64]);
    let tagged = |version, kind| {
        item_xml(version, "x86_64", "https://x/setup", 42, &sig)
            .replace(" arch=", &format!(" installer=\"{kind}\" arch="))
    };
    for version in ["0.0.7", "0.0.8", "0.1.0-beta.2", "0.1.0-beta.4"] {
        let xml = appcast(&[tagged(version, "msi"), tagged(version, "nsis")]);
        assert!(newest_for_installer(&xml, "x86_64", Some("msi")).is_none());
        assert!(newest_for_installer(&xml, "x86_64", Some("nsis")).is_some());
    }
    for version in ["0.0.9", "0.1.0-beta.5", "0.1.0"] {
        let xml = appcast(&[tagged("0.1.0-beta.4", "msi"), tagged(version, "msi")]);
        let candidate = newest_for_installer(&xml, "x86_64", Some("msi")).unwrap();
        assert_eq!(candidate.version, version);
    }
}

/// 下载签名正确的文件替换原来的 AppImage，保留可执行；签名或大小不对时原文件不动，也不留下
/// 下载到一半的文件。
#[cfg(unix)]
#[test]
fn a_verified_download_replaces_the_appimage() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let appimage = dir.join("plinth.AppImage");
    std::fs::write(&appimage, b"old version").unwrap();
    std::fs::set_permissions(&appimage, std::fs::Permissions::from_mode(0o700)).unwrap();
    let new = dir.join("served.bin");
    let bytes = b"new version, a bit longer".to_vec();
    std::fs::write(&new, &bytes).unwrap();
    let key = signing_key();
    let item = Item {
        version: "9.9.9".into(),
        url: file_url(&new),
        length: bytes.len() as u64,
        signature: key.sign(&bytes).to_bytes(),
    };
    let leftovers = || {
        std::fs::read_dir(dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains(".update-")
            })
            .count()
    };
    // 在旧固定临时路径放置符号链接，验证不会被跟随或覆盖目标文件。
    let decoy = dir.join("decoy.txt");
    std::fs::write(&decoy, b"untouched").unwrap();
    let legacy_part = dir.join(".plinth.AppImage.update");
    std::os::unix::fs::symlink(&decoy, &legacy_part).unwrap();

    // 别的密钥签的、长度不对的：报错，原文件不动。
    let other = SigningKey::from_bytes(&[9; 32]).verifying_key();
    let error = appimage::prepare(&item, &appimage, &other, &|_| {}, &|| true).unwrap_err();
    assert_eq!(error, PackageError::Signature);
    let long = Item {
        length: 999,
        ..item.clone()
    };
    let error =
        appimage::prepare(&long, &appimage, &key.verifying_key(), &|_| {}, &|| true).unwrap_err();
    assert_eq!(error, PackageError::Size);
    let missing = Item {
        url: file_url(&dir.join("missing")),
        ..item.clone()
    };
    assert!(
        appimage::prepare(&missing, &appimage, &key.verifying_key(), &|_| {}, &|| true).is_err()
    );
    assert_eq!(std::fs::read(&appimage).unwrap(), b"old version");
    assert_eq!(leftovers(), 0);

    // 下载期间报告的百分比不超过 100，也不倒退。
    let reported = std::cell::RefCell::new(Vec::new());
    let progress = |state| reported.borrow_mut().push(state);
    let program =
        appimage::prepare(&item, &appimage, &key.verifying_key(), &progress, &|| true).unwrap();
    assert_eq!(std::fs::read(&appimage).unwrap(), b"old version");
    assert_eq!(std::fs::read(&program.stage.path).unwrap(), bytes);
    assert_eq!(program.sha256, plinth_config::sha256_hex(&bytes));
    assert_eq!(appimage::commit(program).unwrap(), appimage);
    let mut states = reported.into_inner();
    assert_eq!(states.pop(), Some(UpdateState::Verifying(item.version)));
    let reported: Vec<_> = states
        .into_iter()
        .map(|state| match state {
            UpdateState::Downloading(_, percent) => percent,
            other => panic!("unexpected state before verification: {other:?}"),
        })
        .collect();
    assert!(reported.windows(2).all(|w| w[0] <= w[1]), "{reported:?}");
    assert!(reported.iter().all(|&p| p <= 100), "{reported:?}");
    assert_eq!(std::fs::read(&appimage).unwrap(), bytes);
    assert_eq!(std::fs::read(&decoy).unwrap(), b"untouched");
    let mode = std::fs::metadata(&appimage).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700, "{mode:o}");
    assert_eq!(leftovers(), 0);
}

/// appcast 的签名：签的是注释之前的内容；改动内容、换了密钥、没有签名都不认。
#[test]
fn feeds_must_carry_a_matching_signature() {
    let key = signing_key();
    let feed = appcast(&[item_xml(
        "1.0.0",
        "x86_64",
        "https://x",
        1,
        &Base64::encode_string(&[1; 64]),
    )]);
    let signed = sign_feed(&feed, &key);
    let part = signed_part(signed.as_bytes(), &key.verifying_key()).unwrap();
    assert_eq!(part, feed.as_bytes());
    let tampered = signed.replace("1.0.0", "9.0.0");
    assert_eq!(signed_part(tampered.as_bytes(), &key.verifying_key()), None);
    let other = SigningKey::from_bytes(&[9; 32]).verifying_key();
    assert_eq!(signed_part(signed.as_bytes(), &other), None);
    assert_eq!(signed_part(feed.as_bytes(), &key.verifying_key()), None);
}

#[test]
fn channel_aware_update_offering_supports_beta_to_stable_downgrade() {
    use plinth_config::UpdateChannel::{Beta, Stable};

    assert!(offer_update("0.0.8", "0.1.0-beta.3", Stable));
    assert!(!offer_update("0.0.8", "0.1.0", Stable));
    assert!(!offer_update("0.0.8", "0.0.8", Stable));
    assert!(offer_update("0.1.0-beta.3", "0.0.8", Beta));
    assert!(offer_update("0.1.0", "0.1.0-beta.3", Beta));
    assert!(!offer_update("0.1.0-beta.7", "0.1.0-beta.4", Stable));
    for from in [
        "0.0.1",
        "0.0.8",
        "0.0.11",
        "0.1.0-beta.2",
        "0.1.0-beta.3",
        "0.1.0-beta.7",
    ] {
        assert!(offer_update("0.1.0", from, Stable));
    }
    assert!(!offer_update("0.1.0", "0.1.0", Stable));
    assert!(offer_update("0.1.1", "0.1.0", Stable));
    assert!(!offer_update("0.1.0-beta.2", "0.1.0-beta.3", Beta));
}

fn update_item(version: &str) -> Item {
    Item {
        version: version.into(),
        url: "https://example.com/pkg".into(),
        length: 1,
        signature: [0; 64],
    }
}

#[test]
fn only_scheduled_installable_upgrades_prepare_silently() {
    let current = "0.1.0";
    let newer = "0.1.1";
    assert!(prepare_automatically(
        Delivery::Install,
        false,
        newer,
        current
    ));
    assert!(!prepare_automatically(
        Delivery::Install,
        true,
        newer,
        current
    ));
    assert!(!prepare_automatically(
        Delivery::Install,
        false,
        "0.1.0",
        "0.2.0-beta.3"
    ));
    for delivery in [Delivery::Pacman, Delivery::Scoop, Delivery::Download] {
        assert!(!prepare_automatically(delivery, false, newer, current));
    }
}

#[test]
fn effective_delivery_routes_beta_pkg_managers_to_download() {
    let beta = update_item("0.1.0-beta.7");
    let stable = update_item("0.1.0");
    assert_eq!(
        effective_delivery(Delivery::Install, Some(&stable)),
        Delivery::Install
    );
    assert_eq!(
        effective_delivery(Delivery::Scoop, Some(&beta)),
        Delivery::Download
    );
    assert_eq!(
        effective_delivery(Delivery::Pacman, Some(&beta)),
        Delivery::Download
    );
    assert_eq!(
        effective_delivery(Delivery::Scoop, Some(&stable)),
        Delivery::Scoop
    );
    assert_eq!(
        effective_delivery(Delivery::Pacman, Some(&stable)),
        Delivery::Pacman
    );
    assert_eq!(
        effective_delivery(Delivery::Install, Some(&beta)),
        Delivery::Install
    );
    assert_eq!(effective_delivery(Delivery::Scoop, None), Delivery::Scoop);
}

#[cfg(unix)]
#[test]
fn staged_appimage_waits_for_commit_and_discards_cleanly() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let appimage = dir.join("plinth.AppImage");
    std::fs::write(&appimage, b"old version").unwrap();
    let new = dir.join("served.bin");
    let bytes = b"staged new version".to_vec();
    std::fs::write(&new, &bytes).unwrap();
    let key = signing_key();
    let item = Item {
        version: "9.9.9".into(),
        url: file_url(&new),
        length: bytes.len() as u64,
        signature: key.sign(&bytes).to_bytes(),
    };
    let leftovers = || {
        std::fs::read_dir(dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains(".update-")
            })
            .count()
    };

    // 1. Staged prepare leaves original AppImage untouched until commit().
    let prepared =
        appimage::prepare(&item, &appimage, &key.verifying_key(), &|_| {}, &|| true).unwrap();
    assert!(prepared.stage.path.is_file());
    assert_eq!(std::fs::read(&appimage).unwrap(), b"old version");
    assert_eq!(leftovers(), 1);
    drop(prepared);
    assert_eq!(leftovers(), 0);
    assert_eq!(std::fs::read(&appimage).unwrap(), b"old version");

    // 2. Tampering with the staged file before commit() aborts cleanly.
    let tampered =
        appimage::prepare(&item, &appimage, &key.verifying_key(), &|_| {}, &|| true).unwrap();
    let staged_path = tampered.stage.path.clone();
    std::fs::write(&staged_path, b"corrupted").unwrap();
    assert_eq!(
        appimage::commit(tampered),
        Err("更新包校验不匹配".to_owned())
    );
    assert_eq!(leftovers(), 0);
    assert_eq!(std::fs::read(&appimage).unwrap(), b"old version");

    // 3. Cancellation flag aborts without leaving staged files.
    assert!(appimage::prepare(&item, &appimage, &key.verifying_key(), &|_| {}, &|| false).is_err());
    assert_eq!(leftovers(), 0);
    assert_eq!(std::fs::read(&appimage).unwrap(), b"old version");

    // A failed rename must release the staging directory without touching the target.
    let mut blocked =
        appimage::prepare(&item, &appimage, &key.verifying_key(), &|_| {}, &|| true).unwrap();
    blocked.path = dir.join("missing-parent").join("app");
    assert!(appimage::commit(blocked).is_err());
    assert_eq!(leftovers(), 0);
    assert_eq!(std::fs::read(&appimage).unwrap(), b"old version");

    // 4. Untampered staged file commits atomically.
    let ready =
        appimage::prepare(&item, &appimage, &key.verifying_key(), &|_| {}, &|| true).unwrap();
    appimage::commit(ready).unwrap();
    assert_eq!(std::fs::read(&appimage).unwrap(), bytes);
    assert_eq!(leftovers(), 0);
}

#[test]
fn update_check_retries_only_within_the_selected_channel() {
    use plinth_config::UpdateChannel::{Beta, Stable};

    let temp = tempfile::tempdir().unwrap();
    let key = signing_key();
    let source = |name: &str, version: &str| {
        let dir = temp.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        let xml = appcast(&[item_xml(
            version,
            std::env::consts::ARCH,
            "https://example.org/app",
            1,
            &Base64::encode_string(&[1; 64]),
        )]);
        std::fs::write(dir.join(FEED_FILE), sign_feed(&xml, &key)).unwrap();
        file_url(&dir)
    };
    let primary = source("stable", "1.0.0");
    let backup = source("backup", "1.0.1");
    let beta = source("beta", "1.1.0-beta.1");
    let feeds = parse_feeds(&format!(
        "stable={primary} stable-github={backup} beta={beta} beta-github={beta}"
    ));
    let version = |channel| {
        check_feeds(feeds.exact(channel), &key.verifying_key(), channel)
            .unwrap()
            .version
    };
    assert_eq!(version(Stable), "1.0.0");
    std::fs::remove_file(temp.path().join("stable").join(FEED_FILE)).unwrap();
    assert_eq!(version(Stable), "1.0.1");
    assert_eq!(version(Beta), "1.1.0-beta.1");
}

#[test]
fn update_check_reports_wrong_signer_separately_from_an_invalid_response() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("appcast.xml");
    let key = signing_key().verifying_key();
    let feed = appcast(&[item_xml(
        "1.0.0",
        std::env::consts::ARCH,
        "https://example.org/app",
        1,
        &Base64::encode_string(&[1; 64]),
    )]);
    std::fs::write(&path, sign_feed(&feed, &SigningKey::from_bytes(&[9; 32]))).unwrap();
    let result = check_feeds(
        &[file_url(&path)],
        &key,
        plinth_config::UpdateChannel::Stable,
    );
    assert!(
        matches!(result, Err(Failure::UpdateSignature)),
        "the signature failure lost its reason"
    );
}

#[test]
fn update_check_does_not_report_latest_for_broken_package_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("appcast.xml");
    let key = signing_key();
    let feed = appcast(&[item_xml(
        "1.0.0",
        std::env::consts::ARCH,
        "https://example.org/app",
        1,
        "bad-signature",
    )]);
    std::fs::write(&path, sign_feed(&feed, &key)).unwrap();
    assert!(matches!(
        check_feeds(
            &[file_url(&path)],
            &key.verifying_key(),
            plinth_config::UpdateChannel::Stable
        ),
        Err(Failure::Invalid)
    ));
}

#[test]
fn update_check_mirror_failures_preserve_signature_reason_without_masking_success() {
    let wrong = || Err(Failure::UpdateSignature);
    let offline = || Err(Failure::Network);
    for results in [[wrong(), offline()], [offline(), wrong()]] {
        assert!(matches!(
            first_verified(results),
            Err(Failure::UpdateSignature)
        ));
    }
    let item = update_item("0.1.0");
    assert_eq!(first_verified([wrong(), Ok(item.clone())]), Ok(item));
}

#[test]
fn update_check_manual_request_joins_background_work_but_not_an_install() {
    let mut app = crate::plinth::Plinth::new(None, None);
    let id = app.add_detached(crate::app::App::new(
        plinth_editor::Editor::default(),
        None,
        crate::bench::Bench::off(),
        plinth_config::Config::default(),
    ));
    let mut work = Work::default();
    let stable = plinth_config::UpdateChannel::Stable;
    work.configure(stable, true);
    assert!(work.begin_check(None));
    let epoch = work.epoch;
    assert!(work.configure(stable, false).is_some());
    assert_ne!(work.epoch, epoch);
    assert!(work.begin_check(None));
    assert!(!work.begin_check(Some(id)));
    assert!(work.configure(stable, false).is_none());
    assert!(!work.begin_check(None));
    assert!(matches!(work.activity, Activity::Checking(Some(owner)) if owner == id));
    work.activity = Activity::Preparing;
    assert!(work.configure(stable, false).is_none());
    assert!(!work.begin_check(Some(id)));
    assert!(matches!(work.activity, Activity::Preparing));
}

#[test]
fn update_channel_switch_rejects_late_success_and_failure_without_resetting_new_work() {
    use plinth_config::UpdateChannel::{Beta, Stable};

    let mut work = Work {
        channel: Some(Beta),
        activity: Activity::Preparing,
        ..Work::default()
    };
    let epoch = work.epoch;
    let root = tempfile::tempdir().unwrap();
    let package = Prepared {
        #[cfg(unix)]
        path: "test".into(),
        stage: staging::Stage::new(root.path(), "plinth-setup.exe").unwrap(),
        sha256: String::new(),
    };
    let path = package.stage.path.clone();
    assert!(work.configure(Beta, true).is_none());
    assert!(work.configure(Stable, true).is_some());
    assert!(work.configure(Beta, true).is_some());
    assert!(work.begin_check(None));

    let discarded = work.finish_preparation(epoch, "0.1.0".into(), Ok(package), |_| {
        panic!("stale restart")
    });
    assert_eq!(discarded.unwrap().stage.path.as_path(), path);
    assert!(
        work.finish_preparation(
            epoch,
            "0.1.0".into(),
            Err(PackageError::Signature),
            |_| panic!("stale failure")
        )
        .is_none()
    );
    assert!(work.ready.is_none());
    assert!(matches!(work.activity, Activity::Checking(None)));
}

#[test]
fn update_restart_requires_a_verified_package_from_this_channel() {
    use plinth_config::UpdateChannel::{Beta, Stable};

    let mut work = Work {
        channel: Some(Beta),
        item: Some(update_item("0.1.0")),
        activity: Activity::Preparing,
        ..Work::default()
    };
    let mut states = Vec::new();
    let root = tempfile::tempdir().unwrap();
    let package = Prepared {
        #[cfg(unix)]
        path: "test".into(),
        stage: staging::Stage::new(root.path(), "plinth-setup.exe").unwrap(),
        sha256: String::new(),
    };
    work.finish_preparation(
        work.epoch,
        "0.1.0".into(),
        Err(PackageError::Signature),
        |state| states.push(state),
    );
    assert_eq!(
        states,
        [UpdateState::PrepareFailed(PackageError::Signature)]
    );
    assert!(work.ready.is_none());
    let path = package.stage.path.clone();
    assert!(matches!(work.activity, Activity::Idle));

    work.activity = Activity::Preparing;
    work.finish_preparation(work.epoch, "0.1.0".into(), Ok(package), |state| {
        states.push(state)
    });
    assert_eq!(states.last(), Some(&UpdateState::Ready("0.1.0".into())));
    assert_eq!(work.ready.as_ref().unwrap().stage.path, path);
    assert!(work.ready_for("0.1.0"));
    assert!(!work.ready_for("0.1.1"));
    assert!(!work.begin_check(None));
    assert_eq!(
        work.configure(Stable, true)
            .unwrap()
            .ready
            .unwrap()
            .stage
            .path,
        path
    );
    assert!(!work.ready_for("0.1.0"));
    assert!(work.ready.is_none());
    assert!(work.begin_check(None));
}

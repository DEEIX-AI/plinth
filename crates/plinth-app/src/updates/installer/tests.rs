//! `installer` 的测试：区分安装版与便携版的标记，校验通过的安装包保留到退出时使用。

use ed25519_dalek::{Signer, SigningKey};

use super::super::tests::file_url;
use super::*;

/// 验证通过后安装包留在目录中，签名不对时删除整个目录。
#[test]
fn a_verified_installer_is_kept_for_exit() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("update");
    std::fs::create_dir(&dir).unwrap();
    let served = root.path().join("served.exe");
    let bytes = b"new installer".to_vec();
    std::fs::write(&served, &bytes).unwrap();
    let key = SigningKey::from_bytes(&[7; 32]);
    let item = Item {
        version: "9.9.9".into(),
        url: file_url(&served),
        length: bytes.len() as u64,
        signature: key.sign(&bytes).to_bytes(),
    };

    let other = SigningKey::from_bytes(&[9; 32]).verifying_key();
    for (kind, extension) in [(Kind::Nsis, "exe"), (Kind::Msi, "msi")] {
        let error = prepare_in(&dir, &item, &other, kind, &|_| {}, &|| true).unwrap_err();
        assert_eq!(error, PackageError::Signature);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

        let long = Item {
            length: item.length + 1,
            ..item.clone()
        };
        let error =
            prepare_in(&dir, &long, &key.verifying_key(), kind, &|_| {}, &|| true).unwrap_err();
        assert_eq!(error, PackageError::Size);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

        assert!(prepare_in(&dir, &item, &key.verifying_key(), kind, &|_| {}, &|| false).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

        let states = std::cell::RefCell::new(Vec::new());
        let setup = prepare_in(
            &dir,
            &item,
            &key.verifying_key(),
            kind,
            &|state| states.borrow_mut().push(state),
            &|| true,
        )
        .unwrap();
        assert_eq!(
            states.into_inner().last(),
            Some(&UpdateState::Verifying(item.version.clone()))
        );
        assert_eq!(setup.stage.path.extension().unwrap(), extension);
        assert_eq!(std::fs::read(&setup.stage.path).unwrap(), bytes);
        assert_eq!(setup.sha256, plinth_config::sha256_hex(&bytes));
    }
}

#[test]
fn missing_installation_marker_is_not_a_download_error() {
    let root = tempfile::tempdir().unwrap();
    let exe = root.path().join("plinth.exe");
    let item = Item {
        version: "0.1.0".into(),
        url: String::new(),
        length: 1,
        signature: [0; 64],
    };
    let key = SigningKey::from_bytes(&[7; 32]);
    assert_eq!(
        prepare(&item, &exe, &key.verifying_key(), &|_| {}, &|| true).unwrap_err(),
        PackageError::Installation
    );
}

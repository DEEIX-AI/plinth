mod consistency;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::config::SyncConflictPolicy;

use super::credentials::{CredentialStore, SyncCredentials};
use super::e2ee::{
    chacha20_poly1305_open, chacha20_poly1305_seal, decrypt_blob, derive_master_key, encrypt_blob,
    hex_encode, hmac_sha256, pbkdf2_hmac_sha256_vec, sha256_hex, sigv4_headers,
};
use super::engine::{LocalDirStore, sync_workspace};
use super::profiles::{FolderSyncProfile, SyncChannelKind, SyncProfiles};

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(name: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "plinth-sync-test-{name}-{}-{seq}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn sha256_hmac_pbkdf2_and_chacha20_poly1305_match_official_test_vectors() {
    // NIST SHA-256("abc")
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    // RFC 4231 Test Case 2
    assert_eq!(
        hex_encode(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );

    // RFC 6070-style / PBKDF2-HMAC-SHA256 vector ("password", "salt", c=2, dkLen=32)
    assert_eq!(
        hex_encode(&pbkdf2_hmac_sha256_vec(b"password", b"salt", 2, 32)),
        "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
    );

    // RFC 8439 Section 2.8.2 AEAD test vector
    let key: [u8; 32] = [
        0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 0x8c, 0x8d, 0x8e,
        0x8f, 0x90, 0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0x9b, 0x9c, 0x9d,
        0x9e, 0x9f,
    ];
    let nonce: [u8; 12] = [
        0x07, 0x00, 0x00, 0x00, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47,
    ];
    let aad: [u8; 12] = [
        0x50, 0x51, 0x52, 0x53, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7,
    ];
    let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
    let (ct, tag) = chacha20_poly1305_seal(&key, &nonce, &aad, pt);
    assert_eq!(hex_encode(&tag), "1ae10b594f09e26a7e902ecbd0600691");
    assert_eq!(
        chacha20_poly1305_open(&key, &nonce, &aad, &ct, &tag).unwrap(),
        pt
    );

    // 篡改任意密文或标签均应拒绝解密。
    let mut tampered = encrypt_blob(&key, b"Secret Markdown").unwrap();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    assert!(decrypt_blob(&key, &tampered).is_err());

    // SigV4 签名头结构检查。
    let headers = sigv4_headers(
        "PUT",
        "/bucket/objects/abc.enc",
        "",
        "s3.example.com",
        "auto",
        "s3",
        "AKIAEXAMPLE",
        "SECRETKEY",
        b"cipher",
        "20261206T100000Z",
    );
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "Authorization" && v.contains("Signature="))
    );
}

#[test]
fn two_device_e2ee_sync_keeps_remote_opaque_merges_cleanly_and_protects_conflicts() {
    let dir = temp_dir("two-device");
    let dev_a = dir.join("device-a");
    let dev_b = dir.join("device-b");
    let state_a = dir.join("state-a");
    let state_b = dir.join("state-b");
    let remote_dir = dir.join("remote");

    for dir in ["history", "attribution", "cache/baselines"] {
        let path = dev_a.join(".plinth").join(dir);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("legacy.json"), "legacy").unwrap();
    }
    std::fs::create_dir_all(&dev_b).unwrap();
    std::fs::write(dev_a.join("TopSecretNote.md"), "Line 1\nLine 2\nLine 3\n").unwrap();
    std::fs::write(dev_a.join(".plinth/cache/index.bin"), b"CACHE_NOISE").unwrap();
    std::fs::write(dev_a.join(".DS_Store"), b"finder-junk").unwrap();

    let key = derive_master_key("correct horse battery staple", b"plinth-vault");
    let store = LocalDirStore::new(remote_dir.clone());

    // 设备 A 首次上传。
    let s1 = sync_workspace(
        &dev_a,
        &state_a,
        &store,
        Some(&key),
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    assert_eq!(s1.uploaded, 1);

    // 验证远端目录看不到任何明文内容和明文文件名，且未上传 .plinth/cache 与 .DS_Store。
    let mut remote_bytes_dump = Vec::new();
    fn visit(d: &std::path::Path, acc: &mut Vec<u8>) {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            acc.extend_from_slice(p.to_string_lossy().as_bytes());
            if p.is_dir() {
                visit(&p, acc);
            } else {
                acc.extend_from_slice(&std::fs::read(&p).unwrap());
            }
        }
    }
    visit(&remote_dir, &mut remote_bytes_dump);
    let dump_str = String::from_utf8_lossy(&remote_bytes_dump);
    assert!(!dump_str.contains("TopSecretNote"));
    assert!(!dump_str.contains("Line 1"));
    assert!(!dump_str.contains("CACHE_NOISE"));
    assert!(!dump_str.contains("finder-junk"));

    // 设备 B 同步拉取解密。
    let s2 = sync_workspace(
        &dev_b,
        &state_b,
        &store,
        Some(&key),
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    assert_eq!(s2.downloaded, 1);
    assert_eq!(
        std::fs::read_to_string(dev_b.join("TopSecretNote.md")).unwrap(),
        "Line 1\nLine 2\nLine 3\n"
    );

    // 双端同时修改不同段落 -> 先同步 A，再同步 B 自动三方合并。
    std::fs::write(
        dev_a.join("TopSecretNote.md"),
        "Line 1 (from A)\nLine 2\nLine 3\n",
    )
    .unwrap();
    std::fs::write(
        dev_b.join("TopSecretNote.md"),
        "Line 1\nLine 2\nLine 3 (from B)\n",
    )
    .unwrap();
    sync_workspace(
        &dev_a,
        &state_a,
        &store,
        Some(&key),
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    let s_merge = sync_workspace(
        &dev_b,
        &state_b,
        &store,
        Some(&key),
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    assert_eq!(s_merge.merged, 1);
    assert_eq!(s_merge.conflicts, 0);
    assert_eq!(
        std::fs::read_to_string(dev_b.join("TopSecretNote.md")).unwrap(),
        "Line 1 (from A)\nLine 2\nLine 3 (from B)\n"
    );

    // 同步回 A，两边内容完全一致。
    let s_back = sync_workspace(
        &dev_a,
        &state_a,
        &store,
        Some(&key),
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    assert_eq!(s_back.downloaded, 1);
    assert_eq!(
        std::fs::read_to_string(dev_a.join("TopSecretNote.md")).unwrap(),
        "Line 1 (from A)\nLine 2\nLine 3 (from B)\n"
    );

    // 交叉冲突同一行 -> 生成 .sync-conflict-* 副本，绝不丢失任何一边。
    std::fs::write(
        dev_a.join("TopSecretNote.md"),
        "A conflict\nLine 2\nLine 3 (from B)\n",
    )
    .unwrap();
    std::fs::write(
        dev_b.join("TopSecretNote.md"),
        "B conflict\nLine 2\nLine 3 (from B)\n",
    )
    .unwrap();
    sync_workspace(
        &dev_a,
        &state_a,
        &store,
        Some(&key),
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    let s_conflict = sync_workspace(
        &dev_b,
        &state_b,
        &store,
        Some(&key),
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    assert_eq!(s_conflict.conflicts, 1);
    let has_conflict_copy = std::fs::read_dir(&dev_b)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().contains(".sync-conflict-"));
    assert!(has_conflict_copy);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn encrypt_blob_uses_unique_random_nonces() {
    use std::collections::HashSet;

    let key = derive_master_key("correct horse battery staple", b"plinth:vault");
    let mut nonces = HashSet::new();
    for _ in 0..32 {
        let envelope = encrypt_blob(&key, b"same").unwrap();
        let nonce: [u8; 12] = envelope[8..20].try_into().unwrap();
        assert_ne!(nonce, [0u8; 12]);
        assert!(nonces.insert(nonce), "duplicate E2EE nonce generated");
        assert_eq!(decrypt_blob(&key, &envelope).unwrap(), b"same");
    }
}

#[test]
fn sync_manifest_rejects_traversal_paths_and_invalid_blob_hashes() {
    use super::WorkspaceManifest;

    let valid_hash = "0".repeat(64);
    for bad_rel in [
        "../outside.md",
        "notes/../../outside.md",
        "/etc/passwd",
        r"notes\escape.md",
        "C:evil.md",
        ".git/hooks/post-checkout",
        ".plinth/cache/a.json",
        ".plinth/locks/x.lock",
    ] {
        let json = format!(
            r#"{{"version":1,"files":{{{:?}:{{"blobHash":"{valid_hash}","size":1,"modifiedUnix":1}}}}}}"#,
            bad_rel
        );
        assert!(
            WorkspaceManifest::from_json_bytes(json.as_bytes()).is_err(),
            "should reject rel={bad_rel:?}"
        );
    }

    let bad_hash =
        r#"{"version":1,"files":{"ok.md":{"blobHash":"../../evil","size":1,"modifiedUnix":1}}}"#;
    assert!(WorkspaceManifest::from_json_bytes(bad_hash.as_bytes()).is_err());

    let ok_json = format!(
        r#"{{"version":1,"files":{{"notes/a.md":{{"blobHash":"{valid_hash}","size":1,"modifiedUnix":1}}}}}}"#
    );
    assert!(WorkspaceManifest::from_json_bytes(ok_json.as_bytes()).is_ok());
}

#[test]
fn credentials_redacted_debug_permissions_and_profiles_round_trip() {
    let dir = temp_dir("creds");
    let cred_path = dir.join("credentials.json");
    let prof_path = dir.join("sync-profiles.json");
    let folder = dir.join("vault");
    std::fs::create_dir_all(&folder).unwrap();

    let mut store = CredentialStore::default();
    let cred = SyncCredentials {
        token: Some("ghp_super_secret".to_owned()),
        username: Some("alice".to_owned()),
        password: Some("pw123".to_owned()),
        access_key: Some("AKIA123".to_owned()),
        secret_key: Some("SECRET456".to_owned()),
        e2ee_passphrase: Some("master-pass".to_owned()),
    };
    let dbg = format!("{cred:?}");
    assert!(!dbg.contains("ghp_super_secret"));
    assert!(!dbg.contains("SECRET456"));
    assert!(!dbg.contains("master-pass"));
    assert!(dbg.contains("[REDACTED]"));

    store.set(&folder, cred.clone());
    store.save_to(&cred_path).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&cred_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let loaded_creds = CredentialStore::load_from(&cred_path);
    assert_eq!(loaded_creds.get(&folder), Some(&cred));

    let mut profiles = SyncProfiles::default();
    profiles.upsert(FolderSyncProfile {
        folder: folder.clone(),
        channel: SyncChannelKind::S3,
        enabled: true,
        remote_url: "https://r2.example.com".to_owned(),
        bucket_or_repo: "notes".to_owned(),
        prefix_or_branch: "vault/".to_owned(),
        region: "auto".to_owned(),
        e2ee_enabled: true,
        last_synced_unix: Some(1_700_000_000),
    });
    profiles.save_to(&prof_path).unwrap();
    let parsed = SyncProfiles::parse(&std::fs::read_to_string(&prof_path).unwrap());
    assert_eq!(
        parsed.for_folder(&folder).unwrap().channel,
        SyncChannelKind::S3
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sync_preserves_remote_legacy_metadata_without_downloading_objects() {
    use super::{MemoryStore, RemoteStore};
    let store = MemoryStore::default();
    let dir = temp_dir("legacy-metadata");
    let root = dir.join("notes");
    std::fs::create_dir_all(&root).unwrap();
    let manifest = format!(
        r#"{{"version":1,"files":{{".plinth/history/events/legacy.jsonl":{{"blobHash":"{0}","size":42,"modifiedUnix":1}},"nested/.plinth/cache/baselines/old":{{"blobHash":"{0}","size":42,"modifiedUnix":1}}}}}}"#,
        sha256_hex(b"legacy")
    );
    store
        .put_object("manifest.json", manifest.as_bytes(), None)
        .unwrap();
    let result = sync_workspace(
        &root,
        &dir.join("state"),
        &store,
        None,
        SyncConflictPolicy::AutoMerge,
    )
    .unwrap();
    assert_eq!(result.downloaded, 0);
    assert!(!root.join(".plinth").exists());
    assert_eq!(
        store.get_object("manifest.json").unwrap().unwrap().0,
        manifest.as_bytes()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn metadata_conflict_keeps_both_versions_without_extra_project_files() {
    let dir = temp_dir("config-conflict");
    let store = LocalDirStore::new(dir.join("remote"));
    let state = dir.join("state");
    let a = dir.join("a");
    let b = dir.join("b");
    for (root, content) in [(&a, "remote"), (&b, "local")] {
        std::fs::create_dir_all(root.join(".plinth")).unwrap();
        std::fs::write(root.join(".plinth/config.json"), content).unwrap();
    }
    let sync = |root: &std::path::Path| {
        sync_workspace(root, &state, &store, None, SyncConflictPolicy::AlwaysAsk).unwrap()
    };
    assert_eq!(sync(&a).uploaded, 1);
    assert_eq!(sync(&b).conflicts, 1);
    assert_eq!(std::fs::read_dir(b.join(".plinth")).unwrap().count(), 1);
    assert_eq!(
        std::fs::read_to_string(b.join(".plinth/config.json")).unwrap(),
        "remote"
    );
    let folder = std::fs::read_dir(state.join("sync-state"))
        .unwrap()
        .flatten()
        .find(|e| e.path().is_dir())
        .unwrap()
        .path();
    let copy = std::fs::read_dir(folder)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(std::fs::read_to_string(copy).unwrap(), "local");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nested_workspaces_sync_only_shared_metadata() {
    use super::MemoryStore;
    let dir = temp_dir("nested-metadata");
    let a = dir.join("a");
    let b = dir.join("b");
    let metadata = "one/two/.plinth";
    for sub in ["history/events", "attribution", "cache/baselines"] {
        let folder = a.join(metadata).join(sub);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("old"), "legacy").unwrap();
    }
    for name in ["config.json", ".gitignore"] {
        std::fs::write(a.join(metadata).join(name), "shared").unwrap();
    }
    std::fs::create_dir_all(&b).unwrap();
    let store = MemoryStore::default();
    let sync = |root: &std::path::Path| {
        sync_workspace(
            root,
            &dir.join("state"),
            &store,
            None,
            SyncConflictPolicy::AutoMerge,
        )
        .unwrap()
    };
    assert_eq!(sync(&a).uploaded, 2);
    assert_eq!(sync(&b).downloaded, 2);
    assert_eq!(std::fs::read_dir(b.join(metadata)).unwrap().count(), 2);
    assert!(a.join(metadata).join("history/events/old").is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn metadata_cannot_become_a_sync_root() {
    use super::{MemoryStore, RemoteStore};
    let dir = tempfile::tempdir().unwrap();
    let metadata = dir.path().join("project/.Plinth");
    let history = metadata.join("history");
    std::fs::create_dir_all(&history).unwrap();
    std::fs::write(history.join("old.txt"), "private").unwrap();
    let store = MemoryStore::default();
    let check = |root: &std::path::Path| {
        assert!(
            sync_workspace(
                root,
                &dir.path().join("state"),
                &store,
                None,
                SyncConflictPolicy::AutoMerge
            )
            .is_err()
        );
        assert!(store.get_object("manifest.json").unwrap().is_none());
    };
    check(&metadata);
    check(&history);
    #[cfg(unix)]
    {
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&history, &alias).unwrap();
        check(&alias);
    }
}

#[test]
fn sync_rejects_oversized_project_settings_in_both_directions() {
    use super::{MemoryStore, RemoteStore};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("notes");
    let state = dir.path().join("state");
    let store = MemoryStore::default();
    let run = || sync_workspace(&root, &state, &store, None, SyncConflictPolicy::AutoMerge);
    let path = root.join("nested/.plinth/config.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let bytes = format!("{{}}{}", " ".repeat(crate::workspace::CONFIG_LIMIT));
    std::fs::write(&path, &bytes).unwrap();
    assert!(run().is_err());
    assert!(store.get_object("manifest.json").unwrap().is_none());
    std::fs::write(&path, "{}").unwrap();
    let manifest = format!(
        r#"{{"version":1,"files":{{"nested/.plinth/config.json":{{"blobHash":"{}","size":{},"modifiedUnix":1}}}}}}"#,
        sha256_hex(bytes.as_bytes()),
        bytes.len()
    );
    store
        .put_object("manifest.json", manifest.as_bytes(), None)
        .unwrap();
    let err = run().unwrap_err();
    assert!(err.contains("4 MiB"), "{err}");
    assert_eq!(std::fs::read(&path).unwrap(), b"{}");
    assert_eq!(
        store.get_object("manifest.json").unwrap().unwrap().0,
        manifest.as_bytes()
    );
}

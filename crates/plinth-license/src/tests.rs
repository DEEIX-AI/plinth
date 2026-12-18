use ed25519_dalek::{Signer, SigningKey};
use tempfile::TempDir;

use crate::base64url;
use crate::lease::{
    CloudLease, DesktopLease, LEASE_SCHEMA_VERSION, LeaseError, LeasePayload, SignedLeaseEnvelope,
    verify_lease,
};
use crate::machine::{hash_machine_id, machine_hash_in};
use crate::store::{Entitlements, LicenseError, LicenseState, LicenseStore, TRIAL_DURATION_SECS};

fn test_signing_key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn make_signed_envelope(
    signing_key: &SigningKey,
    machine_hash: &str,
    issued_at: i64,
) -> SignedLeaseEnvelope {
    let payload = LeasePayload {
        schema_version: LEASE_SCHEMA_VERSION,
        lease_id: "lease_test_123".to_owned(),
        issued_at,
        refresh_after: issued_at + 7 * 86_400,
        lease_valid_until: issued_at + 30 * 86_400,
        desktop: DesktopLease {
            plan: "pro_lifetime".to_owned(),
            major_version: 1,
            activation_limit: 3,
            instance_id: "inst_secret_abc".to_owned(),
            machine_hash: machine_hash.to_owned(),
            key_hint: "PLINTH-****-9A2F".to_owned(),
        },
        cloud: CloudLease {
            sync_active: false,
            ai_credits_mode: "none".to_owned(),
        },
    };
    let json = serde_json::to_vec(&payload).expect("serialize payload");
    let payload_b64 = base64url::encode(&json);
    let sig = signing_key.sign(payload_b64.as_bytes());
    SignedLeaseEnvelope {
        schema_version: LEASE_SCHEMA_VERSION,
        payload_b64,
        signature_b64: base64url::encode(&sig.to_bytes()),
    }
}

#[test]
fn base64url_roundtrip_and_invalid_input() {
    let inputs: [&[u8]; 4] = [b"", b"f", b"fo", b"foobar123!"];
    for data in inputs {
        let enc = base64url::encode(data);
        assert!(!enc.contains('='));
        assert!(!enc.contains('+'));
        assert!(!enc.contains('/'));
        assert_eq!(base64url::decode(&enc).as_deref(), Some(data));
    }
    assert_eq!(base64url::decode("abcde"), None);
    assert_eq!(base64url::decode("ab*d"), None);
}

#[test]
fn lease_verification_checks_signature_machine_refresh_and_expiry() {
    let sk = test_signing_key();
    let pk = sk.verifying_key().to_bytes();
    let m1 = hash_machine_id("machine-alpha");
    let m2 = hash_machine_id("machine-beta");
    let issued = 1_800_000_000;

    let env = make_signed_envelope(&sk, &m1, issued);

    // Day 0: valid, no refresh needed
    let v0 = verify_lease(&env, &pk, &m1, issued + 60).expect("valid day 0");
    assert!(!v0.needs_refresh);
    assert!(!v0.expired);
    assert_eq!(v0.payload.desktop.key_hint, "PLINTH-****-9A2F");

    // Day 7: needs_refresh becomes true
    let v7 = verify_lease(&env, &pk, &m1, issued + 7 * 86_400).expect("valid day 7");
    assert!(v7.needs_refresh);
    assert!(!v7.expired);

    // Day 31: expired becomes true
    let v31 = verify_lease(&env, &pk, &m1, issued + 31 * 86_400).expect("parses expired");
    assert!(v31.needs_refresh);
    assert!(v31.expired);

    // Wrong machine
    assert_eq!(
        verify_lease(&env, &pk, &m2, issued + 60),
        Err(LeaseError::MachineMismatch)
    );

    // Tampered payload
    let mut tampered = env.clone();
    tampered.payload_b64.pop();
    tampered.payload_b64.push('A');
    assert_eq!(
        verify_lease(&tampered, &pk, &m1, issued + 60),
        Err(LeaseError::SignatureMismatch)
    );

    // Clock rolled back significantly before issue
    assert_eq!(
        verify_lease(&env, &pk, &m1, issued - 2 * 86_400),
        Err(LeaseError::ClockSkewed)
    );
}

#[test]
fn trial_lifecycle_expiry_rollback_tamper_and_lease_persistence() {
    let dir = TempDir::new().expect("tempdir");
    let sk = test_signing_key();
    let pk = sk.verifying_key().to_bytes();
    let m1 = machine_hash_in(dir.path()).expect("machine hash");
    assert_eq!(m1.len(), 64);

    let t0 = 1_800_000_000;
    let mut store = LicenseStore::open_in(dir.path().to_path_buf(), pk, m1.clone());

    // First run starts 7-day trial
    let e0 = store.evaluate_at(t0).expect("eval t0");
    assert!(e0.can_edit);
    assert_eq!(e0.trial_days_left, Some(7));
    assert_eq!(e0.diagnostic_summary(), "license: active_trial(7d)");

    // Verify Unix 0600 mode on license.json
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(store.license_path())
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Advance 3.5 days -> 4 days left
    let e3 = store
        .evaluate_at(t0 + 3 * 86_400 + 43_200)
        .expect("eval day 3.5");
    assert!(e3.can_edit);
    assert_eq!(e3.trial_days_left, Some(4));

    // Roll clock back >24h before last_seen_at -> ClockTampered blocks editing
    let e_back = store.evaluate_at(t0 + 86_400).expect("eval rollback");
    assert!(!e_back.can_edit);
    assert_eq!(e_back.license_state, LicenseState::ClockTampered);

    // Day 7 -> expired read-only
    let e7 = store
        .evaluate_at(t0 + TRIAL_DURATION_SECS)
        .expect("eval day 7");
    assert!(!e7.can_edit);
    assert_eq!(e7.trial_days_left, Some(0));
    assert_eq!(e7.license_state, LicenseState::TrialExpiredReadOnly);

    // Save signed lease -> Licensed unlocks editing immediately
    let env = make_signed_envelope(&sk, &m1, t0 + TRIAL_DURATION_SECS);
    let e_lic = store
        .save_lease(env, t0 + TRIAL_DURATION_SECS + 10)
        .expect("save lease");
    assert!(e_lic.can_edit);
    assert!(matches!(
        e_lic.license_state,
        LicenseState::Licensed {
            needs_refresh: false,
            ..
        }
    ));
    let summary = e_lic.diagnostic_summary();
    assert_eq!(summary, "license: pro_lifetime_v1");
    assert!(!summary.contains("inst_secret_abc"));
    assert!(!summary.contains(&m1));

    // Clear lease -> reverts to expired trial
    let e_cleared = store
        .clear_lease(t0 + TRIAL_DURATION_SECS + 20)
        .expect("clear lease");
    assert!(!e_cleared.can_edit);
    assert_eq!(e_cleared.license_state, LicenseState::TrialExpiredReadOnly);
}

#[test]
fn tampered_trial_json_locks_editing_instead_of_resetting_trial() {
    let dir = TempDir::new().expect("tempdir");
    let pk = test_signing_key().verifying_key().to_bytes();
    let m1 = hash_machine_id("tamper-test");
    let t0 = 1_800_000_000;
    let mut store = LicenseStore::open_in(dir.path().to_path_buf(), pk, m1);

    let e0 = store.evaluate_at(t0).expect("init");
    assert!(e0.can_edit);

    // Tamper first_seen_at in license.json without updating integrity_tag
    let raw = std::fs::read_to_string(store.license_path()).expect("read json");
    let tampered = raw.replace(&t0.to_string(), &(t0 + 10_000_000).to_string());
    std::fs::write(store.license_path(), tampered).expect("write tampered");

    let e_after = store.evaluate_at(t0 + 10_000_000).expect("eval tampered");
    assert!(!e_after.can_edit);
    assert_eq!(e_after.license_state, LicenseState::TrialExpiredReadOnly);
}

#[test]
fn reject_wrong_machine_lease_on_save() {
    let dir = TempDir::new().expect("tempdir");
    let sk = test_signing_key();
    let pk = sk.verifying_key().to_bytes();
    let m1 = hash_machine_id("device-1");
    let m2 = hash_machine_id("device-2");
    let mut store = LicenseStore::open_in(dir.path().to_path_buf(), pk, m1);
    let wrong_env = make_signed_envelope(&sk, &m2, 1_800_000_000);
    let err = store
        .save_lease(wrong_env, 1_800_000_010)
        .expect_err("must reject wrong machine");
    assert!(matches!(
        err,
        LicenseError::Lease(LeaseError::MachineMismatch)
    ));
}

#[test]
fn web_demo_entitlements_and_diagnostic_summary() {
    let demo = Entitlements::web_demo();
    assert!(demo.can_edit);
    assert_eq!(demo.license_state, LicenseState::WebDemo);
    assert_eq!(demo.diagnostic_summary(), "license: web_demo");
}

#[test]
fn platform_machine_id_parsers_extract_expected_ids() {
    let ioreg_sample = r#"
    +-o Root  <class IORegistryEntry, id 0x100000100, retain 25>
      +-o MacBookPro18,1  <class IOPlatformExpertDevice, id 0x100000200, registered>
        {
          "IOPlatformUUID" = "A1B2C3D4-E5F6-4789-ABCD-0123456789EF"
        }
    "#;
    assert_eq!(
        crate::machine::parse_ioreg_uuid(ioreg_sample).as_deref(),
        Some("A1B2C3D4-E5F6-4789-ABCD-0123456789EF")
    );

    let reg_sample = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Cryptography\r\n    MachineGuid    REG_SZ    12345678-90ab-cdef-1234-567890abcdef\r\n";
    assert_eq!(
        crate::machine::parse_windows_reg_guid(reg_sample).as_deref(),
        Some("12345678-90ab-cdef-1234-567890abcdef")
    );
}

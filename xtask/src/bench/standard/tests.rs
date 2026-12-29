use super::*;
use crate::bench::{Policy, append_run, compare_records, sample};

fn reference() -> BenchRecord {
    let mut record = BenchRecord {
        commit: "unknown".into(),
        timestamp_s: 1,
        all_passed: false,
        assessment: None,
        metrics: vec![
            sample(Policy::Core(200.), "startup", 210., "ms"),
            sample(Policy::Heavy, "typing", 2., "ms"),
            sample(Policy::Stress, "scroll", 40., "ms"),
        ],
        standard: Some(Profile {
            protocol: PROTOCOL.into(),
            runs: STANDARD_RUNS,
            terminal: true,
            compared_to: None,
            host: Host {
                hardware: "test".into(),
                os_build: "test".into(),
                power: "AC Power".into(),
                low_power: false,
            },
            screen: Screen {
                mode: "2880x1800:120000mHz@2".into(),
                document_px: "1600x1400".into(),
                workspace_px: "2304x1600".into(),
            },
            inputs: Inputs {
                binary_sha256: "a".repeat(64),
                pty_sha256: "b".repeat(64),
                runner_sha256: "c".repeat(64),
                samples_sha256: "d".repeat(64),
            },
        }),
    };
    record.assess(&[], false).unwrap();
    record
}

#[test]
fn standard_is_explicit_and_includes_terminal_on_both_sides() {
    let parse = |args: &[&str]| {
        crate::bench_options(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    };
    let local = parse(&["3"]).unwrap();
    assert!(!local.standard && !local.terminal);
    assert_eq!(local.runs, 3);
    assert!(parse(&["--standard"]).is_err());
    assert!(parse(&["--standard", "3", "--record", "new.jsonl"]).is_err());
    let opts = parse(&["--standard", "--record", "new.jsonl"]);
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        let opts = opts.unwrap();
        assert!(opts.standard && opts.terminal);
        assert_eq!(opts.runs, 20);
    } else {
        assert!(opts.is_err());
    }
}

#[test]
fn reference_is_single_use_and_independent_of_budget_success() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reference.jsonl");
    let output = dir.path().join("candidate.jsonl");
    let record = reference();
    assert!(!record.all_passed);
    assert!(baseline(&path, None).unwrap().is_none());
    let stress = append_run(&path, &record).unwrap();
    assert_eq!(
        baseline(&output, Some(&path)).unwrap(),
        Some(record.clone())
    );
    assert!(baseline(&output, Some(&stress)).is_err());
    assert!(baseline(&path, None).is_err());
    let original = std::fs::read(&path).unwrap();
    assert!(write_new(&path, &record).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    std::fs::write(&path, original.repeat(2)).unwrap();
    assert!(baseline(&output, Some(&path)).is_err());
    std::fs::remove_file(&path).unwrap();
    assert!(baseline(&path, None).is_err());
}

#[test]
fn no_regular_history_retry_or_malformed_digest_as_reference() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reference.jsonl");
    let output = dir.path().join("new.jsonl");
    let mut record = reference();
    let check = |r: &BenchRecord| {
        std::fs::write(&path, r.to_json_line().unwrap()).unwrap();
        assert!(baseline(&output, Some(&path)).is_err());
    };
    record.standard.as_mut().unwrap().compared_to = Some("f".repeat(64));
    check(&record);
    record.standard = reference().standard;
    record.standard.as_mut().unwrap().inputs.pty_sha256.clear();
    check(&record);
    record.standard = None;
    check(&record);
}

#[test]
fn environment_and_samples_must_match_but_binaries_can_differ() {
    let base = reference();
    let profile = base.standard.as_ref().unwrap();
    let mut next = base.clone();
    next.metrics[1].value = 3.;
    assert!(!compare_records(&base, &next)[1].regressed);
    let changed = next.standard.as_mut().unwrap();
    changed.inputs.pty_sha256 = "9".repeat(64);
    profile
        .check_inputs(&changed.host, &changed.inputs)
        .unwrap();
    changed.inputs.samples_sha256 = "0".repeat(64);
    assert!(
        profile
            .check_inputs(&changed.host, &changed.inputs)
            .is_err()
    );
    assert!(compare_records(&base, &next)[1].regressed);
    let mut host = profile.host.clone();
    host.os_build = "next".into();
    assert!(profile.check_inputs(&host, &profile.inputs).is_err());
    let mut inputs = profile.inputs.clone();
    inputs.runner_sha256 = "e".repeat(64);
    assert!(profile.check_inputs(&profile.host, &inputs).is_err());
}

#[test]
fn metric_definitions_must_match_including_stress() {
    let base = reference().metrics;
    let mut next = base.clone();
    next.reverse();
    assert!(check_metrics(&base, &next).is_ok());
    let edits: &[fn(&mut MetricSample)] = &[
        |m| m.key = "renamed".into(),
        |m| m.unit = "frames".into(),
        |m| m.tier = crate::bench::Tier::P1,
        |m| m.budget = Some(100.),
    ];
    for edit in edits {
        let mut changed = base.clone();
        edit(&mut changed[0]);
        assert!(check_metrics(&base, &changed).is_err());
    }
    assert!(check_metrics(&base, &base[..2]).is_err());
}

//! 基准采样、门禁判定和历史记录的回归测试。

use super::*;

#[test]
fn parses_footprint_units() {
    assert_eq!(
        parse_footprint("plinth [1]: 64-bit    Footprint: 49 MB (16384 bytes per page)"),
        Some(49.0)
    );
    assert_eq!(
        parse_footprint("x Footprint: 512 KB (16384 bytes per page)"),
        Some(0.5)
    );
    assert_eq!(parse_footprint("nothing here"), None);
}

#[test]
fn parses_bench_fields() {
    let out = "PLINTH main_entry_epoch_ms=10.5\nPLINTH scroll_frames=300 p50_ms=1.59 p95_ms=2.57 max_ms=3.49 parse_p95_ms=0.12 layout_p95_ms=0.25 draw_p95_ms=2.01 present_p95_ms=0.19\n";
    assert_eq!(field(out, "main_entry_epoch_ms"), Some(10.5));
    assert_eq!(field(out, "p95_ms"), Some(2.57));
    assert_eq!(field(out, "missing"), None);

    let stats = FrameStats::parse(out).expect("应解析分阶段帧耗时");
    assert_eq!(stats.p50, 1.59);
    assert_eq!(stats.p95, 2.57);
    assert_eq!(stats.parse_p95, Some(0.12));
    assert_eq!(stats.layout_p95, Some(0.25));
    assert_eq!(stats.draw_p95, Some(2.01));
    assert_eq!(stats.present_p95, Some(0.19));
}

#[test]
fn bench_history_round_trips_jsonl_and_flags_regressions() {
    let baseline = BenchRecord {
        commit: "abc1234".to_owned(),
        timestamp_s: 1_700_000_000,
        standard: None,
        assessment: None,
        all_passed: true,
        metrics: vec![
            MetricSample {
                tier: Tier::P1,
                key: "live_typing_long_md_p95_ms".to_owned(),
                value: 2.0,
                unit: "ms".to_owned(),
                budget: None,
                diagnostics: None,
            },
            MetricSample {
                tier: Tier::P1,
                key: "preview_extreme_md_p95_ms".to_owned(),
                value: 3.0,
                unit: "ms".to_owned(),
                budget: None,
                diagnostics: None,
            },
            MetricSample {
                tier: Tier::P1,
                key: "idle_long_md_mb".to_owned(),
                value: 44.0,
                unit: "MB".to_owned(),
                budget: None,
                diagnostics: None,
            },
        ],
    };

    let line = baseline.to_json_line().unwrap();
    let decoded = BenchRecord::from_json_line(&line).expect("JSONL 行应可无损解析");
    assert_eq!(decoded, baseline);

    let dir = std::env::temp_dir().join(format!("plinth-bench-history-{}", std::process::id()));
    let path = dir.join("history.jsonl");
    let _ = std::fs::remove_file(&path);
    append_history(&path, &baseline).expect("应成功写入历史文件");

    let current = BenchRecord {
        commit: "def5678".to_owned(),
        timestamp_s: 1_700_000_600,
        standard: None,
        assessment: None,
        all_passed: true,
        metrics: vec![
            // +30% 且 +0.6ms > 噪声门限 -> 触发退化预警。
            MetricSample {
                tier: Tier::P1,
                key: "live_typing_long_md_p95_ms".to_owned(),
                value: 2.6,
                unit: "ms".to_owned(),
                budget: None,
                diagnostics: None,
            },
            // 小幅改善 -> 不预警。
            MetricSample {
                tier: Tier::P1,
                key: "preview_extreme_md_p95_ms".to_owned(),
                value: 2.7,
                unit: "ms".to_owned(),
                budget: None,
                diagnostics: None,
            },
            // +1.0MB < 2MB 噪声门限 -> 不预警。
            MetricSample {
                tier: Tier::P1,
                key: "idle_long_md_mb".to_owned(),
                value: 45.0,
                unit: "MB".to_owned(),
                budget: None,
                diagnostics: None,
            },
        ],
    };

    let loaded = read_latest(&path, false)
        .expect("读取历史文件成功")
        .expect("应读到刚写入的基线");
    assert_eq!(loaded, baseline);
    append_history(&path, &current).expect("应成功追加第二条记录");
    assert_eq!(read_latest(&path, false).unwrap(), Some(current.clone()));

    let mut failed = current.clone();
    failed.all_passed = false;
    append_history(&path, &failed).unwrap();
    assert_eq!(read_latest(&path, true).unwrap().as_ref(), Some(&current));
    assert_eq!(read_latest(&path, false).unwrap(), Some(failed));

    let mut repeated = current.clone();
    repeated.commit.clone_from(&baseline.commit);
    assert!(
        compare_records(&baseline, &repeated)
            .iter()
            .all(|d| !d.regressed)
    );
    repeated.commit.push_str("-dirty");
    let mut dirty = baseline.clone();
    dirty.commit.clone_from(&repeated.commit);
    assert!(compare_records(&dirty, &repeated)[0].regressed);
    let diffs = compare_records(&baseline, &current);
    assert_eq!(diffs.len(), 3);
    assert!(diffs[0].regressed, "超出 +15% 且 >0.25ms 应标记退化");
    assert!(!diffs[1].regressed, "性能改善不应标记退化");
    assert!(!diffs[2].regressed, "低于噪声门限不应误报退化");

    let _ = std::fs::remove_dir_all(&dir);
}

fn writing_record(commit: &str, startup: f64, typing: f64, stress: f64) -> BenchRecord {
    BenchRecord {
        commit: commit.into(),
        timestamp_s: 1,
        standard: None,
        assessment: None,
        all_passed: false,
        metrics: vec![
            sample(Policy::Core(200.0), "startup_article_ms", startup, "ms"),
            sample(Policy::Heavy, "typing_formula_2k_p95_ms", typing, "ms"),
            sample(Policy::Stress, "startup_huge_rs_ms", stress, "ms"),
        ],
    }
}

#[test]
fn writing_gate_distinguishes_hard_limits_regressions_and_stress() {
    let base = writing_record("old", 150.0, 2.0, 160.0);
    let check = |a, b| {
        let mut next = writing_record("new", a, b, 211.572);
        next.assess(&compare_records(&base, &next), true).unwrap();
        next.all_passed
    };
    assert!(check(200.0, 2.29));
    assert!(!check(200.1, 2.0));
    assert!(!check(165.0, 2.4));
    let archive = stress_record(&base);
    assert_eq!(archive.metrics.len(), 1);
    assert_eq!(archive.metrics[0].budget, None);
    assert_eq!(archive.metrics[0].key, "startup_huge_rs_ms");
}

#[test]
fn stress_archive_keeps_the_whole_run_verdict() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bench.jsonl");
    let base = writing_record("base", 150.0, 2.0, 160.0);
    for (startup, typing, expected) in
        [(200.0, 2.0, true), (200.1, 2.0, false), (165.0, 2.4, false)]
    {
        let mut record = writing_record("candidate", startup, typing, startup + 100.0);
        record
            .assess(&compare_records(&base, &record), true)
            .unwrap();
        assert_eq!(record.all_passed, expected);
        let stress_path = append_run(&path, &record).unwrap();
        assert_eq!(stress_path, dir.path().join("bench.stress.jsonl"));
        let full = read_latest(&path, false).unwrap().unwrap();
        let stress = read_latest(&stress_path, false).unwrap().unwrap();
        assert_eq!(full, record);
        assert_eq!(stress.all_passed, full.all_passed);
        assert_eq!(stress.assessment, full.assessment);
        assert_eq!(stress.metrics, record.metrics[2..]);
    }
}

#[test]
fn replaying_history_preserves_budget_and_regression_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bench.jsonl");
    let baseline = writing_record("base", 150.0, 2.0, 160.0);
    for (startup, typing) in [(200.0001, 2.0), (180.0, 2.3001)] {
        let mut record = writing_record("candidate", startup, typing, 160.0);
        record.metrics[0].budget = Some(200.00005);
        record
            .assess(&compare_records(&baseline, &record), true)
            .unwrap();
        assert!(!record.all_passed);
        append_history(&path, &record).unwrap();
        let mut saved = read_latest(&path, false).unwrap().unwrap();
        assert_eq!(saved, record);
        saved
            .assess(&compare_records(&baseline, &saved), true)
            .unwrap();
        assert_eq!(saved, record);
    }
}

#[test]
fn append_separates_new_records_from_an_unterminated_last_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.jsonl");
    let mut base = writing_record("base", 150.0, 2.0, 160.0);
    base.all_passed = true;
    let line = base.to_json_line().unwrap();
    let candidate = writing_record("candidate", 210.0, 2.0, 160.0);
    for tail in [b"".as_slice(), b"\n", b"\r\n", b"\n{", b"\n{\"key\":\"\xe4"] {
        let prefix = [line.as_bytes(), tail].concat();
        std::fs::write(&path, &prefix).unwrap();
        append_history(&path, &candidate).unwrap();
        let saved = std::fs::read(&path).unwrap();
        assert!(saved.starts_with(&prefix));
        assert!(!saved.windows(2).any(|pair| pair == b"\n\n"));
        assert_eq!(
            read_latest(&path, false).unwrap().as_ref(),
            Some(&candidate)
        );
        assert_eq!(read_latest(&path, true).unwrap().as_ref(), Some(&base));
    }
}

#[test]
fn invalid_history_cannot_replace_a_valid_baseline() {
    use std::io::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bench.jsonl");
    let mut base = writing_record("base", 150.0, 2.0, 160.0);
    base.all_passed = true;
    append_history(&path, &base).unwrap();
    let original = std::fs::read(&path).unwrap();
    let mut invalid = base.clone();
    invalid.metrics[0].value = f64::NAN;
    assert!(append_history(&path, &invalid).is_err());
    invalid.metrics[0].value = 100.0;
    invalid.metrics[0].budget = Some(f64::INFINITY);
    assert!(append_history(&path, &invalid).is_err());
    invalid.metrics[0].budget = None;
    assert!(append_history(&path, &invalid).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);

    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    writeln!(file, "{}", serde_json::to_string(&invalid).unwrap()).unwrap();
    invalid.metrics.clear();
    writeln!(file, "{}", serde_json::to_string(&invalid).unwrap()).unwrap();
    writeln!(file, "{{").unwrap();
    assert_eq!(read_latest(&path, true).unwrap(), Some(base.clone()));
    assert_eq!(read_latest(&path, false).unwrap(), Some(base));
}

#[test]
fn older_records_compare_by_unit_and_current_tier() {
    let old = BenchRecord::from_json_line(r#"{"commit":"old","timestamp_s":1,"all_passed":false,"metrics":[{"key":"startup_huge_rs_ms","value":160.0,"unit":"ms","budget":200.0}]}"#).unwrap();
    let mut next = writing_record("new", 140.0, 2.0, 211.572);
    let diffs = compare_records(&old, &next);
    assert!(diffs[0].regressed);
    assert_eq!(diffs[0].tier, Tier::P2);
    assert_eq!(
        next.assess(&diffs, false).unwrap().verdict,
        Verdict::Recorded
    );
    assert_eq!(
        BenchRecord::from_json_line(&next.to_json_line().unwrap()),
        Some(next)
    );
}

#[test]
fn partial_heavy_comparison_cannot_pass() {
    let base = writing_record("base", 150.0, 2.0, 160.0);
    let mut next = writing_record("candidate", 150.0, 2.0, 160.0);
    next.metrics
        .push(sample(Policy::Heavy, "paste_article_ms", 4.0, "ms"));
    let diffs = compare_records(&base, &next);
    let result = next.assess(&diffs, true).unwrap();
    assert_eq!(result.verdict, Verdict::Incomparable);
    assert_eq!((result.p1_compared, result.p1_total), (1, 2));
    assert!(!next.all_passed && !next.succeeded());

    let result = next.assess(&diffs, false).unwrap();
    assert_eq!(result.verdict, Verdict::Recorded);
    assert!(!next.all_passed && next.succeeded());
}

#[test]
fn ambiguous_metrics_are_rejected_on_read_and_write() {
    let base = writing_record("base", 150.0, 2.0, 160.0);
    let mut duplicate = base.clone();
    duplicate.metrics[2].key.clone_from(&base.metrics[1].key);
    duplicate.metrics[2].unit = "MB".into();
    let mut blank_key = base.clone();
    blank_key.metrics[1].key.clear();
    let mut blank_unit = base;
    blank_unit.metrics[1].unit = "  ".into();
    for record in [duplicate, blank_key, blank_unit] {
        assert!(record.to_json_line().is_err());
        assert!(BenchRecord::from_json_line(&serde_json::to_string(&record).unwrap()).is_none());
    }
}

#[test]
fn zero_lag_baseline_still_detects_changes_above_the_noise_floor() {
    let mut base = writing_record("base", 150.0, 2.0, 160.0);
    base.metrics
        .push(sample(Policy::Heavy, "wheel_lag", 0.0, "notches"));
    let mut next = base.clone();
    next.commit = "next".into();
    for (lag, expected) in [
        (0.0, Verdict::Passed),
        (0.1, Verdict::Passed),
        (1.0, Verdict::Failed),
    ] {
        next.metrics[3].value = lag;
        let diffs = compare_records(&base, &next);
        assert_eq!(diffs[3].pct, None);
        assert_eq!(next.assess(&diffs, true).unwrap().verdict, expected);
    }
}

#[test]
fn automatic_history_can_start_from_a_recording_but_skips_incomplete_comparisons() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = BenchOptions::with_runs(1);
    options.record_path = dir.path().join("bench.jsonl");
    let mut base = writing_record("base", 150.0, 2.0, 160.0);
    assert!(options.baseline().unwrap().is_none());
    assert_eq!(base.assess(&[], false).unwrap().verdict, Verdict::Recorded);
    let stress = append_run(&options.record_path, &base).unwrap();
    let saved = options.baseline().unwrap().unwrap();
    assert_eq!(saved, base);
    assert!(!saved.all_passed);

    let mut next = writing_record("next", 150.0, 2.0, 160.0);
    next.metrics[1].unit = "us".into();
    let diffs = compare_records(&saved, &next);
    assert_eq!(
        next.assess(&diffs, true).unwrap().verdict,
        Verdict::Incomparable
    );
    append_run(&options.record_path, &next).unwrap();
    assert_eq!(options.baseline().unwrap(), Some(base));
    assert_eq!(
        read_latest(&stress, false).unwrap().unwrap().assessment,
        next.assessment
    );
    options.compare_path = Some(stress);
    assert!(options.baseline().is_err());

    // 超出今日预算的正式版仍能作为显式对照。
    next.metrics[0].value = 250.0;
    assert_eq!(next.assess(&diffs, true).unwrap().verdict, Verdict::Failed);
    append_run(&options.record_path, &next).unwrap();
    options.compare_path = Some(options.record_path.clone());
    assert_eq!(options.baseline().unwrap(), Some(next));
}

#[test]
fn legacy_metrics_use_current_units_and_missing_coverage_cannot_hide_regressions() {
    let old = BenchRecord::from_json_line(
        r#"{"commit":"old","timestamp_s":1,"all_passed":true,"metrics":[{"key":"typing_formula_2k_p95_ms","value":2.0,"unit":"ms"}]}"#,
    ).unwrap();
    let mut next = writing_record("new", 150.0, 2.0, 160.0);
    let diffs = compare_records(&old, &next);
    assert_eq!(next.assess(&diffs, true).unwrap().verdict, Verdict::Passed);
    next.metrics[1].value = 3.0;
    next.metrics
        .push(sample(Policy::Heavy, "paste_article_ms", 4.0, "ms"));
    let diffs = compare_records(&old, &next);
    for explicit in [false, true] {
        assert_eq!(
            next.assess(&diffs, explicit).unwrap().verdict,
            Verdict::Failed
        );
        assert!(!next.succeeded());
    }
}

#[test]
fn inconsistent_verdict_or_coverage_cannot_become_a_baseline() {
    let mut record = writing_record("base", 150.0, 2.0, 160.0);
    record.assess(&[], false).unwrap();
    let mut json = serde_json::to_value(&record).unwrap();
    json["all_passed"] = true.into();
    assert!(BenchRecord::from_json_line(&json.to_string()).is_none());
    json["assessment"]["verdict"] = "passed".into();
    assert!(BenchRecord::from_json_line(&json.to_string()).is_none());
    json["assessment"]["p1_compared"] = 1.into();
    assert!(BenchRecord::from_json_line(&json.to_string()).is_some());
    json["assessment"]["p1_total"] = 2.into();
    assert!(BenchRecord::from_json_line(&json.to_string()).is_none());
}

#[test]
fn invalid_samples_cannot_pass_as_fast_frames() {
    for value in ["NaN", "inf", "-0.1"] {
        assert!(FrameStats::parse(&format!("scroll_frames=300 p50_ms=1 p95_ms={value}")).is_err());
    }
}

#[test]
fn frames_require_a_complete_consistent_sample() {
    for line in [
        "PLINTH p50_ms=1 p95_ms=2",
        "PLINTH scroll_frames=299 p50_ms=1 p95_ms=2",
        "PLINTH scroll_frames=300 p50_ms=3 p95_ms=2",
        "PLINTH scroll_frames=300 p50_ms=1 p95_ms=2 p95_ms=3",
    ] {
        assert!(FrameStats::parse(line).is_err(), "{line}");
    }
}

#[test]
fn footprint_rejects_invalid_numbers() {
    for value in ["NaN", "-1", "inf", "0", "1e308 GB"] {
        assert!(parse_footprint(&format!("Footprint: {value} MB")).is_none());
    }
}

#[test]
fn concurrent_benchmarks_cannot_share_a_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let guard = lock_bench(dir.path()).unwrap();
    assert!(lock_bench(dir.path()).is_err());
    drop(guard);
    assert!(lock_bench(dir.path()).is_ok());
}

#[cfg(unix)]
#[test]
fn releasing_a_benchmark_does_not_wait_for_an_inherited_descriptor() {
    let dir = tempfile::tempdir().unwrap();
    let guard = lock_bench(dir.path()).unwrap();
    // 模拟另一线程创建子进程时，子进程尚未关闭的文件描述符。
    let inherited = guard.0.try_clone().unwrap();
    assert!(lock_bench(dir.path()).is_err());
    drop(guard);
    let next = lock_bench(dir.path()).unwrap();
    drop(inherited);
    assert!(lock_bench(dir.path()).is_err());
    drop(next);
    lock_bench(dir.path()).unwrap();
}

#[cfg(unix)]
#[test]
fn benchmark_lock_rejects_symlinks_without_touching_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("notes.md");
    std::fs::write(&target, b"keep").unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join("bench.lock")).unwrap();
    assert!(lock_bench(dir.path()).is_err());
    assert_eq!(std::fs::read(target).unwrap(), b"keep");
}

#[test]
fn malformed_frame_diagnostics_cannot_look_like_legacy_output() {
    let core = "scroll_frames=300 p50_ms=1 p95_ms=2";
    for extra in [
        "max_ms=1",
        "max_ms=NaN",
        "max_ms=5 max_ms=5",
        "peak_frame=1",
        "max_ms=5 peak_frame=1 peak_parse_ms=1",
    ] {
        assert!(
            FrameStats::parse(&format!("{core} {extra}")).is_err(),
            "{extra}"
        );
    }
}

#[test]
fn a_single_slow_frame_survives_history_without_changing_the_gate() {
    let core = "scroll_frames=300 p50_ms=1 p95_ms=2";
    let out = format!(
        "{core} max_ms=120 peak_frame=300 peak_parse_ms=0.01 peak_layout_ms=1.01 peak_draw_ms=110 peak_present_ms=3 peak_other_ms=6"
    );
    let frames = FrameStats::parse(&out).unwrap();
    let base = writing_record("base", 150., 2., 160.);
    let mut next = writing_record("next", 150., frames.p95, 160.);
    next.metrics[1].diagnostics = frames.diagnostics();
    let diffs = compare_records(&base, &next);
    assert_eq!(next.assess(&diffs, true).unwrap().verdict, Verdict::Passed);
    standard::check_metrics(&base.metrics, &next.metrics).unwrap();
    let line = next.to_json_line().unwrap();
    let json: serde_json::Value = serde_json::from_str(&line).unwrap();
    let data = &json["metrics"][1]["diagnostics"]["frames"];
    assert_eq!(data["max_ms"], 120.0);
    assert_eq!(data["peak"]["frame"], 300);
    assert_eq!(data["peak"]["draw_ms"], 110.0);
    assert_eq!(BenchRecord::from_json_line(&line).unwrap(), next);
    assert!(FrameStats::parse(core).unwrap().diagnostics().is_none());
    let old = FrameStats::parse(&format!("{core} max_ms=3")).unwrap();
    assert!(
        old.diagnostics()
            .unwrap()
            .comparison(&frames.diagnostics().unwrap())
            .unwrap()
            .contains("+117.00")
    );
    for bad in ["0", "301", "1.5", "NaN"] {
        assert!(FrameStats::parse(&out.replace("frame=300", &format!("frame={bad}"))).is_err());
    }
    assert!(FrameStats::parse(&out.replace("draw_ms=110", "draw_ms=1")).is_err());
    assert!(BenchRecord::from_json_line(&line.replace("\"frame\":300", "\"frame\":0")).is_none());
}

#[test]
fn startup_samples_keep_order_and_stay_with_their_own_tier() {
    let slow = Startup::from([4., 2., 3., 4., 5., 6., 7.]);
    let fast = Startup::from([2., 2., 3., 4., 5., 6., 7.]);
    let mut record = writing_record("next", 30., 2., 30.);
    record.metrics[0].diagnostics = Diagnostics::startup(vec![slow, fast], 2).unwrap();
    record.metrics[2].diagnostics = Diagnostics::startup(vec![fast, slow], 2).unwrap();
    let line = record.to_json_line().unwrap();
    assert_eq!(BenchRecord::from_json_line(&line).unwrap(), record);
    let json: serde_json::Value = serde_json::from_str(&line).unwrap();
    let samples = &json["metrics"][0]["diagnostics"]["startup"];
    assert_eq!(samples[0]["process_entry_ms"], 4.);
    assert_eq!(samples[1]["first_present_ms"], 7.);
    assert_eq!(stress_record(&record).metrics, record.metrics[2..]);
    assert_eq!(Diagnostics::startup(Vec::new(), 2).unwrap(), None);
    assert!(Diagnostics::startup(vec![slow], 2).is_err());
    let reference = Diagnostics::Startup(vec![fast]);
    let changes = reference
        .comparison(record.metrics[0].diagnostics.as_ref().unwrap())
        .unwrap();
    assert!(changes.contains("入口 +1.000"));
}

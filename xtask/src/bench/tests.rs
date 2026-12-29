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
        all_passed: true,
        metrics: vec![
            MetricSample {
                tier: Tier::P1,
                key: "live_typing_long_md_p95_ms".to_owned(),
                value: 2.0,
                unit: "ms".to_owned(),
                budget: None,
            },
            MetricSample {
                tier: Tier::P1,
                key: "preview_extreme_md_p95_ms".to_owned(),
                value: 3.0,
                unit: "ms".to_owned(),
                budget: None,
            },
            MetricSample {
                tier: Tier::P1,
                key: "idle_long_md_mb".to_owned(),
                value: 44.0,
                unit: "MB".to_owned(),
                budget: None,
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
        all_passed: true,
        metrics: vec![
            // +30% 且 +0.6ms > 噪声门限 -> 触发退化预警。
            MetricSample {
                tier: Tier::P1,
                key: "live_typing_long_md_p95_ms".to_owned(),
                value: 2.6,
                unit: "ms".to_owned(),
                budget: None,
            },
            // 小幅改善 -> 不预警。
            MetricSample {
                tier: Tier::P1,
                key: "preview_extreme_md_p95_ms".to_owned(),
                value: 2.7,
                unit: "ms".to_owned(),
                budget: None,
            },
            // +1.0MB < 2MB 噪声门限 -> 不预警。
            MetricSample {
                tier: Tier::P1,
                key: "idle_long_md_mb".to_owned(),
                value: 45.0,
                unit: "MB".to_owned(),
                budget: None,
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
        let next = writing_record("new", a, b, 211.572);
        passed(&next.metrics, &compare_records(&base, &next))
    };
    assert!(check(200.0, 2.29));
    assert!(!check(200.1, 2.0));
    assert!(!check(165.0, 2.4));
    assert!(passed(&base.metrics, &[]));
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
        record.all_passed = passed(&record.metrics, &compare_records(&base, &record));
        assert_eq!(record.all_passed, expected);
        let stress_path = append_run(&path, &record).unwrap();
        assert_eq!(stress_path, dir.path().join("bench.stress.jsonl"));
        let full = read_latest(&path, false).unwrap().unwrap();
        let stress = read_latest(&stress_path, false).unwrap().unwrap();
        assert_eq!(full, record);
        assert_eq!(stress.all_passed, full.all_passed);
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
        record.all_passed = passed(&record.metrics, &compare_records(&baseline, &record));
        assert!(!record.all_passed);
        append_history(&path, &record).unwrap();
        let saved = read_latest(&path, false).unwrap().unwrap();
        assert_eq!(
            passed(&saved.metrics, &compare_records(&baseline, &saved)),
            saved.all_passed
        );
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
    let next = writing_record("new", 140.0, 2.0, 211.572);
    let diffs = compare_records(&old, &next);
    assert!(diffs[0].regressed);
    assert_eq!(diffs[0].tier, Tier::P2);
    assert!(passed(&next.metrics, &diffs));
    assert_eq!(
        BenchRecord::from_json_line(&next.to_json_line().unwrap()),
        Some(next)
    );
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

//! 基准（`cargo xtask bench`）：构建 release，测启动时间、空载内存和滚动帧耗时，对照预算。
//!
//! P0 用绝对预算约束日常写作。首字包含首屏后的预览排版和一次编辑出帧，额外预留
//! 50 ms。输入慢帧以 120 Hz 为参考，初始上限为样本的 5%。系统输入法和显示链路另做实测。
//! P1 在同机对照下同时检查相对增幅和绝对差值，避免把计时抖动当成退化。P2 记录压力
//! 趋势。三档都拒绝超时和无效读数。判定逻辑由 `bench::tests` 覆盖。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::samples;
use crate::{build_release, root};

#[cfg(target_os = "macos")]
mod conditions;
mod diagnostics;
mod history;
mod probe;
mod standard;
use diagnostics::{Diagnostics, FRAME_COUNT, FramePeak, Startup};
use history::{
    BenchRecord, MetricSample, Tier, Verdict, append_history, compare_records, print_comparison,
    read_latest,
};

/// `cargo xtask bench` 的运行选项。
#[derive(Debug, Clone)]
pub struct BenchOptions {
    /// 发布前手动对照，使用独立样稿和单次记录。
    pub standard: bool,
    /// 启动耗时测量次数（至少 1 次）。
    pub runs: usize,
    /// 基准历史 JSONL 落盘路径（默认 `target/bench-history.jsonl`）。
    pub record_path: PathBuf,
    /// 可选对比基线 JSONL 路径；为空时默认与 `record_path` 中最近一次通过或仅建档的记录对比。
    pub compare_path: Option<PathBuf>,
    /// 在 macOS 上额外测量终端分批输出时的渲染耗时。
    pub terminal: bool,
    /// 已构建的基准程序，例如隔离保存的候选版。
    pub binary: Option<PathBuf>,
}

pub(crate) const STANDARD_RUNS: usize = 20;

impl BenchOptions {
    /// 返回默认配置（给定启动测量次数）。
    pub fn with_runs(runs: usize) -> Self {
        Self {
            standard: false,
            runs: runs.max(1),
            record_path: root().join("target").join("bench-history.jsonl"),
            compare_path: None,
            terminal: false,
            binary: None,
        }
    }

    fn baseline(&self) -> Result<Option<BenchRecord>, String> {
        if self.standard {
            return standard::baseline(&self.record_path, self.compare_path.as_deref());
        }
        let Some(path) = &self.compare_path else {
            return read_latest(&self.record_path, true);
        };
        let record = read_latest(path, false)?.ok_or("指定的 --compare 文件没有有效基线")?;
        if record.stress_only() {
            return Err("指定的是 P2 压力档案，请用完整记录进行对比".into());
        }
        Ok(Some(record))
    }
}

/// 单次滚动/键入/预览测量的帧耗时统计与四阶段 p95 分解（毫秒）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct FrameStats {
    p50: f64,
    p95: f64,
    peak: Option<FramePeak>,
    parse_p95: Option<f64>,
    layout_p95: Option<f64>,
    draw_p95: Option<f64>,
    present_p95: Option<f64>,
}

impl FrameStats {
    /// 从 `plinth` 的标准输出解析帧耗时与分阶段 p95 字段。
    fn parse(output: &str) -> Result<Self, String> {
        if field(output, "scroll_frames") != Some(f64::from(FRAME_COUNT)) {
            return Err(format!("未采满 {FRAME_COUNT} 帧"));
        }
        let p50 = field(output, "p50_ms").ok_or("plinth 没有输出滚动耗时")?;
        let p95 = field(output, "p95_ms").ok_or("plinth 没有输出滚动耗时")?;
        if p95 < p50 {
            return Err("帧耗时 P95 低于中位数".into());
        }
        Ok(Self {
            p50,
            p95,
            peak: FramePeak::parse(output, p95)?,
            parse_p95: field(output, "parse_p95_ms"),
            layout_p95: field(output, "layout_p95_ms"),
            draw_p95: field(output, "draw_p95_ms"),
            present_p95: field(output, "present_p95_ms"),
        })
    }

    fn diagnostics(&self) -> Option<Diagnostics> {
        self.peak.map(Diagnostics::Frames)
    }

    /// 峰值来自同一帧，各阶段 P95 则可能来自不同帧。
    fn print_phases(&self) {
        if let Some(peak) = self.peak {
            peak.print();
        }
        if let (Some(parse), Some(layout), Some(draw), Some(present)) = (
            self.parse_p95,
            self.layout_p95,
            self.draw_p95,
            self.present_p95,
        ) {
            println!(
                "  阶段 p95: parse={parse:.2}ms layout={layout:.2}ms draw={draw:.2}ms present={present:.2}ms"
            );
        }
    }
}

/// P0 使用绝对预算，P1 看同场景退化，P2 保留极限样本的趋势。
#[derive(Clone, Copy)]
enum Policy {
    Core(f64),
    Heavy,
    Stress,
}

fn sample(policy: Policy, key: &str, value: f64, unit: &str) -> MetricSample {
    let (tier, budget) = match policy {
        Policy::Core(limit) => (Tier::P0, Some(limit)),
        Policy::Heavy => (Tier::P1, None),
        Policy::Stress => (Tier::P2, None),
    };
    MetricSample {
        key: key.into(),
        value,
        unit: unit.into(),
        tier,
        budget,
        diagnostics: None,
    }
}

fn stress_record(record: &BenchRecord) -> BenchRecord {
    BenchRecord {
        metrics: record
            .metrics
            .iter()
            .filter(|m| m.tier == Tier::P2)
            .cloned()
            .collect(),
        standard: record.standard.clone(),
        assessment: record.assessment,
        all_passed: record.all_passed,
        commit: record.commit.clone(),
        timestamp_s: record.timestamp_s,
    }
}

fn append_run(path: &Path, record: &BenchRecord) -> Result<PathBuf, String> {
    let stress_path = path.with_extension("stress.jsonl");
    let stress = stress_record(record);
    if record.standard.is_some() {
        standard::write_new(&stress_path, &stress)?;
        standard::write_new(path, record)?;
    } else {
        append_history(&stress_path, &stress)?;
        append_history(path, record)?;
    }
    Ok(stress_path)
}

/// 用一次预热排除首次加载影响。每次启动都从创建进程前计时。
fn median(
    runs: usize,
    mut measure: impl FnMut() -> Result<(f64, Option<Startup>), String>,
) -> Result<(f64, Option<Diagnostics>), String> {
    let (warmup, _) = measure()?;
    let mut times = Vec::with_capacity(runs);
    let mut phases = Vec::new();
    for _ in 0..runs {
        std::thread::sleep(Duration::from_millis(200));
        let (ms, startup) = measure()?;
        times.push(ms);
        if let Some(parts) = startup {
            phases.push(parts);
        }
    }
    println!("  预热 {warmup:.3}ms，按采样顺序 {times:.3?}ms");
    let ms = diagnostics::median_ms(&mut times);
    Ok((ms, Diagnostics::startup(phases, runs)?))
}

struct BenchLock(std::fs::File);

impl Drop for BenchLock {
    fn drop(&mut self) {
        // 与工作区锁相同，显式解锁，避免并发启动的子进程延长锁的生命周期。
        let _ = self.0.unlock();
    }
}

fn lock_bench(dir: &std::path::Path) -> Result<BenchLock, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    plinth_config::files::lock_file(&dir.join("bench.lock"), false)
        .map_err(|e| format!("无法打开或锁定基准目录 {e}"))?
        .map(BenchLock)
        .ok_or_else(|| "无法独占基准目录，请检查其他测量任务".to_owned())
}

/// 按写作体验分层执行基准，主记录保留全部指标，另存 P2 压力档案。
///
/// # Errors
///
/// 构建、采样或历史文件读写失败时返回错误，任何层级的崩溃、缺失或超时都不冒充通过。
pub fn bench(options: BenchOptions) -> Result<bool, String> {
    use Policy::{Core, Heavy, Stress};
    let _lock = lock_bench(&root().join("target"))?;
    let baseline = options.baseline()?;
    if options.terminal && !cfg!(target_os = "macos") {
        return Err("--terminal 仅支持 macOS".into());
    }
    let (exe, commit) = if let Some(path) = options.binary {
        let exe = plinth_config::files::canonicalize(&path)
            .map_err(|e| format!("待测程序 {} {e}", path.display()))?;
        if !exe.is_file() || (options.terminal && !exe.with_file_name("plinth-pty").is_file()) {
            return Err("检查待测程序和同目录的终端辅助程序".into());
        }
        println!("使用预先构建的程序 {}，请另存版本和构建来源", exe.display());
        (exe, "unknown".to_owned())
    } else {
        build_release(&[], &[])?;
        (
            root()
                .join("target/release")
                .join(format!("plinth{}", std::env::consts::EXE_SUFFIX)),
            git_short_head(),
        )
    };
    let probe = probe::Probe::new(exe)?;
    let dir = if options.standard {
        probe.home.join("samples")
    } else {
        samples::samples_dir()
    };
    samples::generate(&dir).map_err(|e| e.to_string())?;
    let article = dir.join("article-10k.md");
    let answer = dir.join("answer-50k.md");
    let formula = dir.join("formula-2k.md");
    let stress = dir.join("stress-5m.md");
    let readme = root().join("README.md");
    let showcase = root().join("crates/plinth-markdown/testdata/epidemic-modeling/index.md");
    let searches = [
        (1000, "search_first_1k_ms"),
        (10_000, "search_first_10k_ms"),
    ];
    #[cfg(target_os = "macos")]
    let standard = if options.standard {
        for (count, _) in searches {
            probe.notes(count).map_err(|e| e.to_string())?;
        }
        Some(standard::Run::start(
            &probe,
            &readme,
            &showcase,
            baseline.as_ref(),
        )?)
    } else {
        None
    };
    let large = dir.join("large.rs");
    let huge_rs = dir.join("huge.rs");
    let huge_txt = dir.join("huge.txt");
    let long_md = dir.join("long.md");
    let runs = options.runs.max(1);
    let mut metrics = Vec::new();
    let mut add = |policy, key: &str, value, unit: &str, diagnostics| {
        let mut m = sample(policy, key, value, unit);
        m.diagnostics = diagnostics;
        let limit = m.budget.map_or(String::new(), |b| {
            format!(" / {b:.2}{unit} {}", if value <= b { "✓" } else { "✗" })
        });
        println!("{:?} {key:<39} {value:>8.2}{unit}{limit}", m.tier);
        metrics.push(m);
    };

    println!(
        "启动分段依次为进程入口、配置与打开、事件循环、启动通知与应用状态、创建窗口、预绘、显示后呈现"
    );
    for (key, file, policy) in [
        ("startup_blank_ms", None, Core(200.0)),
        ("startup_article_ms", Some(&article), Core(200.0)),
        ("startup_large_rs_ms", Some(&large), Stress),
        ("startup_huge_txt_ms", Some(&huge_txt), Stress),
        ("startup_huge_rs_ms", Some(&huge_rs), Stress),
        ("startup_stress_md_ms", Some(&stress), Stress),
    ] {
        let (ms, phases) = median(runs, || {
            probe.timed(
                file.map(PathBuf::as_path),
                "startup",
                "first_present_epoch_ms",
            )
        })?;
        add(policy, key, ms, "ms", phases);
    }
    let (first, _) = median(runs, || {
        probe.timed(Some(&article), "live-first-key", "edit_present_epoch_ms")
    })?;
    add(Core(250.0), "first_key_article_ms", first, "ms", None);
    let (paste, _) = median(5, || probe.timed(Some(&article), "live-paste", "edit_ms"))?;
    add(Heavy, "paste_article_ms", paste, "ms", None);

    for (file, mode, key, policy) in [
        (
            &article,
            "live-typing",
            "live_typing_article_p95_ms",
            Core(4.0),
        ),
        (&article, "live-ime", "ime_article_p95_ms", Core(4.0)),
        (&article, "live-cursor", "cursor_article_p95_ms", Core(4.0)),
        (&article, "live-scroll", "scroll_article_p95_ms", Core(3.0)),
        (&readme, "preview", "preview_readme_p95_ms", Core(3.0)),
        (&readme, "live-moves", "live_moves_readme_p95_ms", Core(4.0)),
        (&answer, "live-typing", "typing_answer_50k_p95_ms", Heavy),
        (&answer, "live-scroll", "scroll_answer_50k_p95_ms", Heavy),
        (&formula, "live-scroll", "scroll_formula_2k_p95_ms", Heavy),
        (&formula, "live-typing", "typing_formula_2k_p95_ms", Heavy),
        (&long_md, "live-typing", "live_typing_long_md_p95_ms", Heavy),
        (
            &dir.join("long-list.md"),
            "live-list-typing",
            "live_typing_long_list_p95_ms",
            Heavy,
        ),
        (
            &dir.join("broken-links.md"),
            "live-typing",
            "live_typing_broken_links_p95_ms",
            Heavy,
        ),
        (
            &dir.join("extreme.md"),
            "preview",
            "preview_extreme_md_p95_ms",
            Heavy,
        ),
        (&showcase, "preview", "preview_showcase_p95_ms", Heavy),
        (
            &showcase,
            "live-typing",
            "live_typing_showcase_p95_ms",
            Heavy,
        ),
        (&showcase, "live-moves", "live_moves_showcase_p95_ms", Heavy),
        (&large, "scroll", "scroll_large_rs_p95_ms", Stress),
        (&huge_txt, "scroll", "scroll_huge_txt_p95_ms", Stress),
        (&huge_rs, "scroll", "scroll_huge_rs_p95_ms", Stress),
        (&large, "typing", "typing_large_rs_p95_ms", Stress),
        (&stress, "live-scroll", "scroll_stress_md_p95_ms", Stress),
        (&stress, "live-typing", "typing_stress_md_p95_ms", Stress),
    ] {
        let (_, text) = probe.run(Some(file), mode)?;
        let stats = FrameStats::parse(&text).map_err(|e| format!("{key} {e}"))?;
        add(policy, key, stats.p95, "ms", stats.diagnostics());
        println!("  p50={:.2}ms", stats.p50);
        stats.print_phases();
        if mode == "live-ime" {
            let slow = field(&text, "ime_over_120hz_frames")
                .filter(|frames| frames.fract() == 0.0 && *frames <= f64::from(FRAME_COUNT))
                .ok_or("中文输入慢帧数缺失或越界")?;
            add(Core(15.0), "ime_article_over_120hz", slow, "frames", None);
        }
    }

    if options.terminal {
        // 持续分批输出，确保采满 300 个有效帧。瞬时灌入会被终端合并为更少的帧。
        let mode = "terminal:/usr/bin/yes | /usr/bin/head -n 20000 | /usr/bin/perl -ne 'BEGIN{$|=1}print; select undef,undef,undef,0.012 if $.%32==0'";
        let (_, text) = probe.run(Some(&readme), mode)?;
        let stats = FrameStats::parse(&text)?;
        add(
            Stress,
            "terminal_paced_20k_p95_ms",
            stats.p95,
            "ms",
            stats.diagnostics(),
        );
        stats.print_phases();
    }

    for (count, key) in searches {
        let vault = if options.standard {
            probe.notes_path(count)
        } else {
            probe.notes(count).map_err(|e| e.to_string())?
        };
        let (ms, _) = median(5, || {
            probe.timed(Some(&vault), "first-search:PlinthNeedle", "progress_ms")
        })?;
        add(Heavy, key, ms, "ms", None);
    }

    for (file, mode, prefix, policy) in [
        (&large, "wheel", "wheel_large_rs", Stress),
        (&long_md, "wheel-preview", "wheel_long_md", Heavy),
    ] {
        let (_, text) = probe.run(Some(file), mode)?;
        for (key, unit) in [
            ("interval_p50_ms", "ms"),
            ("interval_p95_ms", "ms"),
            ("lag_p95_notches", "notches"),
            ("lag_max_notches", "notches"),
            ("settle_ms", "ms"),
        ] {
            let value = field(&text, key).ok_or_else(|| format!("{mode} 缺少 {key}"))?;
            add(policy, &format!("{prefix}_{key}"), value, unit, None);
        }
    }
    for (file, mode, key) in [
        (&huge_txt, "find:zqxjwv", "find_huge_txt_ms"),
        (&large, "highlight", "highlight_large_rs_ms"),
    ] {
        let (_, text) = probe.run(Some(file), mode)?;
        add(
            Stress,
            key,
            field(&text, "progress_ms").ok_or("缺少任务耗时")?,
            "ms",
            None,
        );
        println!(
            "  {:.0} 帧",
            field(&text, "progress_frames").ok_or("缺少任务帧数")?
        );
    }

    if cfg!(target_os = "macos") {
        for (file, key, policy) in [
            (&article, "idle_article_mb", Core(50.0)),
            (&long_md, "idle_long_md_mb", Heavy),
            (&large, "idle_large_rs_mb", Stress),
            (&dir.join("minified.js"), "idle_minified_js_mb", Stress),
            (&huge_txt, "idle_huge_txt_mb", Stress),
            (&huge_rs, "idle_huge_rs_mb", Stress),
        ] {
            let (mb, rss) = probe.memory(file, "idle")?;
            add(policy, key, mb, "MB", None);
            println!("  RSS={rss:.1}MB");
        }
        for mode in ["search:fn", "picker"] {
            let (mb, _) = probe.memory(&root(), mode)?;
            println!("  仓库 {mode} 参考内存 {mb:.1}MB");
        }
    } else {
        println!("未测物理内存，footprint 仅在 macOS 上可用");
    }

    #[cfg(target_os = "macos")]
    probe.conditions.check_power()?;
    let mut record = BenchRecord {
        commit,
        timestamp_s: (epoch_ms() / 1000.0) as u64,
        standard: None,
        assessment: None,
        all_passed: false,
        metrics,
    };
    #[cfg(target_os = "macos")]
    if let Some(run) = standard {
        record.standard = Some(run.finish(&probe, baseline.as_ref())?);
    }
    let diffs = baseline
        .as_ref()
        .map_or_else(Vec::new, |base| compare_records(base, &record));
    let assessment = record.assess(&diffs, options.compare_path.is_some())?;
    if let Some(base) = &baseline {
        if options.standard {
            standard::check_metrics(&base.metrics, &record.metrics)?;
        }
        print_comparison(base, &diffs);
    }
    println!(
        "P1 已对比 {}/{} 项",
        assessment.p1_compared, assessment.p1_total
    );
    let stress_path = append_run(&options.record_path, &record)?;
    println!(
        "完整记录 {}\n压力档案 {}",
        options.record_path.display(),
        stress_path.display()
    );
    let message = match assessment.verdict {
        Verdict::Passed => "写作性能门禁通过",
        Verdict::Failed => "P0 超出预算或 P1 明显退化",
        Verdict::Recorded => "P0 通过，P1 缺少同口径基线，本次仅建档",
        Verdict::Incomparable => "指定的基线未覆盖全部 P1 指标，无法完整比较",
    };
    println!("{message}");
    Ok(record.succeeded())
}

/// 返回当前工作区的 git 短提交哈希，不可用时返回 `"unknown"`。
fn git_short_head() -> String {
    let head = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(root())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    match Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(root())
        .output()
    {
        Ok(out) if out.status.success() && out.stdout.is_empty() => head,
        _ => format!("{head}-dirty"),
    }
}

fn epoch_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// 返回从 plinth 的输出里取到的 `PLINTH <key>=<value>` 中的数值。
fn field(output: &str, key: &str) -> Option<f64> {
    let mut values = output
        .split_whitespace()
        .filter_map(|word| word.strip_prefix(key)?.strip_prefix('='));
    let value = values.next()?.parse::<f64>().ok()?;
    (values.next().is_none() && value.is_finite() && value >= 0.0).then_some(value)
}

/// 解析 `footprint` 的一行输出，把内存量换算为 MB。
///
/// 输入形如 `plinth [123]: 64-bit    Footprint: 49 MB (16384 bytes per page)`。
fn parse_footprint(output: &str) -> Option<f64> {
    let rest = output.split("Footprint:").nth(1)?.trim_start();
    let mut parts = rest.split_whitespace();
    let value: f64 = parts.next()?.parse().ok()?;
    let mb = match parts.next()? {
        "KB" => value / 1024.0,
        "MB" => value,
        "GB" => value * 1024.0,
        _ => return None,
    };
    (mb.is_finite() && mb > 0.0).then_some(mb)
}

#[cfg(test)]
mod tests;

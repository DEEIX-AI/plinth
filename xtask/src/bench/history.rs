//! 基准结果的历史落盘（JSONL）与跨构建趋势对比。
//!
//! 默认使用最近一次通过的记录。显式指定 `--compare` 时，使用该文件最近一条有效记录。

use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions, create_dir_all};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// 触发趋势退化预警的最小相对增幅（百分比）。
const REGRESSION_PCT: f64 = 15.0;

/// 旧版记录没有分层，只作为同名指标的数值基线。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tier {
    P0,
    P1,
    P2,
    #[default]
    Legacy,
}

/// 单项基准指标的测量结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricSample {
    /// 稳定的机器可读指标键（如 `live_typing_long_md_p95_ms`）。
    pub key: String,
    /// 实测数值。
    pub value: f64,
    /// 指标单位（`ms`、`MB` 等）。
    pub unit: String,
    /// 只有 P0 使用绝对预算。
    pub budget: Option<f64>,
    #[serde(default)]
    pub tier: Tier,
}

/// 一次运行的完整记录或压力档案。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchRecord {
    /// 构建对应的 git 短提交哈希（不可用时为 `"unknown"`）。
    pub commit: String,
    /// 记录时刻（Unix 秒时间戳）。
    pub timestamp_s: u64,
    /// 整轮门禁的结论。单独归档压力样本时也保留这个值。
    pub all_passed: bool,
    /// 完整记录包含所有指标，压力档案只包含 P2。
    pub metrics: Vec<MetricSample>,
}

/// 单项指标相对历史基线的变化。
#[derive(Debug, Clone, PartialEq)]
pub struct TrendDiff {
    /// 指标键。
    pub key: String,
    /// 指标单位。
    pub unit: String,
    /// 基线值。
    pub baseline: f64,
    /// 当前值。
    pub current: f64,
    /// 绝对变化量（`current - baseline`）。
    pub delta: f64,
    /// 相对变化百分比。
    pub pct: f64,
    pub tier: Tier,
    /// 是否达到显著退化阈值。
    pub regressed: bool,
}

impl BenchRecord {
    fn valid(&self) -> bool {
        let valid_number = |n: f64| n.is_finite() && n >= 0.0;
        !self.metrics.is_empty()
            && self.metrics.iter().all(|m| {
                valid_number(m.value)
                    && m.budget.is_none_or(valid_number)
                    && (m.tier != Tier::P0 || m.budget.is_some())
            })
    }

    pub(super) fn to_json_line(&self) -> Result<String, String> {
        // JSON 会把非有限浮点数写成 null，不能让无效预算看起来像未设预算。
        if !self.valid() {
            return Err("基准记录缺少指标或包含无效的读数或预算".into());
        }
        serde_json::to_string(self).map_err(|e| format!("序列化基准记录失败：{e}"))
    }

    pub(super) fn from_json_line(line: &str) -> Option<Self> {
        serde_json::from_str::<Self>(line).ok().filter(Self::valid)
    }
}

/// 将单条基准记录追加到 JSONL 文件（父目录不存在时自动创建）。
pub fn append_history(path: &Path, record: &BenchRecord) -> Result<(), String> {
    let line = record.to_json_line()?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        create_dir_all(parent).map_err(|e| format!("创建基准历史目录失败：{e}"))?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("打开基准历史文件失败：{e}"))?;
    append_line(&mut file, line).map_err(|e| format!("追加基准记录失败：{e}"))
}

fn append_line(file: &mut File, mut line: String) -> io::Result<()> {
    // 上一轮可能在换行前中断。只检查末字节，保留原有内容，把新记录写到独立的一行。
    if file.metadata()?.len() > 0 {
        file.seek(SeekFrom::End(-1))?;
        let mut last = [0];
        file.read_exact(&mut last)?;
        if last[0] != b'\n' {
            line.insert(0, '\n');
        }
    }
    line.push('\n');
    file.write_all(line.as_bytes())
}

/// 读取 JSONL 历史文件中最近一条有效记录；文件不存在或为空时返回 `Ok(None)`。
pub fn read_latest(path: &Path, passing_only: bool) -> Result<Option<BenchRecord>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let content = std::fs::read(path).map_err(|e| format!("读取基准历史文件失败：{e}"))?;
    // 按行验证 UTF-8，避免截断的多字节字符导致整份历史无法读取。
    for line in content.rsplit(|&b| b == b'\n') {
        if !line.is_empty()
            && let Ok(text) = std::str::from_utf8(line)
            && let Some(record) = BenchRecord::from_json_line(text)
            && (!passing_only || record.all_passed)
        {
            return Ok(Some(record));
        }
    }
    Ok(None)
}

/// 对比当前构建与基线记录的同名指标，计算差值、百分比变化与退化标记。
pub fn compare_records(baseline: &BenchRecord, current: &BenchRecord) -> Vec<TrendDiff> {
    let mut diffs = Vec::new();
    for cur in &current.metrics {
        let Some(base) = baseline
            .metrics
            .iter()
            .find(|m| m.key == cur.key && m.unit == cur.unit)
        else {
            continue;
        };
        let delta = cur.value - base.value;
        let pct = if base.value.abs() > 1e-9 {
            delta / base.value * 100.0
        } else {
            0.0
        };
        let noise_floor = match cur.unit.as_str() {
            "ms" if cur.key.starts_with("search_first_") || cur.key == "paste_article_ms" => 5.0,
            "ms" => 0.25,
            "MB" => 2.0,
            _ => 0.1,
        };
        // 同一个提交的重复测量用于展示波动，预算超限仍由 bench 独立判定。
        let same_commit = baseline.commit == current.commit
            && baseline.commit != "unknown"
            && !baseline.commit.ends_with("-dirty");
        let regressed = !same_commit && pct > REGRESSION_PCT && delta > noise_floor;
        diffs.push(TrendDiff {
            key: cur.key.clone(),
            tier: cur.tier,
            unit: cur.unit.clone(),
            baseline: base.value,
            current: cur.value,
            delta,
            pct,
            regressed,
        });
    }
    diffs
}

/// 将趋势对比结果输出到标准输出。
pub fn print_comparison(baseline: &BenchRecord, diffs: &[TrendDiff]) {
    if diffs.is_empty() {
        return;
    }
    println!();
    println!(
        "趋势对比（基线提交 {}，时间戳 {}）：",
        baseline.commit, baseline.timestamp_s
    );
    for diff in diffs {
        let flag = if diff.regressed && diff.tier == Tier::P1 {
            " ✗ P1 明显退化"
        } else if diff.regressed {
            " ⚠ 退化预警"
        } else {
            ""
        };
        println!(
            "  {:?} {:<32} {:>7.2} -> {:>7.2}{} ({:+.2}{}, {:+.1}%){flag}",
            diff.tier,
            diff.key,
            diff.baseline,
            diff.current,
            diff.unit,
            diff.delta,
            diff.unit,
            diff.pct,
        );
    }
}

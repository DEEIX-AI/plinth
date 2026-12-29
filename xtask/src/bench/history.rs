//! 基准结果的历史落盘（JSONL）与跨构建趋势对比。
//!
//! 默认使用最近一次通过或仅建档的记录。显式指定 `--compare` 时，使用该文件最近一条有效记录。

use super::diagnostics::Diagnostics;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Diagnostics>,
    #[serde(default)]
    pub tier: Tier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Passed,
    Failed,
    Recorded,
    Incomparable,
}

/// 压力档案也保留整轮的 P1 覆盖情况。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assessment {
    pub verdict: Verdict,
    pub p1_compared: usize,
    pub p1_total: usize,
}

/// 一次运行的完整记录或压力档案。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchRecord {
    /// 构建对应的 git 短提交哈希（不可用时为 `"unknown"`）。
    pub commit: String,
    /// 记录时刻（Unix 秒时间戳）。
    pub timestamp_s: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub standard: Option<super::standard::Profile>,
    /// 旧记录只有 `all_passed`，无法还原当时的对比覆盖率。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assessment: Option<Assessment>,
    /// 兼容旧读取器，只有完整通过时为 true。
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
    pub pct: Option<f64>,
    pub tier: Tier,
    /// 是否达到显著退化阈值。
    pub regressed: bool,
    diagnostic_summary: Option<String>,
}

impl BenchRecord {
    pub(super) fn assess(
        &mut self,
        diffs: &[TrendDiff],
        explicit: bool,
    ) -> Result<Assessment, String> {
        let p1_total = self.p1_count();
        let p1_compared = diffs.iter().filter(|d| d.tier == Tier::P1).count();
        let verdict =
            if self.over_budget() || diffs.iter().any(|d| d.tier == Tier::P1 && d.regressed) {
                Verdict::Failed
            } else if p1_compared == p1_total && p1_total > 0 {
                Verdict::Passed
            } else if explicit {
                Verdict::Incomparable
            } else {
                // 首次运行或新增指标时建立本地基线，下一次即可完整对比。
                Verdict::Recorded
            };
        let assessment = Assessment {
            verdict,
            p1_compared,
            p1_total,
        };
        self.all_passed = verdict == Verdict::Passed;
        self.assessment = Some(assessment);
        self.validate()?;
        Ok(assessment)
    }

    fn p1_count(&self) -> usize {
        self.metrics.iter().filter(|m| m.tier == Tier::P1).count()
    }

    fn over_budget(&self) -> bool {
        self.metrics
            .iter()
            .any(|m| m.tier == Tier::P0 && m.budget.is_some_and(|limit| m.value > limit))
    }

    pub(super) fn stress_only(&self) -> bool {
        self.metrics.iter().all(|m| m.tier == Tier::P2)
    }

    /// 本地建档成功后可用作下次基线，但不宣称全部通过。
    pub(super) fn succeeded(&self) -> bool {
        self.all_passed
            || self
                .assessment
                .is_some_and(|a| a.verdict == Verdict::Recorded)
    }

    fn validate(&self) -> Result<(), String> {
        if self.metrics.is_empty() {
            return Err("基准记录没有指标".into());
        }
        let valid_number = |n: f64| n.is_finite() && n >= 0.0;
        let mut keys = HashSet::new();
        for m in &self.metrics {
            if m.key.trim().is_empty() || m.unit.trim().is_empty() {
                return Err("基准指标缺少名称或单位".into());
            }
            if !keys.insert(&m.key) {
                return Err(format!("基准指标重复：{}", m.key));
            }
            if m.diagnostics
                .as_ref()
                .is_some_and(|d| m.unit != "ms" || !d.valid(m.value))
            {
                return Err(format!("{} 的诊断数据无效", m.key));
            }
            // JSON 会把非有限浮点数写成 null，不能让无效预算看起来像未设预算。
            if !valid_number(m.value)
                || m.budget.is_some_and(|b| !valid_number(b))
                || (m.tier == Tier::P0 && m.budget.is_none())
            {
                return Err(format!("{} 的读数或预算无效", m.key));
            }
        }
        if let Some(a) = self.assessment {
            let complete = a.p1_compared == a.p1_total && a.p1_total > 0;
            let consistent = match a.verdict {
                Verdict::Passed => complete && !self.over_budget(),
                Verdict::Recorded | Verdict::Incomparable => !complete && !self.over_budget(),
                Verdict::Failed => true,
            };
            if !consistent
                || a.p1_compared > a.p1_total
                || (!self.stress_only() && self.p1_count() != a.p1_total)
                || self.all_passed != (a.verdict == Verdict::Passed)
            {
                return Err("基准判定与覆盖情况不一致".into());
            }
        }
        Ok(())
    }

    pub(super) fn to_json_line(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string(self).map_err(|e| format!("序列化基准记录失败：{e}"))
    }

    pub(super) fn from_json_line(line: &str) -> Option<Self> {
        let record: Self = serde_json::from_str(line).ok()?;
        record.validate().ok()?;
        Some(record)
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
pub fn read_latest(path: &Path, automatic: bool) -> Result<Option<BenchRecord>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let content = std::fs::read(path).map_err(|e| format!("读取基准历史文件失败：{e}"))?;
    // 按行验证 UTF-8，避免截断的多字节字符导致整份历史无法读取。
    for line in content.rsplit(|&b| b == b'\n') {
        if !line.is_empty()
            && let Ok(text) = std::str::from_utf8(line)
            && let Some(record) = BenchRecord::from_json_line(text)
            && (!automatic || (record.succeeded() && !record.stress_only()))
        {
            return Ok(Some(record));
        }
    }
    Ok(None)
}

/// 对比当前构建与基线记录的同名指标，计算差值、百分比变化与退化标记。
pub fn compare_records(baseline: &BenchRecord, current: &BenchRecord) -> Vec<TrendDiff> {
    // 标准测试可区分同一提交的不同构建，也能识别预构建程序的重复测量。
    let repeated = match (&baseline.standard, &current.standard) {
        (Some(a), Some(b)) => a.same_build(b),
        (None, None) => {
            baseline.commit == current.commit
                && baseline.commit != "unknown"
                && !baseline.commit.ends_with("-dirty")
        }
        _ => false,
    };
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
        let pct = (base.value > 0.0)
            .then(|| delta / base.value * 100.0)
            .filter(|pct| pct.is_finite());
        let noise_floor = match cur.unit.as_str() {
            "ms" if cur.key.starts_with("search_first_") || cur.key == "paste_article_ms" => 5.0,
            "ms" => 0.25,
            "MB" => 2.0,
            _ => 0.1,
        };
        // 滚轮滞后可以从零开始。按基线值换算差值，避免把无定义的百分比当成零增长。
        let regressed =
            !repeated && delta > base.value * (REGRESSION_PCT / 100.0) && delta > noise_floor;
        diffs.push(TrendDiff {
            key: cur.key.clone(),
            tier: cur.tier,
            unit: cur.unit.clone(),
            baseline: base.value,
            current: cur.value,
            delta,
            pct,
            regressed,
            diagnostic_summary: base
                .diagnostics
                .as_ref()
                .zip(cur.diagnostics.as_ref())
                .and_then(|(old, new)| old.comparison(new)),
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
        let pct = diff
            .pct
            .map_or_else(|| "—".to_owned(), |p| format!("{p:+.1}%"));
        println!(
            "  {:?} {:<32} {:>7.2} -> {:>7.2}{} ({:+.2}{}, {pct}){flag}",
            diff.tier, diff.key, diff.baseline, diff.current, diff.unit, diff.delta, diff.unit,
        );
        if let Some(summary) = &diff.diagnostic_summary {
            println!("     {summary}");
        }
    }
}

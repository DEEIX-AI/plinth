//! 发布前对照只读一条固定基线。日常历史仍按行追加和恢复。

use super::{BenchRecord, MetricSample, STANDARD_RUNS, Verdict};
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Write};
use std::path::Path;

#[cfg(target_os = "macos")]
mod capture;
#[cfg(target_os = "macos")]
pub(super) use capture::Run;

// 与早期记录相比，这一版还核对测试工具、搜索工作区和文稿配图。
const PROTOCOL: &str = "standard-v2";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Profile {
    protocol: String,
    runs: usize,
    terminal: bool,
    host: Host,
    screen: Screen,
    inputs: Inputs,
    // 对照结果指向实际使用的基线程序，不允许把重试结果误当成原始基线。
    compared_to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Host {
    hardware: String,
    os_build: String,
    power: String,
    low_power: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Screen {
    pub(super) mode: String,
    pub(super) document_px: String,
    pub(super) workspace_px: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Inputs {
    runner_sha256: String,
    samples_sha256: String,
    binary_sha256: String,
    pty_sha256: String,
}

impl Profile {
    pub(super) fn same_build(&self, other: &Self) -> bool {
        self.inputs.binary_sha256 == other.inputs.binary_sha256
            && self.inputs.pty_sha256 == other.inputs.pty_sha256
    }

    #[cfg(any(target_os = "macos", test))]
    fn check_inputs(&self, host: &Host, inputs: &Inputs) -> Result<(), String> {
        if &self.host != host {
            return Err("硬件、系统构建或供电状态与标准基线不一致".into());
        }
        if self.inputs.runner_sha256 != inputs.runner_sha256
            || self.inputs.samples_sha256 != inputs.samples_sha256
        {
            return Err("测试工具或样本与标准基线不一致，请用同一套工具和样本重测两版".into());
        }
        Ok(())
    }
}

fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn baseline(
    output: &Path,
    compare: Option<&Path>,
) -> Result<Option<BenchRecord>, String> {
    for path in [output, &output.with_extension("stress.jsonl")] {
        match path.symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(format!("检查标准记录失败：{e}")),
            Ok(_) => {
                return Err(format!(
                    "标准记录不可追加或覆盖，请换用新路径 {}",
                    path.display()
                ));
            }
        }
    }
    let Some(path) = compare else { return Ok(None) };
    let text = std::fs::read_to_string(path).map_err(|e| format!("读取标准基线失败：{e}"))?;
    let record = BenchRecord::from_json_line(&text).ok_or("标准基线必须是一条完整的 JSON 记录")?;
    let profile = record
        .standard
        .as_ref()
        .ok_or("请用 --standard 重新测量基线")?;
    let inputs = &profile.inputs;
    if profile.protocol != PROTOCOL
        || profile.runs != STANDARD_RUNS
        || !profile.terminal
        || profile.compared_to.is_some()
        || record.stress_only()
        || !record.assessment.is_some_and(|a| {
            a.p1_total > 0
                && a.p1_compared == 0
                && matches!(a.verdict, Verdict::Recorded | Verdict::Failed)
        })
        || ![
            &inputs.binary_sha256,
            &inputs.pty_sha256,
            &inputs.runner_sha256,
            &inputs.samples_sha256,
        ]
        .into_iter()
        .all(|s| digest(s))
    {
        return Err("请指定同一协议下独立建档的完整标准基线".into());
    }
    Ok(Some(record))
}

pub(super) fn check_metrics(base: &[MetricSample], current: &[MetricSample]) -> Result<(), String> {
    // 两侧都已通过 BenchRecord 的唯一键检查，顺序不参与判定。
    if base.len() != current.len()
        || !current.iter().all(|m| {
            base.iter().any(|b| {
                m.key == b.key && m.unit == b.unit && m.tier == b.tier && m.budget == b.budget
            })
        })
    {
        return Err("标准基线的指标、分层、单位或预算发生变化，请用同一版工具重测两版".into());
    }
    Ok(())
}

pub(super) fn write_new(path: &Path, record: &BenchRecord) -> Result<(), String> {
    let line = record.to_json_line()?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    writeln!(tmp, "{line}").map_err(|e| e.to_string())?;
    tmp.persist_noclobber(path)
        .map_err(|e| format!("新建标准记录 {} 失败：{e}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests;

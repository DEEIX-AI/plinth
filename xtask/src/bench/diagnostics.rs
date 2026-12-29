//! 诊断随原指标归档，不参与预算、退化判定或标准基线的指标集合匹配。

use super::field;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Diagnostics {
    Frames(FramePeak),
    /// 按实际采样顺序保存到首帧为止的七段耗时，不含预热和系统时间戳。
    Startup(Vec<Startup>),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct Startup {
    process_entry_ms: f64,
    config_open_ms: f64,
    event_loop_ms: f64,
    app_state_ms: f64,
    window_ms: f64,
    hidden_draw_ms: f64,
    first_present_ms: f64,
}

impl Startup {
    fn parts(&self) -> [f64; 7] {
        [
            self.process_entry_ms,
            self.config_open_ms,
            self.event_loop_ms,
            self.app_state_ms,
            self.window_ms,
            self.hidden_draw_ms,
            self.first_present_ms,
        ]
    }
}

pub(super) fn median_ms(values: &mut [f64]) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    let len = values.len();
    values[(len - 1) / 2].midpoint(values[len / 2])
}

impl From<[f64; 7]> for Startup {
    fn from(
        [
            process_entry_ms,
            config_open_ms,
            event_loop_ms,
            app_state_ms,
            window_ms,
            hidden_draw_ms,
            first_present_ms,
        ]: [f64; 7],
    ) -> Self {
        Self {
            process_entry_ms,
            config_open_ms,
            event_loop_ms,
            app_state_ms,
            window_ms,
            hidden_draw_ms,
            first_present_ms,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) struct FramePeak {
    max_ms: f64,
    // 较早的程序只报告最大值。分段必须来自同一帧，不能用各阶段 P95 补齐。
    #[serde(skip_serializing_if = "Option::is_none")]
    peak: Option<PeakFrame>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct PeakFrame {
    frame: u16,
    parse_ms: f64,
    layout_ms: f64,
    draw_ms: f64,
    present_ms: f64,
    other_ms: f64,
}

pub(super) const FRAME_COUNT: u16 = 300;

fn valid_ms(ms: f64) -> bool {
    ms.is_finite() && ms >= 0.0
}

impl FramePeak {
    pub(super) fn parse(output: &str, p95: f64) -> Result<Option<Self>, String> {
        let has_peak = output.split_whitespace().any(|s| s.starts_with("peak_"));
        if !has_peak && !output.split_whitespace().any(|s| s.starts_with("max_ms=")) {
            return Ok(None);
        }
        let required = |key| field(output, key).ok_or_else(|| format!("{key} 缺失、重复或无效"));
        let max_ms = required("max_ms")?;
        let peak = if has_peak {
            let frame = required("peak_frame")?;
            if frame.fract() != 0.0 || !(1.0..=f64::from(FRAME_COUNT)).contains(&frame) {
                return Err("峰值帧序号无效".into());
            }
            Some(PeakFrame {
                frame: frame as u16,
                parse_ms: required("peak_parse_ms")?,
                layout_ms: required("peak_layout_ms")?,
                draw_ms: required("peak_draw_ms")?,
                present_ms: required("peak_present_ms")?,
                other_ms: required("peak_other_ms")?,
            })
        } else {
            None
        };
        let result = Self { max_ms, peak };
        if !result.valid(p95) {
            return Err("最大帧耗时与 P95 或峰值帧分段不一致".into());
        }
        Ok(Some(result))
    }

    fn valid(&self, p95: f64) -> bool {
        valid_ms(self.max_ms)
            && self.max_ms >= p95
            && self.peak.is_none_or(|p| {
                let parts = [p.parse_ms, p.layout_ms, p.draw_ms, p.present_ms, p.other_ms];
                // 五个分段与总时长分别舍入到 0.01 ms。
                (1..=FRAME_COUNT).contains(&p.frame)
                    && parts.into_iter().all(valid_ms)
                    && (parts.iter().sum::<f64>() - self.max_ms).abs() <= 0.030_001
            })
    }

    pub(super) fn print(&self) {
        print!("  最大帧 {:.2}ms", self.max_ms);
        if let Some(p) = self.peak {
            print!(
                "（第 {} 帧）解析 {:.2} 排版 {:.2} 绘制 {:.2} 呈现 {:.2} 其他 {:.2} ms",
                p.frame, p.parse_ms, p.layout_ms, p.draw_ms, p.present_ms, p.other_ms
            );
        }
        println!();
    }
}

impl Diagnostics {
    pub(super) fn startup(samples: Vec<Startup>, runs: usize) -> Result<Option<Self>, String> {
        if samples.is_empty() {
            return Ok(None);
        }
        if samples.len() != runs {
            return Err("部分启动样本缺少分段".into());
        }
        Ok(Some(Self::Startup(samples)))
    }

    pub(super) fn valid(&self, value: f64) -> bool {
        match self {
            Self::Frames(peak) => peak.valid(value),
            Self::Startup(samples) => {
                !samples.is_empty() && samples.iter().all(|s| s.parts().into_iter().all(valid_ms))
            }
        }
    }

    pub(super) fn comparison(&self, current: &Self) -> Option<String> {
        match (self, current) {
            (Self::Frames(a), Self::Frames(b)) => Some(format!(
                "最大帧 {:.2} → {:.2} ms（{:+.2}）",
                a.max_ms,
                b.max_ms,
                b.max_ms - a.max_ms
            )),
            (Self::Startup(a), Self::Startup(b)) => {
                // 每一段单独取中位数，不能把它们相加当作首屏耗时。
                let stage = |runs: &[Startup], i: usize| {
                    let mut times: Vec<_> = runs.iter().map(|s| s.parts()[i]).collect();
                    median_ms(&mut times)
                };
                let labels = [
                    "入口",
                    "配置与打开",
                    "事件循环",
                    "应用状态",
                    "窗口",
                    "预绘",
                    "呈现",
                ];
                let changes = labels
                    .iter()
                    .enumerate()
                    .map(|(i, label)| format!("{label} {:+.3}", stage(b, i) - stage(a, i)))
                    .collect::<Vec<_>>();
                Some(format!("启动分段中位数变化（ms） {}", changes.join("，")))
            }
            _ => None,
        }
    }
}

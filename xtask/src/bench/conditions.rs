//! 只在启动子进程前等待空闲，不按采样值丢弃或重测慢样本。

use super::standard::Screen;
use std::cell::OnceCell;
use std::process::Command;
use std::time::{Duration, Instant};

pub(super) struct Conditions {
    power: String,
    display: OnceCell<String>,
    document: OnceCell<String>,
    workspace: OnceCell<String>,
    requested: Option<String>,
    internal: OnceCell<(String, Option<Screen>)>,
}

impl Conditions {
    pub(super) fn current() -> Result<Self, String> {
        let power = power_source()?;
        println!("macOS 供电 {power}");
        let requested = std::env::var_os("PLINTH_BENCH_DISPLAY")
            .map(|s| s.into_string().map_err(|_| "无法识别 PLINTH_BENCH_DISPLAY"))
            .transpose()?;
        Ok(Self {
            power,
            display: OnceCell::new(),
            internal: OnceCell::new(),
            document: OnceCell::new(),
            workspace: OnceCell::new(),
            requested,
        })
    }

    pub(super) fn require_internal(
        &self,
        id: String,
        expected: Option<Screen>,
    ) -> Result<(), String> {
        self.internal
            .set((id, expected))
            .map_err(|_| "重复指定标准显示器".into())
    }

    pub(super) fn screen(&self) -> Result<Screen, String> {
        let (_, mode) = self
            .display
            .get()
            .and_then(|s| s.split_once(':'))
            .ok_or("缺少显示器读数")?;
        Ok(Screen {
            mode: mode.to_owned(),
            document_px: self.document.get().ok_or("缺少文档窗口读数")?.clone(),
            workspace_px: self.workspace.get().ok_or("缺少工作区窗口读数")?.clone(),
        })
    }

    pub(super) fn check_display(&self, text: &str, document: bool) -> Result<(), String> {
        let marker = display_marker(text, self.requested.as_deref())?;
        // 同一屏幕上的独立文档窗口和工作区窗口各自有不同的默认尺寸。
        let (screen, pixels) = if marker == LEGACY {
            (marker.to_owned(), marker)
        } else {
            let (screen, window) = marker.rsplit_once(':').ok_or("缺少窗口像素")?;
            let (pixels, scale) = window.split_once('@').ok_or("缺少窗口缩放")?;
            if screen.is_empty() || pixels.is_empty() || scale.is_empty() {
                return Err("显示器报告不完整".into());
            }
            (format!("{screen}@{scale}"), pixels)
        };
        if let Some((id, expected)) = self.internal.get() {
            let (actual, mode) = screen
                .split_once(':')
                .ok_or("标准测试要求程序报告实测窗口")?;
            if actual != id || mode.contains(":0mHz@") {
                return Err(
                    "标准测试需要在内屏上测量并报告刷新率，请检查 PLINTH_BENCH_DISPLAY".into(),
                );
            }
            if let Some(base) = expected {
                let size = if document {
                    &base.document_px
                } else {
                    &base.workspace_px
                };
                if mode != base.mode || pixels != size {
                    return Err("内屏模式、缩放或窗口大小与标准基线不一致".into());
                }
            }
        }
        let first = self.display.get_or_init(|| screen.clone());
        if first != &screen {
            return Err(format!("屏幕、刷新率或缩放发生变化，{first} → {screen}"));
        }
        let (kind, size) = if document {
            ("独立文档", &self.document)
        } else {
            ("工作区", &self.workspace)
        };
        let expected = size.get_or_init(|| {
            println!("macOS 基准屏幕 {kind} {marker}");
            pixels.to_owned()
        });
        if expected != pixels {
            return Err(format!("{kind}窗口像素发生变化，{expected} → {pixels}"));
        }
        Ok(())
    }

    pub(super) fn check_power(&self) -> Result<(), String> {
        let now = power_source()?;
        if now != self.power {
            return Err(format!("采样期间供电变化，{} → {now}", self.power));
        }
        Ok(())
    }

    pub(super) fn settle(&self) -> Result<(), String> {
        let cores = std::thread::available_parallelism()
            .map_err(|e| e.to_string())?
            .get();
        let start = Instant::now();
        let mut quiet = Quiet::default();
        loop {
            if start.elapsed() >= Duration::from_secs(120) {
                return Err("仍有编译任务或 CPU 持续繁忙，停止采样".into());
            }
            let output = Command::new("/bin/ps")
                .args(["-A", "-o", "%cpu=,comm="])
                .env("LC_ALL", "C")
                .output()
                .map_err(|e| e.to_string())?;
            if !output.status.success() {
                return Err("无法读取 macOS 负载".into());
            }
            let reading = idle_load(&String::from_utf8_lossy(&output.stdout), cores)?;
            if let Some((first, last)) = quiet.observe(reading) {
                println!(
                    "  采样前 CPU {first:.1}% → {last:.1}%，等待 {:.2}s",
                    start.elapsed().as_secs_f32()
                );
                break;
            }
            std::thread::sleep(if reading.is_some() {
                Duration::from_millis(250)
            } else {
                Duration::from_secs(2)
            });
        }
        self.check_power()
    }
}

const LEGACY: &str = "旧程序未报告，无法核验";

fn display_marker<'a>(text: &'a str, requested: Option<&str>) -> Result<&'a str, &'static str> {
    let mut values = text
        .split_whitespace()
        .filter_map(|s| s.strip_prefix("bench_display="));
    let first = values.next();
    if values.next().is_some() {
        return Err("基准进程报告了多个显示器");
    }
    match first {
        Some("unavailable" | "") => Err("未能唯一匹配基准显示器，请检查 PLINTH_BENCH_DISPLAY"),
        Some("misplaced") => Err("基准窗口未在指定显示器上呈现"),
        Some(marker) if requested.is_some() && marker.split(':').nth(1) != requested => {
            Err("实际显示器不符合 PLINTH_BENCH_DISPLAY")
        }
        Some(marker) => Ok(marker),
        None if requested.is_some() => Err("被测程序没有确认 PLINTH_BENCH_DISPLAY 指定的显示器"),
        None => Ok(LEGACY),
    }
}

fn power_source() -> Result<String, String> {
    let output = Command::new("/usr/bin/pmset")
        .args(["-g", "batt"])
        .output()
        .map_err(|e| e.to_string())?;
    let line = String::from_utf8_lossy(&output.stdout);
    let source = line.lines().next().unwrap_or_default().trim();
    if !output.status.success() || source.is_empty() {
        return Err("无法读取 macOS 供电状态".into());
    }
    Ok(source.to_owned())
}

// 单次进程快照可能刚好落在两个负载高峰之间。只在连续两次空闲后启动，
// 中途遇到繁忙或编译就重新计数。不根据已经测得的耗时筛选样本。
#[derive(Default)]
struct Quiet(Option<f64>);

impl Quiet {
    fn observe(&mut self, reading: Option<f64>) -> Option<(f64, f64)> {
        std::mem::replace(&mut self.0, reading).zip(reading)
    }
}

/// 返回所有逻辑核的合计占用百分比，编译或繁忙时返回 None。
fn idle_load(snapshot: &str, cores: usize) -> Result<Option<f64>, String> {
    let mut cpu = 0.0;
    let mut seen = false;
    for line in snapshot.lines().filter(|line| !line.trim().is_empty()) {
        let (percent, process) = line
            .trim_start()
            .split_once(char::is_whitespace)
            .ok_or("无法识别进程信息")?;
        let usage = percent.parse::<f64>().map_err(|e| e.to_string())?;
        if !usage.is_finite() || usage < 0.0 {
            return Err("无效的 CPU 读数".into());
        }
        seen = true;
        cpu += usage;
        if matches!(
            process.trim().rsplit('/').next(),
            Some(
                "rustc"
                    | "rustdoc"
                    | "clippy-driver"
                    | "clang"
                    | "clang++"
                    | "ld"
                    | "swiftc"
                    | "swift-frontend"
            )
        ) {
            return Ok(None);
        }
    }
    if !seen {
        return Err("进程列表为空".into());
    }
    // ps 以单核为 100%。其他进程占用超过三分之一时，窗口创建和呈现仍有明显波动。
    let percent = cpu / cores as f64;
    Ok((percent < 100.0 / 3.0).then_some(percent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_binaries_cannot_confirm_an_explicit_display() {
        assert!(display_marker("PLINTH main_entry_epoch_ms=10", None).is_ok());
        let requested = Some("2560x1440");
        assert!(display_marker("PLINTH main_entry_epoch_ms=10", requested).is_err());
        assert!(
            display_marker(
                "PLINTH bench_display=1:3024x1964:120000mHz:2560x1640@2",
                requested
            )
            .is_err()
        );
        for value in ["", "misplaced", "unavailable", "1 bench_display=1"] {
            assert!(display_marker(&format!("PLINTH bench_display={value}"), None).is_err());
        }
    }

    fn conditions() -> Conditions {
        Conditions {
            power: String::new(),
            display: OnceCell::new(),
            internal: OnceCell::new(),
            document: OnceCell::new(),
            workspace: OnceCell::new(),
            requested: None,
        }
    }

    #[test]
    fn standard_checks_actual_internal_display_and_both_window_sizes() {
        let c = conditions();
        let expected = Screen {
            mode: "2880x1800:120000mHz@2".into(),
            workspace_px: "2304x1600".into(),
            document_px: "1600x1400".into(),
        };
        c.require_internal("7".into(), Some(expected.clone()))
            .unwrap();
        let workspace = "PLINTH bench_display=7:2880x1800:120000mHz:2304x1600@2";
        assert!(c.check_display("", false).is_err());
        assert!(
            c.check_display(&workspace.replace("7:", "1:"), false)
                .is_err()
        );
        assert!(
            c.check_display(&workspace.replace("120000", "60000"), false)
                .is_err()
        );
        c.check_display(workspace, false).unwrap();
        assert!(c.check_display(workspace, true).is_err());
        c.check_display(&workspace.replace("2304x1600", "1600x1400"), true)
            .unwrap();
        assert_eq!(c.screen().unwrap(), expected);
    }

    #[test]
    fn a_changed_display_scale_or_window_invalidates_the_run() {
        let conditions = conditions();
        let sample = "PLINTH bench_display=1:2560x1440:144000mHz:1280x820@1";
        conditions.check_display(sample, false).unwrap();
        conditions.check_display(sample, false).unwrap();
        let doc = sample.replace("1280x820", "660x880");
        assert!(
            conditions
                .check_display(&doc.replace("@1", "@2"), true)
                .is_err()
        );
        conditions.check_display(&doc, true).unwrap();
        assert!(conditions.check_display(sample, true).is_err());
        assert!(conditions.check_display(&doc, false).is_err());
        assert!(conditions.check_display("", false).is_err());
        for (from, to) in [
            ("1:", "2:"),
            ("144000", "60000"),
            ("820", "640"),
            ("@1", "@2"),
        ] {
            assert!(
                conditions
                    .check_display(&sample.replace(from, to), false)
                    .is_err()
            );
        }
        conditions.check_display(sample, false).unwrap();
    }

    #[test]
    fn one_idle_snapshot_after_a_spike_cannot_start_a_run() {
        let mut quiet = Quiet::default();
        assert_eq!(quiet.observe(Some(20.0)), None);
        assert_eq!(quiet.observe(None), None);
        assert_eq!(quiet.observe(Some(25.0)), None);
        assert_eq!(quiet.observe(Some(23.0)), Some((25.0, 23.0)));
    }

    #[test]
    fn distinguishes_parent_cargo_from_compilation_and_busy_hosts() {
        assert_eq!(
            idle_load("  0.0 /bin/cargo\n 80.0 /Some App/Helper", 4).unwrap(),
            Some(20.0)
        );
        assert!(idle_load("270.0 /Some App/Helper", 8).unwrap().is_none());
        assert!(idle_load("0.0 /bin/rustc", 8).unwrap().is_none());
        assert!(
            idle_load("10.0 /bin/other\n90.0 /bin/worker", 2)
                .unwrap()
                .is_none()
        );
        assert!(idle_load("", 4).is_err());
        assert!(idle_load("NaN app", 4).is_err());
    }

    #[test]
    fn macos_compilers_cannot_pass_during_idle_gaps() {
        for name in [
            "swift-frontend",
            "swiftc",
            "clang",
            "clang++",
            "rustc",
            "rustdoc",
            "clippy-driver",
            "ld",
        ] {
            assert!(
                idle_load(&format!("0.0 /bin/{name}"), 8).unwrap().is_none(),
                "{name}"
            );
        }
    }
}

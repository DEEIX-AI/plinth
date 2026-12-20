//! 只在启动子进程前等待空闲，不按采样值丢弃或重测慢样本。

use std::process::Command;
use std::time::{Duration, Instant};

pub(super) struct Conditions {
    power: String,
}

impl Conditions {
    pub(super) fn current() -> Result<Self, String> {
        let power = power_source()?;
        println!("macOS 供电 {power}");
        Ok(Self { power })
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

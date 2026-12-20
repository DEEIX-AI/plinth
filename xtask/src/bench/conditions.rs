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
        loop {
            let output = Command::new("/bin/ps")
                .args(["-A", "-o", "%cpu=,comm="])
                .env("LC_ALL", "C")
                .output()
                .map_err(|e| e.to_string())?;
            if !output.status.success() {
                return Err("无法读取 macOS 负载".into());
            }
            if !busy(&String::from_utf8_lossy(&output.stdout), cores)? {
                break;
            }
            if start.elapsed() > Duration::from_secs(120) {
                return Err("仍有编译任务或 CPU 持续繁忙，停止采样".into());
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        if start.elapsed() >= Duration::from_secs(2) {
            println!("  等待空闲 {:.1}s", start.elapsed().as_secs_f32());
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

fn busy(snapshot: &str, cores: usize) -> Result<bool, String> {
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
            Some("rustc" | "rustdoc" | "clippy-driver" | "clang" | "clang++" | "ld")
        ) {
            return Ok(true);
        }
    }
    if !seen {
        return Err("进程列表为空".into());
    }
    // ps 以单核为 100%，为编辑器和窗口服务留出至少一半的 CPU。
    Ok(cpu >= 50.0 * cores as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_parent_cargo_from_compilation_and_busy_hosts() {
        assert!(!busy("  0.0 /bin/cargo\n 99.9 /Some App/Helper", 2).unwrap());
        assert!(busy("0.0 /bin/rustc", 8).unwrap());
        assert!(busy("10.0 /bin/other\n90.0 /bin/worker", 2).unwrap());
        assert!(busy("", 4).is_err());
        assert!(busy("NaN app", 4).is_err());
    }
}

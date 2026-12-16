//! 单独启动被测进程，隔离用户配置并回收超时进程。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{epoch_ms, field, parse_footprint};

pub(super) struct Probe {
    home: PathBuf,
    exe: PathBuf,
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl Probe {
    pub(super) fn new(exe: PathBuf) -> Result<Self, String> {
        let home = std::env::temp_dir().join(format!(
            "plinth-bench-{}-{}",
            std::process::id(),
            epoch_ms() as u64
        ));
        std::fs::create_dir(&home).map_err(|e| e.to_string())?;
        Ok(Self { home, exe })
    }

    pub(super) fn notes(&self, count: usize) -> std::io::Result<PathBuf> {
        let dir = self.home.join(format!("notes-{count}"));
        for i in 0..count {
            let folder = dir.join(format!("{:02}", i % 20));
            if i < 20 {
                std::fs::create_dir_all(&folder)?;
            }
            let word = if i % 10 == 0 {
                "PlinthNeedle"
            } else {
                "Plinth"
            };
            std::fs::write(
                folder.join(format!("{i:05}.md")),
                format!(
                    "# 笔记 {i}\n\n{word}\n\n{}",
                    "整理项目笔记，回顾一周的写作进度。\n\n".repeat(80)
                ),
            )?;
        }
        Ok(dir)
    }

    fn command(&self, file: Option<&Path>, mode: &str) -> Command {
        let mut cmd = Command::new(&self.exe);
        cmd.args(file)
            .env("PLINTH_BENCH", mode)
            .env_remove("PLINTH_BENCH_HUD")
            .env_remove("PLINTH_PTY")
            .env("HOME", &self.home)
            .env("CFFIXED_USER_HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("XDG_CACHE_HOME", self.home.join(".cache"))
            .env("XDG_DATA_HOME", self.home.join(".local/share"))
            .stderr(Stdio::null());
        if cfg!(windows) {
            cmd.env("APPDATA", &self.home)
                .env("LOCALAPPDATA", &self.home);
        }
        cmd
    }

    pub(super) fn run(&self, file: Option<&Path>, mode: &str) -> Result<(f64, String), String> {
        let mut cmd = self.command(file, mode);
        let start = Instant::now();
        let epoch = epoch_ms();
        let mut child = cmd
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        while child.try_wait().map_err(|e| e.to_string())?.is_none() {
            if start.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{mode} {file:?} 在 60 秒内未完成"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!("{mode} {file:?} 异常退出 {}", output.status));
        }
        Ok((epoch, String::from_utf8_lossy(&output.stdout).into_owned()))
    }

    pub(super) fn timed(
        &self,
        file: Option<&Path>,
        mode: &str,
        metric: &str,
    ) -> Result<f64, String> {
        let (start, output) = self.run(file, mode)?;
        let value =
            field(&output, metric).ok_or_else(|| format!("{mode} {file:?} 缺少 {metric}"))?;
        let elapsed = if metric.ends_with("_epoch_ms") {
            value - start
        } else {
            value
        };
        if elapsed < 0.0 {
            return Err(format!("{mode} 系统时钟异常"));
        }
        Ok(elapsed)
    }

    pub(super) fn memory(&self, file: &Path, mode: &str) -> Result<(f64, f64), String> {
        let mut child = self
            .command(Some(file), mode)
            .stdout(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(2500));
        let pid = child.id().to_string();
        let footprint = Command::new("footprint").args(["-p", &pid]).output();
        let rss = Command::new("ps").args(["-o", "rss=", "-p", &pid]).output();
        let _ = child.kill();
        let _ = child.wait();
        let footprint = footprint.map_err(|e| e.to_string())?;
        let rss = rss.map_err(|e| e.to_string())?;
        let mb = parse_footprint(&String::from_utf8_lossy(&footprint.stdout))
            .ok_or("无法解析 footprint 输出")?;
        let kb: f64 = String::from_utf8_lossy(&rss.stdout)
            .trim()
            .parse()
            .map_err(|_| "无法解析 ps 输出")?;
        Ok((mb, kb / 1024.0))
    }
}

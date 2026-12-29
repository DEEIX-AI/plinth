//! 单独启动被测进程，隔离用户配置并回收超时进程。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{diagnostics::Startup, epoch_ms, field, parse_footprint};

pub(super) struct Probe {
    pub(super) home: PathBuf,
    pub(super) exe: PathBuf,
    #[cfg(target_os = "macos")]
    pub(super) conditions: super::conditions::Conditions,
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl Probe {
    pub(super) fn new(exe: PathBuf) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        let conditions = super::conditions::Conditions::current()?;
        let home = std::env::temp_dir().join(format!(
            "plinth-bench-{}-{}",
            std::process::id(),
            epoch_ms() as u64
        ));
        std::fs::create_dir(&home).map_err(|e| e.to_string())?;
        Ok(Self {
            home,
            exe,
            #[cfg(target_os = "macos")]
            conditions,
        })
    }

    pub(super) fn notes_path(&self, count: usize) -> PathBuf {
        self.home.join(format!("notes-{count}"))
    }

    pub(super) fn notes(&self, count: usize) -> std::io::Result<PathBuf> {
        let dir = self.notes_path(count);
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
        // 覆盖 HOME 仍会继承宿主的便携目录、配置与绘制诊断开关。
        for name in [
            "PLINTH_CONFIG_PATH",
            "PLINTH_CONFIG_DIR",
            "PLINTH_STATE_DIR",
            "PLINTH_CACHE_DIR",
            "PLINTH_RUNTIME_DIR",
            "PLINTH_LOCK_DIR",
            "PLINTH_LOGS_DIR",
            "PLINTH_THEME",
            "PLINTH_FONT",
            "PLINTH_FULL_REDRAW",
            "PLINTH_FRAME_LOG",
            "PLINTH_BENCH_HUD",
            "PLINTH_PTY",
        ] {
            cmd.env_remove(name);
        }
        cmd.args(file)
            .env("PLINTH_DATA_ROOT", self.home.join("data"))
            .env("PLINTH_BENCH", mode)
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
        #[cfg(target_os = "macos")]
        self.conditions.settle()?;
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
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        let wall = epoch_ms() - epoch;
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!("{mode} {file:?} 异常退出 {}", output.status));
        }
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        #[cfg(target_os = "macos")]
        self.conditions
            .check_display(&text, file.is_some_and(Path::is_file))?;
        validate_timing(epoch, elapsed, wall, mode, &text)
            .map_err(|e| format!("{mode} {file:?} {e}"))?;
        Ok((epoch, text))
    }

    pub(super) fn timed(
        &self,
        file: Option<&Path>,
        mode: &str,
        metric: &str,
    ) -> Result<(f64, Option<Startup>), String> {
        let (start, output) = self.run(file, mode)?;
        let value =
            field(&output, metric).ok_or_else(|| format!("{mode} {file:?} 缺少 {metric}"))?;
        let startup = if mode == "startup" {
            startup_phases(start, &output)?.map(|parts| {
                println!("  启动分段 ms {parts:.3?}");
                Startup::from(parts)
            })
        } else {
            None
        };
        if metric == "progress_ms" {
            let frames = field(&output, "progress_frames").ok_or("首搜缺少结果呈现帧")?;
            let cpu = field(&output, "progress_cpu_ms").ok_or("缺少首搜 CPU 时间")?;
            println!("  首搜 {value:.1}ms {frames} 帧 CPU {cpu:.1}ms");
        }
        let elapsed = if metric.ends_with("_epoch_ms") {
            value - start
        } else {
            value
        };
        if elapsed < 0.0 {
            return Err(format!("{mode} 系统时钟异常"));
        }
        Ok((elapsed, startup))
    }

    pub(super) fn memory(&self, file: &Path, mode: &str) -> Result<(f64, f64), String> {
        #[cfg(target_os = "macos")]
        self.conditions.settle()?;
        let mut child = self
            .command(Some(file), mode)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(2500));
        let pid = child.id().to_string();
        let footprint = Command::new("footprint").args(["-p", &pid]).output();
        let rss = Command::new("ps").args(["-o", "rss=", "-p", &pid]).output();
        let running = matches!(child.try_wait(), Ok(None));
        let _ = child.kill();
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        #[cfg(target_os = "macos")]
        self.conditions
            .check_display(&String::from_utf8_lossy(&output.stdout), file.is_file())?;
        if !running || output.status.success() {
            return Err(format!("{mode} 在内存采样结束前退出"));
        }
        let footprint = footprint.map_err(|e| e.to_string())?;
        let rss = rss.map_err(|e| e.to_string())?;
        if !footprint.status.success() || !rss.status.success() {
            return Err(format!("{mode} 内存采样失败"));
        }
        let mb = parse_footprint(&String::from_utf8_lossy(&footprint.stdout))
            .ok_or("无法解析 footprint 输出")?;
        let kb: f64 = String::from_utf8_lossy(&rss.stdout)
            .trim()
            .parse()
            .map_err(|_| "无法解析 ps 输出")?;
        if !kb.is_finite() || kb <= 0.0 {
            return Err("无效的 RSS".into());
        }
        Ok((mb, kb / 1024.0))
    }
}

// 已归档的旧程序没有分段时间。新程序一旦报告分段就必须完整、有序。
fn startup_phases(start: f64, output: &str) -> Result<Option<[f64; 7]>, &'static str> {
    let keys = [
        "main_entry_epoch_ms",
        "event_loop_start_epoch_ms",
        "event_loop_ready_epoch_ms",
        "window_start_epoch_ms",
        "window_ready_epoch_ms",
        "hidden_draw_epoch_ms",
        "first_present_epoch_ms",
    ];
    if !keys[1..6].iter().any(|key| output.contains(key)) {
        return Ok(None);
    }
    let mut parts = [0.0; 7];
    let mut prev = start;
    for (part, key) in parts.iter_mut().zip(keys) {
        let at = field(output, key)
            .filter(|v| *v >= prev)
            .ok_or("启动分段缺失或顺序错误")?;
        *part = at - prev;
        prev = at;
    }
    Ok(Some(parts))
}

// 子进程上报绝对时间戳，父进程用单调时钟交叉检查，避免时钟跳变使启动虚快或虚慢。
fn validate_timing(
    start: f64,
    elapsed: f64,
    wall: f64,
    mode: &str,
    output: &str,
) -> Result<(), &'static str> {
    if (wall - elapsed).abs() > 5.0 {
        return Err("采样期间系统时钟跳变");
    }
    let entry = field(output, "main_entry_epoch_ms").ok_or("缺少进程入口时间")?;
    let shown = field(output, "first_present_epoch_ms").ok_or("缺少首帧时间")?;
    if entry < start || shown < entry || shown > start + wall {
        return Err("进程入口或首帧时间超出采样区间");
    }
    let required = |key| field(output, key).ok_or("采样字段缺失、重复或无效");
    let frames = |key| {
        let count = required(key)?;
        if count.fract() != 0.0 || count < 2.0 {
            return Err("至少需要两帧才能测量间隔或任务进度");
        }
        Ok(())
    };
    // edit_ms 和 progress_ms 由子进程的单调时钟给出，允许上面的时钟误差。
    match mode {
        "live-first-key" | "live-paste" => {
            let edit = required("edit_present_epoch_ms")?;
            if !(shown..=start + wall).contains(&edit) || required("edit_ms")? > edit - shown + 5.0
            {
                return Err("编辑呈现时间超出采样区间");
            }
        }
        "wheel" | "wheel-preview" => {
            frames("wheel_frames")?;
            if required("interval_p50_ms")? > required("interval_p95_ms")?
                || required("lag_p95_notches")? > required("lag_max_notches")?
            {
                return Err("滚轮间隔或落后格数的统计顺序错误");
            }
        }
        _ if mode == "highlight"
            || mode.starts_with("find:")
            || mode.starts_with("first-search:") =>
        {
            frames("progress_frames")?;
            if required("progress_ms")? > start + wall - shown + 5.0 {
                return Err("任务耗时超出采样区间");
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_stages_include_process_launch_and_the_visible_frame() {
        let legacy = "PLINTH main_entry_epoch_ms=110 first_present_epoch_ms=170";
        assert_eq!(startup_phases(100.0, legacy).unwrap(), None);
        let record = format!(
            "{legacy} event_loop_start_epoch_ms=120 event_loop_ready_epoch_ms=130 window_start_epoch_ms=140 window_ready_epoch_ms=150 hidden_draw_epoch_ms=160"
        );
        assert_eq!(startup_phases(100.0, &record).unwrap(), Some([10.0; 7]));
        assert!(startup_phases(100.0, &record.replace("150", "130")).is_err());
        assert!(startup_phases(100.0, &record.replace("window_start_epoch_ms=140", "")).is_err());
    }

    #[test]
    fn clock_jump_and_out_of_order_frames_invalidate_the_sample() {
        let output = "PLINTH main_entry_epoch_ms=110 first_present_epoch_ms=125";
        assert!(validate_timing(100.0, 30.0, 30.0, "startup", output).is_ok());
        assert!(validate_timing(100.0, 30.0, 80.0, "startup", output).is_err());
        assert!(validate_timing(100.0, 20.0, 20.0, "startup", output).is_err());
        assert!(validate_timing(120.0, 30.0, 30.0, "startup", output).is_err());
        assert!(
            validate_timing(
                100.0,
                30.0,
                30.0,
                "live-first-key",
                &format!("{output} edit_present_epoch_ms=120 edit_ms=1")
            )
            .is_err()
        );
    }

    #[test]
    fn incomplete_edit_wheel_and_task_samples_cannot_look_fast() {
        let start = "PLINTH main_entry_epoch_ms=110 first_present_epoch_ms=125";
        let check = |mode: &str, fields: &str| {
            validate_timing(100.0, 50.0, 50.0, mode, &format!("{start} {fields}"))
        };
        for mode in ["live-first-key", "live-paste"] {
            for fields in [
                "edit_ms=1",
                "edit_present_epoch_ms=NaN edit_ms=1",
                "edit_present_epoch_ms=126 edit_present_epoch_ms=127 edit_ms=1",
                "edit_present_epoch_ms=126 edit_ms=80",
            ] {
                assert!(check(mode, fields).is_err(), "{fields}");
            }
            assert!(check(mode, "edit_present_epoch_ms=130 edit_ms=2").is_ok());
        }
        for mode in ["first-search:needle", "find:needle", "highlight"] {
            for fields in [
                "progress_frames=1 progress_ms=1",
                "progress_frames=2.5 progress_ms=1",
                "progress_frames=2 progress_ms=80",
            ] {
                assert!(check(mode, fields).is_err(), "{fields}");
            }
            assert!(check(mode, "progress_frames=2 progress_ms=10").is_ok());
        }
        for mode in ["wheel", "wheel-preview"] {
            let wheel = |n, p50, p95, lag, max| {
                check(
                    mode,
                    &format!(
                        "wheel_frames={n} interval_p50_ms={p50} interval_p95_ms={p95} lag_p95_notches={lag} lag_max_notches={max}"
                    ),
                )
            };
            assert!(wheel(1, 0, 0, 0, 0).is_err());
            assert!(wheel(3, 2, 1, 0, 0).is_err());
            assert!(wheel(3, 1, 2, 1, 0).is_err());
            assert!(wheel(3, 1, 2, 0, 0).is_ok());
        }
    }

    #[test]
    fn child_uses_a_private_data_root_even_with_parent_overrides() {
        let probe = Probe::new("plinth".into()).unwrap();
        let cmd = probe.command(None, "startup");
        let vars: std::collections::HashMap<_, _> = cmd.get_envs().collect();
        let key = std::ffi::OsStr::new("PLINTH_DATA_ROOT");
        assert_eq!(
            vars.get(key).copied().flatten(),
            Some(probe.home.join("data").as_os_str())
        );
        for key in [
            "PLINTH_CONFIG_DIR",
            "PLINTH_FULL_REDRAW",
            "PLINTH_FRAME_LOG",
            "PLINTH_THEME",
            "PLINTH_LOCK_DIR",
        ] {
            assert_eq!(vars.get(std::ffi::OsStr::new(key)), Some(&None), "{key}");
        }
    }
}

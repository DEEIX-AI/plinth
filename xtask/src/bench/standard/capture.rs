//! 仅显式标准测试采集本机环境和输入摘要，避免给普通采样增加扫描和系统调用。

use super::{BenchRecord, Host, Inputs, PROTOCOL, Profile, STANDARD_RUNS, digest};
use crate::bench::probe::Probe;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(in crate::bench) struct Run {
    host: Host,
    inputs: Inputs,
    files: Files,
}

struct Files {
    binary: PathBuf,
    runner: PathBuf,
    readme: PathBuf,
    showcase: PathBuf,
}

impl Run {
    pub(in crate::bench) fn start(
        probe: &Probe,
        readme: &Path,
        showcase: &Path,
        baseline: Option<&BenchRecord>,
    ) -> Result<Self, String> {
        let base = baseline.and_then(|r| r.standard.as_ref());
        let host = host()?;
        let files = Files {
            binary: probe.exe.clone(),
            runner: std::env::current_exe().map_err(|e| e.to_string())?,
            readme: readme.to_owned(),
            showcase: showcase.to_owned(),
        };
        let inputs = files.snapshot(&probe.home)?;
        if let Some(profile) = base {
            profile.check_inputs(&host, &inputs)?;
        }
        probe
            .conditions
            .require_internal(internal_display()?, base.map(|p| p.screen.clone()))?;
        Ok(Self {
            host,
            inputs,
            files,
        })
    }

    pub(in crate::bench) fn finish(
        self,
        probe: &Probe,
        baseline: Option<&BenchRecord>,
    ) -> Result<Profile, String> {
        if self.host != host()? || self.inputs != self.files.snapshot(&probe.home)? {
            return Err("测量期间环境、样本或程序发生变化，本轮作废".into());
        }
        Ok(Profile {
            protocol: PROTOCOL.into(),
            runs: STANDARD_RUNS,
            terminal: true,
            host: self.host,
            screen: probe.conditions.screen()?,
            inputs: self.inputs,
            compared_to: baseline
                .and_then(|b| b.standard.as_ref())
                .map(|p| p.inputs.binary_sha256.clone()),
        })
    }
}

fn system(command: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(command)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    let value = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if !out.status.success() || value.is_empty() {
        return Err(format!("无法读取系统信息 {command}"));
    }
    Ok(value)
}

fn host() -> Result<Host, String> {
    let power = system("/usr/bin/pmset", &["-g", "batt"])?;
    let power = power.lines().next().ok_or("缺少电源信息")?;
    let settings = system("/usr/bin/pmset", &["-g"])?;
    let mode = settings.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        if fields.next()? == "lowpowermode" {
            fields.next()
        } else {
            None
        }
    });
    if !power.contains("AC Power") || mode != Some("0") {
        return Err("标准测试需要接通电源并确认已关闭低电量模式".into());
    }
    Ok(Host {
        hardware: system(
            "/usr/sbin/sysctl",
            &[
                "-n",
                "hw.model",
                "machdep.cpu.brand_string",
                "hw.memsize",
                "hw.logicalcpu",
            ],
        )?
        .replace('\n', " "),
        os_build: system("/usr/bin/sw_vers", &["-buildVersion"])?,
        power: power.to_owned(),
        low_power: false,
    })
}

fn internal_display() -> Result<String, String> {
    let text = system(
        "/usr/sbin/system_profiler",
        &["SPDisplaysDataType", "-json"],
    )?;
    let info: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    // 屏幕编号只用于本轮核验，不保存设备名称或序列号。
    info["SPDisplaysDataType"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|gpu| gpu["spdisplays_ndrvs"].as_array())
        .flatten()
        .find(|display| display["spdisplays_connection_type"] == "spdisplays_internal")
        .and_then(|display| display["_spdisplays_displayID"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| "无法确认内屏编号，停止标准测试".into())
}

impl Files {
    fn snapshot(&self, home: &Path) -> Result<Inputs, String> {
        let file_hash = |path: &Path| hash(|out| io::copy(&mut File::open(path)?, out).map(|_| ()));
        let samples_sha256 = hash(|out| {
            let root = self
                .readme
                .parent()
                .ok_or_else(|| io::Error::other("缺少仓库目录"))?;
            let mut files = vec![self.readme.clone(), self.showcase.clone()];
            for name in ["plinth.svg", "plinth-on-dark.svg", "plinth-on-light.svg"] {
                files.push(root.join(".github/assets/brand").join(name));
            }
            collect(&self.showcase.with_file_name("images"), &mut files)?;
            write_files(out, root, files)?;

            let mut generated = Vec::new();
            for entry in std::fs::read_dir(home)? {
                let entry = entry?;
                let name = entry.file_name();
                if name == "samples" || name.to_string_lossy().starts_with("notes-") {
                    collect(&entry.path(), &mut generated)?;
                }
            }
            write_files(out, home, generated)?;
            Ok(())
        })?;
        Ok(Inputs {
            runner_sha256: file_hash(&self.runner)?,
            binary_sha256: file_hash(&self.binary)?,
            pty_sha256: file_hash(&self.binary.with_file_name("plinth-pty"))?,
            samples_sha256,
        })
    }
}

// 相对路径和长度用于区分文件边界，工作树和临时目录的位置不参与对照。
fn write_files(out: &mut impl Write, root: &Path, mut files: Vec<PathBuf>) -> io::Result<()> {
    files.sort_unstable();
    for path in files {
        let rel = path.strip_prefix(root).map_err(io::Error::other)?;
        let mut file = File::open(&path)?;
        let len = file.metadata()?.len();
        out.write_all(rel.as_os_str().as_encoded_bytes())?;
        out.write_all(&[0])?;
        out.write_all(&len.to_le_bytes())?;
        if io::copy(&mut file, out)? != len {
            return Err(io::Error::other("读取期间样本发生变化"));
        }
    }
    Ok(())
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(&entry.path(), files)?;
        } else if kind.is_file() {
            files.push(entry.path());
        } else {
            return Err(io::Error::other("样本包含特殊文件"));
        }
    }
    Ok(())
}

// 大文件和搜索目录流式写给 macOS 自带的 shasum，避免整份读入和逐文件启动进程。
fn hash(
    feed: impl FnOnce(&mut std::process::ChildStdin) -> io::Result<()>,
) -> Result<String, String> {
    let mut child = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let result = feed(&mut child.stdin.take().unwrap());
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    result.map_err(|e| format!("读取标准测试输入失败：{e}"))?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace()
        .next()
        .filter(|s| output.status.success() && digest(s))
        .map(str::to_owned)
        .ok_or_else(|| "计算标准测试摘要失败".into())
}

#[test]
fn sample_inputs_are_independent_of_checkout_and_directory_order() {
    let temp = tempfile::tempdir().unwrap();
    let inputs = |root: &Path, text: &[u8], reversed: bool| {
        std::fs::create_dir_all(root).unwrap();
        let mut files = vec![root.join("a.md"), root.join("b.md")];
        std::fs::write(&files[0], text).unwrap();
        std::fs::write(&files[1], b"note").unwrap();
        if reversed {
            files.reverse();
        }
        let mut bytes = Vec::new();
        write_files(&mut bytes, root, files).unwrap();
        bytes
    };
    let original = inputs(&temp.path().join("old"), b"same", false);
    let new = temp.path().join("new");
    assert_eq!(original, inputs(&new, b"same", true));
    assert_ne!(original, inputs(&new, b"edit", true));
}

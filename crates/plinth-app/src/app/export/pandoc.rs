//! 外部 Pandoc 扩展导出器（当前用于 `.docx`）。
//!
//! 仅通过 `Command::new` 直接拉起可执行文件并管道传入 Markdown 文本，绝不经过 Shell 解析。

use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use plinth_i18n::t;

const PANDOC_TIMEOUT: Duration = Duration::from_secs(30);

/// 使用本机 `pandoc` 将 `source` 转为 Word `.docx` 文档写入 `target`。
pub(super) fn export_docx(
    source: &str,
    doc_path: Option<&Path>,
    target: &Path,
    configured_path: Option<&str>,
) -> Result<(), String> {
    let bin = configured_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("pandoc");

    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        plinth_backend::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let mut cmd = Command::new(bin);
    cmd.args(["-f", "markdown", "-t", "docx", "-o"]).arg(target);
    if let Some(dir) = doc_path.and_then(Path::parent) {
        cmd.arg("--resource-path").arg(dir);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(t!("export-pandoc-missing", path = bin).to_owned());
        }
        Err(error) => {
            return Err(t!("export-pandoc-failed", error = error.to_string()).to_owned());
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(source.as_bytes())
            .map_err(|e| t!("export-pandoc-failed", error = e.to_string()).to_owned())?;
    }

    let deadline = Instant::now() + PANDOC_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                let mut err_buf = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    let _ = stderr.read_to_string(&mut err_buf);
                }
                let detail = err_buf.trim();
                let msg = if detail.is_empty() {
                    status.to_string()
                } else {
                    detail.to_owned()
                };
                return Err(t!("export-pandoc-failed", error = msg).to_owned());
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(t!("export-pandoc-failed", error = "timed out").to_owned());
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => {
                return Err(t!("export-pandoc-failed", error = error.to_string()).to_owned());
            }
        }
    }
}

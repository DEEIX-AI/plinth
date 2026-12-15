//! `plinth-cli open`：通过 `plinth://file/...` 拉起 Plinth 桌面端并精确跳转到文件/行/标题/匹配位置。

use std::io::Write;
use std::path::{Path, PathBuf};

use plinth_config::{Json, WorkspaceLayout};

use crate::commands::{CliError, GlobalOpts, Result, next_value};
use crate::outline::extract_headings;
use crate::workspace_fs::read_regular_utf8;

pub fn run(opts: &GlobalOpts, args: &[String]) -> Result<String> {
    let mut line_opt: Option<usize> = None;
    let mut col_opt: Option<usize> = None;
    let mut heading_opt: Option<String> = None;
    let mut match_opt: Option<String> = None;
    let mut dry_run = false;
    let mut file_arg: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--dry-run" => dry_run = true,
            "--line" => {
                let raw = next_value(args, &mut i, "--line")?;
                let val = parse_positive_usize(&raw, "--line")?;
                line_opt = Some(val);
            }
            "--col" => {
                let raw = next_value(args, &mut i, "--col")?;
                let val = parse_positive_usize(&raw, "--col")?;
                col_opt = Some(val);
            }
            "--heading" => heading_opt = Some(next_value(args, &mut i, "--heading")?),
            "--match" => match_opt = Some(next_value(args, &mut i, "--match")?),
            s if s.starts_with('-') => {
                return Err(CliError::usage(format!("open 不支持参数：{s}")));
            }
            pos => {
                if file_arg.is_some() {
                    return Err(CliError::usage("open 只能指定一个目标文件"));
                }
                file_arg = Some(pos.to_owned());
            }
        }
        i += 1;
    }

    let raw_target = file_arg.ok_or_else(|| {
        CliError::usage(
            "用法：plinth-cli open <FILE>[:LINE[:COL]] [--line N] [--col N] [--heading TEXT] [--match TEXT] [--dry-run]",
        )
    })?;
    let (raw_path, parsed_line, parsed_col) = split_file_line_col(&raw_target);
    let mut line = line_opt.or(parsed_line);
    let mut col = col_opt.or(parsed_col);

    if heading_opt.is_some() && match_opt.is_some() {
        return Err(CliError::usage("`--heading` 与 `--match` 不能同时使用"));
    }

    let disk_path = resolve_open_target(&opts.workspace, &raw_path)?;
    if !disk_path.exists() {
        return Err(CliError::not_found(format!(
            "文件或目录不存在：{}",
            disk_path.display()
        )));
    }
    let canonical = plinth_config::files::canonicalize(&disk_path).unwrap_or(disk_path);

    if heading_opt.is_some() || match_opt.is_some() {
        if !canonical.is_file() {
            return Err(CliError::usage("`--heading` 和 `--match` 只能用于文件"));
        }
        let text = read_regular_utf8(&canonical, &canonical.display().to_string())?;
        if let Some(ref heading) = heading_opt {
            line = Some(resolve_heading_line(&text, heading)?);
            col = col.or(Some(1));
        } else if let Some(ref query) = match_opt {
            let (found_line, found_col) = resolve_match_pos(&text, query)?;
            line = Some(found_line);
            col = col.or(Some(found_col));
        }
    }

    let url = build_plinth_file_url(&canonical, line, col);
    if !dry_run {
        launch_url(&url)?;
    }

    if opts.json {
        let mut pairs = vec![
            ("path", Json::String(canonical.display().to_string())),
            ("url", Json::String(url)),
            ("dryRun", Json::Bool(dry_run)),
        ];
        if let Some(l) = line {
            pairs.push(("line", Json::Number(l as f64)));
        }
        if let Some(c) = col {
            pairs.push(("col", Json::Number(c as f64)));
        }
        Ok(format!("{}\n", Json::object(pairs).write(0)))
    } else if dry_run {
        Ok(format!("dry-run {url}\n"))
    } else {
        Ok(format!("opened {url}\n"))
    }
}

fn parse_positive_usize(raw: &str, flag: &str) -> Result<usize> {
    let val: usize = raw
        .trim()
        .parse()
        .map_err(|_| CliError::usage(format!("{flag} 需要正整数：{raw}")))?;
    if val == 0 {
        return Err(CliError::usage(format!("{flag} 行号和列号从 1 起")));
    }
    Ok(val)
}

/// 拆分 `path[:line[:col]]`，兼容 Windows 盘符 `C:\...` 与纯路径。
fn split_file_line_col(raw: &str) -> (String, Option<usize>, Option<usize>) {
    let path = Path::new(raw);
    if path.exists() {
        return (raw.to_owned(), None, None);
    }
    let parts: Vec<&str> = raw.rsplitn(3, ':').collect();
    if parts.len() >= 2
        && let Ok(n1) = parts[0].parse::<usize>()
        && n1 > 0
    {
        if parts.len() == 3
            && let Ok(n2) = parts[1].parse::<usize>()
            && n2 > 0
            && !parts[2].is_empty()
        {
            return (parts[2].to_owned(), Some(n2), Some(n1));
        }
        if !parts[1].is_empty()
            && !(parts[1].len() == 1 && parts[1].as_bytes()[0].is_ascii_alphabetic())
        {
            return (parts[1].to_owned(), Some(n1), None);
        }
    }
    (raw.to_owned(), None, None)
}

fn resolve_open_target(workspace: &Path, raw: &str) -> Result<PathBuf> {
    let p = Path::new(raw);
    if p.is_absolute() {
        return Ok(p.to_path_buf());
    }
    let layout = WorkspaceLayout::new(workspace);
    if let Ok((_, disk)) = crate::workspace_fs::resolve_workspace_file(&layout, raw)
        && disk.exists()
    {
        return Ok(disk);
    }
    Ok(workspace.join(p))
}

fn resolve_heading_line(text: &str, needle: &str) -> Result<usize> {
    let q = needle.trim();
    if q.is_empty() {
        return Err(CliError::usage("`--heading` 不能为空"));
    }
    let headings = extract_headings(text);
    if let Some(h) = headings.iter().find(|h| h.text == q) {
        return Ok(h.line);
    }
    let q_lower = q.to_lowercase();
    if let Some(h) = headings.iter().find(|h| h.text.to_lowercase() == q_lower) {
        return Ok(h.line);
    }
    if let Some(h) = headings
        .iter()
        .find(|h| h.text.to_lowercase().contains(&q_lower))
    {
        return Ok(h.line);
    }
    Err(CliError::not_found(format!("未找到标题：{needle}")))
}

fn resolve_match_pos(text: &str, needle: &str) -> Result<(usize, usize)> {
    let q = needle.trim();
    if q.is_empty() {
        return Err(CliError::usage("`--match` 不能为空"));
    }
    for (idx, line) in text.lines().enumerate() {
        if let Some(byte_idx) = line.find(q) {
            let col = line[..byte_idx].chars().count() + 1;
            return Ok((idx + 1, col));
        }
    }
    let q_lower = q.to_lowercase();
    for (idx, line) in text.lines().enumerate() {
        let lower = line.to_lowercase();
        if let Some(byte_idx) = lower.find(&q_lower) {
            let col = lower[..byte_idx].chars().count() + 1;
            return Ok((idx + 1, col));
        }
    }
    Err(CliError::not_found(format!("未找到匹配文本：{needle}")))
}

/// 构造与 `crates/plinth-app/src/cli.rs::link` 兼容的 `plinth://file/...` URL。
pub fn build_plinth_file_url(path: &Path, line: Option<usize>, col: Option<usize>) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let normalized = if raw.starts_with('/') {
        raw
    } else {
        format!("/{raw}")
    };
    let mut encoded = percent_encode_path(&normalized);
    if let Some(line) = line {
        encoded.push_str(&format!(":{line}"));
        if let Some(col) = col {
            encoded.push_str(&format!(":{col}"));
        }
    }
    format!("plinth://file{encoded}")
}

fn percent_encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                out.push(byte as char)
            }
            other => {
                use std::fmt::Write;
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

fn find_plinth_binary() -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "plinth.exe"
    } else {
        "plinth"
    };

    if let Ok(explicit) = std::env::var("PLINTH_BIN") {
        let p = PathBuf::from(explicit.trim());
        if !explicit.trim().is_empty() && p.is_file() {
            return Some(p);
        }
    }

    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        let sibling = dir.join(exe_name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }

    if let Some(path_os) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_os) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let bundle_bin = Path::new("/Applications/Plinth.app/Contents/MacOS/plinth");
        if bundle_bin.is_file() {
            return Some(bundle_bin.to_path_buf());
        }
    }

    None
}

fn try_launch_direct(bin: &Path, url: &str) -> bool {
    use std::process::{Command, Stdio};

    let mut cmd = Command::new(bin);
    cmd.arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    // 已运行实例会在几毫秒到数百毫秒内完成单实例转发并退出 0；若新拉起桌面端，600ms 后仍在运行同样算成功。
    for _ in 0..30 {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(_) => return false,
        }
    }
    true
}

fn launch_url(url: &str) -> Result<()> {
    if let Ok(log_path) = std::env::var("PLINTH_OPEN_LOG")
        && !log_path.trim().is_empty()
    {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path.trim())
            .map_err(CliError::io)?;
        writeln!(file, "{url}").map_err(CliError::io)?;
        return Ok(());
    }

    // 优先直连本地 `plinth` 可执行文件进行单实例 IPC 转发，避免 macOS LaunchServices 误把开发版/运行中实例劫持给 `/Applications/Plinth.app` 后提前退出丢弃 AppleEvent URL。
    if let Some(bin) = find_plinth_binary()
        && try_launch_direct(&bin, url)
    {
        return Ok(());
    }

    #[cfg(target_os = "macos")]
    let status = std::process::Command::new("open")
        .arg(url)
        .status()
        .map_err(CliError::io)?;
    #[cfg(target_os = "windows")]
    let status = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .status()
        .map_err(CliError::io)?;
    #[cfg(all(unix, not(target_os = "macos")))]
    let status = std::process::Command::new("xdg-open")
        .arg(url)
        .status()
        .map_err(CliError::io)?;

    if !status.success() {
        return Err(CliError::io(std::io::Error::other(format!(
            "系统打开链接失败（退出码 {:?}）：{url}",
            status.code()
        ))));
    }
    Ok(())
}

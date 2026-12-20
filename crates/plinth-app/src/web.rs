//! 取回网络上的文件：运行系统的 `curl`，未安装时运行 `wget`，本程序不链接网络库。
//!
//! 应用内更新和 Markdown 网络图片都经过这里，跟随系统的代理设置。

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

#[cfg(not(target_arch = "wasm32"))]
use std::process::Command;

use plinth_i18n::t;

/// 构造运行 `program` 的命令。
#[cfg(unix)]
pub(crate) fn command(program: &str) -> Command {
    Command::new(program)
}

/// 构造运行 `program` 的命令，不为它创建控制台窗口。
#[cfg(windows)]
pub(crate) fn command(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    /// `CREATE_NO_WINDOW`：不为控制台程序创建窗口。
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// 运行 `curl` 的命令：跟随系统的代理，按代理的要求选认证方式；Windows 上查不到证书的吊销状态
/// 时不算失败，证书链、主机名和有效期照常验证。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn curl() -> Command {
    let mut curl = command("curl");
    curl.args(["-q", "--proxy-anyauth"]);
    #[cfg(windows)]
    if revoke_best_effort() {
        curl.arg("--ssl-revoke-best-effort");
    }
    plinth_editor::proxy::apply(&mut curl);
    curl
}

/// 运行 `wget` 的命令：跟随系统的代理。
#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "macos"), test)))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn wget() -> Command {
    let mut wget = command("wget");
    plinth_editor::proxy::apply(&mut wget);
    wget
}

/// 本机的 `curl` 是否认得 `--ssl-revoke-best-effort`（7.70 起才有），只试一次。
#[cfg(windows)]
fn revoke_best_effort() -> bool {
    use std::process::Stdio;
    static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KNOWN.get_or_init(|| {
        command("curl")
            .args(["--ssl-revoke-best-effort", "--version"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

/// 联网请求失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "Sparkle 在 macOS 上显示自己的错误信息")
)]
pub enum Failure {
    /// 连不上代理服务器。
    Proxy,
    /// 代理服务器要求认证，或认证没有通过。
    ProxyAuth,
    /// 服务器的证书无法验证。
    Certificate,
    /// 超过了等待时间。
    Timeout,
    /// 连不上服务器。
    Network,
    /// 服务器返回了错误。
    Server,
    /// 取回的内容不对。
    Invalid,
    /// 更新清单没有可信的签名。
    UpdateSignature,
    /// 其他原因：命令的错误输出，去掉了其中的用户名和密码。
    Other(String),
}

impl Failure {
    /// 更新状态只携带可翻译的已知原因，避免显示命令输出中的网址、凭据或本机路径。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn public_reason(self) -> Option<Self> {
        match self {
            Self::Other(_) => None,
            known => Some(known),
        }
    }

    /// 按 `curl` 的退出码 `code` 和错误输出 `stderr` 归类；`proxied` 是请求是否经过代理。
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn from_curl(code: Option<i32>, stderr: &str, proxied: bool) -> Failure {
        let proxy = stderr.to_ascii_lowercase().contains("proxy");
        match code {
            _ if stderr.contains("407") => Failure::ProxyAuth,
            Some(5 | 97) => Failure::Proxy,
            Some(7) if proxied => Failure::Proxy,
            Some(56) if proxied && proxy => Failure::Proxy,
            Some(6 | 7 | 52 | 55 | 56) => Failure::Network,
            Some(22) => Failure::Server,
            Some(28) => Failure::Timeout,
            Some(35 | 51 | 58 | 60 | 77 | 83 | 90 | 91) => Failure::Certificate,
            _ => Failure::other(stderr, code),
        }
    }

    /// 按 `wget` 的退出码 `code` 归类。
    #[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "macos"), test)))]
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn from_wget(code: Option<i32>, stderr: &str) -> Failure {
        match code {
            _ if stderr.contains("407") => Failure::ProxyAuth,
            Some(4) => Failure::Network,
            Some(5) => Failure::Certificate,
            Some(8) => Failure::Server,
            _ => Failure::other(stderr, code),
        }
    }

    /// 没有归类的失败：错误输出的第一行，没有输出时为退出码。
    #[cfg(not(target_arch = "wasm32"))]
    fn other(stderr: &str, code: Option<i32>) -> Failure {
        let line = stderr.lines().map(str::trim).find(|line| !line.is_empty());
        let code = code.map_or_else(|| "?".to_owned(), |code| code.to_string());
        Failure::Other(line.map_or_else(|| format!("exit {code}"), redact))
    }

    /// 给用户看的原因。
    pub fn message(&self) -> String {
        match self {
            Failure::Proxy => t!("net-proxy").to_owned(),
            Failure::ProxyAuth => t!("net-proxy-auth").to_owned(),
            Failure::Certificate => t!("net-certificate").to_owned(),
            Failure::Timeout => t!("net-timeout").to_owned(),
            Failure::Network => t!("net-network").to_owned(),
            Failure::Server => t!("net-server").to_owned(),
            Failure::Invalid => t!("net-invalid").to_owned(),
            Failure::UpdateSignature => t!("settings-updates-signature").to_owned(),
            Failure::Other(message) => message.clone(),
        }
    }
}

/// 去掉 `text` 中网址里的用户名和密码（`scheme://用户:密码@主机` 中的 `用户:密码@`）。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(tail.len());
        rest = match tail[..end].rfind('@') {
            Some(user) => &tail[user + 1..],
            None => tail,
        };
    }
    out.push_str(rest);
    out
}

/// 取回 `url` 的内容，最长等待 `timeout` 秒：优先使用 `curl`，未安装时使用 `wget`。
///
/// `limit` 是内容长度的上限（字节）：服务器声明的长度超过它时 `curl` 不下载，取回的内容超过它
/// 时丢弃。
///
/// # Errors
///
/// 请求失败或超过上限时返回失败的原因。
#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "macos"), test)))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn fetch(url: &str, timeout: u64, limit: Option<u64>) -> Result<Vec<u8>, Failure> {
    use std::io::{self, Read};
    use std::process::Stdio;
    let timeout = timeout.to_string();
    let within = limit.map(|limit| limit.to_string());
    let bound = within
        .iter()
        .flat_map(|limit| ["--max-filesize", limit.as_str()]);
    let mut curl = curl();
    let proxied = plinth_editor::proxy::configured(&curl);
    // 生产构建仅放行 HTTPS；单元测试使用 `file://` 或本机 `http://` 模拟本地更新源。
    let proto = if cfg!(test) {
        "=http,https,file"
    } else {
        "=https"
    };
    let proto_redir = if cfg!(test) { "=http,https" } else { "=https" };
    let output = curl
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            "5",
            "--proto",
            proto,
            "--proto-redir",
            proto_redir,
        ])
        .args(["--max-time", &timeout])
        .args(bound)
        .args(["--", url])
        .stdin(Stdio::null())
        .output();
    match output {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !cfg!(test) && !url.starts_with("https://") {
                return Err(Failure::Invalid);
            }
            let mut cmd = wget();
            cmd.args(["--quiet", "--max-redirect=5", "--timeout", &timeout]);
            if url.starts_with("https://") {
                cmd.arg("--https-only");
            }
            let mut child = cmd
                .args(["--output-document", "-", "--", url])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| Failure::Other(e.to_string()))?;
            let stderr_thread = child.stderr.take().map(|err| {
                std::thread::spawn(move || {
                    let mut buf = Vec::new();
                    let _ = err.take(64 * 1024).read_to_end(&mut buf);
                    buf
                })
            });
            let mut stdout = Vec::new();
            let mut exceeded = false;
            if let Some(mut out) = child.stdout.take() {
                if let Some(cap) = limit {
                    let _ = out
                        .by_ref()
                        .take(cap.saturating_add(1))
                        .read_to_end(&mut stdout);
                    if stdout.len() as u64 > cap {
                        exceeded = true;
                        let _ = child.kill();
                    }
                } else {
                    let _ = out.read_to_end(&mut stdout);
                }
            }
            let status = child.wait().map_err(|e| Failure::Other(e.to_string()))?;
            let stderr = stderr_thread
                .and_then(|h| h.join().ok())
                .unwrap_or_default();
            if exceeded {
                return Err(Failure::Invalid);
            }
            let output = std::process::Output {
                status,
                stdout,
                stderr,
            };
            if !output.status.success() {
                return Err(failure(&output, true, proxied));
            }
            Ok(output.stdout)
        }
        output => {
            let output = output.map_err(|e| Failure::Other(e.to_string()))?;
            if !output.status.success() {
                return Err(failure(&output, false, proxied));
            }
            let fits = limit.is_none_or(|limit| output.stdout.len() as u64 <= limit);
            fits.then_some(output.stdout).ok_or(Failure::Invalid)
        }
    }
}

/// 下载命令（`wget` 为真时是 `wget`，否则是 `curl`）失败的原因；`proxied` 见
/// [`Failure::from_curl`]。
#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "macos"), test)))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn failure(output: &std::process::Output, wget: bool, proxied: bool) -> Failure {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let code = output.status.code();
    if wget {
        Failure::from_wget(code, &stderr)
    } else {
        Failure::from_curl(code, &stderr, proxied)
    }
}

/// 抓取远程公网资源时允许跟随的最大重定向跳数。
#[cfg(not(target_arch = "wasm32"))]
const MAX_PUBLIC_REDIRECTS: usize = 5;

/// 在每跳都做 SSRF 与 DNS 公网校验的前提下，使用 `curl`（禁止自动跟随重定向）将远程资源下载到 `dest`。
///
/// # Errors
/// 目标文件已经存在、任一跳 URL 非公网 `http(s)`、超过 5 跳重定向、超时、超过体积上限或返回非 2xx 状态时返回错误。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn fetch_public_to_file(
    url: &str,
    dest: &std::path::Path,
    max_bytes: u64,
    total_timeout: std::time::Duration,
) -> Result<(), String> {
    fetch_public_to_file_with(url, dest, max_bytes, total_timeout, |hop_url, _| {
        plinth_preview::import::validate_remote_image_url_with_dns(hop_url)
    })
}

/// 在每跳重新做 SSRF 校验的前提下将远程公网资源读入内存（受 `max_bytes` 与 `total_timeout` 约束）。
///
/// # Errors
/// 校验失败、下载失败或超限时返回错误。
#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub(crate) fn fetch_public_bytes(
    url: &str,
    max_bytes: u64,
    total_timeout: std::time::Duration,
) -> Result<Vec<u8>, String> {
    read_download(|dest| fetch_public_to_file(url, dest, max_bytes, total_timeout))
}

/// 扩展目录和发行包只允许 HTTPS，每次重定向都要重新校验协议和公网地址。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn fetch_public_https_bytes(
    url: &str,
    max_bytes: u64,
    total_timeout: std::time::Duration,
) -> Result<Vec<u8>, String> {
    read_download(|dest| {
        fetch_public_to_file_with(url, dest, max_bytes, total_timeout, |hop_url, _| {
            if !hop_url.starts_with("https://") {
                return Err("Expected an HTTPS download".to_owned());
            }
            plinth_preview::import::validate_remote_image_url_with_dns(hop_url)
        })
    })
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(
    clippy::disallowed_methods,
    reason = "通过应用私有缓存目录中的临时文件完成带体积上限的安全抓取"
)]
fn read_download(
    download: impl FnOnce(&std::path::Path) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = plinth_config::files::cache_dir()
        .or_else(plinth_config::files::runtime_dir)
        .map(|base| base.join("fetch-tmp"))
        .ok_or_else(|| "Unable to resolve private cache directory".to_owned())?;
    plinth_config::files::ensure_private_dir(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("plinth-fetch-{}-{seq}.part", std::process::id()));
    download(&tmp)?;
    let result = std::fs::read(&tmp).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&tmp);
    result
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(
    clippy::disallowed_methods,
    reason = "写入调用方指定的本机缓存或临时文件"
)]
fn fetch_public_to_file_with<F>(
    url: &str,
    dest: &std::path::Path,
    max_bytes: u64,
    total_timeout: std::time::Duration,
    mut validate_hop: F,
) -> Result<(), String>
where
    F: FnMut(&str, usize) -> Result<(), String>,
{
    use std::io::Read;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    // 只清理本次独占创建的文件。拒绝目标或提前超时时，同名文件可能属于其他下载。
    struct PartialDownload<'a>(Option<&'a std::path::Path>);

    impl Drop for PartialDownload<'_> {
        fn drop(&mut self) {
            if let Some(path) = self.0 {
                let _ = plinth_backend::fs::remove_file(path);
            }
        }
    }

    let deadline = Instant::now() + total_timeout;
    let max_bytes_arg = max_bytes.to_string();
    let mut current = url.to_owned();

    for hop in 0..=MAX_PUBLIC_REDIRECTS {
        validate_hop(&current, hop)?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("Remote download timed out".to_owned());
        }
        let max_time_arg = remaining.as_secs().max(1).to_string();
        // 独占预建 0600 文件，避免跟随预置符号链接并确保临时文件仅属主可读（SI-4）。
        {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            opts.open(dest)
                .map_err(|e| format!("Failed to create download file: {e}"))?;
        }

        let mut partial = PartialDownload(Some(dest));
        let mut cmd = curl();
        #[cfg(test)]
        if current.starts_with("http://127.0.0.1:") {
            cmd.args(["--noproxy", "127.0.0.1"]);
        }
        let mut child = cmd
            .args([
                "--silent",
                "--show-error",
                "--globoff",
                "--proto",
                "=http,https",
                "--max-time",
                &max_time_arg,
                "--max-filesize",
                &max_bytes_arg,
                "--write-out",
                "%{http_code}\n%{redirect_url}",
                "--output",
            ])
            .arg(dest)
            .args(["--", &current])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to invoke curl: {e}"))?;

        let stdout_thread = child.stdout.take().map(|out| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = out.take(16 * 1024).read_to_end(&mut buf);
                buf
            })
        });
        let stderr_thread = child.stderr.take().map(|err| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = err.take(64 * 1024).read_to_end(&mut buf);
                buf
            })
        });

        // 轮询监控写入字节数与总墙钟截止时间：即使服务端走 chunked 不返回 Content-Length 也能实时熔断。
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if std::fs::metadata(dest).is_ok_and(|m| m.len() > max_bytes) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.map(std::thread::JoinHandle::join);
                let _ = stderr_thread.map(std::thread::JoinHandle::join);
                return Err("Remote resource exceeds size limit".to_owned());
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.map(std::thread::JoinHandle::join);
                let _ = stderr_thread.map(std::thread::JoinHandle::join);
                return Err("Remote download timed out".to_owned());
            }
            std::thread::sleep(Duration::from_millis(25));
        };

        let stdout = stdout_thread
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        let stderr = stderr_thread
            .and_then(|h| h.join().ok())
            .unwrap_or_default();

        if !status.success() {
            if status.code() == Some(63) {
                return Err("Remote resource exceeds size limit".to_owned());
            }
            let stderr = String::from_utf8_lossy(&stderr).trim().to_owned();
            return Err(if stderr.is_empty() {
                "Remote download failed".to_owned()
            } else {
                redact(&stderr)
            });
        }

        let meta_out = String::from_utf8_lossy(&stdout);
        let mut lines = meta_out.lines();
        let status_code: u16 = lines
            .next()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);
        let redirect_url = lines.next().unwrap_or("").trim();

        if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_PUBLIC_REDIRECTS {
                return Err("Too many redirects".to_owned());
            }
            if redirect_url.is_empty() {
                return Err(format!("Redirect ({status_code}) missing Location header"));
            }
            current = redirect_url.to_owned();
            continue;
        }

        if !(200..=299).contains(&status_code) {
            return Err(format!("HTTP error {status_code}"));
        }

        let actual_len = std::fs::metadata(dest).map_err(|e| e.to_string())?.len();
        if actual_len > max_bytes {
            return Err("Remote resource exceeds size limit".to_owned());
        }
        partial.0 = None;
        return Ok(());
    }

    Err("Too many redirects".to_owned())
}

/// `POST JSON` 请求返回的 HTTP 状态码与响应体。
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code, reason = "商业化底座预埋，待桌面端授权 UI 接入后调用")]
pub(crate) struct HttpJsonResponse {
    /// HTTP 状态码（如 `200`、`403`、`404`）。
    pub status: u16,
    /// 响应体原始字节。
    pub body: Vec<u8>,
}

/// 向 `url` 发起 `POST` JSON 请求，经 `stdin` 传入 `json_body`（避免命令行参数暴露敏感密钥）。
///
/// 会保留 `4xx`/`5xx` 响应体以便上层解析稳定的 `error.code`；超出 `max_bytes` 时返回 [`Failure::Invalid`]。
///
/// # Errors
///
/// 联网失败、超时、证书错误或响应体积超过上限时返回 [`Failure`]。
#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code, reason = "商业化底座预埋，待桌面端授权 UI 接入后调用")]
pub(crate) fn post_json(
    url: &str,
    json_body: &[u8],
    timeout_secs: u64,
    max_bytes: u64,
) -> Result<HttpJsonResponse, Failure> {
    use std::io::{Read, Write};
    use std::process::Stdio;

    if !cfg!(test) && !url.starts_with("https://") {
        return Err(Failure::Invalid);
    }
    if cfg!(test) && !(url.starts_with("https://") || url.starts_with("http://127.0.0.1:")) {
        return Err(Failure::Invalid);
    }

    let timeout = timeout_secs.max(1).to_string();
    let max_bytes_arg = max_bytes.to_string();
    let proto = if cfg!(test) { "=http,https" } else { "=https" };

    let mut cmd = curl();
    let proxied = plinth_editor::proxy::configured(&cmd);
    #[cfg(test)]
    if url.starts_with("http://127.0.0.1:") {
        cmd.args(["--noproxy", "127.0.0.1"]);
    }

    let mut child = cmd
        .args([
            "-X",
            "POST",
            "-H",
            "Content-Type: application/json",
            "-H",
            "Accept: application/json",
            "--silent",
            "--show-error",
            "--globoff",
            "--max-redirs",
            "0",
            "--proto",
            proto,
            "--max-time",
            &timeout,
            "--max-filesize",
            &max_bytes_arg,
            "--write-out",
            "\n%{http_code}",
            "--data-binary",
            "@-",
            "--",
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Failure::Other(e.to_string()))?;

    let body_owned = json_body.to_vec();
    let stdin_thread = child.stdin.take().map(|mut stdin| {
        std::thread::spawn(move || {
            let _ = stdin.write_all(&body_owned);
        })
    });

    let read_cap = usize::try_from(max_bytes.saturating_add(64)).unwrap_or(1024 * 1024);
    let stdout_thread = child.stdout.take().map(|out| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.take(read_cap as u64 + 1).read_to_end(&mut buf);
            buf
        })
    });
    let stderr_thread = child.stderr.take().map(|err| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err.take(64 * 1024).read_to_end(&mut buf);
            buf
        })
    });

    let status = child.wait().map_err(|e| Failure::Other(e.to_string()))?;
    if let Some(h) = stdin_thread {
        let _ = h.join();
    }
    let stdout = stdout_thread
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr = stderr_thread
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if !status.success() {
        if status.code() == Some(63) {
            return Err(Failure::Invalid);
        }
        return Err(Failure::from_curl(
            status.code(),
            &String::from_utf8_lossy(&stderr),
            proxied,
        ));
    }

    let Some(split_pos) = stdout.iter().rposition(|&b| b == b'\n') else {
        return Err(Failure::Invalid);
    };
    let body = &stdout[..split_pos];
    if body.len() as u64 > max_bytes {
        return Err(Failure::Invalid);
    }
    let code_str = std::str::from_utf8(&stdout[split_pos + 1..])
        .map_err(|_| Failure::Invalid)?
        .trim();
    let http_status: u16 = code_str.parse().map_err(|_| Failure::Invalid)?;

    Ok(HttpJsonResponse {
        status: http_status,
        body: body.to_vec(),
    })
}

#[cfg(test)]
mod tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use tests::http::serve;

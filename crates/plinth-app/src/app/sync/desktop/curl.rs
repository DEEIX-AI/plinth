//! 基于系统 `curl` 的轻量 HTTPS 请求封装：请求头与认证凭据全部经标准输入 `--config -` 传入，绝不出现在命令行参数中，也不经由 Shell 解释。

use std::io::Write;
use std::path::PathBuf;
use std::process::Stdio;

/// Encode raw UTF-8 components once. Keep only hierarchy separators in paths.
pub(super) fn encode_component(value: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

pub(super) fn encode_path(value: &str) -> String {
    value
        .split('/')
        .map(encode_component)
        .collect::<Vec<_>>()
        .join("/")
}

pub(crate) struct HttpResponse {
    pub status: u16,
    pub etag: Option<String>,
    pub body: Vec<u8>,
}

struct TempPayload(PathBuf);

impl TempPayload {
    fn stage(data: &[u8]) -> std::io::Result<Self> {
        let dir = plinth_config::files::runtime_dir()
            .or_else(plinth_config::files::cache_dir)
            .ok_or_else(|| std::io::Error::other("missing private sync directory"))?
            .join("sync-tmp");
        plinth_config::files::ensure_private_dir(&dir)?;
        let (path, mut file) = plinth_backend::local::create_temporary(&dir, "payload", true)?;
        let guard = Self(path);
        let result = file.write_all(data);
        drop(file);
        result?;
        Ok(guard)
    }
}

impl Drop for TempPayload {
    fn drop(&mut self) {
        let _ = plinth_backend::fs::remove_file(&self.0);
    }
}

pub(crate) fn http_request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
) -> Result<HttpResponse, String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only http/https endpoints are supported for sync.".to_owned());
    }

    let payload = body
        .map(TempPayload::stage)
        .transpose()
        .map_err(|e| format!("Failed staging sync payload: {e}"))?;

    let mut cfg = String::new();
    cfg.push_str(&format!("url = \"{}\"\n", escape_curl_config(url)));
    cfg.push_str(&format!("request = \"{}\"\n", escape_curl_config(method)));
    for (k, v) in headers {
        cfg.push_str(&format!(
            "header = \"{}: {}\"\n",
            escape_curl_config(k),
            escape_curl_config(v)
        ));
    }

    let mut cmd = crate::web::curl();
    #[cfg(test)]
    if url.starts_with("http://127.0.0.1:") {
        cmd.args(["--noproxy", "127.0.0.1"]);
    }
    cmd.args([
        "--globoff",
        "--proto",
        "=http,https",
        "--suppress-connect-headers",
        "--silent",
        "--show-error",
        "--max-time",
        "30",
        "--dump-header",
        "-",
        "--config",
        "-",
    ]);
    if let Some(payload) = &payload {
        let mut at_arg = std::ffi::OsString::from("@");
        at_arg.push(&payload.0);
        cmd.arg("--data-binary").arg(at_arg);
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to invoke curl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take()
        && let Err(e) = stdin.write_all(cfg.as_bytes())
    {
        drop(stdin);
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("Failed writing curl config: {e}"));
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed waiting for curl: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            format!("curl exited with {}", output.status)
        } else {
            crate::web::redact(&stderr)
        });
    }

    let response = parse_http_dump(&output.stdout)?;
    if (300..400).contains(&response.status) {
        return Err(format!("Sync redirect refused (HTTP {})", response.status));
    }
    Ok(response)
}

fn escape_curl_config(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], "")
}

fn parse_http_dump(raw: &[u8]) -> Result<HttpResponse, String> {
    let mut offset = 0usize;
    loop {
        let slice = &raw[offset..];
        let Some(split) = find_header_end(slice) else {
            return Err("Malformed HTTP response from sync server.".to_owned());
        };
        let (hdr_len, sep_len) = split;
        let hdr_text = String::from_utf8_lossy(&slice[..hdr_len]);
        let status = hdr_text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .unwrap_or(0);
        if status == 100 || status == 101 {
            offset += hdr_len + sep_len;
            continue;
        }
        let mut etag = None;
        for line in hdr_text.lines().skip(1) {
            if let Some((k, v)) = line.split_once(':')
                && k.trim().eq_ignore_ascii_case("etag")
            {
                etag = Some(v.trim().trim_matches('"').to_owned());
            }
        }
        let body = slice[hdr_len + sep_len..].to_vec();
        return Ok(HttpResponse { status, etag, body });
    }
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    for i in 0..buf.len() {
        if buf[i..].starts_with(b"\r\n\r\n") {
            return Some((i, 4));
        }
        if buf[i..].starts_with(b"\n\n") {
            return Some((i, 2));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};

    #[test]
    fn authenticated_upload_never_follows_redirects() {
        let ((result, starts), targets) = crate::web::serve(
            |stream| {
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                    .unwrap()
            },
            |target| {
                crate::web::serve(
                    |stream| {
                        let mut request = BufReader::new(&*stream);
                        let mut headers = String::new();
                        while !headers.ends_with("\r\n\r\n") {
                            assert_ne!(request.read_line(&mut headers).unwrap(), 0);
                        }
                        assert!(headers.starts_with("PUT /source "));
                        assert!(headers.contains("Authorization: Bearer fixture"));
                        let mut bytes = [0; 4];
                        request.read_exact(&mut bytes).unwrap();
                        assert_eq!(&bytes, b"test");
                        write!(stream, "HTTP/1.1 307 Temporary Redirect\r\nLocation: {target}/other\r\nContent-Length: 0\r\n\r\n").unwrap();
                    },
                    |url| {
                        http_request(
                            "PUT",
                            &format!("{url}/source"),
                            &[("Authorization".to_owned(), "Bearer fixture".to_owned())],
                            Some(b"test"),
                        )
                    },
                )
            },
        );
        assert_eq!((starts, targets), (1, 0));
        assert_eq!(
            result.err().as_deref(),
            Some("Sync redirect refused (HTTP 307)")
        );
    }

    #[test]
    fn staged_payloads_are_private_unique_and_removed_on_drop() {
        let first = TempPayload::stage(b"first").unwrap();
        let second = TempPayload::stage(b"second").unwrap();
        assert_ne!(first.0, second.0);
        assert_eq!(plinth_backend::fs::read(&first.0).unwrap(), b"first");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&first.0).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
        let path = first.0.clone();
        drop(first);
        assert!(!plinth_backend::fs::exists(&path));
        assert_eq!(plinth_backend::fs::read(&second.0).unwrap(), b"second");
    }
}

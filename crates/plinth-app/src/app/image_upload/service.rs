//! `PicGo` and `PicList` accept a nonempty JSON list of local paths. Hand them
//! one private snapshot per request, never a live path from a Markdown file.
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use plinth_backend::fs;
use plinth_config::files;
use plinth_i18n::t;
use serde_json::{Value, json};

mod command;
mod requests;
use super::{
    Field, Provider,
    profiles::{Book, Profile},
    vault,
};
pub(super) use command::{arguments, program};
pub(super) use requests::{Plugin, base_url};

const MAX_REPLY: u64 = 64 * 1024;
const MAX_URL: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Failure {
    Config,
    Credential,
    Bound,
    Changed,
    Transport,
    Command,
    Source,
    Cancelled,
    Unavailable,
    Rejected,
    Unknown,
    Invalid,
    Finalization,
}

impl Failure {
    /// Only offer another transfer for definite failures. An ambiguous response
    /// may already have created an object on the host.
    pub(super) fn retry_summary(self) -> Option<&'static str> {
        Some(match self {
            Self::Rejected => t!("upload-image-insert-rejected"),
            Self::Unavailable => t!("upload-image-insert-unavailable"),
            Self::Transport => t!("upload-image-insert-transport"),
            Self::Credential => t!("upload-image-insert-credential"),
            _ => return None,
        })
    }

    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Config => t!("host-config-error"),
            Self::Credential => t!("host-credential-error"),
            Self::Bound => t!("host-bound"),
            Self::Changed => t!("host-changed"),
            Self::Transport => t!("host-transport-error"),
            Self::Command => t!("host-command-error"),
            Self::Cancelled => t!("upload-image-cancelled"),
            Self::Source => t!("upload-image-source"),
            Self::Unavailable => t!("upload-image-unavailable"),
            Self::Rejected => t!("upload-image-rejected"),
            Self::Unknown => t!("upload-image-unknown"),
            Self::Invalid => t!("upload-image-invalid"),
            Self::Finalization => t!("upload-image-finalization"),
        }
    }
}

pub(super) type Outcome = Result<String, Failure>;

struct Snapshot(PathBuf);

impl Snapshot {
    fn stage(bytes: &[u8], extension: &str) -> io::Result<Self> {
        let dir = files::runtime_dir()
            .or_else(files::cache_dir)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?
            .join("image-upload");
        files::ensure_private_dir(&dir)?;
        let (path, mut file) = plinth_backend::local::create_temporary(&dir, "image", true)?;
        let mut snapshot = Self(path);
        let result = file.write_all(bytes);
        drop(file);
        result?;
        // Some image hosts use the file extension for the object's MIME type.
        let stem = snapshot
            .0
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or(io::ErrorKind::InvalidData)?
            .trim_start_matches('.');
        let path = dir.join(format!("{stem}.{extension}"));
        fs::rename_no_replace(&snapshot.0, &path)?;
        snapshot.0 = path;
        Ok(snapshot)
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(super) fn upload(
    profile: &Profile,
    port: u16,
    bytes: &[u8],
    extension: &str,
    cancelled: &AtomicBool,
) -> Outcome {
    if cancelled.load(Ordering::Acquire) {
        return Err(Failure::Cancelled);
    }
    if Book::load()?.current() != profile {
        return Err(Failure::Changed);
    }
    if profile.provider == Provider::Command {
        return command::execute(profile, bytes, extension, cancelled);
    }
    if !profile.provider.local() {
        return requests::upload(profile, bytes, extension, cancelled);
    }
    let snapshot = Snapshot::stage(bytes, extension).map_err(|_| Failure::Source)?;
    if cancelled.load(Ordering::Acquire) {
        return Err(Failure::Cancelled);
    }
    if Book::load()?.current() != profile {
        return Err(Failure::Changed);
    }
    send(
        profile.port.unwrap_or(port),
        snapshot,
        crate::web::curl(),
        cancelled,
    )
}

fn send(port: u16, snapshot: Snapshot, mut curl: Command, cancelled: &AtomicBool) -> Outcome {
    let body = payload(&snapshot.0)?;
    curl.args([
        "--noproxy",
        "*",
        "--proto",
        "=http",
        "--globoff",
        "--silent",
        "--connect-timeout",
        "3",
        "--max-time",
        "60",
        "--max-redirs",
        "0",
        "--max-filesize",
        &MAX_REPLY.to_string(),
        "--header",
        "Content-Type: application/json",
        "--data-binary",
        "@-",
        "--write-out",
        "\n%{http_code}",
        &format!("http://127.0.0.1:{port}/upload"),
    ]);
    let (code, reply) = transfer(curl, &body, cancelled)?;
    match code {
        0 => parse_reply(&reply),
        7 => Err(Failure::Unavailable),
        _ => Err(Failure::Unknown),
    }
}

fn transfer(
    mut curl: Command,
    body: &[u8],
    cancelled: &AtomicBool,
) -> Result<(i32, Vec<u8>), Failure> {
    if cancelled.load(Ordering::Acquire) {
        return Err(Failure::Cancelled);
    }
    let mut child = curl
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Failure::Unavailable)?;
    // The snapshot path crosses the trust boundary only when written to stdin.
    if cancelled.load(Ordering::Acquire) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Failure::Cancelled);
    }
    let mut reply = Vec::new();
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut input| input.write_all(body).is_ok());
    let read = child
        .stdout
        .take()
        .is_some_and(|out| out.take(MAX_REPLY + 5).read_to_end(&mut reply).is_ok());
    if !sent || !read || reply.len() as u64 > MAX_REPLY + 4 {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Failure::Unknown);
    }
    let code = child
        .wait()
        .ok()
        .and_then(|status| status.code())
        .ok_or(Failure::Unknown)?;
    Ok((code, reply))
}

fn payload(path: &Path) -> Result<Vec<u8>, Failure> {
    // An empty list can cause the service to upload the user's clipboard.
    let path = path
        .to_str()
        .filter(|_| path.is_absolute())
        .ok_or(Failure::Source)?;
    Ok(json!({"list": [path]}).to_string().into_bytes())
}

fn parse_reply(reply: &[u8]) -> Outcome {
    let at = reply
        .iter()
        .rposition(|b| *b == b'\n')
        .ok_or(Failure::Unknown)?;
    let (body, status) = (&reply[..at], &reply[at + 1..]);
    if !matches!(status, [b'2', b'0'..=b'9', b'0'..=b'9']) {
        return Err(Failure::Unknown);
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| Failure::Invalid)?;
    if value["stage"] == "finalization" {
        return Err(Failure::Finalization);
    }
    match value["success"].as_bool() {
        Some(true) => {}
        Some(false) => return Err(Failure::Rejected),
        None => return Err(Failure::Invalid),
    }
    let Some([Value::String(url)]) = value["result"].as_array().map(Vec::as_slice) else {
        return Err(Failure::Invalid);
    };
    link(url)
}

fn link(url: &str) -> Outcome {
    if url.len() > MAX_URL
        || !url.starts_with("https://")
        || url.contains(['<', '>', '"', '\'', '\\', '`'])
        || url.contains(|c: char| c.is_whitespace() || c.is_control())
        || plinth_preview::import::validate_remote_image_url(url).is_err()
    {
        return Err(Failure::Invalid);
    }
    Ok(url.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn transport_sends_one_private_snapshot_and_removes_it_on_all_outcomes() {
        use std::os::unix::fs::PermissionsExt;
        let png = plinth_editor::paste::encode_png(1, 1, &[0, 1, 2, 255]).unwrap();
        for status in [0, 7, 28] {
            let snapshot = Snapshot::stage(&png, "png").unwrap();
            let path = snapshot.0.clone();
            assert_eq!(std::fs::read(&path).unwrap(), png);
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o077,
                0
            );
            assert_eq!(path.extension().unwrap(), "png");
            // No local socket and no real uploader. Exercise the actual subprocess pipes.
            let mut stub = crate::web::command("/bin/sh");
            stub.args([
                "-c",
                r#"
                for last do :; done
                test "$last" = http://127.0.0.1:36679/upload || exit 8
                test -f "$SNAPSHOT" || exit 8
                IFS= read -r body
                test "$body" = "$REQUEST" || exit 8
                printf '%s\n200' '{"success":true,"result":["https://img.example.org/upload.png"]}'
                exit "$STATUS"
            "#,
                "mock-upload",
            ])
            .env("SNAPSHOT", &path)
            .env("REQUEST", json!({"list":[path]}).to_string())
            .env("STATUS", status.to_string());
            let result = send(36679, snapshot, stub, &AtomicBool::new(false));
            assert!(!path.exists());
            assert_eq!(
                result,
                match status {
                    0 => Ok("https://img.example.org/upload.png".into()),
                    7 => Err(Failure::Unavailable),
                    _ => Err(Failure::Unknown),
                }
            );
        }
    }

    #[test]
    fn one_explicit_file_only() {
        let path = std::env::temp_dir().join("图 2.png");
        let request: Value = serde_json::from_slice(&payload(&path).unwrap()).unwrap();
        assert_eq!(request, json!({"list": [path]}));
        assert!(payload(Path::new("")).is_err());
    }

    #[test]
    fn require_one_public_https_url_and_discard_provider_metadata() {
        let response = |result: Value| {
            parse_reply(
                format!(
                    "{}\n200",
                    json!({"success":true, "result":result, "fullResult":[{"secret":"hidden"}]})
                )
                .as_bytes(),
            )
        };
        let url = "https://img.example.org/a(b).png?x=1&y=2";
        assert_eq!(response(json!([url])).unwrap(), url);
        for result in [
            json!([]),
            json!([url, url]),
            json!([42]),
            json!(["file:///a"]),
            json!(["https://127.0.0.1/a"]),
            json!(["http://example.org/a"]),
            json!(["https://example.org/x\nz"]),
            json!(["https://example.org/x\" onerror=\""]),
            json!(["https://example.org/x>"]),
        ] {
            assert_eq!(response(result), Err(Failure::Invalid));
        }
        assert_eq!(
            parse_reply(b"{\"success\":false}\n200"),
            Err(Failure::Rejected)
        );
        assert_eq!(
            parse_reply(b"{\"success\":false,\"stage\":\"finalization\"}\n200"),
            Err(Failure::Finalization)
        );
        assert_eq!(parse_reply(b"{}\n302"), Err(Failure::Unknown));
    }
}

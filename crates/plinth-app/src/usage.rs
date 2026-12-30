//! Desktop activity is reported once per UTC day. No editor or document data.
use std::io::Write;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use plinth_config::files;
use serde::{Deserialize, Serialize};

static START: OnceLock<Instant> = OnceLock::new();
static STARTUP: OnceLock<&str> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static SCHEDULED: AtomicU64 = AtomicU64::new(0);
static STATE: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize)]
struct State {
    id: String,
    sent: Option<u64>,
}

fn day() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400
}

fn bucket(ms: u128) -> &'static str {
    match ms {
        0..100 => "<100ms",
        100..250 => "100-250ms",
        250..500 => "250-500ms",
        500..1000 => "500ms-1s",
        1000..2000 => "1-2s",
        _ => ">=2s",
    }
}

pub(crate) fn begin(started: Instant) {
    let _ = START.set(started);
}

pub(crate) fn allowed() -> bool {
    let off = |key, values: &[&str]| {
        std::env::var(key).is_ok_and(|s| values.contains(&s.trim().to_ascii_lowercase().as_str()))
    };
    !off("DO_NOT_TRACK", &["1", "true"]) && !off("PLINTH_TELEMETRY", &["0", "off", "no", "false"])
}

fn path() -> Option<PathBuf> {
    Some(files::state_dir()?.join("usage").join("telemetry.json"))
}

fn read() -> Option<State> {
    let file = path()?;
    let meta = plinth_backend::fs::symlink_metadata(&file).ok()?;
    if !meta.is_file() || meta.len > 256 {
        return None;
    }
    let bytes = plinth_backend::fs::read(file).ok()?;
    let state: State = serde_json::from_slice(&bytes).ok()?;
    let id = state.id.as_bytes();
    (id.len() == 36
        && id[14] == b'4'
        && matches!(id[19], b'8' | b'9' | b'a' | b'b')
        && id.iter().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                *c == b'-'
            } else {
                c.is_ascii_hexdigit() && !c.is_ascii_uppercase()
            }
        }))
    .then_some(state)
}

fn save(state: &State) -> Option<()> {
    let file = path()?;
    let bytes = serde_json::to_vec(state).ok()?;
    let (temp, mut handle) = files::create_temporary(file.parent()?, "telemetry", true).ok()?;
    let result = handle.write_all(&bytes);
    drop(handle);
    if result
        .and_then(|()| files::replace_file(&temp, &file))
        .is_err()
    {
        let _ = plinth_backend::fs::remove_file(temp);
        return None;
    }
    Some(())
}

fn new_id() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).ok()?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

fn payload(id: &str) -> serde_json::Value {
    let kind = if files::portable_dir().is_some() {
        "portable"
    } else if cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_some() {
        "appimage"
    } else if cfg!(target_os = "linux") && std::env::var_os("FLATPAK_ID").is_some() {
        "flatpak"
    } else if cfg!(target_os = "macos") {
        "app"
    } else {
        "other"
    };
    let version = plinth_version::VERSION;
    let locale =
        plinth_i18n::external_locale().unwrap_or_else(|| plinth_i18n::locale().tag().to_owned());
    let os = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        _ => "Other",
    };
    let arch = match std::env::consts::ARCH {
        a @ ("aarch64" | "x86_64" | "x86" | "arm") => a,
        _ => "other",
    };
    serde_json::json!({
        "schemaVersion": 1,
        "installId": id,
        "appVersion": version,
        "channel": if version.contains('-') { "preview" } else { "stable" },
        "os": os,
        "arch": arch,
        "installKind": kind,
        "locale": report_locale(&locale),
        "coldStart": STARTUP.get().copied().unwrap_or("—")
    })
}

// Only send a language, optional script and region. Never forward private tags.
fn report_locale(tag: &str) -> &str {
    let mut segments = tag.split('-').peekable();
    let language = segments.next().unwrap_or_default();
    if !(2..=3).contains(&language.len()) || !language.bytes().all(|b| b.is_ascii_lowercase()) {
        return "other";
    }
    if let Some(script) = segments.next_if(|s| s.len() == 4) {
        if !script.as_bytes()[0].is_ascii_uppercase()
            || !script.bytes().skip(1).all(|b| b.is_ascii_lowercase())
        {
            return "other";
        }
    }
    if let Some(region) = segments.next() {
        let valid = match region.len() {
            2 => region.bytes().all(|b| b.is_ascii_uppercase()),
            3 => region.bytes().all(|b| b.is_ascii_digit()),
            _ => false,
        };
        if !valid || segments.next().is_some() {
            return "other";
        }
    }
    tag
}

pub(crate) fn preview() -> String {
    let state = read();
    let id = state.as_ref().map_or("—", |s| s.id.as_str());
    serde_json::to_string_pretty(&payload(id)).unwrap_or_default()
}

pub(crate) fn first_frame() -> bool {
    let Some(start) = START.get() else {
        return false;
    };
    if STARTUP.get().is_some() || STARTUP.set(bucket(start.elapsed().as_millis())).is_err() {
        return false;
    }
    let notice = ENABLED.load(Ordering::Acquire) && read().is_none();
    activity();
    notice
}

pub(crate) fn configure(on: bool) {
    if START.get().is_none() || cfg!(any(test, debug_assertions)) {
        return;
    }
    let on = on && allowed();
    if ENABLED.swap(on, Ordering::AcqRel) != on {
        GENERATION.fetch_add(1, Ordering::AcqRel);
        SCHEDULED.store(0, Ordering::Release);
    }
    if !on {
        let _guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(file) = path() {
            let _ = plinth_backend::fs::remove_file(file);
        }
    } else {
        activity();
    }
}

pub(crate) fn activity() {
    if !ENABLED.load(Ordering::Acquire) || STARTUP.get().is_none() {
        return;
    }
    let today = day();
    if SCHEDULED.load(Ordering::Acquire) == today
        || SCHEDULED.swap(today, Ordering::AcqRel) == today
    {
        return;
    }
    let generation = GENERATION.load(Ordering::Acquire);
    let _ = std::thread::Builder::new()
        .name("plinth-usage".into())
        .spawn(move || {
            let current = || {
                ENABLED.load(Ordering::Acquire)
                    && GENERATION.load(Ordering::Acquire) == generation
                    && day() == today
                    && allowed()
            };
            let _ = report(today, current, std::thread::sleep, send);
        });
}

fn report(
    today: u64,
    current: impl Fn() -> bool,
    wait: impl Fn(Duration),
    mut post: impl FnMut(&str) -> Option<u16>,
) -> Option<()> {
    let dir = files::state_dir()?.join("usage");
    files::ensure_private_dir(&dir).ok()?;
    let lock = dir.join("telemetry.lock");
    let mut state = {
        let _file = files::lock_file(&lock, true).ok()??;
        let _guard = STATE.lock().ok()?;
        if !current() {
            return None;
        }
        if let Some(state) = read() {
            state
        } else {
            let state = State {
                id: new_id()?,
                sent: None,
            };
            save(&state)?;
            state
        }
    };
    if state.sent == Some(today) {
        return Some(());
    }
    let mut random = [0];
    getrandom::getrandom(&mut random).ok()?;
    for delay in [30 + u64::from(random[0]) % 91, 300, 1800] {
        wait(Duration::from_secs(delay));
        if !current() {
            break;
        }
        let _file = files::lock_file(&lock, true).ok()??;
        let latest = read()?;
        if latest.id != state.id || latest.sent == Some(today) {
            break;
        }
        let (config, issues) = plinth_config::Config::load();
        if !issues.is_empty() || config.telemetry_enabled == Some(false) {
            break;
        }
        let body = payload(&state.id).to_string();
        if !current() {
            break;
        }
        match post(&body) {
            Some(204) => {
                let _guard = STATE.lock().ok()?;
                if current() && read().is_some_and(|s| s.id == state.id) {
                    state.sent = Some(today);
                    save(&state)?;
                }
                break;
            }
            Some(429 | 500..=599) | None => (),
            _ => break,
        }
    }
    Some(())
}

fn send(body: &str) -> Option<u16> {
    let mut child = crate::web::curl()
        .args([
            "--silent",
            "--max-time",
            "5",
            "--connect-timeout",
            "3",
            "--proto",
            "=https",
            "--header",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
            "--output",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
            "--write-out",
            "%{http_code}",
            "https://usage.plinthwrite.com/v2/usage",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let written = child.stdin.take()?.write_all(body.as_bytes());
    let output = child.wait_with_output().ok()?;
    written.ok()?;
    if !output.status.success() {
        return None;
    }
    std::str::from_utf8(&output.stdout).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_deduplicate_and_cancel_before_delivery() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        let post = |_: &str| {
            calls.set(calls.get() + 1);
            Some(if calls.get() == 1 { 503 } else { 204 })
        };
        report(10, || true, |_| {}, post).unwrap();
        let initial = read().unwrap();
        assert_eq!(initial.sent, Some(10));
        report(10, || true, |_| {}, post).unwrap();
        assert_eq!(calls.get(), 2);
        let enabled = Cell::new(true);
        report(11, || enabled.get(), |_| enabled.set(false), post).unwrap();
        assert_eq!(calls.get(), 2);
        report(11, || true, |_| {}, post).unwrap();
        assert_eq!(calls.get(), 3);
        assert_eq!(read().unwrap().id, initial.id);
        assert_eq!(read().unwrap().sent, Some(11));
    }

    #[test]
    fn daily_payload_has_only_public_environment_fields() {
        let id = new_id().unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        let body = payload(&id);
        assert_eq!(body["installId"], id);
        assert_eq!(body.as_object().unwrap().len(), 9);
        assert_eq!(report_locale("zh-Hant-TW"), "zh-Hant-TW");
        assert_eq!(report_locale("en-US-x-private"), "other");
        assert_eq!(bucket(99), "<100ms");
        assert_eq!(bucket(100), "100-250ms");
        assert_eq!(bucket(2000), ">=2s");
    }
}

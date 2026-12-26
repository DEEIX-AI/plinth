//! Invoke one explicitly configured executable. No shell expansion or Markdown arguments.
use super::*;
use std::time::{Duration, Instant};

pub(in crate::app::image_upload) fn program(s: &str) -> Result<&str, Failure> {
    let path = Path::new(s);
    if !path.is_absolute()
        || s.starts_with("//")
        || s.starts_with(r"\\")
        || plinth_backend::is_remote(path)
        || cfg!(windows) && !s.to_ascii_lowercase().ends_with(".exe")
        || s.chars().any(char::is_control)
    {
        return Err(Failure::Config);
    }
    Ok(s)
}

pub(in crate::app::image_upload) fn arguments(s: &str) -> Result<Vec<String>, Failure> {
    let args: Vec<String> = if s.is_empty() {
        vec!["{file}".into()]
    } else {
        serde_json::from_str(s).map_err(|_| Failure::Config)?
    };
    if args.len() > 32
        || args.iter().filter(|s| *s == "{file}").count() != 1
        || args.iter().any(|s| s.chars().any(char::is_control))
    {
        return Err(Failure::Config);
    }
    Ok(args)
}

pub(super) fn execute(p: &Profile, bytes: &[u8], ext: &str, cancelled: &AtomicBool) -> Outcome {
    let mut cmd = crate::web::command(program(p.value(Field::Program))?);
    let args = arguments(p.value(Field::Arguments))?;
    let snapshot = Snapshot::stage(bytes, ext).map_err(|_| Failure::Source)?;
    for arg in args {
        if arg == "{file}" {
            cmd.arg(&snapshot.0);
        } else {
            cmd.arg(arg);
        }
    }
    cmd.current_dir(snapshot.0.parent().ok_or(Failure::Source)?)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if Book::load()?.current() != p {
        return Err(Failure::Changed);
    }
    run(cmd, cancelled, Duration::from_secs(90))
}

fn run(mut cmd: Command, cancelled: &AtomicBool, limit: Duration) -> Outcome {
    if cancelled.load(Ordering::Acquire) {
        return Err(Failure::Cancelled);
    }
    let mut child = cmd.spawn().map_err(|_| Failure::Command)?;
    let out = child.stdout.take().ok_or(Failure::Command)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = out
            .take(MAX_REPLY + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = tx.send(result);
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(Failure::Unknown),
            Ok(None) if start.elapsed() < limit && !cancelled.load(Ordering::Acquire) => {
                std::thread::sleep(Duration::from_millis(40));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Failure::Unknown);
            }
        }
    }
    let bytes = rx
        .recv_timeout(Duration::from_secs(1))
        .map_err(|_| Failure::Unknown)?
        .map_err(|_| Failure::Unknown)?;
    if bytes.len() as u64 > MAX_REPLY {
        return Err(Failure::Invalid);
    }
    let s = std::str::from_utf8(&bytes).map_err(|_| Failure::Invalid)?;
    link(
        s.lines()
            .filter(|s| !s.trim().is_empty())
            .next_back()
            .ok_or(Failure::Invalid)?
            .trim(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_argument_is_a_single_value() {
        assert!(program("relative-script").is_err());
        assert!(arguments(r#"["upload","{file}"]"#).is_ok());
        assert!(arguments(r#"["upload {file}"]"#).is_err());
        assert!(arguments(r#"["{file}","{file}"]"#).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn process_reads_last_https_line_and_checks_cancellation() {
        let stub = || {
            let mut cmd = Command::new("/bin/echo");
            cmd.arg("Upload Success:\nhttps://images.example.org/a.png")
                .stdout(Stdio::piped());
            cmd
        };
        assert_eq!(
            run(stub(), &AtomicBool::new(true), Duration::from_secs(1)),
            Err(Failure::Cancelled)
        );
        assert_eq!(
            run(stub(), &AtomicBool::new(false), Duration::from_secs(5)).unwrap(),
            "https://images.example.org/a.png"
        );
    }
}

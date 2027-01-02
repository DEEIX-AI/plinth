//! One locked directory per download. Remove only our own payload and lock,
//! never a directory tree selected by a filename prefix alone.

#![allow(
    clippy::disallowed_methods,
    reason = "local-only: update staging files"
)]

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const PREFIX: &str = ".plinth.update-";
const LOCK: &str = "plinth.lock";
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const PAYLOADS: [&str; 3] = ["plinth-setup.exe", "plinth-setup.msi", "plinth.AppImage"];

#[derive(Debug)]
pub(super) struct Stage {
    pub path: PathBuf,
    lock: Option<File>,
}

impl Stage {
    pub fn new(root: &Path, name: &str) -> io::Result<Self> {
        assert!(PAYLOADS.contains(&name));
        let mut builder = tempfile::Builder::new();
        builder.prefix(PREFIX).rand_bytes(12);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir_in(root)?;
        let mut lock = File::create_new(dir.path().join(LOCK))?;
        lock.try_lock()?;
        lock.write_all(name.as_bytes())?;
        Ok(Self {
            path: dir.keep().join(name),
            lock: Some(lock),
        })
    }

    #[cfg(windows)]
    pub fn refresh(&self) -> io::Result<()> {
        // A user can leave the downloaded update pending for days. Cover the
        // time between releasing this handle and PowerShell taking ownership.
        self.lock
            .as_ref()
            .unwrap()
            .set_modified(std::time::SystemTime::now())
    }

    #[cfg(any(windows, test))]
    pub fn hand_off(mut self) {
        if let Some(lock) = self.lock.take() {
            let _ = lock.unlock();
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let Some(lock) = self.lock.take() else { return };
        let Some(dir) = self.path.parent() else {
            return;
        };
        if !metadata(dir).is_some_and(|meta| meta.is_dir()) {
            return;
        }
        #[cfg(unix)]
        {
            // The AppImage can be in a shared folder. Check that the directory
            // still contains the same lock before unlinking anything inside.
            use std::os::unix::fs::MetadataExt;
            let (Ok(open), Some(current)) = (lock.metadata(), metadata(&dir.join(LOCK))) else {
                return;
            };
            if (open.dev(), open.ino()) != (current.dev(), current.ino()) {
                return;
            }
        }
        if let Err(error) = fs::remove_file(&self.path)
            && error.kind() != io::ErrorKind::NotFound
        {
            // Keep the marker for a later retry.
            eprintln!("plinth: cannot remove staged update: {error}");
            return;
        }
        drop(lock);
        let _ = fs::remove_file(dir.join(LOCK));
        let _ = fs::remove_dir(dir);
    }
}

fn metadata(path: &Path) -> Option<fs::Metadata> {
    let meta = path.symlink_metadata().ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
    }
    (!meta.is_symlink()).then_some(meta)
}

fn abandoned(dir: &Path, now: SystemTime) -> Option<Stage> {
    if !metadata(dir)?.is_dir() {
        return None;
    }
    let marker = dir.join(LOCK);
    if !metadata(&marker)?.is_file() {
        return None;
    }
    let mut lock = File::open(&marker).ok()?;
    lock.try_lock().ok()?;
    if now
        .duration_since(lock.metadata().ok()?.modified().ok()?)
        .ok()?
        < MAX_AGE
    {
        return None;
    }
    let mut name = String::new();
    (&mut lock).take(32).read_to_string(&mut name).ok()?;
    if !PAYLOADS.contains(&name.as_str()) {
        return None;
    }
    let path = dir.join(name);
    if path.try_exists().ok()? && !metadata(&path)?.is_file() {
        return None;
    }
    Some(Stage {
        path,
        lock: Some(lock),
    })
}

pub(super) fn sweep(root: &Path) {
    sweep_at(root, SystemTime::now());
}

fn sweep_at(root: &Path, now: SystemTime) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name
            .strip_prefix(PREFIX)
            .is_some_and(|id| id.len() == 12 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            drop(abandoned(&entry.path(), now));
        }
        #[cfg(windows)]
        if name.starts_with("run-") {
            sweep_legacy(&entry.path(), name, now, crate::windows::uptime());
        }
    }
}

// Old Windows builds did not use a lock. Only a reboot proves that a task
// which prepared the installer can no longer be waiting for the user to exit.
#[cfg(any(windows, test))]
fn sweep_legacy(dir: &Path, name: &str, now: SystemTime, uptime: Duration) {
    let Some((pid, seq)) = name.strip_prefix("run-").and_then(|s| s.split_once('-')) else {
        return;
    };
    if pid.parse::<u32>().is_err()
        || seq.parse::<u64>().is_err()
        || !metadata(dir).is_some_and(|m| m.is_dir())
    {
        return;
    }
    for file in ["plinth-setup.exe", "plinth-setup.msi"] {
        let path = dir.join(file);
        if metadata(&path)
            .filter(|m| m.is_file())
            .and_then(|m| m.modified().ok())
            .and_then(|mtime| now.duration_since(mtime).ok())
            .is_some_and(|age| age > uptime.max(MAX_AGE))
            && fs::remove_file(path).is_ok()
        {
            let _ = fs::remove_dir(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_legacy_cleanup_requires_a_prior_boot_and_known_filename() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("run-123-0");
        fs::create_dir(&dir).unwrap();
        let payload = dir.join("plinth-setup.msi");
        let neighbor = dir.join("other.txt");
        fs::write(&payload, "installer").unwrap();
        fs::write(&neighbor, "keep").unwrap();
        let later = SystemTime::now() + MAX_AGE + Duration::from_secs(60);
        sweep_legacy(&dir, "run-123-0", later, MAX_AGE * 2);
        assert!(payload.exists());
        sweep_legacy(&dir, "run-123-0", later, Duration::ZERO);
        assert!(!payload.exists());
        assert!(neighbor.exists());
    }

    #[cfg(unix)]
    #[test]
    fn update_cleanup_skips_substituted_directories_and_links() {
        let root = tempfile::tempdir().unwrap();
        let stage = Stage::new(root.path(), "plinth.AppImage").unwrap();
        let dir = stage.path.parent().unwrap().to_owned();
        let moved = root.path().join("moved");
        fs::rename(&dir, &moved).unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(&stage.path, "unrelated").unwrap();
        fs::write(dir.join(LOCK), "invalid").unwrap();
        drop(stage);
        let link = root.path().join(".plinth.update-abcdefghijkl");
        std::os::unix::fs::symlink(&moved, &link).unwrap();
        sweep_at(root.path(), SystemTime::now() + MAX_AGE * 2);
        assert_eq!(fs::read(dir.join("plinth.AppImage")).unwrap(), b"unrelated");
        assert!(moved.join(LOCK).exists());
    }

    #[test]
    fn update_recovery_requires_an_expired_unlocked_marker_and_preserves_neighbors() {
        let root = tempfile::tempdir().unwrap();
        for name in PAYLOADS {
            let stage = Stage::new(root.path(), name).unwrap();
            let dir = stage.path.parent().unwrap().to_owned();
            let payload = stage.path.clone();
            fs::write(&payload, "installer").unwrap();
            let neighbor = dir.join("other.txt");
            fs::write(&neighbor, "keep").unwrap();
            let later = SystemTime::now() + MAX_AGE + Duration::from_secs(60);
            assert!(abandoned(&dir, later).is_none());
            stage.hand_off();
            sweep(root.path());
            assert!(payload.exists());
            sweep_at(root.path(), later);
            assert!(!payload.exists());
            assert_eq!(fs::read_to_string(neighbor).unwrap(), "keep");
        }
    }
}

//! Quick Look hands this process a single local URL. Open only regular files, and walk
//! image paths descriptor by descriptor so a replaced symlink cannot escape the note folder.
use base64ct::{Base64, Encoding};
use rustix::fs::{Mode, OFlags, open, openat};
use std::cell::OnceCell;
use std::fs::{File, Metadata};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::path::{Component, Path};

const FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW);

fn same_version(a: &Metadata, b: &Metadata) -> bool {
    a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.len() == b.len()
        && a.mtime() == b.mtime()
        && a.mtime_nsec() == b.mtime_nsec()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec()
}

fn read(file: &File, limit: u64) -> Option<(Vec<u8>, Metadata)> {
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > limit || plinth_backend::is_cloud_placeholder(&meta) {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 == meta.len() && same_version(&meta, &file.metadata().ok()?))
        .then_some((bytes, meta))
}

pub(super) fn document(path: &Path) -> Option<(Vec<u8>, Metadata)> {
    if !path.is_absolute() {
        return None;
    }
    let file = File::from(open(path, FLAGS, Mode::empty()).ok()?);
    read(&file, 2 << 20)
}

#[allow(
    clippy::disallowed_methods,
    reason = "Compare Unix device and inode against the open file without following a replacement link"
)]
pub(super) fn current(path: &Path, version: &Metadata) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|now| same_version(version, &now))
}

fn local_path(url: &str) -> Option<PathBuf> {
    if url.len() > 2048 {
        return None;
    }
    let name = plinth_core::percent::decode_strict(url.split(['?', '#']).next()?)?;
    if name.contains([':', '\\']) || name.chars().any(char::is_control) {
        return None;
    }
    let path = PathBuf::from(name);
    path.components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        .then_some(path)
}

pub(super) fn fallback_label(url: &str) -> Option<String> {
    let path = local_path(url)?;
    plinth_preview::image::inline_subtype(&path)?;
    Some(path.file_name()?.to_str()?.to_owned())
}

pub(super) struct Images<'a> {
    note: &'a Path,
    version: &'a Metadata,
    parent: OnceCell<Option<File>>,
    attempts: usize,
    bytes: u64,
    pixels: u64,
    pub(super) missing_local: bool,
}

impl<'a> Images<'a> {
    pub(super) fn new(note: &'a Path, version: &'a Metadata) -> Self {
        Self {
            note,
            version,
            parent: OnceCell::new(),
            attempts: 32,
            bytes: 6 << 20,
            pixels: 24_000_000,
            missing_local: false,
        }
    }

    pub(super) fn load(&mut self, url: &str) -> Option<String> {
        self.attempts = self.attempts.checked_sub(1)?;
        if self.bytes == 0 || self.pixels == 0 {
            return None;
        }
        let limit = self.bytes.min(4 << 20);
        // Finder often grants only the selected note. Self-contained images still work.
        // Rebuild a canonical data URL from checked bytes, never pass through user markup.
        let (mime, bytes) = if let Some(data) = url.strip_prefix("data:image/") {
            let (mime, encoded) = data.split_once(";base64,")?;
            if !matches!(mime, "png" | "jpeg" | "gif" | "webp")
                || encoded.len() as u64 > limit.div_ceil(3) * 4
            {
                return None;
            }
            (mime, Base64::decode_vec(encoded).ok()?)
        } else {
            let path = local_path(url)?;
            let mime = plinth_preview::image::inline_subtype(&path)?;
            let Some(bytes) = self.relative(&path, limit) else {
                self.missing_local = true;
                return None;
            };
            (mime, bytes)
        };
        self.bytes = self.bytes.checked_sub(bytes.len() as u64)?;
        let size = plinth_preview::image::probe_inline(&bytes, mime)?;
        self.pixels = self
            .pixels
            .checked_sub(u64::from(size.width) * u64::from(size.height))?;
        Some(format!(
            "data:image/{mime};base64,{}",
            Base64::encode_string(&bytes)
        ))
    }

    // Request directory access only for a local raster. Verify that the directory
    // still contains the selected file, then reuse that descriptor (or denial).
    fn directory(&self) -> Option<&File> {
        self.parent
            .get_or_init(|| {
                let dir = File::from(
                    open(
                        self.note.parent()?,
                        FLAGS | OFlags::DIRECTORY,
                        Mode::empty(),
                    )
                    .ok()?,
                );
                let note =
                    File::from(openat(&dir, self.note.file_name()?, FLAGS, Mode::empty()).ok()?);
                same_version(self.version, &note.metadata().ok()?).then_some(dir)
            })
            .as_ref()
    }

    fn relative(&self, path: &Path, limit: u64) -> Option<Vec<u8>> {
        let mut dir = self.directory()?.try_clone().ok()?;
        for part in path.parent()?.components() {
            match part {
                Component::Normal(name) => {
                    dir = openat(&dir, name, FLAGS | OFlags::DIRECTORY, Mode::empty())
                        .ok()?
                        .into();
                }
                Component::CurDir => {}
                _ => return None,
            }
        }
        let file = openat(&dir, path.file_name()?, FLAGS, Mode::empty()).ok()?;
        read(&file.into(), limit).map(|(bytes, _)| bytes)
    }
}

#[test]
fn inline_or_ineligible_sources_never_probe_the_parent_folder() {
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("note.md");
    std::fs::write(&note, "sample").unwrap();
    let (_, version) = document(&note).unwrap();
    let mut images = Images::new(&note, &version);
    for url in [
        "data:image/png;base64,AA==",
        "https://example.invalid/a.png",
        "file:///tmp/img.jpg",
        "folder/file.svg",
        "../img.png",
    ] {
        assert!(images.load(url).is_none());
        assert!(images.parent.get().is_none());
    }
    assert!(images.load("absent.png").is_none());
    assert!(images.parent.get().is_some());
}

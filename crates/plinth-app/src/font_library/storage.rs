//! 上游文件按长度和 SHA-256 校验后才交给解包程序和字体解析器。
#![allow(
    clippy::disallowed_methods,
    reason = "local-only: font cache reads and writes only the local Plinth data directory"
)]

use super::{Asset, Failure, License, Package};
use plinth_render::FontFamily;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn directory() -> Option<PathBuf> {
    plinth_config::files::fonts_dir()
}

use super::advice::TagEdits;
use plinth_theme::font_catalog::FontTag;

const TAGS_FILE: &str = "font-tags.json";

pub(super) fn read_tag_edits(dir: &Path) -> Result<TagEdits, Failure> {
    match File::open(dir.join(TAGS_FILE)) {
        Ok(file) => serde_json::from_reader(io::BufReader::new(file)).map_err(|_| Failure::Disk),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(TagEdits::new()),
        Err(err) => Err(err.into()),
    }
}

pub(super) fn save_tag_edit(
    dir: &Path,
    family: &str,
    change: Option<(FontTag, bool)>,
) -> Result<TagEdits, Failure> {
    // 先重新读取，防止在配置损坏时用空表覆盖其他字族的校正。
    let mut edits = read_tag_edits(dir)?;
    if let Some((tag, enabled)) = change {
        edits
            .entry(family.to_owned())
            .or_default()
            .insert(tag, enabled);
    } else {
        edits.remove(family);
    }
    let bytes = serde_json::to_vec_pretty(&edits).map_err(|_| Failure::Disk)?;
    plinth_config::files::write_atomic_bytes(&dir.join(TAGS_FILE), &bytes)?;
    Ok(edits)
}

impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::Disk
    }
}

fn check(mut input: impl Read, len: u64, expected: &str) -> Result<(), Failure> {
    let mut digest = Sha256::new();
    if io::copy(&mut input.by_ref().take(len + 1), &mut digest)? != len
        || format!("{:x}", digest.finalize()) != expected
    {
        return Err(Failure::Integrity);
    }
    Ok(())
}

/// 限制子进程标准输出，即使服务器未声明大小也不接收超出清单的文件。
fn pipe(
    cmd: &mut Command,
    dest: &Path,
    limit: u64,
    error: Failure,
    mut progress: impl FnMut(u64),
) -> Result<(), Failure> {
    let mut file = File::create(dest)?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| error)?;
    let result = (|| {
        let mut output = child.stdout.take().ok_or(error)?;
        let mut buf = [0_u8; 32 * 1024];
        let mut received = 0;
        loop {
            let n = output.read(&mut buf).map_err(|_| error)?;
            if n == 0 {
                break;
            }
            received += n as u64;
            if received > limit {
                return Err(Failure::Integrity);
            }
            file.write_all(&buf[..n])?;
            progress(received);
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait();
    result?;
    if !status.map_err(|_| error)?.success() {
        return Err(error);
    }
    Ok(())
}

fn fetch(asset: &Asset, dest: &Path, mut progress: impl FnMut(u64)) -> Result<(), Failure> {
    let mut curl = crate::web::curl();
    curl.args([
        "--silent",
        "--fail",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "15",
        "--max-time",
        "600",
        "--speed-limit",
        "128",
        "--speed-time",
        "45",
        "--url",
        asset.url,
    ]);
    // 代理偶发断连时重新创建目标文件，避免 curl 对管道重试拼接了两次响应。
    for attempt in 0..3 {
        match pipe(
            &mut curl,
            dest,
            asset.bytes,
            Failure::Network,
            &mut progress,
        ) {
            Err(Failure::Network) if attempt < 2 => {
                std::thread::sleep(std::time::Duration::from_millis(500 << attempt));
            }
            result => {
                result?;
                break;
            }
        }
    }
    check(File::open(dest)?, asset.bytes, asset.sha256)
}

/// 只读取编译进清单的成员并输出到指定文件，不向文件系统展开包中的路径。
fn extract(archive: &Path, member: &str, out: &Path, limit: u64, zip: bool) -> Result<(), Failure> {
    let tar = if cfg!(any(target_os = "macos", windows)) {
        "tar"
    } else {
        "bsdtar"
    };
    let escaped = member.replace('[', r"\[").replace(']', r"\]");
    let mut cmd = crate::web::command(tar);
    cmd.arg("-xOf").arg(archive).arg(&escaped);
    match pipe(&mut cmd, out, limit, Failure::Archive, |_| {}) {
        Err(Failure::Archive) => {
            let mut fallback = if zip {
                let mut c = crate::web::command("unzip");
                c.arg("-p");
                c
            } else {
                let mut c = crate::web::command("7z");
                c.args(["x", "-so"]);
                c
            };
            fallback
                .arg(archive)
                .arg(if zip { escaped.as_str() } else { member });
            pipe(&mut fallback, out, limit, Failure::Archive, |_| {})
        }
        result => result,
    }
}

fn license_file(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("LICENSE-{n}.txt"))
}

fn license_count(pkg: &Package) -> usize {
    match pkg.license {
        License::Bundled(items) => items.len(),
        License::Remote(_) => 1,
    }
}

fn prepare(dir: &Path, pkg: &Package, mut progress: impl FnMut(u8)) -> Result<(), Failure> {
    let font = dir.join(pkg.filename);
    let archive = dir.join("archive");
    let download = if pkg.member.is_some() {
        &archive
    } else {
        &font
    };
    let mut last = 0;
    fetch(&pkg.source, download, |n| {
        let percent = (n * 99 / pkg.source.bytes) as u8;
        if last < percent {
            progress(percent);
            last = percent;
        }
    })?;
    let zip = pkg.source.url.ends_with(".zip");
    if let Some(member) = pkg.member {
        extract(&archive, member, &font, pkg.bytes, zip)?;
        check(File::open(&font)?, pkg.bytes, pkg.sha256)?;
    }
    match &pkg.license {
        License::Remote(asset) => fetch(asset, &license_file(dir, 0), |_| {})?,
        License::Bundled(paths) => {
            for (n, name) in paths.iter().enumerate() {
                let license = license_file(dir, n);
                extract(&archive, name, &license, 512 * 1024, zip)?;
                if fs::metadata(license)?.len() == 0 {
                    return Err(Failure::Integrity);
                }
            }
        }
    }
    if pkg.member.is_some() {
        fs::remove_file(archive)?;
    }
    plinth_render::FontSpec::Path(font)
        .check()
        .map_err(|_| Failure::Unsupported)
}

pub(super) fn load(root: &Path, pkg: &Package) -> Result<FontFamily, Failure> {
    let dir = root.join(pkg.id);
    let path = dir.join(pkg.filename);
    if !dir.symlink_metadata()?.is_dir()
        || !path.symlink_metadata()?.is_file()
        || (0..license_count(pkg)).any(|n| !license_file(&dir, n).is_file())
    {
        return Err(Failure::Integrity);
    }
    check(File::open(&path)?, pkg.bytes, pkg.sha256)?;
    plinth_render::read_application_font(&path)
        .filter(|font| font.matches_name(pkg.family))
        .ok_or(Failure::Unsupported)
}

pub(super) fn install(
    root: &Path,
    pkg: &Package,
    progress: impl FnMut(u8),
) -> Result<FontFamily, Failure> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(root)?;
    let dest = root.join(pkg.id);
    let stage = root.join(format!(
        ".{}-{}-{}",
        pkg.id,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&stage)?;
    let result = prepare(&stage, pkg, progress).and_then(|()| {
        if dest.exists() {
            if let Ok(existing) = load(root, pkg) {
                return Ok(existing);
            }
            remove(root, pkg)?;
        }
        plinth_backend::fs::rename_no_replace(&stage, &dest)?;
        load(root, pkg).inspect_err(|_| {
            let _ = remove(root, pkg);
        })
    });
    let _ = fs::remove_dir_all(&stage);
    result
}

/// 只移除清单内的私有文件，不根据字体名解析系统字体，也不递归删除未知内容。
pub(super) fn remove(root: &Path, pkg: &Package) -> Result<(), Failure> {
    let dir = root.join(pkg.id);
    if !dir.symlink_metadata()?.is_dir() {
        return Err(Failure::Disk);
    }
    let unlink = |path: PathBuf| match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(Failure::Disk),
        _ => Ok(()),
    };
    unlink(dir.join(pkg.filename))?;
    for n in 0..license_count(pkg) {
        unlink(license_file(&dir, n))?;
    }
    let _ = fs::remove_dir(dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font_library::PACKAGES;

    #[test]
    fn font_tag_edits_survive_reload_and_reset_one_family() {
        let dir = std::env::temp_dir().join(format!("plinth-tags-{}", std::process::id()));
        save_tag_edit(&dir, "departuremono", Some((FontTag::Pixel, false))).unwrap();
        save_tag_edit(&dir, "inter", Some((FontTag::Heading, true))).unwrap();
        let loaded = read_tag_edits(&dir).unwrap();
        assert!(!loaded["departuremono"][&FontTag::Pixel]);
        save_tag_edit(&dir, "departuremono", None).unwrap();
        let restored = read_tag_edits(&dir).unwrap();
        assert!(!restored.contains_key("departuremono"));
        assert!(restored["inter"][&FontTag::Heading]);
        fs::write(dir.join(TAGS_FILE), b"broken").unwrap();
        assert!(save_tag_edit(&dir, "inter", None).is_err());
        assert_eq!(fs::read(dir.join(TAGS_FILE)).unwrap(), b"broken");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn catalog_integrity_and_recommendations() {
        for (i, pkg) in PACKAGES.iter().enumerate() {
            let mask = crate::font_library::specimens::mask(i).expect("font specimen dimensions");
            assert!(
                mask.contains(&0) && mask.iter().any(|&v| v > 0),
                "{}",
                pkg.family
            );
        }
        assert!(crate::font_library::specimens::mask(PACKAGES.len()).is_none());
        let mut ids = std::collections::HashSet::new();
        for pkg in PACKAGES {
            assert!(ids.insert(pkg.id));
            assert!(
                pkg.id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            );
            assert!(
                !crate::font_library::advice::Advice::package(pkg, &Default::default())
                    .tags
                    .is_empty(),
                "{}",
                pkg.family
            );
            assert!(
                pkg.source.url.starts_with("https://github.com/")
                    || pkg
                        .source
                        .url
                        .starts_with("https://raw.githubusercontent.com/")
            );
            assert!(pkg.source.bytes > 0 && pkg.bytes > 0);
            assert_eq!(pkg.sha256.len(), 64);
            assert_eq!(pkg.source.sha256.len(), 64);
            if pkg.member.is_none() {
                assert_eq!(pkg.source.sha256, pkg.sha256);
                assert_eq!(pkg.source.bytes, pkg.bytes);
            }
            match &pkg.license {
                License::Bundled(names) => assert!(pkg.member.is_some() && !names.is_empty()),
                License::Remote(asset) => {
                    assert!(asset.url.starts_with("https://raw.githubusercontent.com/"));
                    assert_eq!(asset.sha256.len(), 64);
                }
            }
        }
        assert!(ids.contains("inter") && ids.contains("sarasa-mono-sc"));
    }

    #[test]
    fn rejects_truncated_long_or_modified_files() {
        let bytes = b"font bytes";
        let sha = format!("{:x}", Sha256::digest(bytes));
        check(&bytes[..], 10, &sha).unwrap();
        for incorrect in [&b"font byte"[..], b"font bytes!", b"font bYtes"] {
            assert_eq!(check(incorrect, 10, &sha), Err(Failure::Integrity));
        }
    }

    #[test]
    fn deletion_owns_only_catalog_files() {
        let root = std::env::temp_dir().join(format!("plinth-font-delete-{}", std::process::id()));
        let pkg = &PACKAGES[0];
        let dir = root.join(pkg.id);
        fs::create_dir_all(&dir).unwrap();
        for name in [pkg.filename, "LICENSE-0.txt", "mine.ttf"] {
            fs::write(dir.join(name), b"mock").unwrap();
        }
        assert!(load(&root, pkg).is_err());
        remove(&root, pkg).unwrap();
        assert!(!dir.join(pkg.filename).exists() && !license_file(&dir, 0).exists());
        assert!(dir.join("mine.ttf").is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "check a local directory of verified catalog files"]
    fn validate_downloaded_catalog() {
        let root = PathBuf::from(std::env::var_os("PLINTH_FONT_FIXTURES").unwrap());
        let mut failures = Vec::new();
        for pkg in PACKAGES {
            let file = root.join(pkg.id).join(pkg.filename);
            check(File::open(&file).unwrap(), pkg.bytes, pkg.sha256).unwrap();
            let font = plinth_render::read_application_font(&file);
            if !font.as_ref().is_some_and(|f| f.matches_name(pkg.family))
                || plinth_render::FontSpec::Path(file).check().is_err()
            {
                failures.push((pkg.family, font.map(|f| f.name)));
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }

    #[test]
    #[ignore = "manual integration check against upstream releases"]
    fn download_restore_and_delete() {
        let root = std::env::temp_dir().join(format!("plinth-font-live-{}", std::process::id()));
        for id in std::env::var("PLINTH_FONT_CHECK")
            .unwrap_or_else(|_| "inter".to_owned())
            .split(',')
        {
            let pkg = PACKAGES.iter().find(|p| p.id == id).unwrap();
            let mut last = 0;
            let font = install(&root, pkg, |p| {
                assert!(p > last);
                last = p;
            })
            .unwrap_or_else(|err| panic!("{id}: {err:?}"));
            assert_eq!(last, 99);
            let loaded = load(&root, pkg).unwrap();
            assert_eq!(font.name, loaded.name);
            plinth_render::set_application_fonts(vec![loaded]);
            assert!(plinth_render::find_installed_family(&font.name).is_some());
            plinth_render::FontSpec::Name(font.name.clone())
                .check()
                .unwrap();
            plinth_render::set_application_fonts(Vec::new());
            remove(&root, pkg).unwrap();
            assert!(!root.join(pkg.id).exists());
            eprintln!("{id}: downloaded, resolved and deleted");
        }
        fs::remove_dir(root).unwrap();
    }
}

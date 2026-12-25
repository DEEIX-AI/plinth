//! 私有导入字库只持有校验过的常规字面。文件名由内容生成，永远不使用包内路径。
#![allow(
    clippy::disallowed_methods,
    reason = "local-only: user picks local files via native panel and copies into app data dir"
)]

use super::Failure;
use plinth_preview::zip::Archive;
use plinth_render::{FontFamily, read_application_font, read_application_fonts};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FILE: usize = 64 * 1024 * 1024;
const MAX_PACK: usize = 256 * 1024 * 1024;
const MAX_FACES: usize = 128;

fn extension(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    ["ttf", "otf"]
        .into_iter()
        .find(|kind| ext.eq_ignore_ascii_case(kind))
}

fn private_file(path: &Path) -> bool {
    extension(path).is_some()
        && path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        && path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE as u64)
}

pub(super) fn restore(root: &Path) -> Vec<FontFamily> {
    let dir = root.join("imports");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return vec![];
    }
    let Ok(files) = fs::read_dir(dir) else {
        return vec![];
    };
    let paths: Vec<_> = files
        .flatten()
        .map(|file| file.path())
        .filter(|p| private_file(p))
        .collect();
    read_application_fonts(&paths)
}

pub(super) fn remove(root: &Path, file: &Path) -> Result<(), Failure> {
    let dir = root.join("imports");
    if file.parent() != Some(dir.as_path())
        || !dir.symlink_metadata()?.is_dir()
        || !private_file(file)
    {
        return Err(Failure::Disk);
    }
    Ok(fs::remove_file(file)?)
}

fn unpack(source: &Path, stage: &Path) -> Result<Vec<PathBuf>, Failure> {
    let file = File::open(source)?;
    let single = extension(source);
    let limit = if single.is_some() { MAX_FILE } else { MAX_PACK };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(Failure::Unsupported);
    }
    let mut input = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut input)?;
    if input.len() > limit {
        return Err(Failure::Unsupported);
    }
    let mut paths = Vec::new();
    let mut write_face = |bytes: &[u8], kind: &str| -> Result<(), Failure> {
        // 拒绝伪装成单一字面的集合、网页字体及其他内容。
        if !bytes.starts_with(b"OTTO") && !bytes.starts_with(&[0, 1, 0, 0]) {
            return Ok(());
        }
        let path = stage.join(format!("{:x}.{kind}", Sha256::digest(bytes)));
        fs::write(&path, bytes)?;
        paths.push(path);
        Ok(())
    };
    if let Some(kind) = single {
        write_face(&input, kind)?;
    } else if source
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    {
        let zip = Archive::open(&input).map_err(|_| Failure::Archive)?;
        let mut budget = MAX_PACK;
        let mut count = 0;
        for i in 0..zip.entry_count() {
            let Some(name) = zip.entry_name(i) else {
                continue;
            };
            if name
                .split(['/', '\\'])
                .any(|s| s.starts_with('.') || s == "__MACOSX")
            {
                continue;
            }
            let Some(kind) = extension(Path::new(name)) else {
                continue;
            };
            count += 1;
            if count > MAX_FACES {
                return Err(Failure::Archive);
            }
            let data = zip
                .read_at_limit(i, MAX_FILE.min(budget))
                .and_then(Result::ok)
                .ok_or(Failure::Archive)?;
            budget -= data.len();
            write_face(&data, kind)?;
        }
    }
    Ok(paths)
}

pub(super) fn install(root: &Path, source: &Path) -> Result<Vec<FontFamily>, Failure> {
    let dir = root.join("imports");
    fs::create_dir_all(&dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(Failure::Disk);
    }
    let stage = dir.join(format!(
        ".staging-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir(&stage)?;
    let result = (|| {
        let paths = unpack(source, &stage)?;
        let faces = read_application_fonts(&paths);
        if faces.is_empty() {
            return Err(Failure::Unsupported);
        }
        let mut added = Vec::new();
        let mut written = Vec::new();
        let commit = (|| {
            for font in faces {
                if plinth_render::find_installed_family(&font.name).is_some() {
                    continue;
                }
                let path = font.source_path();
                let dest = dir.join(path.file_name().ok_or(Failure::Disk)?);
                if dest.try_exists()? {
                    continue;
                }
                plinth_backend::fs::rename_no_replace(path, &dest)?;
                written.push(dest.clone());
                added.push(read_application_font(&dest).ok_or(Failure::Unsupported)?);
            }
            Ok(added)
        })();
        if commit.is_err() {
            for file in written {
                let _ = fs::remove_file(file);
            }
        }
        commit
    })();
    let _ = fs::remove_dir_all(stage);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_zip::stored_zip;
    const INTER: &[u8] = include_bytes!("../../../plinth-render/testdata/fonts/Inter-Regular.ttf");
    #[test]
    fn imported_pack_restores_regular_family_and_leaves_original_intact() {
        let tmp = std::env::temp_dir().join(format!("plinth-font-import-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let source = tmp.join("my.zip");
        let data = stored_zip(&[
            ("my-fonts/Inter.TTF", INTER),
            ("duplicate.ttf", INTER),
            ("../outside.ttf", INTER),
            ("__MACOSX/._Inter.ttf", b"junk"),
            ("notes.md", b"ignore"),
        ]);
        fs::write(&source, &data).unwrap();
        let staged = tmp.join("unpack");
        fs::create_dir_all(&staged).unwrap();
        let files = unpack(&source, &staged).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0], files[1]);
        assert!(!tmp.join("outside.ttf").exists());
        assert!(remove(&tmp, &source).is_err());
        let already_installed = plinth_render::find_installed_family("Inter").is_some();
        let added = install(&tmp, &source).unwrap();
        assert_eq!(added.len(), usize::from(!already_installed));
        let restored = restore(&tmp);
        assert_eq!(restored, added);
        assert!(install(&tmp, &source).unwrap().is_empty());
        for family in restored {
            remove(&tmp, family.source_path()).unwrap();
        }
        assert!(restore(&tmp).is_empty());
        assert_eq!(fs::read(&source).unwrap(), data);
        let single = tmp.join("local.ttf");
        fs::write(&single, INTER).unwrap();
        assert_eq!(install(&tmp, &single).unwrap(), added);
        assert_eq!(fs::read(&single).unwrap(), INTER);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn broken_or_oversize_packs_do_not_leave_partial_imports() {
        let tmp = std::env::temp_dir().join(format!("plinth-font-invalid-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        let source = tmp.join("bad.zip");
        fs::write(&source, b"not a zip").unwrap();
        assert_eq!(install(&tmp, &source), Err(Failure::Archive));
        fs::write(&source, stored_zip(&[("bad.otf", b"OTTOabc")])).unwrap();
        assert_eq!(install(&tmp, &source), Err(Failure::Unsupported));
        fs::write(&source, stored_zip(&[("font.ttf", b"no"); MAX_FACES + 1])).unwrap();
        assert_eq!(install(&tmp, &source), Err(Failure::Archive));
        assert_eq!(fs::read_dir(tmp.join("imports")).unwrap().count(), 0);
        fs::remove_dir_all(tmp).unwrap();
    }
}

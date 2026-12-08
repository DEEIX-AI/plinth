//! 打字音效市场、本地 `<config_dir>/sounds/` 音效包管理与 `.zip` / 目录导入。

#![allow(
    clippy::disallowed_methods,
    reason = "打字音效市场与本地音效包管理只读写本机应用配置目录与用户选中的本机导入包"
)]

use std::path::{Path, PathBuf};

use plinth_preview::zip::Archive;
use serde_json::Value;

use super::validate_pack_dir;

/// 内置超轻量默认音效包标识（随主程序附带，无需联网）。
pub(crate) const BUILTIN_PACK_ID: &str = "holy-panda";
/// Mechvibes 社区音效库官网地址。
pub(crate) const MECHVIBES_HUB_URL: &str = "https://mechvibes.com/sound-packs";

const MECHVIBES_RAW_BASE: &str =
    "https://raw.githubusercontent.com/hainguyents13/mechvibes/main/soundpacks/keyboard";
const MAX_CONFIG_BYTES: u64 = 512 * 1024;
const MAX_AUDIO_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ZIP_FILE_BYTES: usize = 32 * 1024 * 1024;
const MAX_ZIP_TOTAL_BYTES: usize = 64 * 1024 * 1024;
const DOWNLOAD_TIMEOUT_SECS: u64 = 30;

/// 音效市场中的轴体分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SoundCategory {
    /// 全部。
    #[default]
    All,
    /// 已安装（含内置与本地导入）。
    Installed,
    /// 线性轴。
    Linear,
    /// 段落轴。
    Tactile,
    /// 有声段落轴（青轴等）。
    Clicky,
    /// 静电容。
    Topre,
}

impl SoundCategory {
    /// 全部筛选标签，顺序与界面一致。
    pub(crate) const ALL: [Self; 6] = [
        Self::All,
        Self::Installed,
        Self::Linear,
        Self::Tactile,
        Self::Clicky,
        Self::Topre,
    ];
}

/// 音效市场中的远端精选 Mechvibes 音效包描述。
#[derive(Debug, Clone, Copy)]
pub(crate) struct CatalogPack {
    /// 目录与包唯一标识。
    pub id: &'static str,
    /// 显示名称。
    pub title: &'static str,
    /// 远端主音频文件名。
    pub audio_file: &'static str,
    /// 音频文件约略体积（字节）。
    pub size_bytes: u64,
    /// 轴体分类。
    pub category: SoundCategory,
    /// 开源协议与署名标注。
    pub license: &'static str,
}

/// 精选 CC BY 4.0 Mechvibes 官方键盘录音目录。
pub(crate) const MARKETPLACE_PACKS: &[CatalogPack] = &[
    CatalogPack {
        id: "eg-oreo",
        title: "Everglide Oreo",
        audio_file: "oreo.ogg",
        size_bytes: 325_094,
        category: SoundCategory::Tactile,
        license: "CC BY 4.0 · Mechvibes",
    },
    CatalogPack {
        id: "eg-crystal-purple",
        title: "Everglide Crystal Purple",
        audio_file: "purple.ogg",
        size_bytes: 331_138,
        category: SoundCategory::Tactile,
        license: "CC BY 4.0 · Mechvibes",
    },
    CatalogPack {
        id: "topre-purple-hybrid-pbt",
        title: "Topre Purple Hybrid",
        audio_file: "sound.ogg",
        size_bytes: 1_600_647,
        category: SoundCategory::Topre,
        license: "CC BY 4.0 · Mechvibes",
    },
    CatalogPack {
        id: "cherrymx-blue-pbt",
        title: "Cherry MX Blue (PBT)",
        audio_file: "sound.ogg",
        size_bytes: 2_486_477,
        category: SoundCategory::Clicky,
        license: "CC BY 4.0 · Mechvibes",
    },
    CatalogPack {
        id: "cherrymx-blue-abs",
        title: "Cherry MX Blue (ABS)",
        audio_file: "sound.ogg",
        size_bytes: 2_063_096,
        category: SoundCategory::Clicky,
        license: "CC BY 4.0 · Mechvibes",
    },
    CatalogPack {
        id: "cherrymx-brown-pbt",
        title: "Cherry MX Brown (PBT)",
        audio_file: "sound.ogg",
        size_bytes: 1_941_031,
        category: SoundCategory::Tactile,
        license: "CC BY 4.0 · Mechvibes",
    },
    CatalogPack {
        id: "cherrymx-red-abs",
        title: "Cherry MX Red (ABS)",
        audio_file: "sound.ogg",
        size_bytes: 2_330_601,
        category: SoundCategory::Linear,
        license: "CC BY 4.0 · Mechvibes",
    },
    CatalogPack {
        id: "cherrymx-black-pbt",
        title: "Cherry MX Black (PBT)",
        audio_file: "sound.ogg",
        size_bytes: 1_978_897,
        category: SoundCategory::Linear,
        license: "CC BY 4.0 · Mechvibes",
    },
];

/// 本地已安装的音效包元数据。
#[derive(Debug, Clone)]
pub(crate) struct InstalledPack {
    /// 目录名（也是配置中的包标识）。
    pub id: String,
    /// 显示名称（来自 `config.json` 或回退到目录名）。
    pub name: String,
    /// 可选作者名称。
    pub author: Option<String>,
    /// 本地文件总大小（字节）。
    pub size_bytes: u64,
}

/// 返回本地音效包根目录 `<config_dir>/sounds/`。
pub(crate) fn sounds_dir() -> Option<PathBuf> {
    plinth_config::config_path()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .map(|dir| dir.join("sounds"))
}

/// 返回远端试听缓存目录 `<config_dir>/sounds/.cache/<id>`。
pub(crate) fn preview_cache_dir(id: &str) -> Option<PathBuf> {
    is_safe_pack_id(id).then(|| sounds_dir().map(|dir| dir.join(".cache").join(id)))?
}

/// 根据配置值（包标识、已安装目录名或绝对目录路径）解析实际磁盘路径；内置包返回 `None`。
pub(crate) fn resolve_pack_dir(pack_spec: Option<&str>) -> Option<PathBuf> {
    let raw = pack_spec.map(str::trim).filter(|s| !s.is_empty())?;
    if raw == BUILTIN_PACK_ID {
        return None;
    }
    if is_safe_pack_id(raw)
        && let Some(dir) = sounds_dir().map(|root| root.join(raw))
        && dir.is_dir()
    {
        return Some(dir);
    }
    let direct = PathBuf::from(raw);
    direct.is_dir().then_some(direct)
}

/// 扫描 `<config_dir>/sounds/` 中所有合法的已安装音效包（忽略 `.` 开头隐藏目录）。
pub(crate) fn scan_installed_packs() -> Vec<InstalledPack> {
    let Some(root) = sounds_dir() else {
        return Vec::new();
    };
    scan_installed_packs_in(&root)
}

fn scan_installed_packs_in(root: &Path) -> Vec<InstalledPack> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut packs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || !path.is_dir() || validate_pack_dir(&path).is_err() {
            continue;
        }
        let (title, author) = read_pack_metadata(&path);
        let size_bytes = dir_size(&path);
        packs.push(InstalledPack {
            id: name.to_string(),
            name: title.unwrap_or_else(|| name.to_string()),
            author,
            size_bytes,
        });
    }
    packs.sort_by(|a, b| a.id.cmp(&b.id));
    packs
}

fn read_pack_metadata(dir: &Path) -> (Option<String>, Option<String>) {
    let Ok(text) = std::fs::read_to_string(dir.join("config.json")) else {
        return (None, None);
    };
    let Ok(root) = serde_json::from_str::<Value>(&text) else {
        return (None, None);
    };
    let clean = |key: &str| {
        root.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    (clean("name"), clean("author"))
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0_u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            total = total.saturating_add(dir_size(&path));
        } else if let Ok(meta) = entry.metadata() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

/// 下载或命中缓存，返回可用于试听的市场音效包本地路径。
pub(crate) fn fetch_preview_pack(id: &str) -> Result<PathBuf, String> {
    let pack = find_catalog_pack(id)?;
    let root = sounds_dir().ok_or_else(|| "missing config directory".to_string())?;
    let installed = root.join(pack.id);
    if installed.is_dir() && validate_pack_dir(&installed).is_ok() {
        return Ok(installed);
    }
    let cache_dir = root.join(".cache").join(pack.id);
    if cache_dir.is_dir() && validate_pack_dir(&cache_dir).is_ok() {
        return Ok(cache_dir);
    }
    let parent = cache_dir
        .parent()
        .ok_or_else(|| "invalid cache directory".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    fetch_into_dir(pack, parent, &cache_dir)?;
    Ok(cache_dir)
}

/// 下载市场音效包并安装到 `<config_dir>/sounds/<id>/`（若已缓存试听文件则直接提升，不重复下载）。
pub(crate) fn download_marketplace_pack(id: &str) -> Result<PathBuf, String> {
    let pack = find_catalog_pack(id)?;
    let root = sounds_dir().ok_or_else(|| "missing config directory".to_string())?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let dest = root.join(pack.id);
    if dest.is_dir() && validate_pack_dir(&dest).is_ok() {
        return Ok(dest);
    }

    let cache_dir = root.join(".cache").join(pack.id);
    if cache_dir.is_dir() && validate_pack_dir(&cache_dir).is_ok() {
        let _ = std::fs::remove_dir_all(&dest);
        if std::fs::rename(&cache_dir, &dest).is_ok() {
            return Ok(dest);
        }
    }

    fetch_into_dir(pack, &root, &dest)?;
    Ok(dest)
}

fn find_catalog_pack(id: &str) -> Result<&'static CatalogPack, String> {
    MARKETPLACE_PACKS
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| format!("unknown marketplace pack: {id}"))
}

fn fetch_into_dir(pack: &CatalogPack, parent: &Path, dest: &Path) -> Result<(), String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let staging = parent.join(format!(".tmp-{}-{}-{stamp}", pack.id, std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;

    let result = (|| -> Result<(), String> {
        let config_url = format!("{MECHVIBES_RAW_BASE}/{}/config.json", pack.id);
        let audio_url = format!("{MECHVIBES_RAW_BASE}/{}/{}", pack.id, pack.audio_file);

        let config_bytes =
            crate::web::fetch(&config_url, DOWNLOAD_TIMEOUT_SECS, Some(MAX_CONFIG_BYTES))
                .map_err(|e| e.message())?;
        std::fs::write(staging.join("config.json"), &config_bytes).map_err(|e| e.to_string())?;

        let audio_bytes =
            crate::web::fetch(&audio_url, DOWNLOAD_TIMEOUT_SECS, Some(MAX_AUDIO_BYTES))
                .map_err(|e| e.message())?;
        std::fs::write(staging.join(pack.audio_file), &audio_bytes).map_err(|e| e.to_string())?;

        validate_pack_dir(&staging)?;
        let _ = std::fs::remove_dir_all(dest);
        std::fs::rename(&staging, dest).map_err(|e| e.to_string())?;
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

/// 从本地 `.zip` 压缩包或文件夹导入 Mechvibes 音效包到 `<config_dir>/sounds/`，返回安装后的包 ID。
pub(crate) fn import_sound_pack(src: &Path) -> Result<String, String> {
    let root = sounds_dir().ok_or_else(|| "missing config directory".to_string())?;
    import_sound_pack_into(src, &root)
}

fn import_sound_pack_into(src: &Path, sounds_root: &Path) -> Result<String, String> {
    std::fs::create_dir_all(sounds_root).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let staging = sounds_root.join(format!(".tmp-import-{}-{stamp}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;

    let result = (|| -> Result<String, String> {
        let fallback_name = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("custom-pack");

        if src.is_dir() {
            validate_pack_dir(src)?;
            copy_dir_all(src, &staging)?;
        } else if src.is_file() {
            let meta = std::fs::metadata(src).map_err(|e| e.to_string())?;
            if meta.len() > MAX_ZIP_TOTAL_BYTES as u64 {
                return Err("sound pack archive exceeds 64 MiB limit".to_string());
            }
            let bytes = std::fs::read(src).map_err(|e| e.to_string())?;
            extract_zip_pack(&bytes, &staging)?;
        } else {
            return Err("selected sound pack path does not exist".to_string());
        }

        validate_pack_dir(&staging)?;
        let (title, _) = read_pack_metadata(&staging);
        let base_slug = sanitize_slug(title.as_deref().unwrap_or(fallback_name));
        let final_id = unique_pack_id(sounds_root, &base_slug);
        let dest = sounds_root.join(&final_id);
        std::fs::rename(&staging, &dest).map_err(|e| e.to_string())?;
        Ok(final_id)
    })();

    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

fn extract_zip_pack(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let archive =
        Archive::open(bytes).map_err(|_| "invalid or unsupported zip archive".to_string())?;
    let mut entries = Vec::new();
    for i in 0..archive.entry_count() {
        let Some(raw_name) = archive.entry_name(i) else {
            continue;
        };
        if raw_name.ends_with('/') {
            continue;
        }
        let rel = clean_zip_rel_path(raw_name)?;
        if is_ignored_zip_path(&rel) {
            continue;
        }
        entries.push((i, rel));
    }
    if entries.is_empty() {
        return Err("zip archive contains no files".to_string());
    }

    // 若全部条目都位于同一个顶层目录下（常见如 `pack-name/config.json`），自动剥离这一层。
    let has_root_config = entries
        .iter()
        .any(|(_, rel)| rel.len() == 1 && rel[0].eq_ignore_ascii_case("config.json"));
    let strip_prefix = if !has_root_config {
        let first_top = entries.first().and_then(|(_, rel)| rel.first()).cloned();
        if let Some(top) = first_top
            && entries
                .iter()
                .all(|(_, rel)| rel.len() >= 2 && rel[0] == top)
        {
            Some(top)
        } else {
            None
        }
    } else {
        None
    };

    let mut total_written = 0_usize;
    for (idx, rel) in entries {
        let parts = if strip_prefix.is_some() {
            &rel[1..]
        } else {
            &rel[..]
        };
        if parts.is_empty() {
            continue;
        }
        let data = archive
            .read_at_limit(idx, MAX_ZIP_FILE_BYTES)
            .ok_or_else(|| "missing zip entry".to_string())?
            .map_err(|_| "failed to decompress zip entry".to_string())?;
        total_written = total_written.saturating_add(data.len());
        if total_written > MAX_ZIP_TOTAL_BYTES {
            return Err("extracted sound pack exceeds 64 MiB limit".to_string());
        }
        let mut out_path = dest.to_path_buf();
        for seg in parts {
            out_path.push(seg);
        }
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&out_path, &data).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn clean_zip_rel_path(raw: &str) -> Result<Vec<String>, String> {
    if raw.starts_with('/') || raw.contains('\\') || raw.chars().any(char::is_control) {
        return Err(format!("unsafe path in zip archive: {raw}"));
    }
    if raw.len() >= 2 && raw.as_bytes()[1] == b':' {
        return Err(format!("unsafe drive path in zip archive: {raw}"));
    }
    let mut parts = Vec::new();
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!("path traversal in zip archive: {raw}"));
        }
        parts.push(seg.to_string());
    }
    if parts.is_empty() {
        return Err("empty entry path in zip archive".to_string());
    }
    Ok(parts)
}

fn is_ignored_zip_path(parts: &[String]) -> bool {
    parts
        .first()
        .is_some_and(|p| p == "__MACOSX" || p.starts_with('.'))
        || parts.last().is_some_and(|p| p == ".DS_Store")
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    let entries = std::fs::read_dir(src).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let target = dst.join(name);
        if path.is_dir() {
            copy_dir_all(&path, &target)?;
        } else if path.is_file() {
            std::fs::copy(&path, &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// 删除 `<config_dir>/sounds/<id>/` 下已安装的本地音效包。
pub(crate) fn remove_installed_pack(id: &str) -> Result<(), String> {
    if id == BUILTIN_PACK_ID || !is_safe_pack_id(id) {
        return Err("cannot remove built-in or invalid sound pack".to_string());
    }
    let Some(root) = sounds_dir() else {
        return Err("missing config directory".to_string());
    };
    let dir = root.join(id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn is_safe_pack_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && !id.contains('/')
        && !id.contains('\\')
        && id != ".."
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn sanitize_slug(raw: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for c in raw.chars() {
        let lower = c.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            slug.push(lower);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() || slug == BUILTIN_PACK_ID || MARKETPLACE_PACKS.iter().any(|p| p.id == slug)
    {
        if slug.is_empty() {
            "custom-pack".to_string()
        } else {
            format!("{slug}-custom")
        }
    } else {
        slug
    }
}

fn unique_pack_id(root: &Path, base: &str) -> String {
    if !root.join(base).exists() {
        return base.to_string();
    }
    for n in 2..=999 {
        let candidate = format!("{base}-{n}");
        if !root.join(&candidate).exists() {
            return candidate;
        }
    }
    format!("{base}-{}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for &(name, data) in files {
            let offset = out.len() as u32;
            let name_bytes = name.as_bytes();
            out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            out.extend_from_slice(&20_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u32.to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            central.extend_from_slice(&20_u16.to_le_bytes());
            central.extend_from_slice(&20_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u32.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }

    #[test]
    fn zip_importer_strips_wrapper_dir_and_blocks_traversal() {
        let base = std::env::temp_dir().join(format!("plinth-sound-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let sounds_root = base.join("sounds");
        std::fs::create_dir_all(&sounds_root).unwrap();

        let good_zip = base.join("my-pack.zip");
        let manifest = br#"{"name":"Custom Blue","config_version":"2","definition_method":"single","audio_file":"sound.ogg","definitions":{"KeyA":{"timing":[[0,80]]}}}"#;
        let bytes = stored_zip(&[
            ("nested/config.json", manifest),
            ("nested/sound.ogg", b"ogg-stub"),
        ]);
        std::fs::write(&good_zip, bytes).unwrap();

        let id =
            import_sound_pack_into(&good_zip, &sounds_root).expect("zip import should succeed");
        assert_eq!(id, "custom-blue");
        let scanned = scan_installed_packs_in(&sounds_root);
        assert_eq!(scanned.len(), 1);
        assert_eq!(scanned[0].id, "custom-blue");
        assert_eq!(scanned[0].name, "Custom Blue");

        let evil_zip = base.join("evil.zip");
        let evil_bytes = stored_zip(&[
            ("../escape.txt", b"bad"),
            ("config.json", manifest),
            ("sound.ogg", b"ogg-stub"),
        ]);
        std::fs::write(&evil_zip, evil_bytes).unwrap();
        assert!(import_sound_pack_into(&evil_zip, &sounds_root).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn marketplace_catalog_ids_are_safe_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for pack in MARKETPLACE_PACKS {
            assert!(is_safe_pack_id(pack.id));
            assert_ne!(pack.id, BUILTIN_PACK_ID);
            assert!(seen.insert(pack.id));
        }
    }
}

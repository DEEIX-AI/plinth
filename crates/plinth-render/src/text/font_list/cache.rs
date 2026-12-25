//! 已安装字体目录的落盘二进制缓存。
//!
//! 只依据候选字体文件的路径、大小与修改时间计算 128 位指纹，冷启动命中时跳过逐文件打开解析。
//! 任何 I/O 错误、版本不符或损坏数据都安静回退为 `None`，由调用方重新扫描。

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::{Coverage, FontFamily};
use crate::text::font_path::FontFile;

const MAGIC: &[u8; 4] = b"PLFC";
const VERSION: u32 = 1;
const MAX_CACHE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_FAMILIES: usize = 65_536;
const MAX_ALIASES: usize = 1_024;
const MAX_COVERAGE_RUNS: usize = 262_144;
const MAX_STRING_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Fingerprint {
    hash_a: u64,
    hash_b: u64,
    file_count: u32,
}

fn fnv1a_update(hash: &mut u64, bytes: &[u8]) {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    for &byte in bytes {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(PRIME);
    }
}

fn mix64_update(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash = hash.wrapping_add(u64::from(byte));
        *hash = hash.rotate_left(13).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

/// 仅通过 `metadata` 读取路径、长度与修改时间生成指纹，不读取字体文件内容。
#[cfg(any(not(target_os = "macos"), test))]
pub(super) fn fingerprint(paths: &[PathBuf]) -> Fingerprint {
    fingerprint_with_extra(paths, &[])
}

/// 生成包含磁盘字体文件元数据与额外系统字体名列表（如 macOS CoreText 字族名）的指纹。
pub(super) fn fingerprint_with_extra(paths: &[PathBuf], extra: &[String]) -> Fingerprint {
    let mut hash_a: u64 = 0xcbf2_9ce4_8422_2325;
    let mut hash_b: u64 = 0x8422_2325_cbf2_9ce4;
    let mut sorted: Vec<(&PathBuf, String)> = paths
        .iter()
        .map(|p| (p, p.to_string_lossy().into_owned()))
        .collect();
    sorted.sort_unstable_by(|a, b| a.1.cmp(&b.1));
    let mut file_count = 0u32;
    for (path, label) in sorted {
        file_count = file_count.saturating_add(1);
        fnv1a_update(&mut hash_a, label.as_bytes());
        fnv1a_update(&mut hash_a, &[0]);
        mix64_update(&mut hash_b, label.as_bytes());
        mix64_update(&mut hash_b, &[0xff]);
        let (len, secs, nanos) = std::fs::metadata(path).map_or((0u64, 0u64, 0u32), |meta| {
            let (secs, nanos) = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or((0, 0), |d| (d.as_secs(), d.subsec_nanos()));
            (meta.len(), secs, nanos)
        });
        for chunk in [
            len.to_le_bytes().as_slice(),
            &secs.to_le_bytes(),
            &nanos.to_le_bytes(),
        ] {
            fnv1a_update(&mut hash_a, chunk);
            mix64_update(&mut hash_b, chunk);
        }
    }
    if !extra.is_empty() {
        let mut names: Vec<&str> = extra.iter().map(String::as_str).collect();
        names.sort_unstable();
        fnv1a_update(&mut hash_a, &[1]);
        mix64_update(&mut hash_b, &[0xfe]);
        for name in names {
            fnv1a_update(&mut hash_a, name.as_bytes());
            fnv1a_update(&mut hash_a, &[0]);
            mix64_update(&mut hash_b, name.as_bytes());
            mix64_update(&mut hash_b, &[0xfd]);
        }
    }
    Fingerprint {
        hash_a,
        hash_b,
        file_count,
    }
}

pub(super) fn default_cache_path() -> Option<PathBuf> {
    if cfg!(target_os = "windows") {
        let local = std::env::var_os("LOCALAPPDATA")?;
        return Some(
            PathBuf::from(local)
                .join("plinth")
                .join("font-catalog-v1.bin"),
        );
    }
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME")?;
        return Some(
            PathBuf::from(home)
                .join("Library/Caches/plinth")
                .join("font-catalog-v1.bin"),
        );
    }
    if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        return Some(
            PathBuf::from(xdg)
                .join("plinth")
                .join("font-catalog-v1.bin"),
        );
    }
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join(".cache/plinth")
            .join("font-catalog-v1.bin"),
    )
}

pub(super) fn load(path: &Path, expected: Fingerprint) -> Option<Vec<FontFamily>> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_CACHE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    decode(&bytes, expected)
}

pub(super) fn save(path: &Path, fp: Fingerprint, families: &[FontFamily]) {
    let Some(parent) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    static NEXT_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let data = encode(fp, families);
    let temp = path.with_extension(format!(
        "bin.tmp.{}.{}",
        std::process::id(),
        NEXT_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if std::fs::write(&temp, data).is_err() {
        let _ = std::fs::remove_file(&temp);
        return;
    }
    if std::fs::rename(&temp, path).is_err() {
        let _ = std::fs::remove_file(&temp);
    }
}

fn encode(fp: Fingerprint, families: &[FontFamily]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(families.len() * 128 + 32);
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&VERSION.to_le_bytes());
    buf.extend_from_slice(&fp.hash_a.to_le_bytes());
    buf.extend_from_slice(&fp.hash_b.to_le_bytes());
    buf.extend_from_slice(&fp.file_count.to_le_bytes());
    buf.extend_from_slice(&(families.len() as u32).to_le_bytes());
    for f in families {
        write_str(&mut buf, &f.name);
        write_opt_str(&mut buf, f.localized_name.as_deref());
        buf.extend_from_slice(&(f.aliases.len() as u32).to_le_bytes());
        for alias in &f.aliases {
            write_str(&mut buf, alias);
        }
        let mut flags = 0u8;
        if f.monospace {
            flags |= 1 << 0;
        }
        if f.pixel_grid {
            flags |= 1 << 1;
        }
        if f.serif {
            flags |= 1 << 2;
        }
        if f.system {
            flags |= 1 << 3;
        }
        if f.latin {
            flags |= 1 << 4;
        }
        if f.cjk {
            flags |= 1 << 5;
        }
        buf.push(flags);
        buf.extend_from_slice(&(f.coverage.0.len() as u32).to_le_bytes());
        for &(start, end) in f.coverage.0.iter() {
            buf.extend_from_slice(&start.to_le_bytes());
            buf.extend_from_slice(&end.to_le_bytes());
        }
        write_str(&mut buf, &f.file.path.to_string_lossy());
        write_opt_str(&mut buf, f.file.postscript.as_deref());
        match f.file.index {
            Some(idx) => {
                buf.push(1);
                buf.extend_from_slice(&idx.to_le_bytes());
            }
            None => buf.push(0),
        }
    }
    buf
}

fn decode(bytes: &[u8], expected: Fingerprint) -> Option<Vec<FontFamily>> {
    let mut r = Reader { bytes, pos: 0 };
    if r.take(4)? != MAGIC {
        return None;
    }
    if r.u32()? != VERSION {
        return None;
    }
    let hash_a = r.u64()?;
    let hash_b = r.u64()?;
    let file_count = r.u32()?;
    if hash_a != expected.hash_a || hash_b != expected.hash_b || file_count != expected.file_count {
        return None;
    }
    let count = r.u32()? as usize;
    if count > MAX_FAMILIES {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let name = r.string()?;
        let localized_name = r.opt_string()?;
        let alias_count = r.u32()? as usize;
        if alias_count > MAX_ALIASES {
            return None;
        }
        let mut aliases = Vec::with_capacity(alias_count);
        for _ in 0..alias_count {
            aliases.push(r.string()?);
        }
        let flags = r.u8()?;
        let run_count = r.u32()? as usize;
        if run_count > MAX_COVERAGE_RUNS {
            return None;
        }
        let mut runs = Vec::with_capacity(run_count);
        for _ in 0..run_count {
            runs.push((r.u32()?, r.u32()?));
        }
        let path = PathBuf::from(r.string()?);
        let postscript = r.opt_string()?;
        let index = match r.u8()? {
            0 => None,
            1 => Some(r.u32()?),
            _ => return None,
        };
        out.push(FontFamily {
            name,
            localized_name,
            aliases,
            monospace: flags & (1 << 0) != 0,
            pixel_grid: flags & (1 << 1) != 0,
            serif: flags & (1 << 2) != 0,
            system: flags & (1 << 3) != 0,
            latin: flags & (1 << 4) != 0,
            cjk: flags & (1 << 5) != 0,
            coverage: Coverage(runs.into()),
            file: FontFile {
                path,
                postscript,
                index,
            },
        });
    }
    (r.pos == bytes.len()).then_some(out)
}

fn write_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(bytes);
}

fn write_opt_str(buf: &mut Vec<u8>, s: Option<&str>) {
    match s {
        Some(value) => {
            buf.push(1);
            write_str(buf, value);
        }
        None => buf.push(0),
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let slice = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u32(&mut self) -> Option<u32> {
        let bytes: [u8; 4] = self.take(4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes))
    }

    fn u64(&mut self) -> Option<u64> {
        let bytes: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(u64::from_le_bytes(bytes))
    }

    fn string(&mut self) -> Option<String> {
        let len = self.u32()? as usize;
        if len > MAX_STRING_BYTES {
            return None;
        }
        let bytes = self.take(len)?;
        std::str::from_utf8(bytes).ok().map(str::to_owned)
    }

    fn opt_string(&mut self) -> Option<Option<String>> {
        match self.u8()? {
            0 => Some(None),
            1 => self.string().map(Some),
            _ => None,
        }
    }
}

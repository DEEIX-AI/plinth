//! 内容寻址工作区同步引擎：
//! - 隔离 `.plinth/` 中除配置与忽略规则外的文件、`.git`、`.DS_Store` 与云盘占位符；
//! - 检测跨平台仅大小写不同的路径冲突；
//! - 客户端端到端加密对象与目录清单后经 [`RemoteStore`] 原子交换；
//! - 基于最近本机基线对双端并发改动执行三方自动合并，交叉冲突另存冲突副本。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use plinth_core::diff::{Merge3Result, merge3};
use unicode_normalization::UnicodeNormalization;

use crate::config::SyncConflictPolicy;
use crate::files::write_atomic_bytes;
use crate::json::Json;

use super::e2ee::{decrypt_blob, encrypt_blob, hex_encode, hmac_sha256, sha256_hex};

/// 远端清单中单文件的元数据快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    /// 对象寻址哈希（加密模式下为 keyed HMAC-SHA256，防止泄露明文哈希）。
    pub blob_hash: String,
    /// 明文大小（字节）。
    pub size: u64,
    /// 最近修改时间（Unix 秒）。
    pub modified_unix: u64,
}

/// 工作区同步清单（所有相对路径使用 NFC 归一化 POSIX 格式）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceManifest {
    /// 清单格式版本号。
    pub version: u32,
    /// 相对路径 -> 文件条目。
    pub files: BTreeMap<String, ManifestEntry>,
}

impl Default for WorkspaceManifest {
    fn default() -> Self {
        Self {
            version: 1,
            files: BTreeMap::new(),
        }
    }
}

impl WorkspaceManifest {
    fn to_json_bytes(&self) -> Vec<u8> {
        let entries = self.files.iter().map(|(rel, e)| {
            (
                rel.clone(),
                Json::object([
                    ("blobHash", Json::String(e.blob_hash.clone())),
                    ("size", Json::Number(e.size as f64)),
                    ("modifiedUnix", Json::Number(e.modified_unix as f64)),
                ]),
            )
        });
        let root = Json::object([
            ("version", Json::Number(f64::from(self.version))),
            ("files", Json::Object(entries.collect())),
        ]);
        root.write(0).into_bytes()
    }

    pub(super) fn from_json_bytes(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes)
            .map_err(|e| format!("Invalid UTF-8 in remote manifest: {e}"))?;
        let root = Json::parse(text).ok_or_else(|| "Invalid JSON in manifest".to_owned())?;
        let obj = root
            .as_object()
            .ok_or_else(|| "Manifest root is not an object".to_owned())?;
        let version = obj
            .get("version")
            .and_then(Json::as_number)
            .map_or(1, |v| v as u32);
        let mut files = BTreeMap::new();
        if let Some(map) = obj.get("files").and_then(Json::as_object) {
            for (rel, item) in map {
                if !is_safe_sync_rel(rel) {
                    return Err(format!("Unsafe sync manifest path: {rel:?}"));
                }
                let Some(item) = item.as_object() else {
                    continue;
                };
                let Some(blob_hash) = item.get("blobHash").and_then(Json::as_str) else {
                    continue;
                };
                if !is_valid_blob_hash(blob_hash) {
                    return Err(format!("Invalid sync blob hash for {rel:?}"));
                }
                let size = item.get("size").and_then(Json::as_number).unwrap_or(0.0) as u64;
                let modified_unix = item
                    .get("modifiedUnix")
                    .and_then(Json::as_number)
                    .unwrap_or(0.0) as u64;
                files.insert(
                    rel.clone(),
                    ManifestEntry {
                        blob_hash: blob_hash.to_owned(),
                        size,
                        modified_unix,
                    },
                );
            }
        }
        Ok(Self { version, files })
    }
}

/// 同步完成后返回的统计摘要。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SyncSummary {
    /// 上传至远端的新增或变更文件数。
    pub uploaded: usize,
    /// 从远端拉取到本地的文件数。
    pub downloaded: usize,
    /// 双端并发修改经三方无损自动合并的文件数。
    pub merged: usize,
    /// 本地随远端删除的文件数。
    pub deleted_local: usize,
    /// 远端随本地删除移除的条目数。
    pub deleted_remote: usize,
    /// 因交叉修改或策略设定而生成 `.sync-conflict-*` 副本的文件数。
    pub conflicts: usize,
    /// 扫描时跳过的云盘仅在线占位文件数。
    pub skipped_placeholders: usize,
    /// 发现的跨平台仅大小写不同的重名路径数量。
    pub case_collisions: Vec<String>,
}

/// 远端对象读取结果（字节内容与可选 `ETag`）。
pub type RemoteObject = (Vec<u8>, Option<String>);

/// 统一远端对象存储契约（S3、WebDAV、无 `.git` GitHub、本地/内存测试存储共用）。
pub trait RemoteStore {
    /// 读取键 `key` 对应的字节与可选 `ETag`；不存在时返回 `Ok(None)`。
    ///
    /// # Errors
    /// 网络、权限或存储 I/O 错误时返回原因。
    fn get_object(&self, key: &str) -> Result<Option<RemoteObject>, String>;

    /// 写入键 `key`；当 `if_match` 为 `Some(etag)` 且远端版本已变化时应拒绝并发覆盖。
    ///
    /// # Errors
    /// 条件写冲突或传输失败时返回原因。
    fn put_object(
        &self,
        key: &str,
        data: &[u8],
        if_match: Option<&str>,
    ) -> Result<Option<String>, String>;

    /// 删除键 `key`（不存在时视为幂等成功）。
    ///
    /// # Errors
    /// 存储删除失败时返回原因。
    fn delete_object(&self, key: &str) -> Result<(), String>;
}

/// 进程内线程安全测试远端存储。
#[derive(Debug, Default)]
pub struct MemoryStore {
    objects: Mutex<BTreeMap<String, (Vec<u8>, String)>>,
}

impl RemoteStore for MemoryStore {
    fn get_object(&self, key: &str) -> Result<Option<(Vec<u8>, Option<String>)>, String> {
        let guard = self.objects.lock().unwrap_or_else(|e| e.into_inner());
        Ok(guard
            .get(key)
            .map(|(data, etag)| (data.clone(), Some(etag.clone()))))
    }

    fn put_object(
        &self,
        key: &str,
        data: &[u8],
        if_match: Option<&str>,
    ) -> Result<Option<String>, String> {
        let mut guard = self.objects.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(expected) = if_match {
            match guard.get(key) {
                Some((_, current)) if current == expected => {}
                Some(_) => {
                    return Err(format!("ETag mismatch writing {key}"));
                }
                None => return Err(format!("Missing target for conditional write {key}")),
            }
        }
        let etag = sha256_hex(data);
        guard.insert(key.to_owned(), (data.to_vec(), etag.clone()));
        Ok(Some(etag))
    }

    fn delete_object(&self, key: &str) -> Result<(), String> {
        let mut guard = self.objects.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(key);
        Ok(())
    }
}

/// 基于本地目录的远端存储后端，供离线双端测试验证零明文与并发冲突处理。
#[derive(Debug, Clone)]
pub struct LocalDirStore {
    root: PathBuf,
}

impl LocalDirStore {
    /// 在 `root` 上创建本地对象存储适配器。
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn safe_path(&self, key: &str) -> Result<PathBuf, String> {
        if key.contains("..") || key.starts_with('/') || key.contains('\\') {
            return Err(format!("Unsafe remote key: {key}"));
        }
        Ok(self.root.join(key))
    }
}

impl RemoteStore for LocalDirStore {
    fn get_object(&self, key: &str) -> Result<Option<(Vec<u8>, Option<String>)>, String> {
        let path = self.safe_path(key)?;
        match plinth_backend::fs::read(&path) {
            Ok(bytes) => {
                let etag = sha256_hex(&bytes);
                Ok(Some((bytes, Some(etag))))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("Failed to read object {key}: {e}")),
        }
    }

    fn put_object(
        &self,
        key: &str,
        data: &[u8],
        if_match: Option<&str>,
    ) -> Result<Option<String>, String> {
        let path = self.safe_path(key)?;
        if let Some(expected) = if_match {
            let current = plinth_backend::fs::read(&path)
                .map_err(|e| format!("Failed reading {key} for if-match: {e}"))?;
            if sha256_hex(&current) != expected {
                return Err(format!("Remote manifest changed concurrently on {key}"));
            }
        }
        write_atomic_bytes(&path, data).map_err(|e| format!("Failed writing object {key}: {e}"))?;
        Ok(Some(sha256_hex(data)))
    }

    fn delete_object(&self, key: &str) -> Result<(), String> {
        let path = self.safe_path(key)?;
        match plinth_backend::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Failed deleting object {key}: {e}")),
        }
    }
}

/// 对工作区 `root` 与 `remote` 执行一轮完整的内容寻址（可选 E2EE）三方同步。
///
/// 本机基线清单存放在工作区之外的 `state_dir/sync-state/`，绝不污染同步目录自身。
///
/// # Errors
/// 扫描工作区失败、密文认证失败、远端传输失败或条件写冲突时返回错误信息。
pub fn sync_workspace(
    root: &Path,
    state_dir: &Path,
    remote: &dyn RemoteStore,
    key: Option<&[u8; 32]>,
    conflict_policy: SyncConflictPolicy,
) -> Result<SyncSummary, String> {
    let mut summary = SyncSummary::default();
    let scanned = scan_local_workspace(root, key, &mut summary)?;

    let baseline_path = state_dir.join("sync-state").join(format!(
        "{}.json",
        sha256_hex(root.to_string_lossy().as_bytes())
    ));
    let baseline = load_baseline(&baseline_path);

    let manifest_key = if key.is_some() {
        "manifest.enc"
    } else {
        "manifest.json"
    };
    let (remote_manifest, remote_etag) = match remote.get_object(manifest_key)? {
        Some((bytes, etag)) => {
            let plain = match key {
                Some(k) => decrypt_blob(k, &bytes)?,
                None => bytes,
            };
            (WorkspaceManifest::from_json_bytes(&plain)?, etag)
        }
        None => (WorkspaceManifest::default(), None),
    };

    let mut all_paths: BTreeSet<String> = BTreeSet::new();
    all_paths.extend(scanned.files.keys().cloned());
    all_paths.extend(remote_manifest.files.keys().cloned());
    all_paths.extend(baseline.files.keys().cloned());

    let mut next_manifest = WorkspaceManifest::default();
    let mut uploaded_blobs = HashSet::new();

    for rel in all_paths {
        // Keep old remote records intact without downloading, deleting or re-uploading them.
        if private_metadata(&rel, false) {
            if let Some(entry) = remote_manifest.files.get(&rel) {
                next_manifest.files.insert(rel, entry.clone());
            }
            continue;
        }
        let local_item = scanned.files.get(&rel);
        let remote_entry = remote_manifest.files.get(&rel);
        let base_entry = baseline.files.get(&rel);

        let local_hash = local_item.map(|i| i.entry.blob_hash.as_str());
        let remote_hash = remote_entry.map(|e| e.blob_hash.as_str());
        let base_hash = base_entry.map(|e| e.blob_hash.as_str());

        if local_hash == remote_hash {
            if let Some(entry) = local_item.map(|i| &i.entry) {
                next_manifest.files.insert(rel, entry.clone());
            }
            continue;
        }

        let local_changed = local_hash != base_hash;
        let remote_changed = remote_hash != base_hash;

        if local_changed && !remote_changed {
            // 仅本地新增或修改（包括删除）。
            if let Some(local) = local_item {
                upload_blob_if_needed(remote, key, local, &mut uploaded_blobs)?;
                next_manifest.files.insert(rel, local.entry.clone());
                summary.uploaded += 1;
            } else {
                summary.deleted_remote += 1;
            }
        } else if !local_changed && remote_changed {
            // 仅远端新增或修改（包括删除）。
            if let Some(rem) = remote_entry {
                let bytes = fetch_remote_blob(remote, key, &rem.blob_hash)?;
                write_local_synced_file(root, &rel, &bytes)?;
                next_manifest.files.insert(rel, rem.clone());
                summary.downloaded += 1;
            } else if let Some(local) = local_item {
                let _ = plinth_backend::fs::remove_file(&local.abs_path);
                summary.deleted_local += 1;
            }
        } else {
            // 双端均发生变化：根据本地/远端内容决定是否可三方自动合并或生成冲突副本。
            match (local_item, remote_entry) {
                (Some(local), Some(rem)) => {
                    let remote_bytes = fetch_remote_blob(remote, key, &rem.blob_hash)?;
                    if conflict_policy == SyncConflictPolicy::AutoMerge
                        && let Some(base_b) = base_hash
                        && let Ok(base_bytes) = fetch_remote_blob(remote, key, base_b)
                        && let (Ok(base_str), Ok(ours_str), Ok(theirs_str)) = (
                            std::str::from_utf8(&base_bytes),
                            std::str::from_utf8(&local.bytes),
                            std::str::from_utf8(&remote_bytes),
                        )
                        && let Merge3Result::Clean(merged) = merge3(base_str, ours_str, theirs_str)
                    {
                        let merged_bytes = merged.into_bytes();
                        write_local_synced_file(root, &rel, &merged_bytes)?;
                        let entry = build_local_entry(key, &merged_bytes, rem.modified_unix);
                        let merged_file = LocalScanned {
                            abs_path: root.join(&rel),
                            entry: entry.clone(),
                            bytes: merged_bytes,
                        };
                        upload_blob_if_needed(remote, key, &merged_file, &mut uploaded_blobs)?;
                        next_manifest.files.insert(rel, entry);
                        summary.merged += 1;
                        continue;
                    }
                    // 存在不可无损合并的交叉冲突：本地另存冲突副本，工作路径写回远端最新版本以免丢任何一方。
                    if let Some((dir, file)) = rel.rsplit_once('/')
                        && dir
                            .rsplit('/')
                            .next()
                            .is_some_and(|name| name.eq_ignore_ascii_case(".plinth"))
                    {
                        // 共享配置的冲突副本留在本机同一工作区的同步状态旁。
                        write_sync_conflict_copy(
                            &baseline_path
                                .with_extension("conflicts")
                                .join(Path::new(dir).parent().unwrap_or(Path::new(""))),
                            file,
                            &local.bytes,
                        )?;
                    } else {
                        write_sync_conflict_copy(root, &rel, &local.bytes)?;
                    }
                    write_local_synced_file(root, &rel, &remote_bytes)?;
                    next_manifest.files.insert(rel, rem.clone());
                    summary.conflicts += 1;
                }
                (Some(local), None) => {
                    // 远端删除但本地有未同步新改动：保留并重传本地版本，不静默删文件。
                    upload_blob_if_needed(remote, key, local, &mut uploaded_blobs)?;
                    next_manifest.files.insert(rel, local.entry.clone());
                    summary.uploaded += 1;
                }
                (None, Some(rem)) => {
                    // 本地已删但远端有新改动：拉回远端新版本以免丢改动。
                    let remote_bytes = fetch_remote_blob(remote, key, &rem.blob_hash)?;
                    write_local_synced_file(root, &rel, &remote_bytes)?;
                    next_manifest.files.insert(rel, rem.clone());
                    summary.downloaded += 1;
                }
                (None, None) => {}
            }
        }
    }

    let manifest_changed = next_manifest != remote_manifest || remote_etag.is_none();
    if manifest_changed {
        let plain = next_manifest.to_json_bytes();
        let payload = match key {
            Some(k) => encrypt_blob(k, &plain)?,
            None => plain,
        };
        remote.put_object(manifest_key, &payload, remote_etag.as_deref())?;
    }

    write_atomic_bytes(&baseline_path, &next_manifest.to_json_bytes())
        .map_err(|e| format!("Failed saving local sync baseline: {e}"))?;

    Ok(summary)
}

struct LocalScanned {
    abs_path: PathBuf,
    entry: ManifestEntry,
    bytes: Vec<u8>,
}

struct ScannedWorkspace {
    files: BTreeMap<String, LocalScanned>,
}

fn scan_local_workspace(
    root: &Path,
    key: Option<&[u8; 32]>,
    summary: &mut SyncSummary,
) -> Result<ScannedWorkspace, String> {
    let mut files = BTreeMap::new();
    let mut lower_seen: HashMap<String, String> = HashMap::new();
    walk_sync_dir(root, "", key, &mut files, &mut lower_seen, summary)?;
    Ok(ScannedWorkspace { files })
}

fn walk_sync_dir(
    dir: &Path,
    prefix: &str,
    key: Option<&[u8; 32]>,
    out: &mut BTreeMap<String, LocalScanned>,
    lower_seen: &mut HashMap<String, String>,
    summary: &mut SyncSummary,
) -> Result<(), String> {
    let rd = plinth_backend::fs::read_dir(dir)
        .map_err(|e| format!("Failed reading {}: {e}", dir.display()))?;
    for entry in rd {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        let Ok(meta) = plinth_backend::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        let raw_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let name_nfc: String = raw_name.nfc().collect();
        let rel = if prefix.is_empty() {
            name_nfc
        } else {
            format!("{prefix}/{name_nfc}")
        };
        if should_ignore_entry(raw_name) || private_metadata(&rel, meta.is_dir()) {
            continue;
        }
        if meta.cloud_placeholder {
            summary.skipped_placeholders += 1;
            continue;
        }
        if meta.is_dir() {
            walk_sync_dir(&path, &rel, key, out, lower_seen, summary)?;
        } else if meta.is_file() {
            let lower = rel.to_ascii_lowercase();
            if let Some(first) = lower_seen.get(&lower)
                && first != &rel
            {
                summary.case_collisions.push(format!("{first} <-> {rel}"));
                continue;
            }
            lower_seen.insert(lower, rel.clone());
            let bytes = plinth_backend::fs::read(&path)
                .map_err(|e| format!("Failed reading {}: {e}", path.display()))?;
            let modified_unix = meta.modified.map_or(0, |s| s.secs.max(0) as u64);
            let entry = build_local_entry(key, &bytes, modified_unix);
            out.insert(
                rel,
                LocalScanned {
                    abs_path: path,
                    entry,
                    bytes,
                },
            );
        }
    }
    Ok(())
}

fn should_ignore_entry(name: &str) -> bool {
    matches!(name, ".git" | ".DS_Store" | "Thumbs.db")
        || name.ends_with(".tmp")
        || name.ends_with('~')
        || name.contains(".sync-conflict-")
}

// 目录扫描和远端清单共用边界。只允许进入元数据目录本身和传输两个直接子文件。
fn private_metadata(rel: &str, directory: bool) -> bool {
    let mut parts = rel.split('/');
    if !parts.any(|part| part.eq_ignore_ascii_case(".plinth")) {
        return false;
    }
    match parts.next() {
        None => !directory,
        Some("config.json" | ".gitignore") => directory || parts.next().is_some(),
        Some(_) => true,
    }
}

fn build_local_entry(key: Option<&[u8; 32]>, bytes: &[u8], modified_unix: u64) -> ManifestEntry {
    let blob_hash = match key {
        Some(k) => hex_encode(&hmac_sha256(k, bytes)),
        None => sha256_hex(bytes),
    };
    ManifestEntry {
        blob_hash,
        size: bytes.len() as u64,
        modified_unix,
    }
}

/// 校验远端同步清单中的相对路径，阻止绝对路径、反斜杠、驱动器前缀、`..` 越界以及 `.git`/`.plinth/cache`/`.plinth/locks`。
fn is_safe_sync_rel(rel: &str) -> bool {
    if rel.is_empty() || rel.starts_with('/') || rel.ends_with('/') || rel.contains(['\\', '\0']) {
        return false;
    }
    let mut parts = rel.split('/');
    let Some(first) = parts.next() else {
        return false;
    };
    let valid_part = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && !part.contains(':')
            && !part.eq_ignore_ascii_case(".git")
    };
    if !valid_part(first) {
        return false;
    }
    let second = parts.next();
    if let Some(second) = second {
        if !valid_part(second) {
            return false;
        }
        if first.eq_ignore_ascii_case(".plinth")
            && (second.eq_ignore_ascii_case("cache") || second.eq_ignore_ascii_case("locks"))
        {
            return false;
        }
    }
    parts.all(valid_part)
}

/// 校验内容寻址对象哈希是否为标准 64 位十六进制 SHA-256 / HMAC-SHA256 摘要。
fn is_valid_blob_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

fn object_key(blob_hash: &str, encrypted: bool) -> Result<String, String> {
    if !is_valid_blob_hash(blob_hash) {
        return Err("Invalid remote blob hash.".to_owned());
    }
    Ok(if encrypted {
        format!("objects/{blob_hash}.enc")
    } else {
        format!("objects/{blob_hash}.bin")
    })
}

fn upload_blob_if_needed(
    remote: &dyn RemoteStore,
    key: Option<&[u8; 32]>,
    local: &LocalScanned,
    uploaded: &mut HashSet<String>,
) -> Result<(), String> {
    if !uploaded.insert(local.entry.blob_hash.clone()) {
        return Ok(());
    }
    let obj_key = object_key(&local.entry.blob_hash, key.is_some())?;
    if remote.get_object(&obj_key)?.is_some() {
        return Ok(());
    }
    let payload = match key {
        Some(k) => encrypt_blob(k, &local.bytes)?,
        None => local.bytes.clone(),
    };
    remote.put_object(&obj_key, &payload, None)?;
    Ok(())
}

fn fetch_remote_blob(
    remote: &dyn RemoteStore,
    key: Option<&[u8; 32]>,
    blob_hash: &str,
) -> Result<Vec<u8>, String> {
    let obj_key = object_key(blob_hash, key.is_some())?;
    let (bytes, _) = remote
        .get_object(&obj_key)?
        .ok_or_else(|| format!("Missing remote object {obj_key}"))?;
    match key {
        Some(k) => decrypt_blob(k, &bytes),
        None => Ok(bytes),
    }
}

fn write_local_synced_file(root: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
    if !is_safe_sync_rel(rel) {
        return Err(format!("Refusing unsafe sync path: {rel:?}"));
    }
    let mut target = root.to_owned();
    for component in rel.split('/') {
        target.push(component);
        if plinth_backend::fs::is_symlink(&target) {
            return Err(format!("Refusing symlink in sync path: {rel:?}"));
        }
    }
    write_atomic_bytes(&target, bytes)
        .map_err(|e| format!("Failed writing {}: {e}", target.display()))
}

fn write_sync_conflict_copy(root: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
    if !is_safe_sync_rel(rel) {
        return Err(format!("Refusing unsafe sync conflict path: {rel:?}"));
    }
    #[cfg(not(target_arch = "wasm32"))]
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    #[cfg(target_arch = "wasm32")]
    let secs = {
        use std::sync::atomic::{AtomicU64, Ordering};
        static CONFLICT_SEQ: AtomicU64 = AtomicU64::new(1);
        CONFLICT_SEQ.fetch_add(1, Ordering::Relaxed)
    };
    let (dir, file) = match rel.rsplit_once('/') {
        Some((d, f)) => (Some(d), f),
        None => (None, rel),
    };
    let (stem, ext) = match file.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, Some(e)),
        _ => (file, None),
    };
    let mut candidate = String::new();
    for suffix in 0..1000 {
        let name = match (ext, suffix) {
            (Some(ext), 0) => format!("{stem}.sync-conflict-{secs}.{ext}"),
            (Some(ext), n) => format!("{stem}.sync-conflict-{secs}-{n}.{ext}"),
            (None, 0) => format!("{stem}.sync-conflict-{secs}"),
            (None, n) => format!("{stem}.sync-conflict-{secs}-{n}"),
        };
        candidate = match dir {
            Some(d) => format!("{d}/{name}"),
            None => name,
        };
        if !plinth_backend::fs::exists(root.join(&candidate)) {
            break;
        }
    }
    write_local_synced_file(root, &candidate, bytes)
}

fn load_baseline(path: &Path) -> WorkspaceManifest {
    let Ok(bytes) = plinth_backend::fs::read(path) else {
        return WorkspaceManifest::default();
    };
    WorkspaceManifest::from_json_bytes(&bytes).unwrap_or_default()
}

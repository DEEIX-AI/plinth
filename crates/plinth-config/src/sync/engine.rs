//! 内容寻址工作区同步引擎：
//! - 隔离 `.plinth/` 中除配置与忽略规则外的文件、`.git`、`.DS_Store` 与云盘占位符；
//! - 检测跨平台仅大小写不同的路径冲突；
//! - 客户端端到端加密对象与目录清单后经 [`RemoteStore`] 原子交换；
//! - 基于最近本机基线对双端并发改动执行三方自动合并，交叉冲突另存冲突副本。

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use plinth_backend::{WorkspaceMetadata, fs};
use plinth_core::diff::{Merge3Result, merge3};
use sha2::{Digest, Sha256};
use std::io;
use unicode_normalization::UnicodeNormalization;

use crate::WorkspaceLayout;
use crate::config::SyncConflictPolicy;
use crate::files::{ensure_private_dir, write_atomic_bytes_if};
mod apply;
mod publication;
mod transfers;
use crate::json::Json;
#[cfg(windows)]
use crate::recovery::windows_instance;
use crate::recovery::{LocalVersion, RecoveryCopy, local_digest};
use apply::{Action, PrepareError, Target};
use publication::Publication;
use transfers::{Payload, Transfers};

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
        let root = Json::parse_unique(text)
            .ok_or_else(|| "Invalid JSON or duplicate key in manifest".to_owned())?;
        let obj = root
            .as_object()
            .ok_or_else(|| "Manifest root is not an object".to_owned())?;
        if obj.get("version").and_then(Json::as_number) != Some(1.0) {
            return Err("Missing or unsupported sync manifest version".into());
        }
        let version = 1;
        let mut files = BTreeMap::new();
        let map = obj
            .get("files")
            .and_then(Json::as_object)
            .ok_or("Missing sync manifest entries")?;
        for (rel, item) in map {
            if !is_safe_sync_rel(rel) {
                return Err(format!("Unsafe sync manifest path: {rel:?}"));
            }
            let item = item
                .as_object()
                .ok_or_else(|| format!("Invalid manifest entry for {rel:?}"))?;
            let blob_hash = item
                .get("blobHash")
                .and_then(Json::as_str)
                .filter(|h| is_valid_blob_hash(h))
                .ok_or_else(|| format!("Invalid sync blob hash for {rel:?}"))?;
            let number = |field| {
                item.get(field)
                    .and_then(Json::as_number)
                    .filter(|n| *n >= 0.0 && *n <= (1_u64 << 53) as f64 && n.fract() == 0.0)
                    .map(|n| n as u64)
                    .ok_or_else(|| format!("Invalid {field} for {rel:?}"))
            };
            let size = number("size")?;
            let modified_unix = number("modifiedUnix")?;
            files.insert(
                rel.clone(),
                ManifestEntry {
                    blob_hash: blob_hash.to_owned(),
                    size,
                    modified_unix,
                },
            );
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
    /// 未能确认同步的相对路径及原因，保留旧基线以供重试。
    pub pending: Vec<String>,
    /// 本次替换或移除前已核验的本机恢复副本。
    pub recovery: Vec<PathBuf>,
}

impl SyncSummary {
    /// 每条当前路径均已处理，没有遗漏的占位项或重名项。
    pub fn complete(&self) -> bool {
        self.pending.is_empty() && self.case_collisions.is_empty() && self.skipped_placeholders == 0
    }
}

/// 远端对象读取结果（字节内容与可选 `ETag`）。
pub type RemoteObject = (Vec<u8>, Option<String>);

/// 统一远端对象存储契约（S3、WebDAV、无 `.git` GitHub、本地/内存测试存储共用）。
pub trait RemoteStore {
    /// 同一数据集跨连接保持不变。按实际服务、账户范围和对象位置区分，不含凭据。
    ///
    /// # Errors
    /// 不能确定数据集时停止同步，避免借用其他目标的删除记录。
    fn dataset_id(&self) -> Result<String, String>;

    /// 读取键 `key` 对应的字节与可选 `ETag`；不存在时返回 `Ok(None)`。
    ///
    /// # Errors
    /// 网络、权限或存储 I/O 错误时返回原因。
    fn get_object(&self, key: &str) -> Result<Option<RemoteObject>, String>;

    /// 条件发布。None 只允许新建，Some(etag) 只允许替换指定版本。
    /// 如果返回版本标识，必须与随后读取同一对象时使用的标识可比较。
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
    dataset: std::sync::OnceLock<Result<String, String>>,
    objects: Mutex<BTreeMap<String, (Vec<u8>, String)>>,
}

impl RemoteStore for MemoryStore {
    fn dataset_id(&self) -> Result<String, String> {
        self.dataset
            .get_or_init(|| {
                let mut id = [0; 16];
                getrandom::getrandom(&mut id).map_err(|e| e.to_string())?;
                Ok(format!("memory:{}", hex_encode(&id)))
            })
            .clone()
    }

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
        if guard.get(key).map(|(_, tag)| tag.as_str()) != if_match {
            return Err(format!("Remote version conflict writing {key}"));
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
    fn dataset_id(&self) -> Result<String, String> {
        let root = crate::workspace::resolve_with_existing_ancestor(&self.root);
        Ok(format!(
            "local:{}",
            sha256_hex(root.as_os_str().as_encoded_bytes())
        ))
    }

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
        fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        let _lock = workspace_lock(&self.root)?;
        let check = |_: &Path| {
            if let Some(expected) = if_match
                && sha256_hex(&fs::read(&path)?) != expected
            {
                return Err(io::Error::other("Remote object changed concurrently"));
            }
            Ok(())
        };
        save_checked(&path, data, if_match.is_none(), &check).map_err(|e| e.to_string())?;
        Ok(Some(sha256_hex(data)))
    }

    fn delete_object(&self, key: &str) -> Result<(), String> {
        let path = self.safe_path(key)?;
        let _lock = workspace_lock(&self.root)?;
        match plinth_backend::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Failed deleting object {key}: {e}")),
        }
    }
}

/// 对适配器解析后的各段分别计长，避免仓库、分支或前缀中的分隔符产生歧义。
pub fn dataset_fingerprint(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    hex_encode(&hash.finalize())
}

pub(super) fn baseline_id(
    root: &Path,
    remote: &dyn RemoteStore,
    encrypted: bool,
) -> Result<String, String> {
    let local = crate::files::canonicalize(root).map_err(|e| e.to_string())?;
    Ok(dataset_fingerprint(&[
        &sha256_hex(local.as_os_str().as_encoded_bytes()),
        &remote.dataset_id()?,
        if encrypted {
            "manifest.enc"
        } else {
            "manifest.json"
        },
    ]))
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
    sync_workspace_guarded(root, state_dir, remote, key, conflict_policy, &|_| true)
}

/// 和 [`sync_workspace`] 相同，发布前还会复核编辑器中的稿件与工作区授权。
///
/// # Errors
/// 基线或清单失效、无法锁定工作区、对象不完整或传输失败时返回错误。
pub fn sync_workspace_guarded(
    root: &Path,
    state_dir: &Path,
    remote: &dyn RemoteStore,
    key: Option<&[u8; 32]>,
    policy: SyncConflictPolicy,
    allowed: &dyn Fn(&Path) -> bool,
) -> Result<SyncSummary, String> {
    if WorkspaceLayout::is_metadata_root(root) {
        return Err(plinth_i18n::t!("sync-metadata-root-blocked").to_owned());
    }
    if crate::files::overlaps_private_state(root, state_dir) {
        return Err("Workspace overlaps private sync state".into());
    }
    let mut summary = SyncSummary::default();
    // 旧的路径基线没有目标归属，保留原文件，但不能用它推断任一端的删除。
    let id = baseline_id(root, remote, key.is_some())?;
    let baseline_path = state_dir
        .join(crate::files::SYNC_STATE)
        .join(format!("{id}.json"));
    let (baseline, version) = {
        let _lock = workspace_lock(root)?;
        load_baseline(&baseline_path)?
    };
    let scanned = scan_local_workspace(root, key, &mut summary)?;
    let (manifest, mut publication) = Publication::read(remote, key, &baseline)?;

    // 准备阶段只传输不可变对象。清单发布成功前不改写任何工作文件。
    let paths: BTreeSet<_> = scanned
        .files
        .keys()
        .chain(manifest.files.keys())
        .chain(baseline.files.keys())
        .collect();
    let mut aliases = HashMap::new();
    for rel in &paths {
        if let Some(entry) = manifest.files.get(*rel) {
            check_settings_size(rel, entry.size)?;
        }
        let folded = rel.nfc().collect::<String>().to_lowercase();
        if let Some(first) = aliases.insert(folded, rel) {
            summary.case_collisions.push(format!("{first} <-> {rel}"));
        }
    }
    if !summary.case_collisions.is_empty() {
        return Ok(summary);
    }
    let mut plan = Vec::new();
    let mut unchanged = Vec::new();
    let mut uploaded = HashSet::new();
    let mut transfers = Transfers::default();
    for rel in paths {
        if private_metadata_file(rel) || rel.split('/').any(should_ignore_entry) {
            continue;
        }
        let local = scanned.files.get(rel);
        let base = baseline.files.get(rel);
        let other = manifest.files.get(rel);
        if Path::new(rel).ancestors().any(|p| scanned.gaps.contains(p)) {
            summary
                .pending
                .push(format!("{rel}: unavailable during scan"));
            continue;
        }
        if let Some(entry) = other {
            for known in [local.map(|f| &f.entry), base].into_iter().flatten() {
                if known.blob_hash == entry.blob_hash && known.size != entry.size {
                    return Err(format!("Inconsistent sync manifest size for {rel}"));
                }
            }
        }
        if local.map(|f| &f.entry.blob_hash) == other.map(|e| &e.blob_hash) && base == other {
            // 推迟到对象传输后再检查，只暂存路径引用，避免重复读正文。
            unchanged.push(rel);
            continue;
        }
        let target = Target::new(root, &scanned, rel, allowed);
        if let Err(e) = target.check() {
            summary.pending.push(format!("{rel}: {e}"));
            continue;
        }
        let action = match Action::prepare(local, other, base, remote, key, policy, &mut transfers)
        {
            Ok(action) => action,
            Err(PrepareError::Local(e)) => {
                summary.pending.push(format!("{rel}: {e}"));
                continue;
            }
            Err(PrepareError::Remote(e)) => return Err(e),
        };
        if let Some(entry) = action.upload() {
            // A clean text merge can be larger than either input.
            check_settings_size(rel, entry.size)?;
        }
        if let Some(entry) = action.upload()
            && !uploaded.contains(&entry.blob_hash)
        {
            let obj_key = object_key(&entry.blob_hash, key.is_some())?;
            let stored = remote.get_object(&obj_key)?;
            // 查询是否已有对象也要等待网络。只向远端传送这次复核过的内容。
            let _upload_lock = stored.is_none().then(|| workspace_lock(root)).transpose()?;
            let bytes = match target.upload_bytes(&action) {
                Ok(bytes) => bytes,
                Err(e) => {
                    summary.pending.push(format!("{rel}: {e}"));
                    continue;
                }
            };
            upload_blob_if_needed(remote, key, &obj_key, stored, &bytes)?;
            uploaded.insert(entry.blob_hash.clone());
        }
        plan.push((target, action));
    }
    let check_baseline = || verify_baseline(&baseline_path, version.as_ref());
    let recovery = state_dir.join(crate::files::SYNC_RECOVERY).join(id);
    if !plan.is_empty() {
        let _lock = workspace_lock(root)?;
        check_baseline()?;
        plan.retain_mut(|(target, action)| {
            if let Err(e) = target.preflight(action, &recovery) {
                summary.pending.push(format!("{}: {e}", target.rel));
                return false;
            }
            true
        });
    }
    publication.verify_objects(&plan, &manifest)?;
    for rel in unchanged {
        if let Err(e) = Target::new(root, &scanned, rel, allowed).check() {
            summary.pending.push(format!("{rel}: {e}"));
        }
    }
    // 只下载、只删除本地文件或没有变更时也要确认此前看到的清单。
    publication.verify()?;
    let _lock = workspace_lock(root)?;
    scanned.check_directory(root).map_err(|e| e.to_string())?;
    let mut next = manifest.clone();
    plan.retain(|(target, action)| {
        // 先前逐项预检期间，较早的来源仍可能被其他程序替换。仅将仍有效的变更写入清单。
        if let Err(e) = target.before_publish(action) {
            summary.pending.push(format!("{}: {e}", target.rel));
            return false;
        }
        if let Some(entry) = action.upload() {
            next.files.insert(target.rel.into(), entry.clone());
        } else if matches!(action, Action::DeleteRemote) {
            next.files.remove(target.rel);
        }
        true
    });
    check_baseline()?;
    if plan.is_empty() {
        if publication.exists() || !summary.complete() {
            return Ok(summary);
        }
        // 初次同步空目录时没有文件可触发逐项的授权检查。
        if !allowed(root) {
            return Err("Expired sync request".into());
        }
    }
    if next != manifest || !publication.exists() {
        publication.publish(&next)?;
        check_baseline()?;
    }

    // 从上次共同基线逐项前进。跳过与失败项不能从远端清单直接复制到基线。
    let mut confirmed = baseline.clone();
    for (target, action) in plan {
        let rel = target.rel;
        if let Err(e) = target.apply(action, &baseline_path, &recovery, &mut summary) {
            summary.pending.push(format!("{rel}: {e}"));
            continue;
        }
        if let Some(entry) = next.files.get(rel) {
            confirmed.files.insert(rel.into(), entry.clone());
        } else {
            confirmed.files.remove(rel);
        }
    }
    if confirmed != baseline {
        // 外部设备可能在本地应用期间再次发布。失效时保留实际文件和恢复材料，下次重扫。
        publication.verify()?;
        let saved = write_atomic_bytes_if(&baseline_path, &confirmed.to_json_bytes(), || {
            check_baseline().is_ok()
        })
        .map_err(|e| format!("Failed saving local sync baseline: {e}"))?;
        if !saved {
            return Err("Local sync baseline changed concurrently".into());
        }
    }
    Ok(summary)
}

fn workspace_lock(root: &Path) -> Result<crate::WorkspaceLock, String> {
    WorkspaceLayout::new(root)
        .try_write_lock()
        .map_err(|e| format!("{}: {e}", root.display()))
}

struct LocalScanned {
    version: LocalVersion,
    abs_path: PathBuf,
    entry: ManifestEntry,
}

impl LocalScanned {
    fn scan(path: PathBuf, meta: fs::Metadata, key: Option<&[u8; 32]>) -> io::Result<Self> {
        #[cfg(windows)]
        let instance = windows_instance(&path)?;
        let modified_unix = meta.modified.map_or(0, |s| s.secs.max(0) as u64);
        let (entry, digest) = if key.is_some() {
            let mut bytes = Vec::new();
            fs::read_checked(&path, meta, &mut bytes)?;
            (
                build_local_entry(key, &bytes, modified_unix),
                Sha256::digest(&bytes).into(),
            )
        } else {
            let digest = local_digest(&path, meta)?;
            (
                ManifestEntry {
                    blob_hash: hex_encode(&digest),
                    size: meta.len,
                    modified_unix,
                },
                digest,
            )
        };
        Ok(Self {
            version: LocalVersion {
                meta,
                digest,
                #[cfg(windows)]
                instance,
            },
            abs_path: path,
            entry,
        })
    }

    fn read(&self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        fs::read_checked(&self.abs_path, self.version.meta, &mut bytes)?;
        #[cfg(windows)]
        if self.version.instance != windows_instance(&self.abs_path)? {
            return Err(io::Error::other("Local file replaced during sync"));
        }
        if <[u8; 32]>::from(Sha256::digest(&bytes)) != self.version.digest {
            return Err(io::Error::other("Local content changed during sync"));
        }
        Ok(bytes)
    }
}

struct ScannedWorkspace {
    // 子项增删会改变目录大小与时间，只核对目录自身的身份。
    directories: HashMap<PathBuf, fs::Metadata>,
    #[cfg(windows)]
    instances: HashMap<PathBuf, Option<String>>,
    gaps: HashSet<PathBuf>,
    files: BTreeMap<String, LocalScanned>,
}

impl ScannedWorkspace {
    // 允许同一轮下载创建缺失的目录，但已扫描的目录不能被替换或移走。
    fn check_directory(&self, path: &Path) -> io::Result<bool> {
        let expected = self.directories.get(path);
        let current = match fs::symlink_metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && expected.is_none() => {
                return Ok(false);
            }
            result => result?,
        };
        let id = |meta: &fs::Metadata| (meta.created, meta.unix.map(|m| (m.dev, m.ino)));
        if !current.is_dir()
            || current.cloud_placeholder
            || expected.is_some_and(|meta| id(meta) != id(&current))
        {
            return Err(io::Error::other("Sync directory changed or unavailable"));
        }
        #[cfg(windows)]
        if let Some(id) = self.instances.get(path)
            && id != &windows_instance(path)?
        {
            return Err(io::Error::other("Sync directory replaced"));
        }
        Ok(true)
    }
}

fn scan_local_workspace(
    root: &Path,
    key: Option<&[u8; 32]>,
    summary: &mut SyncSummary,
) -> Result<ScannedWorkspace, String> {
    let root_meta = fs::symlink_metadata(root).map_err(|e| e.to_string())?;
    if !root_meta.is_dir() || root_meta.cloud_placeholder {
        return Err(format!("Workspace unavailable: {}", root.display()));
    }
    let mut scan = ScannedWorkspace {
        directories: HashMap::from([(root.to_owned(), root_meta)]),
        #[cfg(windows)]
        instances: HashMap::from([(
            root.to_owned(),
            windows_instance(root).map_err(|e| e.to_string())?,
        )]),
        files: BTreeMap::new(),
        gaps: HashSet::new(),
    };
    walk_sync_dir(root, "", key, &mut scan, &mut HashMap::new(), summary)?;
    Ok(scan)
}

fn walk_sync_dir(
    dir: &Path,
    prefix: &str,
    key: Option<&[u8; 32]>,
    out: &mut ScannedWorkspace,
    lower_seen: &mut HashMap<String, String>,
    summary: &mut SyncSummary,
) -> Result<(), String> {
    let rd = plinth_backend::fs::read_dir(dir)
        .map_err(|e| format!("Failed reading {}: {e}", dir.display()))?;
    for entry in rd {
        let entry = entry.map_err(|e| format!("Failed listing {}: {e}", dir.display()))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| format!("Failed inspecting {}: {e}", path.display()))?;
        let raw_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("Invalid sync file name: {}", path.display()))?;
        let name_nfc: String = raw_name.nfc().collect();
        let rel = if prefix.is_empty() {
            name_nfc
        } else {
            format!("{prefix}/{name_nfc}")
        };
        if should_ignore_entry(raw_name) || private_metadata(&rel, meta.is_dir()) {
            continue;
        }
        if !is_safe_sync_rel(&rel) {
            return Err(format!("Unsafe local sync path: {rel:?}"));
        }
        if meta.cloud_placeholder || !(meta.is_file() || meta.is_dir()) {
            summary.skipped_placeholders += usize::from(meta.cloud_placeholder);
            out.gaps.insert(rel.into());
            continue;
        }
        if meta.is_dir() {
            out.directories.insert(path.clone(), meta);
            #[cfg(windows)]
            out.instances.insert(
                path.clone(),
                windows_instance(&path).map_err(|e| e.to_string())?,
            );
            walk_sync_dir(&path, &rel, key, out, lower_seen, summary)?;
        } else if meta.is_file() {
            let lower = rel.to_ascii_lowercase();
            if let Some(first) = lower_seen.get(&lower) {
                summary.case_collisions.push(format!("{first} <-> {rel}"));
                continue;
            }
            lower_seen.insert(lower, rel.clone());
            check_settings_size(&rel, meta.len)?;
            let file = LocalScanned::scan(path, meta, key)
                .map_err(|e| format!("Failed reading {rel}: {e}"))?;
            out.files.insert(rel, file);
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

/// Whether a slash-separated Git or object-store path is private workspace data.
pub fn private_metadata_file(rel: &str) -> bool {
    private_metadata(rel, false)
}

// 目录扫描和远端清单共用边界。只允许进入元数据目录本身和传输两个直接子文件。
fn private_metadata(rel: &str, directory: bool) -> bool {
    match WorkspaceMetadata::classify(Path::new(rel)) {
        None => false,
        Some(WorkspaceMetadata::Root) => !directory,
        Some(kind) => directory || !kind.shared(),
    }
}

fn check_settings_size(rel: &str, size: u64) -> Result<(), String> {
    if size > crate::workspace::CONFIG_LIMIT as u64
        && WorkspaceMetadata::classify(Path::new(rel)) == Some(WorkspaceMetadata::Config)
    {
        return Err(plinth_i18n::t!("sync-project-config-limit", path = rel));
    }
    Ok(())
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
        if first.eq_ignore_ascii_case(crate::WORKSPACE_DIR)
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
    obj_key: &str,
    stored: Option<RemoteObject>,
    bytes: &[u8],
) -> Result<(), String> {
    if let Some((stored, _)) = stored {
        if plaintext(key, &stored)? != bytes {
            return Err(format!("Content mismatch for {obj_key}"));
        }
        return Ok(());
    }
    if let Some(k) = key {
        remote.put_object(obj_key, &encrypt_blob(k, bytes)?, None)?;
    } else {
        remote.put_object(obj_key, bytes, None)?;
    }
    Ok(())
}

fn plaintext(key: Option<&[u8; 32]>, bytes: &[u8]) -> Result<Vec<u8>, String> {
    match key {
        Some(k) => decrypt_blob(k, bytes),
        None => Ok(bytes.to_vec()),
    }
}

fn fetch_remote_blob(
    remote: &dyn RemoteStore,
    key: Option<&[u8; 32]>,
    entry: &ManifestEntry,
) -> Result<Vec<u8>, String> {
    let obj_key = object_key(&entry.blob_hash, key.is_some())?;
    let (bytes, _) = remote
        .get_object(&obj_key)?
        .ok_or_else(|| format!("Missing remote object {obj_key}"))?;
    let plain = match key {
        Some(k) => decrypt_blob(k, &bytes)?,
        None => bytes,
    };
    if build_local_entry(key, &plain, entry.modified_unix) != *entry {
        return Err(format!("Content mismatch for {obj_key}"));
    }
    Ok(plain)
}

fn save_checked(
    path: &Path,
    bytes: &[u8],
    create_new: bool,
    check: fs::BeforePublish<'_>,
) -> io::Result<()> {
    if create_new && let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let options = fs::SaveOptions {
        create_new,
        before_publish: Some(check),
        ..Default::default()
    };
    fs::save(path, &options, |out| out.write_all(bytes)).map_err(io::Error::other)?;
    if fs::read(path)? != bytes {
        return Err(io::Error::other("Content changed after writing"));
    }
    Ok(())
}

fn write_sync_conflict_copy(root: &Path, rel: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    if !is_safe_sync_rel(rel) {
        return Err(io::Error::other("Unsafe sync conflict path"));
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
    for suffix in 0..1000 {
        let name = match (ext, suffix) {
            (Some(ext), 0) => format!("{stem}.sync-conflict-{secs}.{ext}"),
            (Some(ext), n) => format!("{stem}.sync-conflict-{secs}-{n}.{ext}"),
            (None, 0) => format!("{stem}.sync-conflict-{secs}"),
            (None, n) => format!("{stem}.sync-conflict-{secs}-{n}"),
        };
        let candidate = match dir {
            Some(d) => format!("{d}/{name}"),
            None => name,
        };
        let path = root.join(&candidate);
        if !fs::exists(&path) {
            save_checked(&path, bytes, true, &|_| Ok(()))?;
            return Ok(path);
        }
    }
    Err(io::Error::other("No available conflict copy name"))
}

// 应用状态目录由用户指定，其下的基线、冲突和恢复目录必须是私有的真实目录。
fn private_dir(dir: &Path) -> io::Result<()> {
    if fs::is_symlink(dir) {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    ensure_private_dir(dir)
}

fn baseline_metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    private_dir(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && !meta.cloud_placeholder => Ok(Some(meta)),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn load_baseline(path: &Path) -> Result<(WorkspaceManifest, Option<LocalVersion>), String> {
    let failure = |e| format!("Failed reading {}: {e}", path.display());
    let Some(meta) = baseline_metadata(path).map_err(failure)? else {
        return Ok((WorkspaceManifest::default(), None));
    };
    let mut bytes = Vec::new();
    fs::read_checked(path, meta, &mut bytes).map_err(failure)?;
    let version = LocalVersion {
        meta,
        #[cfg(windows)]
        instance: windows_instance(path).map_err(failure)?,
        digest: Sha256::digest(&bytes).into(),
    };
    Ok((WorkspaceManifest::from_json_bytes(&bytes)?, Some(version)))
}

fn verify_baseline(path: &Path, expected: Option<&LocalVersion>) -> Result<(), String> {
    match (expected, baseline_metadata(path)) {
        (None, Ok(None)) => Ok(()),
        (Some(version), Ok(Some(meta))) if version.meta == meta => {
            version.verify(path).map_err(|e| e.to_string())
        }
        (_, Err(e)) => Err(format!("Failed reading {}: {e}", path.display())),
        _ => Err("Local sync baseline changed concurrently".into()),
    }
}

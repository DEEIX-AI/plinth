//! 在扩展目录内暂存、校验后改名。失败时只清理本次创建的临时目录。
use super::{MAX_ENTRIES, Package, inspect};
use plinth_config::plugin::{authoring::MANIFEST_FILE, relative_path, valid_id};
use plinth_ext::{PACKAGE_MAX_BYTES, validate::resolve_safe_file};
use plinth_preview::zip::{self, Archive};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

mod management;
pub use management::{Backup, Change, Installation, Preview, backups};

#[derive(Debug)]
struct Staging {
    path: PathBuf,
    moved: bool,
}
impl Staging {
    fn new(root: &Path) -> Result<Self, String> {
        Self::reserve(root, "install").map(|path| Self { path, moved: false })
    }

    fn commit(mut self, destination: &Path) -> io::Result<()> {
        plinth_config::files::rename_no_replace(&self.path, destination)?;
        self.moved = true;
        Ok(())
    }

    fn reserve(root: &Path, prefix: &str) -> Result<PathBuf, String> {
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        for _ in 0..128 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!(".{prefix}-{}-{n}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("no available installation directory".into())
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        if !self.moved {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

struct Entry {
    name: String,
    bytes: Vec<u8>,
    executable: bool,
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return Err(format!("{}: expected file", path.display()));
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut data))
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > limit {
        return Err("package too large".into());
    }
    Ok(data)
}

fn safe(name: &str) -> Result<&Path, String> {
    relative_path(name)
        .filter(|_| !name.split('/').any(|part| part.starts_with('.')))
        .ok_or_else(|| format!("invalid package path {name}"))
}

fn files(root: &Path) -> Result<Vec<Entry>, String> {
    let mut pending = vec![String::new()];
    let mut files = Vec::new();
    let mut remaining = PACKAGE_MAX_BYTES;
    let mut count = 0;
    while let Some(dir) = pending.pop() {
        let list = fs::read_dir(root.join(&dir)).map_err(|e| e.to_string())?;
        for item in list {
            let item = item.map_err(|e| e.to_string())?;
            let key = item
                .file_name()
                .into_string()
                .map_err(|_| "expected UTF-8 file name")?;
            if key.starts_with('.') {
                continue;
            }
            count += 1;
            if count > MAX_ENTRIES {
                return Err("too many entries".into());
            }
            let name = format!("{dir}{key}");
            safe(&name)?;
            if item.file_type().map_err(|e| e.to_string())?.is_dir() {
                pending.push(format!("{name}/"));
                continue;
            }
            let path = resolve_safe_file(root, &name)?;
            let bytes = read(&path, remaining)?;
            remaining -= bytes.len() as u64;
            #[cfg(unix)]
            let executable = {
                use std::os::unix::fs::PermissionsExt;
                fs::metadata(&path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            };
            #[cfg(not(unix))]
            let executable = false;
            files.push(Entry {
                name,
                bytes,
                executable,
            });
        }
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

/// 变更任一文件、安装目录、宿主平台或执行方式后，旧授权不再匹配。
pub(super) fn fingerprint(root: &Path, manifest: &str, id: &str) -> Result<String, String> {
    use plinth_ext::sha256_hex;
    let dir = plinth_config::files::canonicalize(root)
        .map_err(|e| e.to_string())?
        .with_file_name(id);
    let mut fields = vec![
        "plinth:local:argv:1".to_owned(),
        std::env::consts::OS.to_owned(),
        std::env::consts::ARCH.to_owned(),
        sha256_hex(dir.as_os_str().as_encoded_bytes()),
        sha256_hex(manifest.as_bytes()),
    ];
    // 授权标识与安装实例关联。同版本从另一来源重新安装也需要审阅。
    let metadata = fs::metadata(root).map_err(|e| e.to_string())?;
    if let Some(instance) = plinth_config::files::instance_id(root).map_err(|e| e.to_string())? {
        fields.push(instance);
    }
    if let Ok(created) = metadata.created()
        && let Ok(age) = created.duration_since(std::time::UNIX_EPOCH)
    {
        fields.push(age.as_nanos().to_string());
    }
    for entry in files(root)? {
        fields.push(sha256_hex(entry.name.as_bytes()));
        fields.push(entry.executable.to_string());
        fields.push(sha256_hex(&entry.bytes));
    }
    Ok(sha256_hex(fields.join("\n").as_bytes()))
}

/// 将已校验的本地插件目录打成 ZIP。隐藏文件不随包发布。
///
/// # Errors
///
/// 目录、清单或资源无效，或者 ZIP 超出上限时返回错误。
pub fn pack(root: &Path) -> Result<Vec<u8>, String> {
    inspect(root)?.check_for_publication()?;
    let files = files(root)?;
    for file in &files {
        let name = file.name.to_ascii_lowercase();
        if name.ends_with("/plugin.json")
            || name.ends_with(".zip")
            || name
                .split('/')
                .any(|part| matches!(part, "examples" | "testdata"))
        {
            return Err(format!(
                "exclude examples and embedded packages: {}",
                file.name
            ));
        }
    }
    let entries = files
        .iter()
        .map(|e| (e.name.as_str(), e.bytes.as_slice(), e.executable))
        .collect::<Vec<_>>();
    zip::write(&entries).ok_or_else(|| "cannot write plugin zip".into())
}

fn unpack(path: &Path) -> Result<Vec<Entry>, String> {
    let data = read(path, PACKAGE_MAX_BYTES * 2)?;
    unpack_bytes(&data)
}

fn unpack_bytes(data: &[u8]) -> Result<Vec<Entry>, String> {
    let zip = Archive::open(data).map_err(|e| format!("invalid zip: {e:?}"))?;
    if zip.entry_count() > MAX_ENTRIES {
        return Err("too many entries".into());
    }
    let mut files = Vec::new();
    let mut remaining = PACKAGE_MAX_BYTES as usize;
    for index in 0..zip.entry_count() {
        let name = zip.entry_name(index).ok_or("missing entry")?;
        safe(name.strip_suffix('/').unwrap_or(name))?;
        if name.ends_with('/') {
            continue;
        }
        let bytes = zip
            .read_checked(index, remaining)
            .ok_or("missing file")?
            .map_err(|e| format!("{name}: {e:?}"))?;
        remaining -= bytes.len();
        files.push(Entry {
            name: name.to_owned(),
            bytes,
            executable: zip.is_executable(index),
        });
    }
    // 接受根目录清单和代码托管服务产生的单层目录包。
    if let Some((prefix, _)) = files.first().and_then(|f| f.name.split_once('/')) {
        let prefix = format!("{prefix}/");
        if files.iter().all(|f| f.name.starts_with(&prefix)) {
            for file in &mut files {
                file.name.drain(..prefix.len());
            }
        }
    }
    Ok(files)
}

fn prepare(source: &Path, root: &Path) -> Result<(Staging, Package), String> {
    let entries = if fs::symlink_metadata(source).is_ok_and(|m| m.is_dir()) {
        files(source)?
    } else {
        unpack(source)?
    };
    prepare_entries(root, entries)
}

fn prepare_entries(root: &Path, entries: Vec<Entry>) -> Result<(Staging, Package), String> {
    let (staging, package) = inspect_entries(root, entries)?;
    package.check_resources()?;
    Ok((staging, package))
}

/// Validate the actual archive in a private staging folder without installing it.
/// Platform compatibility is reported separately, so this works on registry CI.
///
/// # Errors
/// Refuses malformed ZIPs, invalid resources or unsupported declarations.
pub fn inspect_archive(source: &Path, scratch: &Path) -> Result<Package, String> {
    let (_staging, package) = inspect_entries(scratch, unpack(source)?)?;
    package.check_declarations()?;
    Ok(package)
}

fn inspect_entries(root: &Path, entries: Vec<Entry>) -> Result<(Staging, Package), String> {
    let staging = Staging::new(root)?;
    for item in entries {
        let path = staging.path.join(safe(&item.name)?);
        let parent = path.parent().ok_or("missing parent")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let mut f = fs::File::create_new(&path).map_err(|e| format!("{}: {e}", item.name))?;
        f.write_all(&item.bytes).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if item.executable {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
    }
    let package = inspect(&staging.path)?;
    Ok((staging, package))
}

/// 用清单和翻译文本安装单语言资源包，沿用普通包的校验、写锁和防覆盖规则。
///
/// # Errors
/// 资源损坏、声明与所选语言不一致、含运行权限或已存在同名包时失败。
pub fn install_language(
    root: &Path,
    id: &str,
    tag: &str,
    manifest: &str,
    messages: &str,
) -> Result<Installation, String> {
    let entries = [(MANIFEST_FILE, manifest), ("ui/main.ftl", messages)]
        .into_iter()
        .map(|(name, source)| Entry {
            name: name.to_owned(),
            bytes: source.as_bytes().to_owned(),
            executable: false,
        })
        .collect();
    let (staging, pkg) = prepare_entries(root, entries)?;
    if pkg.manifest.id != id || pkg.localizations.len() != 1 || pkg.localizations[0].0.locale != tag
    {
        return Err(format!("unexpected language package: {id}"));
    }
    let change = Change::from_package(root, staging, pkg, None)?;
    let installed = change.installation().ok_or("missing language package")?;
    change.apply()?;
    Ok(installed)
}

/// 将目录或 ZIP 安装为独立副本。目标已存在时拒绝覆盖。
///
/// # Errors
///
/// 目标冲突、清单不兼容、文件不可读或写入失败时返回错误。
pub fn install(source: &Path, root: &Path) -> Result<Package, String> {
    let (staging, package) = prepare(source, root)?;
    let _lock = lock_packages(root)?;
    commit_install(staging, root, &package.manifest.id)?;
    Ok(package)
}

fn lock_packages(root: &Path) -> Result<plinth_config::WorkspaceLock, String> {
    plinth_config::WorkspaceLayout::try_acquire_lock_at(&root.with_extension("packages.lock"))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "another plugin operation is in progress".to_string())
}

fn commit_install(staging: Staging, root: &Path, id: &str) -> Result<(), String> {
    let dest = root.join(id);
    if fs::symlink_metadata(&dest).is_ok() {
        return Err(format!("{} already exists", dest.display()));
    }
    staging.commit(&dest).map_err(|e| e.to_string())
}

/// 从扫描目录移出插件，返回可手动恢复的备份路径。
///
/// # Errors
///
/// 标识无效、目录与清单不匹配或移动失败时返回错误。
pub fn remove(id: &str, root: &Path) -> Result<PathBuf, String> {
    let _lock = lock_packages(root)?;
    move_to_backup(id, root)
}

/// Recover the version and legacy marker for updates when an old translation
/// no longer passes the current host's message checks. Never activate it here.
pub fn installed_language_version(dir: &Path) -> Option<(String, bool)> {
    let id = dir.file_name()?.to_str()?;
    if !id.starts_with("plinth.locale-") {
        return None;
    }
    let header = installed_header(id, dir.parent()?).ok()?;
    let [_] = header
        .get("contributes")?
        .get("localizations")?
        .as_array()?
    else {
        return None;
    };
    let version = header.get("version")?.as_str()?;
    semver::Version::parse(version).ok()?;
    Some((
        version.to_owned(),
        crate::legacy_language(id, version, &header),
    ))
}

fn installed_header(id: &str, root: &Path) -> Result<plinth_config::Json, String> {
    if !valid_id(id) || id.starts_with('.') {
        return Err("invalid plugin id".into());
    }
    let dir = root.join(id);
    if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) || !dir.join(MANIFEST_FILE).is_file() {
        return Err(format!("plugin {id} not found"));
    }
    let manifest = super::text(&dir, MANIFEST_FILE, plinth_ext::MANIFEST_MAX_BYTES)?;
    let header = plinth_config::Json::parse_jsonc(&manifest)
        .ok_or("invalid plugin manifest")?
        .0;
    if header.get("id").and_then(plinth_config::Json::as_str) != Some(id) {
        return Err(format!("directory does not belong to plugin {id}"));
    }
    Ok(header)
}

fn move_to_backup(id: &str, root: &Path) -> Result<PathBuf, String> {
    installed_header(id, root)?;
    let dir = root.join(id);
    let backup = Staging::reserve(root, "removed")?;
    let dest = backup.join(id);
    if let Err(e) = plinth_config::files::rename_no_replace(dir, &dest) {
        let _ = fs::remove_dir(backup);
        return Err(e.to_string());
    }
    Ok(dest)
}

/// 校验新包后替换指定插件。保留旧包，可作为下一次更新的源进行回退。
///
/// # Errors
///
/// 新包有误、标识不相同或写入失败时拒绝更新。恢复遇到冲突时给出旧包位置。
pub fn update(id: &str, source: &Path, root: &Path) -> Result<(Package, PathBuf), String> {
    let (staging, package) = prepare(source, root)?;
    if package.manifest.id != id {
        return Err(format!("expected {id}, found {}", package.manifest.id));
    }
    let _lock = lock_packages(root)?;
    let backup = commit_update(staging, root, id)?;
    Ok((package, backup))
}

fn commit_update(staging: Staging, root: &Path, id: &str) -> Result<PathBuf, String> {
    let dest = root.join(id);
    let backup = move_to_backup(id, root)?;
    if let Err(e) = staging.commit(&dest) {
        if fs::symlink_metadata(&dest).is_ok()
            || plinth_config::files::rename_no_replace(&backup, &dest).is_err()
        {
            return Err(format!(
                "{e}. Previous plugin saved at {}",
                backup.display()
            ));
        }
        return Err(e.to_string());
    }
    Ok(backup)
}

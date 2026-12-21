//! 配置、状态和文档共用的文件操作：plinth 的配置目录、原子写入用的临时文件和落盘。
//!
//! 迁移和清理时，先按用途区分路径。State 下的 backups、discarded-drafts、local-history
//! 和 sync-state 可能是用户正文的唯一副本。Data 下也可能有用户导入的字体。只有 Cache
//! 可以整体重建。旧位置的数据保留原样，运行时锁只协调同机进程。
//! 测试进程先清除各层路径覆盖和独立锁目录，再设置专用的 `PLINTH_DATA_ROOT`。

#[cfg(not(target_arch = "wasm32"))]
use std::borrow::Cow;
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

pub use plinth_backend::fs::rename_no_replace;
#[cfg(not(target_arch = "wasm32"))]
pub use plinth_backend::local::{create_temporary, replace_file, sync_dir, sync_file};

#[cfg(not(target_arch = "wasm32"))]
mod locks;
#[cfg(not(target_arch = "wasm32"))]
pub use locks::{lock_file, maintain_storage};

/// 便携数据目录的名称，位于 `plinth.exe` 所在的目录中（见 [`portable_dir`]）。
const PORTABLE_DIR: &str = "data";

#[cfg(target_arch = "wasm32")]
const _: &str = PORTABLE_DIR;

/// 返回便携版的数据目录：Windows 上 `plinth.exe` 所在的目录中有 `data` 目录时为该目录，否则为
/// `None`。结果在首次调用时确定。
///
/// 存在时配置、状态、未保存内容的备份、崩溃日志和单实例锁都放在其中，不写入用户目录。只在
/// Windows 上生效：便携版以 zip 分发，解压后的目录即程序所在的目录。
pub fn portable_dir() -> Option<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    return None;
    #[cfg(not(target_arch = "wasm32"))]
    {
        static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
        DIR.get_or_init(|| {
            if !cfg!(windows) {
                return None;
            }
            portable_dir_beside(&std::env::current_exe().ok()?)
        })
        .clone()
    }
}

/// 返回可执行文件 `exe` 旁边的便携数据目录；不存在或不是目录时返回 `None`。
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn portable_dir_beside(exe: &Path) -> Option<PathBuf> {
    let dir = exe.parent()?.join(PORTABLE_DIR);
    dir.is_dir().then_some(dir)
}

/// 分层覆盖比总根优先。测试子进程必须同时清除继承来的这些变量。
pub const STORAGE_OVERRIDES: [&str; 6] = [
    "PLINTH_CONFIG_DIR",
    "PLINTH_STATE_DIR",
    "PLINTH_CACHE_DIR",
    "PLINTH_LOGS_DIR",
    "PLINTH_RUNTIME_DIR",
    "PLINTH_LOCK_DIR",
];

#[cfg(any(test, feature = "test-support"))]
static ISOLATED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(cfg!(test));

/// 在测试二进制启动时启用隔离。单独开启 Cargo feature 不改变普通程序的存储。
#[cfg(feature = "test-support")]
pub fn isolate_test_storage() {
    ISOLATED.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn storage_var(name: &str) -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-support"))]
    if ISOLATED.load(std::sync::atomic::Ordering::Relaxed) {
        // libtest 为每个用例启动线程，退出时随线程清理。不修改并行测试的进程环境。
        thread_local! {
            static ROOT: tempfile::TempDir = tempfile::tempdir().expect("create test storage");
        }
        return (name == "PLINTH_DATA_ROOT").then(|| ROOT.with(|dir| dir.path().to_owned()));
    }
    env_dir(name)
}

#[derive(Clone, Copy)]
enum Layer {
    Config,
    State,
    Data,
    Cache,
    Logs,
    Runtime,
}

impl Layer {
    fn dir(self) -> Option<PathBuf> {
        self.resolve(storage_var, portable_dir)
            .or_else(|| self.system())
    }

    fn resolve(
        self,
        var: impl Fn(&str) -> Option<PathBuf>,
        portable: impl FnOnce() -> Option<PathBuf>,
    ) -> Option<PathBuf> {
        let (key, subdir) = match self {
            Self::Config => ("PLINTH_CONFIG_DIR", "config"),
            Self::State | Self::Data => ("PLINTH_STATE_DIR", "state"),
            Self::Cache => ("PLINTH_CACHE_DIR", "cache"),
            Self::Logs => ("PLINTH_LOGS_DIR", "logs"),
            Self::Runtime => ("PLINTH_RUNTIME_DIR", "runtime"),
        };
        if let Some(dir) = var(key) {
            return Some(dir);
        }
        if let Some(root) = var("PLINTH_DATA_ROOT") {
            return Some(root.join(subdir));
        }
        let root = portable()?;
        // 便携版锁沿用 data/locks。已使用的平铺版继续从原处读写，避免拆散旧快照和配置。
        match self {
            Self::Runtime => Some(root),
            Self::Config | Self::State | Self::Data if flat_portable(&root) => Some(root),
            _ => Some(root.join(subdir)),
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn system(self) -> Option<PathBuf> {
        Some(PathBuf::from(match self {
            Self::Config => "/.config/plinth",
            Self::State | Self::Data => "/.state/plinth",
            Self::Cache => "/.cache/plinth",
            Self::Logs => "/.state/plinth/logs",
            Self::Runtime => "/.runtime/plinth",
        }))
    }

    #[cfg(target_os = "macos")]
    fn system(self) -> Option<PathBuf> {
        if matches!(self, Self::Runtime) {
            return Some(temp_runtime(&std::env::temp_dir()));
        }
        let library = env_dir("HOME")?.join("Library");
        Some(match self {
            Self::Cache => library.join("Caches/io.github.loosand.plinth"),
            Self::Logs => library.join("Logs/Plinth"),
            _ => mac_support_dir(&library.join("Application Support")),
        })
    }

    #[cfg(windows)]
    fn system(self) -> Option<PathBuf> {
        let local = || {
            env_dir("LOCALAPPDATA")
                .or_else(|| env_dir("HOME"))
                .map(|p| p.join("Plinth"))
        };
        Some(match self {
            Self::Config => env_dir("APPDATA")
                .or_else(|| env_dir("HOME"))?
                .join("Plinth"),
            Self::State | Self::Data => local()?,
            Self::Cache => local()?.join("Cache"),
            Self::Logs => local()?.join("Logs"),
            Self::Runtime => env_dir("TEMP")
                .unwrap_or_else(std::env::temp_dir)
                .join("Plinth"),
        })
    }

    #[cfg(not(any(target_os = "macos", windows, target_arch = "wasm32")))]
    fn system(self) -> Option<PathBuf> {
        let xdg = |name, default: &str| {
            env_dir(name)
                .filter(|dir| dir.is_absolute())
                .or_else(|| env_dir("HOME").map(|p| p.join(default)))
                .map(|p| p.join("plinth"))
        };
        match self {
            Self::Config => xdg("XDG_CONFIG_HOME", ".config"),
            Self::State => xdg("XDG_STATE_HOME", ".local/state"),
            Self::Data => xdg("XDG_DATA_HOME", ".local/share"),
            Self::Cache => xdg("XDG_CACHE_HOME", ".cache"),
            Self::Logs => Self::State.system().map(|p| p.join("logs")),
            Self::Runtime => env_dir("XDG_RUNTIME_DIR")
                .filter(|p| p.is_absolute())
                .map(|p| p.join("plinth"))
                .or_else(|| Some(temp_runtime(Path::new("/tmp")))),
        }
    }
}

#[cfg(unix)]
fn temp_runtime(base: &Path) -> PathBuf {
    base.join(format!("plinth-{}", rustix::process::geteuid().as_raw()))
}

#[cfg(any(target_os = "macos", test))]
fn mac_support_dir(base: &Path) -> PathBuf {
    let canonical = base.join("Plinth");
    let legacy = base.join("plinth");
    // 在大小写不敏感的卷上两个名字都存在，始终使用规范拼写。
    if !canonical.exists() && legacy.is_dir() {
        legacy
    } else {
        canonical
    }
}

fn flat_portable(root: &Path) -> bool {
    // 按首次检测的布局运行，避免移动某个配置文件时改变同一进程后续写入的位置。
    #[cfg(all(windows, not(test)))]
    {
        static FLAT: OnceLock<bool> = OnceLock::new();
        *FLAT.get_or_init(|| has_legacy_files(root))
    }
    #[cfg(any(not(windows), test))]
    has_legacy_files(root)
}

fn has_legacy_files(root: &Path) -> bool {
    [
        "config.json",
        "config.json.bak",
        "state.json",
        "workspaces.json",
        "workspaces",
        "local-history",
        "backups",
        "discarded-drafts",
        "device-id",
        "fonts",
        "themes",
        "extensions",
        "extensions-state.json",
        "sync-profiles.json",
        "export-presets.json",
        "shell",
    ]
    .iter()
    .any(|name| root.join(name).exists())
}

/// 便携版首次启动时从安装版导入配置和状态。显式隔离时不访问用户目录。
pub fn import_into_portable() -> bool {
    if ["PLINTH_DATA_ROOT", "PLINTH_CONFIG_DIR", "PLINTH_STATE_DIR"]
        .iter()
        .any(|key| storage_var(key).is_some())
        || portable_dir().is_none()
    {
        return false;
    }
    let (Some(config), Some(state)) = (config_dir(), state_dir()) else {
        return false;
    };
    if config.join("config.json").exists() || state.join("state.json").exists() {
        return false;
    }
    let mut copied = false;
    for (layer, dest, name) in [
        (Layer::Config, config, "config.json"),
        (Layer::State, state, "state.json"),
    ] {
        if let Some(source) = layer.system()
            && let Ok(bytes) = std::fs::read(source.join(name))
            && std::fs::create_dir_all(&dest).is_ok()
            && plinth_backend::fs::create_new(dest.join(name), &bytes).is_ok()
        {
            copied = true;
        }
    }
    copied
}

/// 返回配置、主题、扩展与 shell 脚本的根目录。
pub fn config_dir() -> Option<PathBuf> {
    Layer::Config.dir()
}

/// 返回本机状态与恢复数据的根目录。
pub fn state_dir() -> Option<PathBuf> {
    Layer::State.dir()
}

/// 返回字体等持久资产的根目录。Linux 安装版遵循 XDG 数据目录。
pub fn data_dir() -> Option<PathBuf> {
    Layer::Data.dir()
}

/// 统一版本历史与审阅基线。旧快照继续从状态目录读取。
pub fn history_dir() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("history"))
}

/// 私有字体库的唯一读写位置。Linux 旧版把下载、导入字体和标签一起放在状态目录。
pub fn fonts_dir() -> Option<PathBuf> {
    let data = data_dir()?.join("fonts");
    #[cfg(target_os = "linux")]
    if let Some(state) = state_dir() {
        return Some(choose_fonts_dir(data, state.join("fonts")));
    }
    Some(data)
}

#[cfg(any(target_os = "linux", test))]
fn choose_fonts_dir(data: PathBuf, legacy: PathBuf) -> PathBuf {
    // 只在新库确实不存在时回退。两个目录共存时不混用，避免删除新字体后旧副本复现。
    if data != legacy
        && data
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        && legacy.is_dir()
    {
        legacy
    } else {
        data
    }
}

/// 返回可重建缓存的根目录。
pub fn cache_dir() -> Option<PathBuf> {
    Layer::Cache.dir()
}

/// 返回运行日志与崩溃记录的根目录。
pub fn logs_dir() -> Option<PathBuf> {
    Layer::Logs.dir()
}

/// 返回本机临时运行目录。
pub fn runtime_dir() -> Option<PathBuf> {
    Layer::Runtime.dir()
}

/// 返回工作区锁目录。旧变量直接指定最终目录，不再追加 locks。
pub fn locks_dir() -> Option<PathBuf> {
    storage_var("PLINTH_LOCK_DIR").or_else(|| runtime_dir().map(|dir| dir.join("locks")))
}

pub(crate) fn prepare_locks_dir(dir: &Path) -> std::io::Result<()> {
    // 在共享 /tmp 下先验证整个 plinth-<uid>，防止他人事先放入同名目录或链接。
    #[cfg(unix)]
    if storage_var("PLINTH_LOCK_DIR").is_none()
        && storage_var("PLINTH_RUNTIME_DIR").is_none()
        && let Some(runtime) = runtime_dir()
    {
        ensure_private_dir(&runtime)?;
    }
    ensure_private_dir(dir)
}

/// 编辑器的原件和草稿恢复副本。
pub const FILE_RECOVERY: &str = "file-recovery";
/// 同步发布前保留的原始字节。
pub const SYNC_RECOVERY: &str = "sync-recovery";
pub(crate) const SYNC_STATE: &str = "sync-state";
const BACKUPS: &str = "backups";
const DISCARDED: &str = "discarded-drafts";
const LOCAL_HISTORY: &str = "local-history";

/// 绑定和执行同步时都检查。允许便携版状态目录下无关的项目，拒绝私有目录、
/// 其子目录以及会把这些目录一起上传的上级。首次生成副本前也要解析已有祖先。
pub fn overlaps_private_state(root: &Path, state: &Path) -> bool {
    use crate::workspace::resolve_with_existing_ancestor;
    let workspace = crate::WorkspaceLayout::new(resolve_with_existing_ancestor(root));
    workspace.contains_path(state)
        || [
            FILE_RECOVERY,
            SYNC_RECOVERY,
            SYNC_STATE,
            BACKUPS,
            DISCARDED,
            LOCAL_HISTORY,
        ]
        .iter()
        .any(|name| {
            let dir = state.join(name);
            let private = resolve_with_existing_ancestor(&dir);
            root.starts_with(&dir)
                || workspace.root().starts_with(&private)
                || private.starts_with(workspace.root())
        })
}

/// 返回热退出备份目录。
pub fn backups_dir() -> Option<PathBuf> {
    state_dir().map(|dir| dir.join(BACKUPS))
}

/// 返回放弃草稿的恢复目录。
pub fn discarded_drafts_dir() -> Option<PathBuf> {
    state_dir().map(|dir| dir.join(DISCARDED))
}

/// 创建本机私有目录，并收紧已存在的目录。只对应用专用目录调用。
///
/// # Errors
///
/// 创建失败、Unix 目录归属不符或无法安全设置权限时返回错误。
pub fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, open};
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        // 通过目录句柄检查所有者并修改权限，避免跟随临时目录中预置的符号链接。
        let handle = std::fs::File::from(open(
            dir,
            OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let meta = handle.metadata()?;
        if meta.uid() != rustix::process::geteuid().as_raw() {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        if meta.mode() & 0o7777 != 0o700 {
            handle.set_permissions(std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
    #[cfg(not(unix))]
    plinth_backend::fs::create_dir_all(dir)
}

/// 创建或收紧本地日志目录。
///
/// # Errors
///
/// 无法创建或保护目录时返回错误。
pub fn ensure_logs_dir() -> std::io::Result<Option<PathBuf>> {
    let dir = logs_dir();
    if let Some(path) = &dir {
        ensure_private_dir(path)?;
    }
    Ok(dir)
}

/// 返回用户可安装主题的目录。
pub fn themes_dir() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("themes"))
}

/// 返回用户可安装扩展的目录。
pub fn extensions_dir() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("extensions"))
}

/// 返回扩展启用状态、授权快照与配置的文件路径。
pub fn extensions_state_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("extensions-state.json"))
}

/// 返回单文档本地版本历史快照的存放目录。
pub fn local_history_dir() -> Option<PathBuf> {
    state_dir().map(|dir| dir.join(LOCAL_HISTORY))
}

/// 规范化路径：解开符号链接、`.` 和 `..`，规则同 [`std::fs::canonicalize`]。
///
/// Windows 上 [`std::fs::canonicalize`] 返回带 `\\?\` 前缀的路径：该前缀显示出来不直观，其他程序
/// 可能不认。不需要该前缀也能表示时去掉它，规则见 `simplify_verbatim`。
///
/// # Errors
///
/// 路径不存在或无法读取时返回对应的 `std::io::Error`。
#[allow(
    clippy::disallowed_methods,
    reason = "reads local config files directly, outside the remote VFS"
)] // 唯一直接调用 `std::fs::canonicalize` 的地方
pub fn canonicalize(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    #[cfg(target_arch = "wasm32")]
    return Ok(plinth_backend::vfs::normalize_path(path.as_ref()));
    #[cfg(not(target_arch = "wasm32"))]
    {
        // 虚拟路径属于远端主机，不能交给本机文件系统解析。
        if plinth_backend::is_remote(path.as_ref()) {
            return Ok(path.as_ref().to_path_buf());
        }
        let path = std::fs::canonicalize(path)?;
        Ok(if cfg!(windows) {
            simplify_verbatim(path)
        } else {
            path
        })
    }
}

/// 返回文件或目录在本机文件系统上的实例标识（Unix 为 `dev:ino`，Windows 为卷序列号与文件索引）。
///
/// 同一卷内改名保持不变；重新创建同名目录或替换文件后会改变。不支持的平台或文件系统返回 `Ok(None)`。
///
/// # Errors
///
/// 路径不存在或无法读取元数据时返回对应的 `std::io::Error`。
pub fn instance_id(path: &Path) -> std::io::Result<Option<String>> {
    plinth_backend::local::instance_id(path)
}

/// 去掉 Windows 路径中不必要的 `\\?\` 前缀，见 [`canonicalize`]；去掉后含义可能改变时原样返回。
///
/// 网络路径换回 `\\服务器\共享`，盘符开头的路径去掉前缀；去掉后的路径不超过 `MAX_PATH`、各段不
/// 以点或空格结尾时才去掉。
#[cfg(not(target_arch = "wasm32"))]
fn simplify_verbatim(path: PathBuf) -> PathBuf {
    /// 不带 `\\?\` 前缀时路径的最大长度（`MAX_PATH`，含结尾的 NUL）。
    const MAX_PATH: usize = 260;
    let Some(text) = path.to_str() else {
        return path;
    };
    let plain = if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        let drive = rest.as_bytes();
        if drive.len() < 3
            || !drive[0].is_ascii_alphabetic()
            || drive[1] != b':'
            || drive[2] != b'\\'
        {
            return path;
        }
        rest.to_owned()
    } else {
        return path;
    };
    let awkward = plain
        .split('\\')
        .any(|part| part.ends_with('.') || part.ends_with(' '));
    if plain.len() >= MAX_PATH || awkward {
        return path;
    }
    PathBuf::from(plain)
}

/// 原子地写入 `path`：先写同目录下的临时文件并落盘，再改名覆盖，中途断电不会留下半截文件。
///
/// `path` 是符号链接时写到链接指向的文件，链接本身保留；文件已存在时新文件沿用原来的权限。
/// 目录不存在时先创建；失败时删除临时文件。
///
/// # Errors
///
/// 目录创建失败、临时文件写入或落盘失败、改名失败时返回对应的 `std::io::Error`。
pub(crate) fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    write_atomic_bytes(path, text.as_bytes())
}

/// Atomically replace a local data file, creating its parent directory if needed.
///
/// # Errors
/// Returns an I/O error if the temporary file or replacement cannot be written.
pub fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_bytes_if(path, bytes, || true).map(drop)
}

/// Prepare a temporary file, then only publish it if the caller still accepts the destination.
/// A rejected write removes the temporary file and returns `Ok(false)`.
///
/// # Errors
///
/// Returns an I/O error if the file cannot be prepared or replaced.
pub fn write_atomic_bytes_if(
    path: &Path,
    bytes: &[u8],
    accept: impl FnOnce() -> bool,
) -> std::io::Result<bool> {
    #[cfg(target_arch = "wasm32")]
    {
        let path = canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(dir) = path.parent() {
            plinth_backend::fs::create_dir_all(dir)?;
        }
        if !accept() {
            return Ok(false);
        }
        return plinth_backend::fs::write(&path, bytes).map(|()| true);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Write;

        let path = canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let dir = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        let name = path
            .file_name()
            .map_or(Cow::Borrowed("file"), |n| n.to_string_lossy());
        let existing = std::fs::metadata(&path).ok();
        if existing
            .as_ref()
            .is_some_and(|meta| meta.permissions().readonly())
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("file is read-only: {}", path.display()),
            ));
        }
        let (temp, mut file) = create_temporary(dir, &name, existing.is_some())?;
        let result = (|| {
            file.write_all(bytes)?;
            sync_file(&file)?;
            if let Some(metadata) = &existing {
                file.set_permissions(metadata.permissions())?;
            }
            drop(file);
            if !accept() {
                return Ok(false);
            }
            replace_file(&temp, &path)?;
            sync_dir(dir);
            Ok(true)
        })();
        if !matches!(result, Ok(true)) {
            let _ = std::fs::remove_file(&temp);
        }
        result
    }
}

#[cfg(test)]
mod tests;

//! 交给系统处理的操作：用默认应用打开文件，在文件管理器中显示文件，在外部终端中打开目录，
//! 以及把文件移到回收站。
//!
//! 各函数通过子进程或平台接口完成：子进程由后台线程回收，调用线程不等待其结束。

#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：读取本机的系统设置和已安装的程序"
)]

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 返回「显示文件所在位置」按钮上的文字（按当前界面语言）。
///
/// 文字随平台改变：macOS 上取自 `common-reveal-in-finder`，其他平台取自
/// `common-reveal-in-folder`。
pub fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        plinth_i18n::t!("common-reveal-in-finder")
    } else {
        plinth_i18n::t!("common-reveal-in-folder")
    }
}

/// 用系统为该类文件设置的默认应用打开 `path`。
///
/// # Errors
///
/// 无法启动系统的打开命令（`open`、`rundll32`、`xdg-open`）时返回 `io::Error`。
pub fn open_with_default_app(path: &Path) -> io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if cfg!(target_os = "macos") {
            spawn(Command::new("open").arg(path))
        } else if cfg!(windows) {
            // 不经过 `cmd /C start`：`cmd` 会解释参数中的 `&`、`|`、`%`，网址或文件名中的这些
            // 字符可以拼出另一条命令。`url.dll` 的 `FileProtocolHandler` 按默认应用打开网址和文件，
            // 参数原样交给它，不再经过任何解释。
            spawn(
                Command::new("rundll32.exe")
                    .arg("url.dll,FileProtocolHandler")
                    .arg(path),
            )
        } else {
            spawn(Command::new("xdg-open").arg(path))
        }
    }
}

/// Locate the installed macOS Typora bundle, including the newer edition.
///
/// 进程内缓存一次查询结果，避免每次打开工作区菜单时在主线程同步请求 Launch Services。
pub(crate) fn typora_app() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        static TYPORA: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
        TYPORA
            .get_or_init(|| {
                ["abnerworks.Typora", "io.appmakes.typora"]
                    .into_iter()
                    .find_map(crate::macos::application_path)
            })
            .clone()
    }
    #[cfg(not(target_os = "macos"))]
    None
}

/// 目录当前所属的同步提供方（本地路径或系统云盘客户端托管）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyncProvider {
    ICloud,
    OneDrive,
    Dropbox,
    GoogleDrive,
    Local,
}

impl SyncProvider {
    /// 是否由操作系统的云盘客户端托管；为真时禁止叠加内置后台同步。
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn is_system_managed(self) -> bool {
        !matches!(self, Self::Local)
    }

    /// 在设置页「常用文件夹与同步」列表显示的来源标签。
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ICloud => plinth_i18n::t!("settings-sync-provider-icloud"),
            Self::OneDrive => plinth_i18n::t!("settings-sync-provider-onedrive"),
            Self::Dropbox => plinth_i18n::t!("settings-sync-provider-dropbox"),
            Self::GoogleDrive => plinth_i18n::t!("settings-sync-provider-google-drive"),
            Self::Local => plinth_i18n::t!("settings-sync-provider-local"),
        }
    }
}

/// macOS stores iCloud Drive and app containers under the user's Library/Mobile Documents.
pub(crate) fn is_icloud_folder(path: &Path) -> bool {
    if cfg!(target_os = "macos")
        && path
            .ancestors()
            .any(|dir| dir.ends_with("Library/Mobile Documents"))
    {
        return true;
    }
    if cfg!(windows) {
        return path.components().any(|comp| {
            let text = comp.as_os_str().to_string_lossy();
            text.eq_ignore_ascii_case("iCloudDrive") || text.eq_ignore_ascii_case("iCloud Drive")
        });
    }
    false
}

/// 根据本地路径推断目录是否处于常见系统云盘客户端托管之下。
pub(crate) fn detect_sync_provider(path: &Path) -> SyncProvider {
    if is_icloud_folder(path) {
        return SyncProvider::ICloud;
    }
    for comp in path.components() {
        let seg = comp.as_os_str().to_string_lossy();
        let lower = seg.to_ascii_lowercase();
        if lower == "onedrive" || lower.starts_with("onedrive - ") || lower.starts_with("onedrive-")
        {
            return SyncProvider::OneDrive;
        }
        if lower == "dropbox" || lower.starts_with("dropbox-") || lower.starts_with("dropbox (") {
            return SyncProvider::Dropbox;
        }
        if lower == "google drive"
            || lower == "googledrive"
            || lower.starts_with("googledrive-")
            || lower.starts_with("google drive - ")
        {
            return SyncProvider::GoogleDrive;
        }
    }
    SyncProvider::Local
}

/// 返回本机已登录且可访问的标准 iCloud 云盘根目录。
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn icloud_drive_root() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        // 未来具备自有 Apple Developer 账号并随包提供匹配的 Provisioning Profile 时，
        // 可在此优先探测专属 iCloud Ubiquity Container（`iCloud.<bundle-id>/Documents`），
        // 不可用时自动回退至标准 iCloud 云盘目录。
        let home = std::env::var_os("HOME")?;
        let root = PathBuf::from(home).join("Library/Mobile Documents/com~apple~CloudDocs");
        root.is_dir().then_some(root)
    }
    #[cfg(windows)]
    {
        let home = std::env::var_os("USERPROFILE")?;
        let root = PathBuf::from(home).join("iCloudDrive");
        root.is_dir().then_some(root)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        None
    }
}

/// 本机 iCloud 快捷目录来源类型（已签名专属图标容器 或 无签名回退标准云盘）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(any(target_arch = "wasm32", test), allow(dead_code))]
pub(crate) enum IcloudFolderKind {
    /// Apple Developer ID + iCloud Entitlements 专属图标容器 (`iCloud.<bundle-id>/Documents`)。
    #[cfg(target_os = "macos")]
    UbiquityContainer,
    /// 无签名 / ad-hoc 构建下的标准 iCloud 云盘 `Plinth` 目录。
    StandardDrive,
}

/// 优先探测 macOS 专属 iCloud Ubiquity Container；未签名或无容器权限时平滑回退至标准 iCloud Drive `Plinth`。
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn resolve_icloud_folder() -> Option<(PathBuf, IcloudFolderKind)> {
    #[cfg(all(target_os = "macos", not(test)))]
    if let Some(container_docs) = crate::macos::ubiquity_documents_dir() {
        return Some((container_docs, IcloudFolderKind::UbiquityContainer));
    }
    icloud_drive_root().map(|root| (root.join("Plinth"), IcloudFolderKind::StandardDrive))
}

/// 返回本机一键创建或接入的标准 iCloud `Plinth` 工作区路径（专属容器可用时自动升级）。
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn default_icloud_folder() -> Option<PathBuf> {
    resolve_icloud_folder().map(|(path, _)| path)
}

/// 返回当前用户的主目录：Unix 取 `HOME`，Windows 优先取 `USERPROFILE`（其次 `HOME`）。
pub(crate) fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE")
        .filter(|h| !h.is_empty())
        .or_else(|| std::env::var_os("HOME").filter(|h| !h.is_empty()));
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty());
    home.map(PathBuf::from)
}

/// 将用户主目录前缀缩写为 `~`，便于在设置列表展示简洁路径。
pub(crate) fn abbreviate_home(path: &Path) -> String {
    if let Some(home) = home_dir()
        && let Ok(rel) = path.strip_prefix(&home)
    {
        if rel.as_os_str().is_empty() {
            return "~".to_owned();
        }
        let rel = rel.display().to_string();
        #[cfg(windows)]
        let rel = rel.replace('\\', "/");
        return format!("~/{rel}");
    }
    path.display().to_string()
}

pub(crate) fn is_dataless(metadata: &std::fs::Metadata) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    return plinth_backend::is_cloud_placeholder(metadata);
    #[cfg(target_arch = "wasm32")]
    {
        let _ = metadata;
        false
    }
}

/// Open a local workspace in the Typora bundle shown in the menu.
pub(crate) fn open_in_typora(root: &Path, application: &Path) -> io::Result<()> {
    if cfg!(target_os = "macos") {
        spawn(
            Command::new("/usr/bin/open")
                .arg("-a")
                .arg(application)
                .arg(root),
        )
    } else {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

/// 用默认浏览器打开本地网页 `path`。
///
/// macOS 上交给系统中负责打开 `https` 链接的应用，因为 `.html` 文件的默认应用可能是编辑器；
/// 其他平台上 `.html` 的默认应用通常是浏览器，因此按默认应用打开。
///
/// # Errors
///
/// 无法启动系统的打开命令时返回 `io::Error`。
pub fn open_in_browser(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    if let Some(browser) = crate::macos::default_browser() {
        return spawn(Command::new("open").arg("-a").arg(browser).arg(path));
    }
    open_with_default_app(path)
}

/// 可以交给系统打开的链接协议。
///
/// 链接来自文档和终端中程序的输出，不可信，显示的文字也可以与实际地址不同。交给系统打开时，
/// `file:` 会运行 `.app`、`.command`，`smb:` 会挂载远程目录，其他协议会启动注册了该协议的
/// 应用。因此只放行网页和邮件，本地文件由调用方在编辑区中打开。
const URL_SCHEMES: &[&str] = &["http", "https", "mailto"];

/// 链接 `url` 的协议是否在 [`URL_SCHEMES`] 中（不区分大小写）。
pub fn openable_url(url: &str) -> bool {
    url.split_once(':')
        .is_some_and(|(scheme, _)| URL_SCHEMES.iter().any(|s| s.eq_ignore_ascii_case(scheme)))
}

#[cfg(target_arch = "wasm32")]
static PENDING_OPEN_URLS: std::sync::Mutex<std::collections::VecDeque<String>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

/// 取出一条待由浏览器宿主打开的外部链接。
#[cfg(target_arch = "wasm32")]
pub(crate) fn take_open_url() -> Option<String> {
    PENDING_OPEN_URLS
        .lock()
        .ok()
        .and_then(|mut q| q.pop_front())
}

/// 用系统的默认应用打开链接 `url`，只打开 [`URL_SCHEMES`] 中的协议。
///
/// # Errors
///
/// - 协议不在 [`URL_SCHEMES`] 中时返回 `io::ErrorKind::PermissionDenied`。
/// - 无法启动系统的打开命令时返回 `io::Error`。
pub fn open_url(url: &str) -> io::Result<()> {
    if !openable_url(url) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            plinth_i18n::t!("common-link-scheme-not-allowed"),
        ));
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Ok(mut queue) = PENDING_OPEN_URLS.lock() {
            queue.push_back(url.to_owned());
        }
        return Ok(());
    }
    #[cfg(not(target_arch = "wasm32"))]
    open_with_default_app(Path::new(url))
}

/// 把文件或目录移到废纸篓（回收站）。
///
/// macOS 和 Windows 上交给系统；其他 Unix 平台按 freedesktop.org 的 Trash 规范写入回收站，与
/// 文件管理器共用同一个回收站。
///
/// # Errors
///
/// 系统拒绝移动、用户取消、`path` 无法转换时返回 `io::Error`；平台没有回收站时返回
/// `io::ErrorKind::Unsupported`。
pub fn move_to_trash(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        crate::macos::move_to_trash(path)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        crate::trash::move_to_trash(path).map(|_| ())
    }

    #[cfg(windows)]
    {
        crate::windows::move_to_recycle_bin(path)
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            plinth_i18n::t!("common-trash-unsupported"),
        ))
    }
}

/// 在文件管理器中显示并选中 `path`。
///
/// macOS 以外的 Unix 平台上经 D-Bus 的 `org.freedesktop.FileManager1` 接口请桌面的文件管理器
/// 选中它；没有该服务时只打开所在的目录。`path` 不存在时打开其父目录。
///
/// # Errors
///
/// 无法启动系统的文件管理器命令时返回 `io::Error`；D-Bus 的调用在后台进行，不报告错误。
pub fn reveal_in_file_manager(path: &Path) -> io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = path;
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !path.exists() {
            let folder = path.parent().unwrap_or(path);
            return open_with_default_app(folder);
        }

        if cfg!(target_os = "macos") {
            spawn(Command::new("open").arg("-R").arg(path))
        } else if cfg!(windows) {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                spawn(Command::new("explorer").raw_arg(explorer_select(path)))
            }
            #[cfg(not(windows))]
            Ok(())
        } else {
            #[cfg(all(unix, not(target_os = "macos")))]
            if !cfg!(test) {
                let path = std::path::absolute(path)?;
                std::thread::spawn(move || {
                    if show_items(&path).is_err() {
                        let folder = path.parent().unwrap_or(&path);
                        if let Err(e) = spawn(Command::new("xdg-open").arg(folder)) {
                            eprintln!("plinth: 无法打开文件管理器：{e}");
                        }
                    }
                });
                return Ok(());
            }
            let folder = path.parent().unwrap_or(path);
            spawn(Command::new("xdg-open").arg(folder))
        }
    }
}

/// 返回让资源管理器选中 `path` 的命令行参数，原样传给 `explorer`。
///
/// 引号只包含路径：整个参数加引号时 `explorer` 无法解析，会改为打开默认的目录。
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn explorer_select(path: &Path) -> std::ffi::OsString {
    let mut select = std::ffi::OsString::from("/select,\"");
    select.push(path);
    select.push("\"");
    select
}

/// 请桌面的文件管理器打开 `path` 所在的目录并选中 `path`（接口方法 `ShowItems`）。
#[cfg(all(unix, not(target_os = "macos")))]
fn show_items(path: &Path) -> zbus::Result<()> {
    let connection = zbus::blocking::Connection::session()?;
    let uri = format!("file://{}", crate::trash::encode_path(path));
    connection.call_method(
        Some("org.freedesktop.FileManager1"),
        "/org/freedesktop/FileManager1",
        Some("org.freedesktop.FileManager1"),
        "ShowItems",
        &(vec![uri.as_str()], ""),
    )?;
    Ok(())
}

/// 未指定终端程序时依次尝试的终端程序名。
///
/// 顺序即优先级：先是发行版设置的默认终端（Debian 系的替代项），再是各桌面环境自带的，
/// 最后是 X 自带的。取第一个在环境变量 `PATH` 的目录中存在可执行文件的项；数量由这些候选项
/// 决定。
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const TERMINALS: [&str; 6] = [
    "x-terminal-emulator",
    "gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "mate-terminal",
    "xterm",
];

/// 在外部终端中打开 `dir`。
///
/// `app` 是配置中指定的终端程序。未指定时 macOS 用系统自带的终端应用，Windows 用 `cmd.exe`，
/// 其他平台用环境变量 `$TERMINAL`，未设置时用 [`TERMINALS`] 中第一个已安装的。
///
/// # Errors
///
/// 无法启动终端程序时返回 `io::Error`。
pub fn open_terminal(dir: &Path, app: Option<&str>) -> io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (dir, app);
        return Err(io::Error::from(io::ErrorKind::Unsupported));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if cfg!(target_os = "macos") {
            // `open -a` 按应用名或应用路径（例如 `/Applications/…`）查找应用，并把 `dir` 作为待打开的
            // 文档交给它；终端类应用据此在该目录下新建窗口。
            let app = app.unwrap_or("Terminal");
            spawn(Command::new("open").args(["-a", app]).arg(dir))
        } else if cfg!(windows) {
            // 直接启动终端程序并分配新控制台窗口，避免经由 `cmd /C start` 被 shell 元字符注入。
            let exe = app
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("cmd.exe");
            let mut command = Command::new(exe);
            command.current_dir(dir);
            // `0x0000_0010` 是 `CREATE_NEW_CONSOLE`，为启动的终端分配独立的控制台窗口。
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0000_0010);
            spawn(&mut command)
        } else {
            let non_empty = |s: &str| {
                let s = s.trim();
                (!s.is_empty()).then(|| s.to_owned())
            };
            let app = app
                .and_then(non_empty)
                .or_else(|| std::env::var("TERMINAL").ok().and_then(|v| non_empty(&v)))
                .or_else(|| {
                    let path = std::env::var_os("PATH")?;
                    TERMINALS
                        .into_iter()
                        .find(|name| std::env::split_paths(&path).any(|d| d.join(name).is_file()))
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| TERMINALS[0].to_owned());
            spawn(Command::new(app).current_dir(dir))
        }
    }
}

/// 启动子进程，并在后台线程中等待其结束，避免留下僵尸进程。
///
/// 测试中不实际启动：测试会模拟按键和菜单操作，真实启动会弹出文件管理器、浏览器或终端的窗口。
#[cfg(not(target_arch = "wasm32"))]
fn spawn(command: &mut Command) -> io::Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    let mut child = command.spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn spawn(_command: &mut Command) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// 返回当前本地时间：年、月、日、时、分、秒。
#[cfg(unix)]
pub fn local_time() -> (i32, i32, i32, i32, i32, i32) {
    let now = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    local_time_from_secs(now)
}

/// 将 Unix 秒时间戳换算为本地时间：年、月、日、时、分、秒。
#[cfg(unix)]
#[allow(unsafe_code)] // localtime_r
pub fn local_time_from_secs(secs: i64) -> (i32, i32, i32, i32, i32, i32) {
    #[allow(
        irrefutable_let_patterns,
        reason = "time_t may be narrower than i64 on 32-bit unix"
    )]
    let Ok(now) = libc::time_t::try_from(secs) else {
        return civil_from_unix_secs(secs);
    };
    let mut tm = std::mem::MaybeUninit::<libc::tm>::zeroed();
    // SAFETY: `localtime_r` 只读 `now`、只写传入的结构体，失败时返回空指针。
    if unsafe { libc::localtime_r(&now, tm.as_mut_ptr()).is_null() } {
        return (1970, 1, 1, 0, 0, 0);
    }
    // SAFETY: 调用成功时结构体已初始化。
    let tm = unsafe { tm.assume_init() };
    let (y, mo) = (tm.tm_year + 1900, tm.tm_mon + 1);
    (y, mo, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// 返回当前本地时间：年、月、日、时、分、秒。
#[cfg(windows)]
#[allow(unsafe_code)] // GetLocalTime
pub fn local_time() -> (i32, i32, i32, i32, i32, i32) {
    let mut t = std::mem::MaybeUninit::zeroed();
    // SAFETY: `GetLocalTime` 只写传入的结构体，不会失败。
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(t.as_mut_ptr()) };
    // SAFETY: 调用后结构体已初始化。
    let t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { t.assume_init() };
    let field = i32::from;
    let (y, mo, d) = (field(t.wYear), field(t.wMonth), field(t.wDay));
    (y, mo, d, field(t.wHour), field(t.wMinute), field(t.wSecond))
}

/// 将 Unix 秒时间戳换算为本地时间：年、月、日、时、分、秒。
#[cfg(windows)]
pub fn local_time_from_secs(secs: i64) -> (i32, i32, i32, i32, i32, i32) {
    let now_utc = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let local_as_unix = unix_secs_from_civil(local_time());
    let offset = ((local_as_unix - now_utc + 30).div_euclid(60)) * 60;
    civil_from_unix_secs(secs.saturating_add(offset))
}

/// 返回当前日期时间：年、月、日、时、分、秒（`wasm32` 使用 UTC）。
#[cfg(target_arch = "wasm32")]
pub fn local_time() -> (i32, i32, i32, i32, i32, i32) {
    let secs = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    local_time_from_secs(secs)
}

/// 将 Unix 秒时间戳换算为日期时间：年、月、日、时、分、秒（`wasm32` 使用 UTC）。
#[cfg(target_arch = "wasm32")]
pub fn local_time_from_secs(secs: i64) -> (i32, i32, i32, i32, i32, i32) {
    civil_from_unix_secs(secs)
}

fn civil_from_unix_secs(secs: i64) -> (i32, i32, i32, i32, i32, i32) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = (rem / 3600) as i32;
    let min = ((rem % 3600) / 60) as i32;
    let sec = (rem % 60) as i32;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let mut year = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as i32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as i32;
    if month <= 2 {
        year += 1;
    }
    (year as i32, month, day, hour, min, sec)
}

#[cfg(windows)]
fn unix_secs_from_civil((year, month, day, hour, min, sec): (i32, i32, i32, i32, i32, i32)) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * 86_400 + i64::from(hour) * 3600 + i64::from(min) * 60 + i64::from(sec)
}

#[cfg(test)]
mod tests;

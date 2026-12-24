//! Windows 上按系统默认文件管理器打开目录或定位文件。
//!
//! 除系统自带的资源管理器外，也尊重用户设置的第三方默认文件管理器（如 Directory Opus、
//! Total Commander、`OneCommander`、`XYplorer`、File Pilot、Files 等）：
//! - 在独立后台线程（并发上限 4，避免异常壳扩展拖慢时线程堆积）中完成路径规范化、
//!   存在性检查、注册表探测与进程启动，界面线程不做任何同步磁盘或 Shell 调用；
//! - 调用 `ShellExecuteExW` 时设置 `SEE_MASK_FLAG_NO_UI`（屏蔽会阻塞后台线程的模态弹窗）
//!   且不设置 `SEE_MASK_NOASYNC`（避免无消息泵的 STA 线程发生 COM/DDE 死锁），`lpVerb` 传空指针
//!   以触发系统当前激活的默认动词（例如 Directory Opus 注册的 `openindopus`）；
//! - 定位文件时读取 `HKEY_CLASSES_ROOT` 中的 `Directory\shell` 与 `Folder\shell` 注册项，
//!   仅在默认处理器确实是系统资源管理器时调用 `explorer /select,`，对已知第三方管理器使用
//!   其定位参数，对其他第三方管理器改为通过 `ShellExecuteExW` 打开父目录，避免跳回系统资源管理器。

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, KEY_READ, REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows_sys::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// 系统自带资源管理器的 `IExecuteCommand` COM 类标识（`CLSID_ExecuteFolder`）。
const EXPLORER_EXECUTE_CLSID: &str = "{11dbb47c-a525-400b-9e80-a54615a090c0}";

/// 同时允许运行的文件管理器后台线程上限，防止第三方壳扩展卡死时无限堆积线程。
const MAX_ACTIVE_WORKERS: usize = 4;

static ACTIVE_WORKERS: AtomicUsize = AtomicUsize::new(0);

/// 后台线程并发槽位守卫，离开作用域（含 panic）时自动归还计数。
struct WorkerSlot(&'static AtomicUsize);

impl WorkerSlot {
    fn try_acquire(counter: &'static AtomicUsize, limit: usize) -> Option<Self> {
        let mut current = counter.load(Ordering::Acquire);
        while current < limit {
            match counter.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self(counter)),
                Err(actual) => current = actual,
            }
        }
        None
    }
}

impl Drop for WorkerSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

/// 后台线程的 STA COM 守卫，离开作用域时自动反初始化。
struct ComStaGuard {
    initialized: bool,
}

impl ComStaGuard {
    #[allow(unsafe_code, reason = "calls native Windows FFI")] // CoInitializeEx
    fn enter() -> Self {
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
        };
        // SAFETY: 在新建的后台线程中初始化单线程单元（STA）COM，成功后在 `Drop` 中配对调用
        // `CoUninitialize`。
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self {
            initialized: hr.is_ok(),
        }
    }
}

impl Drop for ComStaGuard {
    #[allow(unsafe_code, reason = "calls native Windows FFI")] // CoUninitialize
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: 与 `enter` 中成功的 `CoInitializeEx` 配对。
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

/// 打开的注册表键句柄，离开作用域时自动关闭。
struct RegKey(HKEY);

impl Drop for RegKey {
    #[allow(unsafe_code, reason = "calls native Windows FFI")] // RegCloseKey
    fn drop(&mut self) {
        // SAFETY: `self.0` 由 `RegOpenKeyExW` 成功返回，只在 `Drop` 中关闭一次。
        unsafe { RegCloseKey(self.0) };
    }
}

/// 识别出的 Windows 默认文件管理器类型。
#[derive(Debug, Clone, PartialEq, Eq)]
enum DefaultFileManager {
    Explorer,
    DirectoryOpus(PathBuf),
    TotalCommander(PathBuf),
    OneCommander(PathBuf),
    XYplorer(PathBuf),
    FilePilot(PathBuf),
    Other,
}

/// 在系统默认应用或默认文件管理器中打开本地路径 `path`（全部 I/O 在后台线程中执行）。
///
/// 目录通过 `ShellExecuteExW` 按默认动词打开；普通文件交给 `rundll32.exe url.dll,FileProtocolHandler`。
///
/// # Errors
///
/// 后台并发线程已满或无法创建后台线程时返回 `io::Error`。
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: checks whether a local path exists or is a directory"
)]
pub fn open_path_in_default_app(path: &Path) -> io::Result<()> {
    let path = path.to_path_buf();
    spawn_worker(move || {
        let normalized = normalize_path_for_shell(&path);
        if normalized.is_dir() {
            let _com = ComStaGuard::enter();
            open_folder_blocking(&normalized);
        } else if let Err(err) = spawn_detached(
            Command::new("rundll32.exe")
                .arg("url.dll,FileProtocolHandler")
                .arg(&normalized),
        ) {
            eprintln!("plinth: 无法打开 {}: {err}", normalized.display());
        }
    })
}

/// 在系统默认文件管理器中显示并选中 `path`（全部 I/O 在后台线程中执行）。
///
/// 若 `path` 不存在则打开其父目录；若 `path` 是目录则直接打开该目录；若 `path` 是文件则按
/// 当前默认文件管理器选择定位方式。
///
/// # Errors
///
/// 后台并发线程已满或无法创建后台线程时返回 `io::Error`。
pub fn reveal_in_file_manager(path: &Path) -> io::Result<()> {
    let path = path.to_path_buf();
    spawn_worker(move || {
        let normalized = normalize_path_for_shell(&path);
        let _com = ComStaGuard::enter();
        reveal_blocking(&normalized);
    })
}

fn spawn_worker(task: impl FnOnce() + Send + 'static) -> io::Result<()> {
    if cfg!(test) {
        return Ok(());
    }
    let Some(slot) = WorkerSlot::try_acquire(&ACTIVE_WORKERS, MAX_ACTIVE_WORKERS) else {
        return Err(io::Error::from(io::ErrorKind::WouldBlock));
    };
    std::thread::Builder::new()
        .name("plinth-file-manager".to_owned())
        .spawn(move || {
            let _slot = slot;
            if let Err(err) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task)) {
                eprintln!("plinth: 打开文件管理器后台线程异常：{err:?}");
            }
        })?;
    Ok(())
}

/// 以完全分离的方式启动子进程：断开标准输入/输出/错误句柄且不等待其退出。
fn spawn_detached(command: &mut Command) -> io::Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

fn normalize_path_for_shell(path: &Path) -> PathBuf {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    strip_shell_path_prefix(&abs.to_string_lossy())
}

/// 去掉 Windows 扩展长度前缀（`\\?\`、`\\?\UNC\`）并把 `/` 统一为 `\`。
fn strip_shell_path_prefix(raw: &str) -> PathBuf {
    let trimmed = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.to_owned()
    };
    PathBuf::from(trimmed.replace('/', r"\"))
}

/// 通过 `ShellExecuteExW` 按默认动词打开 `path`。
///
/// - `lpVerb` 必须传空指针：不能传 `"open"`，因为 Directory Opus 等管理器会把
///   `Folder\shell` 的默认值设为自定义动词（如 `openindopus`），而保留 `Folder\shell\open`
///   指向系统资源管理器。
/// - 仅设置 `SEE_MASK_FLAG_NO_UI` 以屏蔽会卡住后台线程并阻断回退的错误弹窗；刻意不设置
///   `SEE_MASK_NOASYNC`，以免无消息泵的 STA 线程在 DDE/跨单元等待中死锁。
#[allow(unsafe_code, reason = "calls native Windows FFI")] // ShellExecuteExW
fn shell_open_default(path: &Path) -> bool {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `SHELLEXECUTEINFOW` 只含整数与指针字段，全零是有效初值。
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpVerb = std::ptr::null();
    info.lpFile = wide.as_ptr();
    info.nShow = SW_SHOWNORMAL;
    // SAFETY: `info` 已按大小填写，`wide` 以 NUL 结尾且在调用期间有效，其余指针为空。
    unsafe { ShellExecuteExW(&mut info) != 0 }
}

fn open_folder_blocking(dir: &Path) {
    if shell_open_default(dir) {
        return;
    }
    if let Err(err) = spawn_detached(Command::new("explorer").arg(dir)) {
        eprintln!("plinth: 无法打开目录 {}: {err}", dir.display());
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "local-only: checks whether a local path exists or is a directory"
)]
fn reveal_blocking(normalized: &Path) {
    if !normalized.exists() {
        let folder = normalized.parent().unwrap_or(normalized);
        open_folder_blocking(folder);
        return;
    }
    if normalized.is_dir() {
        open_folder_blocking(normalized);
        return;
    }
    let parent = normalized.parent().unwrap_or(normalized);
    let spawned = match detect_default_file_manager() {
        DefaultFileManager::Explorer => {
            match spawn_detached(Command::new("explorer").raw_arg(explorer_select(normalized))) {
                Ok(()) => return,
                Err(err) => {
                    eprintln!(
                        "plinth: explorer /select 定位文件失败 {}: {err}",
                        normalized.display()
                    );
                    open_folder_blocking(parent);
                    return;
                }
            }
        }
        DefaultFileManager::DirectoryOpus(exe) => spawn_detached(
            Command::new(exe)
                .args(["/acmd", "Go"])
                .arg(normalized)
                .arg("NEWTAB=findexisting,tofront"),
        ),
        DefaultFileManager::TotalCommander(exe) => spawn_detached(
            Command::new(exe)
                .args(["/O", "/T", "/A"])
                .raw_arg(totalcmd_select_arg(normalized)),
        ),
        DefaultFileManager::OneCommander(exe)
        | DefaultFileManager::XYplorer(exe)
        | DefaultFileManager::FilePilot(exe) => spawn_detached(Command::new(exe).arg(normalized)),
        DefaultFileManager::Other => {
            reveal_third_party_fallback(normalized, parent);
            return;
        }
    };
    if let Err(err) = spawned {
        eprintln!(
            "plinth: 第三方文件管理器定位文件失败 {}: {err}",
            normalized.display()
        );
        reveal_third_party_fallback(normalized, parent);
    }
}

fn reveal_third_party_fallback(file: &Path, parent: &Path) {
    if shell_open_default(parent) {
        return;
    }
    if let Err(err) = spawn_detached(Command::new("explorer").raw_arg(explorer_select(file))) {
        eprintln!("plinth: 无法显示文件 {}: {err}", file.display());
    }
}

/// 返回让资源管理器选中 `path` 的命令行参数，原样传给 `explorer`。
///
/// 引号只包含路径：整个参数加引号时 `explorer` 无法解析，会改为打开默认的目录。
fn explorer_select(path: &Path) -> OsString {
    let mut select = OsString::from("/select,\"");
    select.push(path);
    select.push("\"");
    select
}

/// 构造传给 `TOTALCMD64.EXE` / `TOTALCMD.EXE` 的 `/L="<path>"` 参数。
fn totalcmd_select_arg(path: &Path) -> OsString {
    let mut arg = OsString::from("/L=\"");
    arg.push(path);
    arg.push("\"");
    arg
}

fn detect_default_file_manager() -> DefaultFileManager {
    if let Some(verb) = read_hkcr_string(r"Directory\shell", None)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
    {
        let key = format!(r"Directory\shell\{verb}\command");
        let cmd = read_hkcr_string(&key, None);
        let delegate = read_hkcr_string(&key, Some("DelegateExecute"));
        return classify_handler(&verb, cmd.as_deref(), delegate.as_deref());
    }
    if let Some(verb) = read_hkcr_string(r"Folder\shell", None)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
    {
        let key = format!(r"Folder\shell\{verb}\command");
        let cmd = read_hkcr_string(&key, None);
        let delegate = read_hkcr_string(&key, Some("DelegateExecute"));
        return classify_handler(&verb, cmd.as_deref(), delegate.as_deref());
    }
    let dir_cmd = read_hkcr_string(r"Directory\shell\open\command", None);
    let dir_delegate = read_hkcr_string(r"Directory\shell\open\command", Some("DelegateExecute"));
    if dir_cmd.is_some() || dir_delegate.is_some() {
        return classify_handler("open", dir_cmd.as_deref(), dir_delegate.as_deref());
    }
    let folder_cmd = read_hkcr_string(r"Folder\shell\open\command", None);
    let folder_delegate = read_hkcr_string(r"Folder\shell\open\command", Some("DelegateExecute"));
    if folder_cmd.is_some() || folder_delegate.is_some() {
        return classify_handler("open", folder_cmd.as_deref(), folder_delegate.as_deref());
    }
    DefaultFileManager::Explorer
}

fn classify_handler(
    verb: &str,
    command: Option<&str>,
    delegate_execute: Option<&str>,
) -> DefaultFileManager {
    let exe = command.and_then(parse_command_executable);
    let exe_name = exe
        .and_then(|p| Path::new(p).file_name())
        .map(|n| n.to_string_lossy().to_ascii_lowercase());

    if let (Some(exe_path), Some(name)) = (exe, exe_name.as_deref()) {
        match name {
            "dopusrt.exe" => return DefaultFileManager::DirectoryOpus(PathBuf::from(exe_path)),
            "dopus.exe" => {
                return DefaultFileManager::DirectoryOpus(
                    Path::new(exe_path).with_file_name("dopusrt.exe"),
                );
            }
            "totalcmd64.exe" | "totalcmd.exe" => {
                return DefaultFileManager::TotalCommander(PathBuf::from(exe_path));
            }
            "onecommander.exe" => return DefaultFileManager::OneCommander(PathBuf::from(exe_path)),
            "xyplorer.exe" => return DefaultFileManager::XYplorer(PathBuf::from(exe_path)),
            "fpilot.exe" => return DefaultFileManager::FilePilot(PathBuf::from(exe_path)),
            _ => {}
        }
    }

    let is_stock_verb = verb.eq_ignore_ascii_case("open") || verb.eq_ignore_ascii_case("explore");
    let is_stock_delegate = delegate_execute.is_none_or(|d| {
        let trimmed = d.trim();
        trimmed.is_empty() || trimmed.eq_ignore_ascii_case(EXPLORER_EXECUTE_CLSID)
    });
    let is_stock_exe = exe_name.as_deref().is_none_or(|n| n == "explorer.exe");

    if is_stock_verb && is_stock_delegate && is_stock_exe {
        DefaultFileManager::Explorer
    } else {
        DefaultFileManager::Other
    }
}

/// 从注册表命令行字符串中提取可执行文件路径。
fn parse_command_executable(cmd: &str) -> Option<&str> {
    let trimmed = cmd.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let exe = &rest[..end];
        return (!exe.is_empty()).then_some(exe);
    }
    let lower = trimmed.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find(".exe") {
        let end = search_from + rel + 4;
        let at_boundary = lower[end..]
            .chars()
            .next()
            .is_none_or(|c| c.is_ascii_whitespace());
        if at_boundary {
            return Some(&trimmed[..end]);
        }
        search_from = end;
    }
    trimmed.split_whitespace().next()
}

/// 展开字符串中的 `%VAR%` 环境变量占位符；未定义的变量和孤立 `%` 保持原样。
fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        let Some(end) = after_start.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = &after_start[..end];
        if !name.is_empty()
            && let Ok(val) = std::env::var(name)
        {
            out.push_str(&val);
        } else {
            out.push('%');
            out.push_str(name);
            out.push('%');
        }
        rest = &after_start[end + 1..];
    }
    out.push_str(rest);
    out
}

#[allow(unsafe_code, reason = "calls native Windows FFI")] // RegOpenKeyExW、RegQueryValueExW
fn read_hkcr_string(subkey: &str, value_name: Option<&str>) -> Option<String> {
    let subkey_w: Vec<u16> = subkey.encode_utf16().chain([0]).collect();
    let mut hkey: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey_w` 以 NUL 结尾；成功打开后立即交由 `RegKey` 管理并在退出作用域时关闭。
    let status =
        unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != 0 || hkey.is_null() {
        return None;
    }
    let key = RegKey(hkey);

    let name_w: Option<Vec<u16>> = value_name.map(|n| n.encode_utf16().chain([0]).collect());
    let name_ptr = name_w.as_ref().map_or(std::ptr::null(), Vec::as_ptr);

    let mut value_type: u32 = 0;
    let mut byte_len: u32 = 0;
    // SAFETY: 首次调用传空缓冲指针以查询所需字节数和值类型。
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            name_ptr,
            std::ptr::null(),
            &mut value_type,
            std::ptr::null_mut(),
            &mut byte_len,
        )
    };
    if status != 0 || (value_type != REG_SZ && value_type != REG_EXPAND_SZ) {
        return None;
    }

    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2).max(1)];
    let mut actual_bytes = (buf.len() * 2) as u32;
    // SAFETY: `buf` 至少有 `actual_bytes` 字节可写空间，指针在调用期间有效。
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            name_ptr,
            std::ptr::null(),
            &mut value_type,
            buf.as_mut_ptr().cast(),
            &mut actual_bytes,
        )
    };
    if status != 0 || (value_type != REG_SZ && value_type != REG_EXPAND_SZ) {
        return None;
    }

    let u16_len = (actual_bytes as usize) / 2;
    let mut slice = &buf[..u16_len.min(buf.len())];
    while let Some(&0) = slice.last() {
        slice = &slice[..slice.len() - 1];
    }
    let text = String::from_utf16_lossy(slice);
    if value_type == REG_EXPAND_SZ {
        Some(expand_env_vars(&text))
    } else {
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_shell_path_prefix_normalizes_verbatim_and_slashes() {
        assert_eq!(
            strip_shell_path_prefix(r"\\?\C:\Users\demo/.agents\skills"),
            PathBuf::from(r"C:\Users\demo\.agents\skills")
        );
        assert_eq!(
            strip_shell_path_prefix(r"\\?\UNC\server\share/dir"),
            PathBuf::from(r"\\server\share\dir")
        );
        assert_eq!(
            strip_shell_path_prefix(r"D:/foo/bar"),
            PathBuf::from(r"D:\foo\bar")
        );
    }

    #[test]
    fn expand_env_vars_expands_known_and_keeps_unknown_or_lone_percent() {
        let var_name = "PATH";
        let expected_path = std::env::var(var_name).unwrap_or_default();
        assert_eq!(
            expand_env_vars(r"prefix\%PATH%\suffix"),
            format!(r"prefix\{expected_path}\suffix")
        );
        assert_eq!(
            expand_env_vars(r"%PLINTH_DEFINITELY_MISSING_VAR_12345%\bin"),
            r"%PLINTH_DEFINITELY_MISSING_VAR_12345%\bin"
        );
        assert_eq!(expand_env_vars("100% done"), "100% done");
    }

    #[test]
    fn parse_command_executable_handles_quoted_and_unquoted_paths() {
        assert_eq!(
            parse_command_executable(
                r#""C:\Program Files\GPSoftware\Directory Opus\dopusrt.exe" /nodde /idlist,%I,%L"#
            ),
            Some(r"C:\Program Files\GPSoftware\Directory Opus\dopusrt.exe")
        );
        assert_eq!(
            parse_command_executable(r"C:\Tools\FPilot.exe %1"),
            Some(r"C:\Tools\FPilot.exe")
        );
        assert_eq!(
            parse_command_executable(r"C:\Program Files\Total Cmd\TOTALCMD64.EXE /O /T %1"),
            Some(r"C:\Program Files\Total Cmd\TOTALCMD64.EXE")
        );
        assert_eq!(parse_command_executable("   "), None);
        assert_eq!(parse_command_executable(""), None);
    }

    #[test]
    fn classify_handler_detects_stock_and_third_party_managers() {
        assert_eq!(
            classify_handler(
                "open",
                Some(r"C:\Windows\Explorer.exe"),
                Some(EXPLORER_EXECUTE_CLSID)
            ),
            DefaultFileManager::Explorer
        );
        assert_eq!(
            classify_handler(
                "openindopus",
                Some(
                    r#""C:\Program Files\GPSoftware\Directory Opus\dopusrt.exe" /nodde /idlist,%I,%L"#
                ),
                None
            ),
            DefaultFileManager::DirectoryOpus(PathBuf::from(
                r"C:\Program Files\GPSoftware\Directory Opus\dopusrt.exe"
            ))
        );
        assert_eq!(
            classify_handler(
                "open",
                Some(r#""C:\Program Files\GPSoftware\Directory Opus\dopus.exe" "%1""#),
                None
            ),
            DefaultFileManager::DirectoryOpus(PathBuf::from(
                r"C:\Program Files\GPSoftware\Directory Opus\dopusrt.exe"
            ))
        );
        assert_eq!(
            classify_handler(
                "open",
                Some(r#""C:\Users\u\AppData\Local\Files\Files.App.Launcher.exe" "%1""#),
                Some(EXPLORER_EXECUTE_CLSID)
            ),
            DefaultFileManager::Other
        );
        assert_eq!(
            classify_handler(
                "open",
                Some(r"C:\Windows\Explorer.exe"),
                Some("{deadbeef-0000-0000-0000-000000000000}")
            ),
            DefaultFileManager::Other
        );
        assert_eq!(
            classify_handler(
                "open",
                Some(r#""C:\Program Files\TotalCmd\TOTALCMD64.EXE" /O /T "%1""#),
                None
            ),
            DefaultFileManager::TotalCommander(PathBuf::from(
                r"C:\Program Files\TotalCmd\TOTALCMD64.EXE"
            ))
        );
        assert_eq!(
            classify_handler(
                "open",
                Some(r#""C:\Program Files\OneCommander\OneCommander.exe" "%1""#),
                None
            ),
            DefaultFileManager::OneCommander(PathBuf::from(
                r"C:\Program Files\OneCommander\OneCommander.exe"
            ))
        );
        assert_eq!(
            classify_handler(
                "open",
                Some(r#""C:\Program Files\XYplorer\XYplorer.exe" "%1""#),
                None
            ),
            DefaultFileManager::XYplorer(PathBuf::from(r"C:\Program Files\XYplorer\XYplorer.exe"))
        );
        assert_eq!(
            classify_handler(
                "open",
                Some(r#""C:\Program Files\FilePilot\FPilot.exe" "%1""#),
                None
            ),
            DefaultFileManager::FilePilot(PathBuf::from(r"C:\Program Files\FilePilot\FPilot.exe"))
        );
    }

    #[test]
    fn explorer_select_quotes_path_on_its_own() {
        assert_eq!(
            explorer_select(Path::new(r"C:\My Books\a b.epub")),
            r#"/select,"C:\My Books\a b.epub""#
        );
    }

    #[test]
    fn totalcmd_select_arg_quotes_path() {
        assert_eq!(
            totalcmd_select_arg(Path::new(r"C:\My Books\a b.md")),
            r#"/L="C:\My Books\a b.md""#
        );
    }

    #[test]
    fn worker_slot_enforces_limit_and_releases_on_drop() {
        static TEST_WORKERS: AtomicUsize = AtomicUsize::new(0);
        let first = WorkerSlot::try_acquire(&TEST_WORKERS, 2).expect("first slot");
        let second = WorkerSlot::try_acquire(&TEST_WORKERS, 2).expect("second slot");
        assert!(WorkerSlot::try_acquire(&TEST_WORKERS, 2).is_none());
        assert_eq!(TEST_WORKERS.load(Ordering::Acquire), 2);
        drop(first);
        let third = WorkerSlot::try_acquire(&TEST_WORKERS, 2).expect("third slot after drop");
        assert!(WorkerSlot::try_acquire(&TEST_WORKERS, 2).is_none());
        drop(second);
        drop(third);
        assert_eq!(TEST_WORKERS.load(Ordering::Acquire), 0);
    }
}

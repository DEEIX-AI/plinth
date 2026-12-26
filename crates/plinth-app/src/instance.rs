//! 单实例转交：新启动的进程把要打开的目录和文件交给已在运行的 plinth，随即退出。
//!
//! 已在运行的 plinth 持有 [`AppLock`]（每个用户只有一个），等待连接的位置由 `app_socket_path`
//! 或 `app_pipe_name` 决定，后者只在 Windows 上使用。Unix 套接字放在只有当前用户能创建的目录中，
//! 命名管道拒绝来自其他主机的连接。消息格式为一行版本号，第 2 版在其后另有一行激活令牌（见
//! [`launch_token`]），之后每三个（路径、行、列）一组：路径、行号、列号各占一个以 NUL 结尾的
//! 字段。没有激活令牌时发送第 1 版消息。
//!
//! 持有 [`AppLock`] 的进程正在退出时回 `busy`，连接失败时新进程自己打开目标。

#![allow(
    clippy::disallowed_methods,
    reason = "local-only: single-instance socket and private directory"
)]

use std::path::{Path, PathBuf};

use crate::cli::Target;

/// 消息的第一行：协议名和版本。第 1 版不带激活令牌。
#[cfg(any(not(target_arch = "wasm32"), test))]
const HELLO: &str = "plinth-open 1\n";
/// 带激活令牌的消息（第 2 版）的第一行，下一行是令牌。
#[cfg(any(not(target_arch = "wasm32"), test))]
const HELLO_TOKEN: &str = "plinth-open 2\n";

/// 新启动的 plinth 交来的内容。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Launch {
    /// 要打开的目录和文件；为空时把当前窗口切到前台。
    pub targets: Vec<Target>,
    /// 新进程收到的激活令牌（见 [`launch_token`]）；没有时为 `None`。
    pub token: Option<String>,
}

/// 启动本进程的程序给出的激活令牌：`XDG_ACTIVATION_TOKEN`（Wayland），其次
/// `DESKTOP_STARTUP_ID`（X11）；没有或不合法时返回 `None`。
///
/// 随目标交给正在运行的 plinth，供其切换或新建窗口时使用。
#[cfg(all(unix, not(target_os = "macos")))]
pub fn launch_token() -> Option<String> {
    ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|token| valid_token(token))
}

/// 启动本进程的程序给出的激活令牌；本平台没有，始终返回 `None`。
#[cfg(not(all(unix, not(target_os = "macos"))))]
pub fn launch_token() -> Option<String> {
    None
}

/// 激活令牌能否写入消息：非空，且不含换行符和 NUL。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn valid_token(token: &str) -> bool {
    !token.is_empty() && !token.contains(['\n', '\0'])
}

/// 返回整个应用的套接字路径（正在运行的 plinth 监听的位置）；无法构造合法路径时返回 `None`。
#[cfg(unix)]
pub fn app_socket_path() -> Option<PathBuf> {
    private_file("app", "sock")
}

/// 返回当前用户私有目录中名为 `plinth-{name}.{extension}` 的文件路径。
///
/// 路径长度超出系统对套接字路径的限制时返回 `None`。
pub(crate) fn private_file(name: &str, extension: &str) -> Option<PathBuf> {
    // 限制取下限：macOS 的套接字路径最多 104 字节（含结尾的 NUL），Linux 为 108 字节，
    // 这里按 104 字节减去结尾 NUL 占用的 1 字节，路径本身不得超过 103 字节。
    const LIMIT: usize = 103;
    let dir = private_runtime_dir()?;
    // 测试使用另一套名字，避免把目标交给本机正在运行的 plinth 并使其切换到前台。
    let prefix = if cfg!(test) { "plinth-test" } else { "plinth" };
    let path = dir.join(format!("{prefix}-{name}.{extension}"));
    (!cfg!(unix) || path.as_os_str().len() <= LIMIT).then_some(path)
}

fn private_runtime_dir() -> Option<PathBuf> {
    let dir = plinth_config::files::runtime_dir()?;
    create_private_dir(&dir);
    private_dir(&dir).then_some(dir)
}

/// 是否只有当前用户能访问目录 `dir`：属主与主目录相同，且其他用户没有任何权限。
///
/// `$XDG_RUNTIME_DIR` 的规范要求权限为 0700。环境变量指向其他位置或目录权限被放宽时，
/// 该目录不被采用。
#[cfg(unix)]
fn private_dir(dir: &Path) -> bool {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let (Ok(metadata), Some(home)) = (std::fs::symlink_metadata(dir), std::env::var_os("HOME"))
    else {
        return false;
    };
    let Ok(home) = std::fs::metadata(home) else {
        return false;
    };
    metadata.is_dir() && metadata.uid() == home.uid() && metadata.permissions().mode() & 0o077 == 0
}

/// 创建目录 `dir` 及其上级目录，新建目录的权限为 0700。
///
/// 创建失败时不报告错误，由后续使用该目录的操作失败。
fn create_private_dir(dir: &Path) {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    let _ = builder.create(dir);
}

/// 是否只有当前用户能访问目录 `dir`；不支持 Unix 权限的系统上只检查目录是否存在。
#[cfg(not(unix))]
fn private_dir(dir: &Path) -> bool {
    dir.is_dir()
}
/// 把目标 `targets` 和激活令牌 `token` 编码成消息字节。
///
/// 有合法的令牌时以 [`HELLO_TOKEN`] 和令牌一行开头，否则以 [`HELLO`] 开头；之后每项依次为
/// 路径、行号、列号三个以 NUL 结尾的字段，行号与列号从 0 起，没有指定时字段为空。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn encode(targets: &[Target], token: Option<&str>) -> Vec<u8> {
    let mut out = match token.filter(|token| valid_token(token)) {
        Some(token) => format!("{HELLO_TOKEN}{token}\n").into_bytes(),
        None => HELLO.as_bytes().to_vec(),
    };
    for target in targets {
        out.extend_from_slice(target.path.as_os_str().as_encoded_bytes());
        out.push(0);
        for n in [target.line, target.col] {
            if let Some(n) = n {
                out.extend_from_slice(n.to_string().as_bytes());
            }
            out.push(0);
        }
    }
    out
}

/// 解码 [`encode`] 的结果（第 1 版或第 2 版消息）；格式不对时返回 `None`。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn decode(bytes: &[u8]) -> Option<Launch> {
    let (token, body) = match bytes.strip_prefix(HELLO_TOKEN.as_bytes()) {
        Some(rest) => {
            let end = rest.iter().position(|&b| b == b'\n')?;
            let token = std::str::from_utf8(&rest[..end]).ok()?;
            (Some(token.to_owned()), &rest[end + 1..])
        }
        None => (None, bytes.strip_prefix(HELLO.as_bytes())?),
    };
    let token = token.filter(|token| valid_token(token));
    Some(Launch {
        targets: decode_targets(body)?,
        token,
    })
}

/// 解码消息头之后的目标；格式不对时返回 `None`。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn decode_targets(body: &[u8]) -> Option<Vec<Target>> {
    if body.is_empty() {
        return Some(Vec::new());
    }
    let body = body.strip_suffix(&[0])?;
    let fields: Vec<&[u8]> = body.split(|&b| b == 0).collect();
    if !fields.len().is_multiple_of(3) {
        return None;
    }
    let number = |field: &[u8]| -> Option<Option<usize>> {
        if field.is_empty() {
            return Some(None);
        }
        std::str::from_utf8(field).ok()?.parse().ok().map(Some)
    };
    fields
        .chunks(3)
        .map(|item| {
            Some(Target {
                path: path_from_bytes(item[0])?,
                line: number(item[1])?,
                col: number(item[2])?,
            })
        })
        .collect()
}

/// 经 `send` 把目标 `targets` 和激活令牌 `token` 交出，返回对方是否已收下。
///
/// `send` 发出一条消息并返回对方答复的一行，对方未答复即断开时为空字符串。带令牌的消息未得到
/// 答复时，对方是不支持第 2 版的较早版本，改发第 1 版消息；答复 `busy` 时不重发。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn deliver(
    targets: &[Target],
    token: Option<&str>,
    send: impl Fn(&[u8]) -> std::io::Result<String>,
) -> bool {
    let reply = |token| send(&encode(targets, token));
    match reply(token) {
        Ok(line) if line.is_empty() && token.is_some_and(valid_token) => {
            reply(None).is_ok_and(|line| line == "ok\n")
        }
        Ok(line) => line == "ok\n",
        Err(_) => false,
    }
}

/// 把 [`encode`] 写出的路径字节还原成路径。
#[cfg(unix)]
fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
}

/// 把 [`encode`] 写出的路径字节还原成路径；不是 UTF-8 时返回 `None`。
#[cfg(all(not(unix), any(not(target_arch = "wasm32"), test)))]
fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    std::str::from_utf8(bytes).ok().map(PathBuf::from)
}

#[cfg(unix)]
mod imp {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    use super::{Launch, app_socket_path, decode, deliver};
    use crate::cli::Target;

    /// 收到交来的目标之后等待界面线程答复的时长（毫秒）。
    ///
    /// 取值由界面线程的正常处理耗时决定，取自调参：界面线程阻塞（例如系统菜单处于打开状态）
    /// 超过该时长仍未答复时回 `busy`，由新进程自己打开目标。
    const ANSWER_TIMEOUT: Duration = Duration::from_millis(1500);
    /// 新进程等待对方回复的时长（秒）。
    ///
    /// 取值由 [`ANSWER_TIMEOUT`] 决定：比对方等待界面线程答复的时长更长，保证对方先给出答复。
    const REPLY_TIMEOUT: Duration = Duration::from_secs(3);
    /// 单条消息可读取的最大字节数（字节），超过时按格式错误处理。
    ///
    /// 取值由系统对命令行参数总长的限制决定：macOS 为 1 MiB，Linux 默认为 2 MiB；参数中的相对
    /// 路径改写为绝对路径后长度会增加，因此留出余量。
    pub(super) const MESSAGE_LIMIT: u64 = 16 << 20;
    /// 把 `targets` 和激活令牌 `token` 交给正在运行的 plinth，返回对方是否已收下。
    ///
    /// 目标投递到 [`app_socket_path`] 对应的套接字，由对方决定切换到已打开该目录的窗口还是
    /// 新建窗口；`targets` 为空时对方把当前窗口切换到前台。
    pub fn forward_to_app(targets: &[Target], token: Option<&str>) -> bool {
        app_socket_path().is_some_and(|path| forward_to(&path, targets, token))
    }

    /// 把 `targets` 和激活令牌 `token` 交给 `path` 上的 plinth，返回对方是否已收下。
    ///
    /// 连接失败、写入失败或对方没有回复 `ok` 时按未收下处理。
    pub(super) fn forward_to(path: &Path, targets: &[Target], token: Option<&str>) -> bool {
        deliver(targets, token, |message| {
            let mut stream = UnixStream::connect(path)?;
            stream.set_read_timeout(Some(REPLY_TIMEOUT))?;
            stream.set_write_timeout(Some(REPLY_TIMEOUT))?;
            stream.write_all(message)?;
            stream.shutdown(std::net::Shutdown::Write)?;
            let mut reply = String::new();
            BufReader::new(stream).read_line(&mut reply)?;
            Ok(reply)
        })
    }

    /// 仅读取套接字自身的设备号和 inode，不能沿符号链接找到其他端点。
    fn socket_identity(path: &Path) -> std::io::Result<(u64, u64)> {
        let metadata = std::fs::symlink_metadata(path)?;
        if !metadata.file_type().is_socket() {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        Ok((metadata.dev(), metadata.ino()))
    }

    /// 在整个应用的套接字上等待其他 plinth 交来的目标，丢弃时停止监听并删除套接字文件。
    pub struct Listener {
        path: PathBuf,
        identity: (u64, u64),
        stop: Arc<AtomicBool>,
    }

    impl Listener {
        /// 开始在整个应用的套接字上等待其他 plinth 交来的目标，无法创建套接字时返回 `None`。
        ///
        /// 每收到一次，就在后台线程中以交来的内容和答复通道调用 `open`：界面线程收下时向通道
        /// 发送 `true`，发送成功才打开目标，发送失败说明新进程已不再等待并自行打开；不收时发送
        /// `false` 或关闭通道。
        ///
        /// 调用方必须已持有 [`AppLock`](super::AppLock)。仅在应用私有目录清理异常退出后遗留的
        /// 套接字；同名的普通文件和符号链接原样保留。无法创建时其他进程仍可自行打开目标。
        pub fn bind_app(open: impl Fn(Launch, Sender<bool>) + Send + 'static) -> Option<Listener> {
            let path = app_socket_path()?;
            if socket_identity(&path).is_ok() {
                std::fs::remove_file(&path).ok()?;
            }
            Self::bind_at(path, open)
                .inspect_err(|error| eprintln!("plinth: cannot start desktop listener: {error}"))
                .ok()
        }

        /// 在套接字 `path` 上等待交给整个应用的目标，`open` 的约定同 [`Listener::bind_app`]。
        ///
        /// 保留创建套接字、设置权限和启动线程时的系统错误。
        pub(super) fn bind_at(
            path: PathBuf,
            open: impl Fn(Launch, Sender<bool>) + Send + 'static,
        ) -> std::io::Result<Listener> {
            let listener = UnixListener::bind(&path)?;
            // 绑定成功后立即接管路径，后续初始化失败也由 Drop 清理。
            let handle = Listener {
                identity: socket_identity(&path)?,
                path,
                stop: Arc::new(AtomicBool::new(false)),
            };
            std::fs::set_permissions(&handle.path, std::fs::Permissions::from_mode(0o600))?;
            let stopped = handle.stop.clone();
            std::thread::Builder::new()
                .name("plinth-instance".into())
                .spawn(move || {
                    for stream in listener.incoming() {
                        if stopped.load(Ordering::Relaxed) {
                            break;
                        }
                        let Ok(mut stream) = stream else {
                            continue;
                        };
                        let _ = stream.set_read_timeout(Some(REPLY_TIMEOUT));
                        let Some(launch) = read_message(&mut stream) else {
                            continue;
                        };
                        let (answer, answered) = channel();
                        open(launch, answer);
                        let reply: &[u8] = match answered.recv_timeout(ANSWER_TIMEOUT) {
                            Ok(true) => b"ok\n",
                            _ => b"busy\n",
                        };
                        let _ = stream.write_all(reply);
                    }
                })?;
            Ok(handle)
        }
    }

    /// 多读一个字节以区分恰好达到上限和超长消息。错误或非 Plinth 消息不交给界面线程。
    pub(super) fn read_message(stream: &mut UnixStream) -> Option<Launch> {
        let mut bytes = Vec::new();
        stream
            .take(MESSAGE_LIMIT + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MESSAGE_LIMIT {
            return None;
        }
        decode(&bytes)
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // 监听线程阻塞在 `accept` 上，需要先连接一次使其返回，线程读到停止标志后退出，
            // 之后才能移除套接字文件；先移除文件会使该连接失败，监听线程无法退出。
            self.stop.store(true, Ordering::Relaxed);
            let owns_socket = || socket_identity(&self.path).ok() == Some(self.identity);
            if owns_socket() {
                let _ = UnixStream::connect(&self.path);
                if owns_socket() {
                    let _ = std::fs::remove_file(&self.path);
                }
            }
        }
    }
}

/// 命名管道与单实例锁共用同一运行目录。无法确定实例身份时不转交目标。
#[cfg(any(windows, test))]
fn app_pipe_name() -> Option<PathBuf> {
    let runtime = plinth_config::files::canonicalize(private_runtime_dir()?).ok()?;
    let user = std::env::var("USERNAME").unwrap_or_default();
    // 测试使用另一套名字，避免把目标交给本机正在运行的 plinth 并使其切换到前台。
    let prefix = if cfg!(test) { "plinth-test" } else { "plinth" };
    let tag = path_tag(&runtime);
    Some(PathBuf::from(format!(
        r"\\.\pipe\{prefix}-{user}-{tag:016x}-app"
    )))
}

/// 返回目录 `dir` 的散列（64 位 FNV-1a），不区分大小写：Windows 上路径不区分大小写。
///
/// 用于命名管道名；同一目录在各次运行中得到相同的值。
#[cfg(any(windows, test))]
fn path_tag(dir: &Path) -> u64 {
    plinth_core::hash::fnv(dir.to_string_lossy().to_lowercase().bytes())
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "calling platform process or OS APIs requires unsafe"
)] // 建命名管道、重叠 I/O 等待与超时取消
mod imp {
    use std::fs::File;
    use std::io::{self, Read};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Sender, channel};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_BUSY,
        ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
        PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
    };
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        WaitNamedPipeW,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
    };

    use super::{Launch, app_pipe_name, decode, deliver};
    use crate::cli::Target;

    /// 收到交来的目标之后等待界面线程答复的时长（毫秒）。
    ///
    /// 取值由界面线程的正常处理耗时决定，取自调参：界面线程阻塞超过该时长仍未答复时回
    /// `busy`，由新进程自己打开目标。
    const ANSWER_TIMEOUT: Duration = Duration::from_millis(1500);
    /// 单次管道读写的超时上限，防止慢连接或异常中止的客户端永久挂死监听线程。
    const IO_TIMEOUT: Duration = Duration::from_secs(3);
    /// 管道连接处理的并发工作线程上限，避免异常连入打满线程数。
    const MAX_WORKERS: usize = 8;
    /// 等待服务端回包行（`ok\n` / `busy\n`）的读取字节上限。
    const REPLY_LIMIT: usize = 64;
    /// 单条消息可读取的最大字节数（字节），超过时按格式错误处理。
    ///
    /// 取值由系统对命令行参数总长的限制决定：macOS 为 1 MiB，Linux 默认为 2 MiB；参数中的
    /// 相对路径改写为绝对路径后长度会增加，因此留出余量。
    pub(super) const MESSAGE_LIMIT: u64 = 16 << 20;

    /// 手动重置的 Win32 事件句柄，丢弃时关闭。
    struct EventHandle(HANDLE);

    // SAFETY: Win32 事件句柄可在线程间安全传递并通过 `SetEvent` 跨线程唤醒等待。
    unsafe impl Send for EventHandle {}
    // SAFETY: `SetEvent` 与 `WaitFor*` 均对同一个有效事件句柄线程安全。
    unsafe impl Sync for EventHandle {}

    impl EventHandle {
        fn new() -> io::Result<Self> {
            // SAFETY: 不传入名字与安全属性，只创建一个匿名的手动重置事件（初始未触发）。
            let handle = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(handle))
        }

        fn raw(&self) -> HANDLE {
            self.0
        }

        fn signal(&self) {
            // SAFETY: `self.0` 由 `CreateEventW` 创建且尚未关闭。
            unsafe {
                SetEvent(self.0);
            }
        }
    }

    impl Drop for EventHandle {
        fn drop(&mut self) {
            // SAFETY: `self.0` 归本结构独占并在销毁时关闭一次。
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    struct WorkerGuard(Arc<AtomicUsize>);

    impl Drop for WorkerGuard {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::Relaxed);
        }
    }

    enum ConnectStatus {
        Connected,
        Stopped,
        Failed,
    }

    fn remaining_ms(deadline: Instant) -> u32 {
        let ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis();
        u32::try_from(ms).unwrap_or(u32::MAX.saturating_sub(1))
    }

    fn overlapped_with_event(event: HANDLE) -> OVERLAPPED {
        // SAFETY: `OVERLAPPED` 为纯 C ABI POD 结构，零初始化所有偏移和内部字段后写入 `hEvent`。
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = event;
        overlapped
    }

    fn cancel_and_drain(handle: HANDLE, overlapped: &OVERLAPPED) {
        // SAFETY: 句柄与 `overlapped` 在返回前仍保持有效；`bWait = 1` 确保内核彻底完成或
        // 撤销该请求后才释放栈上的 `OVERLAPPED` 与读写缓冲区，避免悬垂写。
        unsafe {
            CancelIoEx(handle, overlapped);
            let mut transferred = 0;
            GetOverlappedResult(handle, overlapped, &mut transferred, 1);
        }
    }

    /// 以 `FILE_FLAG_OVERLAPPED` 打开客户端命名管道；忙碌时在 `deadline` 前短暂等待并重试。
    fn open_overlapped(pipe: &Path, deadline: Instant) -> io::Result<File> {
        let wide: Vec<u16> = pipe.as_os_str().encode_wide().chain([0]).collect();
        loop {
            // SAFETY: `wide` 以 NUL 结尾；安全属性与模板句柄均为空。
            let handle = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    std::ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                // SAFETY: `CreateFileW` 刚返回的有效句柄，所有权移交 `File`。
                return Ok(unsafe { File::from_raw_handle(handle as _) });
            }
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(ERROR_PIPE_BUSY as i32) {
                return Err(err);
            }
            let wait = remaining_ms(deadline);
            if wait == 0 {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "pipe busy timeout"));
            }
            // SAFETY: `wide` 是有效的 NUL 结尾 UTF-16 管道名。
            if unsafe { WaitNamedPipeW(wide.as_ptr(), wait.min(200)) } == 0
                && Instant::now() >= deadline
            {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "pipe busy timeout"));
            }
        }
    }

    fn read_overlapped(pipe: &File, buf: &mut [u8], deadline: Instant) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let handle = pipe.as_raw_handle() as HANDLE;
        let event = EventHandle::new()?;
        let mut overlapped = overlapped_with_event(event.raw());
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let mut read = 0;
        // SAFETY: `buf` 在本函数返回前保持有效，且挂起时若超时会先 `CancelIoEx` 并等待撤销完成。
        let ok = unsafe { ReadFile(handle, buf.as_mut_ptr(), len, &mut read, &mut overlapped) };
        if ok != 0 {
            return Ok(read as usize);
        }
        // SAFETY: 紧接 `ReadFile` 失败读取线程错误码。
        let err = unsafe { GetLastError() };
        if matches!(err, ERROR_BROKEN_PIPE | ERROR_NO_DATA) {
            return Ok(0);
        }
        if err != ERROR_IO_PENDING {
            return Err(io::Error::from_raw_os_error(err as i32));
        }
        let wait = remaining_ms(deadline);
        // SAFETY: `event.raw()` 归本地 `event` 所有且有效。
        match unsafe { WaitForSingleObject(event.raw(), wait) } {
            WAIT_OBJECT_0 => {
                let mut transferred = 0;
                // SAFETY: 事件已触发且 `overlapped` 有效。
                if unsafe { GetOverlappedResult(handle, &overlapped, &mut transferred, 1) } != 0 {
                    Ok(transferred as usize)
                } else {
                    // SAFETY: 紧接 `GetOverlappedResult` 读取错误码。
                    let err = unsafe { GetLastError() };
                    if matches!(err, ERROR_BROKEN_PIPE | ERROR_NO_DATA) {
                        Ok(0)
                    } else {
                        Err(io::Error::from_raw_os_error(err as i32))
                    }
                }
            }
            WAIT_TIMEOUT => {
                cancel_and_drain(handle, &overlapped);
                Err(io::Error::new(io::ErrorKind::TimedOut, "pipe read timeout"))
            }
            _ => {
                cancel_and_drain(handle, &overlapped);
                Err(io::Error::last_os_error())
            }
        }
    }

    fn write_overlapped(pipe: &File, buf: &[u8], deadline: Instant) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let handle = pipe.as_raw_handle() as HANDLE;
        let event = EventHandle::new()?;
        let mut overlapped = overlapped_with_event(event.raw());
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let mut written = 0;
        // SAFETY: `buf` 在本函数返回前保持有效，超时时先取消并等待内核撤回再返回。
        let ok = unsafe { WriteFile(handle, buf.as_ptr(), len, &mut written, &mut overlapped) };
        if ok != 0 {
            return Ok(written as usize);
        }
        // SAFETY: 紧接 `WriteFile` 失败读取线程错误码。
        let err = unsafe { GetLastError() };
        if err != ERROR_IO_PENDING {
            return Err(io::Error::from_raw_os_error(err as i32));
        }
        let wait = remaining_ms(deadline);
        // SAFETY: `event.raw()` 有效。
        match unsafe { WaitForSingleObject(event.raw(), wait) } {
            WAIT_OBJECT_0 => {
                let mut transferred = 0;
                // SAFETY: 事件已触发且 `overlapped` 有效。
                if unsafe { GetOverlappedResult(handle, &overlapped, &mut transferred, 1) } != 0 {
                    Ok(transferred as usize)
                } else {
                    Err(io::Error::last_os_error())
                }
            }
            WAIT_TIMEOUT => {
                cancel_and_drain(handle, &overlapped);
                Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "pipe write timeout",
                ))
            }
            _ => {
                cancel_and_drain(handle, &overlapped);
                Err(io::Error::last_os_error())
            }
        }
    }

    fn read_exact_timeout(pipe: &File, mut buf: &mut [u8], deadline: Instant) -> io::Result<()> {
        while !buf.is_empty() {
            if Instant::now() >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "pipe read timeout"));
            }
            let n = read_overlapped(pipe, buf, deadline)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            buf = &mut buf[n..];
        }
        Ok(())
    }

    fn write_all_timeout(pipe: &File, mut buf: &[u8], deadline: Instant) -> io::Result<()> {
        while !buf.is_empty() {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "pipe write timeout",
                ));
            }
            let n = write_overlapped(pipe, buf, deadline)?;
            if n == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            buf = &buf[n..];
        }
        Ok(())
    }

    fn read_line_timeout(pipe: &File, limit: usize, deadline: Instant) -> io::Result<String> {
        let mut line = Vec::with_capacity(16);
        let mut byte = [0u8; 1];
        while line.len() < limit {
            if Instant::now() >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "pipe read timeout"));
            }
            let n = read_overlapped(pipe, &mut byte, deadline)?;
            if n == 0 {
                break;
            }
            line.push(byte[0]);
            if byte[0] == b'\n' {
                break;
            }
        }
        Ok(String::from_utf8_lossy(&line).into_owned())
    }

    /// 把 `targets` 和激活令牌 `token` 交给正在运行的 plinth，返回对方是否已收下。
    ///
    /// 目标投递到 [`app_pipe_name`] 对应的命名管道。
    pub fn forward_to_app(targets: &[Target], token: Option<&str>) -> bool {
        app_pipe_name().is_some_and(|pipe| forward_to(&pipe, targets, token))
    }

    /// 把 `targets` 和激活令牌 `token` 交给 `pipe` 上的 plinth，返回对方是否已收下。
    ///
    /// 连接失败、写入失败、超时或对方没有回复 `ok` 时按未收下处理。
    pub(super) fn forward_to(pipe: &Path, targets: &[Target], token: Option<&str>) -> bool {
        deliver(targets, token, |message| {
            let deadline = Instant::now() + IO_TIMEOUT;
            let stream = open_overlapped(pipe, deadline)?;
            allow_server_foreground(&stream);
            let len = (message.len() as u64).to_le_bytes();
            write_all_timeout(&stream, &len, deadline)?;
            write_all_timeout(&stream, message, deadline)?;
            read_line_timeout(&stream, REPLY_LIMIT, deadline)
        })
    }

    /// 允许管道 `pipe` 另一端的服务进程把自己的窗口切到前台；取不到对方的进程编号时没有效果。
    ///
    /// 系统只允许拥有前台权限的进程切换前台窗口。由用户启动的新进程拥有该权限，正在运行的
    /// 进程没有；不转让时对方打开目标后窗口留在后台，只有任务栏按钮闪烁。
    fn allow_server_foreground(pipe: &File) {
        let mut pid = 0;
        // SAFETY: 句柄来自仍然存活的 `pipe`，`pid` 是可写的栈变量；调用失败时返回 0。
        if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle() as _, &mut pid) } != 0 {
            crate::windows::allow_foreground(pid);
        }
    }

    /// 创建一个等待重叠 I/O 连接的管道实例；`first` 为真时要求它是该名字的第一个实例。
    ///
    /// 其他进程先创建了同名的管道时返回 `None`，目标不会被交给该管道。
    pub(crate) fn create(name: &[u16], first: bool) -> Option<File> {
        let flags = PIPE_ACCESS_DUPLEX
            | FILE_FLAG_OVERLAPPED
            | if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            };
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: `name` 是以 NUL 结尾的 UTF-16 字符串；安全属性指针为空，使用默认安全描述符，
        // 只有当前用户和管理员能创建同名的管道实例。
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                flags,
                mode,
                PIPE_UNLIMITED_INSTANCES,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        // SAFETY: `handle` 是 `CreateNamedPipeW` 刚返回的有效句柄，所有权交给 `File`，
        // 在 `File` 被丢弃时关闭。
        Some(unsafe { File::from_raw_handle(handle as _) })
    }

    /// 等待客户端连上重叠管道 `pipe`，若收到 `stop` 停止信号则立即唤醒并取消挂起的等待。
    fn connect_overlapped(pipe: &File, stop: &EventHandle) -> ConnectStatus {
        let Ok(io_event) = EventHandle::new() else {
            return ConnectStatus::Failed;
        };
        let handle = pipe.as_raw_handle() as HANDLE;
        let mut overlapped = overlapped_with_event(io_event.raw());
        // SAFETY: `handle` 由存活的 `pipe` 拥有，`overlapped` 在返回前有效并在取消时排干。
        let ok = unsafe { ConnectNamedPipe(handle, &mut overlapped) };
        if ok != 0 {
            return ConnectStatus::Connected;
        }
        // SAFETY: 紧接 `ConnectNamedPipe` 读取线程错误码。
        let err = unsafe { GetLastError() };
        if err == ERROR_PIPE_CONNECTED {
            return ConnectStatus::Connected;
        }
        if err != ERROR_IO_PENDING {
            return ConnectStatus::Failed;
        }
        let handles = [io_event.raw(), stop.raw()];
        // SAFETY: 两个事件句柄均在本函数期间保持有效。
        match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) } {
            WAIT_OBJECT_0 => {
                let mut transferred = 0;
                // SAFETY: `io_event` 已就绪。
                if unsafe { GetOverlappedResult(handle, &overlapped, &mut transferred, 1) } != 0 {
                    ConnectStatus::Connected
                } else {
                    ConnectStatus::Failed
                }
            }
            _ => {
                cancel_and_drain(handle, &overlapped);
                ConnectStatus::Stopped
            }
        }
    }

    fn read_message_timeout(pipe: &File, timeout: Duration) -> Option<Launch> {
        let deadline = Instant::now() + timeout;
        let mut length = [0; 8];
        read_exact_timeout(pipe, &mut length, deadline).ok()?;
        let length = u64::from_le_bytes(length);
        if length > MESSAGE_LIMIT {
            return None;
        }
        let mut bytes = vec![0; length as usize];
        read_exact_timeout(pipe, &mut bytes, deadline).ok()?;
        decode(&bytes)
    }

    /// 在整个应用的命名管道上等待其他 plinth 交来的目标，丢弃时停止监听。
    pub struct Listener {
        stop: Arc<EventHandle>,
        thread: Option<JoinHandle<()>>,
    }

    impl Listener {
        /// 开始在整个应用的命名管道上等待其他 plinth 交来的目标，无法创建管道时返回 `None`。
        ///
        /// 每收到一次，就在后台线程中以交来的内容和答复通道调用 `open`：界面线程收下时向通道
        /// 发送 `true`，不收时发送 `false` 或直接丢弃通道。无法创建管道时返回 `None`，其他 plinth
        /// 仍然自行打开目标。
        pub fn bind_app(open: impl Fn(Launch, Sender<bool>) + Send + 'static) -> Option<Listener> {
            Self::bind_at(app_pipe_name()?, open)
        }

        /// 在命名管道 `pipe` 上等待交给整个应用的目标，`open` 的约定同 [`Listener::bind_app`]。
        ///
        /// 无法创建管道时返回 `None`。
        pub(super) fn bind_at(
            pipe: PathBuf,
            open: impl Fn(Launch, Sender<bool>) + Send + 'static,
        ) -> Option<Listener> {
            type OpenHandler = Arc<Mutex<dyn Fn(Launch, Sender<bool>) + Send + 'static>>;
            let name: Vec<u16> = pipe.as_os_str().encode_wide().chain([0]).collect();
            let mut next = create(&name, true)?;
            let stop = Arc::new(EventHandle::new().ok()?);
            let stopped = stop.clone();
            let active_workers = Arc::new(AtomicUsize::new(0));
            let open: OpenHandler = Arc::new(Mutex::new(open));
            let thread = std::thread::Builder::new()
                .name("plinth-instance".into())
                .spawn(move || {
                    loop {
                        let connected = match connect_overlapped(&next, &stopped) {
                            ConnectStatus::Stopped => break,
                            ConnectStatus::Connected => true,
                            ConnectStatus::Failed => false,
                        };
                        // 先创建下一个实例再处理当前连接：处理期间到达的连接也有实例可连。
                        let Some(waiting) = create(&name, false) else {
                            break;
                        };
                        let stream = std::mem::replace(&mut next, waiting);
                        if !connected {
                            continue;
                        }
                        if active_workers.load(Ordering::Relaxed) >= MAX_WORKERS {
                            let deadline = Instant::now() + Duration::from_millis(200);
                            let _ = write_all_timeout(&stream, b"busy\n", deadline);
                            continue;
                        }
                        active_workers.fetch_add(1, Ordering::Relaxed);
                        let guard = WorkerGuard(active_workers.clone());
                        let open = open.clone();
                        let _ = std::thread::Builder::new()
                            .name("plinth-instance-conn".into())
                            .spawn(move || {
                                let _guard = guard;
                                let Some(launch) = read_message_timeout(&stream, IO_TIMEOUT) else {
                                    return;
                                };
                                let (answer, answered) = channel();
                                if let Ok(handler) = open.lock() {
                                    handler(launch, answer);
                                }
                                let reply: &[u8] = match answered.recv_timeout(ANSWER_TIMEOUT) {
                                    Ok(true) => b"ok\n",
                                    _ => b"busy\n",
                                };
                                let deadline = Instant::now() + IO_TIMEOUT;
                                let _ = write_all_timeout(&stream, reply, deadline);
                            });
                    }
                })
                .ok()?;
            Some(Listener {
                stop,
                thread: Some(thread),
            })
        }
    }

    /// 读取一条带长度前缀的消息并解码，读取失败或格式错误时返回 `None`。
    ///
    /// 长度超过 [`MESSAGE_LIMIT`] 或数据不足时同样返回 `None`。
    #[cfg_attr(not(test), allow(dead_code, reason = "called only in test builds"))]
    pub(super) fn read_message(stream: &mut impl Read) -> Option<Launch> {
        let mut length = [0; 8];
        stream.read_exact(&mut length).ok()?;
        let length = u64::from_le_bytes(length);
        if length > MESSAGE_LIMIT {
            return None;
        }
        let mut bytes = vec![0; length as usize];
        stream.read_exact(&mut bytes).ok()?;
        decode(&bytes)
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // 触发停止事件使 `connect_overlapped` 立即返回，并等待监听线程干净退出。
            self.stop.signal();
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod imp {
    use super::Launch;
    use crate::cli::Target;

    /// 把 `targets` 和激活令牌交给正在运行的 plinth，返回是否已收下。
    ///
    /// 不支持的平台上始终返回 `false`，由新进程自行打开目标。
    pub fn forward_to_app(_targets: &[Target], _token: Option<&str>) -> bool {
        false
    }

    /// 不支持的平台上的空实现，不会等待目标。
    pub struct Listener;

    impl Listener {
        /// 开始等待目标，不支持的平台上始终返回 `None`。
        pub fn bind_app(
            _open: impl Fn(Launch, std::sync::mpsc::Sender<bool>) + Send + 'static,
        ) -> Option<Listener> {
            None
        }
    }
}

pub use imp::{Listener, forward_to_app};

/// 「整个应用」这一角色的持有凭据。
///
/// 每个用户同时只有一个进程能获取（文件锁，进程退出时由系统释放）；持有该凭据的进程在本地
/// 套接字（Windows 上为命名管道）上等待，其他 plinth 把要打开的目录和文件交给该进程。
/// 两个 plinth 几乎同时启动时，未获取到凭据的进程仍然自行打开窗口。
pub struct AppLock {
    _file: std::fs::File,
}

impl AppLock {
    /// 获取锁，失败时返回 `None`。
    ///
    /// 锁已被另一个 plinth 持有时，或无法创建锁文件时返回 `None`。
    pub fn acquire() -> Option<AppLock> {
        let path = private_file("app", "lock")?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
            .ok()?;
        file.try_lock().ok()?;
        Some(AppLock { _file: file })
    }
}

pub use crate::cli::absolute;

#[cfg(test)]
mod tests;

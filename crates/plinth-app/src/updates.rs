//! 应用内更新（macOS 以外的平台）：以 AppImage 运行时（`appimage`）、由安装包安装时
//! （`installer`）检查新版本，下载核对后安装。其他安装方式（deb、rpm、Arch 包、Windows 便携版）
//! 同样检查，找到新版本时只提醒，由下载页或包管理器取得（[`Delivery`]）。
//!
//! 更新通道和 EdDSA 公钥在构建时由 `PLINTH_UPDATE_CHANNELS`、`PLINTH_UPDATE_PUBLIC_KEY` 给出，两者
//! 都有才启用；应用在启动后 [`FIRST_CHECK`]、之后每隔 [`CHECK_INTERVAL`] 检查一次。用户选择
//! 状态栏的提示后才下载（[`install`]），核对长度和签名后提示重新启动（[`restart`]）。

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant};

use ed25519_dalek::{Signature, VerifyingKey};

use crate::plinth::UpdateState;
use crate::update_feed::{
    LEGACY_PUBLIC_KEY, SPARKLE_NS as SPARKLE, allows_legacy_stable_feed, decode_base64,
    is_beta_channel_name, is_legacy_0_0_stable, public_key, resolve_available_channel,
};
pub use crate::update_feed::{offer_update, signed_part};
use crate::web::{Failure, curl, fetch, wget};
#[cfg(unix)]
use appimage as platform;
#[cfg(windows)]
use installer as platform;
pub use platform::FEED_FILE;

/// 启动后第一次检查前的等待时间。
///
/// 该时长覆盖打开窗口与恢复标签的耗时，避免检查与启动阶段争用网络和线程。
const FIRST_CHECK: Duration = Duration::from_secs(5);
/// 两次检查之间的间隔：86 400 秒，即 24 小时。
///
/// 该值决定了更新提示的最长延迟；按天更新即可满足发布节奏。
const CHECK_INTERVAL: Duration = Duration::from_secs(86_400);
/// 请求一个通道的 appcast 的等待上限（秒）。
///
/// 超过该时长仍未返回时，该通道按没有回应处理。
const FEED_TIMEOUT: u64 = 15;
/// 下载时读取已下载大小的间隔。
///
/// 取 200 毫秒：进度每秒更新五次，看起来是连续的，读取文件大小的开销可以忽略。
const PROGRESS_POLL: Duration = Duration::from_millis(200);
/// 下载更新包的等待上限（秒）。
///
/// 超过该时长仍未返回时按下载失败处理；该时长按慢速网络下传输完整个安装包留出余量。
const DOWNLOAD_TIMEOUT: u64 = 1800;

/// appcast 中的一个更新包。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// 版本号，如 `0.1.369`。
    pub version: String,
    /// 下载地址。
    pub url: String,
    /// 文件大小（字节）。
    pub length: u64,
    /// 整个文件的 Ed25519 签名。
    pub signature: [u8; 64],
    /// 仅提示用户去官方发布页手动覆盖安装（例如由旧密钥签名的稳定版清单）。
    pub manual_only: bool,
}

/// 应用交给更新器的回调，可在任意线程调用。
struct Hooks {
    /// 通知应用找到的新版本号；没有新版本时为 `None`，应用据此撤下提示。
    found: Box<dyn Fn(Option<String>) + Send + Sync>,
    /// 通知应用更新状态的变化。
    state: Box<dyn Fn(UpdateState) + Send + Sync>,
}

/// 找到新版本以后怎样取得它。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// 由应用下载、核对后安装：AppImage 和 Windows 的安装包。
    Install,
    /// 由 pacman 从 Plinth 的软件源更新：Arch 包。
    Pacman,
    /// 由 Scoop 更新：Scoop 装的 Windows 便携版。
    Scoop,
    /// 只提醒，从下载页取得：deb、rpm 和 Windows 便携版。
    Download,
}

/// 更新通道下的两个子通道 feed 列表（正式版 / 测试版）。
struct ChannelFeeds {
    stable: Vec<String>,
    beta: Vec<String>,
}

impl ChannelFeeds {
    fn is_empty(&self) -> bool {
        self.stable.is_empty() && self.beta.is_empty()
    }

    fn has_both(&self) -> bool {
        !self.stable.is_empty() && !self.beta.is_empty()
    }

    fn exact(&self, channel: plinth_config::UpdateChannel) -> &[String] {
        match channel {
            plinth_config::UpdateChannel::Stable => &self.stable,
            plinth_config::UpdateChannel::Beta => &self.beta,
        }
    }
}

/// 启用后的更新器。
struct Updater {
    /// 各通道 appcast 的完整下载地址。
    feeds: ChannelFeeds,
    /// 核对签名用的公钥。
    key: VerifyingKey,
    /// 由应用自己更新的安装路径：AppImage 文件，或安装包安装的 `plinth.exe`；其他安装方式为
    /// `None`，只提醒。
    target: Option<PathBuf>,
    /// 找到新版本以后怎样取得它。
    delivery: Delivery,
    hooks: Hooks,
}

/// 已通过长度与 Ed25519 签名校验、待退出后应用的更新产物。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Prepared {
    /// 已核对的本地路径：AppImage 目标文件或下载完成的安装包。
    pub(super) path: PathBuf,
    /// Unix AppImage 退出前才原子替换的暂存文件路径（切换通道时直接删除）。
    #[cfg_attr(windows, allow(dead_code))]
    pub(super) staged: Option<PathBuf>,
    /// 校验通过时在内存中计算的 SHA-256 十六进制摘要（提权或替换前复核用）。
    #[cfg_attr(not(any(windows, unix)), allow(dead_code))]
    pub(super) sha256: String,
}

/// 更新器进行中的任务与已找到的更新包。
#[derive(Default)]
struct Work {
    /// 是否有检查或下载正在进行；同一时间只进行一项任务。
    busy: bool,
    /// 上次检查找到的更新包。
    item: Option<Item>,
    /// 已核对签名、等待进程退出后运行的程序：替换完成的 AppImage 或下载完成的安装包。
    ready: Option<Prepared>,
}

static UPDATER: OnceLock<Updater> = OnceLock::new();
static WORK: Mutex<Work> = Mutex::new(Work {
    busy: false,
    item: None,
    ready: None,
});
/// 进程退出后是否启动新版本：由 [`restart`] 置位，由 [`cancel_restart`] 清除。
static RELAUNCH: AtomicBool = AtomicBool::new(false);
const CHANNEL_UNSET: u8 = u8::MAX;
const CHANNEL_STABLE: u8 = 0;
const CHANNEL_BETA: u8 = 1;
static CHANNEL: AtomicU8 = AtomicU8::new(CHANNEL_UNSET);
static EPOCH: AtomicU64 = AtomicU64::new(0);

fn encode_channel(channel: plinth_config::UpdateChannel) -> u8 {
    match channel {
        plinth_config::UpdateChannel::Stable => CHANNEL_STABLE,
        plinth_config::UpdateChannel::Beta => CHANNEL_BETA,
    }
}

fn decode_channel(raw: u8) -> plinth_config::UpdateChannel {
    match raw {
        CHANNEL_STABLE => plinth_config::UpdateChannel::Stable,
        CHANNEL_BETA => plinth_config::UpdateChannel::Beta,
        _ => plinth_config::UpdateChannel::for_version(plinth_version::VERSION),
    }
}

fn current_channel() -> plinth_config::UpdateChannel {
    decode_channel(CHANNEL.load(Ordering::Relaxed))
}

/// 当前构建是否同时包含稳定版与测试版两个更新源。
pub fn has_both_channels() -> bool {
    UPDATER.get().is_some_and(|u| u.feeds.has_both())
}

/// 切换应用内更新检查所使用的通道（稳定版 / 测试版），并清理非当前通道遗留的检测结果或待装包。
pub fn set_channel(channel: plinth_config::UpdateChannel) {
    let next = encode_channel(channel);
    let prev = CHANNEL.swap(next, Ordering::Relaxed);
    if prev == CHANNEL_UNSET || decode_channel(prev) == channel {
        return;
    }
    EPOCH.fetch_add(1, Ordering::AcqRel);
    cancel_restart();
    let discarded = work(|w| {
        w.item = None;
        w.ready.take()
    });
    discard_prepared(discarded);
    if let Some(updater) = UPDATER.get() {
        (updater.hooks.found)(None);
        report(UpdateState::Idle);
    }
}

fn discard_prepared(prepared: Option<Prepared>) {
    #[cfg(windows)]
    if let Some(prepared) = prepared
        && let Some(dir) = prepared.path.parent()
    {
        let _ = std::fs::remove_dir_all(dir);
    }
    #[cfg(unix)]
    if let Some(prepared) = prepared
        && let Some(staged) = prepared.staged
    {
        let _ = std::fs::remove_file(staged);
    }
}

/// 返回是否启用了更新检查。
///
/// 构建时同时给出了更新通道和公钥时启用；当前安装不由应用自己更新时只提醒（[`Delivery`]）。
///
/// `tick` 在启动后 [`FIRST_CHECK`]、之后每隔 [`CHECK_INTERVAL`] 在后台线程上调用。
/// 是否调用 [`check`] 由应用按设置决定。
pub fn start(
    found: impl Fn(Option<String>) + Send + Sync + 'static,
    state: impl Fn(UpdateState) + Send + Sync + 'static,
    tick: impl Fn() + Send + 'static,
) -> bool {
    let feeds = parse_feeds(option_env!("PLINTH_UPDATE_CHANNELS").unwrap_or_default());
    let Some(key) = option_env!("PLINTH_UPDATE_PUBLIC_KEY").and_then(public_key) else {
        return false;
    };
    if feeds.is_empty() {
        return false;
    }
    let target = platform::locate();
    let delivery = match &target {
        Some(_) => Delivery::Install,
        None if from_pacman() => Delivery::Pacman,
        None if cfg!(windows) && std::env::current_exe().is_ok_and(|exe| from_scoop(&exe)) => {
            Delivery::Scoop
        }
        None => Delivery::Download,
    };
    let hooks = Hooks {
        found: Box::new(found),
        state: Box::new(state),
    };
    let updater = Updater {
        feeds,
        key,
        target,
        delivery,
        hooks,
    };
    if UPDATER.set(updater).is_err() {
        return true;
    }
    report(UpdateState::Idle);
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            tick();
            std::thread::sleep(CHECK_INTERVAL);
        }
    });
    true
}

/// 找到新版本以后怎样取得它；没有启用更新检查时返回 `None`。
pub fn delivery() -> Option<Delivery> {
    let base = UPDATER.get()?.delivery;
    Some(work(|w| effective_delivery(base, w.item.as_ref())))
}

fn effective_delivery(base: Delivery, item: Option<&Item>) -> Delivery {
    if let Some(item) = item {
        if item.manual_only {
            return Delivery::Download;
        }
        if matches!(base, Delivery::Pacman | Delivery::Scoop)
            && plinth_config::UpdateChannel::for_version(&item.version)
                == plinth_config::UpdateChannel::Beta
        {
            return Delivery::Download;
        }
    }
    base
}

/// 是否由 Arch 的 pacman 安装：程序是 `/usr/bin/plinth`，pacman 的本地数据库里有 plinth 包。
#[allow(
    clippy::disallowed_methods,
    reason = "只访问本机：程序自身和 pacman 的数据库在本机"
)]
fn from_pacman() -> bool {
    cfg!(unix)
        && std::env::current_exe().is_ok_and(|exe| exe == Path::new("/usr/bin/plinth"))
        && std::fs::read_dir("/var/lib/pacman/local").is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with("plinth-"))
        })
}

/// 程序 `exe` 是否由 Scoop 安装：Scoop 在所装程序的目录里留下安装记录，新版叫
/// `scoop-install.json`，旧版叫 `install.json` 和 `manifest.json`。
#[allow(clippy::disallowed_methods, reason = "只访问本机：程序自身所在的目录")]
fn from_scoop(exe: &Path) -> bool {
    let Some(dir) = exe.parent() else {
        return false;
    };
    let has = |name: &str| dir.join(name).is_file();
    has("scoop-install.json") || (has("install.json") && has("manifest.json"))
}

/// 在后台检查更新。
pub fn check() {
    let Some(updater) = UPDATER.get() else {
        return;
    };
    if !begin() {
        return;
    }
    let epoch = EPOCH.load(Ordering::Acquire);
    let Some(channel) = resolve_available_channel(
        current_channel(),
        !updater.feeds.stable.is_empty(),
        !updater.feeds.beta.is_empty(),
    ) else {
        work(|w| w.busy = false);
        return;
    };
    let feeds = updater.feeds.exact(channel).to_vec();
    let allow_legacy_manual = allows_legacy_stable_feed(plinth_version::VERSION, channel);
    report(UpdateState::Checking);
    std::thread::spawn(move || {
        // `Err` 是各通道都失败的原因；`Ok(None)` 表示没有符合当前通道的可用更新。
        let newer = race(&feeds, &updater.key, allow_legacy_manual).map(|(xml, manual_only)| {
            newest(&xml, std::env::consts::ARCH)
                .filter(|item| !manual_only || is_legacy_0_0_stable(&item.version))
                .filter(|item| offer_update(&item.version, plinth_version::VERSION, channel))
                .map(|mut item| {
                    item.manual_only = manual_only;
                    item
                })
        });
        if EPOCH.load(Ordering::Acquire) != epoch {
            work(|w| w.busy = false);
            (updater.hooks.found)(None);
            report(UpdateState::Idle);
            return;
        }
        work(|w| {
            w.busy = false;
            if let Ok(found) = &newer {
                w.item.clone_from(found);
            }
        });
        match newer {
            Err(failure) => report(UpdateState::Failed(Some(failure))),
            Ok(None) => {
                (updater.hooks.found)(None);
                report(UpdateState::Latest);
            }
            Ok(Some(item)) => {
                (updater.hooks.found)(Some(item.version.clone()));
                report(UpdateState::Found(item.version));
            }
        }
    });
}

/// 在后台下载上次检查找到的更新包，核对后准备安装。
///
/// 成功后状态为 [`UpdateState::Ready`]。没有找到过更新包、已有检查或下载在进行、当前安装不由
/// 应用自己更新时不执行任何操作。
pub fn install() {
    let Some(updater) = UPDATER.get() else {
        return;
    };
    let Some(target) = &updater.target else {
        return;
    };
    let Some(item) = work(|w| w.item.clone()) else {
        return;
    };
    if item.manual_only {
        return;
    }
    if !begin() {
        return;
    }
    let epoch = EPOCH.load(Ordering::Acquire);
    report(UpdateState::Downloading(item.version.clone(), 0));
    std::thread::spawn(move || {
        // 百分比变了才通知应用，每次通知都会重画各个窗口。
        let shown = std::cell::Cell::new(0);
        let progress = |percent: u8| {
            if EPOCH.load(Ordering::Acquire) == epoch && percent != shown.replace(percent) {
                report(UpdateState::Downloading(item.version.clone(), percent));
            }
        };
        let result = platform::prepare_cancellable(&item, target, &updater.key, &progress, &|| {
            EPOCH.load(Ordering::Acquire) == epoch
        });
        if EPOCH.load(Ordering::Acquire) != epoch {
            discard_prepared(result.ok());
            work(|w| w.busy = false);
            (updater.hooks.found)(None);
            report(UpdateState::Idle);
            return;
        }
        work(|w| {
            w.busy = false;
            if let Ok(program) = &result {
                w.ready = Some(program.clone());
            }
        });
        match result {
            Ok(_) => report(UpdateState::Ready(item.version)),
            Err(e) => {
                eprintln!("plinth: 无法安装更新 {}：{e}", item.version);
                report(UpdateState::InstallFailed(e));
            }
        }
    });
}

/// 要求进程退出后启动新版本；调用方随后正常退出。
pub fn restart() {
    RELAUNCH.store(true, Ordering::Relaxed);
}

/// 清除退出后启动新版本的要求。
pub fn cancel_restart() {
    RELAUNCH.store(false, Ordering::Relaxed);
}

/// 事件循环结束、进程退出前调用：把准备好的更新交给 `platform::after_exit`。
/// 该函数在要求过重新启动时于本进程结束后启动新版本。
pub fn after_exit() {
    if let Some(program) = work(|w| w.ready.take()) {
        platform::after_exit(&program, RELAUNCH.load(Ordering::Relaxed));
    }
}

/// 调用应用注册的回调，通知更新状态的变化。
fn report(state: UpdateState) {
    if let Some(updater) = UPDATER.get() {
        (updater.hooks.state)(state);
    }
}

/// 持有 [`WORK`] 锁执行 `f`；锁中毒时取回内部数据继续执行。
fn work<T>(f: impl FnOnce(&mut Work) -> T) -> T {
    f(&mut WORK.lock().unwrap_or_else(PoisonError::into_inner))
}

/// 标记开始一项任务，返回是否成功开始；已有任务在进行时返回 `false`。
fn begin() -> bool {
    work(|w| !std::mem::replace(&mut w.busy, true))
}

/// 由以空格分隔的 `名字=地址` 通道列表按发布通道分组，得出各通道 appcast 的完整地址。
fn parse_feeds(channels: &str) -> ChannelFeeds {
    let mut stable = Vec::new();
    let mut beta = Vec::new();
    for pair in channels.split_whitespace() {
        let Some((name, base)) = pair.split_once('=') else {
            continue;
        };
        let base = base.trim_end_matches('/');
        if base.is_empty() {
            continue;
        }
        let url = format!("{base}/{FEED_FILE}");
        if is_beta_channel_name(name) {
            beta.push(url);
        } else {
            stable.push(url);
        }
    }
    ChannelFeeds { stable, beta }
}

/// 并发请求各通道的 appcast，返回最先取到的、签名核对通过的内容中签名覆盖的部分及是否为旧密钥清单。
///
/// 内容须以 `<rss>` 为根元素；所有通道都失败时返回最先失败的原因。
fn race(
    feeds: &[String],
    key: &VerifyingKey,
    allow_legacy_manual: bool,
) -> Result<(String, bool), Failure> {
    let legacy = allow_legacy_manual
        .then(|| public_key(LEGACY_PUBLIC_KEY))
        .flatten()
        .filter(|k| k != key);
    let (tx, rx) = mpsc::channel();
    for feed in feeds {
        let (tx, feed, key) = (tx.clone(), feed.clone(), *key);
        std::thread::spawn(move || {
            let body = fetch(&feed, FEED_TIMEOUT, Some(4 * 1024 * 1024)).and_then(|bytes| {
                let verified = signed_part(&bytes, &key).map(|b| (b, false)).or_else(|| {
                    legacy
                        .as_ref()
                        .and_then(|lk| signed_part(&bytes, lk).map(|b| (b, true)))
                });
                verified
                    .and_then(|(part, manual)| {
                        String::from_utf8(part.to_vec())
                            .ok()
                            .map(|text| (text, manual))
                    })
                    .filter(|(text, _)| text.contains("<rss") && text.contains("</rss>"))
                    .ok_or(Failure::Invalid)
            });
            let _ = tx.send(body);
        });
    }
    drop(tx);
    let mut first = None;
    for body in rx {
        match body {
            Ok(found) => return Ok(found),
            Err(failure) => {
                first.get_or_insert(failure);
            }
        }
    }
    Err(first.unwrap_or(Failure::Invalid))
}

/// 把 `url` 下载到 `path`：优先使用 `curl`，未安装时使用 `wget`。
///
/// 下载期间每隔 [`PROGRESS_POLL`] 按 `path` 的大小与预期的 `length`（字节）算出已下载的百分比，
/// 交给 `progress`。
///
/// # Errors
///
/// 命令无法运行或下载失败时返回给用户看的原因。
fn download(
    url: &str,
    path: &Path,
    length: u64,
    progress: &dyn Fn(u8),
    should_commit: &dyn Fn() -> bool,
) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(DOWNLOAD_TIMEOUT);
    let timeout = DOWNLOAD_TIMEOUT.to_string();
    let max_size = (length > 0).then(|| length.to_string());
    let mut curl = curl();
    let proxied = plinth_editor::proxy::configured(&curl);
    let proto = if cfg!(test) {
        "=http,https,file"
    } else {
        "=https"
    };
    let proto_redir = if cfg!(test) { "=http,https" } else { "=https" };
    curl.args([
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--max-redirs",
        "5",
        "--proto",
        proto,
        "--proto-redir",
        proto_redir,
    ])
    .args(["--max-time", &timeout]);
    if let Some(limit) = &max_size {
        curl.args(["--max-filesize", limit]);
    }
    let curl = curl
        .arg("--output")
        .arg(path)
        .args(["--", url])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let (child, wget) = match curl {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !cfg!(test) && !url.starts_with("https://") {
                return Err("更新下载地址必须使用 HTTPS".to_owned());
            }
            let mut cmd = wget();
            cmd.args(["--quiet", "--max-redirect=5", "--timeout", &timeout]);
            if url.starts_with("https://") {
                cmd.arg("--https-only");
            }
            let child = cmd
                .arg("--output-document")
                .arg(path)
                .args(["--", url])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("curl、wget 都无法运行：{e}"))?;
            (child, true)
        }
        result => (result.map_err(|e| format!("无法运行 curl：{e}"))?, false),
    };
    let output =
        watch(child, path, length, deadline, progress, should_commit).map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(crate::web::failure(&output, wget, proxied).message())
}

/// 等下载命令 `child` 结束，期间按 `path` 的大小报告进度（见 [`download`]），返回命令的输出。
///
/// 两个命令都只在出错时写标准错误，内容很少，结束前不读也不会写满管道。
#[allow(clippy::disallowed_methods, reason = "只访问本机：更新包下载到本机")]
fn watch(
    mut child: Child,
    path: &Path,
    length: u64,
    deadline: Instant,
    progress: &dyn Fn(u8),
    should_commit: &dyn Fn() -> bool,
) -> io::Result<std::process::Output> {
    while child.try_wait()?.is_none() {
        if !should_commit() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::Interrupted, "更新通道已切换"));
        }
        let done = std::fs::metadata(path).map_or(0, |m| m.len());
        if length > 0 && done > length {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "下载文件超过预期大小",
            ));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, "下载超时"));
        }
        progress(percent(done, length));
        std::thread::sleep(PROGRESS_POLL);
    }
    child.wait_with_output()
}

/// 已下载 `done` 字节、共 `length` 字节时的百分比，0 到 100；`length` 为 0 时为 0。
pub(crate) fn percent(done: u64, length: u64) -> u8 {
    if length == 0 {
        return 0;
    }
    u8::try_from(done.min(length) * 100 / length).unwrap_or(100)
}

/// 核对下载的内容：长度与 appcast 中的一致，且签名由 `key` 对应的私钥签出。
///
/// # Errors
///
/// 长度或签名不符时返回错误信息。
fn verify(item: &Item, bytes: &[u8], key: &VerifyingKey) -> Result<(), String> {
    if bytes.len() as u64 != item.length {
        return Err(format!(
            "大小不对：应为 {} 字节，下载到 {} 字节",
            item.length,
            bytes.len()
        ));
    }
    key.verify_strict(bytes, &Signature::from_bytes(&item.signature))
        .map_err(|_| "签名不对".to_owned())
}

/// 返回 appcast 中本机架构 `arch`（如 `x86_64`）上版本号最大的一项。
///
/// 没有匹配的更新项或格式不符合时返回 `None`。
///
/// 每项一个 `enclosure`：`sparkle:os` 为本平台（`platform` 模块的 `OS`），`arch` 为架构，
/// `length` 和 `sparkle:edSignature`。
pub fn newest(xml: &str, arch: &str) -> Option<Item> {
    #[cfg(windows)]
    let installer = platform::current_kind().map(|kind| kind.name());
    #[cfg(not(windows))]
    let installer = None;
    newest_for_installer(xml, arch, installer)
}

/// 按架构和安装类型筛选更新包；不需要安装包的平台不指定安装类型。
fn newest_for_installer(xml: &str, arch: &str, installer: Option<&str>) -> Option<Item> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let items = doc.descendants().filter(|n| n.has_tag_name("item"));
    let parsed = items.filter_map(|node| {
        let text = |name: &str| {
            node.children()
                .find(|c| c.has_tag_name((SPARKLE, name)))
                .and_then(|c| c.text())
                .map(str::trim)
        };
        let version = text("shortVersionString").or_else(|| text("version"))?;
        // 切回稳定通道可能降级。旧 MSI 与 Winc 共用 UpgradeCode，运行它会卸载 Winc，
        // 也无法替换已迁移到独立 UpgradeCode 的 Plinth。允许退回修复后的稳定版。
        if installer == Some("msi")
            && (plinth_config::compare_versions(version, "0.0.8").is_le()
                || (version.starts_with("0.1.0-beta.")
                    && plinth_config::compare_versions(version, "0.1.0-beta.4").is_le()))
        {
            return None;
        }
        let enclosure = node.children().find(|c| {
            c.has_tag_name("enclosure")
                && c.attribute((SPARKLE, "os")) == Some(platform::OS)
                && c.attribute("arch") == Some(arch)
                && installer.is_none_or(|kind| c.attribute("installer") == Some(kind))
        })?;
        let signature = enclosure.attribute((SPARKLE, "edSignature"))?;
        Some(Item {
            version: version.to_owned(),
            url: enclosure.attribute("url")?.to_owned(),
            length: enclosure.attribute("length")?.parse().ok()?,
            signature: decode_base64(signature)?.try_into().ok()?,
            manual_only: false,
        })
    });
    parsed.max_by(|a, b| plinth_config::compare_versions(&a.version, &b.version))
}

#[cfg(unix)]
mod appimage;
#[cfg(windows)]
mod installer;
#[cfg(test)]
mod tests;

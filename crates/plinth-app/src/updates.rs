//! 应用内更新（macOS 以外的平台）：以 AppImage 运行时（`appimage`）、由安装包安装时
//! （`installer`）检查新版本，下载核对后安装。其他安装方式（deb、rpm、Arch 包、Windows 便携版）
//! 同样检查，找到新版本时只提醒，由下载页或包管理器取得（[`Delivery`]）。
//!
//! 更新通道和 EdDSA 公钥在构建时由 `PLINTH_UPDATE_CHANNELS`、`PLINTH_UPDATE_PUBLIC_KEY` 给出，两者
//! 都有才启用；应用在启动后 [`FIRST_CHECK`]、之后每隔 [`CHECK_INTERVAL`] 检查一次。
//! 手动检查时可决定是否下载。自动检查只对支持应用内安装的升级在后台准备，核验后才显示入口。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

use ed25519_dalek::VerifyingKey;
use plinth_update::Item;

use crate::plinth::{PackageError, UpdateState, WindowKey};
use crate::update_feed::{
    offer_update, public_key, remember_failure, resolve_available_channel, verify_appcast,
};
use crate::web::{Failure, fetch};
#[cfg(unix)]
use appimage as platform;
#[cfg(windows)]
use installer as platform;
pub use platform::FEED_FILE;
use transfer::download_verified;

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
/// 应用交给更新器的回调。持有 WORK 锁时只向事件循环投递消息，不得同步回调更新器。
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
    #[cfg_attr(
        windows,
        allow(dead_code, reason = "called only on non-Windows platforms")
    )]
    pub(super) staged: Option<PathBuf>,
    /// 校验通过时在内存中计算的 SHA-256 十六进制摘要（提权或替换前复核用）。
    #[cfg_attr(
        not(any(windows, unix)),
        allow(dead_code, reason = "called only on desktop platforms")
    )]
    pub(super) sha256: String,
}

#[derive(Default)]
enum Activity {
    #[default]
    Idle,
    Checking(Option<WindowKey>),
    Preparing,
}

/// 更新器进行中的任务与已找到的更新包。
#[derive(Default)]
struct Work {
    /// 当前通道和它的代次。切回同一通道也不能接受之前的下载结果。
    channel: Option<plinth_config::UpdateChannel>,
    epoch: u64,
    /// 是否有检查或下载正在进行；同一时间只进行一项任务。
    activity: Activity,
    /// 上次检查找到的更新包。
    item: Option<Item>,
    /// 已验签的暂存文件，退出时才替换 AppImage 或启动 Windows 安装程序。
    ready: Option<Prepared>,
}

impl Work {
    fn ready_for(&self, version: &str) -> bool {
        self.ready.is_some()
            && self
                .item
                .as_ref()
                .is_some_and(|item| item.version == version)
    }

    /// 切换通道或撤销尚未完成的定时检查。手动检查和已开始的下载不受自动检查开关影响。
    fn configure(
        &mut self,
        channel: plinth_config::UpdateChannel,
        automatic: bool,
    ) -> Option<Self> {
        if self.channel == Some(channel)
            && (automatic || !matches!(self.activity, Activity::Checking(None)))
        {
            return None;
        }
        let next = Self {
            channel: Some(channel),
            epoch: self.epoch.wrapping_add(1),
            ..Self::default()
        };
        Some(std::mem::replace(self, next))
    }

    /// 核对代次、记录暂存包、发送事件必须与切换通道互斥。过期的包交给调用者清理。
    fn finish_preparation(
        &mut self,
        epoch: u64,
        version: String,
        result: Result<Prepared, PackageError>,
        notify: impl FnOnce(UpdateState),
    ) -> Option<Prepared> {
        if self.epoch != epoch || !matches!(self.activity, Activity::Preparing) {
            return result.ok();
        }
        self.activity = Activity::Idle;
        match result {
            Ok(program) => {
                self.ready = Some(program);
                notify(UpdateState::Ready(version));
            }
            Err(e) => notify(UpdateState::PrepareFailed(e)),
        }
        None
    }

    /// 菜单触发的检查可以加入定时检查，反过来定时检查不会吞掉用户的请求。
    fn begin_check(&mut self, requester: Option<WindowKey>) -> bool {
        match &mut self.activity {
            Activity::Checking(pending) => {
                *pending = requester.or(*pending);
                false
            }
            Activity::Idle if self.ready.is_none() => {
                self.activity = Activity::Checking(requester);
                true
            }
            _ => false,
        }
    }
}

static UPDATER: OnceLock<Updater> = OnceLock::new();
static WORK: Mutex<Work> = Mutex::new(Work {
    channel: None,
    epoch: 0,
    activity: Activity::Idle,
    item: None,
    ready: None,
});

/// 当前构建是否同时包含稳定版与测试版两个更新源。
pub fn has_both_channels() -> bool {
    UPDATER.get().is_some_and(|u| u.feeds.has_both())
}

/// 已排入事件队列的 Ready 可能先于切换通道发出，重启前以仍持有的安装包为准。
pub fn ready_for(version: &str) -> bool {
    work(|w| w.ready_for(version))
}

/// 切换应用内更新检查所使用的通道（稳定版 / 测试版），并清理非当前通道遗留的检测结果或待装包。
pub fn configure(channel: plinth_config::UpdateChannel, automatic: bool) {
    let discarded = work(|w| {
        let previous = w.configure(channel, automatic)?;
        if let Some(updater) = UPDATER.get() {
            (updater.hooks.found)(None);
            report(UpdateState::Idle);
        }
        previous.ready
    });
    discard_prepared(discarded);
}

#[allow(
    clippy::disallowed_methods,
    reason = "local-only: cleans staged local updater installers"
)]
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
    #[cfg(windows)]
    let initial = installer::last_failure().map_or(UpdateState::Idle, UpdateState::InstallFailed);
    #[cfg(not(windows))]
    let initial = UpdateState::Idle;
    report(initial);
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
    if let Some(item) = item
        && matches!(base, Delivery::Pacman | Delivery::Scoop)
        && plinth_config::UpdateChannel::for_version(&item.version)
            == plinth_config::UpdateChannel::Beta
    {
        return Delivery::Download;
    }
    base
}

/// 是否由 Arch 的 pacman 安装：程序是 `/usr/bin/plinth`，pacman 的本地数据库里有 plinth 包。
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: binary and pacman database live locally"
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
#[allow(
    clippy::disallowed_methods,
    reason = "local-only: inspects the executable directory"
)]
fn from_scoop(exe: &Path) -> bool {
    let Some(dir) = exe.parent() else {
        return false;
    };
    let has = |name: &str| dir.join(name).is_file();
    has("scoop-install.json") || (has("install.json") && has("manifest.json"))
}

/// 只为定时检查找到的正常升级自动准备安装包，切换通道导致的降级仍需用户确认。
fn prepare_automatically(delivery: Delivery, manual: bool, version: &str, current: &str) -> bool {
    delivery == Delivery::Install
        && !manual
        && plinth_config::compare_versions(version, current).is_gt()
}

/// 在后台线程检查更新，只有手动检查记录发起窗口。
pub fn check(requester: Option<WindowKey>) {
    let Some(updater) = UPDATER.get() else {
        return;
    };
    let Some((channel, epoch)) = work(|w| {
        let channel = resolve_available_channel(
            w.channel.unwrap_or_else(|| {
                plinth_config::UpdateChannel::for_version(plinth_version::VERSION)
            }),
            crate::update_feed::AvailableChannels {
                stable: !updater.feeds.stable.is_empty(),
                beta: !updater.feeds.beta.is_empty(),
            },
        )?;
        if !w.begin_check(requester) {
            return None;
        }
        report(UpdateState::Checking);
        Some((channel, w.epoch))
    }) else {
        return;
    };
    let feeds = updater.feeds.exact(channel).to_vec();
    std::thread::spawn(move || {
        // `Err` 是各通道都失败的原因；`Ok(None)` 表示没有符合当前通道的可用更新。
        let newer = check_feeds(&feeds, &updater.key, channel).map(|item| {
            offer_update(&item.version, plinth_version::VERSION, channel).then_some(item)
        });
        // 机器级 MSI 会在退出时请求管理员权限，须先由用户主动选择更新。
        #[cfg(windows)]
        let silent = platform::current_kind() == Some(platform::Kind::Nsis);
        #[cfg(not(windows))]
        let silent = true;
        // 通道切换会清空旧检查，迟到的结果不能清空新任务或给新通道弹错。
        let prepare = work(|w| {
            if w.epoch != epoch {
                return None;
            }
            let Activity::Checking(requester) = w.activity else {
                return None;
            };
            w.activity = Activity::Idle;
            let state = match newer {
                Err(failure) => {
                    w.item = None;
                    UpdateState::check_failed(failure, requester)
                }
                Ok(item) => {
                    w.item = item;
                    match &w.item {
                        Some(item)
                            if silent
                                && prepare_automatically(
                                    updater.delivery,
                                    requester.is_some(),
                                    &item.version,
                                    plinth_version::VERSION,
                                ) =>
                        {
                            // 在同一把锁内认领本次任务，避免切换通道后误用另一条源的包。
                            (updater.hooks.found)(None);
                            w.activity = Activity::Preparing;
                            report(UpdateState::Downloading(item.version.clone(), 0));
                            return Some(item.clone());
                        }
                        Some(item) => UpdateState::Found(item.version.clone()),
                        None => UpdateState::Latest,
                    }
                }
            };
            (updater.hooks.found)(w.item.as_ref().map(|item| item.version.clone()));
            report(state);
            None
        });
        if let (Some(item), Some(target)) = (prepare, &updater.target) {
            prepare_package(updater, target, item, epoch);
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
    let Some((item, epoch)) = work(|w| {
        if !matches!(w.activity, Activity::Idle) || w.ready.is_some() {
            return None;
        }
        let item = w.item.as_ref()?;
        w.activity = Activity::Preparing;
        // 静默下载失败后，设置中的手动重试也应显示进度。
        (updater.hooks.found)(Some(item.version.clone()));
        report(UpdateState::Downloading(item.version.clone(), 0));
        Some((item.clone(), w.epoch))
    }) else {
        return;
    };
    std::thread::spawn(move || prepare_package(updater, target, item, epoch));
}

fn prepare_package(updater: &Updater, target: &Path, item: Item, epoch: u64) {
    let progress = |state| {
        work(|w| {
            if w.epoch == epoch {
                report(state);
            }
        });
    };
    let result = platform::prepare(&item, target, &updater.key, &progress, &|| {
        work(|w| w.epoch == epoch)
    });
    let discarded = work(|w| w.finish_preparation(epoch, item.version, result, report));
    discard_prepared(discarded);
}

/// 事件循环结束后应用已准备好的更新；仅在退出流程确认重启时启动新版本。
pub fn after_exit(relaunch: bool) {
    #[cfg(windows)]
    if let Some((program, version)) =
        work(|w| Some((w.ready.take()?, w.item.as_ref()?.version.clone())))
    {
        installer::after_exit(&program, &version, relaunch);
    }
    #[cfg(unix)]
    if let Some(program) = work(|w| w.ready.take()) {
        platform::after_exit(&program, relaunch);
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
        let url = plinth_update::feed_url(base, FEED_FILE);
        if plinth_update::is_beta_channel_name(name) {
            beta.push(url);
        } else {
            stable.push(url);
        }
    }
    ChannelFeeds { stable, beta }
}

/// 返回首个通过验签且适用于本机的更新包。
fn check_feeds(
    feeds: &[String],
    key: &VerifyingKey,
    channel: plinth_config::UpdateChannel,
) -> Result<Item, Failure> {
    #[cfg(windows)]
    let installer = platform::current_kind().map(|kind| kind.name());
    #[cfg(not(windows))]
    let installer = None;
    // 按配置顺序尝试，首个有效响应即停止，不为成功的检查再向备用源发送请求。
    first_verified(feeds.iter().map(|feed| {
        let bytes = fetch(feed, FEED_TIMEOUT, Some(4 * 1024 * 1024))?;
        verify_appcast(
            &bytes,
            key,
            channel,
            platform::OS,
            std::env::consts::ARCH,
            installer,
        )
    }))
}

fn first_verified(
    responses: impl IntoIterator<Item = Result<Item, Failure>>,
) -> Result<Item, Failure> {
    let mut reason = None;
    for response in responses {
        match response {
            Ok(item) => return Ok(item),
            Err(failure) => remember_failure(&mut reason, failure),
        }
    }
    Err(reason.unwrap_or(Failure::Invalid))
}

#[cfg(unix)]
mod appimage;
#[cfg(any(windows, test))]
pub(crate) mod install_result;
#[cfg(windows)]
mod installer;
#[cfg(test)]
mod tests;
mod transfer;

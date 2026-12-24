//! 应用内更新：由 Sparkle 下载、验证并在退出时替换应用，手动检查沿用原生窗口。
//!
//! 主程序不链接 Sparkle：从 `Contents/Frameworks/Sparkle.framework` 加载；没有框架（例如
//! `cargo run`）、`Info.plist` 里没有更新通道（`PlinthUpdateFeeds`）时不启用。检查由应用自己安排
//! （启动后 [`FIRST_CHECK`] 秒、之后每 [`CHECK_INTERVAL`] 秒）；后台检查找到新版本时不显示窗口，
//! 准备完成后由 `install_on_quit` 提供立即重启入口。

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};

use block2::{Block, RcBlock};
use ed25519_dalek::VerifyingKey;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use plinth_config::UpdateChannel;

use super::files::{ns_string, rust_string};
use crate::plinth::{UpdateState, WindowKey};
use crate::update_feed::{
    is_core_downgrade, offer_update, public_key, remember_failure, resolve_available_channel,
    verify_appcast,
};
use crate::web::Failure;

/// 启动后第一次检查前等待的时间（秒）：留出打开窗口、恢复标签的时间。
const FIRST_CHECK: f64 = 5.0;
/// 两次检查之间的间隔（秒）：一天。
///
/// 由计时器按该间隔重复触发（`NSTimer` 的 `scheduledTimerWithTimeInterval:`）。
const CHECK_INTERVAL: f64 = 86_400.0;
/// 请求一个通道的 appcast 的等待上限（秒）；超时的通道按没有回应处理。
const FEED_TIMEOUT: f64 = 15.0;

/// 启用后的更新器。
struct Updater {
    /// `SPUStandardUpdaterController`。
    controller: Retained<AnyObject>,
    /// 既是更新器又是用户界面的委托；Sparkle 只是弱引用它，因此由本结构持有。
    delegate: Retained<AnyObject>,
    /// 稳定版通道的 appcast 地址，顺序同 `Info.plist`。
    stable_feeds: Vec<String>,
    /// 测试版通道的 appcast 地址，顺序同 `Info.plist` 中的 `PlinthUpdateBetaFeeds`。
    beta_feeds: Vec<String>,
    /// 当前选择的发布通道。
    channel: UpdateChannel,
    /// `Info.plist` 中 `SUPublicEDKey` 解析出的公钥。
    bundle_key: VerifyingKey,
    /// 上一次比出来的通道；还没比过或切换通道后用当前通道列表的第一个。
    feed: Option<String>,
    /// 仅在本次 Sparkle 会话选择「稍后提醒」后保留，切换通道即作废。
    remind_later: Option<String>,
    /// Sparkle 已安排正常退出时安装。只有它给出的这个回调能要求立即重启。
    ready: Option<(String, RcBlock<dyn Fn()>)>,
    preflight: Option<Preflight>,
}

struct Preflight {
    /// 复用回调令牌，切回原通道时也不能接受旧请求。
    id: u64,
    /// 发起手动检查的窗口。自动检查合并进来时不能抹掉它。
    requester: Option<WindowKey>,
}

impl Updater {
    fn session_active(&self) -> bool {
        // SAFETY: 控制器持有其 SPUUpdater，两个只读属性均在主线程读取。
        unsafe {
            let updater: *mut AnyObject = msg_send![&*self.controller, updater];
            let active: Bool = msg_send![updater, sessionInProgress];
            active.as_bool()
        }
    }

    fn can_check(&self) -> bool {
        // SAFETY: 只在主线程读取 SPUUpdater 的公开属性。
        unsafe {
            let updater: *mut AnyObject = msg_send![&*self.controller, updater];
            let can_check: Bool = msg_send![updater, canCheckForUpdates];
            self.ready.is_none() && can_check.as_bool()
        }
    }

    fn resolved_channel(&self) -> Option<UpdateChannel> {
        resolve_available_channel(
            self.channel,
            crate::update_feed::AvailableChannels {
                stable: !self.stable_feeds.is_empty(),
                beta: !self.beta_feeds.is_empty(),
            },
        )
    }

    fn feeds_for(&self, channel: UpdateChannel) -> &[String] {
        match channel {
            UpdateChannel::Stable => &self.stable_feeds,
            UpdateChannel::Beta => &self.beta_feeds,
        }
    }
}

/// 应用交给更新器的回调。
struct Hooks {
    /// 后台检查找到了新版本（版本号），或者提示可以收起了（`None`）。
    found: Box<dyn Fn(Option<String>)>,
    /// 更新的状态变了（开始检查、检查的结果）。
    state: Box<dyn Fn(UpdateState)>,
    /// 到了定时检查的时候：由应用按设置决定要不要调用 [`check`]。
    tick: Box<dyn Fn()>,
    /// 需要引导用户从发布页手动覆盖安装（跨核心版本退回）。
    manual: Box<dyn Fn(String)>,
}

thread_local! {
    static UPDATER: RefCell<Option<Updater>> = const { RefCell::new(None) };
    static HOOKS: RefCell<Option<Hooks>> = const { RefCell::new(None) };
    static PREFERENCES: Cell<Option<(UpdateChannel, bool)>> = const { Cell::new(None) };
}

const CHANNEL_STABLE: u8 = 0;
const CHANNEL_BETA: u8 = 1;

/// 当前更新通道的线程安全镜像：Sparkle 的 `compareVersion:toVersion:` 可能在后台线程调用。
static ACTIVE_CHANNEL: AtomicU8 = AtomicU8::new(CHANNEL_STABLE);

fn store_active_channel(channel: UpdateChannel) {
    let encoded = match channel {
        UpdateChannel::Stable => CHANNEL_STABLE,
        UpdateChannel::Beta => CHANNEL_BETA,
    };
    ACTIVE_CHANNEL.store(encoded, AtomicOrdering::Relaxed);
}

fn active_channel() -> UpdateChannel {
    match ACTIVE_CHANNEL.load(AtomicOrdering::Relaxed) {
        CHANNEL_BETA => UpdateChannel::Beta,
        _ => UpdateChannel::Stable,
    }
}

/// 切换应用内更新检查使用的版本通道（稳定版 / 测试版）。
///
/// 只能在主线程调用；若尚未初始化更新器，则暂存选择待 [`start`] 读取。
pub fn configure(channel: UpdateChannel, automatic: bool) {
    PREFERENCES.set(Some((channel, automatic)));
    let reset = UPDATER.with_borrow_mut(|updater| {
        let Some(updater) = updater.as_mut() else {
            store_active_channel(channel);
            return false;
        };
        if updater.channel == channel {
            return !automatic
                && updater
                    .preflight
                    .take_if(|p| p.requester.is_none())
                    .is_some();
        }
        if updater.ready.is_some() || updater.session_active() {
            return false;
        }
        updater.preflight = None;
        updater.channel = channel;
        updater.remind_later = None;
        updater.feed = None;
        if let Some(resolved) = updater.resolved_channel() {
            store_active_channel(resolved);
        }
        true
    });
    if reset {
        report(UpdateState::Idle);
        notify(None);
    }
}

/// 当前构建是否同时包含稳定版与测试版两个更新源。
pub fn has_both_channels() -> bool {
    UPDATER.with_borrow(|updater| {
        updater
            .as_ref()
            .is_some_and(|u| !u.stable_feeds.is_empty() && !u.beta_feeds.is_empty())
    })
}

/// 启用应用内更新，返回是否启用了；已经启用过时什么也不做，返回 `true`。
///
/// 只能在主线程、事件循环开始以后调用。
pub fn start(
    found: impl Fn(Option<String>) + 'static,
    state: impl Fn(UpdateState) + 'static,
    tick: impl Fn() + 'static,
    manual: impl Fn(String) + 'static,
) -> bool {
    if available() {
        return true;
    }
    let stable_feeds = plist_feeds("PlinthUpdateFeeds").unwrap_or_default();
    let beta_feeds = plist_feeds("PlinthUpdateBetaFeeds").unwrap_or_default();
    if stable_feeds.is_empty() && beta_feeds.is_empty() {
        return false;
    }
    let Some(bundle_key) = plist_string("SUPublicEDKey").and_then(|s| public_key(&s)) else {
        return false;
    };
    if !load_framework() {
        return false;
    }
    let Some(class) = delegate_class() else {
        return false;
    };
    let Some(controller_class) = AnyClass::get(c"SPUStandardUpdaterController") else {
        return false;
    };
    // SAFETY: 都是公开 API，在主线程调用。`new` 返回 +1 的委托，交给 `Retained`；控制器
    // `alloc` + `initWithStartingUpdater:…` 返回 +1 的对象，同样交给 `Retained`。控制器只弱引用
    // 委托，委托由 `Updater` 持有到进程结束。`performSelector:…afterDelay:` 和
    // `scheduledTimerWithTimeInterval:…` 由运行循环持有委托，计时器重复触发、不需要另外保存。
    let (controller, delegate) = unsafe {
        let delegate: *mut AnyObject = msg_send![class, new];
        let Some(delegate) = Retained::from_raw(delegate) else {
            return false;
        };
        let controller: *mut AnyObject = msg_send![controller_class, alloc];
        let controller: *mut AnyObject = msg_send![
            controller,
            initWithStartingUpdater: Bool::YES,
            updaterDelegate: &*delegate,
            userDriverDelegate: &*delegate
        ];
        let Some(controller) = Retained::from_raw(controller) else {
            return false;
        };
        let nil: *mut AnyObject = std::ptr::null_mut();
        let () = msg_send![
            &*delegate,
            performSelector: sel!(plinthTick:),
            withObject: nil,
            afterDelay: FIRST_CHECK
        ];
        let _: *mut AnyObject = msg_send![
            class!(NSTimer),
            scheduledTimerWithTimeInterval: CHECK_INTERVAL,
            target: &*delegate,
            selector: sel!(plinthTick:),
            userInfo: nil,
            repeats: Bool::YES
        ];
        (controller, delegate)
    };
    HOOKS.set(Some(Hooks {
        found: Box::new(found),
        state: Box::new(state),
        tick: Box::new(tick),
        manual: Box::new(manual),
    }));
    let channel = PREFERENCES
        .get()
        .map(|(channel, _)| channel)
        .unwrap_or_else(|| UpdateChannel::for_version(plinth_version::VERSION));
    let resolved = resolve_available_channel(
        channel,
        crate::update_feed::AvailableChannels {
            stable: !stable_feeds.is_empty(),
            beta: !beta_feeds.is_empty(),
        },
    )
    .unwrap_or(channel);
    store_active_channel(resolved);
    UPDATER.set(Some(Updater {
        controller,
        delegate,
        stable_feeds,
        beta_feeds,
        channel,
        bundle_key,
        feed: None,
        remind_later: None,
        ready: None,
        preflight: None,
    }));
    report(UpdateState::Idle);
    true
}

/// 应用内更新是否启用了（菜单里的「检查更新」据此显示）。
pub fn available() -> bool {
    UPDATER.with_borrow(Option::is_some)
}

/// Sparkle 接手后不能撤回一个已安排的安装，也不能把当前会话切换到另一条源。
pub fn locked_channel() -> Option<UpdateChannel> {
    UPDATER.with_borrow(|u| {
        let u = u.as_ref()?;
        (u.ready.is_some() || u.session_active()).then_some(u.channel)
    })
}

pub fn can_check() -> bool {
    UPDATER.with_borrow(|u| u.as_ref().is_none_or(Updater::can_check))
}

/// 仅在文档窗口全部同意退出后调用。Sparkle 异步请求 `AppKit` 退出，之前须保持事件循环运行。
pub fn restart_for_update(version: &str) -> bool {
    let handler = UPDATER.with_borrow(|u| {
        let (prepared, handler) = u.as_ref()?.ready.as_ref()?;
        (prepared == version).then(|| handler.clone())
    });
    let Some(handler) = handler else { return false };
    handler.call(());
    true
}

/// 检查更新：先同时请求各通道的 appcast，比出来以后交给 Sparkle 或手动退回引导。
///
/// 手动检查在预检失败时通知发起窗口，成功后由 Sparkle 提示。定时检查不弹窗。
pub fn check(requester: Option<WindowKey>) {
    if locked_channel().is_some() {
        // 将已推迟的原生提示带到前台，不再预检，避免覆盖正在安装的版本。
        if requester.is_some() && can_check() {
            let controller = UPDATER.with_borrow(|u| u.as_ref().map(|u| u.controller.clone()));
            if let Some(controller) = controller {
                show_native(&controller);
            }
        }
        return;
    }
    // 会话期间由外部配置指定的通道，最迟在下一次检查前应用。
    if let Some((channel, automatic)) = PREFERENCES.get() {
        configure(channel, automatic);
    }
    let start = UPDATER.with_borrow_mut(|updater| {
        let updater = updater.as_mut()?;
        if let Some(pending) = &mut updater.preflight {
            pending.requester = requester.or(pending.requester);
            return None;
        }
        let resolved = updater.resolved_channel()?;
        let feeds = updater.feeds_for(resolved).to_vec();
        if feeds.is_empty() {
            return None;
        }
        let id = RACE_SEQ.fetch_add(1, AtomicOrdering::Relaxed);
        updater.preflight = Some(Preflight { id, requester });
        store_active_channel(resolved);
        let delegate = Retained::as_ptr(&updater.delegate) as usize;
        Some((feeds, resolved, updater.bundle_key, delegate, id))
    });
    if let Some((feeds, channel, bundle_key, delegate, id)) = start {
        notify(None);
        report(UpdateState::Checking);
        race(feeds, channel, bundle_key, delegate, id);
    }
}

fn show_native(controller: &AnyObject) {
    // SAFETY: 主线程调用控制器的公开方法，不持有 UPDATER 的借用，允许同步回调。
    unsafe {
        let nil: *mut AnyObject = std::ptr::null_mut();
        let () = msg_send![controller, checkForUpdates: nil];
    }
}

#[derive(Debug, PartialEq, Eq)]
enum FeedChoice {
    SparkleFeed(String),
    ManualRollback(String),
}

type RaceOutcome = Result<FeedChoice, Failure>;

/// 一组地址只结算一次。回退提示和错误均须等所有首选地址返回。
#[derive(Default)]
struct Race {
    left: usize,
    fallback: Option<String>,
    failure: Option<Failure>,
}

impl Race {
    fn settle(&mut self, outcome: RaceOutcome) -> Option<RaceOutcome> {
        self.left = self.left.checked_sub(1)?;
        match outcome {
            Ok(feed @ FeedChoice::SparkleFeed(_)) => {
                self.left = 0;
                return Some(Ok(feed));
            }
            Ok(FeedChoice::ManualRollback(version)) => self.fallback = Some(version),
            Err(reason) => remember_failure(&mut self.failure, reason),
        }
        if self.left != 0 {
            return None;
        }
        Some(
            self.fallback
                .take()
                .map(FeedChoice::ManualRollback)
                .ok_or_else(|| self.failure.take().unwrap_or(Failure::Invalid)),
        )
    }
}

static RACE_SEQ: AtomicU64 = AtomicU64::new(1);
static RACE_RESULTS: Mutex<Vec<(u64, RaceOutcome)>> = Mutex::new(Vec::new());

fn classify_appcast_response(
    bytes: &[u8],
    feed: &str,
    channel: UpdateChannel,
    bundle_key: VerifyingKey,
) -> RaceOutcome {
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let current = plinth_version::VERSION;
    let version = verify_appcast(bytes, &bundle_key, channel, "macos", arch, None)?.version;
    if offer_update(&version, current, channel) && is_core_downgrade(&version, current) {
        return Ok(FeedChoice::ManualRollback(version));
    }
    Ok(FeedChoice::SparkleFeed(feed.to_owned()))
}

/// 并发请求 `feeds`，优先将本组验证通过的清单送回主线程（`plinthRaced:`）。
///
/// `delegate` 是委托对象的地址：委托活到进程结束，后台线程上的回调只拿它发消息回主线程。
fn race(
    feeds: Vec<String>,
    channel: UpdateChannel,
    bundle_key: VerifyingKey,
    delegate: usize,
    id: u64,
) {
    let state = Arc::new(Mutex::new(Race {
        left: feeds.len(),
        ..Race::default()
    }));
    // SAFETY: `NSURLSession`、`NSURL`、`NSURLRequest` 是公开 API，可在任意线程使用。请求和任务
    // 由会话持有到完成。完成回调在会话的后台队列上执行：只读 `data`、`response`、`error`（回调
    // 期间有效），再用 `performSelectorOnMainThread:` 把结果令牌交给主线程；送回的 NSString 由该方法
    // 持有到送达。
    unsafe {
        let session: *mut AnyObject = msg_send![class!(NSURLSession), sharedSession];
        let Some(session) = session.as_ref() else {
            return finish(delegate, id, Err(Failure::Network));
        };
        for feed in feeds {
            let url = ns_string(&feed)
                .map(|s| -> *mut AnyObject { msg_send![class!(NSURL), URLWithString: &*s] })
                .filter(|url| !url.is_null());
            let Some(url) = url else {
                settle(&state, delegate, id, Err(Failure::Invalid));
                continue;
            };
            // NSURLRequestReloadIgnoringLocalCacheData = 1：每次都取最新的 appcast。
            let request: *mut AnyObject = msg_send![
                class!(NSURLRequest),
                requestWithURL: url,
                cachePolicy: 1usize,
                timeoutInterval: FEED_TIMEOUT
            ];
            if request.is_null() {
                settle(&state, delegate, id, Err(Failure::Invalid));
                continue;
            }
            let pending = Arc::clone(&state);
            let handler = RcBlock::new(
                move |data: *mut AnyObject, response: *mut AnyObject, error: *mut AnyObject| {
                    let outcome = if error.is_null() {
                        appcast_bytes(data.as_ref(), response.as_ref()).and_then(|bytes| {
                            classify_appcast_response(bytes, &feed, channel, bundle_key)
                        })
                    } else {
                        Err(Failure::Network)
                    };
                    settle(&pending, delegate, id, outcome);
                },
            );
            let task: *mut AnyObject =
                msg_send![session, dataTaskWithRequest: request, completionHandler: &*handler];
            if let Some(task) = task.as_ref() {
                let () = msg_send![task, resume];
            } else {
                settle(&state, delegate, id, Err(Failure::Network));
            }
        }
    }

    fn settle(state: &Mutex<Race>, delegate: usize, id: u64, outcome: RaceOutcome) {
        let result = state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .settle(outcome);
        if let Some(result) = result {
            finish(delegate, id, result);
        }
    }

    /// 把结果登记并把令牌送回主线程上的委托。
    fn finish(delegate: usize, id: u64, outcome: RaceOutcome) {
        if let Ok(mut results) = RACE_RESULTS.lock() {
            results.push((id, outcome));
        }
        let token = ns_string(&id.to_string());
        let token: *const AnyObject = token.as_deref().map_or(std::ptr::null(), |f| f as *const _);
        // SAFETY: `delegate` 是委托对象的地址，委托活到进程结束；`performSelectorOnMainThread:`
        // 可在任意线程调用，会持有 `token` 直到在主线程上送达。
        unsafe {
            let delegate = delegate as *mut AnyObject;
            let () = msg_send![
                delegate,
                performSelectorOnMainThread: sel!(plinthRaced:),
                withObject: token,
                waitUntilDone: Bool::NO
            ];
        }
    }
}

/// HTTP 错误先按请求失败处理，签名和清单内容由共用校验器检查。
///
/// # Safety
///
/// `data`、`response` 为空或指向回调期间有效的 `NSData`、`NSURLResponse`。
unsafe fn appcast_bytes<'a>(
    data: Option<&'a AnyObject>,
    response: Option<&AnyObject>,
) -> Result<&'a [u8], Failure> {
    // SAFETY: 由调用方保证两个指针为空或有效；`bytes` 指向 `length` 个字节，在 `data` 释放前有效。
    unsafe {
        if let Some(response) = response {
            let http: Bool = msg_send![response, respondsToSelector: sel!(statusCode)];
            if http.as_bool() {
                let status: isize = msg_send![response, statusCode];
                if status != 200 {
                    return Err(if status == 407 {
                        Failure::ProxyAuth
                    } else {
                        Failure::Server
                    });
                }
            }
        }
        let data = data.ok_or(Failure::Invalid)?;
        let len: usize = msg_send![data, length];
        // NSData.bytes 的 Objective-C 类型是 const void *，不能按 C 字符串接收。
        let bytes: *const std::ffi::c_void = msg_send![data, bytes];
        if bytes.is_null() || len == 0 || len > 4 * 1024 * 1024 {
            return Err(Failure::Invalid);
        }
        Ok(std::slice::from_raw_parts(bytes.cast::<u8>(), len))
    }
}

/// 读 `Info.plist` 里名为 `name` 的字符串项；没有这一项或不是字符串时返回 `None`。
fn plist_string(name: &str) -> Option<String> {
    let key = ns_string(name)?;
    // SAFETY: `mainBundle`、`objectForInfoDictionaryKey:` 是公开 API；先确认是 NSString 再拷贝。
    unsafe {
        let bundle: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        let bundle = bundle.as_ref()?;
        let value: *mut AnyObject = msg_send![bundle, objectForInfoDictionaryKey: &*key];
        let value = value.as_ref()?;
        let is_string: Bool = msg_send![value, isKindOfClass: class!(NSString)];
        is_string.as_bool().then(|| rust_string(value)).flatten()
    }
}

/// 读 `Info.plist` 里名为 `name` 的更新通道列表；没有这一项时返回 `None`。
fn plist_feeds(name: &str) -> Option<Vec<String>> {
    let key = ns_string(name)?;
    // SAFETY: `mainBundle`、`objectForInfoDictionaryKey:`、`count`、`objectAtIndex:` 是公开 API；
    // 取出的数组和字符串由主程序包持有，调用期间有效。先确认是 NSArray、元素是 NSString。
    unsafe {
        let bundle: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        let bundle = bundle.as_ref()?;
        let array: *mut AnyObject = msg_send![bundle, objectForInfoDictionaryKey: &*key];
        let array = array.as_ref()?;
        let is_array: Bool = msg_send![array, isKindOfClass: class!(NSArray)];
        if !is_array.as_bool() {
            return None;
        }
        let count: usize = msg_send![array, count];
        let mut feeds = Vec::with_capacity(count);
        for i in 0..count {
            let item: *mut AnyObject = msg_send![array, objectAtIndex: i];
            let Some(item) = item.as_ref() else {
                continue;
            };
            let is_string: Bool = msg_send![item, isKindOfClass: class!(NSString)];
            if is_string.as_bool()
                && let Some(feed) = rust_string(item)
            {
                feeds.push(feed);
            }
        }
        Some(feeds)
    }
}

/// 加载应用包里的 `Sparkle.framework`，返回是否加载了。
fn load_framework() -> bool {
    // SAFETY: `NSBundle` 的公开 API，在主线程调用；取出的路径字符串由主程序包持有，拷贝后不再
    // 使用。`load` 加载框架里的类，重复调用时直接返回。
    unsafe {
        let main: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        let Some(main) = main.as_ref() else {
            return false;
        };
        let frameworks: *mut AnyObject = msg_send![main, privateFrameworksPath];
        let Some(frameworks) = frameworks.as_ref().and_then(|p| rust_string(p)) else {
            return false;
        };
        let Some(path) = ns_string(&format!("{frameworks}/Sparkle.framework")) else {
            return false;
        };
        let bundle: *mut AnyObject = msg_send![class!(NSBundle), bundleWithPath: &*path];
        let Some(bundle) = bundle.as_ref() else {
            return false;
        };
        let loaded: Bool = msg_send![bundle, load];
        loaded.as_bool()
    }
}

/// 委托类 `PlinthUpdateDelegate`：给 Sparkle 选通道、接管后台检查找到新版本时的提示，以及
/// 本模块自己的定时检查（`plinthTick:`）和比通道的结果（`plinthRaced:`）。
///
/// Sparkle 的协议在框架加载以后才有，因此加载以后再注册；注册失败时返回 `None`。
fn delegate_class() -> Option<&'static AnyClass> {
    if let Some(class) = AnyClass::get(c"PlinthUpdateDelegate") {
        return Some(class);
    }
    let mut builder = ClassBuilder::new(c"PlinthUpdateDelegate", class!(NSObject))?;
    for protocol in [
        c"SPUUpdaterDelegate",
        c"SPUStandardUserDriverDelegate",
        c"SUVersionComparison",
    ] {
        if let Some(protocol) = AnyProtocol::get(protocol) {
            builder.add_protocol(protocol);
        }
    }
    type Feed = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject;
    type Flag = extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool;
    type Scheduled = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool;
    type WillShow = extern "C-unwind" fn(*mut AnyObject, Sel, Bool, *mut AnyObject, *mut AnyObject);
    type Compare =
        extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject) -> isize;
    type One = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);
    type Two = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject);
    type Proceed = extern "C-unwind" fn(
        *mut AnyObject,
        Sel,
        *mut AnyObject,
        *mut AnyObject,
        isize,
        *mut *mut AnyObject,
    ) -> Bool;
    type OnQuit = extern "C-unwind" fn(
        *mut AnyObject,
        Sel,
        *mut AnyObject,
        *mut AnyObject,
        *mut Block<dyn Fn()>,
    ) -> Bool;
    type Choice = extern "C-unwind" fn(
        *mut AnyObject,
        Sel,
        *mut AnyObject,
        isize,
        *mut AnyObject,
        *mut AnyObject,
    );
    type None0 = extern "C-unwind" fn(*mut AnyObject, Sel);
    // SAFETY: 每个 `extern "C-unwind"` 函数的参数依次为 self、_cmd 与对应 Objective-C 方法声明的
    // 其余参数，返回类型也一致（例如 `feed_url` 返回 NSString）；方法都在 `builder.register()`
    // 之前添加，Sparkle 按类型编码调用时不会读错参数。
    unsafe {
        builder.add_method(sel!(feedURLStringForUpdater:), feed_url as Feed);
        builder.add_method(
            sel!(versionComparatorForUpdater:),
            version_comparator as Feed,
        );
        builder.add_method(sel!(compareVersion:toVersion:), compare_version as Compare);
        builder.add_method(
            sel!(supportsGentleScheduledUpdateReminders),
            gentle_reminders as Flag,
        );
        builder.add_method(
            sel!(standardUserDriverShouldHandleShowingScheduledUpdate:andInImmediateFocus:),
            show_scheduled as Scheduled,
        );
        builder.add_method(
            sel!(standardUserDriverWillHandleShowingUpdate:forUpdate:state:),
            will_show as WillShow,
        );
        builder.add_method(
            sel!(standardUserDriverDidReceiveUserAttentionForUpdate:),
            attended as One,
        );
        builder.add_method(
            sel!(standardUserDriverWillFinishUpdateSession),
            finished as None0,
        );
        builder.add_method(
            sel!(updater:userDidMakeChoice:forUpdate:state:),
            user_choice as Choice,
        );
        builder.add_method(sel!(updater:didFindValidUpdate:), found_update as Two);
        builder.add_method(
            sel!(updater:shouldProceedWithUpdate:updateCheck:error:),
            should_proceed as Proceed,
        );
        builder.add_method(
            sel!(updater:willInstallUpdateOnQuit:immediateInstallationBlock:),
            install_on_quit as OnQuit,
        );
        builder.add_method(sel!(updaterDidNotFindUpdate:), no_update as One);
        builder.add_method(sel!(updater:didAbortWithError:), aborted as Two);
        builder.add_method(sel!(plinthTick:), tick as One);
        builder.add_method(sel!(plinthRaced:), raced as One);
    }
    Some(builder.register())
}

/// `- (NSString *)feedURLStringForUpdater:`：比出来的通道，还没比过时是第一个。
extern "C-unwind" fn feed_url(
    _this: *mut AnyObject,
    _cmd: Sel,
    _: *mut AnyObject,
) -> *mut AnyObject {
    let feed = UPDATER.with_borrow(|updater| {
        let updater = updater.as_ref()?;
        updater.feed.clone().or_else(|| {
            let resolved = updater.resolved_channel()?;
            updater.feeds_for(resolved).first().cloned()
        })
    });
    feed.and_then(|f| ns_string(&f))
        .map_or(std::ptr::null_mut(), Retained::autorelease_return)
}

/// `- (id<SUVersionComparison>)versionComparatorForUpdater:`：按当前通道比较版本，允许从测试版切回稳定版时直接降级安装最新正式版。
extern "C-unwind" fn version_comparator(
    this: *mut AnyObject,
    _cmd: Sel,
    _: *mut AnyObject,
) -> *mut AnyObject {
    this
}

/// `- (NSComparisonResult)compareVersion:(NSString *)versionA toVersion:(NSString *)versionB`：
/// 可在后台线程被 Sparkle 调用，按当前更新通道返回 `NSOrderedAscending`（-1）、`NSOrderedSame`（0）或 `NSOrderedDescending`（1）。
extern "C-unwind" fn compare_version(
    _this: *mut AnyObject,
    _cmd: Sel,
    version_a: *mut AnyObject,
    version_b: *mut AnyObject,
) -> isize {
    // SAFETY: `version_a` 与 `version_b` 由 Sparkle 传入，为空或在比较回调期间指向有效的 `NSString`。
    let (a, b) = unsafe {
        (
            version_a.as_ref().and_then(|v| rust_string(v)),
            version_b.as_ref().and_then(|v| rust_string(v)),
        )
    };
    let (Some(a), Some(b)) = (a, b) else {
        return 0;
    };
    match plinth_config::compare_versions_for_channel(&a, &b, active_channel()) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// `supportsGentleScheduledUpdateReminders`：后台检查找到的新版本由应用自己提示。
extern "C-unwind" fn gentle_reminders(_this: *mut AnyObject, _cmd: Sel) -> Bool {
    Bool::YES
}

/// 后台检查找到新版本时 Sparkle 不显示更新窗口，由应用提示。
extern "C-unwind" fn show_scheduled(
    _this: *mut AnyObject,
    _cmd: Sel,
    _update: *mut AnyObject,
    _immediate: Bool,
) -> Bool {
    Bool::NO
}

/// Sparkle 即将显示一个更新：由应用处理的（后台检查找到的）不显示窗口，在主窗口显示入口。
extern "C-unwind" fn will_show(
    _this: *mut AnyObject,
    _cmd: Sel,
    handled: Bool,
    update: *mut AnyObject,
    _state: *mut AnyObject,
) {
    if handled.as_bool() {
        return;
    }
    notify(Some(version_of(update).unwrap_or_default()));
}

/// 更新项 `item`（`SUAppcastItem`）给用户看的版本号。
fn version_of(item: *mut AnyObject) -> Option<String> {
    // SAFETY: `item` 为空或是回调期间有效的 `SUAppcastItem`，`displayVersionString` 是它的公开
    // 属性（NSString），先判空再拷贝。
    unsafe {
        item.as_ref().and_then(|item| {
            let version: *mut AnyObject = msg_send![item, displayVersionString];
            version.as_ref().and_then(|v| rust_string(v))
        })
    }
}

/// 用户已经看到了更新窗口：收起状态栏上的提示。
extern "C-unwind" fn attended(_this: *mut AnyObject, _cmd: Sel, _update: *mut AnyObject) {
    notify(None);
}

// SPUUserUpdateState.h 中的两个 NSInteger 枚举。安装阶段的推迟表示退出时安装。
const CHOICE_DISMISS: isize = 2;

fn remind_later(choice: isize, stage: Option<isize>) -> bool {
    choice == CHOICE_DISMISS && matches!(stage, Some(0 | 1))
}

extern "C-unwind" fn user_choice(
    _this: *mut AnyObject,
    _cmd: Sel,
    _updater: *mut AnyObject,
    choice: isize,
    item: *mut AnyObject,
    state: *mut AnyObject,
) {
    // SAFETY: Sparkle 保证 SPUUserUpdateState 在本次回调中有效，stage 为 NSInteger。
    let stage = unsafe { state.as_ref().map(|s| -> isize { msg_send![s, stage] }) };
    UPDATER.with_borrow_mut(|updater| {
        if let Some(updater) = updater {
            updater.remind_later = if updater.feed.is_some() && remind_later(choice, stage) {
                version_of(item)
            } else {
                None
            };
        }
    });
}

/// 用户选择稍后提醒时，原生窗口关闭后仍可从主窗口重新进入。
extern "C-unwind" fn finished(_this: *mut AnyObject, _cmd: Sel) {
    let reminder = UPDATER.with_borrow_mut(|u| u.as_mut()?.remind_later.take());
    notify(reminder);
}

/// Sparkle 会重新请求清单。在下载前复核后台检查权限和实际选中的版本。
extern "C-unwind" fn should_proceed(
    _this: *mut AnyObject,
    _cmd: Sel,
    _updater: *mut AnyObject,
    item: *mut AnyObject,
    check: isize,
    error: *mut *mut AnyObject,
) -> Bool {
    const BACKGROUND: isize = 1; // SPUUpdateCheckUpdatesInBackground
    if check != BACKGROUND {
        return Bool::YES;
    }
    let allowed = UPDATER.with_borrow(|u| {
        u.as_ref()
            .is_some_and(|u| PREFERENCES.get() == Some((u.channel, true)))
    });
    // SAFETY: Sparkle 在委托调用期间提供有效的 SUAppcastItem 和可选的 NSError 输出指针。
    unsafe {
        let version: *mut AnyObject = msg_send![item, versionString];
        if allowed
            && version
                .as_ref()
                .and_then(|v| rust_string(v))
                .is_some_and(|v| {
                    offer_update(&v, plinth_version::VERSION, active_channel())
                        && !is_core_downgrade(&v, plinth_version::VERSION)
                })
        {
            return Bool::YES;
        }
        if let Some(out) = error.as_mut()
            && let Some(domain) = ns_string("NSCocoaErrorDomain")
        {
            let nil: *mut AnyObject = std::ptr::null_mut();
            *out = msg_send![class!(NSError), errorWithDomain: &*domain, code: USER_CANCELLED, userInfo: nil];
        }
    }
    Bool::NO
}

const USER_CANCELLED: isize = 3072; // NSUserCancelledError

/// Sparkle 完成校验和安装准备后才调用。返回 YES 让它保留会话，普通退出照常安装。
extern "C-unwind" fn install_on_quit(
    _this: *mut AnyObject,
    _cmd: Sel,
    _updater: *mut AnyObject,
    item: *mut AnyObject,
    handler: *mut Block<dyn Fn()>,
) -> Bool {
    let Some(version) = version_of(item).filter(|v| !v.is_empty()) else {
        return Bool::NO;
    };
    // SAFETY: Sparkle 在本次委托调用中传入有效的 void (^)(void)，跨调用保存必须复制。
    let Some(handler) = (unsafe { RcBlock::copy(handler) }) else {
        return Bool::NO;
    };
    let accepted = UPDATER.with_borrow_mut(|u| {
        let Some(u) = u else { return false };
        if u.feed.is_none() {
            return false;
        }
        u.remind_later = None;
        u.ready = Some((version.clone(), handler));
        true
    });
    if accepted {
        report(UpdateState::Ready(version));
    }
    Bool::new(accepted)
}

/// 找到新版本还不能立即安装，不在此处发送主窗口提示。
extern "C-unwind" fn found_update(
    _this: *mut AnyObject,
    _cmd: Sel,
    _updater: *mut AnyObject,
    item: *mut AnyObject,
) {
    report(UpdateState::Found(version_of(item).unwrap_or_default()));
}

/// 已是最新版本。
extern "C-unwind" fn no_update(_this: *mut AnyObject, _cmd: Sel, _updater: *mut AnyObject) {
    notify(None);
    report(UpdateState::Latest);
}

/// 这一轮检查或更新中止了。
///
/// 没有新版本（`SUNoUpdateError`，1001）也会走到这里，状态已由
/// [`no_update`] 记下；用户取消安装（`SUInstallationCanceledError`，4007）不算失败。
extern "C-unwind" fn aborted(
    _this: *mut AnyObject,
    _cmd: Sel,
    _updater: *mut AnyObject,
    error: *mut AnyObject,
) {
    // SAFETY: `error` 为空或是回调期间有效的 NSError，`code` 是它的公开属性。
    let code = unsafe { error.as_ref().map(|e| -> isize { msg_send![e, code] }) };
    UPDATER.with_borrow_mut(|u| u.as_mut()?.ready.take());
    notify(None);
    match code {
        Some(1001) => {}
        Some(4007 | USER_CANCELLED) => report(UpdateState::Idle),
        _ => report(UpdateState::Failed {
            reason: None,
            requester: None,
        }),
    }
}

/// 到了定时检查的时候。
extern "C-unwind" fn tick(_this: *mut AnyObject, _cmd: Sel, _timer: *mut AnyObject) {
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks {
            (hooks.tick)();
        }
    });
}

/// 比通道的结果送回主线程：记下胜出的通道，再交给 Sparkle 检查或弹出手动退回引导。
///
/// 预检失败时不调用 Sparkle，只有手动检查向发起窗口报告原因。
extern "C-unwind" fn raced(_this: *mut AnyObject, _cmd: Sel, token: *mut AnyObject) {
    // SAFETY: `token` 为空或是送达期间有效的 NSString。
    let Some((id, outcome)) = (unsafe { token.as_ref().and_then(|f| rust_string(f)) })
        .and_then(|id| id.parse::<u64>().ok())
        .and_then(|id| {
            let mut results = RACE_RESULTS.lock().ok()?;
            let pos = results.iter().position(|(k, _)| *k == id)?;
            Some(results.swap_remove(pos))
        })
    else {
        return;
    };
    let Some((controller, requester)) = UPDATER.with_borrow_mut(|updater| {
        let updater = updater.as_mut()?;
        let pending = updater.preflight.take_if(|p| p.id == id)?;
        updater.feed = match &outcome {
            Ok(FeedChoice::SparkleFeed(url)) => Some(url.clone()),
            _ => None,
        };
        Some((updater.controller.clone(), pending.requester))
    }) else {
        return;
    };
    match outcome {
        Ok(FeedChoice::ManualRollback(version)) => {
            report(UpdateState::Found(version.clone()));
            if requester.is_some() {
                notify(None);
                prompt_manual(version);
            } else {
                notify(Some(version));
            }
            return;
        }
        Err(reason) => {
            notify(None);
            report(UpdateState::check_failed(reason, requester));
            return;
        }
        Ok(FeedChoice::SparkleFeed(_)) => {}
    }
    if requester.is_some() {
        show_native(&controller);
    } else {
        // SAFETY: 主线程调用公开方法，此时已经释放 UPDATER 的借用。
        unsafe {
            let updater: *mut AnyObject = msg_send![&*controller, updater];
            let () = msg_send![updater, checkForUpdatesInBackground];
        }
    }
}

/// 通知应用弹出手动退回正式版的下载引导。
fn prompt_manual(version: String) {
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks {
            (hooks.manual)(version);
        }
    });
}

/// 把更新的状态交给应用。
fn report(state: UpdateState) {
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks {
            (hooks.state)(state);
        }
    });
}

/// 把找到的版本（或收起提示）交给应用。
fn notify(version: Option<String>) {
    HOOKS.with_borrow(|hooks| {
        if let Some(hooks) = hooks {
            (hooks.found)(version);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remind_only_for_deferred_updates_before_installation() {
        assert!(remind_later(CHOICE_DISMISS, Some(0)));
        assert!(remind_later(CHOICE_DISMISS, Some(1)));
        assert!(!remind_later(CHOICE_DISMISS, Some(2)));
        assert!(!remind_later(CHOICE_DISMISS, None));
        assert!(!remind_later(0, Some(0)));
        assert!(!remind_later(1, Some(0)));
    }

    #[test]
    fn update_check_reads_native_response_bytes_including_embedded_nul() {
        objc2::rc::autoreleasepool(|_| {
            let bytes = b"<rss>\0</rss>";
            // SAFETY: NSData copies the slice. The response is borrowed only inside this pool.
            unsafe {
                let data: *mut AnyObject = msg_send![
                    class!(NSData),
                    dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(),
                    length: bytes.len()
                ];
                assert_eq!(appcast_bytes(data.as_ref(), None), Ok(bytes.as_slice()));
                assert_eq!(appcast_bytes(None, None), Err(Failure::Invalid));
            }
        });
    }

    #[test]
    fn update_check_signature_error_survives_faster_and_slower_failed_mirrors() {
        for failures in [
            [Failure::Server, Failure::UpdateSignature],
            [Failure::UpdateSignature, Failure::Network],
        ] {
            let mut race = Race {
                left: 2,
                ..Race::default()
            };
            let [first, second] = failures;
            assert_eq!(race.settle(Err(first)), None);
            assert_eq!(
                race.settle(Err(second)),
                Some(Err(Failure::UpdateSignature))
            );
            assert_eq!(race.settle(Err(Failure::Timeout)), None);
        }
    }

    #[test]
    fn update_check_failed_mirror_never_overrides_installable_or_rollback() {
        let rollback = || Ok(FeedChoice::ManualRollback("0.0.11".into()));
        let valid = || Ok(FeedChoice::SparkleFeed("verified".into()));
        let mut race = Race {
            left: 4,
            ..Race::default()
        };
        assert_eq!(race.settle(rollback()), None);
        assert_eq!(race.settle(Err(Failure::UpdateSignature)), None);
        assert_eq!(race.settle(valid()), Some(valid()));
        assert_eq!(race.settle(Err(Failure::Server)), None);
        let mut race = Race {
            left: 2,
            ..Race::default()
        };
        assert_eq!(race.settle(rollback()), None);
        assert_eq!(race.settle(Err(Failure::Network)), Some(rollback()));
    }

    #[test]
    fn update_check_distinguishes_invalid_content_and_untrusted_feed() {
        let key = public_key(crate::update_feed::LEGACY_PUBLIC_KEY).unwrap();
        let check = |bytes| classify_appcast_response(bytes, "local", UpdateChannel::Beta, key);
        assert_eq!(check(b"<html>server error</html>"), Err(Failure::Invalid));
        assert_eq!(check(b"<rss/>"), Err(Failure::UpdateSignature));
        let wrong = include_bytes!("../../../../release/tests/appcasts/0.1.0-beta.7.xml");
        assert_eq!(check(wrong), Err(Failure::UpdateSignature));
    }
}

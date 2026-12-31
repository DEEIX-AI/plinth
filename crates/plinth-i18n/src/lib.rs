//! 界面文案的多语言支持：界面语言的选择、消息的查找和格式化。
//!
//! 文案以 Fluent 格式写在 `locales/<语言标签>/<领域>.ftl`，编译时嵌入程序。代码以消息 id 引用文案：
//! `t!("id")` 返回 `&'static str`，`t!("id", name = value)` 代入参数后返回 `String`。

mod catalog;
mod language_pack;
mod variables;
pub use language_pack::{LanguageCoverage, check_language_pack};
mod locale;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use fluent_bundle::FluentResource;
use fluent_bundle::concurrent::FluentBundle;

#[doc(hidden)]
pub use fluent_bundle::FluentArgs;
pub use locale::{Locale, LocaleChoice};

/// 一种语言的全部消息。
type Bundle = FluentBundle<FluentResource>;

/// 外部语言包覆盖状态。
struct ExternalOverlay {
    tag: String,
    bundle: Bundle,
    cache: RwLock<HashMap<&'static str, &'static str>>,
}

/// 当前界面语言在 [`Locale::ALL`] 中的序号。
static CURRENT: AtomicU8 = AtomicU8::new(0);

/// 语言与外部覆盖层的单调修订号，切换语言或加载/卸载语言包时递增。
static LOCALE_REV: AtomicU64 = AtomicU64::new(1);

/// 当前外部覆盖层的修订号；为 `0` 时表示未启用外部语言包（走内置无锁快路径）。
static OVERLAY_REV: AtomicU64 = AtomicU64::new(0);

/// 当前激活的外部语言包。
static OVERLAY: RwLock<Option<Arc<ExternalOverlay>>> = RwLock::new(None);

/// 字符串驻留池，避免重复切换外部语言包时无限泄漏内存。
static INTERNER: OnceLock<RwLock<HashMap<String, &'static str>>> = OnceLock::new();

/// 返回当前界面语言与外部语言包状态的单调修订号。
pub fn locale_rev() -> u64 {
    LOCALE_REV.load(Ordering::Acquire)
}

/// 返回当前启用的外部语言包 BCP 47 标签；未启用时返回 `None`。
pub fn external_locale() -> Option<String> {
    if OVERLAY_REV.load(Ordering::Acquire) == 0 {
        return None;
    }
    OVERLAY
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|overlay| overlay.tag.clone())
}

/// 设定界面语言，之后的查找都使用这种语言。
pub fn set_locale(locale: Locale) {
    CURRENT.store(locale.index() as u8, Ordering::Relaxed);
    LOCALE_REV.fetch_add(1, Ordering::AcqRel);
}

/// 启用外部 Fluent 语言包覆盖；缺失、参数不兼容或无法格式化的消息优先回退至英文 [`Locale::FALLBACK`]。
///
/// # Errors
///
/// 当 `tag` 不是合法的 BCP 47 语言标签，或语言包格式无效、键重复、没有可用消息时返回错误，
/// 并且不会破坏当前正在使用的语言状态。
pub fn set_external_locale(tag: &str, sources: &[(&str, &str)]) -> Result<(), String> {
    let (bundle, _) = language_pack::checked_bundle(tag, sources)?;
    let overlay = Arc::new(ExternalOverlay {
        tag: tag.to_owned(),
        bundle,
        cache: RwLock::new(HashMap::new()),
    });
    *OVERLAY
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(overlay);
    let rev = LOCALE_REV.fetch_add(1, Ordering::AcqRel) + 1;
    OVERLAY_REV.store(rev.max(1), Ordering::Release);
    Ok(())
}

/// 清除外部语言包覆盖，恢复为内置无锁语言包路径。
pub fn clear_external_locale() {
    if OVERLAY_REV.swap(0, Ordering::AcqRel) != 0
        || OVERLAY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    {
        *OVERLAY
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        LOCALE_REV.fetch_add(1, Ordering::AcqRel);
    }
}

/// 返回当前的界面语言。
pub fn locale() -> Locale {
    Locale::ALL[usize::from(CURRENT.load(Ordering::Relaxed))]
}

/// 返回 `locale` 的消息集合；首次使用时解析该语言的全部 `.ftl` 文件。
///
/// # Panics
///
/// 语言包有语法错误或重复的消息 id 时 panic；测试覆盖每个语言包，发布的程序中不会出现。
fn bundle(locale: Locale) -> &'static Bundle {
    static BUNDLES: [OnceLock<Bundle>; Locale::COUNT] = [const { OnceLock::new() }; Locale::COUNT];
    BUNDLES[locale.index()].get_or_init(|| {
        let mut bundle = Bundle::new_concurrent(vec![locale.langid()]);
        // 不在代入的参数两侧插入 Unicode 方向隔离符（U+2068、U+2069）：两种语言都是从左到右书写，
        // 隔离符会作为不可见字符进入复制的文本和宽度计算。
        bundle.set_use_isolating(false);
        for (file, source) in catalog::sources(locale) {
            let resource = FluentResource::try_new((*source).to_owned())
                .unwrap_or_else(|(_, errors)| panic!("{}/{file}.ftl：{errors:?}", locale.tag()));
            bundle
                .add_resource(resource)
                .unwrap_or_else(|errors| panic!("{}/{file}.ftl：{errors:?}", locale.tag()));
        }
        bundle
    })
}

/// 所有消息都能用的变量 `$platform`：当前系统的名称，取 `macos`、`windows` 或 `linux`。
///
/// 其他类 Unix 系统也记为 `linux`。用于各系统叫法不同的词，例如 `common-trash`（「废纸篓」与
/// 「回收站」）。
pub const PLATFORM: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(windows) {
    "windows"
} else {
    "linux"
};

/// 在 `locale` 中查找消息 `id` 并代入 `args`，总是额外带上 [`PLATFORM`]。
///
/// 当前语言缺少该消息时改用源语言 [`Locale::SOURCE`]；两者都没有时返回 `id` 本身，
/// 使界面上出现可辨认的 id 而不是空白。
fn lookup(locale: Locale, id: &str, args: Option<&FluentArgs>) -> String {
    let mut all = FluentArgs::new();
    all.set("platform", PLATFORM);
    for (name, value) in args.into_iter().flat_map(FluentArgs::iter) {
        all.set(name.to_owned(), value.clone());
    }
    for locale in [locale, Locale::SOURCE] {
        let bundle = bundle(locale);
        if let Some(pattern) = bundle.get_message(id).and_then(|message| message.value()) {
            let mut errors = Vec::new();
            let text = bundle.format_pattern(pattern, Some(&all), &mut errors);
            debug_assert!(errors.is_empty(), "{}：{id}：{errors:?}", locale.tag());
            return text.into_owned();
        }
    }
    id.to_owned()
}

fn intern_static(text: String) -> &'static str {
    let lock = INTERNER.get_or_init(|| RwLock::new(HashMap::new()));
    if let Some(&existing) = lock
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(text.as_str())
    {
        return existing;
    }
    let mut map = lock
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&existing) = map.get(text.as_str()) {
        return existing;
    }
    let leaked: &'static str = Box::leak(text.into_boxed_str());
    map.insert(leaked.to_owned(), leaked);
    leaked
}

fn format_with_overlay(overlay: &ExternalOverlay, id: &str, args: Option<&FluentArgs>) -> String {
    let mut all = FluentArgs::new();
    all.set("platform", PLATFORM);
    for (name, value) in args.into_iter().flat_map(FluentArgs::iter) {
        all.set(name.to_owned(), value.clone());
    }
    if let Some(pattern) = overlay
        .bundle
        .get_message(id)
        .and_then(|message| message.value())
    {
        let mut errors = Vec::new();
        let text = overlay
            .bundle
            .format_pattern(pattern, Some(&all), &mut errors);
        if errors.is_empty() {
            return text.into_owned();
        }
    }
    lookup(Locale::FALLBACK, id, args)
}

fn lookup_overlay_static(id: &'static str) -> &'static str {
    let overlay = OVERLAY
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let Some(overlay) = overlay else {
        return intern_static(lookup(locale(), id, None));
    };
    if let Some(&cached) = overlay
        .cache
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(id)
    {
        return cached;
    }
    let formatted = format_with_overlay(&overlay, id, None);
    let interned = intern_static(formatted);
    overlay
        .cache
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(id, interned);
    interned
}

/// 在当前语言中查找消息 `id` 并代入 `args`，供 [`t!`] 的带参数形式调用。
#[doc(hidden)]
pub fn format(id: &str, args: &FluentArgs) -> String {
    if OVERLAY_REV.load(Ordering::Acquire) != 0
        && let Some(overlay) = OVERLAY
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    {
        return format_with_overlay(&overlay, id, Some(args));
    }
    lookup(locale(), id, Some(args))
}

/// 不带参数的消息在一处调用点上的查找结果，每种语言各占一个槽位，供 [`t!`] 调用。
///
/// 结果在首次查找时生成并在程序生命周期内保留。调用点数量和语言数量都是固定的，
/// 占用内存有上限；内置语言下不加锁、不分配内存，可在每帧的绘制中调用。
#[doc(hidden)]
pub struct Slot([OnceLock<&'static str>; Locale::COUNT]);

impl Slot {
    /// 返回尚未查找过的槽位。
    #[allow(
        clippy::new_without_default,
        reason = "construction requires external parameters or stays explicit"
    )]
    pub const fn new() -> Self {
        Slot([const { OnceLock::new() }; Locale::COUNT])
    }

    /// 返回消息 `id` 在当前语言中的文本。
    pub fn get(&self, id: &'static str) -> &'static str {
        if OVERLAY_REV.load(Ordering::Acquire) != 0 {
            return lookup_overlay_static(id);
        }
        self.builtin(locale(), id)
    }

    /// 只查随应用发布的可信消息，跳过外部语言覆盖。
    pub fn builtin(&self, locale: Locale, id: &'static str) -> &'static str {
        self.0[locale.index()].get_or_init(|| lookup(locale, id, None).leak())
    }
}

/// 按消息 id 取得当前语言的界面文案。
///
/// - `t!("id")`：不带参数的消息，返回 `&'static str`。
/// - `t!("id", name = value, …)`：代入参数后返回 `String`。参数值可以是字符串或数字，
///   数字参数参与 Fluent 的复数选择（英文的单复数等）。
#[macro_export]
macro_rules! t {
    ($id:literal) => {{
        static SLOT: $crate::Slot = $crate::Slot::new();
        SLOT.get($id)
    }};
    ($id:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut args = $crate::FluentArgs::new();
        $(args.set(stringify!($name), $value);)+
        $crate::format($id, &args)
    }};
}

/// 外部语言下整组敏感提示使用内置英文，与普通消息缺键回退一致。
pub fn trusted_locale() -> Locale {
    if OVERLAY_REV.load(Ordering::Acquire) == 0 {
        locale()
    } else {
        Locale::FALLBACK
    }
}

/// 为 [`trusted!`] 格式化内置文案。
#[doc(hidden)]
pub fn format_trusted(id: &str, args: &FluentArgs) -> String {
    lookup(trusted_locale(), id, Some(args))
}

/// 读取敏感操作的标题、说明和按钮，不使用插件提供的译文。
#[macro_export]
macro_rules! trusted {
    ($id:literal) => {{
        static SLOT: $crate::Slot = $crate::Slot::new();
        SLOT.builtin($crate::trusted_locale(), $id)
    }};
    ($id:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        let mut args = $crate::FluentArgs::new();
        $(args.set(stringify!($name), $value);)+
        $crate::format_trusted($id, &args)
    }};
}

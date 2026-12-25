//! 已安装的字体：设置中的字体菜单从这里取字族，按名字找不到字体时也在这里按宽松的写法再找一次。
//!
//! macOS 合并 CoreText 字族、系统保留字体与标准字体目录扫描；其他平台通过 fontconfig 或
//! 字体目录读取每个字体文件的名字表，并建立本地化显示名与别名索引。

use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use skrifa::Font;
#[cfg(any(not(target_arch = "wasm32"), test))]
use skrifa::font::attribute::Style;
#[cfg(any(not(target_arch = "wasm32"), test))]
use skrifa::raw::TableProvider as _;
#[cfg(any(not(target_arch = "wasm32"), test))]
use skrifa::raw::types::{GlyphId, NameId};

use super::face::Face;
#[cfg(any(not(target_arch = "wasm32"), test))]
use super::face::{glyph, load, select};
use super::font_path::{FontFile, normalize};

#[cfg(not(target_arch = "wasm32"))]
mod cache;
#[cfg(any(not(target_arch = "wasm32"), test))]
mod pixel;

/// 一次字体请求：按名字查系统，或直接使用给定的路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontSpec {
    /// 字体名或字族名，例如 `Menlo`、`Helvetica`、`苹方-简`。
    ///
    /// macOS 由 CoreText 查询，识别字族名、PostScript 名和本地化名称；其他平台按文件名前缀匹配，
    /// 忽略空格、连字符、下划线和大小写。这些方式都找不到时，再按同样宽松的写法匹配已安装的字族名。
    Name(String),
    /// 字体文件路径。
    Path(PathBuf),
}

/// 不能使用字体的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontError {
    /// 系统里没有该名字的字体，或路径不是文件。
    NotFound,
    /// 找到了字体文件，但无法打开，或其中的字形格式画不出来。
    Unsupported,
}

impl FontSpec {
    /// 确认字体存在，并且能用来显示文字。
    ///
    /// 渲染层遇到不能用的字体时静默改用默认字体，调用方据此提前告知用户原因。
    ///
    /// # Errors
    ///
    /// 找不到字体时返回 [`FontError::NotFound`]，找到了但画不出字形时返回
    /// [`FontError::Unsupported`]。
    pub fn check(&self) -> Result<(), FontError> {
        let file = self.resolve().ok_or(FontError::NotFound)?;
        Face::open(&file).map(drop).ok_or(FontError::Unsupported)
    }

    /// 解析成字体文件；路径不是文件，或系统里没有该名字的字体时返回 `None`。
    ///
    /// 返回 `None` 时调用方退回内置候选。
    pub(crate) fn resolve(&self) -> Option<FontFile> {
        match self {
            FontSpec::Path(path) => {
                if super::face::web_font_data(path).is_some() || path.is_file() {
                    Some(FontFile::first(path.clone()))
                } else {
                    None
                }
            }
            FontSpec::Name(name) => resolve_name(name.trim()),
        }
    }
}

/// 返回字体名 `name` 对应的字体文件；系统里没有该字体时返回 `None`。
///
/// 系统界面字体无法按名字向 CoreText 查询，`SF Mono`、`SF Pro` 直接对应系统字体文件；用户
/// 自行安装了同名字体时优先使用安装的字体。以 `.` 开头的系统保留名视为不可查。
#[cfg(target_os = "macos")]
fn resolve_name(name: &str) -> Option<FontFile> {
    if name.is_empty() || name.starts_with('.') {
        return None;
    }
    super::font_path::exact_font(name).or_else(|| find_family(name).map(|family| family.file))
}

/// 返回字体名 `name` 对应的字体文件：先查应用私有字库；Windows 优先查询 DirectWrite 与
/// 常见本地化字体别名表（DirectWrite 可用时不回退全盘扫描）；Linux 优先查询 fontconfig。
#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
fn resolve_name(name: &str) -> Option<FontFile> {
    if name.is_empty() || name.starts_with('.') {
        return None;
    }
    if let Some(app_font) = find_application_family(name) {
        return Some(app_font.file);
    }
    #[cfg(windows)]
    {
        if let Some(found) = super::dwrite::lookup(name, false, false)
            .or_else(|| super::font_path::windows_known_font(name, false, false))
        {
            return Some(found);
        }
        if super::dwrite::available() {
            return None;
        }
    }
    if let Some(found) = super::fontconfig::lookup(name, false, false) {
        return Some(found.file);
    }
    let family = || find_family(name).map(|family| family.file);
    if super::fontconfig::available() {
        return family();
    }
    super::font_path::resolve_file_name(name).or_else(family)
}

#[cfg(target_arch = "wasm32")]
fn resolve_name(name: &str) -> Option<FontFile> {
    find_family(name).map(|family| family.file)
}

/// 一个已安装的字族。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFamily {
    /// 字族名，可以直接作为字体设置的值。
    pub name: String,
    /// 本地化字族显示名（例如「思源黑体」「苹方-简」），与 `name` 相同时为 `None`。
    pub localized_name: Option<String>,
    /// 其他可检索别名（含 PostScript 名与多语言字族名）。
    pub aliases: Vec<String>,
    /// 是否为等宽字体。
    pub monospace: bool,
    /// 常规体的采样轮廓是否由同一网格上的横竖线段构成。
    pub pixel_grid: bool,
    /// 是否为衬线字体（含宋体、仿宋、楷体与西文 Serif）。
    pub serif: bool,
    /// 是否属于操作系统内置系统字体。
    pub system: bool,
    /// 是否包含基本拉丁字母和数字字形（可用于预览字体名本身）。
    pub latin: bool,
    /// 是否包含常见中文汉字字形。
    pub cjk: bool,
    coverage: Coverage,
    /// 字族中常规体所在的文件。
    pub(crate) file: FontFile,
}

// 字库扫描时仅保留常规体的连续码位区间。试排时无需重开文件，也不经过系统回退链。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Coverage(Arc<[(u32, u32)]>);

impl Coverage {
    fn read(font: &Font) -> Self {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for (cp, _) in font.charmap().unicodes() {
            if let Some((_, end)) = runs.last_mut()
                && cp == *end + 1
            {
                *end = cp;
            } else {
                runs.push((cp, cp));
            }
        }
        Self(runs.into())
    }

    fn contains(&self, ch: char) -> bool {
        let cp = u32::from(ch);
        let i = self.0.partition_point(|&(_, end)| end < cp);
        self.0.get(i).is_some_and(|&(start, _)| start <= cp)
    }
}

impl FontFamily {
    /// 常规体是否直接映射此 Unicode 字符。不会查询后备字体或推断复杂文本的塑形结果。
    pub fn covers(&self, ch: char) -> bool {
        self.coverage.contains(ch)
    }

    /// 判断字族是否精确匹配给定名称（不区分大小写、空格与连字符，支持本地化名与别名）。
    pub fn matches_name(&self, query: &str) -> bool {
        let target = normalize(query);
        if target.is_empty() {
            return false;
        }
        normalize(&self.name) == target
            || self
                .localized_name
                .as_deref()
                .is_some_and(|loc| normalize(loc) == target)
            || self.aliases.iter().any(|alias| normalize(alias) == target)
    }

    /// 判断字族是否匹配搜索关键词（同时检查原名、本地化名、别名，并兼容去空格/连字符写法）。
    pub fn matches_query(&self, query: &str) -> bool {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return true;
        }
        let lower = trimmed.to_lowercase();
        let norm = normalize(trimmed);
        let contains = |text: &str| {
            text.to_lowercase().contains(&lower)
                || (!norm.is_empty() && normalize(text).contains(&norm))
        };
        contains(&self.name)
            || self.localized_name.as_deref().is_some_and(contains)
            || self.aliases.iter().any(|alias| contains(alias))
    }
}

#[derive(Default)]
struct Catalog {
    system: Option<Arc<[FontFamily]>>,
    application: Vec<FontFamily>,
    combined: Option<Arc<[FontFamily]>>,
    /// 推荐菜单一次查询几十个字族。目录变更时建立索引，避免逐项扫描本机全部别名。
    names: std::collections::HashMap<String, usize>,
}

impl Catalog {
    fn rebuild(&mut self) {
        self.combined = self.system.as_ref().map(|fonts| {
            if self.application.is_empty() {
                return Arc::clone(fonts);
            }
            let mut all = fonts.to_vec();
            all.extend_from_slice(&self.application);
            sorted(all).into()
        });
        self.names.clear();
        let Some(fonts) = &self.combined else {
            return;
        };
        // 先收全规范名，再补本地化别名，保持原有「规范名优先、同名取首项」规则。
        for (i, font) in fonts.iter().enumerate() {
            self.names.entry(normalize(&font.name)).or_insert(i);
        }
        for (i, font) in fonts.iter().enumerate() {
            for alias in font.localized_name.iter().chain(&font.aliases) {
                self.names.entry(normalize(alias)).or_insert(i);
            }
        }
    }
}

static FONTS: std::sync::LazyLock<RwLock<Catalog>> = std::sync::LazyLock::new(RwLock::default);
static SCAN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 返回系统字库目录是否已在内存中完成加载（不触发扫描）。
pub fn installed_fonts_cached() -> bool {
    FONTS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .combined
        .is_some()
}

/// 解析单个应用私有字体，使用与系统目录一模一样的字形、覆盖率和别名检查。
#[cfg(not(target_arch = "wasm32"))]
pub fn read_application_font(path: &std::path::Path) -> Option<FontFamily> {
    read_application_fonts(&[path.to_owned()]).pop()
}

/// 同一包中出现多个字重时，按系统字库的规则选择每一族的常规体。
#[cfg(not(target_arch = "wasm32"))]
pub fn read_application_fonts(paths: &[PathBuf]) -> Vec<FontFamily> {
    let mut fonts = scan(paths.iter());
    for font in &mut fonts {
        font.system = false;
    }
    fonts
}

impl FontFamily {
    /// 已选常规体的真实来源，供应用识别自己持有的副本。
    pub fn source_path(&self) -> &std::path::Path {
        &self.file.path
    }
}

/// 替换仅本进程可见的字库。保留系统字体的扫描结果和同名优先级。
#[cfg(not(target_arch = "wasm32"))]
pub fn set_application_fonts(fonts: Vec<FontFamily>) {
    let mut catalog = FONTS.write().unwrap_or_else(PoisonError::into_inner);
    catalog.application = fonts;
    catalog.rebuild();
}

/// 返回已安装的字族，按名字排序（不区分大小写）。
///
/// 第一次调用时读取字体文件（优先命中磁盘缓存），字体多时耗时明显，应先在后台线程调用一次；
/// 之后直接返回缓存结果。需要立即识别运行期间新安装的字体时，调用 [`refresh_installed_fonts`]。
pub fn installed_fonts() -> Arc<[FontFamily]> {
    if let Some(cached) = &FONTS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .combined
    {
        return Arc::clone(cached);
    }
    load_system_fonts(true)
}

/// 重新扫描系统与用户字库并更新磁盘缓存。扫描期间新增或移除的应用字体由写锁内的合并保留。
pub fn refresh_installed_fonts() -> Arc<[FontFamily]> {
    load_system_fonts(false)
}

fn load_system_fonts(use_cache: bool) -> Arc<[FontFamily]> {
    let _scan_guard = SCAN_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if use_cache
        && let Some(cached) = &FONTS
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .combined
    {
        return Arc::clone(cached);
    }
    let system = sorted(list_with_cache(use_cache)).into();
    let mut catalog = FONTS.write().unwrap_or_else(PoisonError::into_inner);
    catalog.system = Some(system);
    catalog.rebuild();
    catalog.combined.clone().unwrap_or_default()
}

/// 仅在应用私有字库（下载或导入的字体）中按名称查找，绝不触发系统字体目录扫描。
#[cfg(any(all(not(target_os = "macos"), not(target_arch = "wasm32")), test))]
pub(super) fn find_application_family(name: &str) -> Option<FontFamily> {
    if name.trim().is_empty() {
        return None;
    }
    let catalog = FONTS.read().unwrap_or_else(PoisonError::into_inner);
    catalog
        .application
        .iter()
        .find(|family| family.matches_name(name))
        .cloned()
}

/// 返回规范化后的名字与 `name` 相同的已安装字族在
/// [`installed_fonts`] 中的下标；同时支持匹配本地化显示名与别名，没有时返回 `None`。
pub fn find_installed_family(name: &str) -> Option<usize> {
    if name.trim().starts_with('.') {
        return None;
    }
    let target = normalize(name);
    if target.is_empty() {
        return None;
    }
    let mut catalog = FONTS.read().unwrap_or_else(PoisonError::into_inner);
    if catalog.combined.is_none() {
        drop(catalog);
        installed_fonts();
        catalog = FONTS.read().unwrap_or_else(PoisonError::into_inner);
    }
    catalog.names.get(&target).copied()
}

/// 返回规范化后的名字（见 [`normalize`]）与 `name` 相同的字族；没有时返回 `None`。
pub(crate) fn find_family(name: &str) -> Option<FontFamily> {
    let index = find_installed_family(name)?;
    installed_fonts().get(index).cloned()
}

/// 按名字排序；规范化后相同的名字只留一个，并合并本地化名称与别名。
fn sorted(mut families: Vec<FontFamily>) -> Vec<FontFamily> {
    families.sort_by_cached_key(|family| (family.name.to_lowercase(), family.name.clone()));
    let mut deduped: Vec<FontFamily> = Vec::with_capacity(families.len());
    for family in families {
        let key = normalize(&family.name);
        if let Some(prev) = deduped.last_mut().filter(|p| normalize(&p.name) == key) {
            if prev.localized_name.is_none() {
                prev.localized_name = family.localized_name;
            }
            for alias in family.aliases {
                if !prev
                    .aliases
                    .iter()
                    .any(|a| normalize(a) == normalize(&alias))
                {
                    prev.aliases.push(alias);
                }
            }
        } else {
            deduped.push(family);
        }
    }
    deduped
}

/// 合并 CoreText 列出的字族、系统保留字族以及磁盘字体目录扫描结果；以 `.` 开头的系统保留名不列出。
#[cfg(target_os = "macos")]
fn list_from(ct_names: Vec<String>, disk_entries: Vec<(String, PathBuf)>) -> Vec<FontFamily> {
    use std::collections::HashSet;

    use super::font_path::exact_font;

    let mut seen_paths: HashSet<PathBuf> = HashSet::new();
    let mut families: Vec<FontFamily> = ct_names
        .into_iter()
        .chain(
            [
                "SF Mono",
                "SF Pro",
                "SF Pro Rounded",
                "SF Compact",
                "New York",
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .filter(|name| !is_rejected_catalog_name(name))
        .filter_map(|name| {
            let file = exact_font(&name)?;
            if file.path.starts_with("/System/Library/Fonts") || is_single_font_file(&file.path) {
                seen_paths.insert(file.path.clone());
            }
            let details = file_details(&file, &name)?;
            if !is_catalog_text_font(&name, details.latin, details.cjk) {
                return None;
            }
            let system = is_system_font(&file.path, &name);
            Some(FontFamily {
                name,
                localized_name: details.localized_name,
                aliases: details.aliases,
                monospace: details.monospace,
                pixel_grid: details.pixel_grid,
                serif: details.serif,
                system,
                latin: details.latin,
                cjk: details.cjk,
                coverage: details.coverage,
                file,
            })
        })
        .collect();

    let mut seen: HashSet<String> = families.iter().map(|f| normalize(&f.name)).collect();
    let mut disk_paths: Vec<PathBuf> = Vec::with_capacity(disk_entries.len());
    for (_, path) in disk_entries {
        if !seen_paths.insert(path.clone()) || is_rejected_font_path(&path) {
            continue;
        }
        disk_paths.push(path);
    }
    for family in scan(disk_paths.iter()) {
        if seen.insert(normalize(&family.name)) {
            families.push(family);
        }
    }
    families
}

#[cfg(target_os = "macos")]
fn list_with_cache(use_cache: bool) -> Vec<FontFamily> {
    use super::font_path::{font_dirs, macos_families, walk};

    let ct_names = macos_families();
    let mut disk_entries = Vec::new();
    for dir in font_dirs() {
        walk(&dir, &mut disk_entries, 0);
    }
    if !cfg!(test)
        && let Some(cache_path) = cache::default_cache_path()
    {
        let paths: Vec<PathBuf> = disk_entries
            .iter()
            .filter(|(_, path)| !is_rejected_font_path(path))
            .map(|(_, path)| path.clone())
            .collect();
        let fp = cache::fingerprint_with_extra(&paths, &ct_names);
        if use_cache && let Some(cached) = cache::load(&cache_path, fp) {
            return cached;
        }
        let families = list_from(ct_names, disk_entries);
        cache::save(&cache_path, fp, &families);
        return families;
    }
    list_from(ct_names, disk_entries)
}

#[cfg(target_os = "macos")]
fn is_single_font_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"))
}

#[cfg(target_os = "macos")]
struct FontDetails {
    pixel_grid: bool,
    coverage: Coverage,
    localized_name: Option<String>,
    aliases: Vec<String>,
    monospace: bool,
    serif: bool,
    latin: bool,
    cjk: bool,
}

/// 读取 `file` 的常规体字面本地化名、别名与特征；无法读取时返回 `None`。
#[cfg(target_os = "macos")]
fn file_details(file: &FontFile, primary: &str) -> Option<FontDetails> {
    let data = load(&file.path)?;
    let selected = select(&data, file.postscript.as_deref(), file.index)?;
    let (localized_name, aliases) = super::face::localized_family_names(&selected.font, primary);
    let (monospace, serif, latin, cjk) =
        inspect_traits(&selected.font, primary, &aliases, localized_name.as_deref());
    Some(FontDetails {
        pixel_grid: pixel::has_pixel_grid(&selected.font),
        coverage: Coverage::read(&selected.font),
        localized_name,
        aliases,
        monospace,
        serif,
        latin,
        cjk,
    })
}

#[cfg(target_arch = "wasm32")]
fn list() -> Vec<FontFamily> {
    let mut entries: Vec<(String, bool, bool, bool, bool, bool, String)> = vec![
        (
            "Inter".to_owned(),
            false,
            false,
            true,
            true,
            false,
            "web-font://ui".to_owned(),
        ),
        (
            "JetBrains Mono".to_owned(),
            true,
            false,
            false,
            true,
            false,
            "web-font://mono".to_owned(),
        ),
        (
            "Noto Sans SC".to_owned(),
            false,
            false,
            false,
            false,
            true,
            "web-font://cjk".to_owned(),
        ),
    ];
    for (name, path, monospace, serif, cjk) in super::face::web_families() {
        entries.push((name, monospace, serif, false, !cjk, cjk, path));
    }
    entries
        .into_iter()
        .filter_map(|(name, monospace, serif, system, latin, cjk, path)| {
            let p = std::path::Path::new(&path);
            let data = super::face::web_font_data(p)?;
            let selected = super::face::select(&data, None, None)?;
            Some(FontFamily {
                name,
                localized_name: None,
                aliases: Vec::new(),
                monospace,
                serif,
                system,
                latin,
                cjk,
                coverage: Coverage::read(&selected.font),
                pixel_grid: false,
                file: FontFile::first(p),
            })
        })
        .collect()
}

#[cfg(target_arch = "wasm32")]
fn list_with_cache(_use_cache: bool) -> Vec<FontFamily> {
    list()
}

/// 返回字体目录下或系统索引（DirectWrite / fontconfig）列出的字体文件中的字族，支持落盘缓存。
#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
fn list_with_cache(use_cache: bool) -> Vec<FontFamily> {
    let paths = super::dwrite::files(!use_cache)
        .or_else(super::fontconfig::files)
        .unwrap_or_else(|| {
            super::font_path::font_index()
                .iter()
                .map(|(_, path)| path.clone())
                .collect()
        });
    if !cfg!(test)
        && let Some(cache_path) = cache::default_cache_path()
    {
        let fp = cache::fingerprint(&paths);
        if use_cache && let Some(cached) = cache::load(&cache_path, fp) {
            return cached;
        }
        let families = scan(paths.iter());
        cache::save(&cache_path, fp, &families);
        return families;
    }
    scan(paths.iter())
}

/// 读取 `paths` 中各字体文件的名字表，返回其中的正文/代码可用字族；跳过图标、符号、Emoji 与缺失拉丁/汉字基础覆盖的冷门单脚本字体。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn scan<'a>(paths: impl Iterator<Item = &'a std::path::PathBuf>) -> Vec<FontFamily> {
    use std::collections::HashMap;

    let mut found: HashMap<String, (RegularRank, FontFamily)> = HashMap::new();
    for path in paths {
        let is_font = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["ttf", "otf", "ttc", "otc"]
                .iter()
                .any(|known| e.eq_ignore_ascii_case(known))
        });
        if !is_font || is_rejected_font_path(path) {
            continue;
        }
        let Some(data) = load(path) else {
            continue;
        };
        let count = super::face::font_count(&data);
        for (index, font) in super::face::fonts(&data) {
            let Some(name) = family_name(&font).filter(|n| !is_rejected_catalog_name(n)) else {
                continue;
            };
            let postscript = super::face::postscript_name(&font);
            let index = (count > 1).then_some(index);
            let usable = select(&data, postscript.as_deref(), index).is_some();
            if !usable {
                continue;
            }
            let rank = regular_rank(&font);
            let key = normalize(&name);
            if found.get(&key).is_some_and(|(best, _)| *best <= rank) {
                continue;
            }
            let (localized_name, aliases) = super::face::localized_family_names(&font, &name);
            let (monospace, serif, latin, cjk) =
                inspect_traits(&font, &name, &aliases, localized_name.as_deref());
            if !is_catalog_text_font(&name, latin, cjk) {
                continue;
            }
            let system = is_system_font(path, &name);
            let family = FontFamily {
                name: name.clone(),
                localized_name,
                aliases,
                monospace,
                serif,
                system,
                latin,
                cjk,
                coverage: Coverage::read(&font),
                pixel_grid: pixel::has_pixel_grid(&font),
                file: FontFile {
                    path: path.clone(),
                    postscript,
                    index,
                },
            };
            found.insert(key, (rank, family));
        }
    }
    found.into_values().map(|(_, family)| family).collect()
}

/// 返回字体所属的字族名：优先取把各字重归为一族的排版字族名。
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn family_name(font: &Font) -> Option<String> {
    let name = super::face::family(font)?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// 字面距离字族常规体的排序键：`(是否斜体, 子族样式优先级, 与 400 字重的差距)`。
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) type RegularRank = (bool, u8, u16);

/// 评估字面接近常规体的程度：正体优先于斜体，其次看样式名（见 [`style_rank`]），最后按与 400 字重的距离。
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn regular_rank(font: &Font) -> RegularRank {
    let attributes = font.default_attributes();
    let italic = attributes.style != Style::Normal;
    let weight = attributes.weight.value().round() as i32;
    (italic, style_rank(font), weight.abs_diff(400) as u16)
}

/// Regular 为 0，Normal / Book / Roman / Standard 为 1，其余为 2。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn style_rank(font: &Font) -> u8 {
    let text = |id| Some(normalize(&super::face::name(font, id)?));
    let style = text(NameId::TYPOGRAPHIC_SUBFAMILY_NAME).or_else(|| {
        let whole = text(NameId::TYPOGRAPHIC_FAMILY_NAME)
            .is_none_or(|family| Some(family) == text(NameId::FAMILY_NAME));
        whole.then(|| text(NameId::SUBFAMILY_NAME)).flatten()
    });
    match style.as_deref() {
        Some("regular") => 0,
        Some("normal" | "book" | "roman" | "standard") => 1,
        _ => 2,
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
const REJECT_SUBSTRS: &[&str] = &[
    "emoji",
    "braille",
    "dingbat",
    "webdings",
    "wingdings",
    "ornament",
    "lastresort",
    "bookshelf symbol",
    "mt extra",
    "marlett",
    "mdl2",
    "fluent icons",
    "apple symbols",
    "icon",
    "nerd font mono only",
];

#[cfg(any(not(target_arch = "wasm32"), test))]
const REJECT_SUPPLEMENTAL_SCRIPTS: &[&str] = &[
    "abyssinica sil",
    "al bayan",
    "al nile",
    "al tarikh",
    "baghdad",
    "bangla mn",
    "bangla sangam mn",
    "beirut",
    "corsiva hebrew",
    "damascus",
    "decotype naskh",
    "devanagari mt",
    "devanagari sangam mn",
    "diwan kufi",
    "diwan thuluth",
    "euphemia ucas",
    "farah",
    "farisi",
    "galvji",
    "geeza pro",
    "gujarati mt",
    "gujarati sangam mn",
    "gurmukhi mn",
    "gurmukhi mt",
    "gurmukhi sangam mn",
    "inaimathi",
    "itf devanagari",
    "kailasa",
    "kannada mn",
    "kannada sangam mn",
    "kefa",
    "khmer mn",
    "khmer sangam mn",
    "kohinoor bangla",
    "kohinoor devanagari",
    "kohinoor gujarati",
    "kohinoor telugu",
    "kokonor",
    "krungthep",
    "kufistandardgk",
    "lao mn",
    "lao sangam mn",
    "malayalam mn",
    "malayalam sangam mn",
    "mishafi",
    "mshtakan",
    "mukta mahee",
    "muna",
    "myanmar mn",
    "myanmar sangam mn",
    "nadeem",
    "new peninim mt",
    "oriya mn",
    "oriya sangam mn",
    "plantagenet cherokee",
    "raanana",
    "sana",
    "sathu",
    "shree devanagari 714",
    "silom",
    "sinhala mn",
    "sinhala sangam mn",
    "sukhumvit set",
    "tamil mn",
    "tamil sangam mn",
    "telugu mn",
    "telugu sangam mn",
    "thonburi",
    "waseem",
];

/// 在读取字体文件之前按字族名提前过滤明显的 Emoji、符号与冷门单脚本字体。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn is_rejected_catalog_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.starts_with('.') {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if REJECT_SUBSTRS.iter().any(|kw| lower.contains(kw)) {
        return true;
    }
    matches!(lower.as_str(), "symbol" | "symbols" | "zapf dingbats")
        || REJECT_SUPPLEMENTAL_SCRIPTS.contains(&lower.as_str())
}

/// 在磁盘扫描打开文件之前，按文件名直接跳过大型 Emoji/符号字体与已排除的补充脚本字体。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn is_rejected_font_path(path: &std::path::Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let lower = stem.to_ascii_lowercase();
    const REJECT_STEM_SUBSTRS: &[&str] = &[
        "emoji",
        "braille",
        "dingbat",
        "webdings",
        "wingdings",
        "ornament",
        "lastresort",
        "apple symbols",
        "applesymbols",
    ];
    if REJECT_STEM_SUBSTRS.iter().any(|kw| lower.contains(kw)) {
        return true;
    }
    const WEIGHT_SUFFIXES: &[&str] = &[
        "regular",
        "bold",
        "italic",
        "bolditalic",
        "medium",
        "light",
        "semibold",
        "thin",
        "black",
        "book",
        "condensed",
        "narrow",
        "oblique",
        "roman",
        "variable",
        "vf",
    ];
    let norm = normalize(stem);
    matches!(norm.as_str(), "symbol" | "symbols" | "zapfdingbats")
        || REJECT_SUPPLEMENTAL_SCRIPTS.iter().any(|name| {
            let script = normalize(name);
            norm == script
                || norm
                    .strip_prefix(&script)
                    .is_some_and(|rest| WEIGHT_SUFFIXES.contains(&rest))
        })
}

/// 判断字族是否适合列在字体选择目录中：要求至少覆盖基础拉丁或汉字字形，
/// 並排除 Emoji、盲文、符号/装饰图标字体与底层兜底字体。
#[cfg(any(not(target_arch = "wasm32"), test))]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
fn is_catalog_text_font(name: &str, latin: bool, cjk: bool) -> bool {
    (latin || cjk) && !is_rejected_catalog_name(name)
}

/// 判断字体文件路径或核心保留名称是否属于操作系统内置系统字体。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn is_system_font(path: &std::path::Path, name: &str) -> bool {
    if matches!(
        name,
        "SF Pro" | "SF Mono" | "SF Pro Rounded" | "SF Compact" | "New York"
    ) {
        return true;
    }
    let path_str = path.to_string_lossy().to_ascii_lowercase();
    path_str.starts_with("/system/library/fonts")
        || path_str.starts_with("/usr/share/fonts")
        || path_str.contains("\\windows\\fonts\\")
}

/// 检测字体常规体的等宽性、衬线属性、拉丁覆盖与常见汉字覆盖。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn inspect_traits(
    font: &Font,
    name: &str,
    aliases: &[String],
    localized: Option<&str>,
) -> (bool, bool, bool, bool) {
    let monospace = is_monospace(font);
    let latin = ['A', 'g', '0'].into_iter().all(|c| glyph(font, c) != 0);
    let cjk = ['中', '永', '字'].into_iter().all(|c| glyph(font, c) != 0);
    let serif = is_serif(font, name, aliases, localized);
    (monospace, serif, latin, cjk)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn is_serif(font: &Font, name: &str, aliases: &[String], localized: Option<&str>) -> bool {
    if let Ok(os2) = font.tables().os2() {
        let panose = os2.panose_10();
        // OpenType PANOSE: family_type == 2 (Latin Text) 且 serif_style in 2..=10（11..=15 为 Sans）
        if panose[0] == 2 && (2..=10).contains(&panose[1]) {
            return true;
        }
    }
    const SERIF_KEYWORDS: &[&str] = &[
        "serif",
        "songti",
        "stsong",
        "simsun",
        "fangsong",
        "kaiti",
        "stkaiti",
        "mincho",
        "batang",
        "georgia",
        "times",
        "baskerville",
        "garamond",
        "palatino",
        "new york",
        "charter",
        "iowan",
        "hoefler",
        "didot",
        "bodoni",
        "bookman",
        "cambria",
        "constantia",
        "cochin",
        "caslon",
        "athelas",
        "marion",
        "sitka",
        "merriweather",
        "lora",
        "crimson",
        "literata",
        "newsreader",
        "playfair",
        "spectral",
        "bitter",
        "vollkorn",
        "cormorant",
        "fraunces",
        "stix",
        "gentium",
        "charis",
        "wenkai",
        "宋体",
        "仿宋",
        "楷体",
        "明朝",
        "明體",
    ];
    let has_kw = |text: &str| {
        let lower = text.to_lowercase();
        SERIF_KEYWORDS.iter().any(|kw| lower.contains(kw))
    };
    has_kw(name) || localized.is_some_and(has_kw) || aliases.iter().any(|a| has_kw(a))
}

/// 返回字体是否为等宽字体。
///
/// 字体声明的等宽标志不可靠（含中文字形的等宽字体常常不设置），因此同时比较窄字母和宽字母的
/// 字宽。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn is_monospace(font: &Font) -> bool {
    if font.style_metrics().is_fixed_pitch == Some(true) {
        return true;
    }
    let [narrow, wide] = ['i', 'W'].map(|c| glyph(font, c));
    let advance = |id: u16| font.glyph_metrics().h_advance(GlyphId::new(id.into()));
    narrow != 0 && wide != 0 && advance(narrow) > 0.0 && advance(narrow) == advance(wide)
}

#[cfg(test)]
mod tests;

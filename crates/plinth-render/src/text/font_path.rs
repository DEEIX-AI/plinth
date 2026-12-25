//! 按名字查字体文件：向各平台的字体系统查询，取回字体文件路径。
//!
//! macOS 用 CoreText 查询；Windows 和 Linux 在常见字体目录中按文件名查找。`unsafe` 调用集中在
//! `macos` 模块，每处的 `// SAFETY:` 注释写明了所依赖的前提。

use std::path::PathBuf;

/// 解析出的字体：所在的文件、PostScript 名以及字体集合中的下标。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct FontFile {
    /// 字体文件路径。
    pub path: PathBuf,
    /// 字体的 PostScript 名；`.ttc` / `.otc` 集合中靠该名字确定是第几个字体。
    ///
    /// 为 `None` 时使用 `index`，再否则取第一个。
    pub postscript: Option<String>,
    /// 字体集合文件中的下标；单个字体文件时为 `None`。
    pub index: Option<u32>,
}

impl FontFile {
    /// 创建指向文件中第一个字体的条目。
    pub(crate) fn first(path: impl Into<PathBuf>) -> FontFile {
        FontFile {
            path: path.into(),
            postscript: None,
            index: None,
        }
    }
}

/// 返回按名字 `name` 精确查到的字体文件：先问 CoreText，再查 CoreText 不列出的系统字体。
#[cfg(target_os = "macos")]
pub(super) fn exact_font(name: &str) -> Option<FontFile> {
    macos::resolve(name).or_else(|| {
        let path = match name.to_ascii_lowercase().as_str() {
            "sf mono" => "/System/Library/Fonts/SFNSMono.ttf",
            "sf pro" => "/System/Library/Fonts/SFNS.ttf",
            "sf pro rounded" => "/System/Library/Fonts/SFNSRounded.ttf",
            "sf compact" => "/System/Library/Fonts/SFCompact.ttf",
            "new york" => "/System/Library/Fonts/NewYork.ttf",
            _ => return None,
        };
        let path = PathBuf::from(path);
        path.is_file().then(|| FontFile::first(path))
    })
}

/// 返回 CoreText 列出的字族名。
#[cfg(target_os = "macos")]
pub(super) fn macos_families() -> Vec<String> {
    macos::families()
}

#[cfg(target_os = "macos")]
pub(super) fn fallback_for(c: char) -> Option<FontFile> {
    macos::fallback_for(c)
}

/// 字族中匹配到的字体，以及实际取到的变体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FaceMatch {
    /// 字体所在的文件；非 macOS 平台不知道 PostScript 名，取文件中的第一个字体。
    pub file: FontFile,
    /// 实际取到的字体是否为粗体；字族里没有粗体时取到常规体，此时为假。
    pub bold: bool,
    /// 实际取到的字体是否为斜体；字族里没有斜体时取到常规体，此时为假。
    pub italic: bool,
}

/// 按字族名和粗体、斜体查找字体文件；字族不存在时返回 `None`。
#[cfg(target_os = "macos")]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub(crate) fn resolve_face(family: &str, bold: bool, italic: bool) -> Option<FaceMatch> {
    macos::resolve_face(family, bold, italic)
        .or_else(|| super::font_list::find_family(family).map(|found| FaceMatch::of(found.file)))
}

/// 按字族名和粗体、斜体查找字体文件；字族不存在时返回 `None`。
///
/// Windows 上优先查询 DirectWrite 与内置常见字体别名表；Linux 上优先通过 libfontconfig 查询；
/// 无系统索引时尝试「字族 Bold Italic」等文件名。返回的实际样式读取自打开的字体文件。
#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub(crate) fn resolve_face(family: &str, bold: bool, italic: bool) -> Option<FaceMatch> {
    #[cfg(windows)]
    {
        if let Some(file) = super::dwrite::lookup(family, bold, italic)
            .or_else(|| windows_known_font(family, bold, italic))
        {
            return Some(FaceMatch::of(file));
        }
        if super::dwrite::available() {
            return super::font_list::find_application_family(family)
                .map(|found| FaceMatch::of(found.file));
        }
    }
    if let Some(found) = super::fontconfig::lookup(family, bold, italic) {
        return Some(FaceMatch::of(found.file));
    }
    if super::fontconfig::available() {
        return None;
    }
    let styled = match (bold, italic) {
        (true, true) => Some(format!("{family} Bold Italic")),
        (true, false) => Some(format!("{family} Bold")),
        (false, true) => Some(format!("{family} Italic")),
        (false, false) => None,
    };
    styled
        .and_then(|name| resolve_file_name(&name))
        .or_else(|| resolve_file_name(family))
        .map(FaceMatch::of)
}

#[cfg(target_arch = "wasm32")]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub(crate) fn resolve_face(_family: &str, _bold: bool, _italic: bool) -> Option<FaceMatch> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
impl FaceMatch {
    /// 从字体文件自身读取实际的粗体、斜体属性；打不开时按常规体处理。
    fn of(file: FontFile) -> FaceMatch {
        let (bold, italic) = super::face::actual_style(&file).unwrap_or_default();
        FaceMatch { file, bold, italic }
    }
}

/// 返回字体目录下的全部文件，每项是（规范化文件名，路径）。
///
/// 字体目录只在第一次调用时遍历一遍并建立索引，之后都使用这份索引。程序运行期间新安装的字体
/// 需要重启后才能找到。
#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
pub(super) fn font_index() -> &'static [(String, PathBuf)] {
    static INDEX: std::sync::OnceLock<Vec<(String, PathBuf)>> = std::sync::OnceLock::new();
    INDEX.get_or_init(|| {
        let mut files = Vec::new();
        for dir in font_dirs() {
            walk(&dir, &mut files, 0);
        }
        // 同一名字命中多个文件时，按路径排序取第一个，使结果稳定。
        files.sort_by(|a, b| a.1.cmp(&b.1));
        files
    })
}

/// 返回文件名匹配字体名 `name` 的字体文件；优先打开字族内最接近常规体（400）的可绘制字面，
/// 结果按规范化名字缓存。
#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
pub(super) fn resolve_file_name(name: &str) -> Option<FontFile> {
    use std::collections::HashMap;
    use std::sync::{Mutex, PoisonError};

    static FOUND: Mutex<Option<HashMap<String, Option<FontFile>>>> = Mutex::new(None);
    let lock = || FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    let key = normalize(name);
    if let Some(found) = lock().as_ref().and_then(|found| found.get(&key)) {
        return found.clone();
    }
    let found = by_file_name(font_index(), name);
    lock()
        .get_or_insert_with(HashMap::new)
        .insert(key, found.clone());
    found
}

/// 从 `index` 中文件名前缀匹配 `name` 的可绘制字面里，选出同族且最接近常规体（400）的字面
/// （见 [`regular_rank`](super::font_list::regular_rank)）。
#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
fn by_file_name(index: &[(String, PathBuf)], name: &str) -> Option<FontFile> {
    use super::face::{font_count, fonts, load, postscript_name, select};
    use super::font_list::{family_name, regular_rank};

    let target = normalize(name);
    if target.is_empty() {
        return None;
    }
    let mut best = None;
    for (_, path) in index
        .iter()
        .filter(|(stem, path)| stem.starts_with(&target) && is_font_file(path))
    {
        let Some(data) = load(path) else {
            continue;
        };
        let count = font_count(&data);
        for (face, font) in fonts(&data) {
            let file = match count {
                1 => FontFile::first(path.clone()),
                _ => FontFile {
                    path: path.clone(),
                    postscript: postscript_name(&font),
                    index: Some(face),
                },
            };
            if select(&data, file.postscript.as_deref(), file.index).is_none() {
                continue;
            }
            let other_family = family_name(&font).is_none_or(|family| normalize(&family) != target);
            let rank = (other_family, regular_rank(&font));
            if best.as_ref().is_none_or(|(least, _)| rank < *least) {
                best = Some((rank, file));
            }
        }
    }
    best.map(|(_, file)| file)
        .or_else(|| matching_file_name(name, index).map(|path| FontFile::first(path.clone())))
}

/// 路径是否为 TrueType / OpenType 字体或集合文件。
#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
pub(super) fn is_font_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["ttf", "otf", "ttc", "otc"]
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    })
}

#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
fn matching_file_name<'a>(name: &str, files: &'a [(String, PathBuf)]) -> Option<&'a PathBuf> {
    let target = normalize(name);
    if target.is_empty() {
        return None;
    }
    let regular = format!("{target}regular");
    files
        .iter()
        .filter(|(stem, _)| stem.starts_with(&target))
        .min_by_key(|(stem, _)| {
            if stem == &target {
                0
            } else if stem == &regular
                || stem
                    .strip_prefix(&regular)
                    .is_some_and(|s| s.starts_with('['))
            {
                1
            } else if stem
                .strip_prefix(&target)
                .is_some_and(|s| s.starts_with('['))
            {
                2
            } else {
                3
            }
        })
        .map(|(_, path)| path)
}

/// 返回 Windows 的系统字体目录，即系统目录（`%SystemRoot%`，不一定在 C 盘）下的 `Fonts`。
pub(crate) fn windows_fonts() -> PathBuf {
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from)
        .join("Fonts")
}

/// 在 Windows 系统字体目录中按常见本地化/西文字体别名表快速查找字体文件，避免回退全盘扫描。
#[cfg(windows)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "matches platform font lookup signature (family, bold, italic)"
)]
pub(super) fn windows_known_font(name: &str, bold: bool, italic: bool) -> Option<FontFile> {
    windows_known_font_in(&windows_fonts(), name, bold, italic)
}

/// 在指定字体目录 `fonts_dir` 中按 Windows 常见字体别名表查找匹配的文件和集合下标。
#[cfg(any(windows, test))]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "matches platform font lookup signature (family, bold, italic)"
)]
pub(super) fn windows_known_font_in(
    fonts_dir: &std::path::Path,
    name: &str,
    bold: bool,
    italic: bool,
) -> Option<FontFile> {
    struct Alias {
        regular: &'static str,
        bold: Option<&'static str>,
        italic: Option<&'static str>,
        bold_italic: Option<&'static str>,
        index: Option<u32>,
    }

    const fn alias(
        regular: &'static str,
        bold: Option<&'static str>,
        italic: Option<&'static str>,
        bold_italic: Option<&'static str>,
        index: Option<u32>,
    ) -> Alias {
        Alias {
            regular,
            bold,
            italic,
            bold_italic,
            index,
        }
    }

    let key = normalize(name);
    let entry = match key.as_str() {
        "微软雅黑" | "microsoftyahei" => {
            alias("msyh.ttc", Some("msyhbd.ttc"), None, None, Some(0))
        }
        "微软雅黑light" | "microsoftyaheilight" => {
            alias("msyhl.ttc", None, None, None, Some(0))
        }
        "宋体" | "simsun" => alias("simsun.ttc", None, None, None, Some(0)),
        "新宋体" | "nsimsun" => alias("simsun.ttc", None, None, None, Some(1)),
        "黑体" | "simhei" => alias("simhei.ttf", None, None, None, None),
        "楷体" | "kaiti" | "楷体gb2312" => alias("simkai.ttf", None, None, None, None),
        "仿宋" | "fangsong" | "仿宋gb2312" => alias("simfang.ttf", None, None, None, None),
        "等线" | "dengxian" => alias("Deng.ttf", Some("Dengb.ttf"), None, None, None),
        "等线light" | "dengxianlight" => alias("Dengl.ttf", None, None, None, None),
        "微软正黑体" | "microsoftjhenghei" => {
            alias("msjh.ttc", Some("msjhbd.ttc"), None, None, Some(0))
        }
        "微软正黑体light" | "microsoftjhengheilight" => {
            alias("msjhl.ttc", None, None, None, Some(0))
        }
        "标楷体" | "dfkaisb" => alias("kaiu.ttf", None, None, None, None),
        "细明体" | "mingliu" => alias("mingliu.ttc", None, None, None, Some(0)),
        "新细明体" | "pmingliu" => alias("mingliu.ttc", None, None, None, Some(1)),
        "consolas" => alias(
            "consola.ttf",
            Some("consolab.ttf"),
            Some("consolai.ttf"),
            Some("consolaz.ttf"),
            None,
        ),
        "segoeui" => alias(
            "segoeui.ttf",
            Some("segoeuib.ttf"),
            Some("segoeuii.ttf"),
            Some("segoeuiz.ttf"),
            None,
        ),
        "cascadiamono" => alias("CascadiaMono.ttf", None, None, None, None),
        "cascadiacode" => alias("CascadiaCode.ttf", None, None, None, None),
        "timesnewroman" => alias(
            "times.ttf",
            Some("timesbd.ttf"),
            Some("timesi.ttf"),
            Some("timesbi.ttf"),
            None,
        ),
        "couriernew" => alias(
            "cour.ttf",
            Some("courbd.ttf"),
            Some("couri.ttf"),
            Some("courbi.ttf"),
            None,
        ),
        "cambria" => alias(
            "cambria.ttc",
            Some("cambriab.ttf"),
            Some("cambriai.ttf"),
            Some("cambriaz.ttf"),
            None,
        ),
        "calibri" => alias(
            "calibri.ttf",
            Some("calibrib.ttf"),
            Some("calibrii.ttf"),
            Some("calibriz.ttf"),
            None,
        ),
        "arial" => alias(
            "arial.ttf",
            Some("arialbd.ttf"),
            Some("ariali.ttf"),
            Some("arialbi.ttf"),
            None,
        ),
        "georgia" => alias(
            "georgia.ttf",
            Some("georgiab.ttf"),
            Some("georgiai.ttf"),
            Some("georgiaz.ttf"),
            None,
        ),
        "verdana" => alias(
            "verdana.ttf",
            Some("verdanab.ttf"),
            Some("verdanai.ttf"),
            Some("verdanaz.ttf"),
            None,
        ),
        "tahoma" => alias("tahoma.ttf", Some("tahomabd.ttf"), None, None, None),
        _ => return None,
    };
    let styled = match (bold, italic) {
        (true, true) => entry.bold_italic.or(entry.bold).or(entry.italic),
        (true, false) => entry.bold,
        (false, true) => entry.italic,
        (false, false) => None,
    };
    let pick = |file: &str, index: Option<u32>| {
        let path = fonts_dir.join(file);
        path.is_file().then_some(FontFile {
            path,
            postscript: None,
            index,
        })
    };
    styled
        .and_then(|file| pick(file, None))
        .or_else(|| pick(entry.regular, entry.index))
}

/// 返回要查找的字体目录，包括系统的和当前用户的。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn font_dirs() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        let mut dirs = vec![
            PathBuf::from("/System/Library/Fonts"),
            PathBuf::from("/System/Library/Fonts/Supplemental"),
            PathBuf::from("/Library/Fonts"),
        ];
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join("Library/Fonts"));
        }
        return dirs;
    }
    if cfg!(target_os = "windows") {
        let mut dirs = vec![windows_fonts()];
        // 仅为当前用户安装的字体。
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft\\Windows\\Fonts"));
        }
        return dirs;
    }
    // `/usr/share/fonts` 已经包含 `truetype` 等子目录，不再单独列出。
    let mut dirs = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".local/share")));
    dirs.extend(data.map(|data| data.join("fonts")));
    dirs.extend(home.map(|home| home.join(".fonts")));
    dirs
}

/// 返回规范化后的字体名：去掉空格、连字符和下划线并转为小写。
///
/// 字体名中的空格、连字符和下划线不一定出现在文件名里，比较前要统一去掉。
pub(super) fn normalize(name: &str) -> String {
    name.to_ascii_lowercase().replace([' ', '-', '_'], "")
}

/// 递归遍历 `dir`，把每个文件的（规范化文件名，路径）收集到 `out`。
///
/// 目录深度超过 6 层时停止遍历，以限制开销。
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn walk(dir: &std::path::Path, out: &mut Vec<(String, PathBuf)>, depth: usize) {
    if depth > 6 {
        return;
    }

    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out, depth + 1);
            continue;
        }

        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        out.push((normalize(stem), path));
    }
}

/// CoreText 调用的封装。
///
/// CoreText 是外部函数与外部类型，使用约束和字体对象的生命周期都由系统管理。本模块只把字体
/// 对象当作句柄传递，不复制其内部数据；每个 `unsafe` 块上方的 `// SAFETY:` 注释写明前提。
#[cfg(target_os = "macos")]
// 本模块的 `unsafe` 仅用于调用 CoreText，不扩散到其他模块。
#[allow(unsafe_code, reason = "calls native system font library FFI")]
mod macos {
    use objc2_core_foundation::{CFArray, CFRange, CFRetained, CFString, CFURL};
    use objc2_core_text::{
        CTFont, CTFontDescriptor, CTFontManagerCopyAvailableFontFamilyNames, CTFontSymbolicTraits,
        kCTFontNameAttribute, kCTFontURLAttribute,
    };

    use super::{FaceMatch, FontFile};

    pub(super) fn fallback_for(c: char) -> Option<FontFile> {
        let base = CFString::from_str("Helvetica");
        let mut utf8 = [0; 4];
        let text = CFString::from_str(c.encode_utf8(&mut utf8));
        let range = CFRange {
            location: 0,
            length: c.len_utf16() as isize,
        };
        // SAFETY: The font name and UTF-16 range are valid for the retained string.
        let descriptor = unsafe {
            CTFont::with_name(&base, 13.0, std::ptr::null())
                .for_string(&text, range)
                .font_descriptor()
        };
        font_file(&descriptor).filter(|file| {
            !file
                .path
                .file_stem()
                .is_some_and(|name| name.eq_ignore_ascii_case("LastResort"))
        })
    }

    /// 在字族存在的前提下，按粗体、斜体请求变体；字族不存在时返回 `None`。
    ///
    /// 同时要求粗体和斜体而找不到时，依次退为只要粗体、只要斜体。
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "legacy multi-bool signature; replace when refactoring this module"
    )]
    pub(super) fn resolve_face(family: &str, bold: bool, italic: bool) -> Option<FaceMatch> {
        let matched = lookup(family)?;
        // SAFETY: `matched` 是 `lookup` 返回的有效描述符，调用期间保持存活；矩阵参数传 null
        // 表示使用单位矩阵，`CTFontCreateWithFontDescriptor` 接受该值。
        let base = unsafe { CTFont::with_font_descriptor(&matched, 13.0, std::ptr::null()) };
        let want = |b: bool, i: bool| {
            let mut traits = CTFontSymbolicTraits::empty();
            if b {
                traits |= CTFontSymbolicTraits::TraitBold;
            }
            if i {
                traits |= CTFontSymbolicTraits::TraitItalic;
            }
            traits
        };
        let mut font = base.clone();
        for (b, i) in [(bold, italic), (bold, false), (false, italic)] {
            let traits = want(b, i);
            if traits.is_empty() {
                continue;
            }
            // SAFETY: `base` 是上文创建的有效 `CTFont`，整个调用期间保持存活；矩阵为 null 时
            // 使用单位矩阵。找不到变体时返回 `None`，返回值判空后才使用。
            let styled =
                unsafe { base.copy_with_symbolic_traits(0.0, std::ptr::null(), traits, traits) };
            if let Some(styled) = styled {
                font = styled;
                break;
            }
        }
        // SAFETY: 只读查询。`font` 在上面的循环里得到，在本函数内保持存活。
        let traits = unsafe { font.symbolic_traits() };
        // SAFETY: 只读查询。`font` 在本函数内保持存活；返回的描述符由调用方持有。
        let descriptor = unsafe { font.font_descriptor() };
        Some(FaceMatch {
            file: font_file(&descriptor)?,
            bold: traits.contains(CTFontSymbolicTraits::TraitBold),
            italic: traits.contains(CTFontSymbolicTraits::TraitItalic),
        })
    }

    /// 返回系统中已安装的字族名，名称可能是本地化的。
    pub(super) fn families() -> Vec<String> {
        // SAFETY: 该函数没有前提条件，返回的数组由调用方持有。文档写明元素都是 `CFString`，
        // 因此可以按 `CFArray<CFString>` 使用。
        let names: CFRetained<CFArray<CFString>> =
            unsafe { CFRetained::cast_unchecked(CTFontManagerCopyAvailableFontFamilyNames()) };
        names.iter().map(|name| name.to_string()).collect()
    }

    /// 用 CoreText 按名字查找字体文件；系统里没有该名字的字体时返回 `None`。
    pub(super) fn resolve(name: &str) -> Option<FontFile> {
        lookup(name).and_then(|descriptor| font_file(&descriptor))
    }

    /// 返回 CoreText 按名字选中的字体描述符；系统里没有该名字时返回 `None`。
    ///
    /// 名字可以是字族名（取常规体）、PostScript 名或本地化名称（如 `苹方-简`）。按名字创建字体
    /// （`CTFontCreateWithName`）在找不到时静默换成 Helvetica，匹配描述符则直接返回空，因此用
    /// 后者判断字体是否存在。以 `.` 开头的名字为系统保留，直接视为不存在。
    fn lookup(name: &str) -> Option<CFRetained<CTFontDescriptor>> {
        if name.is_empty() || name.starts_with('.') {
            return None;
        }
        let requested = CFString::from_str(name);
        // SAFETY: `requested` 是有效的 `CFString`，调用期间保持存活；字号为 0 时描述符中不含
        // 字号属性，`CTFontDescriptorCreateWithNameAndSize` 接受该值。
        let descriptor = unsafe { CTFontDescriptor::with_name_and_size(&requested, 0.0) };
        // SAFETY: `descriptor` 是上一行创建的有效描述符；不指定必须匹配的属性时传 null，
        // `CTFontDescriptorCreateMatchingFontDescriptor` 接受该值。
        unsafe { descriptor.matching_font_descriptor(None) }
    }

    /// 返回描述符对应的字体文件和 PostScript 名；文件不存在或没有该属性时返回 `None`。
    fn font_file(descriptor: &CTFontDescriptor) -> Option<FontFile> {
        // SAFETY: 只读查询；`descriptor` 在调用期间保持存活，属性缺失时返回 `None`。
        let url = unsafe { descriptor.attribute(kCTFontURLAttribute) }?;
        // 取文件系统路径，不取 URL 的路径部分：后者带百分号转义，含空格的文件名（例如
        // `Hiragino Sans GB.ttc`）会变成 `Hiragino%20Sans%20GB.ttc`，找不到文件。
        let path = url.downcast::<CFURL>().ok()?.to_file_path()?;
        // SAFETY: 只读查询；`descriptor` 在调用期间保持存活，属性缺失时 `attribute` 返回 `None`，
        // 返回的 `CFType` 由本函数持有并立即转成 `CFString`。
        let postscript = unsafe { descriptor.attribute(kCTFontNameAttribute) }
            .and_then(|name| name.downcast::<CFString>().ok())
            .map(|name| name.to_string());
        path.is_file().then_some(FontFile {
            path,
            postscript,
            index: None,
        })
    }
}

#[cfg(test)]
mod tests;

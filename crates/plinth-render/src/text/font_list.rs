//! 已安装的字体：设置中的字体菜单从这里取字族，按名字找不到字体时也在这里按宽松的写法再找一次。
//!
//! macOS 向 CoreText 查询字族；其他平台读取字体目录下每个字体文件的名字表。

use std::path::PathBuf;
use std::sync::OnceLock;

use skrifa::Font;
#[cfg(any(not(target_os = "macos"), test))]
use skrifa::font::attribute::Style;
#[cfg(any(not(target_arch = "wasm32"), test))]
use skrifa::raw::types::GlyphId;
#[cfg(any(not(target_os = "macos"), test))]
use skrifa::raw::types::NameId;

use super::face::Face;
#[cfg(any(not(target_arch = "wasm32"), test))]
use super::face::{glyph, load, select};
use super::font_path::{FontFile, normalize};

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
/// 自行安装了同名字体时优先使用安装的字体。
#[cfg(target_os = "macos")]
fn resolve_name(name: &str) -> Option<FontFile> {
    super::font_path::exact_font(name)
        .or_else(|| find_family(name).map(|family| family.file.clone()))
}

/// 返回字体名 `name` 对应的字体文件：Linux 优先查询 fontconfig，否则先按文件名查找
/// （并优先匹配常规体 400），再按已安装字族名查找；找不到时返回 `None`。
#[cfg(not(target_os = "macos"))]
fn resolve_name(name: &str) -> Option<FontFile> {
    if let Some(found) = super::fontconfig::lookup(name, false, false) {
        return Some(found.file);
    }
    let family = || find_family(name).map(|family| family.file.clone());
    if super::fontconfig::available() {
        return family();
    }
    super::font_path::resolve_file_name(name).or_else(family)
}

/// 一个已安装的字族。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFamily {
    /// 字族名，可以直接作为字体设置的值。
    pub name: String,
    /// 是否为等宽字体。
    pub monospace: bool,
    /// 是否包含基本拉丁字母和数字字形（可用于预览字体名本身）。
    pub latin: bool,
    /// 是否包含常见中文汉字字形。
    pub cjk: bool,
    /// 字族中常规体所在的文件。
    pub(crate) file: FontFile,
}

/// 返回已安装的字族，按名字排序（不区分大小写）。
///
/// 第一次调用时读取字体文件，字体多时耗时明显，应先在后台线程调用一次；之后直接返回结果。程序
/// 运行期间新安装的字体需要重启后才能列出。
pub fn installed_fonts() -> &'static [FontFamily] {
    static FONTS: OnceLock<Vec<FontFamily>> = OnceLock::new();
    FONTS.get_or_init(|| sorted(list()))
}

/// 返回规范化后的名字与 `name` 相同的已安装字族在
/// [`installed_fonts`] 中的下标；没有时返回 `None`。
pub fn find_installed_family(name: &str) -> Option<usize> {
    let target = normalize(name);
    if target.is_empty() {
        return None;
    }
    installed_fonts()
        .iter()
        .position(|family| normalize(&family.name) == target)
}

/// 返回规范化后的名字（见 [`normalize`]）与 `name` 相同的字族；没有时返回 `None`。
pub(crate) fn find_family(name: &str) -> Option<&'static FontFamily> {
    find_installed_family(name).map(|index| &installed_fonts()[index])
}

/// 按名字排序；规范化后相同的名字只留一个。
fn sorted(mut families: Vec<FontFamily>) -> Vec<FontFamily> {
    families.sort_by_cached_key(|family| (family.name.to_lowercase(), family.name.clone()));
    families.dedup_by_key(|family| normalize(&family.name));
    families
}

/// 返回 CoreText 列出的字族，以及它不列出但可以按名字使用的系统字体；以 `.` 开头的名字是系统保留
/// 的，不列出。
#[cfg(target_os = "macos")]
fn list() -> Vec<FontFamily> {
    use super::font_path::{exact_font, macos_families};

    macos_families()
        .into_iter()
        .chain(["SF Mono".to_owned(), "SF Pro".to_owned()])
        .filter(|name| !name.starts_with('.'))
        .filter_map(|name| {
            let file = exact_font(&name)?;
            let (monospace, latin, cjk) = file_traits(&file);
            Some(FontFamily {
                name,
                monospace,
                latin,
                cjk,
                file,
            })
        })
        .collect()
}

/// 读取 `file` 的常规体字面特征：`(monospace, latin, cjk)`；无法读取时均返回 `false`。
#[cfg(target_os = "macos")]
fn file_traits(file: &FontFile) -> (bool, bool, bool) {
    let Some(data) = load(&file.path) else {
        return (false, false, false);
    };
    select(&data, file.postscript.as_deref(), file.index)
        .map(|selected| inspect_traits(&selected.font))
        .unwrap_or((false, false, false))
}

#[cfg(target_arch = "wasm32")]
fn list() -> Vec<FontFamily> {
    [
        ("Inter", false, true, false, "web-font://ui"),
        ("JetBrains Mono", true, true, false, "web-font://mono"),
    ]
    .into_iter()
    .filter_map(|(name, monospace, latin, cjk, path)| {
        let p = std::path::Path::new(path);
        super::face::web_font_data(p)?;
        Some(FontFamily {
            name: name.to_owned(),
            monospace,
            latin,
            cjk,
            file: FontFile::first(p),
        })
    })
    .collect()
}

/// 返回字体目录下或 fontconfig 列出的字体文件中的字族。
#[cfg(all(not(target_os = "macos"), not(target_arch = "wasm32")))]
fn list() -> Vec<FontFamily> {
    match super::fontconfig::files() {
        Some(paths) => scan(paths.iter()),
        None => scan(super::font_path::font_index().iter().map(|(_, path)| path)),
    }
}

/// 读取 `paths` 中各字体文件的名字表，返回其中的字族；字族中有多个字体时取最接近常规体的一个。
///
/// 不是字体或画不出字形的文件跳过。
#[cfg(any(all(not(target_os = "macos"), not(target_arch = "wasm32")), test))]
fn scan<'a>(paths: impl Iterator<Item = &'a std::path::PathBuf>) -> Vec<FontFamily> {
    use std::collections::HashMap;

    let mut found: HashMap<String, (RegularRank, FontFamily)> = HashMap::new();
    for path in paths {
        let is_font = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["ttf", "otf", "ttc", "otc"]
                .iter()
                .any(|known| e.eq_ignore_ascii_case(known))
        });
        if !is_font {
            continue;
        }
        let Some(data) = load(path) else {
            continue;
        };
        let count = super::face::font_count(&data);
        for (index, font) in super::face::fonts(&data) {
            let Some(name) = family_name(&font).filter(|n| !n.starts_with('.')) else {
                continue;
            };
            let postscript = super::face::postscript_name(&font);
            let index = (count > 1).then_some(index);
            let usable = select(&data, postscript.as_deref(), index).is_some();
            if !usable {
                continue;
            }
            let rank = regular_rank(&font);
            let (monospace, latin, cjk) = inspect_traits(&font);
            let family = FontFamily {
                name: name.clone(),
                monospace,
                latin,
                cjk,
                file: FontFile {
                    path: path.clone(),
                    postscript,
                    index,
                },
            };
            let key = normalize(&name);
            let closer = found.get(&key).is_none_or(|(best, _)| rank < *best);
            if closer {
                found.insert(key, (rank, family));
            }
        }
    }
    found.into_values().map(|(_, family)| family).collect()
}

/// 返回字体所属的字族名：优先取把各字重归为一族的排版字族名。
#[cfg(any(not(target_os = "macos"), test))]
pub(super) fn family_name(font: &Font) -> Option<String> {
    let name = super::face::family(font)?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// 字面距离字族常规体的排序键：`(是否斜体, 子族样式优先级, 与 400 字重的差距)`。
#[cfg(any(not(target_os = "macos"), test))]
pub(super) type RegularRank = (bool, u8, u16);

/// 评估字面接近常规体的程度：正体优先于斜体，其次看样式名（见 [`style_rank`]），最后按与 400 字重的距离。
#[cfg(any(not(target_os = "macos"), test))]
pub(super) fn regular_rank(font: &Font) -> RegularRank {
    let attributes = font.default_attributes();
    let italic = attributes.style != Style::Normal;
    let weight = attributes.weight.value().round() as i32;
    (italic, style_rank(font), weight.abs_diff(400) as u16)
}

/// Regular 为 0，Normal / Book / Roman / Standard 为 1，其余为 2。
#[cfg(any(not(target_os = "macos"), test))]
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

/// 检测字体常规体的等宽性、拉丁覆盖与常见汉字覆盖。
#[cfg(any(not(target_arch = "wasm32"), test))]
fn inspect_traits(font: &Font) -> (bool, bool, bool) {
    let monospace = is_monospace(font);
    let latin = ['A', 'g', '0'].into_iter().all(|c| glyph(font, c) != 0);
    let cjk = ['中', '永', '字'].into_iter().all(|c| glyph(font, c) != 0);
    (monospace, latin, cjk)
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

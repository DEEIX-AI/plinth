//! Linux 字体查询：在运行时动态加载 `libfontconfig`。
//!
//! 找不到 `libfontconfig` 时全部接口返回空或 `None`，调用方退回标准字体目录。

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::CString;
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use std::time::Duration;

    use ::fontconfig::{
        FC_FAMILY, FC_SLANT, FC_SLANT_ITALIC, FC_WEIGHT, FC_WEIGHT_BOLD, Fontconfig, Pattern,
        list_fonts,
    };

    use crate::text::font_path::FontFile;

    pub(crate) struct Match {
        pub(crate) file: FontFile,
        families: Vec<String>,
    }

    const SORTED_FONTS: usize = 64;
    const CHAR_FONTS: usize = 8;
    const SORT_TIMEOUT: Duration = Duration::from_secs(2);
    const PROBE: &str = "plinth fontconfig probe 2f6d9a";

    const GENERIC: [&str; 13] = [
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
        "emoji",
        "math",
        "fangsong",
        "sans",
        "sans serif",
        "mono",
        "system ui",
    ];

    fn current() -> Option<&'static Fontconfig> {
        static CONFIG: OnceLock<Option<Fontconfig>> = OnceLock::new();
        CONFIG.get_or_init(Fontconfig::new).as_ref()
    }

    pub(crate) fn best(pattern: &str) -> Option<Match> {
        let config = current()?;
        let mut pattern = raw::parse(config, pattern)?;
        Match::from_pattern(&raw::font_match(config, &mut pattern)?)
    }

    pub(crate) fn sorted(pattern: &str) -> Vec<FontFile> {
        let pattern = pattern.to_owned();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(covering(&pattern, SORTED_FONTS));
        });
        receiver.recv_timeout(SORT_TIMEOUT).unwrap_or_default()
    }

    pub(crate) fn for_char(pattern: &str, c: char) -> Option<FontFile> {
        let config = current()?;
        let mut pattern = raw::parse(config, pattern)?;
        raw::sort_for_char(config, &mut pattern, c, CHAR_FONTS)
    }

    fn covering(pattern: &str, limit: usize) -> Vec<FontFile> {
        let Some(config) = current() else {
            return Vec::new();
        };
        let Some(mut pattern) = raw::parse(config, pattern) else {
            return Vec::new();
        };
        raw::sort(config, &mut pattern, limit)
    }

    pub(crate) fn files() -> Option<Vec<PathBuf>> {
        let pattern = Pattern::new(current()?).ok()?;
        let set = list_fonts(&pattern, None).ok()?;
        let mut paths: Vec<PathBuf> = set.iter().filter_map(|font| raw::path(&font)).collect();
        paths.sort_unstable();
        paths.dedup();
        Some(paths)
    }

    pub(crate) fn available() -> bool {
        current().is_some()
    }

    pub(crate) fn lookup(family: &str, bold: bool, italic: bool) -> Option<Match> {
        let family = family.trim();
        if family.is_empty() {
            return None;
        }
        let config = current()?;
        let mut matching = request(config, family, bold, italic)?;
        let found = Match::from_pattern(&raw::font_match(config, &mut matching)?)?;
        if is_generic(family) || names_family(&found.families, family) {
            return Some(found);
        }

        let mut substituted = request(current()?, family, bold, italic)?;
        substituted.config_substitute().ok()?;
        let requested = without_family(raw::families(&substituted), family);
        let mut probe = request(current()?, PROBE, bold, italic)?;
        probe.config_substitute().ok()?;
        let probe = without_family(raw::families(&probe), PROBE);
        let added = families_added(&requested, &probe);
        let installed = added
            .iter()
            .any(|name| is_generic(name) || names_family(&found.families, name));
        (!added.is_empty() && installed).then_some(found)
    }

    fn request<'a>(
        config: &'a Fontconfig,
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Option<Pattern<'a>> {
        let mut pattern = Pattern::new(config).ok()?;
        let value = CString::new(family).ok()?;
        pattern.add_string(FC_FAMILY, &value).ok()?;
        if bold {
            pattern.add_integer(FC_WEIGHT, FC_WEIGHT_BOLD).ok()?;
        }
        if italic {
            pattern.add_integer(FC_SLANT, FC_SLANT_ITALIC).ok()?;
        }
        Some(pattern)
    }

    impl Match {
        fn from_pattern(pattern: &Pattern<'_>) -> Option<Match> {
            Some(Match {
                file: raw::file(pattern)?,
                families: raw::families(pattern),
            })
        }
    }

    fn names_family(found: &[String], family: &str) -> bool {
        let family = family_key(family);
        found.iter().any(|name| family_key(name) == family)
    }

    fn is_generic(family: &str) -> bool {
        let family = family_key(family);
        GENERIC.iter().any(|generic| family_key(generic) == family)
    }

    fn family_key(family: &str) -> String {
        family
            .chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect()
    }

    fn without_family(families: Vec<String>, family: &str) -> Vec<String> {
        let family = family_key(family);
        families
            .into_iter()
            .filter(|name| family_key(name) != family)
            .collect()
    }

    fn families_added(requested: &[String], probe: &[String]) -> Vec<String> {
        let mut remaining = probe.to_vec();
        requested
            .iter()
            .filter(|family| {
                let key = family_key(family);
                match remaining.iter().position(|name| family_key(name) == key) {
                    Some(at) => {
                        remaining.remove(at);
                        false
                    }
                    None => true,
                }
            })
            .cloned()
            .collect()
    }

    #[allow(unsafe_code)]
    mod raw {
        use std::ffi::{CStr, CString, c_char, c_int};
        use std::os::unix::ffi::OsStrExt;
        use std::path::PathBuf;
        use std::ptr::{self, NonNull};

        use ::fontconfig::{FC_FAMILY, FC_FILE, FC_POSTSCRIPT_NAME, Fontconfig, Pattern};
        use yeslogic_fontconfig_sys as sys;
        use yeslogic_fontconfig_sys::constants::FC_CHARSET;
        use yeslogic_fontconfig_sys::statics::{LIB, LIB_RESULT};

        use crate::text::font_path::FontFile;

        pub(super) fn parse<'a>(config: &'a Fontconfig, pattern: &str) -> Option<Pattern<'a>> {
            if LIB_RESULT.is_err() {
                return None;
            }
            let pattern = CString::new(pattern).ok()?;
            // SAFETY: libfontconfig 已加载，`pattern` 为以 NUL 结尾的字符串，返回值已判空。
            let raw = unsafe { (LIB.FcNameParse)(pattern.as_ptr().cast::<u8>()) };
            let raw = NonNull::new(raw)?;
            // SAFETY: `FcNameParse` 返回归属调用方的新模式，此后不再直接使用 `raw`。
            Some(unsafe { adopt(config, raw) })
        }

        pub(super) fn font_match<'a>(
            config: &'a Fontconfig,
            pattern: &mut Pattern<'_>,
        ) -> Option<Pattern<'a>> {
            if LIB_RESULT.is_err() {
                return None;
            }
            pattern.config_substitute().ok()?;
            pattern.default_substitute();
            let mut result = sys::FcResultNoMatch;
            // SAFETY: libfontconfig 已加载，`pattern` 有效，传空配置代表当前默认配置，
            // `result` 为可写局部变量，返回值已判空。
            let raw =
                unsafe { (LIB.FcFontMatch)(ptr::null_mut(), pattern.as_mut_ptr(), &mut result) };
            let raw = NonNull::new(raw)?;
            // SAFETY: `FcFontMatch` 返回归属调用方的新模式，此后不再直接使用 `raw`。
            Some(unsafe { adopt(config, raw) })
        }

        pub(super) fn sort(
            config: &Fontconfig,
            pattern: &mut Pattern<'_>,
            limit: usize,
        ) -> Vec<FontFile> {
            if LIB_RESULT.is_err() || pattern.config_substitute().is_err() {
                return Vec::new();
            }
            pattern.default_substitute();
            let mut result = sys::FcResultNoMatch;
            // SAFETY: libfontconfig 已加载且 `pattern` 有效，返回值已判空。
            let set = unsafe {
                (LIB.FcFontSort)(
                    ptr::null_mut(),
                    pattern.as_mut_ptr(),
                    1,
                    ptr::null_mut(),
                    &mut result,
                )
            };
            let Some(set) = NonNull::new(set) else {
                return Vec::new();
            };
            // SAFETY: 返回的集合在下方销毁前持有的 `nfont` 个模式指针均有效。
            let fonts = unsafe {
                let set = set.as_ref();
                let count = usize::try_from(set.nfont).unwrap_or(0);
                if set.fonts.is_null() {
                    &[][..]
                } else {
                    std::slice::from_raw_parts(set.fonts, count)
                }
            };
            let files = fonts
                .iter()
                .take(limit)
                .filter_map(|&raw| {
                    // SAFETY: `raw` 为集合中的有效模式；`from_pattern` 增加一次引用并在 Drop 时释放。
                    let pattern = unsafe { Pattern::from_pattern(config, raw) };
                    file(&pattern)
                })
                .collect();
            // SAFETY: 集合由 `FcFontSort` 创建，此处销毁且之后不再访问 `fonts`。
            unsafe { (LIB.FcFontSetDestroy)(set.as_ptr()) };
            files
        }

        /// # Safety
        ///
        /// libfontconfig 已加载，`raw` 为调用方持有一次引用的有效模式且之后不再直接使用。
        unsafe fn adopt(config: &Fontconfig, raw: NonNull<sys::FcPattern>) -> Pattern<'_> {
            // SAFETY: `raw` 有效，`from_pattern` 增加一次引用计数。
            let pattern = unsafe { Pattern::from_pattern(config, raw.as_ptr()) };
            // SAFETY: 释放调用方持有的那一次引用，仅留 `Pattern` 持有的引用。
            unsafe { (LIB.FcPatternDestroy)(raw.as_ptr()) };
            pattern
        }

        pub(super) fn path(pattern: &Pattern<'_>) -> Option<PathBuf> {
            let path = string(pattern, FC_FILE, 0)?;
            let path = PathBuf::from(std::ffi::OsStr::from_bytes(path.to_bytes()));
            path.is_file().then_some(path)
        }

        pub(super) fn families(pattern: &Pattern<'_>) -> Vec<String> {
            let mut families = Vec::new();
            for index in 0.. {
                let Some(family) = string(pattern, FC_FAMILY, index) else {
                    break;
                };
                families.push(family.to_string_lossy().into_owned());
            }
            families
        }

        pub(super) fn file(pattern: &Pattern<'_>) -> Option<FontFile> {
            let path = path(pattern)?;
            let postscript = pattern
                .get_string(FC_POSTSCRIPT_NAME)
                .ok()
                .filter(|name| !name.is_empty())
                .map(str::to_owned);
            let collection = path
                .extension()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("ttc") || ext.eq_ignore_ascii_case("otc")
                });
            let index = pattern
                .face_index()
                .ok()
                .and_then(|index| u32::try_from(index & 0xFFFF).ok());
            Some(FontFile {
                path,
                postscript,
                index: collection.then_some(index).flatten(),
            })
        }

        pub(super) fn sort_for_char(
            config: &Fontconfig,
            pattern: &mut Pattern<'_>,
            c: char,
            limit: usize,
        ) -> Option<FontFile> {
            if LIB_RESULT.is_err() {
                return None;
            }
            // SAFETY: libfontconfig 已加载，字符集由调用方创建并立即销毁，模式持有自身引用。
            unsafe {
                let wanted = NonNull::new((LIB.FcCharSetCreate)())?;
                (LIB.FcCharSetAddChar)(wanted.as_ptr(), u32::from(c));
                (LIB.FcPatternAddCharSet)(
                    pattern.as_mut_ptr(),
                    FC_CHARSET.as_ptr(),
                    wanted.as_ptr(),
                );
                (LIB.FcCharSetDestroy)(wanted.as_ptr());
            }
            pattern.config_substitute().ok()?;
            pattern.default_substitute();
            let mut result = sys::FcResultNoMatch;
            // SAFETY: 同 `sort`。
            let set = unsafe {
                (LIB.FcFontSort)(
                    ptr::null_mut(),
                    pattern.as_mut_ptr(),
                    1,
                    ptr::null_mut(),
                    &mut result,
                )
            };
            let set = NonNull::new(set)?;
            // SAFETY: 同 `sort`。
            let fonts = unsafe {
                let set = set.as_ref();
                let count = usize::try_from(set.nfont).unwrap_or(0);
                if set.fonts.is_null() {
                    &[][..]
                } else {
                    std::slice::from_raw_parts(set.fonts, count)
                }
            };
            let found = fonts.iter().take(limit).find_map(|&raw| {
                let mut charset: *mut sys::FcCharSet = ptr::null_mut();
                // SAFETY: `raw` 在集合销毁前有效，`charset` 为只读内部指针。
                let has = unsafe {
                    (LIB.FcPatternGetCharSet)(raw, FC_CHARSET.as_ptr(), 0, &mut charset)
                        == sys::FcResultMatch
                        && !charset.is_null()
                        && (LIB.FcCharSetHasChar)(charset, u32::from(c)) != 0
                };
                if !has {
                    return None;
                }
                // SAFETY: 同 `sort`。
                let pattern = unsafe { Pattern::from_pattern(config, raw) };
                file(&pattern)
            });
            // SAFETY: 集合由 `FcFontSort` 创建，此处销毁。
            unsafe { (LIB.FcFontSetDestroy)(set.as_ptr()) };
            found
        }

        fn string<'a>(pattern: &'a Pattern<'_>, name: &CStr, index: c_int) -> Option<&'a CStr> {
            if LIB_RESULT.is_err() {
                return None;
            }
            let mut value: *mut sys::FcChar8 = ptr::null_mut();
            // SAFETY: `pattern` 有效，返回值归属 `pattern`。
            let result = unsafe {
                (LIB.FcPatternGetString)(
                    pattern.as_ptr() as *mut _,
                    name.as_ptr(),
                    index,
                    &mut value,
                )
            };
            if result != sys::FcResultMatch || value.is_null() {
                return None;
            }
            // SAFETY: `value` 为非空且以 NUL 结尾，生命周期不短于 `pattern`。
            Some(unsafe { CStr::from_ptr(value as *const c_char) })
        }
    }
}

#[cfg(not(target_os = "linux"))]
#[allow(dead_code)]
mod stub {
    use std::path::PathBuf;

    use crate::text::font_path::FontFile;

    pub(crate) struct Match {
        pub(crate) file: FontFile,
    }

    pub(crate) fn best(_pattern: &str) -> Option<Match> {
        None
    }

    pub(crate) fn sorted(_pattern: &str) -> Vec<FontFile> {
        Vec::new()
    }

    pub(crate) fn for_char(_pattern: &str, _c: char) -> Option<FontFile> {
        None
    }

    pub(crate) fn files() -> Option<Vec<PathBuf>> {
        None
    }

    pub(crate) fn available() -> bool {
        false
    }

    pub(crate) fn lookup(_family: &str, _bold: bool, _italic: bool) -> Option<Match> {
        None
    }
}

#[cfg(target_os = "linux")]
#[allow(unused_imports)]
pub(crate) use linux::{Match, available, best, files, for_char, lookup, sorted};
#[cfg(not(target_os = "linux"))]
#[allow(unused_imports)]
pub(crate) use stub::{available, best, files, for_char, lookup, sorted};

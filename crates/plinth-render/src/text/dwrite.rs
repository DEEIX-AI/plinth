//! Windows DirectWrite 系统字体查询与枚举。
//!
//! 非 Windows 平台提供轻量空实现，避免调用方散布平台条件分支。

#[cfg(windows)]
#[allow(unsafe_code, reason = "calls Windows DirectWrite COM API")]
mod win {
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, OnceLock, PoisonError, RwLock};

    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
        DWriteCreateFactory, IDWriteFactory, IDWriteFont, IDWriteFontCollection, IDWriteFontFile,
        IDWriteLocalFontFileLoader, IDWriteLocalizedStrings,
    };
    use windows::core::{BOOL, HSTRING, Interface};

    use crate::text::font_path::{FontFile, normalize};

    struct SystemCollection {
        collection: IDWriteFontCollection,
        normalized_names: OnceLock<HashMap<String, u32>>,
    }

    static COLLECTION: RwLock<Option<Option<Arc<SystemCollection>>>> = RwLock::new(None);

    fn load_collection(check_for_updates: bool) -> Option<Arc<SystemCollection>> {
        // SAFETY: `DWriteCreateFactory` 仅请求共享只读工厂实例，返回对象由 COM 智能指针管理。
        let factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok()?;
        let mut collection: Option<IDWriteFontCollection> = None;
        // SAFETY: `collection` 是有效的输出槽位；常规冷启动传 `false` 直接复用系统索引，
        // 显式刷新时传 `true` 检查新安装的字体。
        unsafe { factory.GetSystemFontCollection(&mut collection, check_for_updates) }.ok()?;
        Some(Arc::new(SystemCollection {
            collection: collection?,
            normalized_names: OnceLock::new(),
        }))
    }

    fn system_collection() -> Option<Arc<SystemCollection>> {
        if let Some(cached) = COLLECTION
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            return cached.clone();
        }
        let fresh = load_collection(false);
        let mut guard = COLLECTION.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(cached) = guard.as_ref() {
            return cached.clone();
        }
        *guard = Some(fresh.clone());
        fresh
    }

    fn refresh_system_collection() -> Option<Arc<SystemCollection>> {
        let fresh = load_collection(true);
        *COLLECTION.write().unwrap_or_else(PoisonError::into_inner) = Some(fresh.clone());
        fresh
    }

    fn normalized_index(sys: &SystemCollection) -> &HashMap<String, u32> {
        sys.normalized_names.get_or_init(|| {
            let mut map = HashMap::new();
            // SAFETY: `sys.collection` 是已成功初始化的有效系统字体集合。
            let count = unsafe { sys.collection.GetFontFamilyCount() };
            for i in 0..count {
                // SAFETY: `i < count`，索引在集合范围内。
                let Ok(family) = (unsafe { sys.collection.GetFontFamily(i) }) else {
                    continue;
                };
                // SAFETY: `family` 为有效的 `IDWriteFontFamily`。
                let Ok(names) = (unsafe { family.GetFamilyNames() }) else {
                    continue;
                };
                for name in localized_strings(&names) {
                    let key = normalize(&name);
                    if !key.is_empty() {
                        map.entry(key).or_insert(i);
                    }
                }
            }
            map
        })
    }

    fn localized_strings(strings: &IDWriteLocalizedStrings) -> Vec<String> {
        // SAFETY: `strings` 为有效的 `IDWriteLocalizedStrings`。
        let count = unsafe { strings.GetCount() };
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            // SAFETY: `i < count`，查询第 `i` 项长度。
            let Ok(len) = (unsafe { strings.GetStringLength(i) }) else {
                continue;
            };
            let mut buf = vec![0u16; len as usize + 1];
            // SAFETY: `buf` 长度为 `len + 1`，可容纳以 NUL 结尾的 UTF-16 字符串。
            if unsafe { strings.GetString(i, &mut buf) }.is_ok() {
                out.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
        }
        out
    }

    fn is_collection(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("ttc") || e.eq_ignore_ascii_case("otc"))
    }

    fn face_file_path(font: &IDWriteFont) -> Option<(PathBuf, u32)> {
        // SAFETY: `font` 为有效的 `IDWriteFont`。
        let face = unsafe { font.CreateFontFace() }.ok()?;
        let mut count = 0u32;
        // SAFETY: 首次调用传 `None` 仅查询所需文件数量。
        unsafe { face.GetFiles(&mut count, None) }.ok()?;
        if count == 0 {
            return None;
        }
        let mut files: Vec<Option<IDWriteFontFile>> = vec![None; count as usize];
        // SAFETY: `files` 缓冲区长度等于 `count`，由 DirectWrite 写入 COM 引用。
        unsafe { face.GetFiles(&mut count, Some(files.as_mut_ptr())) }.ok()?;
        let file = files.into_iter().next().flatten()?;
        let path = local_path(&file)?;
        // SAFETY: `face` 为有效的 `IDWriteFontFace`。
        let face_index = unsafe { face.GetIndex() };
        Some((path, face_index))
    }

    fn font_file_from_dwrite(font: &IDWriteFont) -> Option<FontFile> {
        let (path, face_index) = face_file_path(font)?;
        if !path.is_file() {
            return None;
        }
        let index = (face_index > 0 || is_collection(&path)).then_some(face_index);
        Some(FontFile {
            path,
            postscript: None,
            index,
        })
    }

    fn local_path(file: &IDWriteFontFile) -> Option<PathBuf> {
        // SAFETY: `file` 为有效的 `IDWriteFontFile`。
        let loader = unsafe { file.GetLoader() }.ok()?;
        let local: IDWriteLocalFontFileLoader = loader.cast().ok()?;
        let mut key_ptr = std::ptr::null_mut();
        let mut key_size = 0u32;
        // SAFETY: 返回的 `key_ptr` 指向 `file` 内部持有的只读键数据，在本函数内有效。
        unsafe { file.GetReferenceKey(&mut key_ptr, &mut key_size) }.ok()?;
        if key_ptr.is_null() {
            return None;
        }
        // SAFETY: `key_ptr` 与 `key_size` 由同一 `file` 的 `GetReferenceKey` 返回且有效。
        let len = unsafe { local.GetFilePathLengthFromKey(key_ptr, key_size) }.ok()?;
        let mut buf = vec![0u16; len as usize + 1];
        // SAFETY: `buf` 长度为 `len + 1`，可容纳以 NUL 结尾的 UTF-16 路径。
        unsafe { local.GetFilePathFromKey(key_ptr, key_size, &mut buf) }.ok()?;
        Some(PathBuf::from(OsString::from_wide(&buf[..len as usize])))
    }

    pub(crate) fn available() -> bool {
        system_collection().is_some()
    }

    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "matches platform font lookup signature (family, bold, italic)"
    )]
    pub(crate) fn lookup(family: &str, bold: bool, italic: bool) -> Option<FontFile> {
        let family = family.trim();
        if family.is_empty() || family.starts_with('.') {
            return None;
        }
        let sys = system_collection()?;
        let mut index = 0u32;
        let mut exists = BOOL(0);
        // SAFETY: `HSTRING` 在调用期间有效，`index` 和 `exists` 是有效的栈输出变量。
        let found = unsafe {
            sys.collection
                .FindFamilyName(&HSTRING::from(family), &mut index, &mut exists)
        }
        .is_ok()
            && exists.as_bool();
        if !found {
            let key = normalize(family);
            index = *normalized_index(&sys).get(&key)?;
        }
        // SAFETY: `index` 来自 `FindFamilyName` 或 `normalized_index`，保证在集合范围内。
        let fam = unsafe { sys.collection.GetFontFamily(index) }.ok()?;
        let weight = if bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        let style = if italic {
            DWRITE_FONT_STYLE_ITALIC
        } else {
            DWRITE_FONT_STYLE_NORMAL
        };
        // SAFETY: `fam` 为有效的 `IDWriteFontFamily`。
        let font =
            unsafe { fam.GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, style) }.ok()?;
        font_file_from_dwrite(&font)
    }

    pub(crate) fn files(refresh: bool) -> Option<Vec<PathBuf>> {
        let sys = if refresh {
            refresh_system_collection()
        } else {
            system_collection()
        }?;
        // SAFETY: `sys.collection` 为已成功初始化的系统字体集合。
        let family_count = unsafe { sys.collection.GetFontFamilyCount() };
        let mut paths = Vec::new();
        for i in 0..family_count {
            // SAFETY: `i < family_count`。
            let Ok(family) = (unsafe { sys.collection.GetFontFamily(i) }) else {
                continue;
            };
            // SAFETY: `family` 为有效的 `IDWriteFontFamily`。
            let font_count = unsafe { family.GetFontCount() };
            for j in 0..font_count {
                // SAFETY: `j < font_count`。
                let Ok(font) = (unsafe { family.GetFont(j) }) else {
                    continue;
                };
                if let Some((path, _)) = face_file_path(&font) {
                    paths.push(path);
                }
            }
        }
        paths.sort_unstable();
        paths.dedup();
        paths.retain(|p| p.is_file());
        Some(paths)
    }
}

#[cfg(windows)]
pub(crate) fn available() -> bool {
    win::available()
}

#[cfg(windows)]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "matches platform font lookup signature (family, bold, italic)"
)]
pub(crate) fn lookup(family: &str, bold: bool, italic: bool) -> Option<super::font_path::FontFile> {
    win::lookup(family, bold, italic)
}

#[cfg(windows)]
pub(crate) fn files(refresh: bool) -> Option<Vec<std::path::PathBuf>> {
    win::files(refresh)
}

#[cfg(not(windows))]
#[allow(dead_code, reason = "DirectWrite lookup is only used on Windows")]
pub(crate) fn available() -> bool {
    false
}

#[cfg(not(windows))]
#[allow(dead_code, reason = "DirectWrite lookup is only used on Windows")]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "matches platform font lookup signature (family, bold, italic)"
)]
pub(crate) fn lookup(
    _family: &str,
    _bold: bool,
    _italic: bool,
) -> Option<super::font_path::FontFile> {
    None
}

#[cfg(not(windows))]
#[cfg_attr(
    any(target_os = "macos", target_arch = "wasm32"),
    allow(dead_code, reason = "called only on Windows and Linux")
)]
pub(crate) fn files(_refresh: bool) -> Option<Vec<std::path::PathBuf>> {
    None
}

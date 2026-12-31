//! 剪贴板：读写系统剪贴板中的文本、文件和图片，并记录最近一次整行复制的文本。
//!
//! 测试不访问系统剪贴板：写入的内容保存在 [`Clipboard`] 的字段中，读取时从这些字段取，
//! 测试直接检查或预置这些字段。

use std::path::PathBuf;

#[cfg(any(test, windows))]
mod dib;

/// 剪贴板中的图片。大图编码为 PNG 需要时间，可以留到后台线程上再编码（[`Self::into_png`]）。
pub(crate) enum ClipImage {
    /// 已经是 PNG。
    #[cfg_attr(
        not(any(test, target_os = "macos")),
        allow(dead_code, reason = "called only on macOS or in test builds")
    )]
    Png(Vec<u8>),
    /// RGBA 像素，每像素 4 字节，逐行排列。
    #[cfg_attr(
        any(test, target_os = "macos", target_arch = "wasm32"),
        allow(dead_code, reason = "called only in non-test Windows and Linux builds")
    )]
    Rgba {
        width: usize,
        height: usize,
        bytes: Vec<u8>,
    },
}

impl ClipImage {
    /// Sample the raw clipboard before encoding discards its pixels. Encoded
    /// PNGs use the background decoder instead of decoding twice for a thumbnail.
    pub(super) fn thumbnail(&self) -> Option<plinth_preview::image::Pixels> {
        let Self::Rgba {
            width,
            height,
            bytes,
        } = self
        else {
            return None;
        };
        let (w, h) = (*width, *height);
        if bytes.len() <= 8 * 1024 * 1024 || w.checked_mul(h)?.checked_mul(4)? != bytes.len() {
            return None;
        }
        let step = w.max(h).div_ceil(512);
        let mut rgba = Vec::with_capacity(w.div_ceil(step) * h.div_ceil(step) * 4);
        for row in bytes.chunks_exact(w * 4).step_by(step) {
            for pixel in row.as_chunks::<4>().0.iter().step_by(step) {
                rgba.extend_from_slice(pixel);
            }
        }
        Some(plinth_preview::image::Pixels {
            width: w.div_ceil(step) as u32,
            height: h.div_ceil(step) as u32,
            rgba,
        })
    }

    /// 返回 PNG 编码；像素数据与尺寸不符时返回 `None`。
    pub(crate) fn into_png(self) -> Option<Vec<u8>> {
        match self {
            ClipImage::Png(png) => Some(png),
            ClipImage::Rgba {
                width,
                height,
                bytes,
            } => plinth_editor::paste::encode_png(width, height, &bytes),
        }
    }
}

/// 浏览器端（`wasm32`）的进程内剪贴板缓存。
#[cfg(all(not(test), target_arch = "wasm32"))]
static WASM_CLIPBOARD: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// 最近一次应用主动复制的文本，供浏览器宿主同步写入系统剪贴板。
#[cfg(all(not(test), target_arch = "wasm32"))]
static WASM_PENDING_COPY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// 从浏览器宿主写入剪贴板缓存（如粘贴事件前注入系统剪贴板文本）。
#[cfg(all(not(test), target_arch = "wasm32"))]
pub(crate) fn set_wasm_clipboard(text: String) {
    if let Ok(mut guard) = WASM_CLIPBOARD.lock() {
        *guard = Some(text);
    }
}

/// 取出应用最近一次写入剪贴板的文本，交由浏览器宿主复制。
#[cfg(all(not(test), target_arch = "wasm32"))]
pub(crate) fn take_wasm_clipboard() -> Option<String> {
    WASM_PENDING_COPY.lock().ok().and_then(|mut g| g.take())
}

/// 一个窗口使用的剪贴板。
#[derive(Default)]
pub(crate) struct Clipboard {
    /// 系统剪贴板，首次使用时才初始化。
    #[cfg(all(not(test), not(target_arch = "wasm32")))]
    system: Option<arboard::Clipboard>,
    /// 测试中代替系统剪贴板的文本。
    #[cfg(test)]
    pub copied: Option<String>,
    /// 测试中代替系统剪贴板的文件列表。
    #[cfg(test)]
    pub copied_files: Vec<PathBuf>,
    /// 测试中代替系统剪贴板的 HTML。
    #[cfg(test)]
    pub copied_html: Option<String>,
    #[cfg(test)]
    pub copied_editor_data: Option<String>,
    /// 测试中代替系统剪贴板的图片（PNG）。
    #[cfg(test)]
    pub copied_image: Option<Vec<u8>>,
    /// 测试中让写入失败，原有内容不变，如同无法访问系统剪贴板。
    #[cfg(test)]
    pub unavailable: bool,
    /// 最近一次整行复制的文本；写入的不是整行或写入文件时为 `None`。
    whole_line: Option<String>,
}

impl Clipboard {
    pub(in crate::app) fn set_pixels(&mut self, pixels: plinth_preview::image::Pixels) -> bool {
        let (width, height) = (pixels.width as usize, pixels.height as usize);
        #[cfg(test)]
        {
            let Some(png) = plinth_editor::paste::encode_png(width, height, &pixels.rgba) else {
                return false;
            };
            if self.unavailable {
                return false;
            }
            *self = Self {
                copied_image: Some(png),
                ..Self::default()
            };
            true
        }
        #[cfg(all(not(test), target_os = "macos"))]
        {
            let stored = plinth_editor::paste::encode_png(width, height, &pixels.rgba)
                .is_some_and(|png| crate::macos::set_pasteboard_png(&png));
            if stored {
                self.whole_line = None;
            }
            stored
        }
        #[cfg(all(not(test), not(target_arch = "wasm32"), not(target_os = "macos")))]
        {
            let image = arboard::ImageData {
                width,
                height,
                bytes: pixels.rgba.into(),
            };
            let stored = self
                .system()
                .is_some_and(|system| system.set_image(image).is_ok());
            if stored {
                self.whole_line = None;
            }
            stored
        }
        #[cfg(all(not(test), target_arch = "wasm32"))]
        {
            let _ = (width, height);
            false
        }
    }

    /// 返回剪贴板中的文本；没有文本或无法访问系统剪贴板时返回 `None`。
    pub(in crate::app) fn text(&mut self) -> Option<String> {
        #[cfg(test)]
        {
            self.copied.clone()
        }
        #[cfg(all(not(test), target_arch = "wasm32"))]
        {
            WASM_CLIPBOARD.lock().ok().and_then(|g| g.clone())
        }
        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        {
            self.system()?.get_text().ok()
        }
    }

    /// 返回剪贴板中的 HTML；没有时返回 `None`。
    pub(in crate::app) fn html(&mut self) -> Option<String> {
        #[cfg(test)]
        {
            self.copied_html.clone()
        }
        #[cfg(all(not(test), target_arch = "wasm32"))]
        {
            None
        }
        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        {
            self.system()?.get().html().ok()
        }
    }

    /// 是否携带编辑器写入的 Markdown 源文本标记。
    pub(in crate::app) fn has_markdown_source(&self) -> bool {
        #[cfg(test)]
        let data = self.copied_editor_data.clone();
        #[cfg(all(not(test), target_os = "macos"))]
        let data = crate::macos::pasteboard_editor_data();
        #[cfg(all(not(test), not(target_os = "macos")))]
        let data: Option<String> = None;
        data.and_then(|data| serde_json::from_str::<serde_json::Value>(&data).ok())
            .and_then(|value| value.get("mode")?.as_str().map(str::to_owned))
            .is_some_and(|mode| mode.eq_ignore_ascii_case("markdown"))
    }

    /// 把 `text` 写入剪贴板，替换其中的文件和图片；返回是否写入了。
    ///
    /// `whole_line` 为 `true` 表示 `text` 是整行，见 [`Self::holds_line`]。
    pub(in crate::app) fn set_text(&mut self, text: String, whole_line: bool) -> bool {
        let line = whole_line.then(|| text.clone());
        if !self.write_text(text) {
            return false;
        }
        self.whole_line = line;
        true
    }

    fn write_text(&mut self, text: String) -> bool {
        #[cfg(test)]
        {
            if self.unavailable {
                return false;
            }
            self.copied = Some(text);
            self.copied_html = None;
            self.copied_editor_data = None;
            self.copied_files.clear();
            self.copied_image = None;
            true
        }
        #[cfg(all(not(test), target_arch = "wasm32"))]
        {
            let (Ok(mut guard), Ok(mut pending)) =
                (WASM_CLIPBOARD.lock(), WASM_PENDING_COPY.lock())
            else {
                return false;
            };
            *guard = Some(text.clone());
            *pending = Some(text);
            true
        }
        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        {
            self.system()
                .is_some_and(|system| system.set_text(text).is_ok())
        }
    }

    /// Put HTML and its plain-text fallback on the clipboard in the same write.
    pub(in crate::app) fn set_formatted(&mut self, rich: String, plain: String) -> bool {
        #[cfg(test)]
        {
            if !self.set_text(plain, false) {
                return false;
            }
            self.copied_html = Some(rich);
            true
        }
        #[cfg(all(not(test), target_arch = "wasm32"))]
        {
            let _ = rich;
            self.set_text(plain, false)
        }
        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        {
            let written = self
                .system()
                .is_some_and(|system| system.set_html(rich, Some(plain)).is_ok());
            if written {
                self.whole_line = None;
            }
            written
        }
    }

    /// 最近一次写入的是否是整行，并且内容与 `text` 相同。
    ///
    /// 剪贴板的内容被其他程序替换后，`text`（当前读到的内容）与记录的文本不同，返回 `false`。
    pub(in crate::app) fn holds_line(&self, text: &str) -> bool {
        self.whole_line.as_deref() == Some(text)
    }

    /// 返回剪贴板中的文件（从系统文件管理器或文件树中复制的）；没有时为空。
    pub(in crate::app) fn files(&mut self) -> Vec<PathBuf> {
        #[cfg(test)]
        {
            sanitize_clipboard_files(self.copied_files.clone())
        }
        #[cfg(all(not(test), target_arch = "wasm32"))]
        {
            Vec::new()
        }
        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        {
            let raw = self
                .system()
                .and_then(|system| system.get().file_list().ok())
                .unwrap_or_default();
            sanitize_clipboard_files(raw)
        }
    }

    /// 把本机的文件或目录 `paths` 写入剪贴板，替换其中的文本和图片；返回是否写入了。
    ///
    /// 系统剪贴板的文件列表只能放本机上存在的文件：arboard 写入前逐项打开或规范化，打不开的项
    /// 被丢掉，全都打不开时什么也不写（macOS 上会先清空剪贴板）。
    pub(in crate::app) fn set_files(&mut self, paths: &[PathBuf]) -> bool {
        if !self.write_files(paths) {
            return false;
        }
        self.whole_line = None;
        true
    }

    fn write_files(&mut self, paths: &[PathBuf]) -> bool {
        #[cfg(test)]
        {
            if self.unavailable {
                return false;
            }
            self.copied = None;
            self.copied_image = None;
            self.copied_html = None;
            self.copied_editor_data = None;
            self.copied_files = paths.to_vec();
            true
        }
        #[cfg(all(not(test), target_arch = "wasm32"))]
        {
            let _ = paths;
            false
        }
        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        {
            self.system()
                .is_some_and(|system| system.set().file_list(paths).is_ok())
        }
    }

    /// 返回剪贴板中的图片，编码为 PNG；没有时返回 `None`。
    pub(in crate::app) fn png(&mut self) -> Option<Vec<u8>> {
        self.image()?.into_png()
    }

    /// 返回剪贴板中的图片，还没有编码时不编码（见 [`ClipImage`]）；没有时返回 `None`。
    ///
    /// macOS 上直接取出剪贴板中的 PNG（只有 TIFF 时由系统转换）；其他平台上 arboard 给出 RGBA
    /// 像素。
    pub(in crate::app) fn image(&mut self) -> Option<ClipImage> {
        #[cfg(test)]
        {
            self.copied_image.clone().map(ClipImage::Png)
        }
        #[cfg(all(not(test), target_os = "macos"))]
        {
            crate::macos::pasteboard_png().map(ClipImage::Png)
        }
        #[cfg(all(not(test), target_arch = "wasm32"))]
        {
            None
        }
        #[cfg(all(not(test), not(target_os = "macos"), not(target_arch = "wasm32")))]
        {
            let result = self.system()?.get_image();
            #[cfg(windows)]
            if matches!(result, Err(arboard::Error::ConversionFailure)) {
                return dib::read_screenshot();
            }
            let image = result.ok()?;
            Some(ClipImage::Rgba {
                width: image.width,
                height: image.height,
                bytes: image.bytes.into_owned(),
            })
        }
    }

    /// 剪贴板中是否有图片。
    ///
    /// macOS 上不取出数据；其他平台上需要解码一次。
    pub(in crate::app) fn has_image(&mut self) -> bool {
        #[cfg(test)]
        {
            self.copied_image.is_some()
        }
        #[cfg(all(not(test), target_os = "macos"))]
        {
            crate::macos::pasteboard_has_image()
        }
        #[cfg(all(not(test), target_arch = "wasm32"))]
        {
            false
        }
        #[cfg(all(not(test), not(target_os = "macos"), not(target_arch = "wasm32")))]
        {
            self.image().is_some()
        }
    }

    /// 返回系统剪贴板，首次调用时创建；创建失败时返回 `None`。
    #[cfg(all(not(test), not(target_arch = "wasm32")))]
    fn system(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.system.is_none() {
            self.system = arboard::Clipboard::new().ok();
        }
        self.system.as_mut()
    }
}

#[cfg(any(test, not(target_arch = "wasm32")))]
fn sanitize_clipboard_files(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .filter_map(sanitize_clipboard_file)
        .collect()
}

#[cfg(all(unix, any(test, not(target_arch = "wasm32"))))]
fn sanitize_clipboard_file(path: PathBuf) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;

    let bytes = path.into_os_string().into_vec();
    let trimmed = trim_edge_bytes(&bytes);
    if trimmed.is_empty() {
        return None;
    }
    let decoded = if trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"file://"))
    {
        let decoded = decode_file_uri_bytes(trimmed)?;
        let clean = trim_edge_bytes(&decoded);
        if clean.is_empty() {
            return None;
        }
        clean.to_vec()
    } else {
        trimmed.to_vec()
    };
    Some(PathBuf::from(std::ffi::OsString::from_vec(decoded)))
}

#[cfg(all(not(unix), any(test, not(target_arch = "wasm32"))))]
fn sanitize_clipboard_file(path: PathBuf) -> Option<PathBuf> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim_matches(['\r', '\n', '\0']);
    if trimmed.is_empty() {
        return None;
    }
    if trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("file://"))
    {
        let decoded = decode_file_uri_bytes(trimmed.as_bytes())?;
        let text = String::from_utf8(decoded).ok()?;
        let clean = text.trim_matches(['\r', '\n', '\0']);
        let normalized = clean
            .strip_prefix('/')
            .filter(|s| s.as_bytes().get(1) == Some(&b':'))
            .unwrap_or(clean);
        if normalized.is_empty() {
            return None;
        }
        return Some(PathBuf::from(normalized));
    }
    Some(PathBuf::from(trimmed))
}

#[cfg(all(unix, any(test, not(target_arch = "wasm32"))))]
fn trim_edge_bytes(mut bytes: &[u8]) -> &[u8] {
    while let Some(&first) = bytes.first() {
        if matches!(first, b'\r' | b'\n' | b'\0') {
            bytes = &bytes[1..];
        } else {
            break;
        }
    }
    while let Some(&last) = bytes.last() {
        if matches!(last, b'\r' | b'\n' | b'\0') {
            bytes = &bytes[..bytes.len() - 1];
        } else {
            break;
        }
    }
    bytes
}

#[cfg(any(test, not(target_arch = "wasm32")))]
fn decode_file_uri_bytes(uri: &[u8]) -> Option<Vec<u8>> {
    let rest = uri.get(7..)?;
    let slash = rest.iter().position(|&b| b == b'/')?;
    let path = &rest[slash..];
    let mut out = Vec::with_capacity(path.len());
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'%' {
            let hi = *path.get(i + 1)?;
            let lo = *path.get(i + 2)?;
            let hex = [hi, lo];
            let hex = std::str::from_utf8(&hex).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(path[i]);
            i += 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_thumbnail_bounds_raw_pixels_and_preserves_alpha() {
        let mut bytes = [21, 131, 193, 80].repeat(2049 * 1024);
        bytes[4..8].fill(0);
        let thumb = ClipImage::Rgba {
            width: 2049,
            height: 1024,
            bytes,
        }
        .thumbnail()
        .unwrap();
        assert_eq!((thumb.width, thumb.height), (410, 205));
        assert_eq!(thumb.rgba, [21, 131, 193, 80].repeat(410 * 205));
        assert!(ClipImage::Png(vec![]).thumbnail().is_none());
    }

    #[test]
    fn sanitize_clipboard_files_strips_newlines_and_decodes_uris() {
        let input = vec![
            PathBuf::from("/home/wang/图片/壁纸/thinkpad230.jpg\n"),
            PathBuf::from("/tmp/windows-line.png\r\n"),
            PathBuf::from("file:///home/wang/%E5%9B%BE%E7%89%87/thinkpad230.jpg\r\n"),
            PathBuf::from("\n\r\0"),
            PathBuf::from(""),
        ];
        assert_eq!(
            sanitize_clipboard_files(input),
            vec![
                PathBuf::from("/home/wang/图片/壁纸/thinkpad230.jpg"),
                PathBuf::from("/tmp/windows-line.png"),
                PathBuf::from("/home/wang/图片/thinkpad230.jpg"),
            ]
        );
    }
}

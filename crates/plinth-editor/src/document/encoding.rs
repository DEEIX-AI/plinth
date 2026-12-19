//! 文件编码的识别、解码与编码。
//!
//! 读取时先识别 BOM（UTF-8、UTF-16），再判断是否为合法的 UTF-8；都不是时按内容猜测编码（GBK、
//! Big5、Shift JIS 等）。写回时沿用原来的编码，用户也可以通过「通过编码重新打开」
//! 「通过编码保存」指定编码。
//!
//! 编解码使用 `encoding_rs`，猜测编码使用 `chardetng`。`encoding_rs` 遵循网页规范，不做 UTF-16
//! 编码，因此 UTF-16 的写出由本模块自行实现。

pub(crate) use plinth_search::text::UTF8_BOM;
pub use plinth_search::text::set_region_from_language;
use std::borrow::Cow;

use plinth_i18n::t;

/// 文件的编码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// 不带 BOM 的 UTF-8。
    Utf8,
    /// 带 BOM 的 UTF-8，BOM 为 `EF BB BF`。
    Utf8Bom,
    /// 带 BOM 的 UTF-16 小端。
    ///
    /// 没有 BOM 的 UTF-16 无法识别：内容含大量 NUL，会被判为二进制文件。
    Utf16Le,
    /// 带 BOM 的 UTF-16 大端。
    Utf16Be,
    /// 其他编码（由 `encoding_rs` 提供），如 GBK、Big5、Shift JIS、Windows 1252。
    Legacy(&'static encoding_rs::Encoding),
    /// 无法按任何编码无损解码。
    ///
    /// 非法字节显示为 U+FFFD，文档只读，避免保存时破坏原文件。
    Lossy,
    /// 二进制文件，用户选择了「以文本方式打开」。
    ///
    /// 与 `Lossy` 一样只读。
    Binary,
}

/// 编码菜单中列出的编码及其完整名称，仅包含常用项。
///
/// `encoding_rs` 支持的编码中，部分 DOS 代码页等不常用项不列入。
pub const CHOICES: &[(Encoding, ChoiceName)] = &[
    (Encoding::Utf8, ChoiceName(|| "UTF-8")),
    (Encoding::Utf8Bom, ChoiceName(|| "UTF-8 BOM")),
    (Encoding::Utf16Le, ChoiceName(|| "UTF-16 LE")),
    (Encoding::Utf16Be, ChoiceName(|| "UTF-16 BE")),
    (
        Encoding::Legacy(encoding_rs::GB18030),
        ChoiceName(|| t!("editor-encoding-gb18030")),
    ),
    (
        Encoding::Legacy(encoding_rs::GBK),
        ChoiceName(|| t!("editor-encoding-gbk")),
    ),
    (
        Encoding::Legacy(encoding_rs::BIG5),
        ChoiceName(|| t!("editor-encoding-big5")),
    ),
    (
        Encoding::Legacy(encoding_rs::SHIFT_JIS),
        ChoiceName(|| t!("editor-encoding-shift-jis")),
    ),
    (
        Encoding::Legacy(encoding_rs::EUC_JP),
        ChoiceName(|| t!("editor-encoding-euc-jp")),
    ),
    (
        Encoding::Legacy(encoding_rs::EUC_KR),
        ChoiceName(|| t!("editor-encoding-euc-kr")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_1252),
        ChoiceName(|| t!("editor-encoding-windows-1252")),
    ),
    (
        Encoding::Legacy(encoding_rs::MACINTOSH),
        ChoiceName(|| t!("editor-encoding-mac-roman")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_1250),
        ChoiceName(|| t!("editor-encoding-windows-1250")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_1251),
        ChoiceName(|| t!("editor-encoding-windows-1251")),
    ),
    (
        Encoding::Legacy(encoding_rs::KOI8_R),
        ChoiceName(|| t!("editor-encoding-koi8-r")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_1253),
        ChoiceName(|| t!("editor-encoding-windows-1253")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_1254),
        ChoiceName(|| t!("editor-encoding-windows-1254")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_1255),
        ChoiceName(|| t!("editor-encoding-windows-1255")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_1256),
        ChoiceName(|| t!("editor-encoding-windows-1256")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_1257),
        ChoiceName(|| t!("editor-encoding-windows-1257")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_1258),
        ChoiceName(|| t!("editor-encoding-windows-1258")),
    ),
    (
        Encoding::Legacy(encoding_rs::WINDOWS_874),
        ChoiceName(|| t!("editor-encoding-windows-874")),
    ),
];

/// 编码菜单中一种编码的完整名称，取用时按当前界面语言返回文案。
///
/// 解引用为 `str`，用法与字符串相同。
#[derive(Clone, Copy)]
pub struct ChoiceName(fn() -> &'static str);

impl std::ops::Deref for ChoiceName {
    type Target = str;

    fn deref(&self) -> &str {
        (self.0)()
    }
}

impl Encoding {
    /// 返回状态栏上显示的短名称，如 `UTF-8`、`GBK`。
    pub fn label(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Lossy => t!("editor-encoding-lossy"),
            Encoding::Binary => t!("editor-encoding-binary"),
            Encoding::Legacy(e) => CHOICES
                .iter()
                .find(|(c, _)| *c == self)
                .map_or(e.name(), |(_, long)| short(long)),
        }
    }

    /// 按该编码把 `text` 编码为字节，并带上该编码的 BOM。
    ///
    /// # Errors
    ///
    /// 编码表示不了文本中的某个字符时，返回第一个这样的字符。
    pub fn encode(self, text: &str) -> Result<Vec<u8>, char> {
        encode(text, self)
    }

    pub(crate) fn encode_for_save(self, text: &str) -> std::io::Result<Vec<u8>> {
        self.encode(text).map_err(|c| {
            let (char, encoding) = (c.to_string(), self.label());
            std::io::Error::other(t!(
                "editor-encoding-unencodable",
                char = char,
                encoding = encoding
            ))
        })
    }

    /// 返回写进备份头的名字，[`Encoding::from_key`] 能还原。
    ///
    /// 不能写回的 `Lossy`、`Binary` 返回 `None`。
    pub fn key(self) -> Option<&'static str> {
        match self {
            Encoding::Utf8 => Some("UTF-8"),
            Encoding::Utf8Bom => Some("UTF-8 BOM"),
            Encoding::Utf16Le => Some("UTF-16LE"),
            Encoding::Utf16Be => Some("UTF-16BE"),
            Encoding::Legacy(e) => Some(e.name()),
            Encoding::Lossy | Encoding::Binary => None,
        }
    }

    /// 按 [`Encoding::key`] 写出的名字还原编码；不认识的名字返回 `None`。
    pub fn from_key(key: &str) -> Option<Encoding> {
        match key {
            "UTF-8" => Some(Encoding::Utf8),
            "UTF-8 BOM" => Some(Encoding::Utf8Bom),
            "UTF-16LE" => Some(Encoding::Utf16Le),
            "UTF-16BE" => Some(Encoding::Utf16Be),
            name => encoding_rs::Encoding::for_label_no_replacement(name.as_bytes())
                // 只认 `key` 写出的规范名字；`UTF-8` 等已在上面的分支里认出，不会到这里。
                .filter(|e| e.name() == name)
                .map(Encoding::Legacy),
        }
    }

    /// 是否可以按该编码写回文件。
    pub fn writable(self) -> bool {
        !matches!(self, Encoding::Lossy | Encoding::Binary)
    }
}

/// 返回长名称括号中的部分，例如「简体中文 (GBK)」返回 `GBK`；没有括号时返回原字符串。
fn short(long: &'static str) -> &'static str {
    long.rsplit_once(" (")
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .unwrap_or(long)
}

/// UTF-16 小端的字节顺序标记（BOM）：`FF FE`。
const UTF16LE_BOM: [u8; 2] = [0xFF, 0xFE];
/// UTF-16 大端的字节顺序标记（BOM）：`FE FF`。
const UTF16BE_BOM: [u8; 2] = [0xFE, 0xFF];

/// 文件与搜索共用无 BOM 的检测规则，文档仍用自己的编码类型保存和显示。
pub(crate) fn utf16_unmarked(bytes: &[u8]) -> Option<Encoding> {
    use plinth_search::text;
    match text::utf16_unmarked(bytes)? {
        text::Encoding::Utf16Le => Some(Encoding::Utf16Le),
        text::Encoding::Utf16Be => Some(Encoding::Utf16Be),
        _ => None,
    }
}

/// 整个文件的字节解码得到的文字。
pub(crate) struct Decoded<'a> {
    /// 去掉了开头 BOM 的文字。
    pub text: Cow<'a, str>,
    /// 识别出的编码。
    pub encoding: Encoding,
}

#[cfg(any(test, not(target_arch = "wasm32")))]
impl Decoded<'_> {
    /// 是否无法无损解码（非法字节已替换为 U+FFFD）；这样的文件只读。
    pub fn lossy(&self) -> bool {
        self.encoding == Encoding::Lossy
    }
}

/// 按打开文件时的规则把字节解码为文字。
///
/// 依次判断 BOM（UTF-8、UTF-16）、是否为合法的 UTF-8、是否大体为 UTF-8、按内容猜测的编码。
/// 猜出的编码必须能无损解码整个文件才采用，否则按替换字符解码（[`Encoding::Lossy`]）。
/// 合法的 UTF-8 不复制。
pub(crate) fn decode(bytes: &[u8]) -> Decoded<'_> {
    decode_in(bytes, plinth_search::text::region())
}

/// 与 [`decode`] 相同，但猜测编码时参考 `region`（顶级域名写法，如 `cn`、`tw`）。
fn decode_in<'a>(bytes: &'a [u8], region: Option<&str>) -> Decoded<'a> {
    if let Some(rest) = bytes.strip_prefix(&UTF8_BOM) {
        return match std::str::from_utf8(rest) {
            Ok(text) => Decoded {
                text: Cow::Borrowed(text),
                encoding: Encoding::Utf8Bom,
            },
            Err(_) => lossy(rest),
        };
    }
    for (bom, encoding, codec) in [
        (UTF16LE_BOM, Encoding::Utf16Le, encoding_rs::UTF_16LE),
        (UTF16BE_BOM, Encoding::Utf16Be, encoding_rs::UTF_16BE),
    ] {
        if let Some(rest) = bytes.strip_prefix(&bom) {
            return match codec.decode_without_bom_handling_and_without_replacement(rest) {
                Some(text) => Decoded {
                    text: Cow::Owned(text.into_owned()),
                    encoding,
                },
                // 含不完整或损坏的字节时仍按 UTF-16 解码，损坏处替换为 U+FFFD，文档只读；
                // 按 UTF-8 解码会得到夹杂大量 NUL 的乱码。
                None => {
                    let (text, _) = codec.decode_without_bom_handling(rest);
                    Decoded {
                        text: Cow::Owned(text.into_owned()),
                        encoding: Encoding::Lossy,
                    }
                }
            };
        }
    }
    // 以 ASCII 为主的 UTF-16 夹着 NUL，也是合法的 UTF-8，要在那之前认出来。
    if let Some(encoding) = utf16_unmarked(bytes) {
        let (text, damaged) = decode_as(bytes, encoding);
        return Decoded {
            text: Cow::Owned(text),
            encoding: if damaged { Encoding::Lossy } else { encoding },
        };
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Decoded {
            text: Cow::Borrowed(text),
            encoding: Encoding::Utf8,
        };
    }

    match plinth_search::text::decode_legacy(bytes, region) {
        Some((text, encoding)) => Decoded {
            text: Cow::Owned(text),
            encoding: Encoding::Legacy(encoding),
        },
        None => lossy(bytes),
    }
}

/// 把 `bytes` 按替换字符解码，编码记为 [`Encoding::Lossy`]。
fn lossy(bytes: &[u8]) -> Decoded<'_> {
    Decoded {
        text: String::from_utf8_lossy(bytes),
        encoding: Encoding::Lossy,
    }
}

/// 把不知道编码的字节（例如没在编辑器里打开的文件）解码成文字：规则同打开文件，识别 BOM、
/// UTF-8 和常见的旧编码。
///
/// 返回文字和识别出的编码。
pub fn decode_unknown(bytes: &[u8]) -> (String, Encoding) {
    let decoded = decode(bytes);
    (decoded.text.into_owned(), decoded.encoding)
}

/// 按正文编码读取缩略图或搜索读取的文件前缀，保留最后一个完整字符。
pub fn decode_prefix(mut bytes: &[u8], truncated: bool) -> Cow<'_, str> {
    if truncated {
        let utf16 = if bytes.starts_with(&UTF16LE_BOM) {
            Some(Encoding::Utf16Le)
        } else if bytes.starts_with(&UTF16BE_BOM) {
            Some(Encoding::Utf16Be)
        } else {
            utf16_unmarked(&bytes[..bytes.len() & !1])
        };
        if let Some(endian) = utf16 {
            bytes = &bytes[..bytes.len() & !1];
            if let [.., a, b] = bytes {
                let unit = if endian == Encoding::Utf16Le {
                    u16::from_le_bytes([*a, *b])
                } else {
                    u16::from_be_bytes([*a, *b])
                };
                if (0xd800..=0xdbff).contains(&unit) {
                    bytes = &bytes[..bytes.len() - 2];
                }
            }
        } else if let Err(error) = std::str::from_utf8(bytes)
            && error.error_len().is_none()
        {
            bytes = &bytes[..error.valid_up_to()];
        }
    }
    decode(bytes).text
}

/// 按用户指定的编码（「通过编码重新打开」）解码，并去掉该编码自己的 BOM。
///
/// 返回（文字，是否有无法解码的字节）。无法解码的字节替换为 U+FFFD，此时第二个值为 `true`，
/// 以这种方式打开的文档只读。
pub(crate) fn decode_as(bytes: &[u8], encoding: Encoding) -> (String, bool) {
    let (codec, bom): (&'static encoding_rs::Encoding, &[u8]) = match encoding {
        Encoding::Utf8 | Encoding::Lossy | Encoding::Binary => (encoding_rs::UTF_8, &[]),
        Encoding::Utf8Bom => (encoding_rs::UTF_8, &UTF8_BOM),
        Encoding::Utf16Le => (encoding_rs::UTF_16LE, &UTF16LE_BOM),
        Encoding::Utf16Be => (encoding_rs::UTF_16BE, &UTF16BE_BOM),
        Encoding::Legacy(e) => (e, &[]),
    };
    let bytes = bytes.strip_prefix(bom).unwrap_or(bytes);
    let (text, had_errors) = codec.decode_without_bom_handling(bytes);
    (text.into_owned(), had_errors)
}

/// 按 `encoding` 把 `text` 编码为字节（带上该编码的 BOM）。
///
/// UTF-8 不经过这里（直接把 rope 逐块写出）。
///
/// # Errors
///
/// `encoding` 表示不了文本中的字符时，返回第一个这样的字符。
pub fn encode(text: &str, encoding: Encoding) -> Result<Vec<u8>, char> {
    match encoding {
        Encoding::Utf8 | Encoding::Lossy | Encoding::Binary => Ok(text.as_bytes().to_vec()),
        Encoding::Utf8Bom => {
            let mut out = UTF8_BOM.to_vec();
            out.extend_from_slice(text.as_bytes());
            Ok(out)
        }
        // `encoding_rs` 遵循网页规范，不做 UTF-16 编码，因此这里自行实现。
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let le = encoding == Encoding::Utf16Le;
            let mut out = if le { UTF16LE_BOM } else { UTF16BE_BOM }.to_vec();
            out.reserve(text.len() * 2);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&if le {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                });
            }
            Ok(out)
        }
        Encoding::Legacy(codec) => {
            let (bytes, _, had_errors) = codec.encode(text);
            if !had_errors {
                return Ok(bytes.into_owned());
            }
            // `encoding_rs` 会把无法表示的字符替换为 `&#…;`，因此逐个字符单独编码，找出第一个
            // 无法表示的字符。
            let mut buf = [0u8; 4];
            Err(text
                .chars()
                .find(|c| codec.encode(c.encode_utf8(&mut buf)).2)
                .unwrap_or('\u{fffd}'))
        }
    }
}

#[cfg(test)]
mod tests;

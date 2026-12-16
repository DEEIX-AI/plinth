//! 百分号编码（percent-encoding）与解码辅助函数。

use std::borrow::Cow;

/// 对相对或绝对文件路径中的空格、控制字符及 URL 敏感分隔符做 `%XX` 百分号编码。
///
/// 保留 `/`、Windows 盘符中的 `:`、常规 ASCII 路径字符以及非 ASCII 的 UTF-8 字符（如中文文件名），
/// 避免生成难以阅读的十六进制长串同时确保跨平台 Markdown 解析兼容。
pub fn encode_link_path(path: &str) -> String {
    encode_path(path, true)
}

/// 仅编码会被误读为查询、锚点、字符实体、百分号转义的字符和控制字符。保留可读的空格、括号等。
/// 参数是磁盘路径，不含 URL 的查询或锚点。
pub fn encode_path_delimiters(path: &str) -> String {
    encode_path(path, false)
}

fn encode_path(path: &str, full: bool) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let bytes = path.as_bytes();
    let has_windows_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let mut out = String::with_capacity(path.len());
    for (byte_idx, ch) in path.char_indices() {
        if !ch.is_ascii() {
            out.push(ch);
            continue;
        }
        let b = ch as u8;
        let keep_drive_colon = has_windows_drive && byte_idx == 1 && b == b':';
        let encode = b.is_ascii_control()
            || matches!(b, b'%' | b'#' | b'?' | b'&')
            || full
                && (b == b' '
                    || matches!(
                        b,
                        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'"' | b'`' | b'\\'
                    )
                    || b == b':' && !keep_drive_colon);
        if encode {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        } else {
            out.push(ch);
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 解码字节切片中的 `%XX` 序列；不完整或非法的 `%` 序列按原样保留。
pub fn decode_bytes(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if input[i] == b'%'
            && i + 2 < input.len()
            && let (Some(hi), Some(lo)) = (hex_val(input[i + 1]), hex_val(input[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(input[i]);
        i += 1;
    }
    out
}

/// 解码字符串中的 `%XX` 序列；不含 `%` 或解码后不是合法 UTF-8 时原样借用返回。
pub fn decode(input: &str) -> Cow<'_, str> {
    if !input.as_bytes().contains(&b'%') {
        return Cow::Borrowed(input);
    }
    match String::from_utf8(decode_bytes(input.as_bytes())) {
        Ok(decoded) => Cow::Owned(decoded),
        Err(_) => Cow::Borrowed(input),
    }
}

/// 解码字符串中的 `%XX` 序列；遇到非 UTF-8 字节序列时以替换字符容错输出。
pub fn decode_lossy(input: &str) -> String {
    if !input.as_bytes().contains(&b'%') {
        return input.to_owned();
    }
    String::from_utf8_lossy(&decode_bytes(input.as_bytes())).into_owned()
}

/// 严格解码字符串中的 `%XX` 序列；遇到不完整 `%`、非法十六进制或非 UTF-8 时返回 `None`。
pub fn decode_strict(input: &str) -> Option<String> {
    if !input.as_bytes().contains(&b'%') {
        return Some(input.to_owned());
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = hex_val(*bytes.get(i + 1)?)?;
            let lo = hex_val(*bytes.get(i + 2)?)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::{decode, decode_bytes, decode_lossy, decode_strict};

    #[test]
    fn decodes_valid_utf8_and_preserves_invalid_sequences() {
        assert_eq!(
            decode("hello%20world/%E4%B8%AD%E6%96%87.md"),
            "hello world/中文.md"
        );
        // Incomplete or invalid hex falls through literally in non-strict helpers.
        assert_eq!(decode("100%25%2G%2"), "100%%2G%2");
        assert_eq!(decode_bytes(b"a%20b%ZZ%2"), b"a b%ZZ%2");
        // Invalid UTF-8 bytes keep original in `decode`, replace in `decode_lossy`.
        assert!(matches!(decode("%FF"), Cow::Borrowed("%FF")));
        assert_eq!(decode_lossy("%FF"), "\u{FFFD}");
    }

    #[test]
    fn strict_rejects_bad_percent_and_non_utf8() {
        assert_eq!(decode_strict("a%20b%2F").as_deref(), Some("a b/"));
        assert_eq!(decode_strict("100%"), None);
        assert_eq!(decode_strict("100%2"), None);
        assert_eq!(decode_strict("%GG"), None);
        assert_eq!(decode_strict("%FF"), None);
    }
}

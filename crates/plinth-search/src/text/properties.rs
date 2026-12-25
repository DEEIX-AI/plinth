/// 把 `text`（`.properties` 的内容）中的 `\uXXXX` 转义换成对应的字符，
///  ASCII 字符的转义保留：`\u003D`、`\u005C` 等换成字符会改变含义。
pub(super) fn unescape_unicode_text(text: &str) -> String {
    if !text.contains("\\u") {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && chars.get(i + 1) == Some(&'\\') {
            out.push_str("\\\\");
            i += 2;
        } else if let Some((c, len)) = unicode_escape_at(&chars, i, false) {
            out.push(c);
            i += len;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// 把 `text` 中 ASCII 以外的字符写成 `\uXXXX` 转义，是 [`unescape_unicode_text`] 的逆运算。
///
/// `latin1` 为真时 ISO-8859-1 能表示的字符（U+00FF 以内）原样保留。`lowercase` 为真时十六进制
/// 用小写。落单的反斜杠后面的字符在 `.properties` 中是这个字符本身，转义时去掉这个反斜杠。
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "legacy multi-bool signature; replace when refactoring this module"
)]
pub(super) fn escape_unicode_text(text: &str, lowercase: bool, latin1: bool) -> String {
    let limit = if latin1 { 0xFF } else { 0x7F };
    let mut out = String::with_capacity(text.len());
    // `out` 末尾连续的反斜杠数。
    let mut slashes = 0;
    for c in text.chars() {
        if u32::from(c) <= limit {
            out.push(c);
            slashes = if c == '\\' { slashes + 1 } else { 0 };
            continue;
        }
        if slashes % 2 == 1 {
            out.pop();
        }
        slashes = 0;
        push_escape(&mut out, c, lowercase);
    }
    out
}

/// 把 `c` 写成 `\uXXXX` 转义接到 `out` 后面，补充平面的字符写成一对代理项。
fn push_escape(out: &mut String, c: char, lowercase: bool) {
    let mut units = [0; 2];
    for unit in c.encode_utf16(&mut units).iter() {
        if lowercase {
            out.push_str(&format!("\\u{unit:04x}"));
        } else {
            out.push_str(&format!("\\u{unit:04X}"));
        }
    }
}
/// 读取 `chars[i]` 起的 `\uXXXX` 转义，返回对应的字符和转义占的字符数；不是可以显示的转义，或
/// `ascii` 为假而字符是 ASCII 时返回 `None`。
fn unicode_escape_at(chars: &[char], i: usize, ascii: bool) -> Option<(char, usize)> {
    let unit = |at: usize| -> Option<u32> {
        if chars.get(at) != Some(&'\\') || chars.get(at + 1) != Some(&'u') {
            return None;
        }
        let digits = chars.get(at + 2..at + 6)?;
        digits
            .iter()
            .try_fold(0, |value, c| Some(value * 16 + c.to_digit(16)?))
    };
    let first = unit(i)?;
    let (scalar, len) = if (0xD800..=0xDBFF).contains(&first) {
        let low = unit(i + 6).filter(|low| (0xDC00..=0xDFFF).contains(low))?;
        (0x1_0000 + ((first - 0xD800) << 10) + (low - 0xDC00), 12)
    } else {
        (first, 6)
    };
    let c = char::from_u32(scalar)?;
    (!invisible(c) && (ascii || !c.is_ascii())).then_some((c, len))
}

/// 是否为显示出来看不见、或会断行的字符：控制字符、行和段落分隔符、零宽字符、方向控制符、BOM。
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{061C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
        )
}

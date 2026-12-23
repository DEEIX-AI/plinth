//! Read explicit TeX sources without interpreting their contents as HTML.

use super::{Token, Tokens, Writer, attr, is_skipped};

pub(super) fn script_display(attrs: &str) -> Option<bool> {
    let ty = attr(attrs, "type")?;
    let mut parts = ty.split(';').map(str::trim);
    if !parts.next()?.eq_ignore_ascii_case("math/tex") {
        return None;
    }
    Some(parts.any(|part| {
        part.split_once('=').is_some_and(|(key, value)| {
            key.trim().eq_ignore_ascii_case("mode") && value.trim().eq_ignore_ascii_case("display")
        })
    }))
}

fn katex_display(attrs: &str) -> Option<bool> {
    let class = attr(attrs, "class")?;
    class.split_ascii_whitespace().find_map(|part| match part {
        "katex" => Some(false),
        "katex-display" => Some(true),
        _ => None,
    })
}

/// Commit the lookahead only for a complete formula. On missing TeX or a
/// truncated fragment the normal converter still sees all the visible text.
pub(super) fn read(tokens: &mut Tokens<'_>, root: &str, attrs: &str) -> Option<(String, bool)> {
    let mut display = match root {
        "math" => attr(attrs, "display").is_some_and(|v| v.eq_ignore_ascii_case("block")),
        "span" if attrs.contains("katex") => katex_display(attrs)?,
        _ => return None,
    };
    let mut input = Tokens(tokens.0);
    let mut depth = 1usize;
    let mut in_math = root == "math";
    let mut tex = None;
    while let Some(token) = input.next() {
        match token {
            Token::Open(name, attrs) if name == "math" => {
                if in_math || tex.is_some() {
                    return None;
                }
                in_math = true;
                display |= attr(attrs, "display").is_some_and(|v| v.eq_ignore_ascii_case("block"));
            }
            Token::Open(name, attrs) if name == "annotation" && in_math && tex.is_none() => {
                let encoding = attr(attrs, "encoding").unwrap_or_default();
                if encoding.eq_ignore_ascii_case("application/x-tex")
                    || encoding.eq_ignore_ascii_case("application/x-latex")
                {
                    let mut source = String::new();
                    loop {
                        match input.next()? {
                            Token::Text(s) => source.push_str(s),
                            Token::Close(tag) if tag == "annotation" => break,
                            _ => return None,
                        }
                    }
                    if !source.trim().is_empty() {
                        tex = Some(crate::html::decode_entities(&source));
                    }
                }
            }
            Token::Open(name, attrs) if name == root => {
                // Only a display wrapper may contain another KaTeX root.
                if attrs.contains("katex")
                    && katex_display(attrs).is_some()
                    && (!display || depth > 1)
                {
                    return None;
                }
                depth += 1;
            }
            Token::Close(name) if name == root => {
                depth -= 1;
                if depth == 0 {
                    let tex = tex?;
                    tokens.0 = input.0;
                    return Some((tex, display));
                }
            }
            Token::Close(name) if name == "math" => in_math = false,
            Token::Open(name, _) if is_skipped(&name) => return None,
            _ => {}
        }
    }
    None
}

// Never let pasted source end the generated math span early and inject
// Markdown outside it. Escaped dollars in TeX are literal.
fn can_delimit(tex: &str) -> bool {
    let mut escaped = false;
    for byte in tex.bytes() {
        if byte == b'$' && !escaped {
            return false;
        }
        escaped = byte == b'\\' && !escaped;
    }
    !escaped && !tex.contains("![")
}

impl Writer {
    pub(super) fn math(&mut self, source: &str, display: bool) {
        let tex = source.trim();
        if self.skip > 0 || tex.is_empty() {
            return;
        }
        if !can_delimit(tex)
            || self.pre.is_some()
            || self.spans.iter().any(|(s, _)| *s == super::Span::Code)
        {
            self.text(tex);
            return;
        }
        if display && self.table.is_none() {
            self.flush();
            self.emit(&format!("$$\n{tex}\n$$"));
        } else {
            self.inline.push('$');
            self.inline.extend(
                tex.chars()
                    .map(|c| if matches!(c, '\n' | '\r') { ' ' } else { c }),
            );
            self.inline.push('$');
        }
        self.rich = true;
    }
}

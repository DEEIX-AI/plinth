//! Keep the source of a .base file intact when a resize is auto-saved.
//! Locate a small edit in block YAML, then check it against the intended YAML value.

use super::{BaseError, BaseSpec, Mapping, PropRef, Value};

pub(super) fn patch(
    source: &str,
    expected: &Value,
    view_index: usize,
    key: &str,
    width: u32,
) -> Result<String, BaseError> {
    let output = edit(source, view_index, key, width, expected)
        .filter(|out| serde_yaml::from_str::<Value>(out).is_ok_and(|parsed| &parsed == expected))
        .ok_or_else(|| BaseError::new("Cannot safely edit this column width"))?;
    BaseSpec::parse(&output)?;
    Ok(output)
}

#[derive(Clone, Copy)]
struct Line<'a> {
    indent: usize,
    text: &'a str,
    end: usize,
}

impl Line<'_> {
    fn item(self) -> bool {
        self.text == "-" || self.text.starts_with("- ")
    }
}

fn content_lines(source: &str) -> impl Iterator<Item = Line<'_>> {
    let mut offset = 0;
    source.split_inclusive('\n').filter_map(move |raw| {
        let line = raw.trim_end_matches(['\r', '\n']);
        let end = offset + line.len();
        offset += raw.len();
        let text = line.trim_start_matches(' ');
        (!text.is_empty() && !text.starts_with('#')).then_some(Line {
            indent: line.len() - text.len(),
            text,
            end,
        })
    })
}

fn edit(
    source: &str,
    view_index: usize,
    key: &str,
    width: u32,
    expected: &Value,
) -> Option<String> {
    let mut lines = content_lines(source).peekable();
    let Some(header) = lines.find(|line| line.text.starts_with("views:")) else {
        // An empty Base or one containing just filters has an implicit table view.
        // Materialize only that section. A duplicate or nested key fails revalidation.
        let eol = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let separator = if source.is_empty() || source.ends_with('\n') {
            ""
        } else {
            eol
        };
        let views = serde_yaml::to_string(&expected["views"])
            .ok()?
            .replace('\n', eol);
        return Some(format!("{source}{separator}views:{eol}{views}"));
    };
    let dash = lines.peek()?.indent;
    let mut views = lines.take_while(|l| l.indent > dash || (l.indent == dash && l.item()));
    let mut first = views
        .by_ref()
        .filter(|l| l.indent == dash)
        .nth(view_index)?;
    let mut fields = views.take_while(|l| l.indent > dash);
    let rest = first.text.strip_prefix('-')?.trim_start();
    if rest.is_empty() || rest.starts_with('#') {
        first = fields.next()?;
    } else {
        first.indent += first.text.len() - rest.len();
        first.text = rest;
    }
    if first.indent <= header.indent || first.text.starts_with('{') {
        return None;
    }
    let eol = if source[header.end..].starts_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut last = first;
    let mut sizes = false;
    let mut child_indent = None;
    for line in std::iter::once(first).chain(fields) {
        if line.indent == first.indent {
            if sizes {
                break;
            }
            if let Some(rest) = line.text.strip_prefix("columnSize:") {
                let rest = rest.trim_start();
                if !rest.is_empty() && !rest.starts_with('#') {
                    return None;
                }
                sizes = true;
            }
        } else if sizes {
            let indent = *child_indent.get_or_insert(line.indent);
            if indent != line.indent {
                return None;
            }
            if let Some(start) = width_start(line, key) {
                let count = source[start..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count();
                if count == 0 {
                    return None;
                }
                let mut out = source.to_owned();
                out.replace_range(start..start + count, &width.to_string());
                return Some(out);
            }
        }
        last = line;
    }
    let mut added = String::new();
    if !sizes {
        added.push_str(&format!("{eol}{}columnSize:", " ".repeat(first.indent)));
    }
    let indent = " ".repeat(child_indent.unwrap_or(first.indent + 2));
    let name = serde_yaml::to_string(key).ok()?;
    if name.trim_end().contains('\n') {
        return None;
    }
    added.push_str(&format!("{eol}{indent}{}: {width}", name.trim_end()));
    let mut out = source.to_owned();
    out.insert_str(last.end, &added);
    Some(out)
}

fn width_start(line: Line<'_>, key: &str) -> Option<usize> {
    let map: Mapping = serde_yaml::from_str(line.text).ok()?;
    let (name, _) = map.iter().next()?;
    if PropRef::parse(name.as_str()?).canonical_key() != key {
        return None;
    }
    let (_, value) = line.text.split_once(": ")?;
    Some(line.end - value.trim_start().len())
}

//! YAML front matter for note properties. The YAML decoder validates data; edits
//! patch only the selected field rather than serializing the entire header.

use std::ops::Range;

use serde_yaml::{Mapping, Value};

use super::{Block, Inline, Style};

/// Maximum front matter size accepted by the property editor, in bytes.
pub const LIMIT: usize = 64 * 1024;
/// Internal link prefix for a property row or the add button.
pub const PROPERTY: &str = "\u{1}property:";
/// Marker distinguishing the generated property panel from user-authored details blocks.
pub const PANEL: &str = "\u{1}property-panel";
/// Open the add-property menu.
pub const ADD: &str = "\u{1}property:add";
/// Toggle the property panel.
pub const COLLAPSE: &str = "\u{1}property:collapse";
/// Switch to structured fields.
pub const FIELDS: &str = "\u{1}property:fields";
/// Switch to the source editor.
pub const SOURCE: &str = "\u{1}property:source";
/// Focus the source editor.
pub const RAW: &str = "\u{1}property:raw";
/// Discard unsaved YAML source edits and return to structured fields view.
pub const CANCEL: &str = "\u{1}property:cancel";
/// Internal marker prefix carrying encoded [`YamlNode`] data for non-scalar or structured fields.
pub const YAML_NODE: &str = "\u{1}yaml:";
/// Stable type token passed for mapping fields in [`panel`].
pub const KIND_MAP: &str = "map";
/// Stable type token passed for non-scalar sequence fields in [`panel`].
pub const KIND_SEQ: &str = "seq";
/// Edit a scalar value at an encoded nested [`path::PathStep`] chain.
pub const NESTED_VAL: &str = "\u{1}property:nval:";
/// Rename a mapping key at an encoded nested [`path::PathStep`] chain.
pub const NESTED_KEY: &str = "\u{1}property:nkey:";
/// Toggle a boolean checkbox at an encoded nested [`path::PathStep`] chain.
pub const NESTED_BOOL: &str = "\u{1}property:nbool:";
/// Open the type/layout/move menu for a nested [`path::PathStep`] entry.
pub const NESTED_TYPE: &str = "\u{1}property:ntype:";
/// Add a key inside an encoded [`path::PathStep`] mapping.
pub const NESTED_ADD_KEY: &str = "\u{1}property:naddk:";
/// Append an item inside an encoded [`path::PathStep`] sequence.
pub const NESTED_ADD_ITEM: &str = "\u{1}property:naddi:";
/// Delete a key or sequence item at an encoded nested [`path::PathStep`] chain.
pub const NESTED_DEL: &str = "\u{1}property:ndel:";

pub mod control;
mod panel;
pub mod path;

pub use panel::{DateFormatter, PanelLabels, panel, panel_with_labels};

/// Presentation and validation of a note property, independent of its YAML value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Single-line free text.
    Text,
    /// YAML number.
    Number,
    /// YAML boolean.
    Checkbox,
    /// Calendar date without a time or timezone.
    Date,
    /// An HTTP or HTTPS address.
    Url,
    /// A Markdown `[[WikiLink]]` note reference.
    Link,
    /// Ordered array of strings.
    List,
    /// One string from a set of labels.
    Select,
    /// Several strings from a set of labels.
    MultiSelect,
}

impl Kind {
    /// Built-in types, in menu order.
    pub const ALL: [Self; 9] = [
        Self::Text,
        Self::Number,
        Self::Checkbox,
        Self::Date,
        Self::Url,
        Self::Link,
        Self::List,
        Self::Select,
        Self::MultiSelect,
    ];

    /// Stable identifier in notebook settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Checkbox => "checkbox",
            Self::Date => "date",
            Self::Url => "url",
            Self::Link => "link",
            Self::List => "list",
            Self::Select => "select",
            Self::MultiSelect => "multiselect",
        }
    }

    /// Read a native or known Obsidian type identifier.
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "tags" | "aliases" | "multitext" => Some(Self::List),
            "link" => Some(Self::Link),
            _ => Self::ALL.into_iter().find(|kind| kind.id() == id),
        }
    }

    /// Default English label for the property type.
    pub fn default_label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Checkbox => "Checkbox",
            Self::Date => "Date",
            Self::Url => "URL",
            Self::Link => "Link",
            Self::List => "Text list",
            Self::Select => "Select",
            Self::MultiSelect => "Multi-select",
        }
    }

    /// A short example suitable for the editing field's placeholder.
    pub fn sample(self) -> &'static str {
        match self {
            Self::Checkbox => "true / false",
            Self::Date => "YYYY-MM-DD",
            Self::Number => "42",
            Self::Url => "https://example.com",
            Self::Link => "[[Note]]",
            Self::List | Self::MultiSelect => "[\"A\", \"B\"]",
            _ => "",
        }
    }

    /// Whether this type keeps a separate list of options.
    pub fn is_choice(self) -> bool {
        matches!(self, Self::Select | Self::MultiSelect)
    }
}

/// Structured YAML value tree for rendering nested mappings and sequences.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum YamlNode {
    /// Empty or `null` scalar.
    Null,
    /// Boolean scalar.
    Bool(bool),
    /// Numeric scalar in canonical text form.
    Number(String),
    /// Text scalar.
    Text(String),
    /// Ordered sequence of YAML nodes, along with flow (`[…]`) vs block (`- …`) presentation flag.
    Seq {
        /// Elements of the sequence in document order.
        items: Vec<YamlNode>,
        /// Whether rendered inline (`true`) or indented block tree (`false`).
        flow: bool,
    },
    /// Ordered mapping of keys to YAML nodes, along with flow (`{…}`) vs block presentation flag.
    Map {
        /// Key/value pairs in document order.
        entries: Vec<(String, YamlNode)>,
        /// Whether rendered inline (`true`) or indented block tree (`false`).
        flow: bool,
    },
}

impl YamlNode {
    /// Construct a sequence node with explicit `flow` layout.
    pub fn seq(items: Vec<YamlNode>, flow: bool) -> Self {
        Self::Seq { items, flow }
    }

    /// Construct a mapping node with explicit `flow` layout.
    pub fn map(entries: Vec<(String, YamlNode)>, flow: bool) -> Self {
        Self::Map { entries, flow }
    }

    /// Return `true` when this node is a scalar value (not a mapping or sequence).
    pub fn is_scalar(&self) -> bool {
        !matches!(self, Self::Seq { .. } | Self::Map { .. })
    }

    /// Return whether a collection uses inline flow capsule presentation.
    pub fn is_flow(&self) -> bool {
        matches!(
            self,
            Self::Seq { flow: true, .. } | Self::Map { flow: true, .. }
        )
    }

    /// Convert a parsed `serde_yaml::Value` recursively into [`YamlNode`] using heuristics for flow layout.
    pub fn from_yaml(value: &Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(b) => Self::Bool(*b),
            Value::Number(n) => Self::Number(n.to_string()),
            Value::String(s) => Self::Text(s.clone()),
            Value::Sequence(items) => {
                let children: Vec<Self> = items.iter().map(Self::from_yaml).collect();
                let flow = children.iter().all(Self::is_scalar);
                Self::Seq {
                    items: children,
                    flow,
                }
            }
            Value::Mapping(map) => {
                let entries: Vec<(String, Self)> = map
                    .iter()
                    .map(|(k, v)| {
                        let key = k.as_str().map(str::to_owned).unwrap_or_else(|| {
                            serde_yaml::to_string(k)
                                .unwrap_or_default()
                                .trim()
                                .to_owned()
                        });
                        (key, Self::from_yaml(v))
                    })
                    .collect();
                let flow = entries.len() <= 4
                    && entries.iter().all(|(_, v)| {
                        v.is_scalar()
                            || matches!(v, Self::Seq { items, .. } if items.len() <= 4 && items.iter().all(Self::is_scalar))
                    });
                Self::Map { entries, flow }
            }
            Value::Tagged(tagged) => Self::from_yaml(&tagged.value),
        }
    }

    /// Convert `value` recursively while forcing every collection node to `flow`.
    pub fn from_yaml_flow(value: &Value, flow: bool) -> Self {
        match value {
            Value::Sequence(items) => Self::Seq {
                items: items
                    .iter()
                    .map(|i| Self::from_yaml_flow(i, flow))
                    .collect(),
                flow,
            },
            Value::Mapping(map) => Self::Map {
                entries: map
                    .iter()
                    .map(|(k, v)| {
                        let key = k.as_str().map(str::to_owned).unwrap_or_default();
                        (key, Self::from_yaml_flow(v, flow))
                    })
                    .collect(),
                flow,
            },
            _ => Self::from_yaml(value),
        }
    }

    /// Build a root mapping tree detecting each nested collection's flow vs block style from `raw`.
    pub fn from_mapping_with_raw(map: &Mapping, raw: &str) -> Self {
        let mut entries = Vec::with_capacity(map.len());
        for (k, v) in map {
            let key = k.as_str().unwrap_or_default().to_owned();
            let step = path::PathStep::Key(key.clone());
            let mut node = Self::from_yaml(v);
            Self::apply_source_flow(raw, map, std::slice::from_ref(&step), &mut node);
            entries.push((key, node));
        }
        Self::Map {
            entries,
            flow: false,
        }
    }

    fn apply_source_flow(
        raw: &str,
        root: &Mapping,
        path_buf: &[path::PathStep],
        node: &mut YamlNode,
    ) {
        if let Some(detected) = path::collection_is_flow(raw, root, path_buf) {
            match node {
                YamlNode::Seq { flow, .. } | YamlNode::Map { flow, .. } => *flow = detected,
                _ => {}
            }
        }
        match node {
            YamlNode::Seq { items, .. } => {
                for (i, item) in items.iter_mut().enumerate() {
                    let mut next = path_buf.to_vec();
                    next.push(path::PathStep::Index(i));
                    Self::apply_source_flow(raw, root, &next, item);
                }
            }
            YamlNode::Map { entries, .. } => {
                for (k, val) in entries.iter_mut() {
                    let mut next = path_buf.to_vec();
                    next.push(path::PathStep::Key(k.clone()));
                    Self::apply_source_flow(raw, root, &next, val);
                }
            }
            _ => {}
        }
    }

    /// Encode this YAML value tree into a compact lossless wire string.
    pub fn encode(&self) -> String {
        let mut out = String::new();
        self.write_encoded(&mut out);
        out
    }

    fn write_encoded(&self, out: &mut String) {
        use std::fmt::Write;
        match self {
            Self::Null => out.push('n'),
            Self::Bool(true) => out.push('t'),
            Self::Bool(false) => out.push('f'),
            Self::Number(num) => {
                let _ = write!(out, "d{}:{}", num.len(), num);
            }
            Self::Text(text) => {
                let _ = write!(out, "s{}:{}", text.len(), text);
            }
            Self::Seq { items, flow } => {
                let tag = if *flow { 'A' } else { 'a' };
                let _ = write!(out, "{tag}{}:", items.len());
                for item in items {
                    item.write_encoded(out);
                }
            }
            Self::Map { entries, flow } => {
                let tag = if *flow { 'M' } else { 'm' };
                let _ = write!(out, "{tag}{}:", entries.len());
                for (k, v) in entries {
                    let _ = write!(out, "{}:{}", k.len(), k);
                    v.write_encoded(out);
                }
            }
        }
    }

    /// Decode a wire string produced by [`YamlNode::encode`].
    pub fn decode(raw: &str) -> Option<Self> {
        let (node, rest) = Self::read_encoded(raw)?;
        rest.is_empty().then_some(node)
    }

    fn read_len_prefix(input: &str) -> Option<(usize, &str)> {
        let (digits, tail) = input.split_once(':')?;
        let count = digits.parse::<usize>().ok()?;
        Some((count, tail))
    }

    fn read_str(input: &str) -> Option<(String, &str)> {
        let (len, tail) = Self::read_len_prefix(input)?;
        if tail.len() < len || !tail.is_char_boundary(len) {
            return None;
        }
        let (head, rest) = tail.split_at(len);
        Some((head.to_owned(), rest))
    }

    fn read_encoded(input: &str) -> Option<(Self, &str)> {
        let mut chars = input.chars();
        let tag = chars.next()?;
        let rest = chars.as_str();
        match tag {
            'n' => Some((Self::Null, rest)),
            't' => Some((Self::Bool(true), rest)),
            'f' => Some((Self::Bool(false), rest)),
            'd' => {
                let (num, tail) = Self::read_str(rest)?;
                Some((Self::Number(num), tail))
            }
            's' => {
                let (text, tail) = Self::read_str(rest)?;
                Some((Self::Text(text), tail))
            }
            'a' | 'A' => {
                let flow = tag == 'A';
                let (count, mut tail) = Self::read_len_prefix(rest)?;
                let mut items = Vec::with_capacity(count.min(256));
                for _ in 0..count {
                    let (item, next) = Self::read_encoded(tail)?;
                    items.push(item);
                    tail = next;
                }
                Some((Self::Seq { items, flow }, tail))
            }
            'm' | 'M' => {
                let flow = tag == 'M';
                let (count, mut tail) = Self::read_len_prefix(rest)?;
                let mut entries = Vec::with_capacity(count.min(256));
                for _ in 0..count {
                    let (key, next) = Self::read_str(tail)?;
                    let (val, after) = Self::read_encoded(next)?;
                    entries.push((key, val));
                    tail = after;
                }
                Some((Self::Map { entries, flow }, tail))
            }
            _ => None,
        }
    }
}

/// One field as read from a local Markdown note.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Field {
    /// Original YAML key.
    pub name: String,
    /// Human-readable value shown in the panel.
    pub display: String,
    /// Value as accepted by the editor for the inferred type.
    pub input: String,
    /// Suggested type if no notebook definition exists.
    pub kind: Kind,
    /// Whether the value's shape can be edited by the panel.
    pub editable: bool,
    /// Structured YAML value tree used to render nested maps and sequences.
    pub value: YamlNode,
}

/// Result of reading front matter without altering the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Header {
    /// No recognized metadata delimiters.
    Absent,
    /// Malformed, oversized, or not a mapping with string keys.
    Unsupported,
    /// A validated mapping in source order.
    Valid {
        /// Byte position immediately following the closing delimiter.
        end: usize,
        /// The fields in the order they appear in the note.
        fields: Vec<Field>,
    },
}

/// Parse the metadata at the beginning of a note.
pub fn header(source: &str) -> Header {
    let (body, end) = match bounds(source) {
        Ok(None) => return Header::Absent,
        Err(()) => return Header::Unsupported,
        Ok(Some(bounds)) => bounds,
    };
    let raw = &source[body];
    let Some(map) = mapping(raw) else {
        return Header::Unsupported;
    };
    let root_tree = YamlNode::from_mapping_with_raw(&map, raw);
    let tree_entries = match root_tree {
        YamlNode::Map { entries, .. } => entries,
        _ => Vec::new(),
    };
    let fields = map
        .iter()
        .enumerate()
        .map(|(idx, (key, value))| {
            let name = key.as_str().unwrap_or_default().to_owned();
            let kind = infer(value);
            let editable = supported(value);
            let node_val = tree_entries
                .get(idx)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| YamlNode::from_yaml(value));
            let input = match value {
                Value::Sequence(items) => list_literal(items),
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                _ if supported(value) => scalar(value),
                _ => String::new(),
            };
            let display = match value {
                Value::Bool(true) => "☑".into(),
                Value::Bool(false) => "☐".into(),
                Value::Sequence(items) if supported(value) => {
                    items.iter().map(scalar).collect::<Vec<_>>().join(" · ")
                }
                _ if !supported(value) => String::new(),
                _ => input.clone(),
            };
            Field {
                name,
                display,
                input,
                kind,
                editable,
                value: node_val,
            }
        })
        .collect();
    Header::Valid { end, fields }
}

fn bounds(source: &str) -> Result<Option<(Range<usize>, usize)>, ()> {
    let Some(first) = source.split_inclusive('\n').next() else {
        return Ok(None);
    };
    if first
        .trim_start_matches('\u{feff}')
        .trim_end_matches(['\r', '\n'])
        != "---"
    {
        return Ok(None);
    }
    let mut at = first.len();
    for line in source[at..].split_inclusive('\n') {
        if at + line.len() > LIMIT {
            return Err(());
        }
        if matches!(line.trim_end_matches(['\r', '\n']), "---" | "...") {
            return Ok(Some((first.len()..at, at + line.len())));
        }
        at += line.len();
    }
    // A lone rule (`---`) without a closing header delimiter is Markdown, not a property block.
    Ok(None)
}

fn mapping(raw: &str) -> Option<Mapping> {
    mapping_from_value(serde_yaml::from_str(raw).ok()?, raw)
}

fn mapping_from_value(value: Value, raw: &str) -> Option<Mapping> {
    match value {
        Value::Null
            if raw
                .lines()
                .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#')) =>
        {
            Some(Mapping::new())
        }
        Value::Mapping(map) if map.keys().all(|k| k.as_str().is_some()) => Some(map),
        _ => None,
    }
}

/// 文档和导出都接受显式空映射 `{}`。两条相邻分隔线、开头分隔线后紧跟空行
/// 仍按 Markdown 排版。属性编辑命令可通过 `header` 读取、填充空模板。
pub fn document_header(source: &str) -> Option<(usize, Vec<Field>)> {
    let first = source[source_range(source)?].lines().next()?;
    if first.trim_matches([' ', '\t']).is_empty() {
        return None;
    }
    match header(source) {
        Header::Valid { end, fields } => Some((end, fields)),
        _ => None,
    }
}

/// The contents of a bounded front matter block, excluding its delimiters.
pub fn source_range(source: &str) -> Option<Range<usize>> {
    bounds(source).ok().flatten().map(|(range, _)| range)
}

/// Bounded, single-line names for quick search. Non-string YAML is never
/// converted into a searchable name. One line per alias in the cached value.
pub fn search_aliases(source: &str) -> String {
    let Some(map) = source_range(source).and_then(|r| mapping(&source[r])) else {
        return String::new();
    };
    let values = match map.get("aliases") {
        Some(s @ Value::String(_)) => std::slice::from_ref(s),
        Some(Value::Sequence(items)) => items.as_slice(),
        _ => return String::new(),
    };
    let mut names = Vec::new();
    let mut bytes = 0;
    for name in values.iter().filter_map(Value::as_str).map(str::trim) {
        if name.is_empty()
            || name.len() > 512
            || name.chars().any(char::is_control)
            || names.contains(&name)
        {
            continue;
        }
        bytes += name.len() + 1;
        if bytes > 2048 || names.len() == 16 {
            break;
        }
        names.push(name);
    }
    names.join("\n")
}

/// Replace the header contents, adding the line break before the closing delimiter.
pub fn source_patch(source: &str, raw: &str) -> Option<(Range<usize>, String)> {
    let range = source_range(source)?;
    let mut replacement = raw.to_owned();
    if !replacement.is_empty() {
        replacement.push('\n');
    }
    let candidate = format!("---\n{replacement}---\n");
    if source_range(&candidate)?.len() != replacement.len() || mapping(&replacement).is_none() {
        return None;
    }
    Some((range, replacement))
}

/// Validate a targeted rename or removal without rewriting other fields.
pub fn key_patch(
    source: &str,
    name: &str,
    renamed: Option<&str>,
) -> Option<(Range<usize>, String)> {
    let body = source_range(source)?;
    let raw = &source[body.clone()];
    let mut expected = mapping(raw)?;
    let old = expected.remove(name)?;
    let value = field_span(raw, name, &old)?;
    let (span, replacement) = match renamed {
        Some(new) => {
            let new = new.trim();
            if new == name {
                return Some((body.start..body.start, String::new()));
            }
            if new.is_empty() || new.contains(char::is_control) || expected.contains_key(new) {
                return None;
            }
            expected.insert(Value::String(new.to_owned()), old);
            (value.key, quoted(new))
        }
        None => {
            let end = raw[value.value.end..]
                .find('\n')
                .map_or(raw.len(), |n| value.value.end + n + 1);
            (value.key.start..end, String::new())
        }
    };
    let mut candidate = raw.to_owned();
    candidate.replace_range(span.clone(), &replacement);
    (mapping(&candidate)? == expected)
        .then_some((body.start + span.start..body.start + span.end, replacement))
}

fn supported(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
        Value::String(s) => !s.contains(['\r', '\n']),
        Value::Sequence(items) => items
            .iter()
            .all(|item| item.as_str().is_some_and(|s| !s.contains(['\r', '\n']))),
        _ => false,
    }
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn quoted(text: &str) -> String {
    // YAML's double quoted style from the parser's own serializer is unambiguous
    // for Unicode, apostrophes, colons and strings that resemble booleans.
    let mut escaped = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            c if c.is_control() => {
                use std::fmt::Write;
                let _ = write!(escaped, "\\u{:04x}", u32::from(c));
            }
            _ => escaped.push(c),
        }
    }
    escaped.push('"');
    escaped
}

fn list_literal(items: &[Value]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|item| quoted(&scalar(item)))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn contains_template_var(text: &str) -> bool {
    text.find("{{")
        .is_some_and(|start| text[start + 2..].contains("}}"))
}

fn infer(value: &Value) -> Kind {
    match value {
        Value::Bool(_) => Kind::Checkbox,
        Value::Number(_) => Kind::Number,
        Value::Sequence(_) => Kind::List,
        Value::String(s) if contains_template_var(s) => Kind::Text,
        Value::String(s) if date(s) || datetime_parts(s).is_some() => Kind::Date,
        Value::String(s) if wikilink_target(s).is_some() => Kind::Link,
        Value::String(s) if url(s) => Kind::Url,
        _ => Kind::Text,
    }
}

/// Extract inner target text from a `[[Note]]` / `[[Note|Alias]]` property value.
pub fn wikilink_target(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    let inner = trimmed.strip_prefix("[[")?.strip_suffix("]]")?.trim();
    if inner.is_empty() || inner.contains(['\r', '\n']) || inner.contains("[[") {
        return None;
    }
    Some(inner)
}

/// Parse an ISO-8601 date-time string (`YYYY-MM-DD HH:MM` or `YYYY-MM-DDTHH:MM[:SS][Z|±HH:MM]`).
pub fn datetime_parts(text: &str) -> Option<((i32, u32, u32), &str)> {
    let bytes = text.as_bytes();
    if bytes.len() < 16 || !matches!(bytes[10], b' ' | b'T') || bytes[13] != b':' {
        return None;
    }
    let date = date_parts(&text[..10])?;
    let hh: u32 = text[11..13].parse().ok()?;
    let mm: u32 = text[14..16].parse().ok()?;
    if hh > 23 || mm > 59 {
        return None;
    }
    let mut rest = &text[16..];
    if let Some(after_colon) = rest.strip_prefix(':') {
        let secs = after_colon.get(..2)?;
        let ss: u32 = secs.parse().ok()?;
        if ss > 59 {
            return None;
        }
        rest = &after_colon[2..];
    }
    let tz_ok = if rest.is_empty() || rest == "Z" {
        true
    } else if let Some(tz) = rest.strip_prefix(['+', '-']) {
        tz.len() == 5
            && tz.as_bytes()[2] == b':'
            && tz[..2].parse::<u32>().is_ok_and(|h| h <= 23)
            && tz[3..].parse::<u32>().is_ok_and(|m| m <= 59)
    } else {
        false
    };
    tz_ok.then_some((date, &text[10..]))
}

fn url(text: &str) -> bool {
    ["https://", "http://"].iter().any(|prefix| {
        text.strip_prefix(prefix)
            .is_some_and(|tail| !tail.is_empty())
    }) && !text.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// Parse a calendar date without depending on a locale or time zone.
pub fn date_parts(text: &str) -> Option<(i32, u32, u32)> {
    let bytes = text.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| [4, 7].contains(&i) || b.is_ascii_digit())
    {
        return None;
    }
    let (year, month, day) = (
        text[..4].parse().ok()?,
        text[5..7].parse().ok()?,
        text[8..].parse().ok()?,
    );
    (1..=days_in_month(year, month))
        .contains(&day)
        .then_some((year, month, day))
}

/// Length of a Gregorian calendar month (or zero for an invalid month).
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 => 28 + u32::from(year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)),
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    }
}

fn date(text: &str) -> bool {
    date_parts(text).is_some()
}

/// Validate dialog input, returning its YAML literal and any selected labels.
pub fn input_value(kind: Kind, input: &str) -> Option<(String, Vec<String>)> {
    let input = input.trim();
    if input.is_empty() {
        return Some(("null".into(), Vec::new()));
    }
    if input.contains(['\r', '\n']) {
        return None;
    }
    match kind {
        Kind::Text | Kind::Link => Some((quoted(input), Vec::new())),
        Kind::Select => Some((quoted(input), vec![input.to_owned()])),
        Kind::Url if url(input) => Some((quoted(input), Vec::new())),
        Kind::Date if date(input) || datetime_parts(input).is_some() => {
            Some((quoted(input), Vec::new()))
        }
        Kind::Checkbox => input
            .parse::<bool>()
            .ok()
            .map(|b| (b.to_string(), Vec::new())),
        Kind::Number => input
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .and_then(|_| {
                let Value::Number(number) = serde_yaml::from_str::<Value>(input).ok()? else {
                    return None;
                };
                Some((number.to_string(), Vec::new()))
            }),
        Kind::List | Kind::MultiSelect => {
            let items = if input.starts_with('[') {
                let Value::Sequence(items) = serde_yaml::from_str::<Value>(input).ok()? else {
                    return None;
                };
                items
                    .into_iter()
                    .map(|item| item.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()?
            } else {
                input
                    .split([',', '，'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            };
            if items.iter().any(|item| item.contains(['\r', '\n'])) {
                return None;
            }
            let value = format!(
                "[{}]",
                items
                    .iter()
                    .map(|item| quoted(item))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            Some((value, if kind.is_choice() { items } else { Vec::new() }))
        }
        _ => None,
    }
}

/// Locate a conservative, editable field span. Indented children belong to the same field;
/// comments on its first line survive scalar edits, while ambiguous children remain read-only.
struct FieldSpan {
    key: Range<usize>,
    value: Range<usize>,
}

fn field_span(raw: &str, name: &str, original: &Value) -> Option<FieldSpan> {
    if name.is_empty() {
        return None;
    }
    let mut offset = 0;
    for line in raw.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if line.starts_with([' ', '\t', '#']) {
            continue;
        }
        for (colon, _) in line.match_indices(':') {
            let key = serde_yaml::from_str::<Value>(&line[..colon]).ok();
            if key.as_ref().and_then(Value::as_str) != Some(name) {
                continue;
            }
            let line = line.trim_end_matches(['\n', '\r']);
            let value_start = start + colon + 1;
            let mut end = start + line.len();
            let mut at = offset;
            for continuation in raw[offset..].split_inclusive('\n') {
                if continuation.trim().is_empty() {
                    at += continuation.len();
                    continue;
                }
                if !(continuation.starts_with([' ', '\t']) || continuation.starts_with("- "))
                    || continuation.trim_start().starts_with('#')
                {
                    break;
                }
                if continuation.contains('#') || line[colon + 1..].contains('#') {
                    return None;
                }
                end = at + continuation.trim_end_matches(['\r', '\n']).len();
                at += continuation.len();
            }
            let fragment = &raw[start..end];
            let matches = |s: &str| mapping(s).as_ref().and_then(|m| m.get(name)) == Some(original);
            if !matches(fragment) {
                return None;
            }
            // Preserve a real inline comment, but don't mistake hashes in quoted values for it.
            if end == start + line.len() {
                for (hash, _) in line[colon + 1..].match_indices('#') {
                    let h = colon + 1 + hash;
                    if line.as_bytes()[h - 1].is_ascii_whitespace() && matches(line[..h].trim_end())
                    {
                        end = start + line[..h].trim_end().len();
                        break;
                    }
                }
            }
            return Some(FieldSpan {
                key: start..start + line[..colon].trim_end().len(),
                value: value_start..end.max(value_start),
            });
        }
    }
    None
}

/// Return one source patch; reparse the result to verify that no unrelated field changed.
/// `source` can be a prefix containing the entire front matter, not necessarily the whole note.
pub fn patch(
    source: &str,
    name: &str,
    kind: Kind,
    value: &str,
    adding: bool,
) -> Option<(Range<usize>, String)> {
    let name = name.trim();
    if name.is_empty() || name.contains(char::is_control) {
        return None;
    }
    let (value, _) = input_value(kind, value)?;
    let Some((body, _)) = bounds(source).ok()? else {
        let Header::Absent = header(source) else {
            return None;
        };
        if !adding {
            return None;
        }
        let start = usize::from(source.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
        return Some((
            start..start,
            format!("---\n{}: {value}\n---\n\n", quoted(name)),
        ));
    };
    let raw = &source[body.clone()];
    let mut expected = mapping(raw)?;
    let desired = serde_yaml::from_str::<Value>(&value).ok()?;
    let (span, replacement) = if adding {
        if expected.contains_key(name) {
            return None;
        }
        (raw.len()..raw.len(), format!("{}: {value}\n", quoted(name)))
    } else {
        let old = expected.get(name)?;
        if old == &desired {
            return Some((body.start..body.start, String::new()));
        }
        if !supported(old) {
            return None;
        }
        (field_span(raw, name, old)?.value, format!(" {value}"))
    };
    expected.insert(Value::String(name.to_owned()), desired);
    let mut candidate = raw.to_owned();
    candidate.replace_range(span.clone(), &replacement);
    (mapping(&candidate)? == expected)
        .then_some((body.start + span.start..body.start + span.end, replacement))
}

/// Update an existing front matter field in place, or insert it if absent (creating a header
/// block when the note has none).
pub fn upsert_patch(
    source: &str,
    name: &str,
    kind: Kind,
    value: &str,
) -> Option<(Range<usize>, String)> {
    patch(source, name, kind, value, false).or_else(|| patch(source, name, kind, value, true))
}

/// Read the string items of a list field.
pub fn list_items(input: &str) -> Option<Vec<String>> {
    if input.is_empty() {
        return Some(Vec::new());
    }
    let Value::Sequence(items) = serde_yaml::from_str::<Value>(input).ok()? else {
        return None;
    };
    items
        .into_iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// Represent a list without treating commas, quotes, or brackets as separators inside labels.
pub fn list_input(items: &[String]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|item| quoted(item))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// 格式化的 YAML 列表展示形式（行内流式 `[…]` 或多行块列表 `- …`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListStyle {
    /// 行内方括号列表，例如 `["A", "B"]`。
    Inline,
    /// 多行缩进短横列表，例如 `\n  - A\n  - B`。
    Block,
}

/// 属性行切换类型时的值转换结果：可无损保留时为 [`Conversion::Lossless`]，无法转换需要重置时为
/// [`Conversion::Reset`]。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conversion {
    /// 可无损（直接保留或等价表达）转为目标类型的新输入值。
    Lossless(String),
    /// 无法无损转换，建议重置为目标类型的默认值。
    Reset(String),
}

/// 属性类型菜单中的一项，包含转换前的无损性评估。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversionOption {
    /// 目标类型。
    pub kind: Kind,
    /// 当前值可直接转换。
    pub lossless: bool,
    /// 无损转换后的编辑值。
    pub preview: Option<String>,
}

/// 根据属性的实际 YAML 节点评估其他类型。
pub fn convertible_targets(node: &YamlNode, current: Kind) -> Vec<ConversionOption> {
    Kind::ALL
        .into_iter()
        .filter(|&kind| kind != current)
        .map(|kind| {
            let preview = match convert_node(node, kind) {
                Conversion::Lossless(value) => Some(value),
                Conversion::Reset(_) => None,
            };
            ConversionOption {
                kind,
                lossless: preview.is_some(),
                preview,
            }
        })
        .collect()
}

fn scalar_input(node: &YamlNode) -> Option<String> {
    Some(match node {
        YamlNode::Null => String::new(),
        YamlNode::Bool(value) => value.to_string(),
        YamlNode::Number(value) | YamlNode::Text(value) => value.clone(),
        _ => return None,
    })
}

/// 根据原始属性节点计算新类型的输入值。
pub fn convert_node(node: &YamlNode, to: Kind) -> Conversion {
    let reset = || {
        Conversion::Reset(if to == Kind::Checkbox {
            "false".into()
        } else {
            String::new()
        })
    };
    let multi = matches!(to, Kind::List | Kind::MultiSelect);
    if let YamlNode::Seq { items, .. } = node {
        return match items.as_slice() {
            items if multi => items
                .iter()
                .map(scalar_input)
                .collect::<Option<Vec<_>>>()
                .map(|items| Conversion::Lossless(list_input(&items)))
                .unwrap_or_else(reset),
            [only] if matches!(to, Kind::Text | Kind::Select) => convert_node(only, to),
            _ => reset(),
        };
    }
    let Some(input) = scalar_input(node) else {
        return reset();
    };
    let value = if multi && !matches!(node, YamlNode::Null) {
        list_input(&[input])
    } else {
        input
    };
    let preserves_spaces = multi || !matches!(node, YamlNode::Text(input) if input.trim() != input);
    let valid_link =
        to != Kind::Link || matches!(node, YamlNode::Null) || wikilink_target(&value).is_some();
    if preserves_spaces && valid_link && input_value(to, &value).is_some() {
        Conversion::Lossless(value)
    } else {
        reset()
    }
}

/// Frontmatter 的单次原文补丁。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderImportPlan {
    /// 原文 UTF-8 字节范围。
    pub replace: Range<usize>,
    /// 以文档行尾写出的替换文本。
    pub insert: String,
}

/// 将选中的属性导出为含键的 YAML 代码围栏。
pub fn export_property_to_yaml_fence(
    source: &str,
    path: &[path::PathStep],
    eol: &str,
) -> Option<String> {
    use path::PathStep;
    let map = mapping(&source[source_range(source)?])?;
    let [PathStep::Key(key), tail @ ..] = path else {
        return None;
    };
    let mut name = key.as_str();
    let mut value = map.get(key.as_str())?;
    for step in tail {
        match step {
            PathStep::Key(key) => {
                name = key;
                value = value.as_mapping()?.get(key.as_str())?;
            }
            PathStep::Index(index) => value = value.as_sequence()?.get(*index)?,
        }
    }
    let mut export = Mapping::new();
    let value = if matches!(tail.last(), Some(PathStep::Index(_))) {
        Value::Sequence(vec![value.clone()])
    } else {
        value.clone()
    };
    export.insert(Value::String(name.into()), value);
    let yaml = serde_yaml::to_string(&export).ok()?.replace('\n', eol);
    let backtick = b'\x60';
    let longest = yaml
        .lines()
        .map(|line| {
            line.trim_start()
                .bytes()
                .take_while(|&b| b == backtick)
                .count()
        })
        .max()
        .unwrap_or(0);
    let fence = char::from(backtick).to_string().repeat(3.max(longest + 1));
    Some(format!("{fence}yaml{eol}{yaml}{fence}"))
}

/// 按键合并 YAML 映射。已有键只替换值，新增键插在关闭分隔符之前。
pub fn import_yaml_fence_to_header(
    source: &str,
    fence_body: &str,
    eol: &str,
) -> Option<HeaderImportPlan> {
    if fence_body.len() > LIMIT {
        return None;
    }
    validate_source(fence_body).ok()?;
    let incoming = mapping(fence_body)?;
    if incoming.is_empty() {
        return None;
    }
    let Some((body, _)) = bounds(source).ok()? else {
        let start = usize::from(source.as_bytes().starts_with(&[0xef, 0xbb, 0xbf])) * 3;
        let yaml = fence_body
            .trim_end_matches(['\r', '\n'])
            .replace("\r\n", "\n")
            .replace('\n', eol);
        let insert = format!("---{eol}{yaml}{eol}---{eol}{eol}");
        if !matches!(header(&insert), Header::Valid { .. }) {
            return None;
        }
        return Some(HeaderImportPlan {
            replace: start..start,
            insert,
        });
    };
    let current = mapping(&source[body.clone()])?;
    plan_header_fields(source, body, current, incoming, eol, HeaderMerge::Replace)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeaderMerge {
    Replace,
    Template,
}

/// An explicit empty mapping is already a complete YAML value. Remove only its
/// marker before adding block fields. Comments and blank lines belong to the note.
fn empty_mapping_marker(raw: &str) -> Option<Range<usize>> {
    let mut offset = 0;
    for line in raw.split_inclusive('\n') {
        let text = line.trim_start();
        if text.is_empty() || text.starts_with('#') {
            offset += line.len();
            continue;
        }
        let tail = text.strip_prefix('{')?.trim_start().strip_prefix('}')?;
        let end = offset + line.len();
        return Some(if tail.trim().is_empty() {
            offset..end
        } else {
            end - text.len()..end - tail.len()
        });
    }
    None
}

/// Fence imports overwrite matching fields. Templates fill empty ones and append unique items.
/// Both paths patch only those fields and validate the resulting mapping before applying it.
fn plan_header_fields(
    source: &str,
    body: Range<usize>,
    mut expected: Mapping,
    incoming: Mapping,
    eol: &str,
    mode: HeaderMerge,
) -> Option<HeaderImportPlan> {
    let raw = &source[body.clone()];
    let mut edits = Vec::new();
    if expected.is_empty()
        && !incoming.is_empty()
        && let Some(marker) = empty_mapping_marker(raw)
    {
        edits.push((marker, String::new()));
    }
    let mut additions = String::new();
    for (key, value) in incoming {
        let name = key.as_str()?;
        let Some(old) = expected.get_mut(&key) else {
            let (key_source, value_source) = path::import_entry(name, &value);
            additions.push_str(&format!("{key_source}: {value_source}{eol}"));
            expected.insert(key, value);
            continue;
        };
        if *old == value {
            continue;
        }
        if mode == HeaderMerge::Replace || is_empty_yaml_value(old) {
            let span = path::top_field_span(raw, name, old)?.value;
            edits.push((span, format!(" {}", path::import_value(&value))));
            *old = value;
            continue;
        }

        // Templates keep nonempty values. Lists alone accept additional items.
        let (Value::Sequence(items), Value::Sequence(new_items)) = (&*old, value) else {
            continue;
        };
        let mut merged = items.clone();
        for item in new_items {
            if !merged.contains(&item) {
                merged.push(item);
            }
        }
        if merged.len() != items.len() {
            let span = path::top_field_span(raw, name, old)?.value;
            let replacement =
                append_template_items(&raw[span.clone()], &merged[items.len()..], eol)?;
            edits.push((span, replacement));
            *old = Value::Sequence(merged);
        }
    }
    if mode == HeaderMerge::Template && edits.is_empty() && additions.is_empty() {
        // Still let the caller insert the template body when all fields already match.
        return Some(HeaderImportPlan {
            replace: body.end..body.end,
            insert: String::new(),
        });
    }
    if !additions.is_empty() {
        edits.push((raw.len()..raw.len(), additions));
    }
    edits.sort_by_key(|(range, _)| range.start);
    let start = edits.first()?.0.start;
    let end = edits.last()?.0.end;
    let mut candidate = raw.to_owned();
    for (span, replacement) in edits.into_iter().rev() {
        candidate.replace_range(span, &replacement);
    }
    if body.start + candidate.len() + eol.len() + 3 > LIMIT || mapping(&candidate)? != expected {
        return None;
    }
    let inserted_end = candidate.len() - (raw.len() - end);
    Some(HeaderImportPlan {
        replace: body.start + start..body.start + end,
        insert: candidate[start..inserted_end].into(),
    })
}

/// 校验 YAML 源码编辑草稿并返回可读错误信息（供面板源码模式保留草稿并提示）。
///
/// # Errors
///
/// 当源码包含独立的 `---`/`...` 分隔符、YAML 语法解析失败或根节点不是以文本为键的映射时返回错误说明。
pub fn validate_source(raw: &str) -> Result<(), String> {
    if raw
        .lines()
        .any(|line| matches!(line.trim_end_matches('\r'), "---" | "..."))
    {
        return Err("Front matter cannot contain a standalone `---` or `...` delimiter.".into());
    }
    let candidate = if raw.is_empty() || raw.ends_with('\n') {
        raw.to_owned()
    } else {
        format!("{raw}\n")
    };
    let value = serde_yaml::from_str::<Value>(&candidate).map_err(|err| err.to_string())?;
    match value {
        Value::Null
            if raw
                .lines()
                .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#')) =>
        {
            Ok(())
        }
        Value::Mapping(map) if map.keys().all(|k| k.as_str().is_some()) => Ok(()),
        _ => Err("Front matter must be a YAML mapping with text keys.".into()),
    }
}

/// 读取现有列表字段在原文中使用的是行内方括号形式还是多行块列表形式。
pub fn field_list_style(source: &str, name: &str) -> Option<ListStyle> {
    let body = source_range(source)?;
    let raw = &source[body];
    let expected = mapping(raw)?;
    let val @ Value::Sequence(_) = expected.get(name)? else {
        return None;
    };
    let span = field_span(raw, name, val)?;
    if raw[span.value].trim_start().starts_with('[') {
        Some(ListStyle::Inline)
    } else {
        Some(ListStyle::Block)
    }
}

fn yaml_block_scalar(item: &str) -> String {
    let safe_plain = !item.is_empty()
        && !item.contains(['\r', '\n', '#', ':'])
        && !item.starts_with([
            ' ', '\t', '-', '[', '{', '*', '&', '!', '%', '@', '`', '\'', '"', '?', '|', '>',
        ])
        && !item.ends_with([' ', '\t'])
        && matches!(
            serde_yaml::from_str::<Value>(item),
            Ok(Value::String(ref parsed)) if parsed == item
        );
    if safe_plain {
        item.to_owned()
    } else {
        quoted(item)
    }
}

/// 将列表或标签字段在行内方括号列表与多行块列表写法之间无损切换。
pub fn list_style_patch(
    source: &str,
    name: &str,
    style: ListStyle,
) -> Option<(Range<usize>, String)> {
    let body = source_range(source)?;
    let raw = &source[body.clone()];
    let expected = mapping(raw)?;
    let old @ Value::Sequence(items) = expected.get(name)? else {
        return None;
    };
    let span = field_span(raw, name, old)?;
    let replacement = match style {
        ListStyle::Inline => format!(" {}", list_literal(items)),
        ListStyle::Block => {
            if items.is_empty() {
                " []".to_owned()
            } else {
                let mut out = String::new();
                for item in items {
                    out.push_str("\n  - ");
                    out.push_str(&yaml_block_scalar(&scalar(item)));
                }
                out
            }
        }
    };
    let mut candidate = raw.to_owned();
    candidate.replace_range(span.value.clone(), &replacement);
    (mapping(&candidate)? == expected).then_some((
        body.start + span.value.start..body.start + span.value.end,
        replacement,
    ))
}

/// 在保持其余注释和格式的前提下，将第 `index` 个属性向上（`delta = -1`）或向下（`delta = 1`）移动。
pub fn move_patch(source: &str, index: usize, delta: isize) -> Option<(Range<usize>, String)> {
    let target = index.checked_add_signed(delta)?;
    if index == target {
        return None;
    }
    let body = source_range(source)?;
    let raw = &source[body.clone()];
    let expected = mapping(raw)?;
    if index >= expected.len() || target >= expected.len() {
        return None;
    }
    let keys: Vec<(&str, &Value)> = expected
        .iter()
        .filter_map(|(k, v)| Some((k.as_str()?, v)))
        .collect();
    if keys.len() != expected.len() {
        return None;
    }
    let (lo, hi) = if index < target {
        (index, target)
    } else {
        (target, index)
    };
    let full_span = |k: &str, v: &Value| -> Option<Range<usize>> {
        let fs = field_span(raw, k, v)?;
        let end = raw[fs.value.end..]
            .find('\n')
            .map_or(raw.len(), |n| fs.value.end + n + 1);
        Some(fs.key.start..end)
    };
    let span_lo = full_span(keys[lo].0, keys[lo].1)?;
    let span_hi = full_span(keys[hi].0, keys[hi].1)?;
    if span_lo.end > span_hi.start {
        return None;
    }
    let mut block_lo = raw[span_lo.clone()].to_owned();
    let middle = &raw[span_lo.end..span_hi.start];
    let mut block_hi = raw[span_hi.clone()].to_owned();
    if !block_lo.ends_with('\n') {
        block_lo.push('\n');
    }
    if !block_hi.ends_with('\n') {
        block_hi.push('\n');
    }
    let replacement = format!("{block_hi}{middle}{block_lo}");
    let mut candidate = raw.to_owned();
    candidate.replace_range(span_lo.start..span_hi.end, &replacement);
    (mapping(&candidate)? == expected).then_some((
        body.start + span_lo.start..body.start + span_hi.end,
        replacement,
    ))
}

/// Result of merging a template's YAML front matter into a target Markdown note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateFrontMatterMerge {
    /// Byte range in `doc_source` to replace or prepend, excluding any leading BOM.
    pub front_matter_range: Range<usize>,
    /// Patched front matter block including delimiters and trailing newline(s).
    pub front_matter_text: String,
    /// Remaining template body after stripping the template's front matter (and at most one blank line).
    pub body: String,
    /// Byte offset in `expanded_template` where `body` begins (for remapping cursor offsets).
    pub body_start_in_template: usize,
}

fn detect_eol(primary: &str, fallback: &str) -> &'static str {
    if primary.contains("\r\n") {
        "\r\n"
    } else if primary.contains('\n') {
        "\n"
    } else if fallback.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn is_empty_yaml_value(value: &Value) -> bool {
    matches!(value, Value::Null) || matches!(value, Value::String(s) if s.is_empty())
}

/// Append to the original list so existing comments, quoting and indentation survive.
fn append_template_items(raw: &str, added: &[Value], eol: &str) -> Option<String> {
    let mut out = raw.to_owned();
    if raw.trim_start().starts_with('[') {
        let before_close = raw.trim_end().strip_suffix(']')?;
        let at = before_close.trim_end().len();
        let separator = if raw[..at].ends_with('[') {
            ""
        } else if raw[..at].ends_with(',') {
            " "
        } else {
            ", "
        };
        let items = added
            .iter()
            .map(path::import_value)
            .collect::<Vec<_>>()
            .join(", ");
        out.insert_str(at, &format!("{separator}{items}"));
    } else {
        let indent = raw.lines().find_map(|line| {
            let item = line.trim_start();
            item.starts_with('-')
                .then_some(&line[..line.len() - item.len()])
        })?;
        for item in added {
            out.push_str(&format!("{eol}{indent}- {}", path::import_value(item)));
        }
    }
    Some(out)
}

/// Decide how to insert a template before replacing any selected text.
pub enum TemplateInsertion {
    /// Insert the entire snippet at the selection.
    Plain,
    /// Apply the property edits together with the remaining body.
    Merge(TemplateFrontMatterMerge),
    /// The header cannot be decoded or merged without risking data loss.
    Unsafe,
}

enum TemplateSide {
    Note,
    Snippet,
}

struct TemplateHeader {
    body: Range<usize>,
    end: usize,
    fields: Mapping,
}

/// YAML rejects common Markdown openers such as `**`, `>` and backticks.
/// Only inspect the leading construct. Markup in a broken property's value
/// must not turn the entire header into a plain snippet.
fn starts_with_markdown(raw: &str) -> bool {
    use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};
    let mut events = Parser::new(raw);
    let first = match events.next() {
        Some(Event::Start(Tag::Paragraph)) => events.next(),
        event => event,
    };
    matches!(
        first,
        Some(
            Event::Code(_)
                | Event::Rule
                | Event::Start(
                    Tag::BlockQuote(_)
                        | Tag::CodeBlock(CodeBlockKind::Fenced(_))
                        | Tag::List(_)
                        | Tag::Strong
                        | Tag::Emphasis
                        | Tag::Link { .. }
                        | Tag::Image { .. }
                )
        )
    )
}

/// Classify each side before moving any content. A nonempty comment-only
/// note header is editable and keeps its comments on merge.
fn template_header(source: &str, side: TemplateSide) -> Result<Option<TemplateHeader>, ()> {
    let Some((body, end)) = bounds(source)? else {
        return Ok(None);
    };
    let raw = &source[body.clone()];
    let fields = match serde_yaml::from_str::<Value>(raw) {
        Ok(value @ Value::Mapping(_)) => mapping_from_value(value, raw).ok_or(())?,
        Ok(Value::Null) if matches!(side, TemplateSide::Note) && !raw.is_empty() => {
            let Some(fields) = mapping_from_value(Value::Null, raw) else {
                return Ok(None);
            };
            fields
        }
        Ok(Value::Tagged(_)) => return Err(()),
        Ok(_) => return Ok(None),
        Err(_) if starts_with_markdown(raw) => return Ok(None),
        Err(_) => return Err(()),
    };
    Ok(Some(TemplateHeader { body, end, fields }))
}

/// Markdown rules may enclose ordinary text, a list or nothing at all.
/// Only a property mapping needs to be merged into the note.
pub fn plan_template_insertion(doc_source: &str, expanded_template: &str) -> TemplateInsertion {
    use TemplateInsertion::{Merge, Plain, Unsafe};
    let header = match template_header(expanded_template, TemplateSide::Snippet) {
        Ok(None) => return Plain,
        Err(()) => return Unsafe,
        Ok(Some(header)) => header,
    };
    merge_template_mapping(doc_source, expanded_template, header.end, header.fields)
        .map_or(Unsafe, Merge)
}

/// Return only the property patch. Insertion commands use [`plan_template_insertion`]
/// to distinguish a plain snippet from an unsafe merge.
pub fn merge_template_front_matter(
    doc_source: &str,
    expanded_template: &str,
) -> Option<TemplateFrontMatterMerge> {
    match plan_template_insertion(doc_source, expanded_template) {
        TemplateInsertion::Merge(merge) => Some(merge),
        _ => None,
    }
}

fn merge_template_mapping(
    doc_source: &str,
    expanded_template: &str,
    tpl_end: usize,
    tpl_map: Mapping,
) -> Option<TemplateFrontMatterMerge> {
    let after = &expanded_template[tpl_end..];
    let body_start = tpl_end
        + if after.starts_with("\r\n") {
            2
        } else {
            usize::from(after.starts_with('\n'))
        };
    let body = expanded_template[body_start..].to_owned();
    let eol = detect_eol(doc_source, expanded_template);

    let bom_len = if doc_source.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };

    match template_header(doc_source, TemplateSide::Note).ok()? {
        Some(header) => {
            let doc_end = header.end;
            let plan = plan_header_fields(
                doc_source,
                header.body,
                header.fields,
                tpl_map,
                eol,
                HeaderMerge::Template,
            )?;
            let mut front_matter_text = doc_source[bom_len..doc_end].to_owned();
            front_matter_text.replace_range(
                plan.replace.start - bom_len..plan.replace.end - bom_len,
                &plan.insert,
            );
            if !front_matter_text.ends_with('\n') && !body.is_empty() {
                front_matter_text.push_str(eol);
            }
            Some(TemplateFrontMatterMerge {
                front_matter_range: bom_len..doc_end,
                front_matter_text,
                body,
                body_start_in_template: body_start,
            })
        }
        None => {
            let mut front_matter_text = expanded_template[..tpl_end]
                .trim_start_matches('\u{feff}')
                .trim_end_matches(['\r', '\n'])
                .replace("\r\n", "\n")
                .replace('\n', eol);
            front_matter_text.push_str(eol);
            if bom_len + front_matter_text.len() > LIMIT {
                return None;
            }
            if !doc_source[bom_len..].is_empty() || !body.is_empty() {
                front_matter_text.push_str(eol);
            }
            Some(TemplateFrontMatterMerge {
                front_matter_range: bom_len..bom_len,
                front_matter_text,
                body,
                body_start_in_template: body_start,
            })
        }
    }
}

#[cfg(test)]
mod tests;

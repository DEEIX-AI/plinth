//! Path-addressed recursive YAML frontmatter queries and atomic source patches.
//!
//! Every mutation locates the enclosing top-level frontmatter field span, updates the target node
//! in memory, serializes ONLY that top-level field back to clean YAML, and verifies that the rest
//! of the frontmatter mapping stays untouched.

use std::ops::Range;

use serde_yaml::{Mapping, Value};

use super::{
    FieldSpan, Header, YamlNode, bounds, header, mapping, quoted, scalar, source_range,
    yaml_block_scalar,
};

/// One step addressing a child inside nested YAML collections.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PathStep {
    /// Entry inside a YAML mapping.
    Key(String),
    /// Zero-based item inside a YAML sequence.
    Index(usize),
}

/// Type classification used when converting or adding arbitrary nested YAML values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueKind {
    /// Plain string scalar.
    String,
    /// Integer or floating-point YAML number.
    Number,
    /// Boolean scalar (`true` / `false`).
    Boolean,
    /// Null scalar (`null`).
    Null,
    /// Sequence collection (`[]`).
    Array,
    /// Mapping collection (`{}`).
    Object,
}

impl ValueKind {
    /// Menu order of structural/scalar YAML value kinds.
    pub const ALL: [Self; 6] = [
        Self::String,
        Self::Number,
        Self::Boolean,
        Self::Null,
        Self::Array,
        Self::Object,
    ];

    /// Default English menu label.
    pub fn default_label(self) -> &'static str {
        match self {
            Self::String => "Text",
            Self::Number => "Number",
            Self::Boolean => "Boolean",
            Self::Null => "Null",
            Self::Array => "Array",
            Self::Object => "Object",
        }
    }

    /// Infer [`ValueKind`] from a decoded [`YamlNode`].
    pub fn from_node(node: &YamlNode) -> Self {
        match node {
            YamlNode::Text(_) => Self::String,
            YamlNode::Number(_) => Self::Number,
            YamlNode::Bool(_) => Self::Boolean,
            YamlNode::Null => Self::Null,
            YamlNode::Seq { .. } => Self::Array,
            YamlNode::Map { .. } => Self::Object,
        }
    }
}

/// Encode a nested path losslessly into a single compact link-safe payload.
pub fn encode_path(path: &[PathStep]) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let _ = write!(out, "{}:", path.len());
    for step in path {
        match step {
            PathStep::Key(k) => {
                let _ = write!(out, "k{}:{}", k.len(), k);
            }
            PathStep::Index(i) => {
                let _ = write!(out, "i{i}:");
            }
        }
    }
    out
}

/// Decode a nested path produced by [`encode_path`].
pub fn decode_path(raw: &str) -> Option<Vec<PathStep>> {
    let (count_s, mut rest) = raw.split_once(':')?;
    let count = count_s.parse::<usize>().ok()?;
    let mut path = Vec::with_capacity(count.min(32));
    for _ in 0..count {
        let mut chars = rest.chars();
        let tag = chars.next()?;
        rest = chars.as_str();
        match tag {
            'k' => {
                let (len_s, tail) = rest.split_once(':')?;
                let len = len_s.parse::<usize>().ok()?;
                if tail.len() < len || !tail.is_char_boundary(len) {
                    return None;
                }
                let (head, after) = tail.split_at(len);
                path.push(PathStep::Key(head.to_owned()));
                rest = after;
            }
            'i' => {
                let (idx_s, after) = rest.split_once(':')?;
                let idx = idx_s.parse::<usize>().ok()?;
                path.push(PathStep::Index(idx));
                rest = after;
            }
            _ => return None,
        }
    }
    rest.is_empty().then_some(path)
}

/// Resolve `path` against parsed front matter in `source` and return its [`YamlNode`].
pub fn node_at_path(source: &str, path: &[PathStep]) -> Option<YamlNode> {
    let body = source_range(source)?;
    let raw = &source[body];
    let map = mapping(raw)?;
    let root = YamlNode::from_mapping_with_raw(&map, raw);
    let mut cur = &root;
    for step in path {
        cur = match (cur, step) {
            (YamlNode::Map { entries, .. }, PathStep::Key(k)) => {
                &entries.iter().find(|(ek, _)| ek == k)?.1
            }
            (YamlNode::Seq { items, .. }, PathStep::Index(i)) => items.get(*i)?,
            _ => return None,
        };
    }
    Some(cur.clone())
}

/// Detect whether the value for `path` is serialized in flow (`{...}` / `[...]`) form.
pub(super) fn collection_is_flow(raw: &str, root: &Mapping, path: &[PathStep]) -> Option<bool> {
    let [PathStep::Key(top), rest @ ..] = path else {
        return None;
    };
    let old = root.get(top.as_str())?;
    let fs = top_field_span(raw, top, old)?;
    let mut val_raw = raw[fs.value].trim();
    let mut cur = old;
    if rest.is_empty() {
        return matches!(cur, Value::Mapping(_) | Value::Sequence(_))
            .then(|| val_raw.starts_with('{') || val_raw.starts_with('['));
    }
    for step in rest {
        cur = match (cur, step) {
            (Value::Mapping(m), PathStep::Key(k)) => m.get(k.as_str())?,
            (Value::Sequence(s), PathStep::Index(i)) => s.get(*i)?,
            _ => return None,
        };
        val_raw = slice_child_raw(val_raw, step)?;
    }
    matches!(cur, Value::Mapping(_) | Value::Sequence(_))
        .then(|| val_raw.trim_start().starts_with(['{', '[']))
}

fn slice_child_raw<'a>(container_raw: &'a str, step: &PathStep) -> Option<&'a str> {
    let s = container_raw.trim();
    match step {
        PathStep::Key(target_k) => {
            if let Some(inner) = s.strip_prefix('{').and_then(|t| t.strip_suffix('}')) {
                for entry in split_flow_entries(inner) {
                    if let Some((k, v)) = split_flow_kv(entry)
                        && parse_key_token(k).as_deref() == Some(target_k.as_str())
                    {
                        return Some(v.trim());
                    }
                }
                return None;
            }
            block_map_entry_raw(s, target_k)
        }
        PathStep::Index(idx) => {
            if let Some(inner) = s.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
                return split_flow_entries(inner)
                    .into_iter()
                    .nth(*idx)
                    .map(str::trim);
            }
            block_seq_item_raw(s, *idx)
        }
    }
}

fn parse_key_token(tok: &str) -> Option<String> {
    let tok = tok.trim();
    serde_yaml::from_str::<Value>(tok)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .or_else(|| (!tok.is_empty()).then(|| tok.to_owned()))
}

fn split_flow_kv(entry: &str) -> Option<(&str, &str)> {
    let mut in_sq = false;
    let mut in_dq = false;
    let mut escape = false;
    let bytes = entry.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if escape {
            escape = false;
        } else if in_dq {
            if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_dq = false;
            }
        } else if in_sq {
            if b == b'\'' {
                in_sq = false;
            }
        } else {
            match b {
                b'\'' => in_sq = true,
                b'"' => in_dq = true,
                b':' if bytes.get(i + 1).is_none_or(|&n| n.is_ascii_whitespace()) => {
                    return Some((&entry[..i], &entry[i + 1..]));
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn split_flow_entries(inner: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth_brack = 0usize;
    let mut depth_brace = 0usize;
    let mut in_sq = false;
    let mut in_dq = false;
    let mut escape = false;
    let mut start = 0usize;
    let bytes = inner.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if escape {
            escape = false;
            continue;
        }
        if in_dq {
            if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_dq = false;
            }
            continue;
        }
        if in_sq {
            if b == b'\'' {
                in_sq = false;
            }
            continue;
        }
        match b {
            b'"' => in_dq = true,
            b'\'' => in_sq = true,
            b'[' => depth_brack += 1,
            b']' => depth_brack = depth_brack.saturating_sub(1),
            b'{' => depth_brace += 1,
            b'}' => depth_brace = depth_brace.saturating_sub(1),
            b',' if depth_brack == 0 && depth_brace == 0 => {
                let piece = inner[start..i].trim();
                if !piece.is_empty() {
                    out.push(piece);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    let tail = inner[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

fn block_map_entry_raw<'a>(s: &'a str, target_k: &str) -> Option<&'a str> {
    let lines: Vec<(usize, usize, &str)> = line_offsets(s);
    let base_indent = lines
        .iter()
        .find(|(_, _, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'))?
        .2
        .len()
        - lines
            .iter()
            .find(|(_, _, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'))?
            .2
            .trim_start_matches(' ')
            .len();

    for (idx, &(ls, le, line)) in lines.iter().enumerate() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent != base_indent {
            continue;
        }
        if let Some((k, rest)) = split_flow_kv(&line[indent..])
            && parse_key_token(k).as_deref() == Some(target_k)
        {
            if !rest.trim().is_empty() {
                let val_start = ls + indent + k.len() + 1;
                return Some(s[val_start..le].trim());
            }
            let block_start = lines.get(idx + 1).map_or(le, |n| n.0);
            let mut block_end = le;
            for &(ns, nle, nline) in &lines[idx + 1..] {
                if nline.trim().is_empty() {
                    continue;
                }
                let n_indent = nline.len() - nline.trim_start_matches(' ').len();
                if n_indent <= base_indent && !nline[n_indent..].starts_with("- ") {
                    break;
                }
                if n_indent <= base_indent && !block_map_accepts_same_indent_seq(s, ns) {
                    break;
                }
                block_end = nle;
            }
            return (block_end >= block_start).then(|| s[block_start..block_end].trim());
        }
    }
    None
}

fn block_map_accepts_same_indent_seq(s: &str, at: usize) -> bool {
    s.get(at..).is_some_and(|t| t.trim_start().starts_with('-'))
}

fn block_seq_item_raw(s: &str, target_idx: usize) -> Option<&str> {
    let lines = line_offsets(s);
    let first = lines
        .iter()
        .find(|(_, _, l)| !l.trim().is_empty() && !l.trim_start().starts_with('#'))?;
    let base_indent = first.2.len() - first.2.trim_start_matches(' ').len();
    let mut item_starts = Vec::new();
    for (idx, &(_, _, line)) in lines.iter().enumerate() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent == base_indent && (line[indent..].starts_with("- ") || &line[indent..] == "-") {
            item_starts.push(idx);
        }
    }
    let &line_idx = item_starts.get(target_idx)?;
    let next_idx = item_starts
        .get(target_idx + 1)
        .copied()
        .unwrap_or(lines.len());
    let (ls, le, first_line) = lines[line_idx];
    let after_dash = first_line[base_indent..].strip_prefix('-').unwrap_or("");
    let item_start = ls + base_indent + 1 + usize::from(after_dash.starts_with(' '));
    let mut item_end = le;
    for &(_, nle, nline) in &lines[line_idx + 1..next_idx] {
        if !nline.trim().is_empty() {
            item_end = nle;
        }
    }
    item_end
        .checked_sub(item_start)
        .map(|_| s[item_start..item_end].trim())
}

fn line_offsets(s: &str) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    let mut pos = 0;
    for chunk in s.split_inclusive('\n') {
        let start = pos;
        pos += chunk.len();
        let text = chunk.trim_end_matches(['\n', '\r']);
        out.push((start, start + text.len(), text));
    }
    out
}

/// Locate a top-level field's key & full multi-line value byte range inside `raw` front matter body.
pub(super) fn top_field_span(raw: &str, name: &str, original: &Value) -> Option<FieldSpan> {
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
            if !line
                .as_bytes()
                .get(colon + 1)
                .is_none_or(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
            {
                continue;
            }
            let key = serde_yaml::from_str::<Value>(&line[..colon]).ok();
            if key.as_ref().and_then(Value::as_str) != Some(name) {
                continue;
            }
            let line_trimmed = line.trim_end_matches(['\n', '\r']);
            let value_start = start + colon + 1;
            let mut end = start + line_trimmed.len();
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
                end = at + continuation.trim_end_matches(['\r', '\n']).len();
                at += continuation.len();
            }
            let fragment = &raw[start..end];
            let matches = |s: &str| mapping(s).as_ref().and_then(|m| m.get(name)) == Some(original);
            if !matches(fragment) {
                return None;
            }
            if end == start + line_trimmed.len() {
                for (hash, _) in line_trimmed[colon + 1..].match_indices('#') {
                    let h = colon + 1 + hash;
                    if line_trimmed.as_bytes()[h - 1].is_ascii_whitespace()
                        && matches(line_trimmed[..h].trim_end())
                    {
                        end = start + line_trimmed[..h].trim_end().len();
                        break;
                    }
                }
            }
            return Some(FieldSpan {
                key: start..start + line_trimmed[..colon].trim_end().len(),
                value: value_start..end.max(value_start),
            });
        }
    }
    None
}

/// Format a YAML key cleanly without unnecessary quotes when simple.
fn format_key(k: &str) -> String {
    let safe_plain = !k.is_empty()
        && !k.contains(['\r', '\n', '#', ':', '[', ']', '{', '}', ',', '"', '\''])
        && !k.starts_with([' ', '\t', '-', '*', '&', '!', '%', '@', '`', '?', '|', '>'])
        && !k.ends_with([' ', '\t'])
        && matches!(
            serde_yaml::from_str::<Value>(k),
            Ok(Value::String(ref parsed)) if parsed == k
        );
    if safe_plain { k.to_owned() } else { quoted(k) }
}

/// Render a new top-level key and its inline value.
pub(super) fn import_entry(name: &str, value: &Value) -> (String, String) {
    (format_key(name), import_value(value))
}

pub(super) fn import_value(value: &Value) -> String {
    serialize_value(value, 2, true, None)
}

/// Serialize `value` respecting flow vs block presentation at `indent`.
fn serialize_value(
    value: &Value,
    indent: usize,
    flow: bool,
    raw_tree_for_flow: Option<&YamlNode>,
) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        // Flow collections use commas and brackets as syntax even inside a plain scalar.
        Value::String(s) if flow && s.contains([',', '[', ']', '{', '}']) => quoted(s),
        Value::String(s) => yaml_block_scalar(s),
        Value::Sequence(items) => {
            let flow = match raw_tree_for_flow {
                Some(YamlNode::Seq { flow: f, .. }) => *f,
                _ => flow,
            };
            if items.is_empty() || flow {
                let parts: Vec<String> = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        let sub = raw_tree_for_flow.and_then(|n| match n {
                            YamlNode::Seq {
                                items: children, ..
                            } => children.get(i),
                            _ => None,
                        });
                        serialize_value(item, indent + 2, true, sub)
                    })
                    .collect();
                format!("[{}]", parts.join(", "))
            } else {
                let pad = " ".repeat(indent);
                let mut out = String::new();
                for (i, item) in items.iter().enumerate() {
                    let sub = raw_tree_for_flow.and_then(|n| match n {
                        YamlNode::Seq {
                            items: children, ..
                        } => children.get(i),
                        _ => None,
                    });
                    out.push('\n');
                    out.push_str(&pad);
                    out.push_str("- ");
                    match item {
                        Value::Mapping(m) if !m.is_empty() => {
                            if value_uses_flow(item, sub, false) {
                                out.push_str(&serialize_value(item, indent + 2, true, sub));
                            } else {
                                out.push_str(&serialize_block_map_inline_first(m, indent + 2, sub));
                            }
                        }
                        Value::Sequence(s) if !s.is_empty() => {
                            if value_uses_flow(item, sub, false) {
                                out.push_str(&serialize_value(item, indent + 2, true, sub));
                            } else {
                                out.push_str(
                                    serialize_value(item, indent + 2, false, sub)
                                        .trim_start_matches('\n'),
                                );
                            }
                        }
                        _ => out.push_str(&serialize_value(item, indent + 2, true, sub)),
                    }
                }
                out
            }
        }
        Value::Mapping(map) => {
            let flow = match raw_tree_for_flow {
                Some(YamlNode::Map { flow: f, .. }) => *f,
                _ => flow,
            };
            if map.is_empty() || flow {
                let parts: Vec<String> = map
                    .iter()
                    .map(|(k, v)| {
                        let k_str = k.as_str().unwrap_or_default();
                        let sub = raw_tree_for_flow.and_then(|n| match n {
                            YamlNode::Map { entries, .. } => {
                                entries.iter().find(|(ek, _)| ek == k_str).map(|(_, ev)| ev)
                            }
                            _ => None,
                        });
                        format!(
                            "{}: {}",
                            format_key(k_str),
                            serialize_value(v, indent + 2, true, sub)
                        )
                    })
                    .collect();
                format!("{{{}}}", parts.join(", "))
            } else {
                let pad = " ".repeat(indent);
                let mut out = String::new();
                for (k, v) in map {
                    let k_str = k.as_str().unwrap_or_default();
                    let sub = raw_tree_for_flow.and_then(|n| match n {
                        YamlNode::Map { entries, .. } => {
                            entries.iter().find(|(ek, _)| ek == k_str).map(|(_, ev)| ev)
                        }
                        _ => None,
                    });
                    out.push('\n');
                    out.push_str(&pad);
                    out.push_str(&format_key(k_str));
                    out.push(':');
                    let child_flow = value_uses_flow(v, sub, false);
                    let val_s = serialize_value(v, indent + 2, child_flow, sub);
                    if !val_s.starts_with('\n') {
                        out.push(' ');
                    }
                    out.push_str(&val_s);
                }
                out
            }
        }
        Value::Tagged(t) => serialize_value(&t.value, indent, flow, raw_tree_for_flow),
    }
}

fn value_uses_flow(v: &Value, sub: Option<&YamlNode>, default: bool) -> bool {
    match v {
        Value::Mapping(m) => {
            m.is_empty()
                || match sub {
                    Some(YamlNode::Map { flow, .. }) => *flow,
                    _ => default,
                }
        }
        Value::Sequence(s) => {
            s.is_empty()
                || match sub {
                    Some(YamlNode::Seq { flow, .. }) => *flow,
                    _ => default,
                }
        }
        _ => true,
    }
}

fn serialize_block_map_inline_first(
    map: &Mapping,
    indent: usize,
    raw_tree_for_flow: Option<&YamlNode>,
) -> String {
    let pad = " ".repeat(indent);
    let mut out = String::new();
    for (idx, (k, v)) in map.iter().enumerate() {
        let k_str = k.as_str().unwrap_or_default();
        let sub = raw_tree_for_flow.and_then(|n| match n {
            YamlNode::Map { entries, .. } => {
                entries.iter().find(|(ek, _)| ek == k_str).map(|(_, ev)| ev)
            }
            _ => None,
        });
        if idx > 0 {
            out.push('\n');
            out.push_str(&pad);
        }
        out.push_str(&format_key(k_str));
        out.push(':');
        let child_flow = value_uses_flow(v, sub, false);
        let val_s = serialize_value(v, indent + 2, child_flow, sub);
        if !val_s.starts_with('\n') {
            out.push(' ');
        }
        out.push_str(&val_s);
    }
    out
}

fn mutate_value<F>(source: &str, path: &[PathStep], f: F) -> Option<(Range<usize>, String)>
where
    F: FnOnce(&mut Value, &mut YamlNode) -> bool,
{
    let (body, _) = bounds(source).ok().flatten()?;
    let raw = &source[body.clone()];
    let mut expected = mapping(raw)?;
    let [PathStep::Key(top_key), rest @ ..] = path else {
        return None;
    };
    let old_val = expected.get(top_key.as_str())?.clone();
    let span = top_field_span(raw, top_key, &old_val)?;

    let mut root_tree = YamlNode::from_mapping_with_raw(&expected, raw);
    let top_tree = match &mut root_tree {
        YamlNode::Map { entries, .. } => &mut entries.iter_mut().find(|(k, _)| k == top_key)?.1,
        _ => return None,
    };

    let mut next_top = old_val;
    let mut next_tree = top_tree.clone();
    {
        let (target_val, target_tree) = descend_mut(&mut next_top, &mut next_tree, rest)?;
        if !f(target_val, target_tree) {
            return None;
        }
    }

    if next_top == *expected.get(top_key.as_str())? && next_tree == *top_tree {
        return Some((body.start..body.start, String::new()));
    }
    expected.insert(Value::String(top_key.clone()), next_top.clone());
    let top_flow = match &next_tree {
        YamlNode::Map { flow, .. } | YamlNode::Seq { flow, .. } => *flow,
        _ => false,
    };
    let serialized = serialize_value(&next_top, 2, top_flow, Some(&next_tree));
    let replacement = if serialized.starts_with('\n') {
        serialized
    } else {
        format!(" {serialized}")
    };

    let mut candidate = raw.to_owned();
    candidate.replace_range(span.value.clone(), &replacement);
    (mapping(&candidate)? == expected).then_some((
        body.start + span.value.start..body.start + span.value.end,
        replacement,
    ))
}

fn descend_mut<'a>(
    val: &'a mut Value,
    tree: &'a mut YamlNode,
    path: &[PathStep],
) -> Option<(&'a mut Value, &'a mut YamlNode)> {
    let mut v = val;
    let mut t = tree;
    for step in path {
        match (v, t, step) {
            (Value::Mapping(m), YamlNode::Map { entries, .. }, PathStep::Key(k)) => {
                v = m.get_mut(k.as_str())?;
                t = &mut entries.iter_mut().find(|(ek, _)| ek == k)?.1;
            }
            (Value::Sequence(s), YamlNode::Seq { items, .. }, PathStep::Index(i)) => {
                v = s.get_mut(*i)?;
                t = items.get_mut(*i)?;
            }
            _ => return None,
        }
    }
    Some((v, t))
}

fn parse_scalar_input(raw: &str, force_string: bool) -> Value {
    let trimmed = raw.trim();
    if force_string {
        return Value::String(raw.to_owned());
    }
    if trimmed.is_empty() || trimmed == "null" {
        return Value::Null;
    }
    if trimmed == "true" {
        return Value::Bool(true);
    }
    if trimmed == "false" {
        return Value::Bool(false);
    }
    if let Ok(num) = trimmed.parse::<i64>() {
        return Value::Number(num.into());
    }
    if trimmed.parse::<f64>().is_ok_and(f64::is_finite)
        && let Ok(Value::Number(num)) = serde_yaml::from_str::<Value>(trimmed)
    {
        return Value::Number(num);
    }
    Value::String(raw.to_owned())
}

fn default_value_for(kind: ValueKind) -> (Value, YamlNode) {
    match kind {
        ValueKind::String => (Value::String(String::new()), YamlNode::Text(String::new())),
        ValueKind::Number => (Value::Number(0.into()), YamlNode::Number("0".into())),
        ValueKind::Boolean => (Value::Bool(false), YamlNode::Bool(false)),
        ValueKind::Null => (Value::Null, YamlNode::Null),
        ValueKind::Array => (
            Value::Sequence(Vec::new()),
            YamlNode::Seq {
                items: Vec::new(),
                flow: true,
            },
        ),
        ValueKind::Object => (
            Value::Mapping(Mapping::new()),
            YamlNode::Map {
                entries: Vec::new(),
                flow: false,
            },
        ),
    }
}

fn set_flow_recursive(tree: &mut YamlNode, flow: bool) {
    match tree {
        YamlNode::Seq { items, flow: f } => {
            *f = flow;
            if flow {
                for item in items {
                    set_flow_recursive(item, true);
                }
            }
        }
        YamlNode::Map { entries, flow: f } => {
            *f = flow;
            if flow {
                for (_, v) in entries {
                    set_flow_recursive(v, true);
                }
            }
        }
        _ => {}
    }
}

/// Toggle a boolean value at any top-level or nested YAML `path`.
pub fn toggle_bool_patch(source: &str, path: &[PathStep]) -> Option<(Range<usize>, String)> {
    mutate_value(source, path, |val, tree| {
        let next = match val {
            Value::Bool(b) => !*b,
            Value::Null => true,
            _ => return false,
        };
        *val = Value::Bool(next);
        *tree = YamlNode::Bool(next);
        true
    })
}

/// Set a scalar (string/number/boolean/null) at `path`, preserving surrounding tree formatting.
pub fn set_scalar_patch(
    source: &str,
    path: &[PathStep],
    input: &str,
    force_string: bool,
) -> Option<(Range<usize>, String)> {
    if input.contains(['\r', '\n']) {
        return None;
    }
    mutate_value(source, path, |val, tree| {
        let next = parse_scalar_input(input, force_string);
        if next != *val {
            *tree = YamlNode::from_yaml(&next);
            *val = next;
        }
        true
    })
}

/// Rename the mapping entry addressed by `path` (supports both top-level and nested mappings).
pub fn rename_key_patch(
    source: &str,
    path: &[PathStep],
    new_key: &str,
) -> Option<(Range<usize>, String)> {
    let trimmed = new_key.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_control) {
        return None;
    }
    if let [PathStep::Key(top)] = path {
        return super::key_patch(source, top, Some(trimmed));
    }
    let (parent_path, PathStep::Key(old_key)) =
        (path.get(..path.len().checked_sub(1)?)?, path.last()?)
    else {
        return None;
    };
    if old_key == trimmed {
        return None;
    }
    mutate_value(source, parent_path, |val, tree| {
        let (Value::Mapping(m), YamlNode::Map { entries, .. }) = (val, tree) else {
            return false;
        };
        if m.contains_key(trimmed) {
            return false;
        }
        let mut new_map = Mapping::new();
        for (k, v) in m.iter() {
            let k_str = k.as_str().unwrap_or_default();
            if k_str == old_key {
                new_map.insert(Value::String(trimmed.to_owned()), v.clone());
            } else {
                new_map.insert(k.clone(), v.clone());
            }
        }
        for (ek, _) in entries.iter_mut() {
            if ek == old_key {
                *ek = trimmed.to_owned();
                break;
            }
        }
        *m = new_map;
        true
    })
}

/// Append either an explicitly entered scalar or a template item matching siblings in the array.
pub fn append_item_patch(
    source: &str,
    path: &[PathStep],
    input: Option<&str>,
) -> Option<(Range<usize>, String)> {
    if let Some(s) = input
        && s.contains(['\r', '\n'])
    {
        return None;
    }
    mutate_value(source, path, |val, tree| {
        let (Value::Sequence(items), YamlNode::Seq { items: nodes, flow }) = (val, tree) else {
            return false;
        };
        let (next_val, next_node) = if let Some(raw_input) = input {
            let trimmed = raw_input.trim();
            if trimmed.is_empty() {
                return false;
            }
            let v = parse_scalar_input(trimmed, false);
            let n = YamlNode::from_yaml(&v);
            (v, n)
        } else if let Some(Value::Mapping(template)) = items.last() {
            let mut blank_map = Mapping::new();
            let mut blank_entries = Vec::new();
            for (k, v) in template {
                let k_str = k.as_str().unwrap_or_default().to_owned();
                let (dv, dn) = match v {
                    Value::Bool(_) => (Value::Bool(false), YamlNode::Bool(false)),
                    Value::Number(_) => (Value::Number(0.into()), YamlNode::Number("0".into())),
                    _ => (Value::String(String::new()), YamlNode::Text(String::new())),
                };
                blank_map.insert(Value::String(k_str.clone()), dv);
                blank_entries.push((k_str, dn));
            }
            let template_flow = nodes.last().is_some_and(YamlNode::is_flow);
            (
                Value::Mapping(blank_map),
                YamlNode::Map {
                    entries: blank_entries,
                    flow: template_flow,
                },
            )
        } else {
            (Value::String(String::new()), YamlNode::Text(String::new()))
        };
        items.push(next_val);
        nodes.push(next_node);
        if *flow && nodes.iter().any(|n| !n.is_scalar() && !n.is_flow()) {
            *flow = false;
        }
        true
    })
}

/// Add a new property with `key` and default value for `kind` into root (`path == &[]`) or nested map.
pub fn add_key_patch(
    source: &str,
    path: &[PathStep],
    key: &str,
    kind: ValueKind,
) -> Option<(Range<usize>, String)> {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_control) {
        return None;
    }
    let (default_val, default_node) = default_value_for(kind);
    if path.is_empty() {
        let Some((body, _)) = bounds(source).ok()? else {
            let Header::Absent = header(source) else {
                return None;
            };
            let start = usize::from(source.starts_with('\u{feff}')) * '\u{feff}'.len_utf8();
            let val_s = serialize_value(&default_val, 2, false, Some(&default_node));
            let sep = if val_s.starts_with('\n') { "" } else { " " };
            return Some((
                start..start,
                format!("---\n{}:{sep}{val_s}\n---\n\n", format_key(trimmed)),
            ));
        };
        let raw = &source[body.clone()];
        let expected = mapping(raw)?;
        if expected.contains_key(trimmed) {
            return None;
        }
        let val_s = serialize_value(&default_val, 2, false, Some(&default_node));
        let sep = if val_s.starts_with('\n') { "" } else { " " };
        let replacement = format!("{}:{sep}{val_s}\n", format_key(trimmed));
        return Some((body.start + raw.len()..body.start + raw.len(), replacement));
    }

    mutate_value(source, path, |val, tree| {
        let (Value::Mapping(m), YamlNode::Map { entries, .. }) = (val, tree) else {
            return false;
        };
        if m.contains_key(trimmed) {
            return false;
        }
        m.insert(Value::String(trimmed.to_owned()), default_val);
        entries.push((trimmed.to_owned(), default_node));
        true
    })
}

/// Remove the key or array element addressed by `path`.
pub fn remove_path_patch(source: &str, path: &[PathStep]) -> Option<(Range<usize>, String)> {
    if let [PathStep::Key(top)] = path {
        return super::key_patch(source, top, None);
    }
    let parent_path = path.get(..path.len().checked_sub(1)?)?;
    let last = path.last()?;
    mutate_value(source, parent_path, |val, tree| match (val, tree, last) {
        (Value::Mapping(m), YamlNode::Map { entries, .. }, PathStep::Key(k)) => {
            if !m.contains_key(k.as_str()) {
                return false;
            }
            let mut next = Mapping::new();
            for (ek, ev) in m.iter() {
                if ek.as_str() != Some(k.as_str()) {
                    next.insert(ek.clone(), ev.clone());
                }
            }
            *m = next;
            entries.retain(|(ek, _)| ek != k);
            true
        }
        (Value::Sequence(s), YamlNode::Seq { items, .. }, PathStep::Index(i))
            if *i < s.len() && *i < items.len() =>
        {
            s.remove(*i);
            items.remove(*i);
            true
        }
        _ => false,
    })
}

/// Convert the value at `path` to `to`, keeping lossless semantics where possible.
pub fn convert_path_type_patch(
    source: &str,
    path: &[PathStep],
    to: ValueKind,
) -> Option<(Range<usize>, String)> {
    mutate_value(source, path, |val, tree| {
        if ValueKind::from_node(tree) == to {
            return false;
        }
        let next = convert_yaml_value(val, to);
        let next_tree = match (&next, &*tree) {
            (Value::Sequence(_), YamlNode::Map { flow, .. }) => {
                YamlNode::from_yaml_flow(&next, *flow)
            }
            (Value::Mapping(_), YamlNode::Seq { flow, .. }) => {
                YamlNode::from_yaml_flow(&next, *flow)
            }
            _ => YamlNode::from_yaml(&next),
        };
        *val = next;
        *tree = next_tree;
        true
    })
}

fn convert_yaml_value(val: &Value, to: ValueKind) -> Value {
    match to {
        ValueKind::String => match val {
            Value::Null => Value::String(String::new()),
            Value::Bool(b) => Value::String(b.to_string()),
            Value::Number(n) => Value::String(n.to_string()),
            Value::String(s) => Value::String(s.clone()),
            Value::Sequence(items) => Value::String(
                items
                    .iter()
                    .map(scalar)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Value::Mapping(m) => Value::String(
                m.iter()
                    .filter_map(|(k, v)| Some(format!("{}: {}", k.as_str()?, scalar(v))))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Value::Tagged(t) => convert_yaml_value(&t.value, to),
        },
        ValueKind::Number => match val {
            Value::Number(n) => Value::Number(n.clone()),
            Value::Bool(b) => Value::Number(i64::from(*b).into()),
            Value::String(s) => match parse_scalar_input(s, false) {
                Value::Number(n) => Value::Number(n),
                _ => Value::Number(0.into()),
            },
            _ => Value::Number(0.into()),
        },
        ValueKind::Boolean => match val {
            Value::Bool(b) => Value::Bool(*b),
            Value::Number(n) => Value::Bool(n.as_i64() != Some(0) && n.as_f64() != Some(0.0)),
            Value::String(s) => Value::Bool(matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes"
            )),
            _ => Value::Bool(false),
        },
        ValueKind::Null => Value::Null,
        ValueKind::Array => match val {
            Value::Sequence(items) => Value::Sequence(items.clone()),
            Value::Mapping(m) => Value::Sequence(m.values().cloned().collect()),
            Value::Null => Value::Sequence(Vec::new()),
            scalar_val => Value::Sequence(vec![scalar_val.clone()]),
        },
        ValueKind::Object => match val {
            Value::Mapping(m) => Value::Mapping(m.clone()),
            Value::Sequence(items) => {
                let mut m = Mapping::new();
                for (i, item) in items.iter().enumerate() {
                    m.insert(Value::String(format!("item_{}", i + 1)), item.clone());
                }
                Value::Mapping(m)
            }
            Value::Null => Value::Mapping(Mapping::new()),
            scalar_val => {
                let mut m = Mapping::new();
                m.insert(Value::String("value".into()), scalar_val.clone());
                Value::Mapping(m)
            }
        },
    }
}

/// Toggle any mapping or sequence at `path` between inline flow pills and expanded block tree.
pub fn toggle_collection_flow_patch(
    source: &str,
    path: &[PathStep],
) -> Option<(Range<usize>, String)> {
    let node = node_at_path(source, path)?;
    let next_flow = !node.is_flow();
    if node.is_scalar() {
        return None;
    }
    if !next_flow
        && (matches!(&node, YamlNode::Seq { items, .. } if items.is_empty())
            || matches!(&node, YamlNode::Map { entries, .. } if entries.is_empty()))
    {
        return None;
    }
    let [top @ PathStep::Key(_), tail @ ..] = path else {
        return None;
    };
    mutate_value(source, std::slice::from_ref(top), |value, tree| {
        if !next_flow && unfold_ancestors(tree, tail).is_none() {
            return false;
        }
        let Some((_, target)) = descend_mut(value, tree, tail) else {
            return false;
        };
        set_flow_recursive(target, next_flow);
        true
    })
}

fn unfold_ancestors(tree: &mut YamlNode, path: &[PathStep]) -> Option<()> {
    let Some((step, tail)) = path.split_first() else {
        return Some(());
    };
    let child = match (tree, step) {
        (YamlNode::Map { entries, flow }, PathStep::Key(key)) => {
            *flow = false;
            &mut entries.iter_mut().find(|(name, _)| name == key)?.1
        }
        (YamlNode::Seq { items, flow }, PathStep::Index(index)) => {
            *flow = false;
            items.get_mut(*index)?
        }
        _ => return None,
    };
    unfold_ancestors(child, tail)
}

/// Move a sibling key or sequence element at `path` by `delta` (`-1` up/prev, `+1` down/next).
pub fn move_path_patch(
    source: &str,
    path: &[PathStep],
    delta: isize,
) -> Option<(Range<usize>, String)> {
    if delta == 0 {
        return None;
    }
    if let [PathStep::Key(top)] = path {
        let Header::Valid { fields, .. } = header(source) else {
            return None;
        };
        let index = fields.iter().position(|f| f.name == *top)?;
        return super::move_patch(source, index, delta);
    }
    let parent_path = path.get(..path.len().checked_sub(1)?)?;
    let last = path.last()?;
    mutate_value(source, parent_path, |val, tree| match (val, tree, last) {
        (Value::Sequence(s), YamlNode::Seq { items, .. }, PathStep::Index(i)) => {
            let Some(target) = i.checked_add_signed(delta) else {
                return false;
            };
            if *i >= s.len() || target >= s.len() || *i == target {
                return false;
            }
            s.swap(*i, target);
            items.swap(*i, target);
            true
        }
        (Value::Mapping(m), YamlNode::Map { entries, .. }, PathStep::Key(k)) => {
            let Some(i) = entries.iter().position(|(ek, _)| ek == k) else {
                return false;
            };
            let Some(target) = i.checked_add_signed(delta) else {
                return false;
            };
            if target >= entries.len() || i == target {
                return false;
            }
            entries.swap(i, target);
            let mut pairs: Vec<(Value, Value)> =
                m.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
            if pairs.len() != entries.len() {
                return false;
            }
            pairs.swap(i, target);
            let mut next = Mapping::new();
            for (pk, pv) in pairs {
                next.insert(pk, pv);
            }
            *m = next;
            true
        }
        _ => false,
    })
}

/// Insert a blank sibling property or array item immediately before (`after == false`)
/// or after (`after == true`) the node addressed by `path`.
pub fn insert_sibling_patch(
    source: &str,
    path: &[PathStep],
    after: bool,
) -> Option<(Range<usize>, String)> {
    if let [PathStep::Key(top)] = path {
        let (body, _) = bounds(source).ok()??;
        let raw = &source[body.clone()];
        let map = mapping(raw)?;
        let original = map.get(top.as_str())?;
        let span = top_field_span(raw, top, original)?;
        let key = unique_key(|candidate| map.contains_key(candidate));
        let line = format!("{}: \"\"\n", format_key(&key));
        if !after {
            let pos = body.start + span.key.start;
            return Some((pos..pos, line));
        }
        let after_rel = raw[span.value.end..]
            .find('\n')
            .map_or(raw.len(), |i| span.value.end + i + 1);
        let pos = body.start + after_rel;
        let insert = if after_rel == raw.len() && !raw.ends_with('\n') {
            format!("\n{line}")
        } else {
            line
        };
        return Some((pos..pos, insert));
    }

    let parent_path = path.get(..path.len().checked_sub(1)?)?;
    let last = path.last()?;
    mutate_value(source, parent_path, |val, tree| match (val, tree, last) {
        (Value::Mapping(m), YamlNode::Map { entries, .. }, PathStep::Key(k)) => {
            let Some(i) = entries.iter().position(|(ek, _)| ek == k) else {
                return false;
            };
            let new_key = unique_key(|candidate| m.contains_key(candidate));
            let at = i + usize::from(after);
            let mut pairs: Vec<(Value, Value)> =
                m.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
            if pairs.len() != entries.len() || at > pairs.len() {
                return false;
            }
            pairs.insert(
                at,
                (Value::String(new_key.clone()), Value::String(String::new())),
            );
            entries.insert(at, (new_key, YamlNode::Text(String::new())));
            let mut next = Mapping::new();
            for (pk, pv) in pairs {
                next.insert(pk, pv);
            }
            *m = next;
            true
        }
        (Value::Sequence(s), YamlNode::Seq { items, flow }, PathStep::Index(i))
            if *i < s.len() && *i < items.len() =>
        {
            let at = *i + usize::from(after);
            let template = match items.get(*i) {
                Some(YamlNode::Map { .. }) => items.get(*i),
                _ => items.iter().find(|n| matches!(n, YamlNode::Map { .. })),
            };
            let (next_val, next_node) = if let Some(YamlNode::Map {
                entries: template_entries,
                flow: map_flow,
            }) = template
            {
                let mut map = Mapping::new();
                let mut entries = Vec::with_capacity(template_entries.len());
                for (tk, _) in template_entries {
                    map.insert(Value::String(tk.clone()), Value::String(String::new()));
                    entries.push((tk.clone(), YamlNode::Text(String::new())));
                }
                (
                    Value::Mapping(map),
                    YamlNode::Map {
                        entries,
                        flow: *map_flow,
                    },
                )
            } else {
                (Value::String(String::new()), YamlNode::Text(String::new()))
            };
            s.insert(at, next_val);
            items.insert(at, next_node);
            if *flow && items.iter().any(|n| !n.is_scalar() && !n.is_flow()) {
                *flow = false;
            }
            true
        }
        _ => false,
    })
}

fn unique_key(exists: impl Fn(&str) -> bool) -> String {
    if !exists("property") {
        return "property".to_owned();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("property_{n}");
        if !exists(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

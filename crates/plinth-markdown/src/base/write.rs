//! Visual filter model and surgical `.base` YAML patch writer.

mod column_size;

use serde_yaml::{Mapping, Value};

use super::PropRef;
use super::parse::{
    BaseError, BaseSpec, FilterNode, GroupRule, SortDir, SortRule, SummaryOp, ViewKind,
};

/// Boolean combinator joining a view's structured visual filter rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FilterCombinator {
    /// Every condition must hold (`and:`).
    #[default]
    All,
    /// At least one condition must hold (`or:`).
    Any,
}

/// Comparison operator selectable in the visual Filter popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterOp {
    /// Exact equality (`==` or `file.hasTag` when matching tags).
    Is,
    /// Inequality (`!=`).
    IsNot,
    /// Substring or list membership (`.contains(...)` or `file.hasTag(...)`).
    Contains,
    /// Negated substring or tag membership (`!.contains(...)` or `!file.hasTag(...)`).
    NotContains,
    /// Empty or missing value (`.isEmpty()`).
    IsEmpty,
    /// Non-empty value (`!.isEmpty()`).
    IsNotEmpty,
    /// Strictly greater than (`>`).
    Gt,
    /// Greater than or equal (`>=`).
    Gte,
    /// Strictly less than (`<`).
    Lt,
    /// Less than or equal (`<=`).
    Lte,
    /// Inside workspace folder (`file.inFolder(...)`).
    InFolder,
}

impl FilterOp {
    /// All visual filter operators in menu display order.
    pub const ALL: [Self; 11] = [
        Self::Is,
        Self::IsNot,
        Self::Contains,
        Self::NotContains,
        Self::IsEmpty,
        Self::IsNotEmpty,
        Self::Gt,
        Self::Gte,
        Self::Lt,
        Self::Lte,
        Self::InFolder,
    ];

    /// Whether this operator takes a right-hand comparison value.
    #[must_use]
    pub const fn needs_value(self) -> bool {
        !matches!(self, Self::IsEmpty | Self::IsNotEmpty)
    }
}

/// One row inside the visual Filter builder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterItem {
    /// Structured `<property> <op> [value]` clause editable with dropdowns and input field.
    Structured {
        /// Canonical property reference (for example `"status"`, `"file.folder"`, `"file.tags"`).
        property: String,
        /// Selected comparison operator.
        op: FilterOp,
        /// Unquoted comparison value (unused when `!op.needs_value()`).
        value: String,
    },
    /// Preserved raw expression string that uses syntax outside the structured builder.
    Raw(String),
}

/// Reversible visual representation of a view's `filters` block.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct VisualFilters {
    /// Whether all (`and`) or any (`or`) rules must hold.
    pub combinator: FilterCombinator,
    /// Ordered filter rows.
    pub items: Vec<FilterItem>,
}

impl VisualFilters {
    /// Parse an optional [`FilterNode`] into visual filter rows, preserving unsupported rules as
    /// [`FilterItem::Raw`].
    #[must_use]
    pub fn from_node(node: Option<&FilterNode>) -> Self {
        let Some(node) = node else {
            return Self::default();
        };
        match node {
            FilterNode::And(children) => Self {
                combinator: FilterCombinator::All,
                items: children.iter().map(node_to_item).collect(),
            },
            FilterNode::Or(children) => Self {
                combinator: FilterCombinator::Any,
                items: children.iter().map(node_to_item).collect(),
            },
            FilterNode::Not(_) | FilterNode::Expr(_) => Self {
                combinator: FilterCombinator::All,
                items: vec![node_to_item(node)],
            },
        }
    }

    /// Serialize visual filter rows back into a `.base` [`FilterNode`] (`None` when empty).
    #[must_use]
    pub fn to_node(&self) -> Option<FilterNode> {
        let mut nodes = Vec::new();
        for item in &self.items {
            match item {
                FilterItem::Structured {
                    property,
                    op,
                    value,
                } => {
                    let expr = format_structured_expr(property, *op, value);
                    if !expr.is_empty() {
                        nodes.push(FilterNode::Expr(expr));
                    }
                }
                FilterItem::Raw(raw) => {
                    let trimmed = raw.trim();
                    if !trimmed.is_empty() {
                        nodes.push(FilterNode::Expr(trimmed.to_owned()));
                    }
                }
            }
        }
        if nodes.is_empty() {
            return None;
        }
        Some(match self.combinator {
            FilterCombinator::All => FilterNode::And(nodes),
            FilterCombinator::Any => FilterNode::Or(nodes),
        })
    }
}

/// Surgical YAML update operations targeting a `.base` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BasePatchOp {
    /// Replace `views[view_index].sort` (removes `sort` when `sort` is empty).
    SetSort {
        /// Target view index in `views:`.
        view_index: usize,
        /// New sort rules.
        sort: Vec<SortRule>,
    },
    /// Set or clear `views[view_index].groupBy`.
    SetGroupBy {
        /// Target view index in `views:`.
        view_index: usize,
        /// New grouping rule (`None` clears `groupBy`).
        group_by: Option<GroupRule>,
    },
    /// Set or clear `views[view_index].summaries[prop_key]`.
    SetSummary {
        /// Target view index in `views:`.
        view_index: usize,
        /// Canonical property key.
        prop_key: String,
        /// Summary operation (`None` removes the summary for `prop_key`).
        op: Option<SummaryOp>,
    },
    /// Replace `views[view_index].order` column list.
    SetOrder {
        /// Target view index in `views:`.
        view_index: usize,
        /// Ordered property keys to show.
        order: Vec<String>,
    },
    /// Save a column width under `views[view_index].columnSize[prop_key]`.
    SetColumnSize {
        /// Target view index in `views:`.
        view_index: usize,
        /// Canonical property key.
        prop_key: String,
        /// Column width in logical pixels (clamped to `54..=480`).
        width: u32,
    },
    /// Set or clear `views[view_index].filters`.
    SetViewFilters {
        /// Target view index in `views:`.
        view_index: usize,
        /// New filter tree (`None` removes view-level `filters`).
        filters: Option<FilterNode>,
    },
    /// Change `views[view_index].type`.
    SetViewKind {
        /// Target view index in `views:`.
        view_index: usize,
        /// New view layout kind.
        kind: ViewKind,
    },
    /// Append a new view entry to `views:`.
    AddView {
        /// Layout kind for the new view.
        kind: ViewKind,
        /// Display name for the new view tab.
        name: String,
        /// Initial ordered property list.
        order: Vec<String>,
    },
    /// Duplicate `views[view_index]` right after itself with `new_name`.
    DuplicateView {
        /// Index of the source view to clone.
        view_index: usize,
        /// Name assigned to the cloned view.
        new_name: String,
    },
    /// Delete `views[view_index]` (no-op when only one view remains).
    DeleteView {
        /// Index of the view to delete.
        view_index: usize,
    },
}

/// Apply `op` to a `.base` YAML string and validate the resulting document via [`BaseSpec::parse`].
///
/// Leading `#` comment lines before the YAML mapping are preserved verbatim.
/// Column resizing edits the source in place and refuses ambiguous changes.
///
/// # Errors
///
/// Returns [`BaseError`] if `source` is not valid `.base` YAML or the target view index is missing.
pub fn patch_base_yaml(source: &str, op: BasePatchOp) -> Result<String, BaseError> {
    let had_doc_marker = source.trim_start().starts_with("---");
    let (leading_comments, yaml_body) = split_leading_comments(source);
    let mut root_val: Value = if yaml_body.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        let parsed: Value =
            serde_yaml::from_str(yaml_body).map_err(|e| BaseError::new(e.to_string()))?;
        match parsed {
            Value::Null => Value::Mapping(Mapping::new()),
            Value::Mapping(_) => parsed,
            _ => return Err(BaseError::new("Base file root must be a YAML mapping")),
        }
    };

    let root = root_val
        .as_mapping_mut()
        .ok_or_else(|| BaseError::new("Base file root must be a YAML mapping"))?;

    ensure_views_sequence(root)?;
    let views = root
        .get_mut(Value::String("views".to_owned()))
        .and_then(Value::as_sequence_mut)
        .ok_or_else(|| BaseError::new("views must be a list"))?;

    match op {
        BasePatchOp::SetSort { view_index, sort } => {
            let view = view_mapping_mut(views, view_index)?;
            let key = Value::String("sort".to_owned());
            if sort.is_empty() {
                view.remove(&key);
            } else {
                let seq = sort
                    .into_iter()
                    .map(|rule| {
                        let mut m = Mapping::new();
                        m.insert(
                            Value::String("property".into()),
                            Value::String(rule.property),
                        );
                        m.insert(
                            Value::String("direction".into()),
                            Value::String(match rule.direction {
                                SortDir::Asc => "ASC".to_owned(),
                                SortDir::Desc => "DESC".to_owned(),
                            }),
                        );
                        Value::Mapping(m)
                    })
                    .collect();
                view.insert(key, Value::Sequence(seq));
            }
        }
        BasePatchOp::SetGroupBy {
            view_index,
            group_by,
        } => {
            let view = view_mapping_mut(views, view_index)?;
            let key = Value::String("groupBy".to_owned());
            match group_by {
                None => {
                    view.remove(&key);
                }
                Some(rule) => {
                    let mut m = Mapping::new();
                    m.insert(
                        Value::String("property".into()),
                        Value::String(rule.property),
                    );
                    m.insert(
                        Value::String("direction".into()),
                        Value::String(match rule.direction {
                            SortDir::Asc => "ASC".to_owned(),
                            SortDir::Desc => "DESC".to_owned(),
                        }),
                    );
                    view.insert(key, Value::Mapping(m));
                }
            }
        }
        BasePatchOp::SetSummary {
            view_index,
            prop_key,
            op,
        } => {
            let view = view_mapping_mut(views, view_index)?;
            let key = Value::String("summaries".to_owned());
            let canonical = PropRef::parse(&prop_key).canonical_key();
            if let Some(summary_op) = op {
                let summaries_val = view
                    .entry(key.clone())
                    .or_insert_with(|| Value::Mapping(Mapping::new()));
                if !summaries_val.is_mapping() {
                    *summaries_val = Value::Mapping(Mapping::new());
                }
                if let Some(map) = summaries_val.as_mapping_mut() {
                    map.insert(
                        Value::String(canonical),
                        Value::String(summary_op.as_str().to_owned()),
                    );
                }
            } else if let Some(Value::Mapping(map)) = view.get_mut(&key) {
                map.remove(Value::String(canonical));
                if let PropRef::Note(note_key) = PropRef::parse(&prop_key) {
                    map.remove(Value::String(format!("note.{note_key}")));
                }
                if map.is_empty() {
                    view.remove(&key);
                }
            }
        }
        BasePatchOp::SetOrder { view_index, order } => {
            let view = view_mapping_mut(views, view_index)?;
            let key = Value::String("order".to_owned());
            if order.is_empty() {
                view.remove(&key);
            } else {
                let seq = order.into_iter().map(Value::String).collect();
                view.insert(key, Value::Sequence(seq));
            }
        }
        BasePatchOp::SetColumnSize {
            view_index,
            prop_key,
            width,
        } => {
            let view = view_mapping_mut(views, view_index)?;
            let columns = view
                .entry(Value::String("columnSize".to_owned()))
                .or_insert_with(|| Value::Mapping(Mapping::new()))
                .as_mapping_mut()
                .ok_or_else(|| BaseError::new("columnSize must be a mapping"))?;
            let canonical = PropRef::parse(&prop_key).canonical_key();
            let width = width.clamp(54, 480);
            // A note property can be written as either `name` or `note.name`.
            let mut aliases = columns
                .keys()
                .filter_map(Value::as_str)
                .filter(|k| PropRef::parse(k).canonical_key() == canonical);
            let key = aliases.next().unwrap_or(&canonical).to_owned();
            if aliases.next().is_some() {
                return Err(BaseError::new("Ambiguous column size"));
            }
            columns.insert(Value::String(key), Value::from(width));
            return column_size::patch(source, &root_val, view_index, &canonical, width);
        }
        BasePatchOp::SetViewFilters {
            view_index,
            filters,
        } => {
            let view = view_mapping_mut(views, view_index)?;
            let key = Value::String("filters".to_owned());
            match filters {
                None => {
                    view.remove(&key);
                }
                Some(node) => {
                    view.insert(key, filter_node_to_yaml(&node));
                }
            }
        }
        BasePatchOp::SetViewKind { view_index, kind } => {
            let view = view_mapping_mut(views, view_index)?;
            view.insert(
                Value::String("type".to_owned()),
                Value::String(view_kind_str(kind).to_owned()),
            );
        }
        BasePatchOp::AddView { kind, name, order } => {
            let mut m = Mapping::new();
            m.insert(
                Value::String("type".to_owned()),
                Value::String(view_kind_str(kind).to_owned()),
            );
            m.insert(Value::String("name".to_owned()), Value::String(name));
            if !order.is_empty() {
                m.insert(
                    Value::String("order".to_owned()),
                    Value::Sequence(order.into_iter().map(Value::String).collect()),
                );
            }
            views.push(Value::Mapping(m));
        }
        BasePatchOp::DuplicateView {
            view_index,
            new_name,
        } => {
            let cloned = views
                .get(view_index)
                .cloned()
                .ok_or_else(|| BaseError::new(format!("view #{view_index} does not exist")))?;
            let mut cloned_map = match cloned {
                Value::Mapping(m) => m,
                _ => {
                    return Err(BaseError::new(format!(
                        "view #{view_index} must be a YAML mapping"
                    )));
                }
            };
            cloned_map.insert(Value::String("name".to_owned()), Value::String(new_name));
            views.insert(view_index + 1, Value::Mapping(cloned_map));
        }
        BasePatchOp::DeleteView { view_index } => {
            if views.len() <= 1 {
                return Err(BaseError::new("Cannot delete the last view"));
            }
            if view_index >= views.len() {
                return Err(BaseError::new(format!("view #{view_index} does not exist")));
            }
            views.remove(view_index);
        }
    }

    let serialized = serde_yaml::to_string(&root_val).map_err(|e| BaseError::new(e.to_string()))?;
    let body = if had_doc_marker {
        serialized
    } else {
        serialized
            .strip_prefix("---\n")
            .unwrap_or(&serialized)
            .to_owned()
    };

    let mut out = String::with_capacity(leading_comments.len() + body.len());
    out.push_str(leading_comments);
    out.push_str(&body);
    let _ = BaseSpec::parse(&out)?;
    Ok(out)
}

fn split_leading_comments(src: &str) -> (&str, &str) {
    let mut offset = 0;
    while let Some(line_end) = src[offset..].find('\n') {
        let line = &src[offset..offset + line_end];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            offset += line_end + 1;
        } else {
            break;
        }
    }
    (&src[..offset], &src[offset..])
}

fn ensure_views_sequence(root: &mut Mapping) -> Result<(), BaseError> {
    let key = Value::String("views".to_owned());
    match root.get(&key) {
        None | Some(Value::Null) => {
            let mut default_view = Mapping::new();
            default_view.insert(Value::String("type".into()), Value::String("table".into()));
            default_view.insert(
                Value::String("name".into()),
                Value::String(ViewKind::Table.default_name().to_owned()),
            );
            root.insert(key, Value::Sequence(vec![Value::Mapping(default_view)]));
            Ok(())
        }
        Some(Value::Sequence(seq)) if !seq.is_empty() => Ok(()),
        Some(Value::Sequence(_)) => {
            let mut default_view = Mapping::new();
            default_view.insert(Value::String("type".into()), Value::String("table".into()));
            default_view.insert(
                Value::String("name".into()),
                Value::String(ViewKind::Table.default_name().to_owned()),
            );
            root.insert(key, Value::Sequence(vec![Value::Mapping(default_view)]));
            Ok(())
        }
        Some(_) => Err(BaseError::new("views must be a list")),
    }
}

fn view_mapping_mut(views: &mut [Value], index: usize) -> Result<&mut Mapping, BaseError> {
    let val = views
        .get_mut(index)
        .ok_or_else(|| BaseError::new(format!("view #{index} does not exist")))?;
    val.as_mapping_mut()
        .ok_or_else(|| BaseError::new(format!("view #{index} must be a YAML mapping")))
}

fn view_kind_str(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::Table => "table",
        ViewKind::Cards => "cards",
        ViewKind::List => "list",
    }
}

fn filter_node_to_yaml(node: &FilterNode) -> Value {
    match node {
        FilterNode::Expr(expr) => Value::String(expr.clone()),
        FilterNode::And(children) => {
            let mut map = Mapping::new();
            map.insert(
                Value::String("and".to_owned()),
                Value::Sequence(children.iter().map(filter_node_to_yaml).collect()),
            );
            Value::Mapping(map)
        }
        FilterNode::Or(children) => {
            let mut map = Mapping::new();
            map.insert(
                Value::String("or".to_owned()),
                Value::Sequence(children.iter().map(filter_node_to_yaml).collect()),
            );
            Value::Mapping(map)
        }
        FilterNode::Not(children) => {
            let mut map = Mapping::new();
            map.insert(
                Value::String("not".to_owned()),
                Value::Sequence(children.iter().map(filter_node_to_yaml).collect()),
            );
            Value::Mapping(map)
        }
    }
}

fn node_to_item(node: &FilterNode) -> FilterItem {
    match node {
        FilterNode::Expr(raw) => parse_expr_to_item(raw),
        _ => FilterItem::Raw(node_to_expr_fallback(node)),
    }
}

fn node_to_expr_fallback(node: &FilterNode) -> String {
    match node {
        FilterNode::Expr(s) => s.trim().to_owned(),
        FilterNode::And(children) => children
            .iter()
            .map(node_to_expr_fallback)
            .collect::<Vec<_>>()
            .join(" && "),
        FilterNode::Or(children) => {
            let joined = children
                .iter()
                .map(node_to_expr_fallback)
                .collect::<Vec<_>>()
                .join(" || ");
            format!("({joined})")
        }
        FilterNode::Not(children) => {
            if children.len() == 1 {
                format!("!({})", node_to_expr_fallback(&children[0]))
            } else {
                let joined = children
                    .iter()
                    .map(node_to_expr_fallback)
                    .collect::<Vec<_>>()
                    .join(" || ");
                format!("!({joined})")
            }
        }
    }
}

fn parse_expr_to_item(raw: &str) -> FilterItem {
    let trimmed = raw.trim();
    if let Some(arg) = parse_call_arg(trimmed, "file.inFolder") {
        return FilterItem::Structured {
            property: "file.folder".to_owned(),
            op: FilterOp::InFolder,
            value: arg,
        };
    }
    if let Some(rest) = trimmed.strip_prefix('!') {
        let rest = rest.trim_start();
        if let Some(arg) = parse_call_arg(rest, "file.hasTag") {
            return FilterItem::Structured {
                property: "file.tags".to_owned(),
                op: FilterOp::NotContains,
                value: arg,
            };
        }
        if let Some((recv, arg)) = parse_method_call(rest, "contains")
            && let Some(prop) = canonical_simple_prop(recv)
        {
            return FilterItem::Structured {
                property: prop,
                op: FilterOp::NotContains,
                value: arg,
            };
        }
        if let Some((recv, arg)) = parse_method_call(rest, "isEmpty")
            && arg.is_empty()
            && let Some(prop) = canonical_simple_prop(recv)
        {
            return FilterItem::Structured {
                property: prop,
                op: FilterOp::IsNotEmpty,
                value: String::new(),
            };
        }
    }
    if let Some(arg) = parse_call_arg(trimmed, "file.hasTag") {
        return FilterItem::Structured {
            property: "file.tags".to_owned(),
            op: FilterOp::Contains,
            value: arg,
        };
    }
    if let Some((recv, arg)) = parse_method_call(trimmed, "contains")
        && let Some(prop) = canonical_simple_prop(recv)
    {
        return FilterItem::Structured {
            property: prop,
            op: FilterOp::Contains,
            value: arg,
        };
    }
    if let Some((recv, arg)) = parse_method_call(trimmed, "isEmpty")
        && arg.is_empty()
        && let Some(prop) = canonical_simple_prop(recv)
    {
        return FilterItem::Structured {
            property: prop,
            op: FilterOp::IsEmpty,
            value: String::new(),
        };
    }

    if let Some((lhs, op, rhs)) = split_top_level_cmp(trimmed)
        && let Some(prop) = canonical_simple_prop(lhs)
        && let Some(value) = parse_simple_literal(rhs)
    {
        return FilterItem::Structured {
            property: prop,
            op,
            value,
        };
    }

    FilterItem::Raw(trimmed.to_owned())
}

fn canonical_simple_prop(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let valid_ident = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
    };
    if let Some((prefix, rest)) = trimmed.split_once('.') {
        if matches!(prefix, "file" | "note" | "formula") && valid_ident(rest) {
            Some(PropRef::parse(trimmed).canonical_key())
        } else {
            None
        }
    } else if valid_ident(trimmed) && !matches!(trimmed, "true" | "false" | "null") {
        Some(PropRef::parse(trimmed).canonical_key())
    } else {
        None
    }
}

fn parse_call_arg(expr: &str, fn_name: &str) -> Option<String> {
    let rest = expr.strip_prefix(fn_name)?.trim_start();
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?.trim();
    if inner.contains(',') {
        return None;
    }
    parse_simple_literal(inner)
}

fn parse_method_call<'a>(expr: &'a str, method: &str) -> Option<(&'a str, String)> {
    let needle = format!(".{method}(");
    let idx = expr.rfind(&needle)?;
    let recv = expr[..idx].trim();
    let after = &expr[idx + needle.len()..];
    let inner = after.strip_suffix(')')?.trim();
    if inner.is_empty() {
        return Some((recv, String::new()));
    }
    if inner.contains(',') {
        return None;
    }
    let arg = parse_simple_literal(inner)?;
    Some((recv, arg))
}

fn split_top_level_cmp(expr: &str) -> Option<(&str, FilterOp, &str)> {
    let bytes = expr.as_bytes();
    let mut quote: Option<u8> = None;
    let mut depth = 0_usize;
    let mut found: Option<(usize, usize, FilterOp)> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'&' if depth == 0 && bytes.get(i + 1) == Some(&b'&') => return None,
            b'|' if depth == 0 && bytes.get(i + 1) == Some(&b'|') => return None,
            _ if depth == 0 => {
                let two = bytes.get(i..i + 2);
                let matched = match two {
                    Some(b"==") => Some((2, FilterOp::Is)),
                    Some(b"!=") => Some((2, FilterOp::IsNot)),
                    Some(b">=") => Some((2, FilterOp::Gte)),
                    Some(b"<=") => Some((2, FilterOp::Lte)),
                    _ => match b {
                        b'>' => Some((1, FilterOp::Gt)),
                        b'<' => Some((1, FilterOp::Lt)),
                        _ => None,
                    },
                };
                if let Some((len, op)) = matched {
                    if found.is_some() {
                        return None;
                    }
                    found = Some((i, len, op));
                    i += len;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let (pos, len, op) = found?;
    Some((expr[..pos].trim(), op, expr[pos + len..].trim()))
}

fn parse_simple_literal(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        return Some(t[1..t.len() - 1].replace("\\\"", "\""));
    }
    if t == "true" || t == "false" || t.parse::<f64>().is_ok() {
        return Some(t.to_owned());
    }
    None
}

fn format_structured_expr(property: &str, op: FilterOp, value: &str) -> String {
    let prop = PropRef::parse(property).canonical_key();
    let trimmed = value.trim();
    if op.needs_value() && trimmed.is_empty() && !matches!(op, FilterOp::InFolder) {
        return String::new();
    }
    if prop == "file.tags" && matches!(op, FilterOp::Contains | FilterOp::NotContains) {
        let q = quote_str(trimmed);
        return if op == FilterOp::NotContains {
            format!("!file.hasTag({q})")
        } else {
            format!("file.hasTag({q})")
        };
    }
    match op {
        FilterOp::InFolder => format!("file.inFolder({})", quote_str(trimmed)),
        FilterOp::Is => format!("{prop} == {}", format_literal(trimmed)),
        FilterOp::IsNot => format!("{prop} != {}", format_literal(trimmed)),
        FilterOp::Contains => format!("{prop}.contains({})", quote_str(trimmed)),
        FilterOp::NotContains => format!("!{prop}.contains({})", quote_str(trimmed)),
        FilterOp::IsEmpty => format!("{prop}.isEmpty()"),
        FilterOp::IsNotEmpty => format!("!{prop}.isEmpty()"),
        FilterOp::Gt => format!("{prop} > {}", format_literal(trimmed)),
        FilterOp::Gte => format!("{prop} >= {}", format_literal(trimmed)),
        FilterOp::Lt => format!("{prop} < {}", format_literal(trimmed)),
        FilterOp::Lte => format!("{prop} <= {}", format_literal(trimmed)),
    }
}

fn quote_str(val: &str) -> String {
    let escaped = val.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn format_literal(val: &str) -> String {
    if matches!(val, "true" | "false" | "null") || val.parse::<f64>().is_ok() {
        val.to_owned()
    } else {
        quote_str(val)
    }
}

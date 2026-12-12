//! YAML schema parser for `.base` files.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use serde_yaml::Value;

use super::PropRef;

/// Return whether `path` has a `.base` extension.
#[must_use]
pub fn is_base(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("base"))
}

/// Error returned when parsing an invalid `.base` YAML definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseError {
    /// Human-readable reason for display in the Base view error banner.
    pub message: String,
}

impl BaseError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for BaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BaseError {}

/// Recursive filter expression tree (`and`, `or`, `not`, or expression string).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilterNode {
    /// All child filters must hold.
    And(Vec<FilterNode>),
    /// At least one child filter must hold.
    Or(Vec<FilterNode>),
    /// None of the child filters may hold.
    Not(Vec<FilterNode>),
    /// Single filter expression string.
    Expr(String),
}

/// Sort direction in a Base view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortDir {
    /// Ascending order (`ASC`).
    Asc,
    /// Descending order (`DESC`).
    Desc,
}

/// One sort clause (`property` + `direction`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortRule {
    /// Target property reference string (for example `"rating"` or `"file.mtime"`).
    pub property: String,
    /// Sort direction.
    pub direction: SortDir,
}

/// Grouping configuration (`groupBy`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupRule {
    /// Target property reference string.
    pub property: String,
    /// Group header ordering.
    pub direction: SortDir,
}

/// Display metadata configured under top-level `properties:`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PropertyMeta {
    /// Optional human-readable column title (`displayName`).
    pub display_name: Option<String>,
}

/// Built-in column summary aggregation functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SummaryOp {
    /// Total row count.
    Count,
    /// Rows where the value is empty.
    Empty,
    /// Rows where the value is non-empty.
    Filled,
    /// Number of distinct non-empty values.
    Unique,
    /// Numeric sum.
    Sum,
    /// Numeric arithmetic mean.
    Average,
    /// Minimum numeric value.
    Min,
    /// Maximum numeric value.
    Max,
    /// Median numeric value.
    Median,
    /// Difference between maximum and minimum numeric values.
    Range,
    /// Count of checked (`true`) booleans.
    Checked,
    /// Count of unchecked (`false` / empty) booleans.
    Unchecked,
}

impl SummaryOp {
    /// All summary operations in menu order.
    pub const ALL: [Self; 12] = [
        Self::Count,
        Self::Empty,
        Self::Filled,
        Self::Unique,
        Self::Sum,
        Self::Average,
        Self::Min,
        Self::Max,
        Self::Median,
        Self::Range,
        Self::Checked,
        Self::Unchecked,
    ];

    /// Canonical YAML name.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Count => "Count",
            Self::Empty => "Empty",
            Self::Filled => "Filled",
            Self::Unique => "Unique",
            Self::Sum => "Sum",
            Self::Average => "Average",
            Self::Min => "Min",
            Self::Max => "Max",
            Self::Median => "Median",
            Self::Range => "Range",
            Self::Checked => "Checked",
            Self::Unchecked => "Unchecked",
        }
    }

    /// Parse a case-insensitive summary name from YAML.
    #[must_use]
    pub fn from_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "count" => Some(Self::Count),
            "empty" => Some(Self::Empty),
            "filled" => Some(Self::Filled),
            "unique" => Some(Self::Unique),
            "sum" => Some(Self::Sum),
            "average" | "avg" => Some(Self::Average),
            "min" => Some(Self::Min),
            "max" => Some(Self::Max),
            "median" => Some(Self::Median),
            "range" => Some(Self::Range),
            "checked" => Some(Self::Checked),
            "unchecked" => Some(Self::Unchecked),
            _ => None,
        }
    }
}

/// Visual layout mode of a Base view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewKind {
    /// Spreadsheet-like table view.
    Table,
    /// Gallery card grid view (with optional cover images).
    Cards,
    /// Compact bullet list view.
    List,
}

impl ViewKind {
    /// Default view tab label when `name` is omitted.
    #[must_use]
    pub fn default_name(self) -> &'static str {
        match self {
            Self::Table => "Table",
            Self::Cards => "Cards",
            Self::List => "List",
        }
    }
}

/// One configured view inside a `.base` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewSpec {
    /// Layout mode (`table`, `cards`, `list`).
    pub kind: ViewKind,
    /// Tab title shown in the view switcher.
    pub name: String,
    /// Ordered list of property keys to display.
    pub order: Vec<String>,
    /// Default sorting rules.
    pub sort: Vec<SortRule>,
    /// Optional grouping rule.
    pub group_by: Option<GroupRule>,
    /// View-local filters combined with global filters.
    pub filters: Option<FilterNode>,
    /// Per-column summary overrides for this view.
    pub summaries: BTreeMap<String, SummaryOp>,
    /// Optional maximum row count.
    pub limit: Option<usize>,
    /// Cover image property key (for `cards` views).
    pub image: Option<String>,
    /// Target card width in logical pixels (for `cards` views).
    pub card_size: Option<u32>,
    /// Saved column width overrides keyed by canonical property key.
    pub column_sizes: BTreeMap<String, u32>,
}

/// Parsed `.base` specification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseSpec {
    /// Global filter applied to every view.
    pub filters: Option<FilterNode>,
    /// Named formula expressions (`formula.<name>`).
    pub formulas: BTreeMap<String, String>,
    /// Column display metadata keyed by canonical property key.
    pub properties: BTreeMap<String, PropertyMeta>,
    /// Global default summaries keyed by canonical property key.
    pub summaries: BTreeMap<String, SummaryOp>,
    /// Configured views (guaranteed non-empty after [`BaseSpec::parse`]).
    pub views: Vec<ViewSpec>,
}

impl BaseSpec {
    /// Parse a `.base` YAML document.
    ///
    /// # Errors
    ///
    /// Returns [`BaseError`] when the document is not valid YAML, is not a mapping, or contains
    /// malformed `filters` / `views` blocks.
    pub fn parse(yaml_src: &str) -> Result<Self, BaseError> {
        let value: Value = if yaml_src.trim().is_empty() {
            Value::Null
        } else {
            serde_yaml::from_str(yaml_src).map_err(|e| BaseError::new(e.to_string()))?
        };

        if matches!(value, Value::Null) {
            return Ok(Self::default_empty());
        }
        let Value::Mapping(root) = value else {
            return Err(BaseError::new("Base file root must be a YAML mapping"));
        };

        let filters = match map_get(&root, "filters") {
            Some(v) => Some(parse_filter_node(v, "top-level filters")?),
            None => None,
        };
        let formulas = parse_formulas(map_get(&root, "formulas"))?;
        let properties = parse_properties(map_get(&root, "properties"))?;
        let summaries = parse_summaries(map_get(&root, "summaries"))?;
        let views = parse_views(map_get(&root, "views"))?;

        Ok(Self {
            filters,
            formulas,
            properties,
            summaries,
            views,
        })
    }

    /// Look up the configured `displayName` for `prop`, normalizing `note.<key>` and `<key>`.
    #[must_use]
    pub fn property_display_name(&self, prop: &PropRef) -> Option<&str> {
        let canonical = prop.canonical_key();
        if let Some(name) = self
            .properties
            .get(&canonical)
            .and_then(|meta| meta.display_name.as_deref())
        {
            return Some(name);
        }
        if let PropRef::Note(key) = prop {
            let prefixed = format!("note.{key}");
            if let Some(name) = self
                .properties
                .get(&prefixed)
                .and_then(|meta| meta.display_name.as_deref())
            {
                return Some(name);
            }
        }
        None
    }

    /// Resolve a view index by optional case-insensitive view name (falling back to `0`).
    #[must_use]
    pub fn resolve_view_index(&self, name: Option<&str>) -> usize {
        let Some(target) = name.map(str::trim).filter(|s| !s.is_empty()) else {
            return 0;
        };
        self.views
            .iter()
            .position(|v| v.name.eq_ignore_ascii_case(target))
            .unwrap_or(0)
    }

    fn default_empty() -> Self {
        Self {
            filters: None,
            formulas: BTreeMap::new(),
            properties: BTreeMap::new(),
            summaries: BTreeMap::new(),
            views: vec![ViewSpec {
                kind: ViewKind::Table,
                name: ViewKind::Table.default_name().to_owned(),
                order: Vec::new(),
                sort: Vec::new(),
                group_by: None,
                filters: None,
                summaries: BTreeMap::new(),
                limit: None,
                image: None,
                card_size: None,
                column_sizes: BTreeMap::new(),
            }],
        }
    }
}

/// Parse a Markdown link or wiki embed URL targeting a `.base` file (`file.base` or
/// `file.base#ViewName`).
///
/// Returns `(target_path, optional_view_name)` when the URL points to a `.base` file.
#[must_use]
pub fn parse_base_embed_url(raw: &str) -> Option<(String, Option<String>)> {
    let trimmed = raw
        .strip_prefix(crate::note_links::WIKI_TARGET)
        .unwrap_or(raw)
        .trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_alias = trimmed.split('|').next().unwrap_or(trimmed).trim();
    let (raw_path, raw_view) = match without_alias.split_once('#') {
        Some((p, v)) => (p, Some(v)),
        None => (without_alias, None),
    };
    let path = percent_decode(raw_path.trim());
    if path.is_empty() || !is_base(Path::new(&path)) {
        return None;
    }
    let view = raw_view
        .map(|v| percent_decode(v.trim()))
        .filter(|v| !v.is_empty());
    Some((path, view))
}

fn percent_decode(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_owned();
    }
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_owned())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn map_get<'a>(map: &'a serde_yaml::Mapping, key: &str) -> Option<&'a Value> {
    map.get(Value::String(key.to_owned()))
}

fn scalar_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn parse_filter_node(val: &Value, context: &str) -> Result<FilterNode, BaseError> {
    match val {
        Value::String(expr) => Ok(FilterNode::Expr(expr.clone())),
        Value::Mapping(map) => {
            if map.is_empty() {
                return Err(BaseError::new(format!(
                    "Invalid {context}: mapping cannot be empty"
                )));
            }
            let mut branches = Vec::new();
            for (k, v) in map {
                let Some(key) = k.as_str() else {
                    return Err(BaseError::new(format!(
                        "Invalid {context}: filter keys must be strings"
                    )));
                };
                match key {
                    "and" | "or" | "not" => {
                        let children = match v {
                            Value::Sequence(items) => items
                                .iter()
                                .map(|item| parse_filter_node(item, context))
                                .collect::<Result<Vec<_>, _>>()?,
                            Value::String(_) | Value::Mapping(_) if key == "not" => {
                                vec![parse_filter_node(v, context)?]
                            }
                            _ => {
                                return Err(BaseError::new(format!(
                                    "Invalid {context}: \"{key}\" must contain a list of filters"
                                )));
                            }
                        };
                        let node = match key {
                            "and" => FilterNode::And(children),
                            "or" => FilterNode::Or(children),
                            "not" => FilterNode::Not(children),
                            _ => unreachable!(),
                        };
                        branches.push(node);
                    }
                    other => {
                        return Err(BaseError::new(format!(
                            "Invalid {context}: unsupported key \"{other}\" (filters may only contain \"and\", \"or\", or \"not\")"
                        )));
                    }
                }
            }
            if branches.len() == 1 {
                Ok(branches.into_iter().next().unwrap())
            } else {
                Ok(FilterNode::And(branches))
            }
        }
        Value::Sequence(_) => Err(BaseError::new(format!(
            "Invalid {context}: filters must be a mapping with \"and\", \"or\", or \"not\" keys"
        ))),
        _ => Err(BaseError::new(format!(
            "Invalid {context}: expected a filter mapping or expression string"
        ))),
    }
}

fn parse_formulas(val: Option<&Value>) -> Result<BTreeMap<String, String>, BaseError> {
    let mut out = BTreeMap::new();
    let Some(val) = val else {
        return Ok(out);
    };
    let Value::Mapping(map) = val else {
        return Err(BaseError::new("formulas must be a mapping"));
    };
    for (k, v) in map {
        let Some(name) = k.as_str() else {
            return Err(BaseError::new("formula names must be strings"));
        };
        let Some(expr) = scalar_string(v) else {
            return Err(BaseError::new(format!(
                "formula \"{name}\" must be a string expression"
            )));
        };
        out.insert(name.to_owned(), expr);
    }
    Ok(out)
}

fn parse_properties(val: Option<&Value>) -> Result<BTreeMap<String, PropertyMeta>, BaseError> {
    let mut out = BTreeMap::new();
    let Some(val) = val else {
        return Ok(out);
    };
    let Value::Mapping(map) = val else {
        return Err(BaseError::new("properties must be a mapping"));
    };
    for (k, v) in map {
        let Some(raw_key) = k.as_str() else {
            continue;
        };
        let canonical = PropRef::parse(raw_key).canonical_key();
        let display_name = match v {
            Value::Mapping(meta) => map_get(meta, "displayName").and_then(scalar_string),
            _ => None,
        };
        out.insert(canonical, PropertyMeta { display_name });
    }
    Ok(out)
}

fn parse_summaries(val: Option<&Value>) -> Result<BTreeMap<String, SummaryOp>, BaseError> {
    let mut out = BTreeMap::new();
    let Some(val) = val else {
        return Ok(out);
    };
    let Value::Mapping(map) = val else {
        return Err(BaseError::new("summaries must be a mapping"));
    };
    for (k, v) in map {
        let Some(raw_key) = k.as_str() else {
            continue;
        };
        let Some(op_name) = scalar_string(v) else {
            continue;
        };
        if let Some(op) = SummaryOp::from_name(&op_name) {
            let canonical = PropRef::parse(raw_key).canonical_key();
            out.insert(canonical, op);
        }
    }
    Ok(out)
}

fn parse_views(val: Option<&Value>) -> Result<Vec<ViewSpec>, BaseError> {
    let Some(val) = val else {
        return Ok(BaseSpec::default_empty().views);
    };
    let Value::Sequence(items) = val else {
        return Err(BaseError::new("views must be a list"));
    };
    if items.is_empty() {
        return Ok(BaseSpec::default_empty().views);
    }
    let mut out = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let Value::Mapping(map) = item else {
            return Err(BaseError::new(format!(
                "view #{idx} must be a YAML mapping"
            )));
        };
        let kind = match map_get(map, "type")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("cards" | "card" | "gallery") => ViewKind::Cards,
            Some("list") => ViewKind::List,
            _ => ViewKind::Table,
        };
        let name = map_get(map, "name")
            .and_then(scalar_string)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| kind.default_name().to_owned());

        let order = match map_get(map, "order") {
            Some(Value::Sequence(seq)) => seq.iter().filter_map(scalar_string).collect(),
            _ => Vec::new(),
        };

        let sort = match map_get(map, "sort") {
            Some(Value::Sequence(seq)) => seq.iter().filter_map(parse_sort_rule).collect(),
            _ => Vec::new(),
        };

        let group_by = map_get(map, "groupBy").and_then(parse_group_rule);
        let filters = match map_get(map, "filters") {
            Some(v) => Some(parse_filter_node(v, &format!("view \"{name}\" filters"))?),
            None => None,
        };
        let summaries = parse_summaries(map_get(map, "summaries"))?;
        let limit = map_get(map, "limit")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let image = map_get(map, "image")
            .or_else(|| map_get(map, "cover"))
            .and_then(scalar_string);
        let card_size = map_get(map, "cardSize")
            .and_then(Value::as_u64)
            .map(|n| n.clamp(120, 480) as u32);
        let mut column_sizes = BTreeMap::new();
        if let Some(Value::Mapping(col_map)) = map_get(map, "columnSize") {
            for (k, v) in col_map {
                let Some(raw_key) = k.as_str() else {
                    continue;
                };
                if let Some(w) = v.as_u64() {
                    let canonical = PropRef::parse(raw_key).canonical_key();
                    column_sizes.insert(canonical, w.clamp(54, 480) as u32);
                }
            }
        }

        out.push(ViewSpec {
            kind,
            name,
            order,
            sort,
            group_by,
            filters,
            summaries,
            limit,
            image,
            card_size,
            column_sizes,
        });
    }
    Ok(out)
}

fn parse_sort_rule(val: &Value) -> Option<SortRule> {
    match val {
        Value::String(prop) => Some(SortRule {
            property: prop.clone(),
            direction: SortDir::Asc,
        }),
        Value::Mapping(map) => {
            let property = map_get(map, "property")
                .or_else(|| map_get(map, "column"))
                .and_then(scalar_string)?;
            let direction = parse_dir(map_get(map, "direction").and_then(Value::as_str));
            Some(SortRule {
                property,
                direction,
            })
        }
        _ => None,
    }
}

fn parse_group_rule(val: &Value) -> Option<GroupRule> {
    match val {
        Value::String(prop) => Some(GroupRule {
            property: prop.clone(),
            direction: SortDir::Asc,
        }),
        Value::Mapping(map) => {
            let property = map_get(map, "property")
                .or_else(|| map_get(map, "column"))
                .and_then(scalar_string)?;
            let direction = parse_dir(map_get(map, "direction").and_then(Value::as_str));
            Some(GroupRule {
                property,
                direction,
            })
        }
        _ => None,
    }
}

fn parse_dir(raw: Option<&str>) -> SortDir {
    match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("desc" | "descending") => SortDir::Desc,
        _ => SortDir::Asc,
    }
}

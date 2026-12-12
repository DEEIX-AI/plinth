//! Obsidian Bases (`.base`) parsing, expression evaluation, and frontmatter query engine.
//!
//! A `.base` file stores YAML view definitions (filters, formulas, column display names,
//! sorting, grouping, and summaries) while all note data stays in standard Markdown YAML
//! frontmatter.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::Path;

use crate::note_links::{LinkSyntax, extract as extract_note_links};
use crate::properties::{self, Field, Header, Kind};

mod expr;
mod parse;
mod query;
#[cfg(test)]
mod tests;
mod write;

pub use parse::{
    BaseError, BaseSpec, FilterNode, GroupRule, PropertyMeta, SortDir, SortRule, SummaryOp,
    ViewKind, ViewSpec, is_base, parse_base_embed_url,
};
pub use query::{
    EvaluatedCell, EvaluatedColumn, EvaluatedGroup, EvaluatedRow, EvaluatedView, NewNoteDefaults,
    ViewOverrides, evaluate_view, evaluate_view_with_this, format_summary_value,
    infer_new_note_defaults,
};
pub use write::{
    BasePatchOp, FilterCombinator, FilterItem, FilterOp, VisualFilters, patch_base_yaml,
};

/// Built-in file metadata properties exposed under `file.*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileProp {
    /// File stem without extension (`file.name`).
    Name,
    /// Workspace-relative POSIX path (`file.path`).
    Path,
    /// Workspace-relative parent folder (`file.folder`).
    Folder,
    /// File extension without leading dot (`file.ext`).
    Ext,
    /// File byte size (`file.size`).
    Size,
    /// Last modification timestamp (`file.mtime`).
    Mtime,
    /// Deduplicated note tags (`file.tags`).
    Tags,
    /// Outgoing note link targets (`file.links`).
    Links,
}

impl FileProp {
    /// Canonical `file.*` identifier.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "file.name",
            Self::Path => "file.path",
            Self::Folder => "file.folder",
            Self::Ext => "file.ext",
            Self::Size => "file.size",
            Self::Mtime => "file.mtime",
            Self::Tags => "file.tags",
            Self::Links => "file.links",
        }
    }

    /// Default column header label when no `displayName` override exists.
    #[must_use]
    pub fn default_label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Path => "Path",
            Self::Folder => "Folder",
            Self::Ext => "Ext",
            Self::Size => "Size",
            Self::Mtime => "Modified",
            Self::Tags => "Tags",
            Self::Links => "Links",
        }
    }

    /// Parse a `file.<name>` identifier.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "name" => Some(Self::Name),
            "path" => Some(Self::Path),
            "folder" => Some(Self::Folder),
            "ext" => Some(Self::Ext),
            "size" => Some(Self::Size),
            "mtime" => Some(Self::Mtime),
            "tags" => Some(Self::Tags),
            "links" => Some(Self::Links),
            _ => None,
        }
    }
}

/// A column or property reference in a Base view.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PropRef {
    /// Built-in file metadata (`file.*`).
    File(FileProp),
    /// Computed formula column (`formula.<name>`).
    Formula(String),
    /// Markdown frontmatter property (`note.<key>` or `<key>`).
    Note(String),
}

impl PropRef {
    /// Parse a raw property reference string such as `"file.name"`, `"note.status"`,
    /// `"formula.progress"`, or bare `"status"`.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("file.")
            && let Some(prop) = FileProp::from_name(rest)
        {
            return Self::File(prop);
        }
        if let Some(rest) = trimmed.strip_prefix("formula.") {
            return Self::Formula(rest.to_owned());
        }
        if let Some(rest) = trimmed.strip_prefix("note.") {
            return Self::Note(rest.to_owned());
        }
        Self::Note(trimmed.to_owned())
    }

    /// Canonical string key used in lookups and maps.
    ///
    /// `note.<key>` and bare `<key>` normalize to `<key>` so `properties:` overrides work
    /// regardless of whether the prefix was written.
    #[must_use]
    pub fn canonical_key(&self) -> String {
        match self {
            Self::File(prop) => prop.key().to_owned(),
            Self::Formula(name) => format!("formula.{name}"),
            Self::Note(name) => name.clone(),
        }
    }

    /// Default display header for this property reference.
    #[must_use]
    pub fn default_label(&self) -> String {
        match self {
            Self::File(prop) => prop.default_label().to_owned(),
            Self::Formula(name) | Self::Note(name) => name.clone(),
        }
    }

    /// Return the underlying frontmatter field name when editable as a note property.
    #[must_use]
    pub fn note_key(&self) -> Option<&str> {
        match self {
            Self::Note(name) => Some(name.as_str()),
            _ => None,
        }
    }
}

/// Typed runtime value produced by reading a note property or evaluating a formula.
#[derive(Clone, Debug, PartialEq)]
pub enum CellValue {
    /// Missing or empty value.
    Null,
    /// Boolean value.
    Bool(bool),
    /// Numeric value.
    Number(f64),
    /// Calendar date or timestamp string (`YYYY-MM-DD` or ISO datetime).
    Date(String),
    /// `WikiLink` target (without outer `[[...]]`, e.g. `Plinth 架构打磨`).
    Link(String),
    /// Plain text string.
    Text(String),
    /// List of string items (`tags`, `list`, `multiselect`).
    List(Vec<String>),
}

impl CellValue {
    /// Convert a parsed frontmatter [`Field`] into a [`CellValue`].
    #[must_use]
    pub fn from_field(field: &Field) -> Self {
        if !field.editable {
            return Self::Text(field.display.clone());
        }
        match field.kind {
            Kind::Checkbox => match field.input.as_str() {
                "true" => Self::Bool(true),
                "false" => Self::Bool(false),
                _ => Self::Null,
            },
            Kind::Number => field
                .input
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map_or(Self::Null, Self::Number),
            Kind::Date => {
                let text = field.input.trim();
                if text.is_empty() {
                    Self::Null
                } else {
                    Self::Date(text.to_owned())
                }
            }
            Kind::Link => properties::wikilink_target(&field.input)
                .map(|target| Self::Link(target.to_owned()))
                .unwrap_or_else(|| {
                    if field.input.is_empty() {
                        Self::Null
                    } else {
                        Self::Text(field.input.clone())
                    }
                }),
            Kind::List | Kind::MultiSelect => properties::list_items(&field.input)
                .map_or_else(|| Self::Text(field.display.clone()), Self::List),
            Kind::Text | Kind::Url | Kind::Select => {
                if let Some(target) = properties::wikilink_target(&field.input) {
                    Self::Link(target.to_owned())
                } else if field.input.is_empty() {
                    Self::Null
                } else {
                    Self::Text(field.input.clone())
                }
            }
        }
    }

    /// Truthiness used by boolean filters and `if(...)`.
    #[must_use]
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::Date(s) | Self::Link(s) | Self::Text(s) => !s.is_empty(),
            Self::List(items) => !items.is_empty(),
        }
    }

    /// Whether the value is empty for `Empty` / `Filled` summaries and `.isEmpty()`.
    #[must_use]
    pub fn is_empty_value(&self) -> bool {
        match self {
            Self::Null => true,
            Self::Bool(_) | Self::Number(_) => false,
            Self::Date(s) | Self::Link(s) | Self::Text(s) => s.is_empty(),
            Self::List(items) => items.is_empty(),
        }
    }

    /// Extract a finite numeric value when available.
    #[must_use]
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(n) if n.is_finite() => Some(*n),
            Self::Bool(true) => Some(1.0),
            Self::Bool(false) => Some(0.0),
            _ => None,
        }
    }

    /// Format as a user-visible string.
    #[must_use]
    pub fn display_text(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(true) => "true".to_owned(),
            Self::Bool(false) => "false".to_owned(),
            Self::Number(n) => format_number(*n),
            Self::Date(s) | Self::Link(s) | Self::Text(s) => s.clone(),
            Self::List(items) => items.join(", "),
        }
    }

    /// Stable grouping key (`None` when empty/null).
    #[must_use]
    pub fn group_key(&self) -> Option<String> {
        match self {
            Self::Null => None,
            Self::Bool(b) => Some(if *b { "true" } else { "false" }.to_owned()),
            Self::Number(n) => Some(format_number(*n)),
            Self::Date(s) | Self::Link(s) | Self::Text(s) => (!s.is_empty()).then(|| s.clone()),
            Self::List(items) => (!items.is_empty()).then(|| items.join(", ")),
        }
    }

    /// Natural ordering for sorting (`Null` / empty values sort last regardless of direction).
    #[must_use]
    pub fn cmp_sort(&self, other: &Self, dir: SortDir) -> Ordering {
        let a_empty = matches!(self, Self::Null)
            || matches!(self, Self::Text(s) | Self::Date(s) | Self::Link(s) if s.is_empty())
            || matches!(self, Self::List(v) if v.is_empty());
        let b_empty = matches!(other, Self::Null)
            || matches!(other, Self::Text(s) | Self::Date(s) | Self::Link(s) if s.is_empty())
            || matches!(other, Self::List(v) if v.is_empty());
        match (a_empty, b_empty) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Greater,
            (false, true) => return Ordering::Less,
            (false, false) => {}
        }

        let ord = match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            _ => cmp_natural(&self.display_text(), &other.display_text()),
        };
        match dir {
            SortDir::Asc => ord,
            SortDir::Desc => ord.reverse(),
        }
    }
}

/// Indexed metadata and frontmatter properties for one Markdown note in the workspace.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteRecord {
    /// Workspace-relative POSIX path (for example `"Books/Rust.md"`).
    pub rel_path: String,
    /// File stem without extension (for example `"Rust"`).
    pub name: String,
    /// Workspace-relative folder (for example `"Books"`, or `""` for workspace root).
    pub folder: String,
    /// File extension without leading dot (typically `"md"`).
    pub ext: String,
    /// File length in bytes.
    pub size: u64,
    /// Modification time in Unix epoch seconds.
    pub mtime_secs: i64,
    /// Human-readable modification timestamp (`YYYY-MM-DD HH:MM`).
    pub mtime_display: String,
    /// Parsed frontmatter fields in source order.
    pub fields: Vec<Field>,
    /// Lookup from frontmatter key name to index in `fields`.
    field_index: BTreeMap<String, usize>,
    /// Deduplicated tag names (lowercase, without leading `#`).
    pub tags: Vec<String>,
    /// Outgoing link targets (both frontmatter `[[WikiLinks]]` and Markdown body links).
    pub links: Vec<String>,
}

impl NoteRecord {
    /// Build a [`NoteRecord`] from workspace-relative path metadata and Markdown text.
    #[must_use]
    pub fn from_source(
        rel_path: impl Into<String>,
        size: u64,
        mtime_secs: i64,
        mtime_display: impl Into<String>,
        source: &str,
    ) -> Self {
        let rel_path = normalize_rel_path(&rel_path.into());
        let path_obj = Path::new(&rel_path);
        let name = path_obj
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let ext = path_obj
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let folder = rel_path
            .rsplit_once('/')
            .map_or_else(String::new, |(parent, _)| parent.to_owned());

        let fields = match properties::header(source) {
            Header::Valid { fields, .. } => fields,
            Header::Absent | Header::Unsupported => Vec::new(),
        };

        let mut field_index = BTreeMap::new();
        let mut tags = Vec::new();
        let mut links = Vec::new();

        for (idx, field) in fields.iter().enumerate() {
            field_index.insert(field.name.clone(), idx);
            if field.name == "tags" || field.name == "tag" {
                if let Some(items) = properties::list_items(&field.input) {
                    for item in items {
                        push_tag(&mut tags, &item);
                    }
                } else if !field.input.trim().is_empty() {
                    for part in field.input.split(',') {
                        push_tag(&mut tags, part);
                    }
                }
            }
            if let Some(target) = properties::wikilink_target(&field.input) {
                push_unique(&mut links, strip_link_anchor(target));
            } else if let Some(items) = properties::list_items(&field.input) {
                for item in items {
                    if let Some(target) = properties::wikilink_target(&item) {
                        push_unique(&mut links, strip_link_anchor(target));
                    }
                }
            }
        }

        for link in extract_note_links(source) {
            let target = match link.syntax {
                LinkSyntax::Wiki => strip_link_anchor(&link.target),
                LinkSyntax::Markdown => strip_link_anchor(&link.target),
            };
            if !target.is_empty() {
                push_unique(&mut links, target);
            }
        }

        Self {
            rel_path,
            name,
            folder,
            ext,
            size,
            mtime_secs,
            mtime_display: mtime_display.into(),
            fields,
            field_index,
            tags,
            links,
        }
    }

    /// Look up a frontmatter field by key name.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.field_index.get(name).and_then(|&i| self.fields.get(i))
    }

    /// Read a built-in [`FileProp`] value.
    #[must_use]
    pub fn file_value(&self, prop: FileProp) -> CellValue {
        match prop {
            FileProp::Name => CellValue::Text(self.name.clone()),
            FileProp::Path => CellValue::Text(self.rel_path.clone()),
            FileProp::Folder => CellValue::Text(self.folder.clone()),
            FileProp::Ext => CellValue::Text(self.ext.clone()),
            FileProp::Size => CellValue::Number(self.size as f64),
            FileProp::Mtime => {
                if self.mtime_display.is_empty() {
                    CellValue::Number(self.mtime_secs as f64)
                } else {
                    CellValue::Date(self.mtime_display.clone())
                }
            }
            FileProp::Tags => CellValue::List(self.tags.clone()),
            FileProp::Links => CellValue::List(self.links.clone()),
        }
    }

    /// Read a frontmatter property value (`CellValue::Null` when absent).
    #[must_use]
    pub fn note_value(&self, name: &str) -> CellValue {
        self.field(name)
            .map_or(CellValue::Null, CellValue::from_field)
    }

    /// Return whether this note belongs to `folder` (exact match or nested subfolder).
    #[must_use]
    pub fn in_folder(&self, folder: &str) -> bool {
        let target = normalize_rel_path(folder.trim_matches('/'));
        if target.is_empty() {
            return true;
        }
        self.folder == target
            || self
                .folder
                .strip_prefix(&target)
                .is_some_and(|rest| rest.starts_with('/'))
    }

    /// Return whether this note has `tag` (case-insensitive exact or subtag match).
    #[must_use]
    pub fn has_tag(&self, tag: &str) -> bool {
        let needle = tag.trim().trim_start_matches('#').to_ascii_lowercase();
        if needle.is_empty() {
            return false;
        }
        self.tags.iter().any(|t| {
            t == &needle
                || t.strip_prefix(&needle)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }

    /// Return whether this note links to `target` (matching stem or normalized path).
    #[must_use]
    pub fn has_link(&self, target: &str) -> bool {
        let stripped = strip_link_anchor(target);
        let needle = stripped.trim_matches('/');
        if needle.is_empty() {
            return false;
        }
        let needle_stem = Path::new(needle)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(needle);
        self.links.iter().any(|link| {
            let link_norm = normalize_rel_path(link);
            let link_stem = Path::new(&link_norm)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&link_norm);
            link_norm == needle || link_stem == needle_stem
        })
    }

    /// Return a `[[Note]]` link cell pointing to this note.
    #[must_use]
    pub fn as_link(&self) -> CellValue {
        CellValue::Link(self.name.clone())
    }
}

pub(crate) fn format_number(n: f64) -> String {
    if !n.is_finite() {
        return String::new();
    }
    let rounded = n.round();
    if (n - rounded).abs() < 1e-9 && rounded.abs() < 1e15 {
        let i = rounded as i64;
        return i.to_string();
    }
    let s = format!("{n:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

pub(crate) fn normalize_rel_path(raw: &str) -> String {
    raw.replace('\\', "/").trim_start_matches("./").to_owned()
}

fn push_tag(tags: &mut Vec<String>, raw: &str) {
    let cleaned = raw.trim().trim_start_matches('#').to_ascii_lowercase();
    if !cleaned.is_empty() && !tags.contains(&cleaned) {
        tags.push(cleaned);
    }
}

fn push_unique(items: &mut Vec<String>, val: String) {
    if !val.is_empty() && !items.contains(&val) {
        items.push(val);
    }
}

fn strip_link_anchor(raw: &str) -> String {
    let without_alias = raw.split('|').next().unwrap_or(raw);
    let without_anchor = without_alias.split('#').next().unwrap_or(without_alias);
    normalize_rel_path(without_anchor.trim())
}

fn cmp_natural(a: &str, b: &str) -> Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

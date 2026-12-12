//! Query evaluation (filtering, sorting, grouping, summaries) and new-note defaults.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::expr::{
    CompiledFilter, EvalContext, Expr, compile_formulas, eval_compiled_filter, eval_prop,
};
use super::parse::{BaseSpec, FilterNode, GroupRule, SortRule, SummaryOp, ViewSpec};
use super::{CellValue, NoteRecord, PropRef, format_number};

/// Runtime per-view overrides driven by interactive UI controls (search, column sort,
/// grouping, and column summaries).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewOverrides {
    /// Quick search string matching across note names, paths, and cell values.
    pub search: String,
    /// Active single-column sort override (`None` keeps the `.base` file's `sort:` list).
    pub sort: Option<SortRule>,
    /// Optional grouping override (`Some(None)` explicitly disables `groupBy`).
    pub group_by: Option<Option<GroupRule>>,
    /// Per-column summary overrides keyed by [`PropRef::canonical_key`].
    pub summaries: BTreeMap<String, Option<SummaryOp>>,
}

/// Column definition resolved for display in an [`EvaluatedView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvaluatedColumn {
    /// Parsed property reference.
    pub prop: PropRef,
    /// Canonical key (`"file.name"`, `"status"`, `"formula.progress"`, etc.).
    pub key: String,
    /// Header label (`displayName` from `properties:` or default property name).
    pub label: String,
}

/// One cell in an evaluated row.
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluatedCell {
    /// Evaluated runtime value.
    pub value: CellValue,
    /// Preformatted display text.
    pub text: String,
}

/// One note row inside an [`EvaluatedGroup`].
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluatedRow {
    /// Index into the input `records` slice.
    pub record_index: usize,
    /// Workspace-relative POSIX path of the note.
    pub rel_path: String,
    /// Note file stem.
    pub name: String,
    /// Cells aligned with [`EvaluatedView::columns`].
    pub cells: Vec<EvaluatedCell>,
    /// Optional resolved cover image string (from `view.image` / `view.cover`).
    pub cover: Option<String>,
}

/// A group of rows under an optional `groupBy` header.
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluatedGroup {
    /// Grouping key (`None` when ungrouped or for empty group values).
    pub key: Option<String>,
    /// Human-readable group value (empty string when key is `None` in grouped mode).
    pub label: String,
    /// Rows belonging to this group.
    pub rows: Vec<EvaluatedRow>,
}

/// Complete evaluated view ready for table, cards, or list rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluatedView {
    /// View index inside `spec.views`.
    pub view_index: usize,
    /// Columns displayed in this view.
    pub columns: Vec<EvaluatedColumn>,
    /// Active effective sort rules (either UI override or `.base` `sort:`).
    pub active_sort: Vec<SortRule>,
    /// Active effective grouping rule.
    pub active_group: Option<GroupRule>,
    /// Grouped rows (`len() == 1` with `key: None` when ungrouped).
    pub groups: Vec<EvaluatedGroup>,
    /// Total matching rows across all groups (after `limit`).
    pub total_rows: usize,
    /// Effective summary operation per column (`columns` aligned).
    pub summary_ops: Vec<Option<SummaryOp>>,
    /// Formatted summary string per column (`columns` aligned).
    pub summary_values: Vec<Option<String>>,
    /// All frontmatter property keys discovered across workspace records (for Group menu).
    pub available_note_keys: Vec<String>,
}

/// Inferred folder and initial frontmatter defaults when clicking `+ New` in a Base view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewNoteDefaults {
    /// Target workspace-relative folder (for example `"Books"`), or `""` for root.
    pub folder: String,
    /// Default tags extracted from `file.hasTag(...)` filters.
    pub tags: Vec<String>,
    /// Default scalar properties extracted from `key == ...` filters and visible columns.
    pub properties: Vec<(String, String)>,
}

/// Evaluate `spec.views[view_index]` over `records` with runtime `overrides`.
#[must_use]
pub fn evaluate_view(
    spec: &BaseSpec,
    view_index: usize,
    records: &[NoteRecord],
    overrides: &ViewOverrides,
) -> EvaluatedView {
    evaluate_view_with_this(spec, view_index, records, overrides, None)
}

/// Evaluate `spec.views[view_index]` over `records` with optional host note `this_record`
/// context (for `this.file.*`, `this.note.*`, and `this.*` when embedded inside Markdown).
#[must_use]
pub fn evaluate_view_with_this(
    spec: &BaseSpec,
    view_index: usize,
    records: &[NoteRecord],
    overrides: &ViewOverrides,
    this_record: Option<&NoteRecord>,
) -> EvaluatedView {
    let view = spec.views.get(view_index).unwrap_or(&spec.views[0]);
    let available_note_keys = collect_available_note_keys(records);
    let columns = resolve_columns(spec, view, &available_note_keys);
    let compiled_formulas = compile_formulas(&spec.formulas);
    let compiled_global = spec.filters.as_ref().map(CompiledFilter::compile);
    let compiled_local = view.filters.as_ref().map(CompiledFilter::compile);

    let mut matched: Vec<usize> = records
        .iter()
        .enumerate()
        .filter(|(_, record)| {
            let ctx = EvalContext {
                record,
                formulas: &compiled_formulas,
                this_record,
            };
            if let Some(global) = compiled_global.as_ref()
                && !eval_compiled_filter(global, &ctx)
            {
                return false;
            }
            if let Some(local) = compiled_local.as_ref()
                && !eval_compiled_filter(local, &ctx)
            {
                return false;
            }
            true
        })
        .map(|(idx, _)| idx)
        .collect();

    let search = overrides.search.trim().to_ascii_lowercase();
    if !search.is_empty() {
        matched.retain(|&idx| {
            row_matches_search(
                &records[idx],
                &columns,
                &compiled_formulas,
                this_record,
                &search,
            )
        });
    }

    let active_sort = match &overrides.sort {
        Some(rule) => vec![rule.clone()],
        None => view.sort.clone(),
    };
    if !active_sort.is_empty() {
        let sort_props: Vec<PropRef> = active_sort
            .iter()
            .map(|r| PropRef::parse(&r.property))
            .collect();
        let mut keyed: Vec<(usize, Vec<CellValue>)> = matched
            .into_iter()
            .map(|idx| {
                let ctx = EvalContext {
                    record: &records[idx],
                    formulas: &compiled_formulas,
                    this_record,
                };
                let keys = sort_props
                    .iter()
                    .map(|prop| eval_prop(prop, &ctx))
                    .collect();
                (idx, keys)
            })
            .collect();
        keyed.sort_by(|(ia, ka), (ib, kb)| {
            for (i, rule) in active_sort.iter().enumerate() {
                let ord = ka[i].cmp_sort(&kb[i], rule.direction);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            records[*ia]
                .name
                .cmp(&records[*ib].name)
                .then_with(|| records[*ia].rel_path.cmp(&records[*ib].rel_path))
        });
        matched = keyed.into_iter().map(|(idx, _)| idx).collect();
    } else {
        matched.sort_by(|&a, &b| {
            records[a]
                .name
                .cmp(&records[b].name)
                .then_with(|| records[a].rel_path.cmp(&records[b].rel_path))
        });
    }

    if let Some(limit) = view.limit {
        matched.truncate(limit);
    }

    let cover_prop = view.image.as_deref().map(PropRef::parse);
    let mut evaluated_rows: Vec<(Option<CellValue>, EvaluatedRow)> =
        Vec::with_capacity(matched.len());
    let active_group = match &overrides.group_by {
        Some(override_group) => override_group.clone(),
        None => view.group_by.clone(),
    };
    let group_prop = active_group.as_ref().map(|g| PropRef::parse(&g.property));

    for idx in matched {
        let record = &records[idx];
        let ctx = EvalContext {
            record,
            formulas: &compiled_formulas,
            this_record,
        };
        let mut cells = Vec::with_capacity(columns.len());
        for col in &columns {
            let value = eval_prop(&col.prop, &ctx);
            let text = value.display_text();
            cells.push(EvaluatedCell { value, text });
        }
        let cover = cover_prop.as_ref().and_then(|prop| {
            let v = eval_prop(prop, &ctx);
            let text = v.display_text();
            (!text.trim().is_empty()).then_some(text)
        });
        let group_val = group_prop.as_ref().map(|prop| eval_prop(prop, &ctx));
        evaluated_rows.push((
            group_val,
            EvaluatedRow {
                record_index: idx,
                rel_path: record.rel_path.clone(),
                name: record.name.clone(),
                cells,
                cover,
            },
        ));
    }

    let total_rows = evaluated_rows.len();
    let (summary_ops, summary_values) =
        compute_summaries(spec, view, overrides, &columns, &evaluated_rows);
    let groups = group_rows(active_group.as_ref(), evaluated_rows);

    EvaluatedView {
        view_index: view_index.min(spec.views.len().saturating_sub(1)),
        columns,
        active_sort,
        active_group,
        groups,
        total_rows,
        summary_ops,
        summary_values,
        available_note_keys,
    }
}

/// Infer folder and default frontmatter values for `+ New` from the active view's filters
/// and columns.
#[must_use]
pub fn infer_new_note_defaults(spec: &BaseSpec, view: &ViewSpec) -> NewNoteDefaults {
    let mut out = NewNoteDefaults::default();
    if let Some(f) = &spec.filters {
        collect_filter_defaults(f, &mut out);
    }
    if let Some(f) = &view.filters {
        collect_filter_defaults(f, &mut out);
    }
    for raw in &view.order {
        let prop = PropRef::parse(raw);
        if let PropRef::Note(name) = prop
            && name != "tags"
            && !out.properties.iter().any(|(k, _)| k == &name)
        {
            out.properties.push((name, String::new()));
        }
    }
    out
}

/// Format a summary aggregation over `values` according to `op`.
#[must_use]
pub fn format_summary_value(op: SummaryOp, values: &[&CellValue]) -> String {
    match op {
        SummaryOp::Count => values.len().to_string(),
        SummaryOp::Empty => values
            .iter()
            .filter(|v| v.is_empty_value())
            .count()
            .to_string(),
        SummaryOp::Filled => values
            .iter()
            .filter(|v| !v.is_empty_value())
            .count()
            .to_string(),
        SummaryOp::Unique => {
            let distinct: BTreeSet<String> = values
                .iter()
                .filter(|v| !v.is_empty_value())
                .map(|v| v.display_text())
                .collect();
            distinct.len().to_string()
        }
        SummaryOp::Checked => values
            .iter()
            .filter(|v| matches!(v, CellValue::Bool(true)))
            .count()
            .to_string(),
        SummaryOp::Unchecked => values
            .iter()
            .filter(|v| !matches!(v, CellValue::Bool(true)))
            .count()
            .to_string(),
        SummaryOp::Sum
        | SummaryOp::Average
        | SummaryOp::Min
        | SummaryOp::Max
        | SummaryOp::Median
        | SummaryOp::Range => {
            let mut nums: Vec<f64> = values.iter().filter_map(|v| v.as_number()).collect();
            if nums.is_empty() {
                return "—".to_owned();
            }
            nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
            let val = match op {
                SummaryOp::Sum => nums.iter().sum(),
                SummaryOp::Average => nums.iter().sum::<f64>() / nums.len() as f64,
                SummaryOp::Min => nums[0],
                SummaryOp::Max => nums.last().copied().unwrap_or(nums[0]),
                SummaryOp::Range => nums.last().copied().unwrap_or(nums[0]) - nums[0],
                SummaryOp::Median => {
                    let mid = nums.len() / 2;
                    if nums.len().is_multiple_of(2) {
                        (nums[mid - 1] + nums[mid]) / 2.0
                    } else {
                        nums[mid]
                    }
                }
                _ => unreachable!(),
            };
            if matches!(op, SummaryOp::Average) {
                format!("{val:.2}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            } else {
                format_number(val)
            }
        }
    }
}

fn collect_available_note_keys(records: &[NoteRecord]) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for record in records {
        for field in &record.fields {
            if !field.name.is_empty() {
                keys.insert(field.name.clone());
            }
        }
    }
    keys.into_iter().collect()
}

fn resolve_columns(
    spec: &BaseSpec,
    view: &ViewSpec,
    discovered_keys: &[String],
) -> Vec<EvaluatedColumn> {
    let mut raw_cols = view.order.clone();
    if raw_cols.is_empty() {
        raw_cols.push("file.name".to_owned());
        if discovered_keys.is_empty() {
            raw_cols.push("file.folder".to_owned());
            raw_cols.push("file.mtime".to_owned());
        } else {
            for key in discovered_keys.iter().take(12) {
                raw_cols.push(key.clone());
            }
        }
    }
    raw_cols
        .into_iter()
        .map(|raw| {
            let prop = PropRef::parse(&raw);
            let key = prop.canonical_key();
            let label = spec
                .property_display_name(&prop)
                .map_or_else(|| prop.default_label(), str::to_owned);
            EvaluatedColumn { prop, key, label }
        })
        .collect()
}

fn row_matches_search(
    record: &NoteRecord,
    columns: &[EvaluatedColumn],
    formulas: &BTreeMap<String, Option<Expr>>,
    this_record: Option<&NoteRecord>,
    needle_lower: &str,
) -> bool {
    if record.name.to_ascii_lowercase().contains(needle_lower)
        || record.rel_path.to_ascii_lowercase().contains(needle_lower)
    {
        return true;
    }
    let ctx = EvalContext {
        record,
        formulas,
        this_record,
    };
    columns.iter().any(|col| {
        eval_prop(&col.prop, &ctx)
            .display_text()
            .to_ascii_lowercase()
            .contains(needle_lower)
    })
}

fn compute_summaries(
    spec: &BaseSpec,
    view: &ViewSpec,
    overrides: &ViewOverrides,
    columns: &[EvaluatedColumn],
    rows: &[(Option<CellValue>, EvaluatedRow)],
) -> (Vec<Option<SummaryOp>>, Vec<Option<String>>) {
    let mut ops = Vec::with_capacity(columns.len());
    let mut values = Vec::with_capacity(columns.len());
    for (col_idx, col) in columns.iter().enumerate() {
        let op = match overrides.summaries.get(&col.key) {
            Some(chosen) => *chosen,
            None => view
                .summaries
                .get(&col.key)
                .copied()
                .or_else(|| spec.summaries.get(&col.key).copied()),
        };
        ops.push(op);
        values.push(op.map(|op| {
            let col_vals: Vec<&CellValue> =
                rows.iter().map(|(_, r)| &r.cells[col_idx].value).collect();
            format_summary_value(op, &col_vals)
        }));
    }
    (ops, values)
}

fn group_rows(
    rule: Option<&GroupRule>,
    rows: Vec<(Option<CellValue>, EvaluatedRow)>,
) -> Vec<EvaluatedGroup> {
    let Some(rule) = rule else {
        return vec![EvaluatedGroup {
            key: None,
            label: String::new(),
            rows: rows.into_iter().map(|(_, r)| r).collect(),
        }];
    };

    let mut buckets: Vec<(CellValue, Option<String>, Vec<EvaluatedRow>)> = Vec::new();
    let mut index_by_key: BTreeMap<Option<String>, usize> = BTreeMap::new();

    for (val_opt, row) in rows {
        let val = val_opt.unwrap_or(CellValue::Null);
        let key = val.group_key();
        if let Some(&idx) = index_by_key.get(&key) {
            buckets[idx].2.push(row);
        } else {
            let idx = buckets.len();
            index_by_key.insert(key.clone(), idx);
            buckets.push((val, key, vec![row]));
        }
    }

    buckets.sort_by(|(va, ka, _), (vb, kb, _)| match (ka, kb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(_), Some(_)) => va.cmp_sort(vb, rule.direction),
    });

    buckets
        .into_iter()
        .map(|(_, key, rows)| {
            let label = key.clone().unwrap_or_default();
            EvaluatedGroup { key, label, rows }
        })
        .collect()
}

fn collect_filter_defaults(node: &FilterNode, out: &mut NewNoteDefaults) {
    match node {
        FilterNode::And(children) => {
            for child in children {
                collect_filter_defaults(child, out);
            }
        }
        FilterNode::Or(_) | FilterNode::Not(_) => {}
        FilterNode::Expr(raw) => {
            let trimmed = raw.trim();
            if let Some(arg) = extract_call_str(trimmed, "file.inFolder")
                && out.folder.is_empty()
            {
                out.folder = super::normalize_rel_path(arg.trim_matches('/'));
            } else if let Some(arg) = extract_call_str(trimmed, "file.hasTag") {
                let tag = arg.trim().trim_start_matches('#').to_owned();
                if !tag.is_empty() && !out.tags.contains(&tag) {
                    out.tags.push(tag);
                }
            } else if let Some((lhs, rhs)) = trimmed.split_once("==")
                && let PropRef::Note(key) = PropRef::parse(lhs)
                && !key.is_empty()
                && key != "tags"
            {
                let rhs = rhs.trim();
                let val = strip_quotes(rhs).unwrap_or(rhs).to_owned();
                if !val.is_empty()
                    && val != "null"
                    && !out.properties.iter().any(|(k, _)| k == &key)
                {
                    out.properties.push((key, val));
                }
            }
        }
    }
}

fn extract_call_str<'a>(expr: &'a str, fn_name: &str) -> Option<&'a str> {
    let rest = expr.strip_prefix(fn_name)?.trim_start();
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?.trim();
    strip_quotes(inner)
}

fn strip_quotes(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        Some(&trimmed[1..trimmed.len() - 1])
    } else {
        None
    }
}

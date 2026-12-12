//! Obsidian Bases (`.base`) preview state, workspace note indexing, cover cache, and hit layout.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use plinth_backend::fs::{self, Stamp};
use plinth_core::Lines as _;
use plinth_editor::{DocumentId, PreviewKind, PreviewMode};
use plinth_preview::base::{
    self, BaseSpec, EvaluatedView, FilterCombinator, FilterOp, GroupRule, NoteRecord, PropRef,
    SortDir, SortRule, SummaryOp, ViewKind, ViewOverrides, evaluate_view, evaluate_view_with_this,
    parse_base_embed_url,
};
use plinth_preview::image::{self, Pixels};
use plinth_preview::markdown::properties::{self, Kind};
use plinth_preview::svg;
use plinth_render::Rect;

use crate::app::App;
use crate::field::TextField;

mod config;
mod edit;

const COVER_EDGE: u32 = 448;
const COVER_MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_SCANNED_NOTES: usize = 4000;

/// Interactive target inside an open `.base` preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Blank area of the Base canvas.
    Body,
    /// View switcher tab at index.
    ViewTab(usize),
    /// `+` add-view button right next to view tabs.
    AddView,
    /// Quick search input field in toolbar.
    Search,
    /// Clear quick search input button.
    SearchClear,
    /// Filter builder popover toggle button in toolbar.
    FilterButton,
    /// Properties visibility & order popover toggle button in toolbar.
    PropertiesButton,
    /// Group menu button in toolbar.
    GroupButton,
    /// `+ New` button in toolbar.
    NewNote,
    /// Clickable column header at column index.
    ColumnHeader(usize),
    /// Right-edge column width drag handle at column index.
    ColumnResize(usize),
    /// Collapsible group header at group index.
    GroupToggle(usize),
    /// Clickable note link (`file.name` / card title / list title) for record index.
    NoteLink(usize),
    /// Interactive checkbox cell (`(record_index, col_index)`).
    CellCheckbox(usize, usize),
    /// Clickable editable property cell (`(record_index, col_index)`).
    CellEdit(usize, usize),
    /// Option row inside an active inline Select/MultiSelect choice popover.
    ChoiceOption(usize),
    /// Background surface inside the active Filter popover.
    FilterPanel,
    /// `Match: All / Any` combinator pill in Filter popover.
    FilterCombinator,
    /// Property dropdown pill for Filter row `idx`.
    FilterProp(usize),
    /// Operator dropdown pill for Filter row `idx`.
    FilterOp(usize),
    /// Comparison value input field for Filter row `idx`.
    FilterValue(usize),
    /// Delete button (`×`) for Filter row `idx`.
    FilterRemove(usize),
    /// `+ Add filter` button inside Filter popover.
    FilterAdd,
    /// `Clear` button inside Filter popover.
    FilterClearAll,
    /// Background surface inside the active Properties popover.
    PropertiesPanel,
    /// Visibility checkbox row inside Properties popover.
    PropertyToggle(usize),
    /// Move property up inside Properties popover.
    PropertyMoveUp(usize),
    /// Move property down inside Properties popover.
    PropertyMoveDown(usize),
}

/// Which context menu was opened on a Base view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BaseMenuKind {
    /// Column header menu (sort + summary + group + column visibility/order).
    Column(usize),
    /// Toolbar `Group` menu (choose grouping property or clear grouping).
    Group,
    /// View tab context menu (change layout kind / duplicate / delete view).
    ViewTab(usize),
    /// Toolbar `+` add view menu (pick Table / Cards / List).
    AddView,
    /// Property picker menu for Filter row `idx`.
    FilterProperty(usize),
    /// Operator picker menu for Filter row `idx`.
    FilterOperator(usize),
}

/// Context menu payload captured when right-clicking a Base column or opening toolbar menus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseMenu {
    pub doc: DocumentId,
    pub revision: u64,
    pub view_index: usize,
    pub kind: BaseMenuKind,
    pub col_key: String,
    pub col_label: String,
    pub col_index: usize,
    pub col_count: usize,
    pub is_note_prop: bool,
    pub note_keys: Vec<String>,
    pub active_group: Option<String>,
    pub active_sort: Option<SortDir>,
    pub active_summary: Option<SummaryOp>,
    pub view_kind: ViewKind,
    pub view_count: usize,
    pub prop_choices: Vec<String>,
    pub active_filter_prop: Option<String>,
    pub active_filter_op: Option<FilterOp>,
}

/// Editable visual filter row inside [`FilterPopoverState`].
#[derive(Clone, Debug)]
pub(crate) struct FilterRowUi {
    pub(crate) property: String,
    pub(crate) op: FilterOp,
    pub(crate) field: TextField,
    pub(crate) is_raw: bool,
}

/// State backing the visual Filter popover.
#[derive(Clone, Debug)]
pub(crate) struct FilterPopoverState {
    pub(crate) doc: DocumentId,
    pub(crate) view_index: usize,
    pub(crate) combinator: FilterCombinator,
    pub(crate) rows: Vec<FilterRowUi>,
    pub(crate) editing_row: Option<usize>,
}

/// One column item in the Properties visibility/order popover.
#[derive(Clone, Debug)]
pub(crate) struct PropertyToggleItem {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) visible: bool,
}

/// State backing the Properties visibility/order popover.
#[derive(Clone, Debug)]
pub(crate) struct PropertiesPopoverState {
    pub(crate) doc: DocumentId,
    pub(crate) view_index: usize,
    pub(crate) items: Vec<PropertyToggleItem>,
}

/// Currently open Base toolbar popover.
#[derive(Clone, Debug, Default)]
pub(crate) enum BasePopover {
    #[default]
    None,
    Filter(FilterPopoverState),
    Properties(PropertiesPopoverState),
}

/// Active inline cell editor state.
#[derive(Clone, Debug)]
pub(crate) struct CellEdit {
    pub(crate) note_path: PathBuf,
    pub(crate) prop_name: String,
    pub(crate) kind: Kind,
    pub(crate) record_index: usize,
    pub(crate) col_index: usize,
    pub(crate) anchor: Rect,
    pub(crate) field: TextField,
    pub(crate) original: String,
    pub(crate) options: Vec<String>,
    pub(crate) popover_rect: Rect,
    pub(crate) choice_hits: Vec<(Rect, usize)>,
}

#[derive(Default)]
pub(crate) struct PerViewUi {
    pub(crate) search: TextField,
    pub(crate) sort: Option<SortRule>,
    pub(crate) group_by: Option<Option<GroupRule>>,
    pub(crate) summaries: BTreeMap<String, Option<SummaryOp>>,
    pub(crate) collapsed_groups: HashSet<String>,
    pub(crate) scroll: (f32, f64),
}

impl PerViewUi {
    fn overrides(&self) -> ViewOverrides {
        ViewOverrides {
            search: self.search.text().to_owned(),
            sort: self.sort.clone(),
            group_by: self.group_by.clone(),
            summaries: self.summaries.clone(),
        }
    }
}

#[derive(Default)]
pub(crate) struct BaseDocState {
    pub(crate) active_view: usize,
    pub(crate) per_view: HashMap<usize, PerViewUi>,
}

impl BaseDocState {
    pub(crate) fn view_ui(&self, index: usize) -> Option<&PerViewUi> {
        self.per_view.get(&index)
    }

    pub(crate) fn view_ui_mut(&mut self, index: usize) -> &mut PerViewUi {
        self.per_view.entry(index).or_default()
    }
}

/// Frame layout and hit regions populated during drawing.
#[derive(Default)]
pub(crate) struct BaseLayout {
    pub(crate) area: Rect,
    pub(crate) toolbar: Rect,
    pub(crate) body: Rect,
    pub(crate) table_body: Rect,
    pub(crate) header: Rect,
    pub(crate) summary_bar: Rect,
    pub(crate) search_rect: Rect,
    pub(crate) filter_btn_rect: Rect,
    pub(crate) props_btn_rect: Rect,
    pub(crate) add_view_rect: Rect,
    pub(crate) popover_rect: Rect,
    pub(crate) col_widths: Vec<f32>,
    pub(crate) col_edges: Vec<f32>,
    pub(crate) max_scroll: (f32, f64),
    pub(crate) hits: Vec<(Rect, Target)>,
    pub(crate) popover_hits: Vec<(Rect, Target)>,
    pub(crate) view_tab_hits: Vec<(Rect, usize)>,
    pub(crate) header_hits: Vec<(Rect, usize)>,
    pub(crate) cell_rects: Vec<(usize, usize, Rect)>,
}

/// Per-pane Obsidian Bases preview state.
type EmbedBaseDiskEntry = (Option<Stamp>, u64, Result<(String, BaseSpec), String>);
type ResolvedEmbedSpec = Result<(String, String, BaseSpec), (String, String, Option<String>)>;

pub(crate) struct BaseView {
    pub(crate) doc: Option<DocumentId>,
    checked_rev: Option<u64>,
    pub(crate) spec: Option<BaseSpec>,
    pub(crate) parse_error: Option<String>,
    pub(crate) query_root: Option<PathBuf>,
    records_dirty: bool,
    pub(crate) records: Vec<NoteRecord>,
    pub(crate) record_paths: Vec<PathBuf>,
    disk_cache: HashMap<PathBuf, (Option<Stamp>, u64, NoteRecord)>,
    open_revs: Vec<(PathBuf, u64)>,
    pub(crate) field_kinds: HashMap<String, Kind>,
    pub(crate) field_options: HashMap<String, Vec<String>>,
    pub(crate) covers: HashMap<String, Option<Pixels>>,
    pub(crate) doc_states: HashMap<DocumentId, BaseDocState>,
    pub(crate) cell_edit: Option<CellEdit>,
    pub(crate) popover: BasePopover,
    pub(crate) col_width_preview: Option<(usize, f32)>,
    pub(crate) embed_views: HashMap<String, usize>,
    pub(crate) embed_rev: u64,
    pub(crate) embed_base_cache: HashMap<PathBuf, EmbedBaseDiskEntry>,
    pub(crate) evaluated: Option<EvaluatedView>,
    eval_key: Option<(DocumentId, usize, u64)>,
    eval_gen: u64,
    pub(crate) layout: BaseLayout,
}

impl Default for BaseView {
    fn default() -> Self {
        Self {
            doc: None,
            checked_rev: None,
            spec: None,
            parse_error: None,
            query_root: None,
            records_dirty: true,
            records: Vec::new(),
            record_paths: Vec::new(),
            disk_cache: HashMap::new(),
            open_revs: Vec::new(),
            field_kinds: HashMap::new(),
            field_options: HashMap::new(),
            covers: HashMap::new(),
            doc_states: HashMap::new(),
            cell_edit: None,
            popover: BasePopover::None,
            col_width_preview: None,
            embed_views: HashMap::new(),
            embed_rev: 1,
            embed_base_cache: HashMap::new(),
            evaluated: None,
            eval_key: None,
            eval_gen: 1,
            layout: BaseLayout::default(),
        }
    }
}

impl BaseView {
    pub(crate) fn clear_hits(&mut self) {
        self.layout.area = Rect::default();
        self.layout.body = Rect::default();
        self.layout.table_body = Rect::default();
        self.layout.header = Rect::default();
        self.layout.summary_bar = Rect::default();
        self.layout.search_rect = Rect::default();
        self.layout.filter_btn_rect = Rect::default();
        self.layout.props_btn_rect = Rect::default();
        self.layout.add_view_rect = Rect::default();
        self.layout.popover_rect = Rect::default();
        self.layout.hits.clear();
        self.layout.popover_hits.clear();
        self.layout.view_tab_hits.clear();
        self.layout.header_hits.clear();
        self.layout.cell_rects.clear();
    }

    pub(crate) fn bump_eval(&mut self) {
        self.eval_gen = self.eval_gen.wrapping_add(1);
    }

    pub(crate) fn invalidate_paths(&mut self, rescan: bool, paths: &[PathBuf]) {
        if rescan {
            self.records_dirty = true;
            self.disk_cache.clear();
            self.embed_base_cache.clear();
            self.covers.clear();
            self.embed_rev = self.embed_rev.wrapping_add(1);
            self.bump_eval();
            return;
        }
        let mut changed = false;
        for path in paths {
            self.disk_cache.remove(path);
            self.embed_base_cache.remove(path);
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase);
            if matches!(
                ext.as_deref(),
                Some("md" | "markdown" | "mdx" | "json" | "base")
            ) {
                changed = true;
            }
            if image::is_image(path) || image::is_svg(path) {
                self.covers.clear();
                changed = true;
            }
        }
        if changed {
            self.records_dirty = true;
            self.embed_rev = self.embed_rev.wrapping_add(1);
            self.bump_eval();
        }
    }

    pub(crate) fn active_view_index(&self) -> usize {
        let Some(doc) = self.doc else {
            return 0;
        };
        let len = self.spec.as_ref().map_or(1, |s| s.views.len().max(1));
        self.doc_states
            .get(&doc)
            .map_or(0, |s| s.active_view.min(len - 1))
    }

    pub(crate) fn active_view_kind(&self) -> ViewKind {
        let idx = self.active_view_index();
        self.spec
            .as_ref()
            .and_then(|s| s.views.get(idx))
            .map_or(ViewKind::Table, |v| v.kind)
    }

    pub(crate) fn active_scroll(&self) -> (f32, f64) {
        let Some(doc) = self.doc else {
            return (0.0, 0.0);
        };
        let idx = self.active_view_index();
        self.doc_states
            .get(&doc)
            .and_then(|s| s.view_ui(idx))
            .map_or((0.0, 0.0), |v| v.scroll)
    }

    pub(crate) fn active_scroll_mut(&mut self) -> Option<&mut (f32, f64)> {
        let doc = self.doc?;
        let idx = self.active_view_index();
        Some(
            &mut self
                .doc_states
                .entry(doc)
                .or_default()
                .view_ui_mut(idx)
                .scroll,
        )
    }

    pub(crate) fn active_search_field(&mut self) -> Option<&mut TextField> {
        let doc = self.doc?;
        let idx = self.active_view_index();
        Some(
            &mut self
                .doc_states
                .entry(doc)
                .or_default()
                .view_ui_mut(idx)
                .search,
        )
    }

    pub(crate) fn active_search_field_ref(&self) -> Option<&TextField> {
        let doc = self.doc?;
        let idx = self.active_view_index();
        self.doc_states.get(&doc)?.view_ui(idx).map(|v| &v.search)
    }

    pub(crate) fn active_filter_field(&mut self) -> Option<&mut TextField> {
        let BasePopover::Filter(state) = &mut self.popover else {
            return None;
        };
        let row_idx = state.editing_row?;
        state.rows.get_mut(row_idx).map(|r| &mut r.field)
    }

    pub(crate) fn active_filter_field_ref(&self) -> Option<&TextField> {
        let BasePopover::Filter(state) = &self.popover else {
            return None;
        };
        let row_idx = state.editing_row?;
        state.rows.get(row_idx).map(|r| &r.field)
    }

    pub(crate) fn prop_kind(&self, prop: &PropRef) -> Option<Kind> {
        match prop {
            PropRef::Note(name) => self.field_kinds.get(name).copied(),
            PropRef::File(_) | PropRef::Formula(_) => None,
        }
    }
}

impl App {
    pub(crate) fn base_visible(&self) -> bool {
        !self.settings.standalone
            && !self.settings.open
            && !self.library_shown()
            && self.editor.active().is_some_and(|doc| {
                !doc.is_pending()
                    && doc.preview_kind() == Some(PreviewKind::Base)
                    && (doc.preview_mode() == PreviewMode::Preview
                        || (doc.preview_mode() == PreviewMode::Split && self.layout.split.w > 0.0))
            })
    }

    pub(crate) fn base_area(&self) -> Option<Rect> {
        let doc = self.editor.active()?;
        if doc.is_pending() || doc.preview_kind() != Some(PreviewKind::Base) {
            return None;
        }
        if doc.preview_mode() == PreviewMode::Preview {
            Some(self.layout.editor)
        } else if doc.preview_mode() == PreviewMode::Split && self.layout.split.w > 0.0 {
            Some(self.layout.split)
        } else {
            None
        }
    }

    pub(crate) fn base_at(&self, x: f32, y: f32) -> Option<Target> {
        if !self.base_visible() {
            return None;
        }
        let area = self.base_area()?;
        if let Some(edit) = &self.preview.base.cell_edit {
            if !edit.choice_hits.is_empty() && edit.popover_rect.contains(x, y) {
                if let Some(&(_, opt_idx)) = edit
                    .choice_hits
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(x, y))
                {
                    return Some(Target::ChoiceOption(opt_idx));
                }
                return Some(Target::Body);
            }
            if edit.anchor.contains(x, y) {
                return Some(Target::CellEdit(edit.record_index, edit.col_index));
            }
        }
        let pop_rect = self.preview.base.layout.popover_rect;
        if !matches!(self.preview.base.popover, BasePopover::None) && pop_rect.contains(x, y) {
            if let Some(&(_, target)) = self
                .preview
                .base
                .layout
                .popover_hits
                .iter()
                .rev()
                .find(|(r, _)| r.contains(x, y))
            {
                return Some(target);
            }
            return Some(match self.preview.base.popover {
                BasePopover::Filter(_) => Target::FilterPanel,
                BasePopover::Properties(_) => Target::PropertiesPanel,
                BasePopover::None => Target::Body,
            });
        }
        if !area.contains(x, y) {
            return None;
        }
        if let Some(&(_, target)) = self
            .preview
            .base
            .layout
            .hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
        {
            return Some(target);
        }
        Some(Target::Body)
    }

    pub(in crate::app) fn base_header_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.base_visible() {
            return None;
        }
        self.preview
            .base
            .layout
            .header_hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|&(_, col)| col)
    }

    pub(in crate::app) fn base_view_tab_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.base_visible() {
            return None;
        }
        self.preview
            .base
            .layout
            .view_tab_hits
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|&(_, idx)| idx)
    }

    pub(in crate::app) fn advance_base(&mut self) {
        let active = self.editor.active().filter(|doc| {
            !doc.is_pending()
                && doc.preview_kind() == Some(PreviewKind::Base)
                && matches!(
                    doc.preview_mode(),
                    PreviewMode::Preview | PreviewMode::Split
                )
        });
        let Some(doc) = active else {
            if self.preview.base.cell_edit.is_some()
                || !matches!(self.preview.base.popover, BasePopover::None)
            {
                self.preview.base.cell_edit = None;
                self.preview.base.popover = BasePopover::None;
                if matches!(
                    self.focus,
                    crate::app::Focus::BaseCell
                        | crate::app::Focus::BaseSearch
                        | crate::app::Focus::BaseFilterValue
                ) {
                    self.focus = crate::app::Focus::Editor;
                }
            }
            return;
        };

        let (doc_id, rev, doc_path, source) = (
            doc.id,
            doc.revision,
            doc.path.clone(),
            doc.text().substring(0, doc.text().end_pos()),
        );

        let doc_changed = self.preview.base.doc != Some(doc_id);
        let rev_changed = self.preview.base.checked_rev != Some(rev);
        if doc_changed || rev_changed {
            self.preview.base.doc = Some(doc_id);
            self.preview.base.checked_rev = Some(rev);
            if doc_changed {
                self.preview.base.cell_edit = None;
                self.preview.base.popover = BasePopover::None;
            }
            match BaseSpec::parse(&source) {
                Ok(spec) => {
                    self.preview.base.spec = Some(spec);
                    self.preview.base.parse_error = None;
                }
                Err(err) => {
                    self.preview.base.spec = None;
                    self.preview.base.parse_error = Some(err.message);
                }
            }
            self.preview.base.bump_eval();
        }

        self.sync_base_records(doc_path.as_deref());

        let view_idx = self.preview.base.active_view_index();
        let eval_key = (doc_id, view_idx, self.preview.base.eval_gen);
        if self.preview.base.eval_key != Some(eval_key) {
            self.preview.base.eval_key = Some(eval_key);
            if let Some(spec) = &self.preview.base.spec {
                let overrides = self
                    .preview
                    .base
                    .doc_states
                    .get(&doc_id)
                    .and_then(|s| s.view_ui(view_idx))
                    .map(PerViewUi::overrides)
                    .unwrap_or_default();
                let eval = evaluate_view(spec, view_idx, &self.preview.base.records, &overrides);
                self.ensure_base_covers(&eval);
                self.preview.base.evaluated = Some(eval);
            } else {
                self.preview.base.evaluated = None;
            }
        }
    }

    pub(crate) fn sync_base_records(&mut self, doc_path: Option<&Path>) {
        let desired_root = self.base_query_root(doc_path);
        if self.preview.base.query_root != desired_root {
            self.preview.base.query_root = desired_root;
            self.preview.base.records_dirty = true;
            self.preview.base.disk_cache.clear();
            self.preview.base.embed_base_cache.clear();
            self.preview.base.covers.clear();
            self.preview.base.bump_eval();
        }

        if let Some(root) = self.preview.base.query_root.clone() {
            let current_open = self.collect_open_note_revs(&root);
            if current_open != self.preview.base.open_revs {
                self.preview.base.open_revs = current_open;
                self.preview.base.records_dirty = true;
                self.preview.base.bump_eval();
            }
            if self.preview.base.records_dirty {
                self.rebuild_base_records(&root);
                self.preview.base.records_dirty = false;
                self.preview.base.bump_eval();
            }
        } else if !self.preview.base.records.is_empty() {
            self.preview.base.records.clear();
            self.preview.base.record_paths.clear();
            self.preview.base.field_kinds.clear();
            self.preview.base.field_options.clear();
            self.preview.base.bump_eval();
        }
    }

    pub(crate) fn base_query_root(&self, doc_path: Option<&Path>) -> Option<PathBuf> {
        let lib = self.library_root().map(Path::to_path_buf);
        match (lib, doc_path) {
            (Some(root), Some(path)) => {
                let canon_root = plinth_config::files::canonicalize(&root).unwrap_or(root.clone());
                let canon_path =
                    plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                if canon_path.starts_with(&canon_root) || path.starts_with(&root) {
                    Some(root)
                } else {
                    path.parent().map(Path::to_path_buf)
                }
            }
            (Some(root), None) => Some(root),
            (None, Some(path)) => path.parent().map(Path::to_path_buf),
            (None, None) => None,
        }
    }

    fn collect_open_note_revs(&self, root: &Path) -> Vec<(PathBuf, u64)> {
        let canon_root =
            plinth_config::files::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let mut revs: Vec<(PathBuf, u64)> = self
            .editor
            .documents
            .iter()
            .filter_map(|doc| {
                let path = doc.path.as_deref()?;
                if !plinth_preview::markdown::is_markdown(path) {
                    return None;
                }
                let canon =
                    plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                (canon.starts_with(&canon_root) || path.starts_with(root))
                    .then_some((canon, doc.revision))
            })
            .collect();
        revs.sort_by(|a, b| a.0.cmp(&b.0));
        revs
    }

    fn rebuild_base_records(&mut self, root: &Path) {
        let canon_root =
            plinth_config::files::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let mut open_docs: HashMap<PathBuf, (String, u64)> = HashMap::new();
        for doc in &self.editor.documents {
            if let Some(path) = doc.path.as_deref()
                && plinth_preview::markdown::is_markdown(path)
            {
                let canon =
                    plinth_config::files::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
                if canon.starts_with(&canon_root) || path.starts_with(root) {
                    open_docs.insert(
                        canon,
                        (doc.text().substring(0, doc.text().end_pos()), doc.revision),
                    );
                }
            }
        }

        let mut paths = Vec::new();
        collect_markdown_files(root, &mut paths);
        paths.sort();

        let mut records = Vec::with_capacity(paths.len());
        let mut record_paths = Vec::with_capacity(paths.len());
        for path in paths {
            let canon = plinth_config::files::canonicalize(&path).unwrap_or_else(|_| path.clone());
            let rel = path
                .strip_prefix(root)
                .ok()
                .or_else(|| canon.strip_prefix(&canon_root).ok())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| {
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                });

            let meta = fs::metadata(&path).ok();
            let len = meta.map_or(0, |m| m.len);
            let stamp = meta.and_then(|m| m.modified);
            let mtime_secs = stamp.map_or(0, |s| s.secs);
            let mtime_display = stamp.map_or_else(String::new, format_stamp);

            if let Some((text, _)) = open_docs.get(&canon) {
                let rec = NoteRecord::from_source(
                    rel,
                    text.len() as u64,
                    mtime_secs,
                    mtime_display,
                    text,
                );
                records.push(rec);
                record_paths.push(path);
                continue;
            }

            if meta.is_some_and(|m| m.cloud_placeholder) {
                continue;
            }

            if let Some((cached_stamp, cached_len, cached_rec)) =
                self.preview.base.disk_cache.get(&path)
                && *cached_stamp == stamp
                && *cached_len == len
            {
                records.push(cached_rec.clone());
                record_paths.push(path);
                continue;
            }

            if let Ok(text) = fs::read_to_string(&path) {
                let rec = NoteRecord::from_source(rel, len, mtime_secs, mtime_display, &text);
                self.preview
                    .base
                    .disk_cache
                    .insert(path.clone(), (stamp, len, rec.clone()));
                records.push(rec);
                record_paths.push(path);
            }
        }

        self.compute_field_metadata(&records);
        self.preview.base.records = records;
        self.preview.base.record_paths = record_paths;
    }

    fn compute_field_metadata(&mut self, records: &[NoteRecord]) {
        let imported = self.imported_property_types();
        let mut kind_votes: HashMap<String, Vec<Kind>> = HashMap::new();
        let mut option_sets: HashMap<String, Vec<String>> = HashMap::new();

        for rec in records {
            for field in &rec.fields {
                if field.name.is_empty() {
                    continue;
                }
                kind_votes
                    .entry(field.name.clone())
                    .or_default()
                    .push(field.kind);

                let opts = option_sets.entry(field.name.clone()).or_default();
                if let Some(items) = properties::list_items(&field.input) {
                    for item in items {
                        if !item.is_empty() && !opts.contains(&item) && opts.len() < 40 {
                            opts.push(item);
                        }
                    }
                } else if matches!(field.kind, Kind::Select | Kind::Text)
                    && !field.input.trim().is_empty()
                {
                    let val = field.input.trim().to_owned();
                    if !opts.contains(&val) && opts.len() < 40 {
                        opts.push(val);
                    }
                }
            }
        }

        let mut field_kinds = HashMap::new();
        for (name, votes) in kind_votes {
            let resolved = self
                .configured_property_kind(&name)
                .or_else(|| Self::imported_property_kind(imported.as_deref(), &name))
                .unwrap_or_else(|| dominant_kind(&votes));
            field_kinds.insert(name, resolved);
        }

        // Also seed types explicitly registered in notebook schema / .obsidian/types.json
        // even when no note currently contains the key.
        if let Some(types_obj) = imported
            .as_deref()
            .and_then(plinth_config::Json::as_object)
            .and_then(|o| o.get("types"))
            .and_then(plinth_config::Json::as_object)
        {
            for (k, v) in types_obj {
                if let Some(kind) = v.as_str().and_then(Kind::from_id) {
                    field_kinds.entry(k.clone()).or_insert(kind);
                }
            }
        }
        if let Some(spec_obj) = self
            .state
            .note_property_schema
            .get(&self.property_scope())
            .and_then(plinth_config::Json::as_object)
        {
            for (k, v) in spec_obj {
                if let Some(kind) = v
                    .as_object()
                    .and_then(|o| o.get("kind"))
                    .and_then(plinth_config::Json::as_str)
                    .and_then(Kind::from_id)
                {
                    field_kinds.insert(k.clone(), kind);
                }
                if let Some(items) = v
                    .as_object()
                    .and_then(|o| o.get("options"))
                    .and_then(plinth_config::Json::as_array)
                {
                    let opts = option_sets.entry(k.clone()).or_default();
                    for item in items.iter().filter_map(plinth_config::Json::as_str) {
                        if !opts.iter().any(|s| s == item) {
                            opts.push(item.to_owned());
                        }
                    }
                }
            }
        }

        for opts in option_sets.values_mut() {
            opts.sort();
        }
        self.preview.base.field_kinds = field_kinds;
        self.preview.base.field_options = option_sets;
    }

    fn ensure_base_covers(&mut self, eval: &EvaluatedView) {
        let Some(root) = self.preview.base.query_root.clone() else {
            return;
        };
        let canon_root = plinth_config::files::canonicalize(&root).unwrap_or_else(|_| root.clone());
        for group in &eval.groups {
            for row in &group.rows {
                let Some(raw) = &row.cover else {
                    continue;
                };
                if self.preview.base.covers.contains_key(raw) {
                    continue;
                }
                let note_parent = self
                    .preview
                    .base
                    .record_paths
                    .get(row.record_index)
                    .and_then(|p| p.parent())
                    .unwrap_or(&root);
                let resolved = resolve_cover_path(&root, &canon_root, note_parent, raw);
                let pixels = resolved.and_then(|p| decode_cover(&p));
                self.preview.base.covers.insert(raw.clone(), pixels);
            }
        }
    }

    pub(crate) fn resolve_base_file_path(
        &self,
        doc_path: Option<&Path>,
        target: &str,
    ) -> Option<PathBuf> {
        let rel = Path::new(target.trim());
        let root = self.base_query_root(doc_path);
        let canon_root = root
            .as_deref()
            .map(|r| plinth_config::files::canonicalize(r).unwrap_or_else(|_| r.to_path_buf()));

        if let Some(doc_parent) = doc_path.and_then(Path::parent) {
            let cand = doc_parent.join(rel);
            if fs::is_file(&cand) {
                return Some(plinth_config::files::canonicalize(&cand).unwrap_or(cand));
            }
        }
        if let Some(root) = root.as_deref() {
            let cand = root.join(rel);
            if fs::is_file(&cand) {
                return Some(plinth_config::files::canonicalize(&cand).unwrap_or(cand));
            }
        }
        if rel.components().count() == 1
            && let (Some(croot), Some(fname)) = (canon_root.as_deref(), rel.file_name())
        {
            return find_asset_in_dir(croot, fname, 0);
        }
        None
    }

    pub(crate) fn prepare_markdown_base_resolver(
        &mut self,
        doc_path: Option<&Path>,
        parsed: &plinth_preview::markdown::Markdown,
    ) -> Option<MarkdownBaseEmbedResolver> {
        if !markdown_has_base_embeds(parsed) {
            return None;
        }
        self.sync_base_records(doc_path);
        let root = self.preview.base.query_root.clone();
        let canon_root = root
            .as_deref()
            .map(|r| plinth_config::files::canonicalize(r).unwrap_or_else(|_| r.to_path_buf()));

        let this_record = self.editor.active().and_then(|doc| {
            let rope = doc.text().rope()?;
            let text = rope.to_string();
            let p = doc.path.as_deref().or(doc_path)?;
            let rel = match (&root, &canon_root) {
                (Some(r), Some(cr)) => {
                    let cp =
                        plinth_config::files::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                    p.strip_prefix(r)
                        .ok()
                        .or_else(|| cp.strip_prefix(cr).ok())
                        .map(|rp| rp.to_string_lossy().into_owned())
                        .unwrap_or_else(|| {
                            p.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        })
                }
                _ => p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            };
            Some(NoteRecord::from_source(
                rel,
                text.len() as u64,
                0,
                "",
                &text,
            ))
        });

        let targets = collect_markdown_base_targets(parsed);
        let mut file_specs = HashMap::new();
        for target in targets {
            let key = target.to_ascii_lowercase();
            if file_specs.contains_key(&key) {
                continue;
            }
            let Some(resolved) = self.resolve_base_file_path(doc_path, &target) else {
                file_specs.insert(
                    key,
                    Err((
                        target.clone(),
                        plinth_i18n::t!("base-embed-not-found").to_owned(),
                        None,
                    )),
                );
                continue;
            };
            let title = resolved
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&target)
                .to_owned();
            let resolved_canon =
                plinth_config::files::canonicalize(&resolved).unwrap_or_else(|_| resolved.clone());

            let open_src = self.editor.documents.iter().find_map(|d| {
                let p = d.path.as_deref()?;
                let c = plinth_config::files::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                (c == resolved_canon || p == resolved)
                    .then(|| d.text().substring(0, d.text().end_pos()))
            });

            let parsed_spec = if let Some(src) = open_src {
                BaseSpec::parse(&src).map_err(|e| e.message)
            } else {
                let meta = fs::metadata(&resolved).ok();
                let len = meta.map_or(0, |m| m.len);
                let stamp = meta.and_then(|m| m.modified);
                if let Some((cs, cl, cached)) = self.preview.base.embed_base_cache.get(&resolved)
                    && *cs == stamp
                    && *cl == len
                {
                    cached
                        .as_ref()
                        .map(|(_, s)| s.clone())
                        .map_err(Clone::clone)
                } else {
                    let loaded = fs::read_to_string(&resolved)
                        .map_err(|e| e.to_string())
                        .and_then(|src| {
                            BaseSpec::parse(&src)
                                .map(|s| (src, s))
                                .map_err(|e| e.message)
                        });
                    let out = loaded
                        .as_ref()
                        .map(|(_, s)| s.clone())
                        .map_err(Clone::clone);
                    self.preview
                        .base
                        .embed_base_cache
                        .insert(resolved.clone(), (stamp, len, loaded));
                    out
                }
            };

            match parsed_spec {
                Ok(spec) => {
                    file_specs.insert(key, Ok((title, target.clone(), spec)));
                }
                Err(msg) => {
                    file_specs.insert(key, Err((title, msg, Some(target.clone()))));
                }
            }
        }

        Some(MarkdownBaseEmbedResolver {
            records: self.preview.base.records.clone(),
            record_paths: self.preview.base.record_paths.clone(),
            query_root: root,
            canon_root,
            this_record,
            embed_views: self.preview.base.embed_views.clone(),
            file_specs,
        })
    }
}

pub(crate) struct MarkdownBaseEmbedResolver {
    records: Vec<NoteRecord>,
    record_paths: Vec<PathBuf>,
    query_root: Option<PathBuf>,
    canon_root: Option<PathBuf>,
    this_record: Option<NoteRecord>,
    embed_views: HashMap<String, usize>,
    file_specs: HashMap<String, ResolvedEmbedSpec>,
}

impl MarkdownBaseEmbedResolver {
    fn build_ready(
        &self,
        embed_key: String,
        title: String,
        source_url: Option<String>,
        spec: &BaseSpec,
        active_view: usize,
    ) -> plinth_typeset::BaseEmbedResult {
        let idx = active_view.min(spec.views.len().saturating_sub(1));
        let evaluated = evaluate_view_with_this(
            spec,
            idx,
            &self.records,
            &ViewOverrides::default(),
            self.this_record.as_ref(),
        );
        let mut cover_paths = HashMap::new();
        if let (Some(root), Some(canon_root)) =
            (self.query_root.as_deref(), self.canon_root.as_deref())
        {
            for group in &evaluated.groups {
                for row in &group.rows {
                    let Some(raw) = &row.cover else {
                        continue;
                    };
                    if cover_paths.contains_key(raw) {
                        continue;
                    }
                    let note_parent = self
                        .record_paths
                        .get(row.record_index)
                        .and_then(|p| p.parent())
                        .unwrap_or(root);
                    if let Some(resolved) = resolve_cover_path(root, canon_root, note_parent, raw) {
                        cover_paths.insert(raw.clone(), resolved);
                    }
                }
            }
        }
        let view = &spec.views[idx];
        let views = spec
            .views
            .iter()
            .map(|v| (v.name.clone(), v.kind))
            .collect();
        plinth_typeset::BaseEmbedResult::Ready(Box::new(plinth_typeset::BaseEmbedData {
            embed_key,
            title,
            source_url,
            views,
            active_view: idx,
            view_kind: view.kind,
            card_size: view.card_size,
            column_sizes: view.column_sizes.clone(),
            evaluated,
            cover_paths,
        }))
    }
}

impl plinth_typeset::BaseEmbedResolver for MarkdownBaseEmbedResolver {
    fn resolve_inline(&self, yaml: &str) -> plinth_typeset::BaseEmbedResult {
        let hash = yaml.bytes().fold(14_695_981_039_346_656_037_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(1_099_511_628_211)
        });
        let embed_key = format!("inline:{hash:016x}");
        match BaseSpec::parse(yaml) {
            Ok(spec) => {
                let idx = self.embed_views.get(&embed_key).copied().unwrap_or(0);
                self.build_ready(embed_key, String::new(), None, &spec, idx)
            }
            Err(err) => plinth_typeset::BaseEmbedResult::Error {
                title: plinth_i18n::t!("base-parse-error").to_owned(),
                message: err.message,
                source_url: None,
            },
        }
    }

    fn resolve_file(
        &self,
        target: &str,
        view_name: Option<&str>,
    ) -> plinth_typeset::BaseEmbedResult {
        let embed_key = match view_name {
            Some(v) => format!("file:{target}#{v}"),
            None => format!("file:{target}"),
        };
        let lookup = target.to_ascii_lowercase();
        match self.file_specs.get(&lookup) {
            Some(Ok((title, src, spec))) => {
                let idx = self
                    .embed_views
                    .get(&embed_key)
                    .copied()
                    .unwrap_or_else(|| spec.resolve_view_index(view_name));
                self.build_ready(embed_key, title.clone(), Some(src.clone()), spec, idx)
            }
            Some(Err((title, message, source_url))) => plinth_typeset::BaseEmbedResult::Error {
                title: title.clone(),
                message: message.clone(),
                source_url: source_url.clone(),
            },
            None => plinth_typeset::BaseEmbedResult::Error {
                title: target.to_owned(),
                message: plinth_i18n::t!("base-embed-not-found").to_owned(),
                source_url: None,
            },
        }
    }
}

pub(crate) fn markdown_has_base_embeds(parsed: &plinth_preview::markdown::Markdown) -> bool {
    fn walk(blocks: &[plinth_preview::markdown::Block]) -> bool {
        use plinth_preview::markdown::Block;
        blocks.iter().any(|b| match b {
            Block::Code { lang, .. } if lang.eq_ignore_ascii_case("base") => true,
            Block::Paragraph(inline)
                if inline.images.len() == 1
                    && inline.text.trim() == "\u{FFFC}"
                    && parse_base_embed_url(&inline.images[0].url).is_some() =>
            {
                true
            }
            Block::Quote(_, inner)
            | Block::Footnote(_, inner)
            | Block::Details { blocks: inner, .. } => walk(inner),
            Block::List(_, items) => items.iter().any(|item| walk(&item.blocks)),
            _ => false,
        })
    }
    walk(&parsed.blocks)
}

fn collect_markdown_base_targets(parsed: &plinth_preview::markdown::Markdown) -> Vec<String> {
    fn walk(blocks: &[plinth_preview::markdown::Block], out: &mut Vec<String>) {
        use plinth_preview::markdown::Block;
        for b in blocks {
            match b {
                Block::Paragraph(inline)
                    if inline.images.len() == 1 && inline.text.trim() == "\u{FFFC}" =>
                {
                    if let Some((target, _)) = parse_base_embed_url(&inline.images[0].url) {
                        out.push(target);
                    }
                }
                Block::Quote(_, inner)
                | Block::Footnote(_, inner)
                | Block::Details { blocks: inner, .. } => walk(inner, out),
                Block::List(_, items) => {
                    for item in items {
                        walk(&item.blocks, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&parsed.blocks, &mut out);
    out
}

fn collect_markdown_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_SCANNED_NOTES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name_str = entry.name.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let path = entry.path();
        match entry.kind {
            fs::Kind::Dir => collect_markdown_files(&path, out),
            fs::Kind::File if plinth_preview::markdown::is_markdown(&path) => {
                out.push(path);
                if out.len() >= MAX_SCANNED_NOTES {
                    return;
                }
            }
            _ => {}
        }
    }
}

fn dominant_kind(votes: &[Kind]) -> Kind {
    let mut best = votes.first().copied().unwrap_or(Kind::Text);
    let mut best_score = 0usize;
    for &k in votes {
        let score = votes.iter().filter(|&&v| v == k).count();
        if score > best_score {
            best = k;
            best_score = score;
        }
    }
    best
}

/// Return a `[[Note]]` style translated label for a visual [`FilterOp`].
pub(crate) fn filter_op_label(op: FilterOp) -> &'static str {
    use FilterOp::*;
    match op {
        Is => plinth_i18n::t!("base-op-is"),
        IsNot => plinth_i18n::t!("base-op-is-not"),
        Contains => plinth_i18n::t!("base-op-contains"),
        NotContains => plinth_i18n::t!("base-op-not-contains"),
        IsEmpty => plinth_i18n::t!("base-op-is-empty"),
        IsNotEmpty => plinth_i18n::t!("base-op-is-not-empty"),
        Gt => plinth_i18n::t!("base-op-gt"),
        Gte => plinth_i18n::t!("base-op-gte"),
        Lt => plinth_i18n::t!("base-op-lt"),
        Lte => plinth_i18n::t!("base-op-lte"),
        InFolder => plinth_i18n::t!("base-op-in-folder"),
    }
}

pub(in crate::app) fn resolve_cover_path(
    root: &Path,
    canon_root: &Path,
    note_dir: &Path,
    raw: &str,
) -> Option<PathBuf> {
    let inner = properties::wikilink_target(raw)
        .or_else(|| raw.strip_prefix("![[").and_then(|s| s.strip_suffix("]]")))
        .unwrap_or(raw)
        .split('|')
        .next()?
        .trim();
    if inner.is_empty() || base::is_base(Path::new(inner)) {
        return None;
    }
    let rel = Path::new(inner);
    let candidates = [note_dir.join(rel), root.join(rel)];
    for cand in candidates {
        if let Ok(canon) = plinth_config::files::canonicalize(&cand)
            && canon.starts_with(canon_root)
            && fs::is_file(&canon)
        {
            return Some(canon);
        }
    }
    if rel.components().count() == 1
        && let Some(target_name) = rel.file_name()
    {
        return find_asset_in_dir(canon_root, target_name, 0);
    }
    None
}

fn find_asset_in_dir(dir: &Path, target: &std::ffi::OsStr, depth: usize) -> Option<PathBuf> {
    if depth > 6 {
        return None;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return None;
    };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let name_str = entry.name.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let path = entry.path();
        match entry.kind {
            fs::Kind::File if entry.name == target => return Some(path),
            fs::Kind::Dir => subdirs.push(path),
            _ => {}
        }
    }
    for sub in subdirs {
        if let Some(found) = find_asset_in_dir(&sub, target, depth + 1) {
            return Some(found);
        }
    }
    None
}

fn decode_cover(path: &Path) -> Option<Pixels> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.cloud_placeholder || meta.len as usize > COVER_MAX_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if image::is_svg(path) {
        let text = std::str::from_utf8(&bytes).ok()?;
        svg::thumbnail(
            text,
            Some(crate::app::preview::images::system_glyphs()),
            COVER_EDGE,
        )
        .ok()
    } else if image::is_image(path) {
        image::decode_thumbnail(path, &bytes, COVER_EDGE).ok()
    } else {
        None
    }
}

fn format_stamp(stamp: Stamp) -> String {
    let secs = stamp.secs;
    if secs <= 0 {
        return String::new();
    }
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    // Civil date from Unix days (Howard Hinnant).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{min:02}")
}

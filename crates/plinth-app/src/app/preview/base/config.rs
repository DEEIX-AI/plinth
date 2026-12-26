//! Visual configuration menus, YAML patching, column resize/sort, and Filter/Properties popovers.

use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::{App, Focus};
use crate::field::TextField;
use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_editor::PreviewKind;
use plinth_i18n::t;
use plinth_preview::base::{
    BasePatchOp, FilterItem, FilterOp, GroupRule, PropRef, SortDir, SortRule, SummaryOp, ViewKind,
    VisualFilters, patch_base_yaml,
};

use super::{
    BaseMenu, BaseMenuKind, BasePopover, FilterPopoverState, FilterRowUi, PropertiesPopoverState,
    PropertyToggleItem,
};

impl App {
    pub(in crate::app) fn base_context_menu(&mut self, x: f32, y: f32) -> Option<BaseMenu> {
        let doc = self.editor.active()?;
        let spec = self.preview.base.spec.as_ref()?;
        let view_count = spec.views.len();
        if let Some(view_idx) = self.base_view_tab_at(x, y) {
            let view = spec.views.get(view_idx)?;
            return Some(BaseMenu {
                doc: doc.id,
                revision: doc.revision,
                view_index: view_idx,
                kind: BaseMenuKind::ViewTab(view_idx),
                col_key: String::new(),
                col_label: view.name.clone(),
                col_index: 0,
                col_count: 0,
                is_note_prop: false,
                note_keys: Vec::new(),
                active_group: None,
                active_sort: None,
                active_summary: None,
                view_kind: view.kind,
                view_count,
                prop_choices: Vec::new(),
                active_filter_prop: None,
                active_filter_op: None,
            });
        }
        let col_idx = self.base_header_at(x, y)?;
        let eval = self.preview.base.evaluated.as_ref()?;
        let col = eval.columns.get(col_idx)?;
        let active_sort = eval
            .active_sort
            .first()
            .filter(|s| PropRef::parse(&s.property).canonical_key() == col.key)
            .map(|s| s.direction);
        let active_summary = eval.summary_ops.get(col_idx).copied().flatten();
        let active_group = eval
            .active_group
            .as_ref()
            .map(|g| PropRef::parse(&g.property).canonical_key());
        let view_kind = spec
            .views
            .get(eval.view_index)
            .map_or(ViewKind::Table, |v| v.kind);
        Some(BaseMenu {
            doc: doc.id,
            revision: doc.revision,
            view_index: eval.view_index,
            kind: BaseMenuKind::Column(col_idx),
            col_key: col.key.clone(),
            col_label: col.label.clone(),
            col_index: col_idx,
            col_count: eval.columns.len(),
            is_note_prop: col.prop.note_key().is_some(),
            note_keys: eval.available_note_keys.clone(),
            active_group,
            active_sort,
            active_summary,
            view_kind,
            view_count,
            prop_choices: Vec::new(),
            active_filter_prop: None,
            active_filter_op: None,
        })
    }

    pub(super) fn build_base_group_menu(&self) -> Option<BaseMenu> {
        let doc = self.editor.active()?;
        if doc.preview_kind() != Some(PreviewKind::Base) {
            return None;
        }
        let eval = self.preview.base.evaluated.as_ref()?;
        let active_group = eval
            .active_group
            .as_ref()
            .map(|g| PropRef::parse(&g.property).canonical_key());
        Some(BaseMenu {
            doc: doc.id,
            revision: doc.revision,
            view_index: eval.view_index,
            kind: BaseMenuKind::Group,
            col_key: String::new(),
            col_label: String::new(),
            col_index: 0,
            col_count: eval.columns.len(),
            is_note_prop: false,
            note_keys: eval.available_note_keys.clone(),
            active_group,
            active_sort: None,
            active_summary: None,
            view_kind: ViewKind::Table,
            view_count: self.preview.base.spec.as_ref().map_or(1, |s| s.views.len()),
            prop_choices: Vec::new(),
            active_filter_prop: None,
            active_filter_op: None,
        })
    }

    pub(super) fn build_base_add_view_menu(&self) -> Option<BaseMenu> {
        let doc = self.editor.active()?;
        if doc.preview_kind() != Some(PreviewKind::Base) {
            return None;
        }
        let spec = self.preview.base.spec.as_ref()?;
        let view_idx = self.preview.base.active_view_index();
        Some(BaseMenu {
            doc: doc.id,
            revision: doc.revision,
            view_index: view_idx,
            kind: BaseMenuKind::AddView,
            col_key: String::new(),
            col_label: String::new(),
            col_index: 0,
            col_count: 0,
            is_note_prop: false,
            note_keys: Vec::new(),
            active_group: None,
            active_sort: None,
            active_summary: None,
            view_kind: ViewKind::Table,
            view_count: spec.views.len(),
            prop_choices: Vec::new(),
            active_filter_prop: None,
            active_filter_op: None,
        })
    }

    pub(super) fn build_base_filter_menu(
        &self,
        row_idx: usize,
        pick_prop: bool,
    ) -> Option<BaseMenu> {
        let doc = self.editor.active()?;
        let BasePopover::Filter(state) = &self.preview.base.popover else {
            return None;
        };
        let row = state.rows.get(row_idx)?;
        let prop_choices = if pick_prop {
            self.base_property_choices()
        } else {
            Vec::new()
        };
        Some(BaseMenu {
            doc: doc.id,
            revision: doc.revision,
            view_index: state.view_index,
            kind: if pick_prop {
                BaseMenuKind::FilterProperty(row_idx)
            } else {
                BaseMenuKind::FilterOperator(row_idx)
            },
            col_key: String::new(),
            col_label: String::new(),
            col_index: 0,
            col_count: 0,
            is_note_prop: false,
            note_keys: Vec::new(),
            active_group: None,
            active_sort: None,
            active_summary: None,
            view_kind: ViewKind::Table,
            view_count: self.preview.base.spec.as_ref().map_or(1, |s| s.views.len()),
            prop_choices,
            active_filter_prop: Some(row.property.clone()),
            active_filter_op: Some(row.op),
        })
    }

    pub(in crate::app) fn base_menu_entries(&self, menu: &BaseMenu) -> Vec<MenuEntry> {
        use MenuCommand::*;
        use MenuEntry::{Item, Separator, Submenu};

        match menu.kind {
            BaseMenuKind::Column(_) => {
                let mut entries = vec![
                    Item(BaseSortAsc, true),
                    Item(BaseSortDesc, true),
                    Item(BaseSortClear, menu.active_sort.is_some()),
                    Separator,
                    Item(BaseGroupColumn, true),
                    Item(BaseGroupClear, menu.active_group.is_some()),
                ];
                let mut sum_entries = vec![Item(BaseSummary(None), true), Separator];
                sum_entries.extend(
                    SummaryOp::ALL
                        .into_iter()
                        .map(|op| Item(BaseSummary(Some(op)), true)),
                );
                entries.push(Separator);
                entries.push(Submenu(t!("base-summary").into(), None, sum_entries));
                entries.push(Separator);
                entries.push(Item(BaseMoveColumnLeft, menu.col_index > 0));
                entries.push(Item(
                    BaseMoveColumnRight,
                    menu.col_index + 1 < menu.col_count,
                ));
                entries.push(Item(BaseHideColumn, menu.col_count > 1));
                entries
            }
            BaseMenuKind::Group => {
                let mut entries = vec![Item(BaseGroupClear, true)];
                if !menu.note_keys.is_empty() {
                    entries.push(Separator);
                    entries.extend(
                        (0..menu.note_keys.len()).map(|i| Item(BaseGroupProperty(i), true)),
                    );
                }
                entries
            }
            BaseMenuKind::ViewTab(_) => {
                vec![
                    Item(BaseViewKind(ViewKind::Table), true),
                    Item(BaseViewKind(ViewKind::Cards), true),
                    Item(BaseViewKind(ViewKind::List), true),
                    Separator,
                    Item(BaseDuplicateView, true),
                    Item(BaseDeleteView, menu.view_count > 1),
                ]
            }
            BaseMenuKind::AddView => {
                vec![
                    Item(BaseAddView(ViewKind::Table), true),
                    Item(BaseAddView(ViewKind::Cards), true),
                    Item(BaseAddView(ViewKind::List), true),
                ]
            }
            BaseMenuKind::FilterProperty(_) => (0..menu.prop_choices.len())
                .map(|i| Item(BaseFilterPickProp(i), true))
                .collect(),
            BaseMenuKind::FilterOperator(_) => FilterOp::ALL
                .into_iter()
                .map(|op| Item(BaseFilterPickOp(op), true))
                .collect(),
        }
    }

    pub(in crate::app) fn run_base_menu(&mut self, menu: BaseMenu, command: MenuCommand) {
        if self.preview.base.doc != Some(menu.doc) {
            return;
        }
        let view_idx = menu.view_index;
        match command {
            MenuCommand::BaseSortAsc => {
                let sort = vec![SortRule {
                    property: menu.col_key,
                    direction: SortDir::Asc,
                }];
                if self.apply_base_patch(BasePatchOp::SetSort {
                    view_index: view_idx,
                    sort,
                }) && let Some(ui) = self
                    .preview
                    .base
                    .doc_states
                    .get_mut(&menu.doc)
                    .and_then(|s| s.per_view.get_mut(&view_idx))
                {
                    ui.sort = None;
                }
            }
            MenuCommand::BaseSortDesc => {
                let sort = vec![SortRule {
                    property: menu.col_key,
                    direction: SortDir::Desc,
                }];
                if self.apply_base_patch(BasePatchOp::SetSort {
                    view_index: view_idx,
                    sort,
                }) && let Some(ui) = self
                    .preview
                    .base
                    .doc_states
                    .get_mut(&menu.doc)
                    .and_then(|s| s.per_view.get_mut(&view_idx))
                {
                    ui.sort = None;
                }
            }
            MenuCommand::BaseSortClear => {
                if self.apply_base_patch(BasePatchOp::SetSort {
                    view_index: view_idx,
                    sort: Vec::new(),
                }) && let Some(ui) = self
                    .preview
                    .base
                    .doc_states
                    .get_mut(&menu.doc)
                    .and_then(|s| s.per_view.get_mut(&view_idx))
                {
                    ui.sort = None;
                }
            }
            MenuCommand::BaseGroupColumn => {
                let rule = Some(GroupRule {
                    property: menu.col_key,
                    direction: SortDir::Asc,
                });
                if self.apply_base_patch(BasePatchOp::SetGroupBy {
                    view_index: view_idx,
                    group_by: rule,
                }) && let Some(ui) = self
                    .preview
                    .base
                    .doc_states
                    .get_mut(&menu.doc)
                    .and_then(|s| s.per_view.get_mut(&view_idx))
                {
                    ui.group_by = None;
                }
            }
            MenuCommand::BaseGroupClear => {
                if self.apply_base_patch(BasePatchOp::SetGroupBy {
                    view_index: view_idx,
                    group_by: None,
                }) && let Some(ui) = self
                    .preview
                    .base
                    .doc_states
                    .get_mut(&menu.doc)
                    .and_then(|s| s.per_view.get_mut(&view_idx))
                {
                    ui.group_by = None;
                }
            }
            MenuCommand::BaseGroupProperty(idx) => {
                if let Some(key) = menu.note_keys.get(idx).cloned() {
                    let rule = Some(GroupRule {
                        property: key,
                        direction: SortDir::Asc,
                    });
                    if self.apply_base_patch(BasePatchOp::SetGroupBy {
                        view_index: view_idx,
                        group_by: rule,
                    }) && let Some(ui) = self
                        .preview
                        .base
                        .doc_states
                        .get_mut(&menu.doc)
                        .and_then(|s| s.per_view.get_mut(&view_idx))
                    {
                        ui.group_by = None;
                    }
                }
            }
            MenuCommand::BaseSummary(op) => {
                if self.apply_base_patch(BasePatchOp::SetSummary {
                    view_index: view_idx,
                    prop_key: menu.col_key.clone(),
                    op,
                }) && let Some(ui) = self
                    .preview
                    .base
                    .doc_states
                    .get_mut(&menu.doc)
                    .and_then(|s| s.per_view.get_mut(&view_idx))
                {
                    ui.summaries.remove(&menu.col_key);
                }
            }
            MenuCommand::BaseHideColumn => {
                if let Some(eval) = &self.preview.base.evaluated
                    && eval.columns.len() > 1
                {
                    let order: Vec<String> = eval
                        .columns
                        .iter()
                        .enumerate()
                        .filter(|&(i, _)| i != menu.col_index)
                        .map(|(_, c)| c.key.clone())
                        .collect();
                    let _ = self.apply_base_patch(BasePatchOp::SetOrder {
                        view_index: view_idx,
                        order,
                    });
                }
            }
            MenuCommand::BaseMoveColumnLeft => {
                if let Some(eval) = &self.preview.base.evaluated
                    && menu.col_index > 0
                    && menu.col_index < eval.columns.len()
                {
                    let mut order: Vec<String> =
                        eval.columns.iter().map(|c| c.key.clone()).collect();
                    order.swap(menu.col_index - 1, menu.col_index);
                    let _ = self.apply_base_patch(BasePatchOp::SetOrder {
                        view_index: view_idx,
                        order,
                    });
                }
            }
            MenuCommand::BaseMoveColumnRight => {
                if let Some(eval) = &self.preview.base.evaluated
                    && menu.col_index + 1 < eval.columns.len()
                {
                    let mut order: Vec<String> =
                        eval.columns.iter().map(|c| c.key.clone()).collect();
                    order.swap(menu.col_index, menu.col_index + 1);
                    let _ = self.apply_base_patch(BasePatchOp::SetOrder {
                        view_index: view_idx,
                        order,
                    });
                }
            }
            MenuCommand::BaseViewKind(kind) => {
                let _ = self.apply_base_patch(BasePatchOp::SetViewKind {
                    view_index: view_idx,
                    kind,
                });
            }
            MenuCommand::BaseAddView(kind) => {
                let new_name = self.unique_view_name(kind.default_name());
                let order = self
                    .preview
                    .base
                    .evaluated
                    .as_ref()
                    .map(|e| e.columns.iter().take(6).map(|c| c.key.clone()).collect())
                    .unwrap_or_default();
                let new_idx = self.preview.base.spec.as_ref().map_or(0, |s| s.views.len());
                if self.apply_base_patch(BasePatchOp::AddView {
                    kind,
                    name: new_name,
                    order,
                }) {
                    self.preview
                        .base
                        .doc_states
                        .entry(menu.doc)
                        .or_default()
                        .active_view = new_idx;
                }
            }
            MenuCommand::BaseDuplicateView => {
                let base_name = self
                    .preview
                    .base
                    .spec
                    .as_ref()
                    .and_then(|s| s.views.get(view_idx))
                    .map(|v| format!("{} Copy", v.name))
                    .unwrap_or_else(|| "Copy".to_owned());
                let new_name = self.unique_view_name(&base_name);
                if self.apply_base_patch(BasePatchOp::DuplicateView {
                    view_index: view_idx,
                    new_name,
                }) {
                    self.preview
                        .base
                        .doc_states
                        .entry(menu.doc)
                        .or_default()
                        .active_view = view_idx + 1;
                }
            }
            MenuCommand::BaseDeleteView => {
                if self.apply_base_patch(BasePatchOp::DeleteView {
                    view_index: view_idx,
                }) {
                    let count = self
                        .preview
                        .base
                        .spec
                        .as_ref()
                        .map_or(1, |s| s.views.len().max(1));
                    let doc_state = self.preview.base.doc_states.entry(menu.doc).or_default();
                    doc_state.active_view = doc_state.active_view.min(count - 1);
                }
            }
            MenuCommand::BaseFilterPickProp(i) => {
                if let BaseMenuKind::FilterProperty(row_idx) = menu.kind
                    && let Some(prop) = menu.prop_choices.get(i).cloned()
                    && let BasePopover::Filter(state) = &mut self.preview.base.popover
                    && let Some(row) = state.rows.get_mut(row_idx)
                {
                    row.property = prop;
                    self.persist_filter_popover();
                }
            }
            MenuCommand::BaseFilterPickOp(op) => {
                if let BaseMenuKind::FilterOperator(row_idx) = menu.kind
                    && let BasePopover::Filter(state) = &mut self.preview.base.popover
                    && let Some(row) = state.rows.get_mut(row_idx)
                {
                    row.op = op;
                    self.persist_filter_popover();
                }
            }
            _ => return,
        }
        self.preview.base.bump_eval();
        self.advance_base();
        self.request_redraw();
    }

    pub(super) fn cycle_base_column_sort(&mut self, col_idx: usize) {
        let Some(doc) = self.preview.base.doc else {
            return;
        };
        let Some(eval) = &self.preview.base.evaluated else {
            return;
        };
        let Some(col) = eval.columns.get(col_idx) else {
            return;
        };
        let col_key = col.key.clone();
        let view_idx = eval.view_index;
        let current = eval
            .active_sort
            .first()
            .filter(|r| PropRef::parse(&r.property).canonical_key() == col_key);
        let next = match current.map(|r| r.direction) {
            Some(SortDir::Asc) => vec![SortRule {
                property: col_key,
                direction: SortDir::Desc,
            }],
            Some(SortDir::Desc) => Vec::new(),
            None => vec![SortRule {
                property: col_key,
                direction: SortDir::Asc,
            }],
        };
        if self.apply_base_patch(BasePatchOp::SetSort {
            view_index: view_idx,
            sort: next,
        }) && let Some(ui) = self
            .preview
            .base
            .doc_states
            .get_mut(&doc)
            .and_then(|s| s.per_view.get_mut(&view_idx))
        {
            ui.sort = None;
        }
        self.preview.base.bump_eval();
        self.advance_base();
    }

    pub(in crate::app) fn drag_base_col_resize(
        &mut self,
        col_idx: usize,
        start_x: f32,
        start_w: f32,
        x: f32,
    ) {
        let next = (start_w + (x - start_x)).clamp(54.0, 480.0);
        self.preview.base.col_width_preview = Some((col_idx, next));
        self.request_redraw();
    }

    pub(in crate::app) fn finish_base_col_resize(&mut self, col_idx: usize) {
        let Some((c, w)) = self.preview.base.col_width_preview.take() else {
            return;
        };
        if c != col_idx {
            return;
        }
        let Some(eval) = &self.preview.base.evaluated else {
            return;
        };
        let Some(col) = eval.columns.get(col_idx) else {
            return;
        };
        let _ = self.apply_base_patch(BasePatchOp::SetColumnSize {
            view_index: eval.view_index,
            prop_key: col.key.clone(),
            width: w.round() as u32,
        });
    }

    pub(in crate::app) fn apply_base_patch(&mut self, op: BasePatchOp) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        if doc.preview_kind() != Some(PreviewKind::Base) || doc.readonly_reason().is_some() {
            self.flash(t!("properties-cannot-edit"));
            return false;
        }
        let doc_id = doc.id;
        let was_dirty = doc.is_dirty();
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        let old_text = rope.to_string();
        let resize = matches!(op, BasePatchOp::SetColumnSize { .. });
        // Width changes are byte-preserving. Other operations still emit normalized YAML.
        let eol = doc.line_ending.as_str();
        let normalize = !resize && eol != "\n";
        let normalized = normalize.then(|| old_text.replace(eol, "\n"));
        let Ok(patched) = patch_base_yaml(normalized.as_deref().unwrap_or(&old_text), op) else {
            self.flash(if resize {
                t!("properties-cannot-edit")
            } else {
                t!("base-parse-error")
            });
            return false;
        };
        let next_text = if normalize {
            patched.replace('\n', eol)
        } else {
            patched
        };
        if old_text == next_text {
            return true;
        }

        // Compute minimal prefix/suffix char diff so cursor/Undo stay tight.
        let old_chars: Vec<char> = old_text.chars().collect();
        let new_chars: Vec<char> = next_text.chars().collect();
        let mut prefix = 0usize;
        while prefix < old_chars.len()
            && prefix < new_chars.len()
            && old_chars[prefix] == new_chars[prefix]
        {
            prefix += 1;
        }
        let mut old_tail = old_chars.len();
        let mut new_tail = new_chars.len();
        while old_tail > prefix
            && new_tail > prefix
            && old_chars[old_tail - 1] == new_chars[new_tail - 1]
        {
            old_tail -= 1;
            new_tail -= 1;
        }
        let inserted: String = new_chars[prefix..new_tail].iter().collect();
        let Some(doc_mut) = self.editor.active_mut() else {
            return false;
        };
        if !doc_mut.fits_edit(prefix, old_tail) {
            self.flash(t!("properties-cannot-edit"));
            return false;
        }
        let rope = doc_mut.text().rope().unwrap();
        let removed = rope.slice(prefix..old_tail).to_string();
        let inserted_len = new_tail - prefix;
        let map = |pos| {
            if pos >= old_tail {
                pos + inserted_len - (old_tail - prefix)
            } else if pos >= prefix {
                prefix + inserted_len
            } else {
                pos
            }
        };
        let before = doc_mut.selection;
        let after = Selection::new(map(before.anchor), map(before.head));
        doc_mut.collapse_selections();
        doc_mut.apply(Transaction::new(
            vec![Change {
                start: prefix,
                removed,
                inserted,
            }],
            before,
            after,
            EditKind::Other,
        ));
        if !was_dirty {
            self.save_document(doc_id, None);
        }
        self.preview.base.embed_rev = self.preview.base.embed_rev.wrapping_add(1);
        self.advance_base();
        self.request_redraw();
        true
    }

    pub(in crate::app) fn commit_base_filter_value(&mut self) {
        let changed = matches!(
            &self.preview.base.popover,
            BasePopover::Filter(state) if state.editing_row.is_some()
        );
        if changed {
            self.persist_filter_popover();
        }
    }

    pub(in crate::app) fn close_base_popover(&mut self) {
        self.commit_base_filter_value();
        self.preview.base.popover = BasePopover::None;
        if self.focus == Focus::BaseFilterValue {
            self.focus = Focus::Editor;
        }
    }

    pub(super) fn open_base_filter_popover(&mut self) {
        self.close_base_popover();
        let Some(doc_id) = self.preview.base.doc else {
            return;
        };
        let Some(spec) = &self.preview.base.spec else {
            return;
        };
        let view_idx = self.preview.base.active_view_index();
        let Some(view) = spec.views.get(view_idx) else {
            return;
        };
        let visual = VisualFilters::from_node(view.filters.as_ref());
        let rows = visual
            .items
            .into_iter()
            .map(|item| match item {
                FilterItem::Structured {
                    property,
                    op,
                    value,
                } => {
                    let mut field = TextField::default();
                    field.set_text(&value);
                    FilterRowUi {
                        property,
                        op,
                        field,
                        is_raw: false,
                    }
                }
                FilterItem::Raw(raw) => {
                    let mut field = TextField::default();
                    field.set_text(&raw);
                    FilterRowUi {
                        property: String::new(),
                        op: FilterOp::Is,
                        field,
                        is_raw: true,
                    }
                }
            })
            .collect();
        self.preview.base.popover = BasePopover::Filter(FilterPopoverState {
            doc: doc_id,
            view_index: view_idx,
            combinator: visual.combinator,
            rows,
            editing_row: None,
        });
    }

    pub(super) fn add_base_filter_row(&mut self) {
        let default_prop = self
            .preview
            .base
            .evaluated
            .as_ref()
            .and_then(|e| e.available_note_keys.first().cloned())
            .unwrap_or_else(|| "file.folder".to_owned());
        let BasePopover::Filter(state) = &mut self.preview.base.popover else {
            return;
        };
        let op = if default_prop == "file.folder" {
            FilterOp::InFolder
        } else {
            FilterOp::Is
        };
        let mut field = TextField::default();
        field.select_all();
        state.rows.push(FilterRowUi {
            property: default_prop,
            op,
            field,
            is_raw: false,
        });
        state.editing_row = Some(state.rows.len() - 1);
        self.focus = Focus::BaseFilterValue;
        self.reset_blink();
    }

    pub(super) fn persist_filter_popover(&mut self) {
        let BasePopover::Filter(state) = &self.preview.base.popover else {
            return;
        };
        if self.preview.base.doc != Some(state.doc) {
            return;
        }
        let view_idx = state.view_index;
        let visual = VisualFilters {
            combinator: state.combinator,
            items: state
                .rows
                .iter()
                .map(|r| {
                    if r.is_raw {
                        FilterItem::Raw(r.field.text().to_owned())
                    } else {
                        FilterItem::Structured {
                            property: r.property.clone(),
                            op: r.op,
                            value: r.field.text().to_owned(),
                        }
                    }
                })
                .collect(),
        };
        let filters = visual.to_node();
        let _ = self.apply_base_patch(BasePatchOp::SetViewFilters {
            view_index: view_idx,
            filters,
        });
    }

    pub(super) fn open_base_properties_popover(&mut self) {
        self.close_base_popover();
        let Some(doc_id) = self.preview.base.doc else {
            return;
        };
        let Some(spec) = &self.preview.base.spec else {
            return;
        };
        let Some(eval) = &self.preview.base.evaluated else {
            return;
        };
        let view_idx = eval.view_index;
        let mut items = Vec::with_capacity(eval.columns.len() + 12);
        let mut seen = std::collections::HashSet::new();
        for col in &eval.columns {
            seen.insert(col.key.clone());
            items.push(PropertyToggleItem {
                key: col.key.clone(),
                label: col.label.clone(),
                visible: true,
            });
        }
        let builtins = [
            "file.name",
            "file.folder",
            "file.tags",
            "file.mtime",
            "file.size",
            "file.path",
            "file.links",
        ];
        for key in builtins {
            if seen.insert(key.to_owned()) {
                let prop = PropRef::parse(key);
                let label = spec
                    .property_display_name(&prop)
                    .map_or_else(|| prop.default_label(), str::to_owned);
                items.push(PropertyToggleItem {
                    key: key.to_owned(),
                    label,
                    visible: false,
                });
            }
        }
        for name in spec.formulas.keys() {
            let key = format!("formula.{name}");
            if seen.insert(key.clone()) {
                let prop = PropRef::Formula(name.clone());
                let label = spec
                    .property_display_name(&prop)
                    .map_or_else(|| prop.default_label(), str::to_owned);
                items.push(PropertyToggleItem {
                    key,
                    label,
                    visible: false,
                });
            }
        }
        for key in &eval.available_note_keys {
            if seen.insert(key.clone()) {
                let prop = PropRef::Note(key.clone());
                let label = spec
                    .property_display_name(&prop)
                    .map_or_else(|| prop.default_label(), str::to_owned);
                items.push(PropertyToggleItem {
                    key: key.clone(),
                    label,
                    visible: false,
                });
            }
        }
        self.preview.base.popover = BasePopover::Properties(PropertiesPopoverState {
            doc: doc_id,
            view_index: view_idx,
            items,
        });
    }

    pub(super) fn toggle_base_property(&mut self, idx: usize) {
        let BasePopover::Properties(state) = &mut self.preview.base.popover else {
            return;
        };
        if self.preview.base.doc != Some(state.doc) {
            return;
        }
        let Some(target_vis) = state.items.get(idx).map(|i| i.visible) else {
            return;
        };
        let visible_count = state.items.iter().filter(|i| i.visible).count();
        if target_vis && visible_count <= 1 {
            return;
        }
        let view_idx = state.view_index;
        state.items[idx].visible = !target_vis;
        // Keep visible items grouped above hidden ones in clean display order.
        let mut visible: Vec<PropertyToggleItem> = Vec::new();
        let mut hidden: Vec<PropertyToggleItem> = Vec::new();
        for item in std::mem::take(&mut state.items) {
            if item.visible {
                visible.push(item);
            } else {
                hidden.push(item);
            }
        }
        let order: Vec<String> = visible.iter().map(|i| i.key.clone()).collect();
        visible.extend(hidden);
        state.items = visible;
        let _ = self.apply_base_patch(BasePatchOp::SetOrder {
            view_index: view_idx,
            order,
        });
    }

    pub(super) fn move_base_property(&mut self, idx: usize, up: bool) {
        let BasePopover::Properties(state) = &mut self.preview.base.popover else {
            return;
        };
        if idx >= state.items.len() || !state.items[idx].visible {
            return;
        }
        let other = if up {
            idx.checked_sub(1)
        } else {
            let next = idx + 1;
            (next < state.items.len() && state.items[next].visible).then_some(next)
        };
        let Some(other_idx) = other else {
            return;
        };
        state.items.swap(idx, other_idx);
        let view_idx = state.view_index;
        let order: Vec<String> = state
            .items
            .iter()
            .filter(|i| i.visible)
            .map(|i| i.key.clone())
            .collect();
        let _ = self.apply_base_patch(BasePatchOp::SetOrder {
            view_index: view_idx,
            order,
        });
    }

    fn base_property_choices(&self) -> Vec<String> {
        let mut choices = vec![
            "file.name".to_owned(),
            "file.folder".to_owned(),
            "file.tags".to_owned(),
        ];
        if let Some(eval) = &self.preview.base.evaluated {
            for key in &eval.available_note_keys {
                if !choices.contains(key) {
                    choices.push(key.clone());
                }
            }
        }
        if let Some(spec) = &self.preview.base.spec {
            for name in spec.formulas.keys() {
                let k = format!("formula.{name}");
                if !choices.contains(&k) {
                    choices.push(k);
                }
            }
        }
        choices
    }

    fn unique_view_name(&self, base_name: &str) -> String {
        let existing: Vec<&str> = self
            .preview
            .base
            .spec
            .as_ref()
            .map(|s| s.views.iter().map(|v| v.name.as_str()).collect())
            .unwrap_or_default();
        if !existing.contains(&base_name) {
            return base_name.to_owned();
        }
        for n in 2..=999 {
            let candidate = format!("{base_name} {n}");
            if !existing.contains(&candidate.as_str()) {
                return candidate;
            }
        }
        format!("{base_name} Copy")
    }
}

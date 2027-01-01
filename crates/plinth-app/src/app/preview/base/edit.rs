//! Interactive click handling, inline editing, surgical YAML writeback, `+ New`, and menus.

use std::path::{Path, PathBuf};

use plinth_backend::fs;
use plinth_core::{Change, EditKind, Selection, Transaction};
use plinth_i18n::t;
use plinth_preview::base::{CellValue, FilterCombinator, infer_new_note_defaults};
use plinth_preview::markdown::properties::{self, Kind};
use plinth_richtext::{ByteOffset, SourceBridge};
use winit::keyboard::{Key, NamedKey};

use super::{BasePopover, CellEdit, Target};
use crate::app::PreviewDrag;
use crate::app::input::context_menu::MenuTarget;
use crate::app::input::keyboard::KeyPress;
use crate::app::scroll::ScrollTarget;
use crate::app::workspace::note_io;
use crate::app::{App, Focus, NoticeKind};
use crate::field::TextField;
use crate::layout::{Scrollbar, hscrollbar_thumb, scroll_for_thumb, scrollbar_thumb};
use crate::theme::SCROLLBAR_HIT;

impl App {
    pub(in crate::app) fn click_base(&mut self, target: Target, x: f32, y: f32) {
        if let Some(edit) = &self.preview.base.cell_edit {
            let clicking_active_edit = matches!(target, Target::ChoiceOption(_))
                || matches!(
                    target,
                    Target::CellEdit(r, c) if r == edit.record_index && c == edit.col_index
                );
            if !clicking_active_edit && !self.commit_base_cell() {
                return;
            }
        }

        if !matches!(target, Target::Search | Target::SearchClear)
            && self.focus == Focus::BaseSearch
        {
            self.focus = Focus::Editor;
        }
        if !matches!(target, Target::FilterValue(_)) && self.focus == Focus::BaseFilterValue {
            self.commit_base_filter_value();
            self.focus = Focus::Editor;
        }
        let inside_popover = matches!(
            target,
            Target::FilterPanel
                | Target::FilterCombinator
                | Target::FilterProp(_)
                | Target::FilterOp(_)
                | Target::FilterValue(_)
                | Target::FilterRemove(_)
                | Target::FilterAdd
                | Target::FilterClearAll
                | Target::PropertiesPanel
                | Target::PropertyToggle(_)
                | Target::PropertyMoveUp(_)
                | Target::PropertyMoveDown(_)
        );
        if !inside_popover && !matches!(target, Target::FilterButton | Target::PropertiesButton) {
            self.close_base_popover();
        }

        match target {
            Target::Body | Target::FilterPanel | Target::PropertiesPanel => {
                if !matches!(self.focus, Focus::BaseCell | Focus::BaseFilterValue) {
                    self.focus = Focus::Editor;
                }
            }
            Target::ViewTab(idx) => {
                if let Some(doc) = self.preview.base.doc {
                    self.fade_segment(
                        crate::app::animation::SegmentGroup::Base(doc),
                        self.preview.base.active_view_index(),
                        idx,
                    );
                    self.preview
                        .base
                        .doc_states
                        .entry(doc)
                        .or_default()
                        .active_view = idx;
                    self.preview.base.bump_eval();
                    self.advance_base();
                }
            }
            Target::AddView => {
                if let Some(menu) = self.build_base_add_view_menu() {
                    let anchor = self.preview.base.layout.add_view_rect;
                    let pos = if anchor.w > 0.0 {
                        (anchor.x, anchor.bottom() + 4.0)
                    } else {
                        (x, y)
                    };
                    self.open_context_menu(MenuTarget::Base(menu), pos);
                }
            }
            Target::Search => {
                self.focus = Focus::BaseSearch;
                self.click_field(x, y);
            }
            Target::SearchClear => {
                if let Some(field) = self.preview.base.active_search_field() {
                    field.set_text("");
                }
                self.base_search_changed();
            }
            Target::FilterButton => {
                if matches!(self.preview.base.popover, BasePopover::Filter(_)) {
                    self.close_base_popover();
                } else {
                    self.open_base_filter_popover();
                }
            }
            Target::PropertiesButton => {
                if matches!(self.preview.base.popover, BasePopover::Properties(_)) {
                    self.close_base_popover();
                } else {
                    self.open_base_properties_popover();
                }
            }
            Target::GroupButton => {
                if let Some(menu) = self.build_base_group_menu() {
                    self.open_context_menu(MenuTarget::Base(menu), (x, y));
                }
            }
            Target::NewNote => self.create_base_new_note(),
            Target::ColumnHeader(col_idx) => self.cycle_base_column_sort(col_idx),
            Target::ColumnResize(col_idx) => {
                let start_w = self
                    .preview
                    .base
                    .layout
                    .col_widths
                    .get(col_idx)
                    .copied()
                    .unwrap_or(120.0);
                self.pointer.drag = crate::app::Drag::Preview(PreviewDrag::BaseColumn {
                    col_idx,
                    start_x: x,
                    start_w,
                });
            }
            Target::GroupToggle(group_idx) => self.toggle_base_group(group_idx),
            Target::NoteLink(rec_idx) => {
                if let Some(path) = self.preview.base.record_paths.get(rec_idx).cloned() {
                    self.open_base_note(&path);
                }
            }
            Target::CellCheckbox(rec_idx, col_idx) => {
                self.toggle_base_checkbox(rec_idx, col_idx);
            }
            Target::CellEdit(rec_idx, col_idx) => {
                self.click_base_cell(rec_idx, col_idx, x, y);
            }
            Target::ChoiceOption(opt_idx) => {
                self.select_base_choice(opt_idx);
            }
            Target::FilterCombinator => {
                if let BasePopover::Filter(state) = &mut self.preview.base.popover {
                    state.combinator = match state.combinator {
                        FilterCombinator::All => FilterCombinator::Any,
                        FilterCombinator::Any => FilterCombinator::All,
                    };
                    self.persist_filter_popover();
                }
            }
            Target::FilterProp(row_idx) => {
                if let Some(menu) = self.build_base_filter_menu(row_idx, true) {
                    self.open_context_menu(MenuTarget::Base(menu), (x, y));
                }
            }
            Target::FilterOp(row_idx) => {
                if let Some(menu) = self.build_base_filter_menu(row_idx, false) {
                    self.open_context_menu(MenuTarget::Base(menu), (x, y));
                }
            }
            Target::FilterValue(row_idx) => {
                if let BasePopover::Filter(state) = &mut self.preview.base.popover
                    && row_idx < state.rows.len()
                {
                    state.editing_row = Some(row_idx);
                    self.focus = Focus::BaseFilterValue;
                    self.click_field(x, y);
                }
            }
            Target::FilterRemove(row_idx) => {
                if let BasePopover::Filter(state) = &mut self.preview.base.popover
                    && row_idx < state.rows.len()
                {
                    state.rows.remove(row_idx);
                    state.editing_row = None;
                    if self.focus == Focus::BaseFilterValue {
                        self.focus = Focus::Editor;
                    }
                    self.persist_filter_popover();
                }
            }
            Target::FilterAdd => {
                self.add_base_filter_row();
            }
            Target::FilterClearAll => {
                if let BasePopover::Filter(state) = &mut self.preview.base.popover {
                    state.rows.clear();
                    state.editing_row = None;
                    if self.focus == Focus::BaseFilterValue {
                        self.focus = Focus::Editor;
                    }
                    self.persist_filter_popover();
                }
            }
            Target::PropertyToggle(idx) => {
                self.toggle_base_property(idx);
            }
            Target::PropertyMoveUp(idx) => {
                self.move_base_property(idx, true);
            }
            Target::PropertyMoveDown(idx) => {
                self.move_base_property(idx, false);
            }
        }
        self.request_redraw();
    }

    pub(in crate::app) fn base_search_changed(&mut self) {
        self.preview.base.bump_eval();
        self.advance_base();
        if let Some(scroll) = self.preview.base.active_scroll_mut() {
            scroll.1 = 0.0;
        }
        self.request_redraw();
    }

    pub(in crate::app) fn base_key(&mut self, event: &KeyPress, base: &str, cmd: bool) -> bool {
        match self.focus {
            Focus::BaseSearch => {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        let empty = self
                            .preview
                            .base
                            .active_search_field_ref()
                            .is_none_or(|f| f.text().is_empty());
                        if empty {
                            self.focus = Focus::Editor;
                        } else {
                            self.edit_field(|f| {
                                f.set_text("");
                                true
                            });
                        }
                    }
                    Key::Named(NamedKey::Enter) => {
                        self.focus = Focus::Editor;
                    }
                    _ if cmd && base == "v" => self.paste(),
                    _ => self.on_key_field(event, base, cmd),
                }
                self.request_redraw();
                true
            }
            Focus::BaseCell => {
                let shift = self.pointer.modifiers.shift_key();
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => self.cancel_base_cell(),
                    Key::Named(NamedKey::Enter) => {
                        self.commit_base_cell();
                    }
                    Key::Named(NamedKey::Tab) => self.step_base_cell(!shift),
                    _ if cmd && base == "v" => self.paste(),
                    _ => self.on_key_field(event, base, cmd),
                }
                self.request_redraw();
                true
            }
            Focus::BaseFilterValue => {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        self.close_base_popover();
                    }
                    Key::Named(NamedKey::Enter) => {
                        self.commit_base_filter_value();
                        self.focus = Focus::Editor;
                    }
                    _ if cmd && base == "v" => self.paste(),
                    _ => self.on_key_field(event, base, cmd),
                }
                self.request_redraw();
                true
            }
            _ => false,
        }
    }

    fn toggle_base_group(&mut self, group_idx: usize) {
        let Some(doc) = self.preview.base.doc else {
            return;
        };
        let Some(eval) = &self.preview.base.evaluated else {
            return;
        };
        let Some(group) = eval.groups.get(group_idx) else {
            return;
        };
        let key = group.key.clone().unwrap_or_default();
        let view_idx = eval.view_index;
        let collapsed = &mut self
            .preview
            .base
            .doc_states
            .entry(doc)
            .or_default()
            .view_ui_mut(view_idx)
            .collapsed_groups;
        if !collapsed.remove(&key) {
            collapsed.insert(key);
        }
    }

    fn toggle_base_checkbox(&mut self, rec_idx: usize, col_idx: usize) {
        let Some((path, prop_name, current)) = self.base_cell_meta(rec_idx, col_idx) else {
            return;
        };
        let next = if matches!(current, CellValue::Bool(true)) {
            "false"
        } else {
            "true"
        };
        self.write_note_property(&path, &prop_name, Kind::Checkbox, next);
    }

    fn click_base_cell(&mut self, rec_idx: usize, col_idx: usize, x: f32, y: f32) {
        let Some((path, prop_name, current)) = self.base_cell_meta(rec_idx, col_idx) else {
            return;
        };
        let kind = self
            .preview
            .base
            .field_kinds
            .get(&prop_name)
            .copied()
            .unwrap_or_else(|| infer_kind_from_cell(&current));
        let cmd_held = if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        };
        if cmd_held {
            if let CellValue::Link(target) = &current {
                self.open_markdown_link_target(&plinth_preview::note_links::LinkTarget::Wiki(
                    target.clone(),
                ));
                return;
            }
            if kind == Kind::Url
                && let CellValue::Text(url) = &current
                && !url.trim().is_empty()
                && let Some(target) = plinth_preview::note_links::LinkTarget::parse_markdown(url)
            {
                self.open_markdown_link_target(&target);
                return;
            }
        }
        if kind == Kind::Checkbox {
            self.toggle_base_checkbox(rec_idx, col_idx);
            return;
        }
        if let Some(edit) = &self.preview.base.cell_edit
            && edit.record_index == rec_idx
            && edit.col_index == col_idx
        {
            self.focus = Focus::BaseCell;
            self.click_field(x, y);
            return;
        }
        self.open_base_cell_editor(rec_idx, col_idx, path, prop_name, kind);
    }

    fn open_base_cell_editor(
        &mut self,
        rec_idx: usize,
        col_idx: usize,
        note_path: PathBuf,
        prop_name: String,
        kind: Kind,
    ) {
        let Some(anchor) = self
            .preview
            .base
            .layout
            .cell_rects
            .iter()
            .find(|&&(r, c, _)| r == rec_idx && c == col_idx)
            .map(|&(_, _, rect)| rect)
        else {
            return;
        };
        let record = &self.preview.base.records[rec_idx];
        let existing_field = record.field(&prop_name);
        if let Some(f) = existing_field
            && !f.editable
        {
            self.flash(t!("properties-cannot-edit"));
            return;
        }
        let original = existing_field.map_or_else(String::new, |f| f.input.clone());
        let mut field = TextField::default();
        field.set_text(&original);
        field.select_all();
        let options = if matches!(kind, Kind::Select | Kind::MultiSelect) {
            self.preview
                .base
                .field_options
                .get(&prop_name)
                .cloned()
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.preview.base.cell_edit = Some(CellEdit {
            note_path,
            prop_name,
            kind,
            record_index: rec_idx,
            col_index: col_idx,
            anchor,
            field,
            original,
            options,
            popover_rect: plinth_render::Rect::default(),
            choice_hits: Vec::new(),
        });
        self.focus = Focus::BaseCell;
        self.reset_blink();
    }

    fn select_base_choice(&mut self, opt_idx: usize) {
        let Some(edit) = self.preview.base.cell_edit.as_mut() else {
            return;
        };
        let Some(opt) = edit.options.get(opt_idx).cloned() else {
            return;
        };
        let (path, prop_name, kind) = (edit.note_path.clone(), edit.prop_name.clone(), edit.kind);
        if kind == Kind::MultiSelect {
            let mut items = properties::list_items(edit.field.text()).unwrap_or_default();
            if items.iter().any(|s| s == &opt) {
                items.retain(|s| s != &opt);
            } else {
                items.push(opt);
            }
            let next = if items.is_empty() {
                "[]".to_owned()
            } else {
                properties::list_input(&items)
            };
            edit.field.set_text(&next);
            edit.original = next.clone();
            self.write_note_property(&path, &prop_name, kind, &next);
        } else {
            edit.field.set_text(&opt);
            self.commit_base_cell();
        }
    }

    pub(in crate::app) fn commit_base_cell(&mut self) -> bool {
        let Some(edit) = self.preview.base.cell_edit.take() else {
            return true;
        };
        let text = edit.field.text().to_owned();
        if text == edit.original {
            if self.focus == Focus::BaseCell {
                self.focus = Focus::Editor;
            }
            return true;
        }
        if !self.write_note_property(&edit.note_path, &edit.prop_name, edit.kind, &text) {
            self.preview.base.cell_edit = Some(edit);
            self.focus = Focus::BaseCell;
            return false;
        }
        if self.focus == Focus::BaseCell {
            self.focus = Focus::Editor;
        }
        true
    }

    pub(in crate::app) fn cancel_base_cell(&mut self) {
        self.preview.base.cell_edit = None;
        if self.focus == Focus::BaseCell {
            self.focus = Focus::Editor;
        }
    }

    fn step_base_cell(&mut self, forward: bool) {
        let Some(cur) = self
            .preview
            .base
            .cell_edit
            .as_ref()
            .map(|e| (e.record_index, e.col_index))
        else {
            return;
        };
        if !self.commit_base_cell() {
            return;
        }
        let Some(eval) = &self.preview.base.evaluated else {
            return;
        };
        let mut cells: Vec<(usize, usize)> = Vec::new();
        for group in &eval.groups {
            for row in &group.rows {
                for (col_idx, col) in eval.columns.iter().enumerate() {
                    if col.prop.note_key().is_some()
                        && self
                            .preview
                            .base
                            .layout
                            .cell_rects
                            .iter()
                            .any(|&(r, c, _)| r == row.record_index && c == col_idx)
                    {
                        cells.push((row.record_index, col_idx));
                    }
                }
            }
        }
        let Some(pos) = cells.iter().position(|&c| c == cur) else {
            return;
        };
        let next_pos = if forward {
            (pos + 1) % cells.len()
        } else if pos == 0 {
            cells.len() - 1
        } else {
            pos - 1
        };
        let (rec_idx, col_idx) = cells[next_pos];
        if let Some((path, prop_name, current)) = self.base_cell_meta(rec_idx, col_idx) {
            let kind = self
                .preview
                .base
                .field_kinds
                .get(&prop_name)
                .copied()
                .unwrap_or_else(|| infer_kind_from_cell(&current));
            if kind != Kind::Checkbox {
                self.open_base_cell_editor(rec_idx, col_idx, path, prop_name, kind);
            }
        }
    }

    fn base_cell_meta(
        &self,
        rec_idx: usize,
        col_idx: usize,
    ) -> Option<(PathBuf, String, CellValue)> {
        let path = self.preview.base.record_paths.get(rec_idx)?.clone();
        let eval = self.preview.base.evaluated.as_ref()?;
        let col = eval.columns.get(col_idx)?;
        let prop_name = col.prop.note_key()?.to_owned();
        let val = self
            .preview
            .base
            .records
            .get(rec_idx)?
            .note_value(&prop_name);
        Some((path, prop_name, val))
    }

    /// Surgically patch `prop_name` in `note_path`'s YAML frontmatter (updating an open tab
    /// or a closed file on disk) and immediately re-evaluate the Base view.
    pub(crate) fn write_note_property(
        &mut self,
        note_path: &Path,
        prop_name: &str,
        kind: Kind,
        value: &str,
    ) -> bool {
        if properties::input_value(kind, value).is_none() {
            self.flash(t!("properties-invalid-value"));
            return false;
        }

        let owner = self.workspace_folder_of(note_path);
        let lock = match note_io::acquire_path_write_lock(owner.as_deref(), note_path) {
            Ok(lock) => lock,
            Err(error) => {
                self.notify(NoticeKind::Warning, error);
                return false;
            }
        };
        let target_canon = plinth_config::files::canonicalize(note_path)
            .unwrap_or_else(|_| note_path.to_path_buf());
        let open_idx = self.editor.documents.iter().position(|doc| {
            doc.path.as_deref().is_some_and(|p| {
                let c = plinth_config::files::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                c == target_canon || p == note_path
            })
        });

        if let Some(idx) = open_idx {
            let was_dirty = self.editor.documents[idx].is_dirty();
            let doc_id = self.editor.documents[idx].id;
            if self.editor.documents[idx].readonly_reason().is_some() {
                self.flash(t!("properties-cannot-edit"));
                return false;
            }
            let Some(rope) = self.editor.documents[idx].text().rope() else {
                self.flash(t!("properties-cannot-edit"));
                return false;
            };
            let source = rope.to_string();
            let Some((span, replacement)) =
                properties::upsert_patch(&source, prop_name, kind, value)
            else {
                self.flash(t!("properties-cannot-edit"));
                return false;
            };
            if !span.is_empty() || !replacement.is_empty() {
                let doc = &mut self.editor.documents[idx];
                let eol = doc.line_ending.as_str().to_owned();
                let inserted_text = if eol == "\n" {
                    replacement
                } else {
                    replacement.replace('\n', &eol)
                };
                let rope = doc.text().rope().unwrap();
                let start = SourceBridge::to_char(rope, ByteOffset(span.start)).0;
                let end = SourceBridge::to_char(rope, ByteOffset(span.end)).0;
                if !doc.fits_edit(start, end) {
                    self.flash(t!("properties-cannot-edit"));
                    return false;
                }
                let inserted_chars = inserted_text.chars().count();
                let map = |pos| {
                    if pos >= end {
                        pos + inserted_chars - (end - start)
                    } else if pos >= start {
                        start + inserted_chars
                    } else {
                        pos
                    }
                };
                let before = doc.selection;
                let after = Selection::new(map(before.anchor), map(before.head));
                let change = Change {
                    start,
                    removed: rope.slice(start..end).to_string(),
                    inserted: inserted_text,
                };
                doc.collapse_selections();
                doc.apply(Transaction::new(
                    vec![change],
                    before,
                    after,
                    EditKind::Other,
                ));
                if !was_dirty && !self.save_edited_note(doc_id, lock.as_ref()) {
                    return false;
                }
            }
        } else {
            let Ok(original) = note_io::read_note_file(note_path, note_io::MAX_NOTE_SCAN_BYTES)
            else {
                self.flash(t!("properties-cannot-edit"));
                return false;
            };
            let mut updated = original.text.replace("\r\n", "\n");
            let Some((span, replacement)) =
                properties::upsert_patch(&updated, prop_name, kind, value)
            else {
                self.flash(t!("properties-cannot-edit"));
                return false;
            };
            if !span.is_empty() || !replacement.is_empty() {
                updated.replace_range(span, &replacement);
                if original.text.contains("\r\n") {
                    updated = updated.replace('\n', "\r\n");
                }
                if let Err(error) = original.write_if_unchanged(
                    note_path,
                    &updated,
                    self.local_history_root().as_deref(),
                    |_| Ok(()),
                ) {
                    self.notify(
                        NoticeKind::Error,
                        t!(
                            "workspace-replace-failed-file",
                            name = plinth_editor::display_name(note_path),
                            error = error.to_string()
                        ),
                    );
                    return false;
                }
            }
            self.preview.base.disk_cache.remove(note_path);
            let paths = [note_path.to_path_buf()];
            self.note_links_changed(false, &paths);
            self.invalidate_flat_notes();
            self.notebook_search_changed(false, &paths);
        }

        self.preview.base.records_dirty = true;
        self.preview.base.embed_rev = self.preview.base.embed_rev.wrapping_add(1);
        self.preview.base.bump_eval();
        self.advance_base();
        self.request_redraw();
        true
    }

    pub(crate) fn create_base_new_note(&mut self) {
        let Some(root) = self.preview.base.query_root.clone() else {
            return;
        };
        let Some(spec) = self.preview.base.spec.as_ref() else {
            return;
        };
        let view_idx = self.preview.base.active_view_index();
        let view = &spec.views[view_idx];
        let defaults = infer_new_note_defaults(spec, view);

        let _lock =
            match note_io::acquire_workspace_write_lock(self.workspace_folder_of(&root).as_deref())
            {
                Ok(lock) => lock,
                Err(error) => {
                    self.notify(NoticeKind::Warning, error);
                    return;
                }
            };
        let dir = if defaults.folder.is_empty() {
            root
        } else {
            let mut target = root;
            for part in defaults.folder.split('/').filter(|s| !s.is_empty()) {
                if !matches!(
                    Path::new(part).components().collect::<Vec<_>>().as_slice(),
                    [std::path::Component::Normal(_)]
                ) {
                    self.flash(t!("properties-cannot-edit"));
                    return;
                }
                target.push(part);
                if fs::is_symlink(&target) {
                    self.flash(t!("properties-cannot-edit"));
                    return;
                }
            }
            target
        };
        if let Err(err) = fs::create_dir_all(&dir) {
            self.notify(NoticeKind::Error, err.to_string());
            return;
        }

        let base_name = t!("base-untitled");
        let (path, stem) = next_unique_file(&dir, base_name, "md");
        let mut content = String::new();
        let mut yaml_lines = Vec::new();
        for (key, val) in &defaults.properties {
            let kind = self
                .preview
                .base
                .field_kinds
                .get(key)
                .copied()
                .unwrap_or(Kind::Text);
            if val.is_empty() {
                let default_literal = match kind {
                    Kind::Checkbox => "false",
                    _ => "null",
                };
                yaml_lines.push(format!("{key}: {default_literal}"));
            } else if let Some((encoded, _)) = properties::input_value(kind, val) {
                yaml_lines.push(format!("{key}: {encoded}"));
            } else {
                yaml_lines.push(format!("{key}: {}", yaml_quote(val)));
            }
        }
        if !defaults.tags.is_empty() {
            let list = defaults
                .tags
                .iter()
                .map(|t| yaml_quote(t))
                .collect::<Vec<_>>()
                .join(", ");
            yaml_lines.push(format!("tags: [{list}]"));
        }
        if !yaml_lines.is_empty() {
            content.push_str("---\n");
            for line in yaml_lines {
                content.push_str(&line);
                content.push('\n');
            }
            content.push_str("---\n\n");
        }
        content.push_str(&format!("# {stem}\n"));

        if let Err(err) = fs::create_new(&path, content.as_bytes()) {
            self.notify(NoticeKind::Error, err.to_string());
            return;
        }
        if let Some(ws) = &mut self.editor.workspace {
            ws.created(&path);
        }
        let paths = [path];
        self.note_links_changed(false, &paths);
        self.invalidate_flat_notes();
        self.notebook_search_changed(false, &paths);
        self.preview.base.records_dirty = true;
        self.preview.base.bump_eval();
        self.advance_base();
        self.request_redraw();
    }

    pub(crate) fn create_new_base_file(&mut self, dir: &Path) {
        let _lock =
            match note_io::acquire_workspace_write_lock(self.workspace_folder_of(dir).as_deref()) {
                Ok(lock) => lock,
                Err(error) => {
                    self.notify(NoticeKind::Warning, error);
                    return;
                }
            };
        let base_name = t!("base-untitled");
        let (path, _) = next_unique_file(dir, base_name, "base");
        let starter = "views:\n  - type: table\n    name: Table\n";
        if let Err(err) = fs::create_new(&path, starter.as_bytes()) {
            self.notify(NoticeKind::Error, err.to_string());
            return;
        }
        if let Some(ws) = &mut self.editor.workspace {
            ws.created(&path);
        }
        self.open_path(&path);
    }

    fn open_base_note(&mut self, path: &Path) {
        self.open_path(path);
    }

    pub(in crate::app) fn scroll_base(&mut self, sx: f32, sy: f32) {
        let max = self.preview.base.layout.max_scroll;
        let horizontal =
            self.preview.base.active_view_kind() == plinth_preview::base::ViewKind::Table;
        if let Some(scroll) = self.preview.base.active_scroll_mut() {
            if horizontal && sx != 0.0 {
                scroll.0 = (scroll.0 - sx).clamp(0.0, max.0);
            }
            if sy != 0.0 {
                scroll.1 = (scroll.1 - f64::from(sy)).clamp(0.0, max.1);
            }
        }
    }

    pub(in crate::app) fn base_scrollbar_at(&self, x: f32, y: f32) -> Option<(Scrollbar, f32)> {
        if !self.base_visible() {
            return None;
        }
        let layout = &self.preview.base.layout;
        let track = if layout.table_body.w > 0.0 && layout.table_body.h > 0.0 {
            layout.table_body
        } else {
            layout.body
        };
        if !track.contains(x, y) {
            return None;
        }
        let scroll = self.preview.base.active_scroll();
        let max = layout.max_scroll;
        if max.1 > 0.0
            && x >= track.right() - SCROLLBAR_HIT
            && let Some(thumb) = scrollbar_thumb(track, scroll.1 as f32, track.h + max.1 as f32)
        {
            return Some((Scrollbar::Base, thumb_grab(y, thumb.y, thumb.h)));
        }
        if max.0 > 0.0
            && y >= track.bottom() - SCROLLBAR_HIT
            && let Some(thumb) = hscrollbar_thumb(track, scroll.0, track.w + max.0)
        {
            return Some((Scrollbar::BaseHorizontal, thumb_grab(x, thumb.x, thumb.w)));
        }
        None
    }

    pub(in crate::app) fn drag_base_scrollbar(
        &mut self,
        horizontal: bool,
        (x, y): (f32, f32),
        grab: f32,
    ) {
        let layout = &self.preview.base.layout;
        let track = if layout.table_body.w > 0.0 && layout.table_body.h > 0.0 {
            layout.table_body
        } else {
            layout.body
        };
        let max = layout.max_scroll;
        if horizontal {
            if let Some(thumb) = hscrollbar_thumb(track, 0.0, track.w + max.0) {
                let next = scroll_for_thumb(track.x, track.w, thumb.w, x, grab, max.0);
                if let Some(scroll) = self.preview.base.active_scroll_mut() {
                    scroll.0 = next;
                }
                self.request_redraw();
            }
        } else if let Some(thumb) = scrollbar_thumb(track, 0.0, track.h + max.1 as f32) {
            let next = scroll_for_thumb(track.y, track.h, thumb.h, y, grab, max.1 as f32);
            if let Some(scroll) = self.preview.base.active_scroll_mut() {
                scroll.1 = f64::from(next);
            }
            self.request_redraw();
        }
    }

    pub(in crate::app) fn base_pane_scroll(&self) -> Option<f32> {
        self.base_visible()
            .then(|| self.preview.base.active_scroll().1 as f32)
    }

    pub(in crate::app) fn base_pane_max(&self) -> f32 {
        self.preview.base.layout.max_scroll.1.max(0.0) as f32
    }

    pub(in crate::app) fn set_base_pane_scroll(&mut self, scroll: f32) {
        let max = self.preview.base.layout.max_scroll.1.max(0.0);
        if let Some(s) = self.preview.base.active_scroll_mut() {
            s.1 = f64::from(scroll).clamp(0.0, max);
        }
    }

    pub(in crate::app) fn base_scroll_target(&self) -> Option<ScrollTarget> {
        let doc = self.editor.active()?;
        self.base_visible().then_some(ScrollTarget::Base(doc.id))
    }
}

fn infer_kind_from_cell(val: &CellValue) -> Kind {
    match val {
        CellValue::Bool(_) => Kind::Checkbox,
        CellValue::Number(_) => Kind::Number,
        CellValue::Date(_) => Kind::Date,
        CellValue::Link(_) => Kind::Link,
        CellValue::List(_) => Kind::List,
        CellValue::Null | CellValue::Text(_) => Kind::Text,
    }
}

fn thumb_grab(pointer: f32, start: f32, len: f32) -> f32 {
    if (start..=start + len).contains(&pointer) {
        pointer - start
    } else {
        len / 2.0
    }
}

fn next_unique_file(dir: &Path, stem: &str, ext: &str) -> (PathBuf, String) {
    let first = dir.join(format!("{stem}.{ext}"));
    if !fs::exists(&first) {
        return (first, stem.to_owned());
    }
    for n in 2..=9999 {
        let candidate_stem = format!("{stem} {n}");
        let candidate = dir.join(format!("{candidate_stem}.{ext}"));
        if !fs::exists(&candidate) {
            return (candidate, candidate_stem);
        }
    }
    (dir.join(format!("{stem}.{ext}")), stem.to_owned())
}

fn yaml_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

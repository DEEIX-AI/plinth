//! Editing notebook properties through the normal document undo/save path.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use plinth_config::Json;
use plinth_i18n::t;
use plinth_preview::markdown::properties::{self, Field, Header, Kind};

use super::*;
use crate::app::dialog::{
    FormDialog, FormKind, FormPlan, QuestionInput, QuestionValue, QuestionView,
};
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::field::TextField;
use crate::layout::DialogPart;

pub(crate) mod nested;
pub(crate) mod popup;

const OBSIDIAN_TYPES: &str = ".obsidian/types.json";

// A missing file is cached too: editing a note must not do filesystem I/O on every layout.
#[derive(Default)]
pub(crate) struct ImportedTypes(RefCell<Option<CachedTypes>>);

struct CachedTypes {
    root: PathBuf,
    json: Option<Arc<Json>>,
}

pub(crate) fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => t!("properties-text"),
        Kind::Number => t!("properties-number"),
        Kind::Checkbox => t!("properties-checkbox"),
        Kind::Date => t!("properties-date"),
        Kind::Url => t!("properties-url"),
        Kind::Link => t!("properties-link"),
        Kind::List => t!("properties-list"),
        Kind::Select => t!("properties-select"),
        Kind::MultiSelect => t!("properties-multi-select"),
    }
}

pub(crate) fn value_kind_label(kind: properties::path::ValueKind) -> &'static str {
    use properties::path::ValueKind;
    match kind {
        ValueKind::String => t!("properties-text"),
        ValueKind::Number => t!("properties-number"),
        ValueKind::Boolean => t!("properties-boolean"),
        ValueKind::Null => t!("properties-null"),
        ValueKind::Array => t!("properties-array"),
        ValueKind::Object => t!("properties-object"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PropertyEdit {
    pub(crate) doc: DocumentId,
    pub(crate) revision: u64,
    pub(crate) field: Option<String>,
    pub(crate) kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropertyMenu {
    doc: DocumentId,
    revision: u64,
    pub(crate) index: Option<usize>,
    pub(crate) options: Vec<String>,
    pub(crate) chosen: Vec<String>,
    pub(crate) block_list: bool,
    pub(crate) nested_path: Vec<properties::path::PathStep>,
    pub(crate) value_kind: Option<properties::path::ValueKind>,
    pub(crate) can_toggle_flow: bool,
    pub(crate) flow_active: bool,
    pub(crate) sibling_pos: Option<(usize, usize)>,
}

impl PropertyEdit {
    pub(crate) fn view(&self) -> QuestionView {
        let mut values = Vec::new();
        let mut inputs = Vec::new();
        if let Some(name) = &self.field {
            values.push(QuestionValue {
                label: t!("properties-name"),
                text: name.clone(),
            });
        } else {
            inputs.push(QuestionInput {
                label: t!("properties-name"),
                placeholder: t!("properties-name-placeholder"),
            });
        }
        values.push(QuestionValue {
            label: t!("properties-type"),
            text: kind_label(self.kind).to_owned(),
        });
        inputs.push(QuestionInput {
            label: t!("properties-value"),
            placeholder: self.kind.sample(),
        });
        if self.kind.is_choice() {
            inputs.push(QuestionInput {
                label: t!("properties-options"),
                placeholder: Kind::List.sample(),
            });
        }
        QuestionView {
            title: if self.field.is_some() {
                t!("properties-edit")
            } else {
                t!("properties-add")
            }
            .into(),
            values,
            inputs,
        }
    }

    fn input<'a>(
        &'a self,
        first: &'a str,
        second: &'a str,
        third: &'a str,
    ) -> (&'a str, &'a str, &'a str) {
        match &self.field {
            Some(name) => (name, first, second),
            None => (first.trim(), second, third),
        }
    }
}

fn option_input(text: &str) -> Option<Vec<String>> {
    properties::input_value(Kind::MultiSelect, text).map(|(_, options)| options)
}

fn option_text(options: &[String]) -> String {
    if options.is_empty() {
        String::new()
    } else {
        properties::list_input(options)
    }
}

fn property_window(rope: &ropey::Rope, bytes: usize) -> String {
    let end = rope.byte_to_char(rope.len_bytes().min(bytes));
    rope.slice(..end).to_string()
}

fn body_boundary(parsed: &Markdown) -> Option<usize> {
    let (end, _) = parsed.properties.as_ref()?;
    Some(
        parsed
            .collapsed_separator_at(*end)
            .map_or(*end, |gap| gap.end),
    )
}

/// 属性可以刚刚插入或移除。先排除普通段落、列表和独立横线，
/// 避免在解析尚未返回时随每个按键复制长文。
fn read_body_boundary(rope: &ropey::Rope, options: markdown::ParseOptions) -> Option<usize> {
    if !matches!(rope.get_char(0), Some('-' | '\u{feff}')) {
        return None;
    }
    let mut lines = rope.lines();
    let first = lines.next()?;
    if !["---\n", "---\r\n", "\u{feff}---\n", "\u{feff}---\r\n"]
        .into_iter()
        .any(|line| first == line)
        || matches!(lines.next()?.get_char(0), None | Some('\n' | '\r'))
    {
        return None;
    }
    // 属性本身仍受 LIMIT 约束。即使结束标记恰好占满预算，也要让解析器
    // 看到下一段，才能判断这行空白属于隐藏的分隔行还是可编辑的正文。
    const BODY_BYTES: usize = 4096;
    let mut prefix = property_window(rope, properties::LIMIT + BODY_BYTES);
    let close = properties::source_range(&prefix)?.end;
    let end = (close + BODY_BYTES).min(prefix.len());
    prefix.truncate(rope.char_to_byte(rope.byte_to_char(end)));
    body_boundary(&markdown::parse_with_options(&prefix, options))
}

impl App {
    pub(in crate::app) fn property_prefix(&self) -> Option<String> {
        let rope = self.editor.active()?.text().rope()?;
        Some(property_window(rope, properties::LIMIT + 1))
    }

    fn property_field(&self, index: usize) -> Option<Field> {
        let Header::Valid { fields, .. } = properties::header(&self.property_prefix()?) else {
            return None;
        };
        fields.into_iter().nth(index)
    }

    fn property_field_by_name(&self, name: &str) -> Option<Field> {
        let Header::Valid { fields, .. } = properties::header(&self.property_prefix()?) else {
            return None;
        };
        fields.into_iter().find(|field| field.name == name)
    }

    pub(in crate::app) fn property_body_start(&self) -> Option<usize> {
        if !self.note_properties_available() {
            return None;
        }
        let doc = self.editor.active()?;
        let md = &self.preview.markdown;
        let rope = doc.text().rope()?;
        let previous = md.parsed_for(doc.id).and_then(body_boundary);
        let start = if md.is_checked(doc) {
            previous?
        } else if let Some(start) = previous
            && md
                .checked_revision_for(doc.id)
                .and_then(|rev| doc.byte_edit_since(rev))
                .is_some_and(|(old, _)| {
                    // 只有分隔行之后还留着未改过的正文才可复用。首段变成
                    // 空行或多行空白删回一行时，折叠边界也会变。
                    old.start > start
                        && rope.get_byte_slice(start..old.start).is_some_and(|span| {
                            span.bytes().take(128).any(|b| !b.is_ascii_whitespace())
                        })
                })
        {
            start
        } else {
            read_body_boundary(rope, self.markdown_parse_options())?
        };
        // 末尾只有一行分隔空白时还没有下一块，空行表中也就没有
        // “下一块之前”的记录。把这一行留在文件头后，额外空行仍可选。
        if rope.len_bytes().checked_sub(start)? <= 2
            && matches!(
                rope.get_byte_slice(start..)?.to_string().as_str(),
                "\n" | "\r\n"
            )
        {
            return Some(rope.len_chars());
        }
        rope.try_byte_to_char(start).ok()
    }

    /// 切换视图可能留下位于 YAML 中的源码光标。正文的按键和文本事务在
    /// 规划前约束选区，避免配对、组字或粘贴先改写隐藏的字段。
    pub(in crate::app) fn prepare_body_input(&mut self) -> Option<usize> {
        if self.focus != Focus::Editor {
            return None;
        }
        let start = self.property_body_start()?;
        let doc = self.editor.active_mut()?;
        let clamp = |s: plinth_core::Selection| {
            plinth_core::Selection::new(s.anchor.max(start), s.head.max(start))
        };
        if doc.has_cursors() {
            if doc.selection.from() < start
                || doc.extra_selections().iter().any(|s| s.from() < start)
            {
                // 合并被挡在同一处的光标，一次输入不能写出多个副本。
                let (selections, primary) = doc.selections();
                doc.set_selections(selections.into_iter().map(clamp).collect(), primary);
            }
        } else if doc.selection.from() < start {
            doc.selection = clamp(doc.selection);
            doc.goal_cell = None;
        }
        // 属性头后还没有实际正文行。复用文末虚拟段落，让第一次输入
        // 连同缺少的换行一起提交，单纯落下光标不会改写原文。
        if !doc.has_cursors()
            && doc.selection.is_empty()
            && doc.text().rope().is_some_and(|r| r.len_chars() == start)
            && !self.virtual_tail_active()
        {
            self.open_paragraph_below_body();
        }
        Some(start)
    }

    pub(crate) fn note_properties_available(&self) -> bool {
        self.markdown_live()
    }

    pub(crate) fn can_edit_note_properties(&self) -> bool {
        !self.settings.standalone
            && self.active_is_markdown()
            && self.editor.active().is_some_and(|doc| {
                doc.reading.is_none()
                    && doc.diff.is_none()
                    && doc.readonly_reason().is_none()
                    && doc.edits_text()
                    && doc.text().rope().is_some()
            })
    }

    pub(in crate::app) fn property_scope(&self) -> String {
        self.editor
            .root()
            .or_else(|| {
                self.editor
                    .active()
                    .and_then(|d| d.path.as_deref())
                    .and_then(Path::parent)
            })
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned())
    }

    fn property_spec(&self, name: &str) -> Option<&Json> {
        self.state
            .note_property_schema
            .get(&self.property_scope())?
            .as_object()?
            .get(name)
    }

    pub(in crate::app) fn imported_property_types(&self) -> Option<Arc<Json>> {
        let root = self.editor.root()?;
        let mut cache = self.preview.markdown.imported_property_types.0.borrow_mut();
        let entry = cache.get_or_insert_with(|| CachedTypes {
            root: PathBuf::new(),
            json: None,
        });
        if entry.root != root {
            let read = || {
                let file = root.join(OBSIDIAN_TYPES);
                if !plinth_config::files::canonicalize(&file)
                    .ok()?
                    .starts_with(root)
                {
                    return None;
                }
                let meta = plinth_backend::fs::symlink_metadata(&file).ok()?;
                if !meta.is_file() || meta.len > properties::LIMIT as u64 {
                    return None;
                }
                Json::parse(&plinth_backend::fs::read_to_string(file).ok()?).map(Arc::new)
            };
            *entry = CachedTypes {
                root: root.to_owned(),
                json: read(),
            };
        }
        entry.json.clone()
    }

    pub(in crate::app) fn property_types_changed(&mut self, rescan: bool, paths: &[PathBuf]) {
        let dirty = self.editor.root().is_some_and(|root| {
            rescan || {
                let file = root.join(OBSIDIAN_TYPES);
                paths.iter().any(|path| file.starts_with(path))
            }
        });
        if dirty {
            self.preview
                .markdown
                .imported_property_types
                .0
                .get_mut()
                .take();
            self.preview.markdown.property_layout_dirty = true;
        }
    }

    pub(in crate::app) fn configured_property_kind(&self, name: &str) -> Option<Kind> {
        Kind::from_id(
            self.property_spec(name)?
                .as_object()?
                .get("kind")?
                .as_str()?,
        )
    }

    pub(in crate::app) fn imported_property_kind(types: Option<&Json>, name: &str) -> Option<Kind> {
        Kind::from_id(
            types?
                .as_object()?
                .get("types")?
                .as_object()?
                .get(name)?
                .as_str()?,
        )
    }

    pub(in crate::app) fn property_kind(&self, field: &Field) -> Kind {
        self.configured_property_kind(&field.name)
            .or_else(|| {
                Self::imported_property_kind(self.imported_property_types().as_deref(), &field.name)
            })
            .unwrap_or(field.kind)
    }

    pub(crate) fn property_panel(&self, fields: &[Field]) -> plinth_preview::markdown::Block {
        let imported = self.imported_property_types();
        let mut fields = fields.to_owned();
        for field in &mut fields {
            if field.editable {
                field.kind = self
                    .configured_property_kind(&field.name)
                    .or_else(|| Self::imported_property_kind(imported.as_deref(), &field.name))
                    .unwrap_or(field.kind);
            }
        }
        let id = self.editor.active().map(|doc| doc.id);
        let md = &self.preview.markdown;
        let source = id
            .filter(|&id| self.property_shows_source(id))
            .and_then(|_| self.property_source_text());
        Self::localized_property_panel(
            &fields,
            source,
            id.is_none_or(|id| md.property_expanded.contains(&id)),
        )
    }

    /// 只使用给定的字段。设置示例不读当前笔记或工作区属性配置。
    pub(crate) fn localized_property_panel(
        fields: &[Field],
        source: Option<String>,
        open: bool,
    ) -> plinth_preview::markdown::Block {
        let format_date = |year: i32, month: u32, day: u32| {
            t!(
                "properties-date-display",
                year = format!("{year:04}"),
                month = format!("{month:02}"),
                day = format!("{day:02}")
            )
        };
        let labels = properties::PanelLabels {
            title: t!("properties-title"),
            source_done: t!("properties-source-done"),
            source_cancel: t!("properties-source-cancel"),
            view_source: t!("properties-view-source"),
            empty_value: t!("properties-empty-value"),
            add: t!("properties-add"),
            add_item: t!("properties-add-item"),
            tab_fields: t!("properties-tab-fields"),
            tab_yaml: t!("properties-tab-yaml"),
            unsupported_value: t!("properties-unsupported-value"),
            format_date: Some(&format_date),
        };
        properties::panel_with_labels(fields, source, open, &labels)
    }

    fn property_source_text(&self) -> Option<String> {
        let prefix = self.property_prefix()?;
        let raw = &prefix[properties::source_range(&prefix)?];
        let raw = raw.strip_suffix('\n').unwrap_or(raw);
        Some(raw.strip_suffix('\r').unwrap_or(raw).replace("\r\n", "\n"))
    }

    pub(in crate::app) fn set_property_panel_open(&mut self, open: bool) {
        let Some((id, path)) = self.editor.active().map(|doc| (doc.id, doc.path.clone())) else {
            return;
        };
        let md = &mut self.preview.markdown;
        let changed = if open {
            md.property_expanded.insert(id)
        } else {
            md.property_focus = None;
            md.property_expanded.remove(&id)
        };
        if let Some(path) = path {
            if open {
                md.path_property_expanded.insert(path);
            } else {
                md.path_property_expanded.remove(&path);
            }
        }
        if changed {
            self.invalidate_property_panel();
        }
    }

    pub(in crate::app) fn toggle_property_panel(&mut self) {
        let Some(id) = self.editor.active().map(|doc| doc.id) else {
            return;
        };
        let open = !self.preview.markdown.property_expanded.contains(&id);
        self.set_property_panel_open(open);
    }

    pub(in crate::app) fn property_shows_source(&self, id: DocumentId) -> bool {
        (self.markdown_front_matter_view() == plinth_config::FrontMatterView::Source)
            ^ self.preview.markdown.property_source.contains(&id)
    }

    pub(in crate::app) fn show_property_source(
        &mut self,
        source: bool,
        anchor: plinth_render::Rect,
    ) {
        let Some(id) = self.editor.active().map(|doc| doc.id) else {
            return;
        };
        let default_source =
            self.markdown_front_matter_view() == plinth_config::FrontMatterView::Source;
        let flip = source != default_source;
        if source {
            if flip {
                self.preview.markdown.property_source.insert(id);
            } else {
                self.preview.markdown.property_source.remove(&id);
            }
            self.set_property_panel_open(true);
            self.open_property_source(anchor);
        } else {
            if self
                .overlays
                .picker
                .property
                .as_ref()
                .is_some_and(|p| p.input == popup::PropertyInput::Source)
                && !self.finish_property_picker()
            {
                return;
            }
            if flip {
                self.preview.markdown.property_source.insert(id);
            } else {
                self.preview.markdown.property_source.remove(&id);
            }
            self.set_property_panel_open(true);
        }
        self.invalidate_property_panel();
    }

    fn invalidate_property_panel(&mut self) {
        self.preview.markdown.property_layout_dirty = true;
        self.panels.right_sidebar.tools.invalidate();
        self.request_redraw();
    }

    fn apply_property_key(&mut self, edit: &PropertyEdit, renamed: Option<&str>) -> bool {
        if !self.property_edit_current(edit) {
            return false;
        }
        let Some((name, prefix)) = edit.field.as_deref().zip(self.property_prefix()) else {
            return false;
        };
        let Some((span, replacement)) = properties::key_patch(&prefix, name, renamed) else {
            return false;
        };
        let spec = self.property_spec(name).cloned();
        if !self.apply_property_patch(span, replacement) {
            return false;
        }
        if let Some((new, spec)) = renamed.map(str::trim).zip(spec)
            && new != name
        {
            let scope = self.property_scope();
            self.update_state(|state| {
                if let Some(Json::Object(fields)) = state.note_property_schema.get_mut(&scope) {
                    fields.entry(new.to_owned()).or_insert(spec);
                }
            });
        }
        true
    }

    pub(in crate::app) fn remove_note_property(&mut self, index: usize) {
        let Some((doc, field)) = self.editor.active().zip(self.property_field(index)) else {
            return;
        };
        let edit = PropertyEdit {
            doc: doc.id,
            revision: doc.revision,
            field: Some(field.name),
            kind: field.kind,
        };
        if !self.apply_property_key(&edit, None) {
            self.flash(t!("properties-cannot-edit"));
        }
    }

    pub(in crate::app) fn remove_property_item(&mut self, index: usize, item: usize) {
        let Some((doc, field)) = self.editor.active().zip(self.property_field(index)) else {
            return;
        };
        let kind = self.property_kind(&field);
        let Some(mut labels) =
            properties::list_items(&field.input).filter(|labels| item < labels.len())
        else {
            return;
        };
        if !matches!(kind, Kind::List | Kind::MultiSelect) {
            return;
        }
        labels.remove(item);
        let edit = PropertyEdit {
            doc: doc.id,
            revision: doc.revision,
            field: Some(field.name.clone()),
            kind,
        };
        let options = option_text(&self.property_options(&field.name));
        if !self.apply_property(
            &edit,
            &field.name,
            &properties::list_input(&labels),
            &options,
        ) {
            self.flash(t!("properties-cannot-edit"));
        }
    }

    fn property_edit_current(&self, edit: &PropertyEdit) -> bool {
        self.can_edit_note_properties()
            && self
                .editor
                .active()
                .is_some_and(|doc| doc.id == edit.doc && doc.revision == edit.revision)
    }

    fn property_options(&self, name: &str) -> Vec<String> {
        self.property_spec(name)
            .and_then(|s| s.as_object()?.get("options"))
            .and_then(Json::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Json::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(in crate::app) fn open_property_menu(&mut self, index: Option<usize>, at: (f32, f32)) {
        if !self.can_edit_note_properties() {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        let mut options = Vec::new();
        let mut chosen = Vec::new();
        let mut block_list = false;
        if let Some(field) = index
            .and_then(|i| self.property_field(i))
            .filter(|f| f.editable)
        {
            let kind = self.property_kind(&field);
            if matches!(kind, Kind::List | Kind::MultiSelect)
                && let Some(prefix) = self.property_prefix()
            {
                block_list = properties::field_list_style(&prefix, &field.name)
                    == Some(properties::ListStyle::Block);
            }
            if kind.is_choice() {
                options = self.property_options(&field.name);
                if let Some((_, values)) = properties::input_value(kind, &field.input) {
                    chosen = values;
                    for value in &chosen {
                        if !options.contains(value) {
                            options.push(value.clone());
                        }
                    }
                }
                options.truncate(30);
            }
        }
        if let Some(index) = index
            && let Some(field) = self.property_field(index)
            && let Some(menu) = self.complex_top_menu(&field.name, index)
        {
            self.open_context_menu(MenuTarget::NoteProperty(menu), at);
            return;
        }
        self.open_context_menu(
            MenuTarget::NoteProperty(PropertyMenu {
                doc: doc.id,
                revision: doc.revision,
                index,
                options,
                chosen,
                block_list,
                nested_path: Vec::new(),
                value_kind: None,
                can_toggle_flow: false,
                flow_active: false,
                sibling_pos: None,
            }),
            at,
        );
    }

    pub(in crate::app) fn property_menu(&self, index: Option<usize>) -> Vec<MenuEntry> {
        let total = match self.property_prefix().as_deref().map(properties::header) {
            Some(Header::Valid { fields, .. }) => fields.len(),
            _ => 0,
        };
        match index {
            None => properties::path::ValueKind::ALL
                .into_iter()
                .map(|kind| MenuEntry::Item(MenuCommand::PropertyAddKind(kind), true))
                .collect(),
            Some(index) => {
                let Some(field) = self.property_field(index) else {
                    return Vec::new();
                };
                if let Some(menu) = self.complex_top_menu(&field.name, index) {
                    return self.nested_property_menu(&menu);
                }
                let kinds =
                    properties::convertible_targets(&field.value, self.property_kind(&field))
                        .into_iter()
                        .map(|option| MenuEntry::Item(MenuCommand::PropertyType(option.kind), true))
                        .collect();
                let mut menu = vec![MenuEntry::Item(MenuCommand::EditProperty, field.editable)];
                if field.editable {
                    menu.push(MenuEntry::Submenu(
                        t!("properties-type").into(),
                        None,
                        kinds,
                    ));
                    let kind = self.property_kind(&field);
                    if kind == Kind::Checkbox {
                        menu.extend([
                            MenuEntry::Item(MenuCommand::PropertyCheck(true), true),
                            MenuEntry::Item(MenuCommand::PropertyCheck(false), true),
                        ]);
                    }
                    if matches!(kind, Kind::List | Kind::MultiSelect) {
                        menu.push(MenuEntry::Item(MenuCommand::PropertyToggleListStyle, true));
                    }
                }
                menu.push(MenuEntry::Item(MenuCommand::PropertyExportYaml, true));
                menu.push(MenuEntry::Separator);
                menu.push(MenuEntry::Item(MenuCommand::PropertyMoveUp, index > 0));
                menu.push(MenuEntry::Item(
                    MenuCommand::PropertyMoveDown,
                    index + 1 < total,
                ));
                menu
            }
        }
    }

    pub(super) fn press_property_control(
        &mut self,
        control: plinth_richtext::overlay::PropertyControl,
        rect: plinth_render::Rect,
    ) {
        use plinth_preview::markdown::properties::control::{
            NestedAction, PropertyControl, RowAction,
        };
        use popup::PropertyInput;
        self.preview.markdown.property_focus = self.editor.active().map(|doc| doc.id);
        match control {
            PropertyControl::Add => self.open_property_menu(None, self.pointer.mouse),
            PropertyControl::Toggle => self.toggle_property_panel(),
            PropertyControl::Fields => self.show_property_source(false, rect),
            PropertyControl::Source => self.show_property_source(true, rect),
            PropertyControl::Cancel => self.cancel_property_source(),
            PropertyControl::Raw => self.open_property_source(rect),
            PropertyControl::Row(index, action) => match action {
                RowAction::Type => self.open_property_menu(Some(index), self.pointer.mouse),
                RowAction::Name => self.open_property_value(index, rect, PropertyInput::Name),
                RowAction::AddItem => {
                    self.open_property_value(index, rect, PropertyInput::ListItem)
                }
                RowAction::Value => self.open_property_value(index, rect, PropertyInput::Value),
                RowAction::Delete => self.remove_note_property(index),
                RowAction::RemoveItem(item) => self.remove_property_item(index, item),
                RowAction::Highlight => {}
            },
            PropertyControl::Nested(path, action) => match action {
                NestedAction::Value => {
                    self.open_nested_property_input(&path, rect, PropertyInput::NestedValue)
                }
                NestedAction::Key => {
                    self.open_nested_property_input(&path, rect, PropertyInput::NestedKey)
                }
                NestedAction::Bool => self.toggle_nested_property_bool(&path),
                NestedAction::Type => self.open_nested_property_menu(&path, self.pointer.mouse),
                NestedAction::AddKey => {
                    self.open_nested_property_input(&path, rect, PropertyInput::NestedAddKey)
                }
                NestedAction::AddItem => self.press_nested_add_item(&path, rect),
                NestedAction::Delete => self.remove_nested_property(&path),
            },
        }
    }

    pub(super) fn property_control_rect(
        &self,
        handle: &plinth_richtext::overlay::PropertyControl,
    ) -> Option<plinth_render::Rect> {
        self.hits
            .markdown_links
            .iter()
            .enumerate()
            .find_map(|(index, (rect, _))| {
                (self.hits.property_control(index) == Some(handle)).then_some(*rect)
            })
    }

    pub(in crate::app) fn start_add_property_kind(&mut self, kind: properties::path::ValueKind) {
        let sidebar_rect = self
            .panels
            .right_sidebar
            .add_anchor
            .take()
            .filter(|_| self.right_sidebar_open() || self.panels.right_sidebar.peek);
        if let Some(rect) = sidebar_rect {
            self.open_nested_property_input(
                &[],
                rect.inset(4.0, 1.0),
                popup::PropertyInput::NestedAddTop(kind),
            );
            if let Some(popup) = &mut self.overlays.picker.property {
                popup.sidebar_anchored = true;
            }
            self.place_property_picker();
            return;
        }
        self.set_property_panel_open(true);
        let anchor = self
            .property_control_rect(&plinth_richtext::overlay::PropertyControl::Add)
            .unwrap_or_else(|| {
                let area = if self.preview.markdown.area.w > 0.0 {
                    self.preview.markdown.area
                } else {
                    self.layout.editor
                };
                let bounds = area.inset(12.0, 8.0);
                let w = 180.0_f32.min(bounds.w.max(60.0));
                let h = 28.0;
                let x = self
                    .pointer
                    .mouse
                    .0
                    .clamp(bounds.x, (bounds.right() - w).max(bounds.x));
                let y = self
                    .pointer
                    .mouse
                    .1
                    .clamp(bounds.y, (bounds.bottom() - h).max(bounds.y));
                plinth_render::Rect::new(x, y, w, h)
            });
        self.open_nested_property_input(&[], anchor, popup::PropertyInput::NestedAddTop(kind));
    }

    pub(in crate::app) fn select_property_menu(&mut self, menu: PropertyMenu, cmd: MenuCommand) {
        if matches!(
            cmd,
            MenuCommand::PropertyExportYaml | MenuCommand::PropertyImportYaml
        ) {
            self.transfer_property_yaml(&menu, cmd == MenuCommand::PropertyExportYaml);
            return;
        }
        if !menu.nested_path.is_empty() {
            self.run_nested_property_menu(menu, cmd);
            return;
        }
        if let MenuCommand::PropertyAddKind(kind) = cmd {
            self.start_add_property_kind(kind);
            return;
        }
        if let MenuCommand::PropertyOption(i) = cmd {
            let Some((field, option)) = menu
                .index
                .and_then(|i| self.property_field(i))
                .zip(menu.options.get(i))
            else {
                return;
            };
            let kind = self.property_kind(&field);
            let value = match kind {
                Kind::Select => option.to_owned(),
                Kind::MultiSelect => {
                    let mut selected = menu.chosen;
                    if selected.contains(option) {
                        selected.retain(|value| value != option);
                    } else {
                        selected.push(option.clone());
                    }
                    option_text(&selected)
                }
                _ => return,
            };
            let edit = PropertyEdit {
                doc: menu.doc,
                revision: menu.revision,
                field: Some(field.name.clone()),
                kind,
            };
            let options = option_text(&self.property_options(&field.name));
            if !self.apply_property(&edit, &field.name, &value, &options) {
                self.flash(t!("properties-cannot-edit"));
            }
        } else {
            self.run_property_menu(menu.doc, menu.revision, menu.index, cmd);
        }
    }

    pub(in crate::app) fn run_property_menu(
        &mut self,
        doc: DocumentId,
        revision: u64,
        index: Option<usize>,
        cmd: MenuCommand,
    ) {
        if !self.can_edit_note_properties()
            || !self
                .editor
                .active()
                .is_some_and(|d| d.id == doc && d.revision == revision)
        {
            return;
        }
        if matches!(
            cmd,
            MenuCommand::PropertyMoveUp | MenuCommand::PropertyMoveDown
        ) {
            let Some(index) = index else {
                return;
            };
            let delta = if cmd == MenuCommand::PropertyMoveUp {
                -1
            } else {
                1
            };
            let Some((span, replacement)) = self
                .property_prefix()
                .and_then(|prefix| properties::move_patch(&prefix, index, delta))
            else {
                return;
            };
            if !self.apply_property_patch(span, replacement) {
                self.flash(t!("properties-cannot-edit"));
            }
            return;
        }
        let field = match index {
            None => None,
            Some(i) => match self.property_field(i).filter(|field| field.editable) {
                Some(field) => Some(field),
                None => return,
            },
        };
        if cmd == MenuCommand::PropertyToggleListStyle {
            let Some(field) = field else {
                return;
            };
            let Some(prefix) = self.property_prefix() else {
                return;
            };
            let current = properties::field_list_style(&prefix, &field.name)
                .unwrap_or(properties::ListStyle::Inline);
            let next = match current {
                properties::ListStyle::Inline => properties::ListStyle::Block,
                properties::ListStyle::Block => properties::ListStyle::Inline,
            };
            let Some((span, replacement)) =
                properties::list_style_patch(&prefix, &field.name, next)
            else {
                self.flash(t!("properties-cannot-edit"));
                return;
            };
            if !self.apply_property_patch(span, replacement) {
                self.flash(t!("properties-cannot-edit"));
            }
            return;
        }
        let mut reset_warning = false;
        let mut prefilled_override: Option<String> = None;
        let kind = match cmd {
            MenuCommand::PropertyType(kind) => {
                if let Some(ref f) = field {
                    let options = if kind.is_choice() {
                        option_text(&self.property_options(&f.name))
                    } else {
                        String::new()
                    };
                    let edit = PropertyEdit {
                        doc,
                        revision,
                        field: Some(f.name.clone()),
                        kind,
                    };
                    match properties::convert_node(&f.value, kind) {
                        properties::Conversion::Lossless(val) => {
                            if !self.apply_property(&edit, &f.name, &val, &options) {
                                self.flash(t!("properties-cannot-edit"));
                            }
                            return;
                        }
                        properties::Conversion::Reset(val) => {
                            reset_warning = true;
                            prefilled_override = Some(val);
                        }
                    }
                }
                kind
            }
            MenuCommand::EditProperty => {
                field.as_ref().map_or(Kind::Text, |f| self.property_kind(f))
            }
            MenuCommand::PropertyCheck(on) => {
                if let Some(field) = field {
                    let edit = PropertyEdit {
                        doc,
                        revision,
                        field: Some(field.name.clone()),
                        kind: Kind::Checkbox,
                    };
                    let _ = self.apply_property(
                        &edit,
                        &field.name,
                        if on { "true" } else { "false" },
                        "",
                    );
                }
                return;
            }
            _ => return,
        };
        let edit = PropertyEdit {
            doc,
            revision,
            field: field.as_ref().map(|f| f.name.clone()),
            kind,
        };
        let mut first = TextField::default();
        let mut second = TextField::default();
        if let Some(field) = field {
            let initial = prefilled_override.as_deref().unwrap_or(&field.input);
            first.set_text(initial);
            first.select_all();
            if kind.is_choice() {
                second.set_text(&option_text(&self.property_options(&field.name)));
            }
        }
        self.show_form_dialog(FormKind::Property(edit), first, DialogPart::Branch);
        if let Some(dialog) = &mut self.overlays.form_dialog {
            dialog.second = second;
            if reset_warning {
                dialog.error = Some(t!("properties-reset-warning").into());
            }
        }
    }

    pub(in crate::app) fn property_plan(
        &self,
        edit: &PropertyEdit,
        dialog: &FormDialog,
    ) -> FormPlan {
        let (name, value, options) = edit.input(
            dialog.name.text(),
            dialog.second.text(),
            dialog.third.text(),
        );
        let enabled = !name.is_empty()
            && properties::input_value(edit.kind, value).is_some()
            && (!edit.kind.is_choice() || option_input(options).is_some());
        FormPlan {
            confirm: t!("properties-apply"),
            enabled,
        }
    }

    pub(in crate::app) fn submit_property(&mut self, edit: PropertyEdit) {
        let Some(dialog) = self.overlays.form_dialog.as_ref() else {
            return;
        };
        let (name, value, options) = edit.input(
            dialog.name.text(),
            dialog.second.text(),
            dialog.third.text(),
        );
        let (name, value, options) = (name.to_owned(), value.to_owned(), options.to_owned());
        if self.apply_property(&edit, &name, &value, &options) {
            self.close_form_dialog();
        } else {
            self.flash(t!("properties-cannot-edit"));
            if let Some(dialog) = &mut self.overlays.form_dialog {
                dialog.error = Some(t!("properties-cannot-edit").into());
            }
            self.request_redraw();
        }
    }

    fn apply_property(
        &mut self,
        edit: &PropertyEdit,
        name: &str,
        value: &str,
        options: &str,
    ) -> bool {
        if !self.property_edit_current(edit) {
            return false;
        }
        let Some(prefix) = self.property_prefix() else {
            return false;
        };
        let Some((span, replacement)) =
            properties::patch(&prefix, name, edit.kind, value, edit.field.is_none())
        else {
            return false;
        };
        let scope = self.property_scope();
        let mut selected = if edit.kind.is_choice() {
            option_input(options).unwrap_or_default()
        } else {
            Vec::new()
        };
        if let Some((_, values)) = properties::input_value(edit.kind, value) {
            for value in values {
                if !selected.contains(&value) {
                    selected.push(value);
                }
            }
        }
        if !self.apply_property_patch(span, replacement) {
            return false;
        }
        if !(self.right_sidebar_present()
            && self.sidebar_tool() == crate::app::workspace::right_sidebar::tools::Tool::Properties)
        {
            self.set_property_panel_open(true);
        }
        if !scope.is_empty() {
            self.update_state(|state| {
                let section = state
                    .note_property_schema
                    .entry(scope)
                    .or_insert_with(|| Json::Object(BTreeMap::new()));
                if let Json::Object(fields) = section {
                    fields.insert(
                        name.to_owned(),
                        Json::Object(BTreeMap::from([
                            ("kind".into(), Json::String(edit.kind.id().into())),
                            (
                                "options".into(),
                                Json::Array(selected.into_iter().map(Json::String).collect()),
                            ),
                        ])),
                    );
                }
            });
        }
        // A type-only edit can change the row without changing the Markdown revision.
        self.invalidate_property_panel();
        true
    }

    pub(super) fn clear_property_schema(&mut self, name: &str) {
        let scope = self.property_scope();
        if scope.is_empty() {
            return;
        }
        self.update_state(|state| {
            if let Some(Json::Object(fields)) = state.note_property_schema.get_mut(&scope) {
                fields.remove(name);
            }
        });
    }

    pub(in crate::app) fn paste_property_yaml(&mut self) {
        if let Some(doc) = self.editor.active() {
            self.transfer_property_yaml(
                &PropertyMenu {
                    doc: doc.id,
                    revision: doc.revision,
                    index: None,
                    options: Vec::new(),
                    chosen: Vec::new(),
                    block_list: false,
                    nested_path: Vec::new(),
                    value_kind: None,
                    can_toggle_flow: false,
                    flow_active: false,
                    sibling_pos: None,
                },
                false,
            );
        }
    }

    fn transfer_property_yaml(&mut self, menu: &PropertyMenu, export: bool) {
        let Some(doc) = self
            .editor
            .active()
            .filter(|doc| doc.id == menu.doc && doc.revision == menu.revision)
        else {
            return;
        };
        let eol = doc.line_ending.as_str();
        if export {
            let path = if menu.nested_path.is_empty() {
                let Some(field) = menu.index.and_then(|index| self.property_field(index)) else {
                    return;
                };
                vec![properties::path::PathStep::Key(field.name)]
            } else {
                menu.nested_path.clone()
            };
            if let Some(text) = self
                .property_prefix()
                .and_then(|source| properties::export_property_to_yaml_fence(&source, &path, eol))
            {
                self.set_clipboard(text, false);
                self.flash(t!("editor-selection-copied"));
            }
            return;
        }
        let Some(text) = self.clipboard_text() else {
            return;
        };
        let source = self.property_prefix().unwrap_or_default();
        let mut fences = plinth_preview::markdown::code_fences(text.trim());
        let plan = fences
            .next()
            .filter(|fence| {
                let full = text.trim();
                let mut lines = full.lines();
                let first = lines.next().unwrap_or_default();
                let marker = first.chars().next().unwrap_or_default();
                let width = first.chars().take_while(|&ch| ch == marker).count();
                let last = lines.last().unwrap_or_default().trim_end();
                fence.info.eq_ignore_ascii_case("yaml")
                    && fence.source == (0..full.len())
                    && width >= 3
                    && last.len() >= width
                    && last.chars().all(|ch| ch == marker)
            })
            .and_then(|fence| {
                properties::import_yaml_fence_to_header(&source, &text.trim()[fence.content?], eol)
            });
        if !plan.is_some_and(|plan| self.apply_native_property_import(plan)) {
            self.flash(t!("properties-invalid-value"));
        }
    }

    fn apply_native_property_import(&mut self, plan: properties::HeaderImportPlan) -> bool {
        if !self.apply_property_patch(plan.replace, plan.insert) {
            return false;
        }
        self.set_property_panel_open(true);
        self.relayout();
        true
    }

    pub(in crate::app) fn property_conversion_loses_value(
        &self,
        menu: &PropertyMenu,
        target: Kind,
    ) -> bool {
        menu.index
            .and_then(|index| self.property_field(index))
            .is_some_and(|field| {
                matches!(
                    properties::convert_node(&field.value, target),
                    properties::Conversion::Reset(_)
                )
            })
    }

    /// 面板编辑只迁移正文选区，不把光标或视口带到 YAML 区域。
    pub(in crate::app) fn apply_property_patch(
        &mut self,
        span: std::ops::Range<usize>,
        replacement: String,
    ) -> bool {
        let Some(doc) = self.editor.active() else {
            return false;
        };
        let Some(rope) = doc.text().rope() else {
            return false;
        };
        if !span.is_empty() || !replacement.is_empty() {
            if rope.get_byte_slice(span.clone()).is_none() {
                return false;
            }
            let range = rope.byte_to_char(span.start)..rope.byte_to_char(span.end);
            let lines = rope.len_lines();
            let Ok(mut tx) = doc.literal_replacement(range.clone(), &replacement) else {
                return false;
            };
            // 用统一行尾后的实际落点计算偏移，保留反向选区。
            let end = tx.after.head;
            let map = |pos: usize| {
                if pos < range.start {
                    pos
                } else {
                    end + pos.saturating_sub(range.end)
                }
            };
            let selection =
                |s: plinth_core::Selection| plinth_core::Selection::new(map(s.anchor), map(s.head));
            tx.kind = plinth_core::EditKind::Prefix;
            tx.after = selection(tx.before);
            tx.extra_before = doc.extra_selections().to_vec();
            tx.extra_after = tx.extra_before.iter().copied().map(selection).collect();
            let before = tx
                .changes
                .first()
                .and_then(|change| self.before_property_patch(change));
            let Some(doc) = self.editor.active_mut() else {
                return false;
            };
            if doc.apply_planned_edit([tx], []).is_err() {
                return false;
            }
            let relayout = doc.text().rope().is_some_and(|r| r.len_lines() != lines);
            self.after_markdown_commit(before);
            if relayout {
                self.relayout();
            }
            self.reset_blink();
            self.request_redraw();
        }
        self.invalidate_property_panel();
        true
    }
}

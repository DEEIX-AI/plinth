//! In-place editing, boolean toggling, collection appending, layout switching, and menus for nested YAML nodes.

use plinth_i18n::t;
use plinth_preview::markdown::properties::control::{NestedAction, PropertyControl};
use plinth_preview::markdown::properties::path::{
    PathStep, ValueKind, add_key_patch, append_item_patch, convert_path_type_patch,
    insert_sibling_patch, move_path_patch, node_at_path, remove_path_patch, rename_key_patch,
    set_scalar_patch, toggle_bool_patch, toggle_collection_flow_patch,
};
use plinth_preview::markdown::properties::{self, Kind, YamlNode};
use plinth_render::Rect;

use super::popup::{PropertyInput, PropertyPopup};
use super::{App, MenuCommand, MenuEntry, MenuTarget, PropertyEdit, PropertyMenu};

impl App {
    pub(in crate::app) fn cancel_property_source(&mut self) {
        let Some(id) = self.editor.active().map(|doc| doc.id) else {
            return;
        };
        if self
            .overlays
            .picker
            .property
            .as_ref()
            .is_some_and(|p| p.input == PropertyInput::Source)
        {
            self.close_picker();
        }
        if self.markdown_front_matter_view() == plinth_config::FrontMatterView::Source {
            self.preview.markdown.property_source.insert(id);
        } else {
            self.preview.markdown.property_source.remove(&id);
        }
        self.invalidate_property_panel();
    }

    pub(in crate::app) fn toggle_nested_property_bool(&mut self, path: &[PathStep]) {
        if !self.can_edit_note_properties() {
            return;
        }
        let Some((span, replacement)) = self
            .property_prefix()
            .and_then(|prefix| toggle_bool_patch(&prefix, path))
        else {
            self.flash(t!("properties-cannot-edit"));
            return;
        };
        if !self.apply_property_patch(span, replacement) {
            self.flash(t!("properties-cannot-edit"));
        }
    }

    pub(in crate::app) fn append_nested_property_item(
        &mut self,
        path: &[PathStep],
        input: Option<&str>,
    ) -> bool {
        if !self.can_edit_note_properties() {
            return false;
        }
        let Some((span, replacement)) = self
            .property_prefix()
            .and_then(|prefix| append_item_patch(&prefix, path, input))
        else {
            self.flash(t!("properties-cannot-edit"));
            return false;
        };
        if !self.apply_property_patch(span, replacement) {
            self.flash(t!("properties-cannot-edit"));
            return false;
        }
        true
    }

    pub(in crate::app) fn press_nested_add_item(&mut self, path: &[PathStep], anchor: Rect) {
        let is_template_list = self
            .property_prefix()
            .and_then(|p| node_at_path(&p, path))
            .is_some_and(|n| {
                matches!(
                    n,
                    YamlNode::Seq {
                        items,
                        flow: false
                    } if items.is_empty() || !items.iter().all(YamlNode::is_scalar)
                )
            });
        if is_template_list {
            let _ = self.append_nested_property_item(path, None);
        } else {
            self.open_nested_property_input(path, anchor, PropertyInput::NestedAddItem);
        }
    }

    pub(in crate::app) fn remove_nested_property(&mut self, path: &[PathStep]) {
        if !self.can_edit_note_properties() {
            return;
        }
        let Some((span, replacement)) = self
            .property_prefix()
            .and_then(|prefix| remove_path_patch(&prefix, path))
        else {
            self.flash(t!("properties-cannot-edit"));
            return;
        };
        if !self.apply_property_patch(span, replacement) {
            self.flash(t!("properties-cannot-edit"));
        }
    }

    pub(in crate::app) fn open_nested_property_input(
        &mut self,
        path: &[PathStep],
        anchor: Rect,
        input: PropertyInput,
    ) {
        if !self.can_edit_note_properties() {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        let node = self
            .property_prefix()
            .and_then(|prefix| node_at_path(&prefix, path));

        let (original, target) = match input {
            PropertyInput::NestedValue => {
                let text = match node {
                    Some(YamlNode::Null) | None => String::new(),
                    Some(YamlNode::Number(n)) => n,
                    Some(YamlNode::Text(t)) => t,
                    Some(YamlNode::Bool(b)) => b.to_string(),
                    _ => return,
                };
                (
                    text,
                    PropertyControl::Nested(path.to_vec(), NestedAction::Value),
                )
            }
            PropertyInput::NestedKey => {
                let Some(PathStep::Key(k)) = path.last() else {
                    return;
                };
                (
                    k.clone(),
                    PropertyControl::Nested(path.to_vec(), NestedAction::Key),
                )
            }
            PropertyInput::NestedAddItem => (
                String::new(),
                PropertyControl::Nested(path.to_vec(), NestedAction::AddItem),
            ),
            PropertyInput::NestedAddKey => (
                String::new(),
                PropertyControl::Nested(path.to_vec(), NestedAction::AddKey),
            ),
            PropertyInput::NestedAddTop(_) => (String::new(), PropertyControl::Add),
            _ => return,
        };
        let (name, month) = (
            match path.last() {
                Some(PathStep::Key(k)) => k.clone(),
                _ => String::new(),
            },
            super::popup::today(),
        );
        self.start_property_picker(PropertyPopup {
            choices_hidden: false,
            edit: PropertyEdit {
                doc: doc.id,
                revision: doc.revision,
                field: (!path.is_empty()).then_some(name.clone()),
                kind: Kind::Text,
            },
            anchor,
            input,
            target,
            name,
            original,
            options: Vec::new(),
            chosen: Vec::new(),
            rows: Vec::new(),
            month: (month.0, month.1),
            source_error: None,
            nested_path: path.to_vec(),
            sidebar_anchored: false,
        });
    }

    pub(in crate::app) fn apply_nested_property_input(
        &mut self,
        path: &[PathStep],
        input: PropertyInput,
        text: &str,
    ) -> bool {
        if !self.can_edit_note_properties() {
            return false;
        }
        let Some(prefix) = self.property_prefix() else {
            return false;
        };
        let patch = match input {
            PropertyInput::NestedValue => set_scalar_patch(&prefix, path, text, false),
            PropertyInput::NestedKey => rename_key_patch(&prefix, path, text),
            PropertyInput::NestedAddItem => {
                if text.trim().is_empty() {
                    return true;
                }
                append_item_patch(&prefix, path, Some(text))
            }
            PropertyInput::NestedAddKey => {
                if text.trim().is_empty() {
                    return true;
                }
                add_key_patch(&prefix, path, text, ValueKind::String)
            }
            PropertyInput::NestedAddTop(kind) => {
                if text.trim().is_empty() {
                    return true;
                }
                add_key_patch(&prefix, path, text, kind)
            }
            _ => return false,
        };
        let Some((span, replacement)) = patch else {
            return false;
        };
        self.apply_property_patch(span, replacement)
    }

    pub(in crate::app) fn open_nested_property_menu(&mut self, path: &[PathStep], at: (f32, f32)) {
        if !self.can_edit_note_properties() {
            return;
        }
        let Some(doc) = self.editor.active() else {
            return;
        };
        let Some(prefix) = self.property_prefix() else {
            return;
        };
        let Some(node) = node_at_path(&prefix, path) else {
            return;
        };
        let (can_toggle_flow, flow_active) = match &node {
            YamlNode::Seq { flow, .. } | YamlNode::Map { flow, .. } => (true, *flow),
            _ => (false, false),
        };
        let sibling_pos = sibling_position(&prefix, path);
        self.open_context_menu(
            MenuTarget::NoteProperty(PropertyMenu {
                doc: doc.id,
                revision: doc.revision,
                index: None,
                options: Vec::new(),
                chosen: Vec::new(),
                block_list: !flow_active,
                nested_path: path.to_vec(),
                value_kind: Some(ValueKind::from_node(&node)),
                can_toggle_flow,
                flow_active,
                sibling_pos,
            }),
            at,
        );
    }

    pub(in crate::app) fn nested_property_menu(&self, menu: &PropertyMenu) -> Vec<MenuEntry> {
        let mut entries = vec![
            MenuEntry::Heading(t!("properties-convert-to").into()),
            MenuEntry::Item(MenuCommand::PropertyNestedType(ValueKind::Array), true),
            MenuEntry::Item(MenuCommand::PropertyNestedType(ValueKind::Object), true),
            MenuEntry::Heading(t!("properties-reset-to").into()),
            MenuEntry::Item(MenuCommand::PropertyNestedType(ValueKind::String), true),
            MenuEntry::Item(MenuCommand::PropertyNestedType(ValueKind::Number), true),
            MenuEntry::Item(MenuCommand::PropertyNestedType(ValueKind::Boolean), true),
            MenuEntry::Item(MenuCommand::PropertyNestedType(ValueKind::Null), true),
        ];
        if menu.can_toggle_flow {
            entries.push(MenuEntry::Separator);
            entries.push(MenuEntry::Item(MenuCommand::PropertyNestedToggleFlow, true));
        }
        if let Some((idx, total)) = menu.sibling_pos {
            entries.push(MenuEntry::Separator);
            entries.push(MenuEntry::Item(MenuCommand::PropertyNestedInsert(-1), true));
            entries.push(MenuEntry::Item(MenuCommand::PropertyNestedInsert(1), true));
            entries.push(MenuEntry::Item(
                MenuCommand::PropertyNestedMove(-1),
                idx > 0,
            ));
            entries.push(MenuEntry::Item(
                MenuCommand::PropertyNestedMove(1),
                idx + 1 < total,
            ));
        }
        if !menu.nested_path.is_empty() {
            entries.push(MenuEntry::Separator);
            entries.push(MenuEntry::Item(MenuCommand::PropertyExportYaml, true));
            entries.push(MenuEntry::Item(MenuCommand::PropertyNestedDelete, true));
        }
        entries
    }

    pub(in crate::app) fn run_nested_property_menu(
        &mut self,
        menu: PropertyMenu,
        cmd: MenuCommand,
    ) {
        if !self.can_edit_note_properties()
            || !self
                .editor
                .active()
                .is_some_and(|d| d.id == menu.doc && d.revision == menu.revision)
        {
            return;
        }
        let Some(prefix) = self.property_prefix() else {
            return;
        };
        let path = &menu.nested_path;
        let patch = match cmd {
            MenuCommand::PropertyNestedType(kind) => convert_path_type_patch(&prefix, path, kind),
            MenuCommand::PropertyNestedToggleFlow => toggle_collection_flow_patch(&prefix, path),
            MenuCommand::PropertyNestedInsert(delta) => {
                insert_sibling_patch(&prefix, path, delta > 0)
            }
            MenuCommand::PropertyNestedMove(delta) => {
                move_path_patch(&prefix, path, delta as isize)
            }
            MenuCommand::PropertyNestedDelete => remove_path_patch(&prefix, path),
            MenuCommand::PropertyMoveUp => move_path_patch(&prefix, path, -1),
            MenuCommand::PropertyMoveDown => move_path_patch(&prefix, path, 1),
            _ => return,
        };
        let Some((span, replacement)) = patch else {
            return;
        };
        if !self.apply_property_patch(span, replacement) {
            self.flash(t!("properties-cannot-edit"));
            return;
        }
        if matches!(cmd, MenuCommand::PropertyNestedType(_))
            && let [PathStep::Key(top)] = path.as_slice()
        {
            self.clear_property_schema(top);
        }
    }

    pub(in crate::app) fn complex_top_menu(
        &self,
        name: &str,
        index: usize,
    ) -> Option<PropertyMenu> {
        let doc = self.editor.active()?;
        let prefix = self.property_prefix()?;
        let path = vec![PathStep::Key(name.to_owned())];
        let node = node_at_path(&prefix, &path)?;
        let (can_toggle_flow, flow_active) = match &node {
            YamlNode::Seq { flow, .. } | YamlNode::Map { flow, .. } => (true, *flow),
            _ => (false, false),
        };
        let sibling_pos = sibling_position(&prefix, &path);
        let _ = index;
        Some(PropertyMenu {
            doc: doc.id,
            revision: doc.revision,
            index: Some(index),
            options: Vec::new(),
            chosen: Vec::new(),
            block_list: !flow_active,
            nested_path: path.to_vec(),
            value_kind: Some(ValueKind::from_node(&node)),
            can_toggle_flow,
            flow_active,
            sibling_pos,
        })
    }
}

fn sibling_position(prefix: &str, path: &[PathStep]) -> Option<(usize, usize)> {
    let parent_path = path.get(..path.len().checked_sub(1)?)?;
    let last = path.last()?;
    if parent_path.is_empty() {
        let properties::Header::Valid { fields, .. } = properties::header(prefix) else {
            return None;
        };
        let PathStep::Key(k) = last else {
            return None;
        };
        let idx = fields.iter().position(|f| f.name == *k)?;
        return Some((idx, fields.len()));
    }
    let parent = node_at_path(prefix, parent_path)?;
    match (parent, last) {
        (YamlNode::Map { entries, .. }, PathStep::Key(k)) => {
            let idx = entries.iter().position(|(ek, _)| ek == k)?;
            Some((idx, entries.len()))
        }
        (YamlNode::Seq { items, .. }, PathStep::Index(i)) => {
            (*i < items.len()).then_some((*i, items.len()))
        }
        _ => None,
    }
}

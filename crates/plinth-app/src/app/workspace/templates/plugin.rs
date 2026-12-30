//! A template command may write only to the local Markdown selection it was opened for.

use std::path::PathBuf;

use plinth_core::{Selection, movement};
use plinth_editor::{DocumentId, PaneId, PreviewKind};
use plinth_i18n::t;

use crate::app::App;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluginTemplateTarget {
    pane: PaneId,
    document: DocumentId,
    path: Option<PathBuf>,
    revision: u64,
    selection: Selection,
    live: bool,
    // The final paragraph and missing cells can share the very same source offset.
    virtual_tail: bool,
    table: Option<crate::app::preview::markdown::TableSelection>,
}

impl App {
    // The picker can be opened before any templates are registered.
    pub(crate) fn plugin_template_target(&self) -> Option<PluginTemplateTarget> {
        let doc = self.editor.active()?;
        Some(PluginTemplateTarget {
            pane: self.editor.panes.focused,
            document: doc.id,
            path: doc.path.clone(),
            revision: doc.revision,
            selection: doc.selection,
            live: self.markdown_live(),
            virtual_tail: self.virtual_tail_active(),
            table: self.active_table_selection(),
        })
    }

    pub(crate) fn can_insert_plugin_template(&self) -> bool {
        let Ok(doc) = self.template_insert_target() else {
            return false;
        };
        if doc.preview_kind() != Some(PreviewKind::Markdown)
            || doc.path.as_deref().is_some_and(plinth_backend::is_remote)
            || doc.has_cursors()
            || self
                .active_table_selection()
                .is_some_and(|table| table.anchor != table.focus)
            || !self.ime.preedit.is_empty()
            || !self.ime.field_preedit.is_empty()
        {
            return false;
        }
        // Reject stale or split grapheme/CRLF positions instead of silently moving the edit.
        doc.text().rope().is_some_and(|rope| {
            [doc.selection.anchor, doc.selection.head]
                .into_iter()
                .all(|pos| {
                    pos <= rope.len_chars() && movement::snap_rope_to_grapheme(rope, pos) == pos
                })
        })
    }

    pub(in crate::app) fn insert_plugin_template(&mut self, content: &str) {
        if !self.can_insert_plugin_template() {
            self.flash(t!("plugin-template-unavailable"));
            return;
        }
        self.insert_template_content(content);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::app::{Focus, snapshot::blank_app};
    use crate::keymap::Action;
    use plinth_backend::fs;
    use plinth_editor::PreviewMode;

    fn text(app: &App) -> String {
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
    }

    #[test]
    fn plugin_template_empty_expansion_keeps_selection_revision_and_history() {
        let mut app = blank_app(false);
        app.new_file();
        app.insert_plugin_template("不应删除🙂");
        app.editor.active_mut().unwrap().title = None;
        let selection = Selection::new(5, 0);
        app.editor.active_mut().unwrap().selection = selection;
        let before = app.plugin_template_target();
        for raw in [
            "",
            " \t\r\n",
            "{{cursor}}",
            "\u{feff} {{ cursor }}\n",
            "{{title}}",
        ] {
            app.insert_plugin_template(raw);
            assert_eq!(text(&app), "不应删除🙂");
            assert_eq!(app.plugin_template_target(), before);
        }
        assert!(app.run_action(Action::Undo));
        assert!(text(&app).is_empty());
    }

    #[test]
    fn plugin_template_properties_only_preserve_selected_text_and_direction() {
        let mut app = blank_app(false);
        app.new_file();
        let original = "前选中🙂后";
        app.insert_plugin_template(original);
        let selection = Selection::new(4, 1);
        app.editor.active_mut().unwrap().selection = selection;
        let patch = "---\nauthor: Alice\n---\n\n{{cursor}}";
        app.focus = Focus::RightSidebar;
        app.insert_plugin_template(patch);
        assert_eq!(app.focus, Focus::Editor);
        let merged = text(&app);
        assert_eq!(merged, format!("---\nauthor: Alice\n---\n\n{original}"));
        let shift = merged.chars().count() - original.chars().count();
        assert_eq!(
            app.editor.active().unwrap().selection,
            Selection::new(4 + shift, 1 + shift)
        );
        let before = app.plugin_template_target();
        app.focus = Focus::RightSidebar;
        app.insert_plugin_template(patch);
        assert_eq!(app.plugin_template_target(), before);
        assert_eq!(app.focus, Focus::RightSidebar);
        app.focus = Focus::Editor;
        assert!(app.run_action(Action::Undo));
        assert_eq!(text(&app), original);
        assert_eq!(app.editor.active().unwrap().selection, selection);
        assert!(app.run_action(Action::Redo));
        assert_eq!(text(&app), merged);
    }

    #[test]
    fn plugin_template_is_one_edit_with_yaml_unicode_selection_and_cursor() {
        for (eol, mode) in [("\n", PreviewMode::Source), ("\r\n", PreviewMode::Preview)] {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("示例.md");
            let prefix = format!("---{eol}title: 原标题{eol}---{eol}前");
            let original = format!("{prefix}选中🙂后{eol}");
            fs::write(&path, &original).unwrap();
            let mut app = blank_app(false);
            app.open_path(&path);
            app.set_preview_mode(mode);
            let start = prefix.chars().count();
            let selection = Selection::new(start + 3, start);
            app.editor.active_mut().unwrap().selection = selection;
            app.focus = Focus::Picker;
            let before = app.plugin_template_target().unwrap();
            app.insert_plugin_template("---\nauthor: Alice\n---\n\n{{title}}🌿\n甲{{cursor}}乙");
            let inserted = text(&app);
            assert!(inserted.contains("title: 原标题"));
            assert!(inserted.contains("author: Alice"));
            assert!(inserted.ends_with(&format!("前示例🌿{eol}甲乙后{eol}")));
            assert!(!inserted.replace(eol, "").contains(['\r', '\n']));
            let cursor = Selection::point(inserted[..inserted.find('乙').unwrap()].chars().count());
            assert_eq!(app.editor.active().unwrap().selection, cursor);
            assert_eq!(app.focus, Focus::Editor);

            assert!(app.run_action(Action::Undo));
            assert_eq!(text(&app), original);
            assert_eq!(app.editor.active().unwrap().selection, selection);
            assert_ne!(app.plugin_template_target().unwrap(), before);
            assert!(app.run_action(Action::Redo));
            assert_eq!(text(&app), inserted);
            assert_eq!(app.editor.active().unwrap().selection, cursor);
        }
    }

    #[test]
    fn plugin_template_never_replaces_selection_on_unsafe_merge_or_invalid_target() {
        let mut app = blank_app(false);
        assert!(!app.can_insert_plugin_template());
        app.new_file();
        app.insert_plugin_template("保留👩‍💻正文");
        let original = text(&app);
        assert_eq!(original, "保留👩‍💻正文");
        let selection = Selection::new(2, 0);
        app.editor.active_mut().unwrap().selection = selection;
        let before = app.plugin_template_target().unwrap();
        app.insert_plugin_template("---\ntags: [broken\n---\nBody\n");
        assert_eq!(app.plugin_template_target().unwrap(), before);
        assert_eq!(text(&app), original);

        let reject = |app: &mut App| {
            assert!(!app.can_insert_plugin_template());
            let doc = app.editor.active().unwrap();
            let revision = doc.revision;
            let saved = doc.selections();
            app.insert_plugin_template("替换");
            assert_eq!(text(app), original);
            let doc = app.editor.active().unwrap();
            assert_eq!(doc.revision, revision);
            assert_eq!(doc.selections(), saved);
        };
        app.ime.preedit = "wen".into();
        reject(&mut app);
        app.ime.preedit.clear();
        app.ime.field_preedit = "ti".into();
        reject(&mut app);
        app.ime.field_preedit.clear();
        app.editor.active_mut().unwrap().set_locked(true);
        reject(&mut app);
        app.editor.active_mut().unwrap().set_locked(false);
        for pos in [3, 999] {
            app.editor.active_mut().unwrap().selection = Selection::point(pos);
            reject(&mut app);
        }
        app.editor
            .active_mut()
            .unwrap()
            .set_selections(vec![Selection::point(0), Selection::point(2)], 0);
        reject(&mut app);
        let doc = app.editor.active_mut().unwrap();
        doc.set_selections(vec![selection], 0);
        let remote = plinth_backend::Target::new("remote-template").unwrap();
        doc.path = Some(plinth_backend::virtual_path(&remote, b"/note.md"));
        reject(&mut app);
        let doc = app.editor.active_mut().unwrap();
        doc.path = None;
        doc.set_language("note.txt");
        reject(&mut app);
    }
}

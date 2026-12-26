//! 剪贴板写入和附件准备失败时，不应提交任何删除。

use super::*;
use crate::keymap::Action;
use plinth_core::Selection;
use plinth_editor::Command;

const GRID: &str = "| A | B | C |\n| --- | --- | --- |\n| 1 | 2 | 3 |\n| 4 | 5 | 6 |\n";

fn refuse_write(app: &mut App) {
    assert!(app.set_clipboard("previous".into(), true));
    app.sync_markdown_copy_source(&["previous"]);
    app.clipboard.unavailable = true;
    app.status.message = None;
}

fn assert_refused(app: &App, source: &str) {
    assert_eq!(doc_text(app), source);
    assert_eq!(app.clipboard.copied.as_deref(), Some("previous"));
    assert!(app.clipboard.holds_line("previous"));
    assert!(app.markdown_copy_source_for(&[Some("previous")]).is_some());
    assert_eq!(
        app.status.message.as_deref(),
        Some(plinth_i18n::t!("editor-paste-clipboard-unavailable"))
    );
}

#[test]
fn failed_rich_text_and_file_copies_keep_previous_clipboard_metadata() {
    let (mut app, dir) = live_doc("clipboard-copy-metadata", GRID);
    refuse_write(&mut app);
    app.copy_as_rich_text();
    assert_refused(&app, GRID);
    let files = [dir.join("LIVE.md")];
    assert!(!app.copy_entries(&files));
    assert!(app.clipboard.holds_line("previous"));
    assert!(app.markdown_copy_source_for(&[Some("previous")]).is_some());
    app.clipboard.unavailable = false;
    assert!(app.copy_entries(&files));
    assert!(!app.clipboard.holds_line("previous"));
    assert!(app.markdown_copy_source_for(&[Some("previous")]).is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn failed_cut_preserves_text_lines_cursors_and_copy_source() {
    let source = "keep this\nkeep that\nlast\n";
    let (mut app, dir) = live_doc("clipboard-cut-text", source);
    app.set_preview_mode(PreviewMode::Source);
    app.focus = Focus::Editor;
    for selections in [
        vec![Selection::new(4, 0)],
        vec![Selection::point(1)],
        vec![Selection::new(0, 4), Selection::new(10, 14)],
        vec![Selection::point(1), Selection::point(11)],
    ] {
        app.editor
            .active_mut()
            .unwrap()
            .set_selections(selections, 0);
        let doc = app.editor.active().unwrap();
        let (before, revision) = (doc.selections(), doc.revision);
        refuse_write(&mut app);
        assert!(app.run_action(Action::Cut));
        assert_refused(&app, source);
        let doc = app.editor.active().unwrap();
        assert_eq!(doc.selections(), before);
        assert_eq!(doc.revision, revision);
        app.clipboard.unavailable = false;
    }
    app.copy(true);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("keep this\nkeep that\n")
    );
    assert_eq!(doc_text(&app), "last\n");
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn failed_block_cut_consumes_the_action_without_deleting_the_section_or_current_line() {
    use crate::app::preview::markdown::block_ops::BlockSelection;
    use plinth_richtext::ByteOffset;

    let source = "# Doc\n\n## Alpha\n\nText\n\n## Beta\n\nOther\n";
    let (mut app, dir) = live_doc("clipboard-cut-block", source);
    let doc = app.editor.active().unwrap();
    let heading = ByteOffset::range(7..15);
    app.preview.markdown.blocks.selection = Some(BlockSelection {
        doc: doc.id,
        revision: doc.revision,
        anchor: heading.clone(),
        ranges: vec![heading, ByteOffset::range(17..21)],
    });
    refuse_write(&mut app);
    assert!(app.run_action(Action::Cut));
    assert_refused(&app, source);
    assert_eq!(app.active_block_selection().unwrap().ranges.len(), 2);
    app.clipboard.unavailable = false;
    app.copy(true);
    assert!(!doc_text(&app).contains("Alpha"));
    assert!(doc_text(&app).contains("Beta"));
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), source);
    let _ = std::fs::remove_dir_all(dir);
}

fn select_rectangle(app: &mut App) {
    use winit::event::MouseButton;
    paint(app);
    let hit = app.hits.markdown_tables[0].clone();
    let x = hit.rect.x;
    let y = hit.rect.y;
    app.on_mouse_move(x + hit.cols[0] / 2.0, y + hit.rows[0] / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(
        x + hit.cols[0] + hit.cols[1] / 2.0,
        y + hit.rows[0] + hit.rows[1] / 2.0,
    );
    app.on_mouse_up(MouseButton::Left);
    assert!(app.active_table_selection().is_some());
}

#[test]
fn failed_rectangle_cut_preserves_cells_and_overlay() {
    let (mut app, dir) = live_doc("clipboard-cut-rectangle", GRID);
    select_rectangle(&mut app);
    refuse_write(&mut app);
    assert!(app.run_action(Action::Cut));
    assert_refused(&app, GRID);
    assert!(app.active_table_selection().is_some());
    app.clipboard.unavailable = false;
    app.copy(true);
    assert!(!doc_text(&app).contains('A'));
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), GRID);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn failed_table_handle_cut_preserves_rows_and_columns() {
    let (mut app, dir) = live_doc("clipboard-cut-handles", GRID);
    for op in ["cut-row", "cut-column"] {
        settle(&mut app);
        let range = app.hits.markdown_tables[0].range.clone();
        refuse_write(&mut app);
        assert!(app.run_table_handle_op(range.clone(), 1, 1, op));
        assert_refused(&app, GRID);
        app.clipboard.unavailable = false;
        assert!(app.run_table_handle_op(range, 1, 1, op));
        assert_ne!(doc_text(&app), GRID);
        app.run(Command::Undo);
        assert_eq!(doc_text(&app), GRID);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn failed_file_paste_keeps_rectangle_and_successful_paste_undoes_in_one_step() {
    use plinth_config::ImageInsertAction::{CopyExternal, KeepPath};

    let (mut app, dir) = live_doc("clipboard-file-rectangle", GRID);
    let outside = empty_folder("clipboard-external-image");
    let file = outside.join("missing.png");
    let local = dir.join("moved.png");
    let folder = dir.join("folder.png");
    std::fs::create_dir(&folder).unwrap();
    select_rectangle(&mut app);
    let selected = app.active_table_selection().unwrap();
    for (action, path) in [
        (CopyExternal, local),
        (CopyExternal, folder),
        (KeepPath, dir.join("missing.pdf")),
        (KeepPath, file.clone()),
        (CopyExternal, file.clone()),
    ] {
        app.config.markdown_image_insert_action = Some(action);
        app.clipboard.copied_files = vec![path];
        app.paste();
        assert_eq!(doc_text(&app), GRID);
        assert_eq!(app.active_table_selection().as_ref(), Some(&selected));
    }

    std::fs::write(&file, b"example").unwrap();
    app.config.markdown_image_folder = Some("pics".into());
    app.clipboard.copied_files.push(dir.join("missing.pdf"));
    app.paste();
    assert_eq!(doc_text(&app), GRID);
    assert_eq!(app.active_table_selection().as_ref(), Some(&selected));
    assert!(!dir.join("pics").exists());
    app.clipboard.copied_files = vec![file];
    app.paste();
    let after = doc_text(&app);
    assert_eq!(after.matches("![").count(), 1, "{after}");
    assert!(
        after.contains(" | C |") && after.contains(" | 3 |"),
        "{after}"
    );
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), GRID);
    let _ = std::fs::remove_dir_all(outside);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn existing_directory_can_replace_a_rectangle_with_a_link() {
    let (mut app, dir) = live_doc("clipboard-directory-rectangle", GRID);
    let folder = dir.join("documents");
    std::fs::create_dir(&folder).unwrap();
    select_rectangle(&mut app);
    app.clipboard.copied_files = vec![folder];
    app.paste();
    let after = doc_text(&app);
    assert_eq!(after.matches("[documents](").count(), 1, "{after}");
    assert!(!after.contains(" | B |"));
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), GRID);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn empty_paste_and_cancelled_or_stale_image_prompt_preserve_the_grid() {
    let (mut app, dir) = live_doc("clipboard-image-rectangle", GRID);
    select_rectangle(&mut app);
    app.paste();
    assert_eq!(doc_text(&app), GRID);
    assert!(app.active_table_selection().is_some());

    app.config.markdown_ask_image_name = Some(true);
    app.config.markdown_image_folder = Some("pics".into());
    app.clipboard.copied_image = Some(b"image".to_vec());
    app.paste();
    assert!(app.bars.goto_input.is_some());
    app.close_prompt();
    app.focus = Focus::Editor;
    assert_eq!(doc_text(&app), GRID);
    assert!(app.active_table_selection().is_some());
    app.paste();
    assert!(app.bars.goto_input.is_some());
    app.clear_table_selection_overlay();
    app.submit_prompt();
    assert_eq!(doc_text(&app), GRID);
    assert!(!dir.join("pics").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clicking_the_image_name_field_keeps_the_paste_target() {
    let (mut app, dir) = live_doc("clipboard-click-image-name", GRID);
    select_rectangle(&mut app);
    let original = app.active_table_selection().unwrap();
    app.config.markdown_ask_image_name = Some(true);
    app.config.markdown_image_folder = Some("pics".into());
    app.clipboard.copied_image = Some(b"image".to_vec());
    app.paste();
    paint(&mut app);
    let bar = app.prompt_bar();
    click(&mut app, (bar.x + bar.w / 2.0, bar.y + bar.h / 2.0));
    assert_eq!(app.active_table_selection(), Some(original));
    app.edit_field(|field| {
        field.select_all();
        field.insert("chosen")
    });
    named_key(&mut app, winit::keyboard::NamedKey::Enter);
    assert_eq!(
        std::fs::read(dir.join("pics/chosen.png")).unwrap(),
        b"image"
    );
    assert_eq!(doc_text(&app).matches("chosen.png").count(), 1);
    assert!(app.active_table_selection().is_none());
    app.run(Command::Undo);
    assert_eq!(doc_text(&app), GRID);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn failed_cut_in_an_input_field_preserves_the_selection() {
    let (mut app, dir) = live_doc("clipboard-cut-field", "original");
    app.config.markdown_ask_image_name = Some(true);
    app.paste_image(b"image");
    let before = app
        .bars
        .goto_input
        .as_ref()
        .unwrap()
        .selected_text()
        .to_owned();
    assert!(!before.is_empty());
    refuse_write(&mut app);
    assert!(app.run_field_edit_action(Action::Cut));
    assert_eq!(
        app.bars.goto_input.as_ref().unwrap().selected_text(),
        before
    );
    assert_refused(&app, "original");
    let _ = std::fs::remove_dir_all(dir);
}

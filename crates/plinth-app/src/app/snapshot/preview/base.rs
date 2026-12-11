//! End-to-end tests for Obsidian Bases (`.base`) parsing, rendering, interaction,
//! surgical frontmatter writeback, and note/base creation.

use super::*;
use crate::app::input::context_menu::MenuCommand;
use crate::app::preview::base::Target;
use crate::layout::preview_segments;
use plinth_editor::{PreviewKind, PreviewMode, TabSurface};
use plinth_preview::base::{CellValue, SummaryOp, ViewKind};
use winit::event::ElementState;
use winit::keyboard::{Key, KeyCode, KeyLocation, NamedKey, PhysicalKey};

fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn app_base(dir: &Path, base_path: &Path) -> App {
    let mut app = blank_app(false);
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(dir);
    app.open_path(base_path);
    base_paint(&mut app);
    app
}

fn base_paint(app: &mut App) {
    app.advance_previews();
    paint(app);
}

fn press_base_target(app: &mut App, target: Target) {
    let rect = app
        .preview
        .base
        .layout
        .hits
        .iter()
        .rev()
        .find(|(_, hit)| *hit == target)
        .unwrap_or_else(|| panic!("missing Base hit target {target:?}"))
        .0;
    click(app, center(rect));
    base_paint(app);
}

fn send_named_key(app: &mut App, named: NamedKey, code: KeyCode) {
    let press = crate::app::input::keyboard::KeyPress {
        state: ElementState::Pressed,
        logical_key: Key::Named(named),
        physical_key: PhysicalKey::Code(code),
        location: KeyLocation::Standard,
        text: None,
        repeat: false,
    };
    app.on_key_press(&press, "", None);
}

fn type_str(app: &mut App, text: &str) {
    for ch in text.chars() {
        let s = ch.to_string();
        let press = crate::app::input::keyboard::KeyPress {
            state: ElementState::Pressed,
            logical_key: Key::Character(s.clone().into()),
            physical_key: PhysicalKey::Code(KeyCode::KeyA),
            location: KeyLocation::Standard,
            text: Some(s.clone()),
            repeat: false,
        };
        app.on_key_press(&press, &s, None);
    }
}

fn write_demo_vault(dir: &Path) -> PathBuf {
    let books = dir.join("Books");
    let assets = dir.join("Assets");
    let obsidian = dir.join(".obsidian");
    std::fs::create_dir_all(&books).unwrap();
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::create_dir_all(&obsidian).unwrap();

    std::fs::write(
        obsidian.join("types.json"),
        r#"{"types":{"pages":"number","read":"number","done":"checkbox","rating":"number","status":"text","cover":"text"}}"#,
    )
    .unwrap();

    std::fs::write(
        assets.join("cover-rust.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 80"><rect width="120" height="80" fill="#c75b39"/></svg>"##,
    )
    .unwrap();

    std::fs::write(
        books.join("Rust Book.md"),
        "---\n# keep comment\npages: 200\nread: 100\ndone: false\nrating: 4.5\nstatus: Reading\ncover: Assets/cover-rust.svg\ntags:\n  - book\n---\n\n# Rust Book\n",
    )
    .unwrap();

    std::fs::write(
        books.join("Clean Writing.md"),
        "---\npages: 100\nread: 100\ndone: true\nrating: 5\nstatus: Finished\ncover: Assets/cover-rust.svg\ntags:\n  - book\n---\n\n# Clean Writing\n",
    )
    .unwrap();

    std::fs::write(
        dir.join("Other Note.md"),
        "---\n# unrelated note outside Books\ntags:\n  - misc\n---\n",
    )
    .unwrap();

    let base_path = dir.join("Library.base");
    let base_yaml = r#"filters:
  and:
    - 'file.inFolder("Books")'
    - 'file.hasTag("book")'
formulas:
  progress: 'if(pages > 0, (read / pages * 100).round() + "%", "0%")'
properties:
  rating:
    displayName: Rating
  formula.progress:
    displayName: Progress
views:
  - type: table
    name: All Books
    groupBy:
      property: status
      direction: ASC
    order:
      - file.name
      - done
      - pages
      - read
      - rating
      - formula.progress
    sort:
      - property: rating
        direction: DESC
    summaries:
      pages: Sum
      done: Checked
  - type: cards
    name: Gallery
    cardSize: 220
    image: cover
    order:
      - file.name
      - status
      - rating
  - type: list
    name: Compact List
    order:
      - file.name
      - formula.progress
"#;
    std::fs::write(&base_path, base_yaml).unwrap();
    base_path
}

#[test]
fn base_modes_views_groups_search_and_live_split_edits() {
    let dir = sample_folder("base-views-and-modes");
    let base_path = write_demo_vault(&dir);

    let mut app = app_base(&dir, &base_path);

    let doc = app.editor.active().unwrap();
    let doc_id = doc.id;
    assert_eq!(doc.preview_kind(), Some(PreviewKind::Base));
    assert_eq!(doc.preview_mode(), PreviewMode::Preview);
    assert!(matches!(doc.tab_surface(), TabSurface::BasePreview));
    assert!(app.base_visible());
    assert_eq!(app.preview.base.layout.area, app.layout.editor);

    assert_eq!(app.preview.base.active_view_kind(), ViewKind::Table);
    let eval = app.preview.base.evaluated.as_ref().unwrap();
    assert_eq!(eval.total_rows, 2);
    assert_eq!(eval.groups.len(), 2);
    assert_eq!(eval.summary_ops[1], Some(SummaryOp::Checked));
    assert_eq!(eval.summary_ops[2], Some(SummaryOp::Sum));
    assert_eq!(eval.summary_values[1].as_deref(), Some("1"));
    assert_eq!(eval.summary_values[2].as_deref(), Some("300"));
    assert_eq!(eval.groups[0].rows[0].cells[5].text, "100%");
    assert_eq!(eval.groups[1].rows[0].cells[5].text, "50%");

    // Collapse the first group header.
    press_base_target(&mut app, Target::GroupToggle(0));
    let collapsed = &app.preview.base.doc_states[&doc_id].per_view[&0].collapsed_groups;
    assert_eq!(collapsed.len(), 1);
    press_base_target(&mut app, Target::GroupToggle(0));
    let collapsed = &app.preview.base.doc_states[&doc_id].per_view[&0].collapsed_groups;
    assert!(collapsed.is_empty());

    // Quick search filters down to one matching book and Esc clears it.
    press_base_target(&mut app, Target::Search);
    assert_eq!(app.focus, Focus::BaseSearch);
    type_str(&mut app, "Rust");
    base_paint(&mut app);
    assert_eq!(app.preview.base.evaluated.as_ref().unwrap().total_rows, 1);
    send_named_key(&mut app, NamedKey::Escape, KeyCode::Escape);
    base_paint(&mut app);
    assert_eq!(app.preview.base.evaluated.as_ref().unwrap().total_rows, 2);

    // Switch to Cards view and verify local SVG cover thumbnail was decoded.
    press_base_target(&mut app, Target::ViewTab(1));
    assert_eq!(app.preview.base.active_view_kind(), ViewKind::Cards);
    assert!(
        app.preview
            .base
            .covers
            .get("Assets/cover-rust.svg")
            .is_some_and(Option::is_some)
    );

    // Switch to List view.
    press_base_target(&mut app, Target::ViewTab(2));
    assert_eq!(app.preview.base.active_view_kind(), ViewKind::List);

    // Toggle Split mode: source shows on the left, Base preview renders live on split pane.
    let split = preview_segments(app.layout.preview)[1];
    click(&mut app, center(split));
    base_paint(&mut app);
    assert!(app.editor.active().unwrap().shows_text());
    assert_eq!(app.preview.base.layout.area, app.layout.split);

    // Live edit in source (remove `and:` filter) updates row count immediately.
    let end = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .len_chars();
    app.editor.active_mut().unwrap().selection = plinth_core::Selection::new(0, end);
    app.run(plinth_editor::Command::Insert(
        "views:\n  - type: table\n    name: All Files\n".into(),
    ));
    base_paint(&mut app);
    assert_eq!(app.preview.base.evaluated.as_ref().unwrap().total_rows, 3);

    // Switch to Source mode: Base preview hides.
    let source = preview_segments(app.layout.preview)[0];
    click(&mut app, center(source));
    base_paint(&mut app);
    assert!(!app.base_visible());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn base_checkbox_and_inline_edits_write_back_losslessly_to_closed_and_open_notes() {
    let dir = sample_folder("base-two-way-edit");
    let base_path = write_demo_vault(&dir);
    let rust_path = dir.join("Books/Rust Book.md");
    let clean_path = dir.join("Books/Clean Writing.md");

    let mut app = app_base(&dir, &base_path);

    let rust_idx = app
        .preview
        .base
        .record_paths
        .iter()
        .position(|p| p.file_name().is_some_and(|n| n == "Rust Book.md"))
        .unwrap();
    let clean_idx = app
        .preview
        .base
        .record_paths
        .iter()
        .position(|p| p.file_name().is_some_and(|n| n == "Clean Writing.md"))
        .unwrap();

    // 1) Click checkbox on closed `Rust Book.md` (`done` is col 1) -> writes `done: true` losslessly.
    press_base_target(&mut app, Target::CellCheckbox(rust_idx, 1));
    let rust_disk = std::fs::read_to_string(&rust_path).unwrap();
    assert!(rust_disk.contains("# keep comment"));
    assert!(rust_disk.contains("done: true"));
    assert_eq!(
        app.preview.base.evaluated.as_ref().unwrap().summary_values[1].as_deref(),
        Some("2")
    );

    // 2) Click `read` cell (col 3) on closed `Rust Book.md`, type `200`, press Enter -> formula updates to 100%.
    press_base_target(&mut app, Target::CellEdit(rust_idx, 3));
    assert_eq!(app.focus, Focus::BaseCell);
    type_str(&mut app, "200");
    send_named_key(&mut app, NamedKey::Enter, KeyCode::Enter);
    base_paint(&mut app);
    assert_eq!(app.focus, Focus::Editor);
    let rust_disk = std::fs::read_to_string(&rust_path).unwrap();
    assert!(rust_disk.contains("read: 200"));
    assert!(rust_disk.contains("# keep comment"));
    let rust_rec = &app.preview.base.records[rust_idx];
    assert_eq!(rust_rec.note_value("read"), CellValue::Number(200.0));

    // 3) Also open `Clean Writing.md` as an active tab, then edit its `pages` cell from the Base tab.
    app.open_path(&clean_path);
    base_paint(&mut app);
    let clean_doc_id = app.editor.active().unwrap().id;
    app.open_path(&base_path);
    base_paint(&mut app);

    press_base_target(&mut app, Target::CellEdit(clean_idx, 2));
    type_str(&mut app, "250");
    send_named_key(&mut app, NamedKey::Enter, KeyCode::Enter);
    base_paint(&mut app);

    let clean_doc = app.editor.document(clean_doc_id).unwrap();
    assert!(
        clean_doc
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("pages: 250")
    );
    assert_eq!(
        app.preview.base.evaluated.as_ref().unwrap().summary_values[2].as_deref(),
        Some("450")
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn base_new_note_navigation_and_new_base_command_work() {
    let dir = sample_folder("base-new-note-and-nav");
    let base_path = write_demo_vault(&dir);

    let mut app = app_base(&dir, &base_path);
    assert_eq!(app.preview.base.evaluated.as_ref().unwrap().total_rows, 2);

    // `+ New` creates a new Markdown note inside `Books/` with `tags: ["book"]` inferred from filter.
    press_base_target(&mut app, Target::NewNote);
    assert_eq!(app.preview.base.evaluated.as_ref().unwrap().total_rows, 3);
    let created_note = app
        .preview
        .base
        .record_paths
        .iter()
        .find(|p| {
            p.parent().is_some_and(|d| d.ends_with("Books"))
                && !matches!(
                    p.file_name().and_then(|n| n.to_str()),
                    Some("Rust Book.md" | "Clean Writing.md")
                )
        })
        .unwrap()
        .clone();
    let created_src = std::fs::read_to_string(&created_note).unwrap();
    assert!(created_src.contains("tags:"));
    assert!(created_src.contains("book"));

    // Clicking a `file.name` cell opens that `.md` note in the active editor tab.
    let rust_idx = app
        .preview
        .base
        .record_paths
        .iter()
        .position(|p| p.file_name().is_some_and(|n| n == "Rust Book.md"))
        .unwrap();
    press_base_target(&mut app, Target::NoteLink(rust_idx));
    assert!(
        app.editor
            .active()
            .unwrap()
            .path
            .as_deref()
            .is_some_and(|p| p.ends_with("Rust Book.md"))
    );

    // `MenuCommand::NewBase` from the tree context menu creates and opens a new `.base` file.
    app.run_tree_command(MenuCommand::NewBase, Some(dir.clone()));
    base_paint(&mut app);
    let active = app.editor.active().unwrap();
    assert_eq!(active.preview_kind(), Some(PreviewKind::Base));
    assert!(matches!(active.tab_surface(), TabSurface::BasePreview));
    assert!(
        active
            .path
            .as_deref()
            .is_some_and(|p| p.extension().is_some_and(|e| e == "base"))
    );

    let _ = std::fs::remove_dir_all(dir);
}

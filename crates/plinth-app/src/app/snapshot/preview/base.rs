//! End-to-end tests for Obsidian Bases (`.base`) parsing, rendering, interaction,
//! surgical frontmatter writeback, and note/base creation.

use super::*;
use crate::app::input::context_menu::{MenuCommand, MenuTarget};
use crate::app::preview::base::{BasePopover, Target};
use crate::layout::preview_segments;
use plinth_editor::{PreviewKind, PreviewMode, TabSurface};
use plinth_preview::base::{CellValue, FilterOp, SummaryOp, ViewKind};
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

fn dismiss_base_popover(app: &mut App) {
    let body = app.preview.base.layout.body;
    click(app, (body.x + 16.0, body.bottom() - 16.0));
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

fn press_popover_target(app: &mut App, target: Target) {
    let rect = app
        .preview
        .base
        .layout
        .popover_hits
        .iter()
        .rev()
        .find(|(_, hit)| *hit == target)
        .unwrap_or_else(|| panic!("missing Base popover hit target {target:?}"))
        .0;
    click(app, center(rect));
    base_paint(app);
}

fn run_active_base_menu(app: &mut App, cmd: MenuCommand) {
    let menu = match app.overlays.context_menu.as_ref().map(|m| m.target.clone()) {
        Some(MenuTarget::Base(menu)) => menu,
        other => panic!("expected MenuTarget::Base, got {other:?}"),
    };
    app.overlays.context_menu = None;
    app.run_base_menu(menu, cmd);
    base_paint(app);
}

fn shoot_if_requested(app: &mut App, name: &str) {
    if std::env::var_os("PLINTH_SNAPSHOT_DIR").is_some() {
        super::shoot(app, name);
    }
}

fn settle_markdown_images(app: &mut App) {
    for _ in 0..30 {
        base_paint(app);
        let images = &app.preview.markdown.images;
        let ready = !images.has_loading()
            && !images.as_typeset_map().is_empty()
            && images.as_typeset_map().values().all(|slot| match slot {
                crate::app::preview::markdown::ImageSlot::Ready {
                    pixels, drawing, ..
                } => !pixels.is_empty() && drawing.is_empty(),
                crate::app::preview::markdown::ImageSlot::Failed => true,
                crate::app::preview::markdown::ImageSlot::Loading => false,
            });
        if ready {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

#[test]
fn base_visual_config_popovers_resize_views_and_undo() {
    let dir = sample_folder("base-v2-visual-config");
    let base_path = write_demo_vault(&dir);
    let mut app = app_base(&dir, &base_path);

    // 1) Open Filter popover, add a structured rule (`rating >= 4.8`), verify live YAML writeback + Undo.
    press_base_target(&mut app, Target::FilterButton);
    assert!(matches!(app.preview.base.popover, BasePopover::Filter(_)));
    press_popover_target(&mut app, Target::FilterAdd);
    press_popover_target(&mut app, Target::FilterProp(0));
    let rating_idx = match app.overlays.context_menu.as_ref().map(|m| &m.target) {
        Some(MenuTarget::Base(m)) => m.prop_choices.iter().position(|p| p == "rating").unwrap(),
        _ => panic!("expected filter property menu"),
    };
    run_active_base_menu(&mut app, MenuCommand::BaseFilterPickProp(rating_idx));
    press_popover_target(&mut app, Target::FilterOp(0));
    run_active_base_menu(&mut app, MenuCommand::BaseFilterPickOp(FilterOp::Gte));
    press_popover_target(&mut app, Target::FilterValue(0));
    type_str(&mut app, "4.8");
    send_named_key(&mut app, NamedKey::Enter, KeyCode::Enter);
    base_paint(&mut app);

    assert_eq!(app.preview.base.evaluated.as_ref().unwrap().total_rows, 1);
    let yaml_after_filter = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(yaml_after_filter.contains("rating >= 4.8"));
    shoot_if_requested(&mut app, "base-v2-filter-popover");

    // Undo reverts filter writeback cleanly.
    dismiss_base_popover(&mut app);
    app.run(plinth_editor::Command::Undo);
    base_paint(&mut app);
    assert_eq!(app.preview.base.evaluated.as_ref().unwrap().total_rows, 2);

    // 2) Properties popover: reorder and hide columns, persisted to `.base` `order:`.
    press_base_target(&mut app, Target::PropertiesButton);
    assert!(matches!(
        app.preview.base.popover,
        BasePopover::Properties(_)
    ));
    shoot_if_requested(&mut app, "base-v2-properties-popover");
    let before_col1 = app.preview.base.evaluated.as_ref().unwrap().columns[1]
        .key
        .clone();
    let before_col2 = app.preview.base.evaluated.as_ref().unwrap().columns[2]
        .key
        .clone();
    press_popover_target(&mut app, Target::PropertyMoveUp(2));
    assert_eq!(
        app.preview.base.evaluated.as_ref().unwrap().columns[1].key,
        before_col2
    );
    assert_eq!(
        app.preview.base.evaluated.as_ref().unwrap().columns[2].key,
        before_col1
    );
    let before_cols = app.preview.base.evaluated.as_ref().unwrap().columns.len();
    press_popover_target(&mut app, Target::PropertyToggle(2));
    assert_eq!(
        app.preview.base.evaluated.as_ref().unwrap().columns.len(),
        before_cols - 1
    );

    // Close popover, then drag column 0 resize seam to persist `columnSize`.
    dismiss_base_popover(&mut app);
    let old_w0 = app.preview.base.layout.col_widths[0];
    let seam = app
        .preview
        .base
        .layout
        .hits
        .iter()
        .rev()
        .find(|(_, hit)| *hit == Target::ColumnResize(0))
        .expect("missing column resize seam 0")
        .0;
    let sc = center(seam);
    app.on_mouse_move(sc.0, sc.1);
    app.on_mouse_down(winit::event::MouseButton::Left);
    app.on_mouse_move(sc.0 + 48.0, sc.1);
    app.on_mouse_up(winit::event::MouseButton::Left);
    base_paint(&mut app);
    assert!((app.preview.base.layout.col_widths[0] - (old_w0 + 48.0)).abs() < 2.0);
    let yaml_after_resize = app
        .editor
        .active()
        .unwrap()
        .text()
        .rope()
        .unwrap()
        .to_string();
    assert!(yaml_after_resize.contains("columnSize:"));

    // 3) Add view via `+`, switch kind via tab context menu, then delete view.
    press_base_target(&mut app, Target::AddView);
    run_active_base_menu(&mut app, MenuCommand::BaseAddView(ViewKind::Cards));
    assert_eq!(app.preview.base.spec.as_ref().unwrap().views.len(), 4);
    assert_eq!(app.preview.base.active_view_kind(), ViewKind::Cards);
    let tab3 = app
        .preview
        .base
        .layout
        .view_tab_hits
        .iter()
        .find(|(_, i)| *i == 3)
        .expect("new view tab 3")
        .0;
    right_click(&mut app, center(tab3));
    run_active_base_menu(&mut app, MenuCommand::BaseViewKind(ViewKind::List));
    assert_eq!(app.preview.base.active_view_kind(), ViewKind::List);
    right_click(&mut app, center(tab3));
    run_active_base_menu(&mut app, MenuCommand::BaseDeleteView);
    assert_eq!(app.preview.base.spec.as_ref().unwrap().views.len(), 3);

    // 4) Capture Split mode showing live synced YAML alongside rendered Base table.
    let split = preview_segments(app.layout.preview)[1];
    click(&mut app, center(split));
    base_paint(&mut app);
    shoot_if_requested(&mut app, "base-v2-split-sync");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn markdown_embedded_bases_support_this_context_view_switch_and_writeback() {
    let dir = sample_folder("base-v2-markdown-embed");
    let base_path = write_demo_vault(&dir);
    let articles = dir.join("Articles");
    let projects = dir.join("Projects");
    std::fs::create_dir_all(&articles).unwrap();
    std::fs::create_dir_all(&projects).unwrap();

    let a1 = articles.join("Engine Notes.md");
    std::fs::write(
        &a1,
        "---\nstatus: draft\nproject: \"[[Plinth Project]]\"\ndone: false\nwords: 1800\ntags:\n  - article\n---\n\n# Engine Notes\n",
    )
    .unwrap();
    let a2 = articles.join("Layout Review.md");
    std::fs::write(
        &a2,
        "---\nstatus: published\nproject: \"[[Plinth Project]]\"\ndone: true\nwords: 3200\ntags:\n  - article\n---\n\n# Layout Review\n",
    )
    .unwrap();

    let project_note = projects.join("Plinth Project.md");
    let project_md = "---\nstatus: active\ntags:\n  - project\n---\n\n# Plinth Project\n\n## Project Tasks (this.* context)\n\n```base\nfilters:\n  and:\n    - 'file.inFolder(\"Articles\")'\n    - 'project == this.file.name'\n    - 'file.hasLink(this.file)'\nviews:\n  - type: table\n    name: Articles Table\n    order:\n      - file.name\n      - status\n      - done\n      - words\n  - type: list\n    name: Compact List\n    order:\n      - file.name\n      - status\n      - done\n```\n\n## Reading Gallery\n\n![[Library.base#Gallery]]\n";
    std::fs::write(&project_note, project_md).unwrap();

    let mut app = blank_app(false);
    App::apply_preview_state(&mut app.editor, &app.state);
    app.open_path(&dir);
    app.open_path(&project_note);
    settle_markdown_images(&mut app);

    let laid = app
        .preview
        .markdown
        .session
        .layout
        .as_ref()
        .expect("embedded markdown layout");
    assert!(laid.height() > 260.0);

    let links = &app.hits.markdown_links;
    assert!(
        links
            .iter()
            .any(|(_, u)| u.starts_with(plinth_typeset::BASE_EMBED_VIEW)),
        "expected inline base view switcher link in {links:?}"
    );
    assert!(
        links
            .iter()
            .any(|(_, u)| u.starts_with(plinth_typeset::BASE_EMBED_CHECK)),
        "expected interactive checkbox link in embedded table"
    );
    assert!(
        links
            .iter()
            .any(|(_, u)| u.starts_with(plinth_typeset::BASE_EMBED_OPEN)),
        "expected Open link for ![[Library.base#Gallery]]"
    );
    assert!(
        links
            .iter()
            .any(|(_, u)| u.starts_with(plinth_typeset::BASE_EMBED_NOTE)),
        "expected note row link in embedded base"
    );

    shoot_if_requested(&mut app, "base-v2-markdown-embed");

    // 1) Toggle `done` checkbox for closed `Engine Notes.md` inside embedded Base table.
    let check_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| {
            u.starts_with(plinth_typeset::BASE_EMBED_CHECK) && u.contains("Engine Notes.md")
        })
        .expect("checkbox link for Engine Notes.md")
        .0;
    click(&mut app, center(check_rect));
    base_paint(&mut app);
    let a1_disk = std::fs::read_to_string(&a1).unwrap();
    assert!(
        a1_disk.contains("done: true"),
        "expected checkbox click in embedded table to write frontmatter, got:\n{a1_disk}"
    );

    // 2) Switch view tab on embedded ```base block to `Compact List` (index 1).
    let view_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u.starts_with(plinth_typeset::BASE_EMBED_VIEW) && u.ends_with("\x001"))
        .expect("Compact List tab link on inline base")
        .0;
    click(&mut app, center(view_rect));
    base_paint(&mut app);
    assert!(app.preview.base.embed_views.values().any(|&v| v == 1));

    // 3) Click note link (`Engine Notes`) inside embedded Base -> opens note tab.
    let note_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u.starts_with(plinth_typeset::BASE_EMBED_NOTE) && u.contains("Engine Notes"))
        .expect("note row link")
        .0;
    click(&mut app, center(note_rect));
    base_paint(&mut app);
    assert!(
        app.editor
            .active()
            .unwrap()
            .path
            .as_deref()
            .is_some_and(|p| p.ends_with("Engine Notes.md"))
    );

    // 4) Re-open host project note and click `Open` on `![[Library.base#Gallery]]`.
    app.open_path(&project_note);
    base_paint(&mut app);
    let open_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, u)| u.starts_with(plinth_typeset::BASE_EMBED_OPEN))
        .expect("open base link")
        .0;
    click(&mut app, center(open_rect));
    base_paint(&mut app);
    let expected_canon = plinth_config::files::canonicalize(&base_path).ok();
    assert!(
        app.editor
            .active()
            .unwrap()
            .path
            .as_deref()
            .is_some_and(|p| plinth_config::files::canonicalize(p).ok() == expected_canon)
    );

    let _ = std::fs::remove_dir_all(dir);
}

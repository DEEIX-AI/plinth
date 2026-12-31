//! End-to-end tests for Obsidian Bases (`.base`) parsing, rendering, interaction,
//! surgical frontmatter writeback, and note/base creation.

use super::*;
use crate::app::input::context_menu::MenuCommand;
use crate::app::preview::base::Target;
use plinth_editor::{PreviewKind, TabSurface};
use plinth_preview::base::CellValue;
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
                } => !pixels.is_empty() && drawing.is_none(),
                crate::app::preview::markdown::ImageSlot::Failed
                | crate::app::preview::markdown::ImageSlot::RemoteFailed(_) => true,
                crate::app::preview::markdown::ImageSlot::Loading => false,
            });
        if ready {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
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

    use crate::app::hits::MarkdownHit;
    use plinth_typeset::PreviewAction;

    let links = &app.hits.markdown_links;
    assert!(
        links
            .iter()
            .any(|(_, h)| matches!(h, MarkdownHit::Action(PreviewAction::BaseSwitchView { .. }))),
        "expected inline base view switcher link in {links:?}"
    );
    assert!(
        links.iter().any(|(_, h)| matches!(
            h,
            MarkdownHit::Action(PreviewAction::BaseToggleCheck { .. })
        )),
        "expected interactive checkbox link in embedded table"
    );
    assert!(
        links
            .iter()
            .any(|(_, h)| matches!(h, MarkdownHit::Action(PreviewAction::BaseOpen(_)))),
        "expected Open link for ![[Library.base#Gallery]]"
    );
    assert!(
        links
            .iter()
            .any(|(_, h)| matches!(h, MarkdownHit::Action(PreviewAction::BaseOpenNote(_)))),
        "expected note row link in embedded base"
    );

    shoot_if_requested(&mut app, "base-v2-markdown-embed");

    // 1) Toggle `done` checkbox for closed `Engine Notes.md` inside embedded Base table.
    let check_rect = app
        .hits
        .markdown_links
        .iter()
        .find(|(_, h)| {
            matches!(
                h,
                MarkdownHit::Action(PreviewAction::BaseToggleCheck { rel_path, .. })
                    if rel_path.contains("Engine Notes.md")
            )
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
        .find(|(_, h)| {
            matches!(
                h,
                MarkdownHit::Action(PreviewAction::BaseSwitchView { view_idx: 1, .. })
            )
        })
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
        .find(|(_, h)| {
            matches!(
                h,
                MarkdownHit::Action(PreviewAction::BaseOpenNote(rel_path))
                    if rel_path.contains("Engine Notes")
            )
        })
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
        .find(|(_, h)| matches!(h, MarkdownHit::Action(PreviewAction::BaseOpen(_))))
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

#[test]
fn base_column_resize_preserves_comments_on_disk() {
    let dir = sample_folder("base-resize-comments");
    let path = dir.join("Books.base");
    let input = "# top\nviews:\n  - type: table\n    name: Books # keep-me\n    order:\n      - file.name\n";
    std::fs::write(&path, input).unwrap();
    let mut app = app_base(&dir, &path);
    app.drag_base_col_resize(0, 0., 120., 58.);
    app.finish_base_col_resize(0);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("178"));
    assert!(saved.contains("name: Books # keep-me"));
    assert_eq!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string(),
        saved
    );
}

#[test]
fn base_column_resize_refuses_to_change_a_shared_mapping() {
    let dir = sample_folder("base-shared-width");
    let path = dir.join("Books.base");
    let input = "views:\n- type: table\n  order: [file.name]\n  columnSize: &sizes\n    file.name: 120 # keep\n- type: table\n  columnSize: *sizes\n";
    std::fs::write(&path, input).unwrap();
    let mut app = app_base(&dir, &path);
    app.drag_base_col_resize(0, 0., 120., 58.);
    app.finish_base_col_resize(0);
    let doc = app.editor.active().unwrap();
    assert!(!doc.is_dirty());
    assert_eq!(doc.text().rope().unwrap().to_string(), input);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), input);
}

#[test]
fn polish_base_missing_view_is_not_the_first_view() {
    use plinth_typeset::{BaseEmbedResolver, BaseEmbedResult};
    let (mut app, dir) = live_doc("base-status", "![[Report.base#Missing]]\n");
    let path = app.editor.active().unwrap().path.clone().unwrap();
    std::fs::write(path.with_file_name("Report.base"),"views:\n  - type: table\n    name: All\n  - type: table\n    name: Empty\n    filters:\n      and:\n        - 'file.name == \"never\"'\n").unwrap();
    let parsed = assert_parsed_matches_full(&app);
    let resolver = app
        .prepare_markdown_base_resolver(Some(&path), &parsed)
        .unwrap();
    let BaseEmbedResult::Ready(data) = resolver.resolve_file("Report.base", Some("Empty")) else {
        panic!()
    };
    assert_eq!(data.views.len(), 2);
    assert_eq!(data.active_view, 1);
    assert!(data.evaluated.groups.iter().all(|g| g.rows.is_empty()));
    assert!(
        matches!(resolver.resolve_file("Report.base",Some("Missing")),BaseEmbedResult::Error{message,..} if message.contains("Missing"))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn polish_base_workspace_and_file_errors_have_distinct_actions() {
    use plinth_typeset::{BaseEmbedResolver, BaseEmbedResult};
    let (mut app, dir) = live_doc("base-scope", "![[Missing.base]]\n");
    let path = app.editor.active().unwrap().path.clone().unwrap();
    let parsed = assert_parsed_matches_full(&app);
    let resolve = |app: &mut App| {
        app.prepare_markdown_base_resolver(Some(&path), &parsed)
            .unwrap()
            .resolve_file("Missing.base", None)
    };
    assert!(
        matches!(resolve(&mut app),BaseEmbedResult::Error{title,source_url:None,..} if title=="Missing.base")
    );
    app.editor.workspace = None;
    assert!(
        matches!(resolve(&mut app),BaseEmbedResult::NeedsWorkspace(target) if target=="Missing.base")
    );
    std::fs::remove_dir_all(dir).unwrap();
}
